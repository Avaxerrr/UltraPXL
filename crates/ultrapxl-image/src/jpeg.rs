//! Bounded, full-size YCbCr JPEG decoding straight into opaque BGRA8.
use super::{Image, engine::Request};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
};
use zune_jpeg::{
    JpegDecoder, SampleRatios,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

// A contiguous input was substantially faster than a streaming reader. Keep
// the temporary compressed copy bounded, including on the prediction lanes.
const ENCODED_LIMIT: u64 = 16 << 20;

fn decoder(bytes: &[u8]) -> JpegDecoder<ZCursor<&[u8]>> {
    let options = DecoderOptions::default()
        .set_max_width(16_384)
        .set_max_height(16_384)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    JpegDecoder::new_with_options(ZCursor::new(bytes), options)
}

fn header(input: &mut JpegDecoder<ZCursor<&[u8]>>) -> Option<(u32, u32)> {
    input.decode_headers().ok()?;
    if input.input_colorspace() != Some(ColorSpace::YCbCr) {
        return None;
    }
    let info = input.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if u64::from(w) * u64::from(h) * 4 > super::MAX_BYTES
        || info.components != 3
        || !matches!(
            info.sample_ratio,
            SampleRatios::None | SampleRatios::HV | SampleRatios::H | SampleRatios::V
        )
        || input.output_buffer_size()? != Image::byte_len(w, h).ok()?
    {
        return None;
    }
    Some((w, h))
}

/// Exact grid for the supported three-component fast path. Do not
/// assume 4:2:0 for 4:4:4 or portrait images.
pub(super) fn edit_grid(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut input = decoder(bytes);
    header(&mut input)?;
    match input.info()?.sample_ratio {
        SampleRatios::None => Some((8, 8)),
        SampleRatios::H => Some((16, 8)),
        SampleRatios::V => Some((8, 16)),
        SampleRatios::HV => Some((16, 16)),
        _ => None,
    }
}

pub(super) fn decode(
    reader: &mut BufReader<File>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Option<Image>, String> {
    let Ok(meta) = reader.get_ref().metadata() else {
        return Ok(None);
    };
    if meta.len() > ENCODED_LIMIT {
        return Ok(None);
    }
    // Probe only the first buffered bytes. Declining a prediction must not
    // pull the rest of a large file into memory or start pixel decoding.
    let head = reader.fill_buf().map_err(|e| e.to_string())?;
    let Some((w, h)) = header(&mut decoder(head)) else {
        return Ok(None);
    };
    request.reserve(w, h)?;
    let len = meta.len() as usize;
    let mut encoded = Vec::new();
    if encoded.try_reserve_exact(len).is_err() {
        return Ok(None);
    }
    encoded.resize(len, 0);
    reader.read_exact(&mut encoded).map_err(|e| e.to_string())?;
    request.check()?;
    let mut jpeg = decoder(&encoded);
    let token = request.cancel.clone();
    jpeg.set_cancel(move || !token.current());
    if header(&mut jpeg) != Some((w, h)) {
        return Ok(None);
    }
    let mut image = request.allocate(w, h)?;
    if jpeg.decode_into(&mut image.pixels).is_err() {
        request.check()?;
        return Ok(None);
    }
    Ok(Some(image))
}
