//! Windows WebP extensions are optional. Keep WebP support self-contained.

use super::{Image, orientation};
use image_webp::WebPDecoder;
use std::io::{BufRead, Seek};

pub(super) fn decode(
    input: impl BufRead + Seek,
    admit: impl FnOnce(usize) -> bool,
) -> Result<(Image, u16), String> {
    let mut decoder = WebPDecoder::new(input).map_err(|e| e.to_string())?;
    decoder.set_memory_limit(orientation::METADATA_LIMIT);
    let tag = decoder
        .exif_metadata()
        .ok()
        .flatten()
        .and_then(|data| {
            let mut payload = data.strip_prefix(b"Exif\0\0").unwrap_or(&data);
            orientation::tiff(&mut payload)
        })
        .unwrap_or(1);
    let (width, height) = decoder.dimensions();
    let mut image = Image::admitted(width, height, admit)?;
    let len = decoder.output_buffer_size().ok_or("Invalid WebP size.")?;
    let bytes = &mut image.pixels;
    decoder
        .read_image(bytes.get_mut(..len).ok_or("Invalid WebP layout.")?)
        .map_err(|e| e.to_string())?;
    if decoder.has_alpha() {
        for rgba in bytes.as_chunks_mut::<4>().0 {
            let premultiply = |v: u8| ((u16::from(v) * u16::from(rgba[3]) + 127) / 255) as u8;
            let color = [
                premultiply(rgba[2]),
                premultiply(rgba[1]),
                premultiply(rgba[0]),
                rgba[3],
            ];
            *rgba = color;
        }
    } else {
        // Expand RGB to BGRA backwards so unread input is never overwritten.
        for i in (0..len / 3).rev() {
            let color = [bytes[3 * i + 2], bytes[3 * i + 1], bytes[3 * i], 255];
            bytes[4 * i..4 * i + 4].copy_from_slice(&color);
        }
    }
    Ok((image, tag))
}
