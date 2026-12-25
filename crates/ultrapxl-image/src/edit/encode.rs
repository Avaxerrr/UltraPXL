use super::{Picture, error};
use image::{DynamicImage, ImageEncoder};
use std::io::{Cursor, Seek, Write};

pub struct Options<'a> {
    pub format: &'a str,
    pub quality: u8,
    pub depth: u8,
    pub compression: u8,
    pub dpi: u16,
    pub chroma: &'a str,
    pub progressive: bool,
    pub metadata: bool,
    pub gps: bool,
}

// Build a new primary IFD. Copying the old block verbatim would preserve an
// unredacted thumbnail, stale orientation and camera-specific preview data.
pub(super) fn metadata(bytes: Vec<u8>, gps: bool, dpi: u16) -> Result<Vec<u8>, String> {
    use exif::{Context, In, Reader, Tag, experimental::Writer};
    let source = Reader::new()
        .read_raw(bytes)
        .map_err(|_| "Invalid EXIF. Turn off Keep metadata to continue.")?;
    let mut writer = Writer::new();
    let software = exif::Field {
        tag: Tag::Software,
        ifd_num: In::PRIMARY,
        value: exif::Value::Ascii(vec![b"UltraPXL".to_vec()]),
    };
    writer.push_field(&software);
    for field in source.fields() {
        if field.ifd_num != In::PRIMARY {
            continue;
        }
        let keep = match field.tag.context() {
            Context::Gps => gps,
            Context::Tiff => {
                matches!(
                    field.tag,
                    Tag::Make
                        | Tag::Model
                        | Tag::Artist
                        | Tag::Copyright
                        | Tag::ImageDescription
                        | Tag::DateTime
                ) || dpi == 0
                    && matches!(
                        field.tag,
                        Tag::XResolution | Tag::YResolution | Tag::ResolutionUnit
                    )
            }
            Context::Exif => !matches!(
                field.tag,
                Tag::MakerNote | Tag::PixelXDimension | Tag::PixelYDimension | Tag::ColorSpace
            ),
            _ => false,
        };
        if keep {
            writer.push_field(field)
        }
    }
    let mut out = Cursor::new(Vec::new());
    writer
        .write(&mut out, source.little_endian())
        .map_err(error)?;
    Ok(out.into_inner())
}

impl Picture {
    /// The optional lossy WebP encoder only sees pixels. Keep the sanitized
    /// metadata in this process to attach after encoding.
    pub fn webp_tags(&mut self, opts: &Options<'_>) -> Result<WebpTags, String> {
        let exif = if opts.metadata {
            self.exif
                .take()
                .map(|data| metadata(data, opts.gps, opts.dpi))
                .transpose()?
        } else {
            None
        };
        Ok(WebpTags {
            size: self.size(),
            icc: self.icc.take(),
            exif,
        })
    }
    pub fn flatten(&mut self, background: [u8; 3]) {
        for p in self.pixels.pixels_mut() {
            let alpha = u32::from(p[3]);
            if alpha == 65535 {
                continue;
            }
            for (c, b) in p.0.iter_mut().zip(background) {
                *c = ((u32::from(*c) * alpha + u32::from(b) * 257 * (65535 - alpha) + 32767)
                    / 65535) as u16;
            }
            p[3] = 65535;
        }
        self.info.alpha = false;
    }

