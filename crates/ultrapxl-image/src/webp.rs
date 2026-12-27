//! Windows WebP extensions are optional. Keep WebP support self-contained.

use super::{Image, engine::Request, orientation};
use image_webp::WebPDecoder;
use std::io::{BufRead, Seek};

pub(super) fn decode(
    input: impl BufRead + Seek,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<(Image, u16), String> {
    let mut decoder = WebPDecoder::new(input).map_err(|e| e.to_string())?;
    let tag = tag(&mut decoder);
    let (width, height) = decoder.dimensions();
    let mut image = request.allocate(width, height)?;
    let len = decoder.output_buffer_size().ok_or("Invalid WebP size.")?;
    let bytes = &mut image.pixels;
    decoder
        .read_image(bytes.get_mut(..len).ok_or("Invalid WebP layout.")?)
        .map_err(|e| e.to_string())?;
    request.check()?;
    convert(bytes, len, decoder.has_alpha())?;
    Ok((image, tag))
}

pub(super) fn tag(decoder: &mut WebPDecoder<impl BufRead + Seek>) -> u16 {
    decoder.set_memory_limit(orientation::METADATA_LIMIT);
    decoder
        .exif_metadata()
        .ok()
        .flatten()
        .and_then(|data| {
            let mut payload = data.strip_prefix(b"Exif\0\0").unwrap_or(&data);
            orientation::tiff(&mut payload)
        })
        .unwrap_or(1)
}

pub(super) fn convert(bytes: &mut [u8], len: usize, alpha: bool) -> Result<(), String> {
    if alpha {
        super::premultiply_rgba(bytes);
    } else {
        if len != bytes.len() / 4 * 3 {
            return Err("Invalid WebP layout.".into());
        }
        expand_rgb(bytes);
    }
    Ok(())
}

// Each four-pixel group must be fully read before any overlapping output
// is written. Work backwards so expansion cannot overwrite the next group.
fn expand_rgb(bytes: &mut [u8]) {
    let mut i = bytes.len() / 4;
    // The output tail starts beyond the remaining RGB input. Convert
    // disjoint blocks there, working backwards until only a small prefix remains.
    while i >= 64 {
        let count = i / 64 * 16;
        let start = i - count;
        let (src, dst) = bytes.split_at_mut(start * 4);
        super::frame::expand_triplets::<true>(&src[start * 3..i * 3], &mut dst[..count * 4]);
        i = start;
    }
    while i >= 4 {
        i -= 4;
        let mut bgra = [[0u8; 4]; 4];
        for (pixel, &[r, g, b]) in bgra.iter_mut().zip(bytes[3 * i..][..12].as_chunks::<3>().0) {
            *pixel = [b, g, r, 255];
        }
        bytes[4 * i..][..16].copy_from_slice(bgra.as_flattened());
    }
    for n in (0..i).rev() {
        let [r, g, b] = *bytes[n * 3..].first_chunk::<3>().unwrap();
        bytes[n * 4..][..4].copy_from_slice(&[b, g, r, 255]);
    }
}

#[test]
fn rgb_expansion_preserves_odd_tails() {
    for count in (0..260).chain([1023, 1024, 1025, 4097]) {
        let mut bytes: Vec<_> = (0..count * 4).map(|i| (i % 251) as u8).collect();
        let expected: Vec<_> = bytes[..count * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [b, g, r, 255])
            .collect();
        expand_rgb(&mut bytes);
        assert_eq!(bytes, expected);
    }
}
