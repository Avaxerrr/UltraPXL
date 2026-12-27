//! Stream 16-bit and dense non-interlaced 8-bit PNGs into premultiplied BGRA.
use super::{Frame, Image, engine::Request};
use ::png::{BitDepth, ColorType, Decoder, Transformations};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

fn eligible(header: &[u8], bytes: u64) -> bool {
    let Some(h) = header.get(8..29) else {
        return false;
    };
    if &h[..8] != b"\x00\x00\x00\x0dIHDR" || !matches!(h[16], 8 | 16) {
        return false;
    }
    let w = u32::from_be_bytes(h[8..12].try_into().unwrap());
    let hgt = u32::from_be_bytes(h[12..16].try_into().unwrap());
    let Ok(size) = Image::byte_len(w, hgt) else {
        return false;
    };
    if h[16] == 16 {
        return matches!(h[17], 0 | 2 | 4 | 6);
    }
    if h[20] != 0 {
        return false;
    }
    let n = size as u64 / 4;
    // WIC wins on very compressible screenshots. Require a higher
    // density for RGBA because every channel needs premultiplication.
    // RGB8 can expand directly with SSSE3. The Windows decoder remains
    // faster for sparse grids, and other color types keep their thresholds.
    #[cfg(target_arch = "x86_64")]
    if h[17] == 2 && n >= 1280 * 720 && std::is_x86_feature_detected!("ssse3") {
        return bytes >= n.div_ceil(10);
    }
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
        ColorType::Rgb => super::frame::expand_triplets::<true>(data, output),
        ColorType::Rgba => {
            #[cfg(target_arch = "x86_64")]
            if data.len() >= 32 && std::is_x86_feature_detected!("avx2") {
                let row = out.as_flattened_mut();
                row.copy_from_slice(data);
                super::premultiply_rgba(row);
                return true;
            }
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

// PNG samples are big-endian. Quantize only after premultiplication so
// low bits in both color and alpha can contribute to the final BGRA8 byte.
fn row16(output: &mut [u8], data: &[u8], kind: ColorType) -> bool {
    let stride = kind.samples() * 2;
    if data.len() != output.len() / 4 * stride || kind == ColorType::Indexed {
        return false;
    }
    let sample = |p: &[u8]| u16::from_be_bytes([p[0], p[1]]);
    let round = |c: u16| ((u32::from(c) + 128) / 257) as u8;
    for (out, p) in output
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(data.chunks_exact(stride))
    {
        let r = sample(p);
        let (g, b) = if stride >= 6 {
            (sample(&p[2..]), sample(&p[4..]))
        } else {
            (r, r)
        };
        let a = if stride == 4 || stride == 8 {
            sample(&p[stride - 2..])
        } else {
            u16::MAX
        };
        *out = if a == u16::MAX {
            [round(b), round(g), round(r), 255]
        } else {
            const DIVISOR: u64 = 65535 * 257;
            let premul = |c: u16| ((u64::from(c) * u64::from(a) + DIVISOR / 2) / DIVISOR) as u8;
            [premul(b), premul(g), premul(r), round(a)]
        };
    }
    true
}

pub(super) fn decode(
    reader: &mut BufReader<File>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    tag: u16,
    compact: bool,
) -> Result<Option<Frame>, String> {
    let Ok(meta) = reader.get_ref().metadata() else {
        return Ok(None);
    };
    if !eligible(reader.fill_buf().map_err(|e| e.to_string())?, meta.len()) {
        return Ok(None);
    }
    decode_stream(reader, request, tag, compact)
}

pub(super) fn decode_stream(
    reader: impl BufRead + std::io::Seek,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    tag: u16,
    compact: bool,
) -> Result<Option<Frame>, String> {
    let mut decoder = Decoder::new_with_limits(reader, ::png::Limits { bytes: 8 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::EXPAND);
    let Ok(mut png) = decoder.read_info() else {
        return Ok(None);
    };
    let (kind, depth) = png.output_color_type();
    let info = png.info();
    if info.animation_control.is_some() {
        return Ok(None);
    }
    let convert = match depth {
        BitDepth::Sixteen => row16,
        BitDepth::Eight if !info.interlaced => row,
        _ => return Ok(None),
    };
    let (w, h) = info.size();
    if compact
        && depth == BitDepth::Eight
        && matches!(kind, ColorType::Grayscale | ColorType::Rgb)
        && Image::byte_len(w, h)? > super::NORMAL_FRAME_BYTES
    {
        request.reserve_raster(w, h)?;
        let pitch = w as usize * kind.samples();
        let mut data = Vec::new();
        data.try_reserve_exact(pitch * h as usize)
            .map_err(|_| "Insufficient memory to open this image.")?;
        for y in 0..h {
            if y % 32 == 0 {
                request.check()?;
            }
            let Ok(Some(src)) = png.next_row() else {
                return Ok(None);
            };
            if src.data().len() != pitch {
                return Ok(None);
            }
            data.extend_from_slice(src.data());
        }
        if !matches!(png.next_row(), Ok(None)) || png.finish().is_err() {
            return Ok(None);
        }
        return if kind == ColorType::Grayscale {
            Frame::from_gray(w, h, data)
        } else {
            Frame::from_rgb(w, h, data)
        }
        .map(Some);
    }
    let pitch = w as usize * 4;
    let mut image = request.allocate_raster(w, h)?;
    let transpose = !info.interlaced && matches!(tag, 5..=8);
    if info.interlaced {
        let mut scratch = vec![0; pitch];
        loop {
            request.check()?;
            let Ok(line) = png.next_interlaced_row() else {
                return Ok(None);
            };
            let Some(line) = line else {
                break;
            };
            let ::png::InterlaceInfo::Adam7(pass) = line.interlace() else {
                return Ok(None);
            };
            let n = line.data().len() / (kind.samples() * 2) * 4;
            if n > pitch || !convert(&mut scratch[..n], line.data(), kind) {
                return Ok(None);
            }
            ::png::expand_interlaced_row(&mut image.pixels, pitch, &scratch[..n], pass, 32);
        }
    } else {
        let mut rows = |pixels: &mut [u8]| -> Result<(), String> {
            for (y, dest) in pixels.chunks_exact_mut(pitch).enumerate() {
                if y % 32 == 0 {
                    request.check()?;
                }
                let Ok(Some(src)) = png.next_row() else {
                    return Err("Incomplete PNG.".into());
                };
                if !convert(dest, src.data(), kind) {
                    return Err("Invalid PNG scanline.".into());
                }
            }
            Ok(())
        };
        let result = if transpose {
            std::mem::swap(&mut image.width, &mut image.height);
            super::orientation::read_transposed(&mut image, tag, |_, _, p| rows(p))
        } else {
            rows(&mut image.pixels)
        };
        if result.is_err() || !matches!(png.next_row(), Ok(None)) {
            request.check()?;
            return Ok(None);
        }
    }
    if png.finish().is_err() {
        return Ok(None);
    }
    request.check()?;
    if transpose {
        Ok(Some(image.into()))
    } else {
        super::orientation::apply(image, tag).map(|i| Some(i.into()))
    }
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
    #[cfg(target_arch = "x86_64")]
    let fast_rgb = std::is_x86_feature_detected!("ssse3");
    #[cfg(not(target_arch = "x86_64"))]
    let fast_rgb = false;
    assert_eq!(eligible(&header, 100_000), fast_rgb);
    assert!(!eligible(&header, 99_999));
    header[16..20].copy_from_slice(&1280u32.to_be_bytes());
    header[20..24].copy_from_slice(&720u32.to_be_bytes());
    assert_eq!(eligible(&header, 92_160), fast_rgb);
    header[28] = 1;
    assert!(!eligible(&header, 92_160));
    header[28] = 0;
    header[20..24].copy_from_slice(&719u32.to_be_bytes());
    assert!(!eligible(&header, 92_160));
    header[16..20].copy_from_slice(&1000u32.to_be_bytes());
    header[20..24].copy_from_slice(&1000u32.to_be_bytes());
    for kind in [0, 3] {
        header[25] = kind;
        assert!(!eligible(&header, 499_999));
        assert!(eligible(&header, 500_000));
    }
    header[25] = 6;
    assert!(!eligible(&header, 1_499_999));
    assert!(eligible(&header, 1_500_000));
    header[28] = 1;
    assert!(!eligible(&header, 1_500_000));
    header[28] = 0;
    header[24] = 16;
    assert!(eligible(&header, 2_000_000));
    assert!(!eligible(&header[..25], 2_000_000));
}
