//! HEIF unci v0 with individually compressed tiles or row-sized segments.
//! Work one unit at a time so the planar input never needs a second full frame.
use super::{HeifFile, INVALID, Image, Read, Request, UNSUPPORTED, inflate};

pub(super) fn decode(
    file: &HeifFile<'_>,
    source: &mut impl Read,
    (zlib, mode): (bool, u8),
    index: &[u8],
    request: &Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    let id = file.primary_id;
    let (w, h) = file.image_size(id).map_err(|_| INVALID)?.ok_or(INVALID)?;
    let config = file
        .uncompressed_config(id)
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    let desc = file
        .component_descriptions(id)
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    // Restrict this path to tightly packed, unsigned planar R/G/B. The regular
    // decoder handles non-segmented images in other component layouts.
    if config.components.len() != 3
        || config.components.iter().enumerate().any(|(i, c)| {
            c.bit_depth != 8
                || c.align_size > 1
                || c.format != 0
                || desc
                    .components
                    .get(usize::from(c.index))
                    .map(|d| d.component_type)
                    != Some(i as u16 + 4)
        })
        || config.interleave != 0
        || config.sampling != 0
        || config.block_size != 0
        || config.pixel_size != 0
        || config.row_align_size != 0
        || config.tile_align_size != 0
    {
        return Err(UNSUPPORTED.into());
    }
    let (cols, rows) = (config.columns, config.rows);
    if cols == 0 || rows == 0 || !w.is_multiple_of(cols) || !h.is_multiple_of(rows) {
        return Err(INVALID.into());
    }
    let count = match mode {
        2 => cols * rows,
        3 if cols == 1 && rows == 1 => h,
        _ => return Err(UNSUPPORTED.into()),
    };
    // Contiguous units, implicit offsets, explicit big-endian sizes.
    if index.len() < 9
        || index[..4] != [0; 4]
        || index[4] & 0xe3 != 0
        || index[5..9] != count.to_be_bytes()
    {
        return Err(INVALID.into());
    }
    let &stride = [1, 2, 3, 4, 8]
        .get(usize::from(index[4] >> 2))
        .ok_or(INVALID)?;
    let sizes = &index[9..];
    if sizes.len() != stride * count as usize {
        return Err(INVALID.into());
    }
    let (w_px, h_px) = (w as usize, h as usize);
    let unit_len = w_px * h_px * 3 / count as usize;
    if unit_len > 16 << 20 {
        return Err(UNSUPPORTED.into());
    }
    let mut unit = vec![0; unit_len];
    let mut image = Image::blank(w, h)?;
    let pixels = image.pixels.as_chunks_mut::<4>().0;
    let (tw, th) = ((w / cols) as usize, (h / rows) as usize);
    let area = tw * th;
    for (i, size) in sizes.chunks_exact(stride).enumerate() {
        let bytes = size.iter().fold(0u64, |n, &b| (n << 8) | u64::from(b));
        let mut encoded = source.by_ref().take(bytes);
        inflate(&mut encoded, zlib, &mut unit, request)?;
        if encoded.limit() != 0 {
            return Err(INVALID.into());
        }
        let tile = if mode == 2 { i } else { 0 };
        let left = tile % cols as usize * tw;
        let top = tile / cols as usize * th;
        // Row-sized compressed units slice the entire planar stream. One
        // unit can end in a different plane than the one in which it began.
        let base = if mode == 3 { i * unit_len } else { 0 };
        for (row, line) in unit.chunks_exact(tw).enumerate() {
            let start = base + row * tw;
            let y = top + (start % area) / tw;
            let channel = 2 - start / area;
            let offset = y * w_px + left;
            for (pixel, &v) in pixels[offset..offset + tw].iter_mut().zip(line) {
                pixel[channel] = v;
                pixel[3] = 255;
            }
        }
    }
    Ok(image)
}
