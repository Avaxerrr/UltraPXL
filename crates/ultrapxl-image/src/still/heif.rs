//! Alternate primary items that heifer's header probe does not implement.
//! Read the container's pitm/iloc/ipma associations, never scan for JPEG markers
//! (there may be a thumbnail or an entirely different image in the same file).
pub(super) mod hdr;
mod segmented;

use super::{Image, Request, premultiply_rgba};
use crate::{color, orientation};
use flate2::{Decompress, FlushDecompress, Status};
use heifer_isobmff::{
    HeifFile,
    boxes::{ConstructionMethod, Property},
    read_box_header,
};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

const INVALID: &str = "Invalid or incomplete HEIF primary image.";
const UNSUPPORTED: &str = "Unsupported HEIF primary image layout.";
const CHUNK: usize = 256 << 10;

type Input = BufReader<File>;

// Build a metadata-only view for heifer-isobmff. Absolute file extents still
// refer to the original file. This keeps large mdat boxes off the heap while
// probing dimensions and waiting for the scheduler's admission decision.
fn headers(reader: &mut Input, len: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut offset = 0;
    for _ in 0..1024 {
        let mut head = [0; 32];
        let remaining = len - offset;
        let n = remaining.min(head.len() as u64) as usize;
        reader.seek(SeekFrom::Start(offset)).map_err(|_| INVALID)?;
        reader.read_exact(&mut head[..n]).map_err(|_| INVALID)?;
        let header = read_box_header(&head[..n]).map_err(|_| INVALID)?;
        let size = header.size.unwrap_or(remaining);
        if size > remaining {
            return Err(INVALID.into());
        }
        if matches!(&header.box_type.0, b"ftyp" | b"meta") {
            if size > (8 << 20) - out.len() as u64 {
                return Err("HEIF metadata exceeds the 8 MiB fallback limit.".into());
            }
            let start = out.len();
            out.resize(start + size as usize, 0);
            reader.seek(SeekFrom::Start(offset)).map_err(|_| INVALID)?;
            reader.read_exact(&mut out[start..]).map_err(|_| INVALID)?;
            if header.box_type.0 == *b"meta" {
                return Ok(out);
            }
        }
        offset += size;
    }
    Err(INVALID.into())
}

