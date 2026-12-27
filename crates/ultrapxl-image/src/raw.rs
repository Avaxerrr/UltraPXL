//! Optional, demand-loaded camera RAW development. A camera preview is never
//! returned from the full-detail path or substituted for an unsupported RAW.
use super::{Cancellation, Image, camera_raw, engine::Request, orientation};
use std::path::Path;
use zune_jpeg::{
    JpegDecoder, JpegScale,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

mod native;

// LibRaw also needs temporary sensor, demosaic and RGB storage. This limit
// applies before unpacking, independently of the viewer's BGRA budget.
const MAX_SENSOR_PIXELS: u64 = 64 * 1024 * 1024;
/// Upper bound for one decoded camera JPEG, used by the preload budget.
pub const MAX_PREVIEW_BYTES: usize = 32 << 20;

fn open<'a>(
    path: &Path,
    cancel: &'a Cancellation,
    develop: bool,
) -> Result<Option<native::Context<'a>>, String> {
    if !cancel.current() || !camera_raw(path) {
        return Ok(None);
    }
    if path.metadata().map_err(|e| e.to_string())?.len() > 512 << 20 {
        return Err("RAW file exceeds the 512 MiB encoded size limit.".into());
    }
    let Some(ctx) = native::Context::open(path, cancel, develop) else {
        return Ok(None);
    };
    if ctx.pixels() > MAX_SENSOR_PIXELS {
        return Err("RAW sensor exceeds the development memory limit.".into());
    }
    Ok(Some(ctx))
}

/// Extract the embedded JPEG if present. The result may differ from the
/// developed frame in size, crop and color. It is suitable for browsing only.
pub fn raw_preview(path: &Path, cancel: &Cancellation) -> Option<Image> {
    let ctx = open(path, cancel, false).ok()??;
    let (_, _, flip) = ctx.dimensions();
    let thumb = ctx.preview()?;
    if !thumb.is_jpeg() {
        return None;
    }
    preview_jpeg(thumb.bytes(), flip, cancel)
}

fn preview_jpeg(bytes: &[u8], flip: i32, cancel: &Cancellation) -> Option<Image> {
    if bytes.len() > 16 << 20 || !cancel.current() {
        return None;
    }
    let options = DecoderOptions::default()
        .set_max_width(16384)
        .set_max_height(16384)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut jpeg = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let token = cancel.clone();
    jpeg.set_cancel(move || !token.current());
    jpeg.decode_headers().ok()?;
    // Some cameras embed a full-resolution JPEG. Reduce the IDCT for these
    // temporary frames so the preview cannot rival the RAW in memory usage.
    let image = if jpeg.output_buffer_size()? > MAX_PREVIEW_BYTES {
        let scale = [JpegScale::Half, JpegScale::Quarter, JpegScale::Eighth]
            .into_iter()
            .find(|&s| {
                jpeg.scaled_output_buffer_size(s)
                    .is_some_and(|n| n <= MAX_PREVIEW_BYTES)
            })?;
        let (w, h) = jpeg.scaled_dimensions(scale)?;
        let mut frame = Image::blank(w as u32, h as u32).ok()?;
        jpeg.decode_scaled_into(scale, &mut frame.pixels).ok()?;
        frame
    } else {
        let info = jpeg.info()?;
        let mut frame = Image::blank(info.width.into(), info.height.into()).ok()?;
        jpeg.decode_into(&mut frame.pixels).ok()?;
        frame
    };
    // Map dcraw's flip bitfield to the corresponding EXIF orientation.
    let tag = [1, 2, 4, 3, 5, 8, 6, 7][(flip & 7) as usize];
    let image = orientation::apply(image, tag).ok()?;
    cancel.current().then_some(image)
}

// can_open_large checks eight times this amount against physical and
// commit headroom. Allow 32 bytes per sensor pixel for LibRaw and retain
// 1.25 GiB for the active photo, graphics and other allocations.
fn prediction_budget(pixels: u64) -> u64 {
    (160 << 20) + pixels * 4
}

pub(super) fn try_decode(
    path: &Path,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    prediction: bool,
    mut gpu: bool,
) -> Result<Option<(Image, &'static str)>, String> {
    let (output, backend) = loop {
        if prediction && !super::can_open_large(prediction_budget(0)) {
            return Err("Insufficient memory for background RAW development.".into());
        }
        let Some(ctx) = open(path, request.cancel, true)? else {
            request.check()?;
            return Ok(None); // Allow the Windows RAW decoder to try.
        };
        if prediction && !super::can_open_large(prediction_budget(ctx.pixels())) {
            return Err("Insufficient memory for background RAW development.".into());
        }
        let (w, h, flip) = ctx.dimensions();
        let (w, h) = if flip & 4 == 0 { (w, h) } else { (h, w) };
        request.reserve(w, h)?;
        let result = ctx.develop(gpu);
        request.check()?;
        match result {
            Ok(pair) => break pair,
            // The damaged context has already been dropped. Re-run all size,
            // admission and cancellation checks before a single fresh CPU decode.
            Err(native::Failure::RetryCpu) if gpu => gpu = false,
            Err(_) => return Err("LibRaw could not develop this camera file.".into()),
        }
    };
    let (width, height, channels) = output.bitmap().ok_or("Unsupported RAW output layout.")?;
    request.reserve(width, height)?;
    let count = width as usize * height as usize;
    let pixels = bgra(output.bytes(), channels, count, request.cancel)?;
    Ok(Some((
        Image {
            width,
            height,
            pixels,
        },
        backend,
    )))
}

// Reserve the complete frame once, then initialize it as we convert. A blank
// intermediate would write up to 256 MiB of zeros just to overwrite them.
fn bgra(
    input: &[u8],
    channels: usize,
    count: usize,
    cancel: &Cancellation,
) -> Result<Vec<u8>, String> {
    if !matches!(channels, 1 | 3) || input.len() != count * channels {
        return Err("Unexpected RAW output length.".into());
    }
    let mut pixels = Vec::<[u8; 4]>::new();
    pixels
        .try_reserve_exact(count)
        .map_err(|_| "Insufficient memory to open this image.")?;
    for src in input.chunks(8192 * channels) {
        if !cancel.current() {
            return Err("Decode superseded.".into());
        }
        if channels == 3 {
            pixels.extend(
                src.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[r, g, b]| [b, g, r, 255]),
            );
        } else {
            pixels.extend(src.iter().map(|&v| [v, v, v, 255]));
        }
    }
    Ok(pixels.into_flattened())
}

#[cfg(test)]
mod tests;
