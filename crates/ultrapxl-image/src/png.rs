//! Stream dense, non-interlaced PNGs into the final premultiplied BGRA frame.
use super::{Image, engine::Request};
use ::png::{BitDepth, ColorType, Decoder, Transformations};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

fn eligible(header: &[u8], bytes: u64) -> bool {
    let Some(h) = header.get(8..29) else {
        return false;
    };
    if &h[..8] != b"\x00\x00\x00\x0dIHDR" || h[16] != 8 || h[20] != 0 {
        return false;
    }
    let w = u32::from_be_bytes(h[8..12].try_into().unwrap());
    let hgt = u32::from_be_bytes(h[12..16].try_into().unwrap());
    let Ok(size) = Image::byte_len(w, hgt) else {
        return false;
    };
    let n = size as u64 / 4;
    // WIC wins on very compressible screenshots. Require a higher
    // density for RGBA because every channel needs premultiplication.
    n >= 1_000_000
        && match h[17] {
            2 | 3 | 0 => bytes >= n / 2,
            4 => bytes >= n,
            6 => bytes >= n * 3 / 2,
            _ => false,
        }
}

pub(super) fn row(output: &mut [u8], data: &[u8], kind: ColorType) -> bool {
    let (out, _) = output.as_chunks_mut::<4>();
    if data.len() != out.len() * kind.samples() {
        return false;
    }
    let premul = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    match kind {
        ColorType::Rgb => {
            for (p, &[r, g, b]) in out.iter_mut().zip(data.as_chunks::<3>().0) {
                *p = [b, g, r, 255];
            }
        }
        ColorType::Rgba => {
            for (p, &[r, g, b, a]) in out.iter_mut().zip(data.as_chunks::<4>().0) {
                *p = [premul(b, a), premul(g, a), premul(r, a), a];
            }
        }
        ColorType::Grayscale => {
            for (p, &v) in out.iter_mut().zip(data) {
                *p = [v, v, v, 255];
            }
        }
        ColorType::GrayscaleAlpha => {
            for (p, &[v, a]) in out.iter_mut().zip(data.as_chunks::<2>().0) {
                let g = premul(v, a);
                *p = [g, g, g, a];
            }
        }
        ColorType::Indexed => return false,
    }
    true
}

pub(super) fn decode(
    reader: &mut BufReader<File>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Option<Image>, String> {
    let Ok(meta) = reader.get_ref().metadata() else {
        return Ok(None);
    };
    if !eligible(reader.fill_buf().map_err(|e| e.to_string())?, meta.len()) {
        return Ok(None);
    }
    let mut decoder = Decoder::new_with_limits(reader, ::png::Limits { bytes: 8 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::EXPAND);
    let Ok(mut png) = decoder.read_info() else {
        return Ok(None);
    };
    let (kind, depth) = png.output_color_type();
    let info = png.info();
    if depth != BitDepth::Eight || info.interlaced || info.animation_control.is_some() {
        return Ok(None);
    }
    let (w, h) = info.size();
    let mut image = request.allocate(w, h)?;
    for (y, dest) in image.pixels.chunks_exact_mut(w as usize * 4).enumerate() {
        if y % 32 == 0 {
            request.check()?
        }
        let Ok(Some(src)) = png.next_row() else {
            return Ok(None);
        };
        if !row(dest, src.data(), kind) {
            return Ok(None);
        }
    }
    if !matches!(png.next_row(), Ok(None)) || png.finish().is_err() {
        return Ok(None);
    }
    Ok(Some(image))
}

#[test]
fn size_density_depth_and_interlace_guard_the_png_path() {
    let mut header = [0u8; 29];
    header[8..16].copy_from_slice(b"\0\0\0\rIHDR");
    header[16..20].copy_from_slice(&1000u32.to_be_bytes());
    header[20..24].copy_from_slice(&1000u32.to_be_bytes());
    header[24] = 8;
    header[25] = 2;
    assert!(eligible(&header, 500_000));
    assert!(!eligible(&header, 499_999));
    header[25] = 6;
    assert!(!eligible(&header, 1_499_999));
    assert!(eligible(&header, 1_500_000));
    header[28] = 1;
    assert!(!eligible(&header, 1_500_000));
    header[28] = 0;
    header[24] = 16;
    assert!(!eligible(&header, 2_000_000));
    assert!(!eligible(&header[..25], 2_000_000));
}