// SequenceReader yields coded tracks, not the primary item's profile or
// spatial transforms. Retain a managed still instead of switching appearance.
pub(crate) fn check_animation_poster(reader: &mut Input) -> Result<(), String> {
    use heifer_isobmff::boxes::ColorInfo;
    let info = heifer::read_info_reader(&mut *reader).map_err(|e| e.to_string())?;
    if !info.has_primary_image {
        return Ok(());
    }
    let unsupported =
        "Showing the AVIF still. Animation cannot preserve this profile or orientation.";
    let bytes = headers(
        reader,
        reader.get_ref().metadata().map_err(|_| INVALID)?.len(),
    )?;
    let file = HeifFile::parse(&bytes).map_err(|_| INVALID)?;
    let id = file.primary_id;
    if info.bit_depth != 8 || file.icc_profile(id).map_err(|_| INVALID)?.is_some() {
        return Err(unsupported.into());
    }
    for p in file.item_properties(id).map_err(|_| INVALID)? {
        match p {
            Property::Color(ColorInfo::Nclx {
                primaries: 1 | 2,
                transfer: 1 | 2 | 13,
                ..
            })
            | Property::Rotation(0) => {}
            Property::Color(_)
            | Property::Rotation(_)
            | Property::Mirror(_)
            | Property::CleanAperture { .. } => return Err(unsupported.into()),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn decode(
    mut reader: Input,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    error: heifer::ReadError,
) -> Result<(Image, &'static str), String> {
    if !matches!(
        error,
        heifer::ReadError::Heif(heifer::Error::Unsupported(_) | heifer::Error::Invalid(_))
    ) {
        return Err(error.to_string());
    }
    request.check()?;
    let len = reader.get_ref().metadata().map_err(|_| INVALID)?.len();
    let meta = headers(&mut reader, len)?;
    let file = HeifFile::parse(&meta).map_err(|_| INVALID)?;
    let item = file.primary_item().map_err(|_| INVALID)?;
    let jpeg = match &item.item_type.0 {
        b"jpeg" => true,
        b"unci" => false,
        _ => return Err(error.to_string()),
    };
    let (w, h) = file
        .image_size(item.id)
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    let location = item.location.as_ref().ok_or(INVALID)?;
    let [extent] = location.extents.as_slice() else {
        return Err(UNSUPPORTED.into());
    };
    if location.construction_method != ConstructionMethod::File
        || !file.auxiliary_items(item.id).is_empty()
    {
        return Err(UNSUPPORTED.into());
    }
    let remaining = len.checked_sub(extent.offset).ok_or(INVALID)?;
    let size = if extent.length == 0 {
        remaining
    } else {
        extent.length
    };
    if size == 0 || size > remaining {
        return Err(INVALID.into());
    }

    // ISO/IEC 23001-17 short-form uncC profiles use packed 8-bit components.
    let mut profile = None;
    let mut compression = None;
    let mut index = None;
    let mut transforms = Vec::new();
    let mut output = (w, h);
    for association in item.properties.iter().filter(|a| a.index != 0) {
        let p = file
            .properties
            .get(usize::from(association.index) - 1)
            .ok_or(INVALID)?;
        match p {
            Property::Rotation(q) => {
                transforms.push([1, 8, 3, 6][usize::from(*q)]);
                if q % 2 != 0 {
                    output = (output.1, output.0);
                }
            }
            Property::Mirror(vertical) => transforms.push(if *vertical { 4 } else { 2 }),
            Property::CleanAperture { .. } => return Err(UNSUPPORTED.into()),
            Property::UncompressedConfig(config)
                if !jpeg && config.version == 1 && profile.is_none() =>
            {
                let code = config.profile.to_be_bytes();
                if !matches!(&code, b"rgb3" | b"rgba" | b"abgr") {
                    return Err(UNSUPPORTED.into());
                }
                profile = Some(code);
            }
            Property::UncompressedConfig(c) if !jpeg && c.version == 0 => {}
            Property::UncompressedConfig(_) => return Err(error.to_string()),
            Property::Unknown(t, data) if t.0 == *b"icef" && !jpeg && index.is_none() => {
                index = Some(data.as_slice());
            }
            Property::Unknown(t, data) if t.0 == *b"cmpC" => {
                if jpeg || compression.is_some() || data.len() != 9 || data[..4] != [0; 4] {
                    return Err(UNSUPPORTED.into());
                }
                compression = Some((
                    match &data[4..8] {
                        b"zlib" => true,
                        b"defl" => false,
                        _ => return Err(UNSUPPORTED.into()),
                    },
                    data[8],
                ));
            }
            Property::Unknown(..) if association.essential => return Err(UNSUPPORTED.into()),
            _ => {}
        }
    }
    if transforms.len() > 2 {
        return Err(UNSUPPORTED.into());
    }
    request.reserve(output.0, output.1)?;
    reader
        .seek(SeekFrom::Start(extent.offset))
        .map_err(|_| INVALID)?;
    let mut source = reader.take(size);
    let mut image = if jpeg {
        jpeg_item(&mut source, size, (w, h), request)?
    } else if let Some(fmt) = profile {
        if index.is_some() {
            return Err(UNSUPPORTED.into());
        }
        let mut frame = Image::blank(w, h)?;
        packed(
            &mut source,
            fmt,
            compression.map(|c| c.0),
            &mut frame.pixels,
            request,
        )?;
        frame
    } else if let (Some(compression), Some(index)) = (compression, index) {
        segmented::decode(&file, &mut source, compression, index, request)?
    } else {
        return Err(error.to_string());
    };
    if source.limit() != 0 {
        return Err(INVALID.into());
    }
    if let Ok(Some(icc)) = file.icc_profile(item.id)
        && icc.len() <= color::MAX_PROFILE
        && let Ok(Some(transform)) = color::Transform::source(icc)
    {
        transform.apply(&mut image.pixels, request.cancel)?;
    }
    for tag in transforms {
        request.check()?;
        image = orientation::apply(image, tag)?;
    }
    Ok((image, if jpeg { "heif-jpeg" } else { "heif-unci" }))
}

fn jpeg_item(
    reader: &mut impl Read,
    size: u64,
    (w, h): (u32, u32),
    request: &Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    if size > 64 << 20 {
        return Err("HEIF JPEG item exceeds 64 MiB.".into());
    }
    let mut encoded = vec![0; size as usize];
    for chunk in encoded.chunks_mut(CHUNK) {
        request.check()?;
        reader.read_exact(chunk).map_err(|_| INVALID)?;
    }
    let options = DecoderOptions::default()
        .set_max_width(w as usize)
        .set_max_height(h as usize)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut jpeg = JpegDecoder::new_with_options(ZCursor::new(encoded.as_slice()), options);
    let token = request.cancel.clone();
    jpeg.set_cancel(move || !token.current());
    jpeg.decode_headers().map_err(|e| e.to_string())?;
    let info = jpeg.info().ok_or(INVALID)?;
    if (u32::from(info.width), u32::from(info.height)) != (w, h)
        || jpeg.output_buffer_size() != Some(Image::byte_len(w, h)?)
    {
        return Err(INVALID.into());
    }
    let mut frame = Image::blank(w, h)?;
    jpeg.decode_into(&mut frame.pixels)
        .map_err(|e| e.to_string())?;
    Ok(frame)
}

fn packed(
    reader: &mut impl Read,
    fmt: [u8; 4],
    compression: Option<bool>,
    pixels: &mut [u8],
    request: &Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<(), String> {
    let count = pixels.len() / 4;
    let data = match &fmt {
        b"rgb3" => &mut pixels[..count * 3],
        b"rgba" | b"abgr" => &mut pixels[..],
        _ => return Err(UNSUPPORTED.into()),
    };
    if let Some(zlib) = compression {
        inflate(reader, zlib, data, request)?;
    } else {
        for chunk in data.chunks_mut(CHUNK) {
            request.check()?;
            reader.read_exact(chunk).map_err(|_| INVALID)?;
        }
    }
    if &fmt == b"rgb3" {
        for i in (0..count).rev() {
            if i % 65536 == 0 {
                request.check()?;
            }
            pixels.copy_within(i * 3..i * 3 + 3, i * 4);
            pixels[i * 4 + 3] = 255;
        }
    }
    for chunk in pixels.chunks_mut(CHUNK) {
        request.check()?;
        if &fmt == b"abgr" {
            for pixel in chunk.as_chunks_mut::<4>().0 {
                pixel.reverse();
            }
        }
        premultiply_rgba(chunk);
    }
    Ok(())
}

// Keep compressed input bounded and require an actual end-of-stream, including
// the zlib checksum. A full output buffer alone cannot detect truncated items.
fn inflate(
    reader: &mut impl Read,
    zlib: bool,
    pixels: &mut [u8],
    request: &Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<(), String> {
    let mut input = [0; 16384];
    let mut data = &input[..0];
    let mut decoder = Decompress::new(zlib);
    loop {
        request.check()?;
        if data.is_empty() {
            let n = reader.read(&mut input).map_err(|_| INVALID)?;
            data = &input[..n];
        }
        let offset = decoder.total_out() as usize;
        let mut extra = [0];
        let end = pixels.len().min(offset + CHUNK);
        let dst = if offset == end {
            &mut extra[..]
        } else {
            &mut pixels[offset..end]
        };
        let before = decoder.total_in();
        let status = decoder
            .decompress(data, dst, FlushDecompress::None)
            .map_err(|_| INVALID)?;
        let used = (decoder.total_in() - before) as usize;
        data = &data[used..];
        let written = decoder.total_out() as usize;
        if status == Status::StreamEnd && written == pixels.len() && data.is_empty() {
            return Ok(());
        }
        if status == Status::StreamEnd || written > pixels.len() || (used == 0 && written == offset)
        {
            return Err(INVALID.into());
        }
    }
}
