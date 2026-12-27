//! One cycle of a selected animation, decoded on a worker.

use super::{Image, orientation, webp};
use png::{BlendOp, ColorType, DisposeOp, FrameControl};
use std::{
    fs::File,
    io::{BufRead, BufReader, Seek},
    path::Path,
    time::Duration,
};

// Composition, codec scratch, a displayed frame and a pending frame may
// coexist. Leave larger images on the ordinary full-resolution still path.
const MAX_CANVAS: usize = 48 << 20;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
type Input = BufReader<File>;
type Next = Result<Option<Frame>, String>;

#[cfg(test)]
mod tests;

/// Inspect a buffered prefix only. A long PNG preamble requires a worker
/// probe because acTL can follow metadata, but must precede IDAT.
pub fn candidate(head: &[u8]) -> bool {
    if let Some(mut chunks) = head.strip_prefix(PNG) {
        while chunks.len() >= 8 {
            match &chunks[4..8] {
                b"acTL" => return true,
                b"IDAT" | b"IEND" => return false,
                _ => {}
            }
            let n = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
            let Some(rest) = chunks.get(n.saturating_add(12)..) else {
                break;
            };
            chunks = rest;
        }
        return true;
    }
    avif_sequence(head)
        || head.starts_with(b"GIF89a")
        || head.starts_with(b"GIF87a")
        || (head.starts_with(b"RIFF")
            && head.get(8..16) == Some(b"WEBPVP8X")
            && head.get(20).is_some_and(|flags| flags & 2 != 0))
}

pub struct Frame {
    pub image: Image,
    pub delay: Duration,
}

pub struct Animation {
    plays: u32,
    next: Box<dyn FnMut() -> Next + Send>,
}

impl Animation {
    /// Open only on the playback worker. Ordinary stills return None.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let mut input = BufReader::with_capacity(64 << 10, File::open(path).map_err(error)?);
        let head = input.fill_buf().map_err(error)?;
        if !candidate(head) {
            return Ok(None);
        }
        if avif_sequence(head) {
            animated_avif(input)
        } else if head.starts_with(PNG) {
            apng(input)
        } else if head.starts_with(b"RIFF") {
            animated_webp(input)
        } else {
            animated_gif(input)
        }
    }

    /// Total passes through the animation, including the first. Zero repeats forever.
    pub fn plays(&self) -> u32 {
        self.plays
    }

    /// Return one fully composited frame with the encoded delay. Stop on
    /// errors or None. Reopen to start another cycle with a fresh canvas.
    pub fn next_frame(&mut self) -> Next {
        (self.next)()
    }
}

fn error(e: impl std::fmt::Display) -> String {
    format!("Unable to play animation. {e}")
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    if Image::byte_len(width, height)? > MAX_CANVAS {
        return Err("Animation canvas exceeds 48 MiB.".into());
    }
    Ok(())
}

// Only the AVIF sequence brand in the file type box can opt into
// playback. Ordinary AVIF stills must never pay for a second probe.
pub(crate) fn avif_sequence(head: &[u8]) -> bool {
    if head.len() < 16 || &head[4..8] != b"ftyp" {
        return false;
    }
    let end = (u32::from_be_bytes(head[..4].try_into().unwrap()) as usize).min(head.len());
    end >= 16 && (&head[8..12] == b"avis" || head[16..end].as_chunks::<4>().0.contains(b"avis"))
}

pub(crate) fn sequence_image(decoded: heifer::Image) -> Result<Image, String> {
    if decoded.bit_depth != 8 {
        return Err("High-bit-depth AVIF animation is unavailable.".into());
    }
    let (width, height) = (decoded.width, decoded.height);
    check_size(width, height)?;
    let mut pixels = decoded.to_rgba8();
    if pixels.len() != Image::byte_len(width, height)? {
        return Err("Unexpected AVIF sequence pixel layout.".into());
    }
    crate::premultiply_rgba(&mut pixels);
    Ok(Image {
        width,
        height,
        pixels,
    })
}

pub(crate) fn sequence_options() -> heifer::Options {
    heifer::Options::new()
        .with_max_threads(2)
        .with_max_pixels(MAX_CANVAS as u64 / 4)
}

