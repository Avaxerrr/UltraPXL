//! Full-resolution still codecs that do not require Windows Store extensions.

use super::{Image, MAX_BYTES, engine::Request, premultiply_rgba};
use image::{ImageDecoder, ImageFormat};
use jxl::api::{self, JxlSignature};
use std::{fs::File, io::BufReader, path::Path};

mod heif;
pub(super) use heif::check_animation_poster;
pub(crate) use heif::hdr::linear_avif;
pub(crate) mod psd;
mod svg;

/// Candidates only. WIC support varies with installed codecs and camera model.
pub const RAW_EXTENSIONS: &[&str] = &[
    "cr2", "cr3", "nef", "nrw", "dng", "arw", "orf", "rw2", "raf", "pef", "srw",
];

pub fn camera_raw(path: &Path) -> bool {
    path.extension().is_some_and(|suffix| {
        RAW_EXTENSIONS
            .iter()
            .any(|ext| suffix.eq_ignore_ascii_case(ext))
    })
}

pub(super) enum Format {
    Heif,
    Jxl,
    Svg,
    Psd,
    Raster(ImageFormat, &'static str),
}

pub(super) fn identify(head: &[u8], path: &Path) -> Option<Format> {
    match head {
        b if matches!(
            api::check_signature(b),
            JxlSignature::Codestream | JxlSignature::Container
        ) =>
        {
            Some(Format::Jxl)
        }
        [_, _, _, _, b'f', b't', b'y', b'p', ..]
            if super::animation::avif_sequence(head)
                || head.get(8..12) == Some(b"jpeg")
                || matches!(
                    heifer::check_file_type(head),
                    heifer::FileTypeResult::Supported | heifer::FileTypeResult::MayBe
                ) =>
        {
            Some(Format::Heif)
        }
        [0x76, 0x2f, 0x31, 0x01, ..] => Some(Format::Raster(ImageFormat::OpenExr, "exr")),
        b if b.starts_with(b"#?RADIANCE") => Some(Format::Raster(ImageFormat::Hdr, "hdr")),
        b if b.starts_with(b"farbfeld") => Some(Format::Raster(ImageFormat::Farbfeld, "ff")),
        [b'q', b'o', b'i', b'f', ..] => Some(Format::Raster(ImageFormat::Qoi, "qoi")),
        [b'8', b'B', b'P', b'S', ..] => Some(Format::Psd),
        [b'P', b'1'..=b'7', c, ..] if c.is_ascii_whitespace() => {
            Some(Format::Raster(ImageFormat::Pnm, "pnm"))
        }
        [b'<' | 0xef | b' ' | b'\t' | b'\n' | b'\r', ..]
            if head.starts_with(b"<svg")
                || path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("svg")) =>
        {
            Some(Format::Svg)
        }
        // TGA has no fixed magic. Require both plausible header fields and a suffix.
        [_, 0 | 1, 1..=3 | 9..=11, ..]
            if head.len() >= 18
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("tga")) =>
        {
            Some(Format::Raster(ImageFormat::Tga, "tga"))
        }
        _ => None,
    }
}

pub(super) fn decode(
    reader: BufReader<File>,
    format: Format,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    heif_limit: usize,
) -> Result<(Image, &'static str), String> {
    match format {
        Format::Heif => heif(reader, request, heif_limit),
        Format::Jxl => jpeg_xl(reader, request).map(|i| (i, "jxl")),
        Format::Svg => svg::decode(reader, request).map(|i| (i, "svg")),
        Format::Psd => psd::decode(reader, request).map(|i| (i, "psd")),
        Format::Raster(kind, name) => raster(reader, kind, request).map(|i| (i, name)),
    }
}

// Leave CPU time for drawing and the other photo workers. can_open_large
// requires eight times the estimate in both RAM and commit headroom.
fn heif_threads(limit: usize, cpus: usize, pixels: u64, fits: impl Fn(u64) -> bool) -> usize {
    if limit == 1 {
        1
    } else if limit >= 8 && cpus >= 12 && fits((256 << 20) + pixels * 4) {
        8
    } else if limit >= 4 && cpus >= 6 && fits((128 << 20) + pixels * 4) {
        4
    } else {
        2
    }
}

