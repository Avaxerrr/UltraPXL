//! Read only the orientation entry in the main TIFF directory. Limit metadata
//! scanning so missing or malformed tags cannot turn into a second file pass.

use super::Image;
use std::io::{BufRead, Read, Seek};

pub(crate) const METADATA_LIMIT: usize = 1024 * 1024;

fn bytes<const N: usize>(input: &mut impl Read) -> Option<[u8; N]> {
    let mut buf = [0; N];
    input.read_exact(&mut buf).ok()?;
    Some(buf)
}

pub(crate) fn read(input: &mut (impl BufRead + Seek)) -> Option<u16> {
    let header = input.fill_buf().ok()?;
    if header.starts_with(b"II") || header.starts_with(b"MM") {
        return tiff(input);
    }
    let jpeg = header.starts_with(b"\xff\xd8");
    if !jpeg && !header.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    // Relative seeks within BufReader's buffer avoid a fresh disk read per
    // JPEG marker or PNG chunk, particularly for images without EXIF.
    let mut offset = if jpeg { 2 } else { 8 };
    input.seek_relative(offset).ok()?;
    for _ in 0..128 {
        if offset > METADATA_LIMIT as i64 {
            break;
        }
        if jpeg {
            let [0xff, marker] = bytes(input)? else {
                return None;
            };
            if matches!(marker, 0xda | 0xd9) {
                break;
            }
            let len = u16::from_be_bytes(bytes(input)?).checked_sub(2)?;
            let mut payload = input.take(u64::from(len));
            if marker == 0xe1 && len >= 6 && bytes::<6>(&mut payload)? == *b"Exif\0\0" {
                return tiff(&mut payload);
            }
            let remaining = payload.limit();
            input.seek_relative(remaining as i64).ok()?;
            offset += 4 + i64::from(len);
        } else {
            let len = u32::from_be_bytes(bytes(input)?) as u64;
            let kind = bytes::<4>(input)?;
            if kind == *b"eXIf" {
                return tiff(&mut input.take(len));
            }
            if kind == *b"IDAT" || kind == *b"IEND" {
                break;
            }
            offset += 12 + len as i64;
            if offset > METADATA_LIMIT as i64 {
                break;
            }
            input.seek_relative(4 + len as i64).ok()?;
        }
    }
    None
}

pub(crate) fn tiff(input: &mut impl Read) -> Option<u16> {
    let little = match &bytes(input)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = if little {
        u16::from_le_bytes
    } else {
        u16::from_be_bytes
    };
    let long = if little {
        u32::from_le_bytes
    } else {
        u32::from_be_bytes
    };
    if short(bytes(input)?) != 42 {
        return None;
    }
    let offset = long(bytes(input)?) as usize;
    if !(8..=METADATA_LIMIT).contains(&offset) {
        return None;
    }
    std::io::copy(&mut input.take((offset - 8) as u64), &mut std::io::sink()).ok()?;
    let count = short(bytes(input)?);
    for _ in 0..count.min(1024) {
        let entry = bytes::<12>(input)?;
        if short([entry[0], entry[1]]) == 274
            && short([entry[2], entry[3]]) == 3
            && long(entry[4..8].try_into().ok()?) == 1
        {
            return Some(short([entry[8], entry[9]]));
        }
    }
    None
}

pub(crate) fn apply(mut image: Image, tag: u16) -> Result<Image, String> {
    let width = image.width as usize;
    // Move entire pixels. Reversing a byte slice directly swaps the channels.
    let (pixels, _) = image.pixels.as_chunks_mut::<4>();
    match tag {
        2 => pixels.chunks_exact_mut(width).for_each(|row| row.reverse()),
        3 => pixels.reverse(),
        4 => {
            pixels.reverse();
            pixels.chunks_exact_mut(width).for_each(|row| row.reverse());
        }
        5..=8 => {
            let height = image.height as usize;
            let mut rotated = Image::blank(image.height, image.width)?;
            let (dest, _) = rotated.pixels.as_chunks_mut::<4>();
            // Tiling keeps both the source and destination hot during transpose.
            for y0 in (0..height).step_by(32) {
                for x0 in (0..width).step_by(32) {
                    for y in y0..height.min(y0 + 32) {
                        let dx = if matches!(tag, 6 | 7) {
                            height - 1 - y
                        } else {
                            y
                        };
                        for x in x0..width.min(x0 + 32) {
                            let dy = if matches!(tag, 7 | 8) {
                                width - 1 - x
                            } else {
                                x
                            };
                            dest[dy * height + dx] = pixels[y * width + x];
                        }
                    }
                }
            }
            return Ok(rotated);
        }
        _ => {}
    }
    Ok(image)
}

#[test]
fn png_big_endian_exif_and_truncation() {
    use std::io::Cursor;
    let bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x1aeXIfMM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0\0\0\0\0";
    assert_eq!(read(&mut Cursor::new(bytes)), Some(8));
    assert_eq!(read(&mut Cursor::new(&bytes[..bytes.len() - 8])), None);
}