fn animated_avif(mut input: Input) -> Result<Option<Animation>, String> {
    let Some(info) = heifer::read_sequence_reader(&mut input).map_err(error)? else {
        return Ok(None);
    };
    if info.frames.len() < 2 {
        return Ok(None);
    }
    check_size(info.width, info.height)?;
    super::still::check_animation_poster(&mut input)?;
    // SequenceReader streams samples, reorders frames and applies edit
    // lists. Finite repeats are already represented in the frame timings.
    let mut decoder =
        heifer::decode_sequence_reader_with_options(input, &sequence_options()).map_err(error)?;
    if decoder.len() != info.frames.len() {
        return Err("Invalid AVIF animation timing.".into());
    }
    let plays = if info.repeats_forever { 0 } else { 1 };
    let mut frames = info.frames.into_iter();
    let mut initial = info.start_delay;
    let next = move || {
        let Some(frame) = frames.next() else {
            return Ok(None);
        };
        let delay = Duration::try_from_secs_f64(frame.duration + std::mem::take(&mut initial))
            .map_err(error)?;
        let decoded = decoder
            .next()
            .ok_or("Missing AVIF frame.")?
            .map_err(error)?;
        let image = sequence_image(decoded)?;
        Ok(Some(Frame { image, delay }))
    };
    Ok(Some(Animation {
        plays,
        next: Box::new(next),
    }))
}

fn animated_webp(mut input: Input) -> Result<Option<Animation>, String> {
    let profile = crate::color::embedded(&mut input);
    let cancel = crate::Cancellation::default();
    let mut reader = image_webp::WebPDecoder::new(input).map_err(error)?;
    if !reader.is_animated() || reader.num_frames() < 2 {
        return Ok(None);
    }
    let (w, h) = reader.dimensions();
    check_size(w, h)?;
    let tag = webp::tag(&mut reader);
    let len = reader.output_buffer_size().ok_or("Invalid WebP size.")?;
    let plays = match reader.loop_count() {
        image_webp::LoopCount::Forever => 0,
        image_webp::LoopCount::Times(n) => u32::from(n.get()),
    };
    let mut remaining = reader.num_frames();
    let next = move || {
        if remaining == 0 {
            return Ok(None);
        }
        remaining -= 1;
        let mut image = Image::blank(w, h)?;
        let bytes = &mut image.pixels;
        let ms = reader
            .read_frame(bytes.get_mut(..len).ok_or("Invalid WebP layout.")?)
            .map_err(error)?;
        webp::convert(bytes, len, reader.has_alpha())?;
        if let Some(transform) = &profile {
            transform.apply(bytes, &cancel)?;
        }
        Ok(Some(Frame {
            image: orientation::apply(image, tag)?,
            delay: Duration::from_millis(ms.into()),
        }))
    };
    Ok(Some(Animation {
        plays,
        next: Box::new(next),
    }))
}