#[test]
fn heif_tiles_respect_browsing_mode_cpu_and_memory_pressure() {
    let threads = |limit, cpus, mib| heif_threads(limit, cpus, 8 << 20, |n| n <= mib << 20);
    assert_eq!(threads(0, 16, 512_u64), 2);
    assert_eq!(threads(1, 16, 512), 1);
    assert_eq!(threads(2, 16, 512), 2);
    assert_eq!(threads(4, 16, 512), 4);
    assert_eq!(threads(8, 16, 288), 8);
    assert_eq!(threads(8, 16, 287), 4);
    assert_eq!(threads(8, 16, 159), 2);
    assert_eq!(threads(8, 8, 512), 4);
    assert_eq!(threads(8, 4, 512), 2);
}

fn heif(
    mut reader: BufReader<File>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    limit: usize,
) -> Result<(Image, &'static str), String> {
    // Reader mode only gathers the primary item's extents. Container rotation,
    // mirroring and cropping are included in both reported size and output.
    let info = match heifer::read_info_reader(&mut reader) {
        Ok(info) => info,
        Err(e) => return heif::decode(reader, request, e),
    };
    if !info.has_primary_image {
        // A sequence-only AVIF still needs a first frame for navigation
        // and for requests that deliberately omit animation playback.
        if info.major_brand.0 != *b"avis" || info.item_type.0 != *b"av01" {
            return Err("HEIF file has no primary still image.".into());
        }
        request.reserve(info.width, info.height)?;
        let first = heifer::decode_sequence_reader_frame_with_options(
            reader,
            0,
            &super::animation::sequence_options(),
        )
        .map_err(|e| e.to_string())?;
        request.reserve(first.width, first.height)?;
        return super::animation::sequence_image(first).map(|img| (img, "avif"));
    }
    request.reserve(info.width, info.height)?;
    request.check()?;
    let options = heifer::Options::new()
        .with_fallback_to_coded_color(true)
        .with_max_threads(heif_threads(
            limit,
            std::thread::available_parallelism().map_or(1, usize::from),
            u64::from(info.width) * u64::from(info.height),
            super::can_open_large,
        ))
        .with_max_pixels(MAX_BYTES / 4);
    let cancel = request.cancel.clone();
    let control = heifer::DecodeControl::new();
    let stop = control.clone();
    let control = control.with_progress(move |_| {
        if !cancel.current() {
            stop.cancel();
        }
    });
    if info.kind == heifer::FileKind::Avif
        && info.bit_depth == 10
        && !info.has_alpha
        && let Some(frame) = heif::hdr::decode(&mut reader, request, &options, &control)?
    {
        return Ok(frame);
    }
    let frame = match heifer::decode_reader_srgb_rgba8_with_control(&mut reader, &options, &control)
    {
        Ok(frame) => frame,
        // heifer can probe planar unci but expects a single compressed stream.
        Err(e) if info.item_type.0 == *b"unci" => return heif::decode(reader, request, e),
        Err(e) => return Err(e.to_string()),
    };
    request.reserve(frame.width, frame.height)?;
    if frame.data.len() != Image::byte_len(frame.width, frame.height)? {
        return Err("Unexpected HEIF pixel layout.".into());
    }
    let mut pixels = frame.data;
    premultiply_rgba(&mut pixels);
    Ok((
        Image {
            width: frame.width,
            height: frame.height,
            pixels,
        },
        if info.major_brand.0 == *b"avis" {
            "avif"
        } else {
            info.kind.as_str()
        },
    ))
}

fn jpeg_xl(
    mut reader: BufReader<File>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    use api::{AlphaMode, Event, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlPixelFormat};

    let mut options = JxlDecoderOptions::default();
    // Premultiply after quantization. Doing it in the codec can dither even
    // lossless RGBA8 samples and alter otherwise uniform transparent areas.
    options.alpha_mode = AlphaMode::Unpremultiplied;
    // Counts color and extra channels, including hidden reference frames.
    options.sample_limit = Some(MAX_BYTES as usize);
    let mut decoder = JxlDecoder::new(options);
    let start = decoder
        .process(&mut reader, None, None)
        .map_err(|e| e.to_string())?;
    if start != Event::BasicInfo {
        return Err("Incomplete JPEG XL header.".into());
    }
    let info = decoder.basic_info().ok_or("Missing JPEG XL dimensions.")?;
    let (width, height) = info.size;
    let format = JxlPixelFormat::rgba8(info.extra_channels.len());
    decoder
        .set_pixel_format(format)
        .map_err(|e| e.to_string())?;
    let mut image = request.allocate(
        width.try_into().map_err(|_| "Invalid JPEG XL width.")?,
        height.try_into().map_err(|_| "Invalid JPEG XL height.")?,
    )?;
    let mut buffers = [JxlOutputBuffer::new(&mut image.pixels, height, width * 4)];
    loop {
        request.check()?;
        match decoder
            .process(&mut reader, Some(&mut buffers), None)
            .map_err(|e| e.to_string())?
        {
            Event::FrameHeader => continue,
            Event::FrameComplete { .. } => {
                request.check()?;
                premultiply_rgba(&mut image.pixels);
                return Ok(image);
            }
            _ => return Err("Incomplete JPEG XL frame.".into()),
        }
    }
}

