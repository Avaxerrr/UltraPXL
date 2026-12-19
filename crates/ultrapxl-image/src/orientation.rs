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

// Transpose a horizontal band into the corresponding columns of the output.
// Reading in top-to-bottom order lets streaming codecs advance only once.
const BAND_ROWS: usize = 16;

fn transpose_band(dest: &mut Image, tag: u16, y: usize, bytes: &[u8]) {
    let src_width = dest.height as usize;
    let stride = dest.width as usize;
    let pixels = bytes.as_chunks::<4>().0;
    let rows = pixels.len() / src_width;
    let flip_x = matches!(tag, 6 | 7);
    let flip_y = matches!(tag, 7 | 8);
    let dx = if flip_x { stride - y - rows } else { y };
    let out = dest.pixels.as_chunks_mut::<4>().0;
    for (dy, row) in out.chunks_exact_mut(stride).enumerate() {
        let x = if flip_y { src_width - 1 - dy } else { dy };
        let out_row = &mut row[dx..dx + rows];
        // A fixed-size span lets the compiler unroll the strided reads.
        // Traverse the destination in either direction while always reading
        // rows from the source in ascending order.
        if rows == BAND_ROWS {
            let tile: &mut [[u8; 4]; BAND_ROWS] = out_row.try_into().unwrap();
            if flip_x {
                for (i, p) in tile.iter_mut().rev().enumerate() {
                    *p = pixels[i * src_width + x];
                }
            } else {
                for (i, p) in tile.iter_mut().enumerate() {
                    *p = pixels[i * src_width + x];
                }
            }
        } else {
            for (i, p) in out_row.iter_mut().enumerate() {
                let sy = if flip_x { rows - 1 - i } else { i };
                *p = pixels[sy * src_width + x];
            }
        }
    }
}

/// The destination has its final dimensions. Scratch space is at most 1 MiB
/// even at the maximum supported width of 16,384 source pixels.
pub(super) fn read_transposed(
    dest: &mut Image,
    tag: u16,
    mut read_rows: impl FnMut(usize, usize, &mut [u8]) -> Result<(), String>,
) -> Result<(), String> {
    let height = dest.width as usize;
    let pitch = dest.height as usize * 4;
    let mut band = Image::blank(dest.height, height.min(BAND_ROWS) as u32)?;
    for y in (0..height).step_by(BAND_ROWS) {
        let rows = (height - y).min(BAND_ROWS);
        let pixels = &mut band.pixels[..rows * pitch];
        read_rows(y, rows, pixels)?;
        transpose_band(dest, tag, y, pixels);
    }
    Ok(())
}

pub(crate) fn apply(mut image: Image, tag: u16) -> Result<Image, String> {
    let width = image.width as usize;
    // Move entire pixels. Reversing a byte slice directly swaps the channels.
    let (pixels, _) = image.pixels.as_chunks_mut::<4>();
    match tag {
        2 => pixels.chunks_exact_mut(width).for_each(|row| row.reverse()),
        3 => pixels.reverse(),
        4 => {
            // Exchange opposite rows once, leaving an odd center row intact.
            let half = pixels.len() / width / 2;
            let (top, bottom) = pixels.split_at_mut(half * width);
            for (a, b) in top
                .chunks_exact_mut(width)
                .zip(bottom.rchunks_exact_mut(width))
            {
                a.swap_with_slice(b);
            }
        }
        5..=8 => {
            // WebP supplies a complete frame instead of a scanline reader.
            let mut rotated = Image::blank(image.height, image.width)?;
            for (index, band) in image.pixels.chunks(width * BAND_ROWS * 4).enumerate() {
                transpose_band(&mut rotated, tag, index * BAND_ROWS, band);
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

#[test]
fn band_reader_stops_immediately_on_an_incomplete_source() {
    let mut image = Image::blank(97, 11).unwrap();
    let mut calls = 0;
    let result = read_transposed(&mut image, 6, |offset, rows, buf| {
        assert_eq!(offset, calls * BAND_ROWS);
        assert!(rows <= BAND_ROWS);
        assert_eq!(buf.len(), 11 * 4 * rows);
        calls += 1;
        if calls == 2 {
            return Err("incomplete".to_owned());
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err(), "incomplete");
    assert_eq!(calls, 2);
}

#[test]
fn every_orientation_preserves_all_channels_across_band_edges() {
    for width in [1, 7, 17] {
        for height in [
            1,
            BAND_ROWS - 1,
            BAND_ROWS,
            BAND_ROWS + 1,
            BAND_ROWS * 3 + 3,
        ] {
            let mut source = Image::blank(width as u32, height as u32).unwrap();
            for (i, pixel) in source.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *pixel = [i as u8, (i >> 8) as u8, 79, 241];
            }
            for tag in 1..=8 {
                let input = Image {
                    width: source.width,
                    height: source.height,
                    pixels: source.pixels.clone(),
                };
                let converted = apply(input, tag).unwrap();
                let expected = if tag >= 5 {
                    (height, width)
                } else {
                    (width, height)
                };
                assert_eq!(
                    (converted.width as usize, converted.height as usize),
                    expected
                );
                for y in 0..height {
                    for x in 0..width {
                        let (dx, dy) = match tag {
                            1 => (x, y),
                            2 => (width - 1 - x, y),
                            3 => (width - 1 - x, height - 1 - y),
                            4 => (x, height - 1 - y),
                            5 => (y, x),
                            6 => (height - 1 - y, x),
                            7 => (height - 1 - y, width - 1 - x),
                            8 => (y, width - 1 - x),
                            _ => unreachable!(),
                        };
                        let src = (y * width + x) * 4;
                        let dst = (dy * expected.0 + dx) * 4;
                        assert_eq!(
                            &converted.pixels[dst..dst + 4],
                            &source.pixels[src..src + 4],
                            "orientation {tag}, {width}x{height} at {x},{y}"
                        );
                    }
                }
            }
        }
    }
}