fn apng(mut input: Input) -> Result<Option<Animation>, String> {
    let profile = crate::color::embedded(&mut input);
    let cancel = crate::Cancellation::default();
    let tag = orientation::read(&mut input).unwrap_or(1);
    input.rewind().map_err(error)?;
    let mut decoder = png::Decoder::new_with_limits(input, png::Limits { bytes: 32 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(error)?;
    let info = reader.info();
    let Some(control) = info.animation_control else {
        return Ok(None);
    };
    let (w, h) = info.size();
    check_size(w, h)?;
    // No fcTL before IDAT means the default image is a separate poster.
    if info.frame_control.is_none() {
        reader.next_frame_info().map_err(error)?;
    } else if control.num_frames == 1 {
        return Ok(None);
    }
    let mut canvas = Canvas::new(w, h)?;
    let mut remaining = control.num_frames;
    let next = move || {
        if remaining == 0 {
            return Ok(None);
        }
        remaining -= 1;
        let out = reader.next_frame(&mut canvas.raw).map_err(error)?;
        let info = reader.info();
        let fc = info.frame_control.ok_or("Missing APNG frame control.")?;
        // Adam7 passes expand with the original canvas stride. Noninterlaced
        // frames have rows packed to the current rectangle.
        let stride = if info.interlaced {
            w as usize * out.color_type.samples()
        } else {
            out.line_size
        };
        let mut frame = canvas.compose(fc, Source::Png(out.color_type), stride)?;
        if let Some(transform) = &profile {
            transform.apply(&mut frame.image.pixels, &cancel)?;
        }
        frame.image = orientation::apply(frame.image, tag)?;
        Ok(Some(frame))
    };
    let plays = if control.num_frames == 1 {
        1
    } else {
        control.num_plays
    };
    Ok(Some(Animation {
        plays,
        next: Box::new(next),
    }))
}

fn animated_gif(mut input: Input) -> Result<Option<Animation>, String> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    opts.check_frame_consistency(true);
    opts.set_memory_limit(gif::MemoryLimit::Bytes(
        (MAX_CANVAS as u64).try_into().unwrap(),
    ));
    // GIF has no frame count. Skip the compressed subblocks of frame one
    // and look for a second descriptor before allocating playback buffers.
    {
        let mut metadata = opts.clone();
        metadata.skip_frame_decoding(true);
        let mut probe = metadata.read_info(&mut input).map_err(error)?;
        for _ in 0..2 {
            if probe.next_frame_info().map_err(error)?.is_none() {
                return Ok(None);
            }
        }
    }
    input.rewind().map_err(error)?;
    let mut reader = opts.read_info(input).map_err(error)?;
    let (w, h) = (u32::from(reader.width()), u32::from(reader.height()));
    check_size(w, h)?;
    let mut canvas = Canvas::new(w, h)?;
    // GIF counts *repetitions* after the first pass. Without a loop
    // extension gif reports Finite(0), which means play the sequence once.
    let plays = match reader.repeat() {
        gif::Repeat::Infinite => 0,
        gif::Repeat::Finite(n) => u32::from(n) + 1,
    };
    let next = move || {
        if reader.next_frame_info().map_err(error)?.is_none() {
            return Ok(None);
        }
        gif_frame(&mut reader, &mut canvas).map(Some)
    };
    Ok(Some(Animation {
        plays,
        next: Box::new(next),
    }))
}

fn gif_frame(reader: &mut gif::Decoder<Input>, canvas: &mut Canvas) -> Result<Frame, String> {
    let f = reader
        .current_frame_info()
        .ok_or("Missing GIF descriptor.")?;
    let fc = FrameControl {
        width: f.width.into(),
        height: f.height.into(),
        x_offset: f.left.into(),
        y_offset: f.top.into(),
        delay_num: f.delay,
        delay_den: 100,
        blend_op: BlendOp::Over,
        dispose_op: match f.dispose {
            gif::DisposalMethod::Background => DisposeOp::Background,
            gif::DisposalMethod::Previous => DisposeOp::Previous,
            gif::DisposalMethod::Keep | gif::DisposalMethod::Any => DisposeOp::None,
        },
        ..Default::default()
    };
    let len = Image::byte_len(fc.width, fc.height)?;
    let buf = canvas.raw.get_mut(..len).ok_or("Invalid GIF rectangle.")?;
    reader.read_into_buffer(buf).map_err(error)?;
    canvas.compose(fc, Source::Gif, fc.width as usize * 4)
}

#[derive(Clone, Copy)]
enum Source {
    Gif,
    Png(ColorType),
}

/// Fixed storage across the entire cycle. The background is always the
/// post-disposal state, so Previous needs no separate snapshot.
struct Canvas {
    background: Image,
    raw: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Result<Self, String> {
        Ok(Self {
            background: Image::blank(w, h)?,
            raw: Image::blank(w, h)?.pixels,
        })
    }

    fn compose(
        &mut self,
        fc: FrameControl,
        source: Source,
        stride: usize,
    ) -> Result<Frame, String> {
        let bg = &mut self.background;
        if fc.width == 0
            || fc.height == 0
            || fc.x_offset.saturating_add(fc.width) > bg.width
            || fc.y_offset.saturating_add(fc.height) > bg.height
        {
            return Err("Invalid animation rectangle.".into());
        }
        let mut image = Image::blank(bg.width, bg.height)?;
        if (fc.width, fc.height) != (bg.width, bg.height) {
            image.pixels.copy_from_slice(&bg.pixels);
        }
        let width = fc.width as usize;
        let bytes = width
            * match source {
                Source::Gif => 4,
                Source::Png(kind) => kind.samples(),
            };
        for y in 0..fc.height as usize {
            let start = ((fc.y_offset as usize + y) * bg.width as usize + fc.x_offset as usize) * 4;
            let prior = &mut bg.pixels[start..start + width * 4];
            let dest = &mut image.pixels[start..start + width * 4];
            let data = &self.raw[y * stride..y * stride + bytes];
            match source {
                Source::Gif => {
                    // GIF palette entries are either opaque or transparent.
                    for ((out, &[r, g, b, a]), &under) in dest
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(data.as_chunks::<4>().0)
                        .zip(prior.as_chunks::<4>().0)
                    {
                        *out = if a == 0 { under } else { [b, g, r, 255] };
                    }
                }
                Source::Png(kind) => {
                    if !super::png::row(dest, data, kind) {
                        return Err("Invalid animation color layout.".into());
                    }
                    if fc.blend_op == BlendOp::Over {
                        for (pixel, under) in dest
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(prior.as_chunks::<4>().0)
                        {
                            let inverse = 255 - u16::from(pixel[3]);
                            if inverse != 0 {
                                for (out, &v) in pixel.iter_mut().zip(under) {
                                    *out += ((u16::from(v) * inverse + 127) / 255) as u8;
                                }
                            }
                        }
                    }
                }
            }
            match fc.dispose_op {
                DisposeOp::None => prior.copy_from_slice(dest),
                DisposeOp::Background => prior.fill(0),
                DisposeOp::Previous => {}
            }
        }
        let den = if fc.delay_den == 0 { 100 } else { fc.delay_den };
        Ok(Frame {
            image,
            delay: Duration::from_nanos(u64::from(fc.delay_num) * 1_000_000_000 / u64::from(den)),
        })
    }
}