    /// PNG also provides a bounded, lossless bridge to optional encoders.
    pub fn png(
        mut self,
        dest: impl Write,
        opts: &Options<'_>,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let (w, h) = self.size();
        let mut info = png::Info::with_size(w, h);
        info.color_type = if self.info.alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        };
        let n = if self.info.alpha { 4 } else { 3 };
        info.bit_depth = if opts.depth == 16 {
            png::BitDepth::Sixteen
        } else {
            png::BitDepth::Eight
        };
        if opts.dpi > 0 {
            let ppm = (f32::from(opts.dpi) / 0.0254).round() as u32;
            info.pixel_dims = Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            });
        }
        info.icc_profile = self.icc.take().map(Into::into);
        if opts.metadata
            && let Some(bytes) = self.exif.take()
        {
            info.exif_metadata = Some(metadata(bytes, opts.gps, opts.dpi)?.into());
        }
        let mut encoder = png::Encoder::with_info(dest, info).map_err(error)?;
        encoder.set_deflate_compression(match opts.compression {
            0 => png::DeflateCompression::NoCompression,
            c => png::DeflateCompression::Level(c.min(9)),
        });
        let mut writer = encoder.write_header().map_err(error)?;
        let mut stream = writer.stream_writer_with_size(65536).map_err(error)?;
        let mut bytes = Vec::with_capacity(w as usize * n * 2);
        for row in self.pixels.rows() {
            if cancel() {
                return Err("Cancelled.".into());
            }
            bytes.clear();
            for p in row {
                for &v in &p.0[..n] {
                    if opts.depth == 16 {
                        bytes.extend(v.to_be_bytes())
                    } else {
                        bytes.push(((v as u32 + 128) / 257) as u8)
                    }
                }
            }
            stream.write_all(&bytes).map_err(error)?;
        }
        stream.finish().map_err(error)?;
        writer.finish().map_err(error)
    }

    pub fn encode(
        self,
        dest: &mut (impl Write + Seek),
        opts: &Options<'_>,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if opts.format == "png" {
            return self.png(dest, opts, cancel);
        }
        let (width, height) = self.size();
        let image = DynamicImage::ImageRgba16(self.pixels);
        let exif = if opts.metadata && matches!(opts.format, "jpg" | "jpeg" | "webp") {
            self.exif
                .map(|bytes| metadata(bytes, opts.gps, opts.dpi))
                .transpose()?
        } else {
            None
        };
        if cancel() {
            return Err("Cancelled.".into());
        }
        match opts.format {
            "jpg" | "jpeg" => {
                use libjpeg_turbo_rs::{Encoder, PixelFormat, Subsampling};
                let pixels = image.into_rgb8();
                let mut enc =
                    Encoder::new(&pixels, width as usize, height as usize, PixelFormat::Rgb)
                        .quality(opts.quality.clamp(1, 100))
                        .progressive(opts.progressive)
                        .subsampling(match opts.chroma {
                            "420" => Subsampling::S420,
                            "422" => Subsampling::S422,
                            _ => Subsampling::S444,
                        });
                if opts.dpi > 0 {
                    enc = enc.density(1, opts.dpi, opts.dpi)
                }
                if let Some(data) = &exif {
                    if data.len() > 65527 {
                        return Err("EXIF is too large for JPEG. Turn off Keep metadata.".into());
                    }
                    enc = enc.exif_data(data)
                }
                if let Some(data) = &self.icc {
                    enc = enc.icc_profile(data)
                }
                dest.write_all(&enc.encode().map_err(error)?).map_err(error)
            }
            "webp" => {
                let mut enc = image::codecs::webp::WebPEncoder::new_lossless(dest);
                if let Some(data) = exif {
                    enc.set_exif_metadata(data).map_err(error)?
                }
                if let Some(data) = self.icc {
                    enc.set_icc_profile(data).map_err(error)?
                }
                enc.write_image(
                    &image.into_rgba8(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(error)
            }
            "tif" | "tiff" => {
                let mut enc = image::codecs::tiff::TiffEncoder::new(dest);
                if let Some(data) = self.icc {
                    enc.set_icc_profile(data).map_err(error)?
                }
                let data = match (opts.depth, self.info.alpha) {
                    (16, true) => image,
                    (16, false) => DynamicImage::ImageRgb16(image.into_rgb16()),
                    (_, true) => DynamicImage::ImageRgba8(image.into_rgba8()),
                    _ => DynamicImage::ImageRgb8(image.into_rgb8()),
                };
                enc.write_image(data.as_bytes(), width, height, data.color().into())
                    .map_err(error)
            }
            "bmp" => image::codecs::bmp::BmpEncoder::new(dest)
                .encode(
                    &image.into_rgb8(),
                    width,
                    height,
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(error),
            _ => Err("The requested photo encoder is unavailable.".into()),
        }
    }
}

pub struct WebpTags {
    size: (u32, u32),
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
}
impl WebpTags {
    // Extend a single lossy still. Keep its color and optional alpha payloads
    // unmodified. Discard any metadata supplied by the external encoder.
    pub fn attach(self, path: &std::path::Path) -> Result<(), String> {
        if self.icc.is_none() && self.exif.is_none() {
            return Ok(());
        }
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(error)?;
        let mut bytes = Vec::new();
        if file.metadata().map_err(error)?.len() > 256 << 20 {
            return Err("Encoded WebP exceeds metadata size limit.".into());
        }
        std::io::Read::read_to_end(&mut file, &mut bytes).map_err(error)?;
        if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
            return Err("Invalid WebP from encoder.".into());
        }
        let mut rest = &bytes[12..];
        let mut alpha = None;
        let mut image = None;
        while let Some(header) = rest.get(..8) {
            let n = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
            let chunk = rest.get(..8 + n + (n % 2)).ok_or("Incomplete WebP.")?;
            match &header[..4] {
                b"VP8 " => image = Some(&chunk[8..8 + n]),
                b"ALPH" => alpha = Some(&chunk[8..8 + n]),
                _ => {}
            }
            rest = &rest[chunk.len()..];
        }
        let compressed = image.ok_or("Missing WebP image data.")?;
        file.rewind().map_err(error)?;
        file.write_all(b"RIFF\0\0\0\0WEBP").map_err(error)?;
        let mut add = |tag: &[u8; 4], data: &[u8]| -> std::io::Result<()> {
            file.write_all(tag)?;
            file.write_all(&(data.len() as u32).to_le_bytes())?;
            file.write_all(data)?;
            if data.len() % 2 == 1 {
                file.write_all(&[0])?
            }
            Ok(())
        };
        let mut extended = [0; 10];
        extended[0] = (u8::from(self.icc.is_some()) << 5)
            | (u8::from(alpha.is_some()) << 4)
            | (u8::from(self.exif.is_some()) << 3);
        extended[4..7].copy_from_slice(&(self.size.0 - 1).to_le_bytes()[..3]);
        extended[7..].copy_from_slice(&(self.size.1 - 1).to_le_bytes()[..3]);
        add(b"VP8X", &extended).map_err(error)?;
        if let Some(bytes) = self.icc {
            add(b"ICCP", &bytes).map_err(error)?
        }
        if let Some(bytes) = alpha {
            add(b"ALPH", bytes).map_err(error)?
        }
        add(b"VP8 ", compressed).map_err(error)?;
        if let Some(bytes) = self.exif {
            add(b"EXIF", &bytes).map_err(error)?
        }
        let end = file.stream_position().map_err(error)?;
        file.set_len(end).map_err(error)?;
        file.seek(std::io::SeekFrom::Start(4)).map_err(error)?;
        file.write_all(&((end - 8) as u32).to_le_bytes())
            .map_err(error)
    }
}