fn raster(
    reader: BufReader<File>,
    kind: ImageFormat,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    let decoder = image::ImageReader::with_format(reader, kind)
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    request.reserve(width, height)?;
    request.check()?;
    // Most of these formats fit in the output allocation. Expand packed RGB
    // and grayscale from the end so reads cannot overlap an earlier write.
    let channels = match decoder.color_type() {
        image::ColorType::L8 => 1,
        image::ColorType::La8 => 2,
        image::ColorType::Rgb8 => 3,
        image::ColorType::Rgba8 => 4,
        image::ColorType::Rgb32F | image::ColorType::Rgba32F => {
            return scene_linear(decoder, request);
        }
        _ => {
            // 16-bit Netpbm and farbfeld use a separate source buffer.
            if decoder.total_bytes() > MAX_BYTES {
                return Err("16-bit source buffer exceeds the decoder limit.".into());
            }
            let source = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
            request.check()?;
            let mut pixels = source.into_rgba8().into_raw();
            premultiply_rgba(&mut pixels);
            return Ok(Image {
                width,
                height,
                pixels,
            });
        }
    };
    let mut frame = request.allocate(width, height)?;
    let bytes = &mut frame.pixels;
    let count = bytes.len() / 4;
    decoder
        .read_image(&mut bytes[..count * channels])
        .map_err(|e| e.to_string())?;
    request.check()?;
    if channels < 4 {
        for i in (0..count).rev() {
            let pos = i * channels;
            let v = bytes[pos];
            let rgba = match channels {
                1 => [v, v, v, 255],
                2 => [v, v, v, bytes[pos + 1]],
                _ => [v, bytes[pos + 1], bytes[pos + 2], 255],
            };
            bytes[4 * i..4 * i + 4].copy_from_slice(&rgba);
        }
    }
    premultiply_rgba(bytes);
    Ok(frame)
}

// Radiance RGBE and the first non-deep OpenEXR RGB(A) layer are scene
// linear. Assume sRGB primaries and treat 1.0 as display white. Keep the
// alpha linear and account for associated EXR color before sRGB encoding.
fn scene_linear(
    decoder: impl ImageDecoder,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    let (width, height) = decoder.dimensions();
    let stride = decoder.color_type().bytes_per_pixel() as usize;
    if decoder.total_bytes() > MAX_BYTES {
        return Err("Floating-point source buffer exceeds 512 MiB.".into());
    }
    let mut data = Vec::new();
    let size = decoder.total_bytes() as usize;
    data.try_reserve_exact(size)
        .map_err(|_| "Insufficient memory to open this image.")?;
    data.resize(size, 0);
    decoder.read_image(&mut data).map_err(|e| e.to_string())?;
    request.check()?;
    let mut image = request.allocate(width, height)?;
    let encode = |v: f32| {
        let x = v.clamp(0., 1.);
        if x == 1. {
            // Keep white exactly one before premultiplication.
            1.
        } else if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        }
    };
    for (i, (src, dst)) in data
        .chunks_exact(stride)
        .zip(image.pixels.as_chunks_mut::<4>().0)
        .enumerate()
    {
        if i % 16384 == 0 {
            request.check()?
        }
        let samples = src.as_chunks::<4>().0;
        let alpha = if stride == 16 {
            f32::from_ne_bytes(samples[3]).clamp(0., 1.)
        } else {
            1.
        };
        if alpha > 0. {
            let channel = |n: usize| {
                (encode(f32::from_ne_bytes(samples[n]) / alpha) * alpha * 255.).round() as u8
            };
            *dst = [
                channel(2),
                channel(1),
                channel(0),
                (alpha * 255.).round() as u8,
            ];
        }
    }
    Ok(image)
}
