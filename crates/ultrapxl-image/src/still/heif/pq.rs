//! Accelerate opaque PQ AVIFs with BT.709 primaries. The source and sRGB
//! primaries match, so the brightest code and one channel determine the
//! result. Tabulate those pairs once instead of evaluating PQ per pixel.
//! Keep the same SDR rendering as heifer 1.7 (hdr.rs and icc.rs).
use super::{HeifFile, Image, Input, Property, Request, headers};
use heifer_isobmff::boxes::ColorInfo;
use std::io::Seek;

const WHITE: f32 = 203.;
const LEVELS: usize = 1024;
const MAX: f32 = (LEVELS - 1) as f32;

// Unsupported metadata always takes the standard color-managed path.
struct Profile {
    peak_nits: Option<f32>,
}

fn profile(reader: &mut Input) -> Option<Profile> {
    let bytes = headers(reader, reader.get_ref().metadata().ok()?.len()).ok()?;
    let file = HeifFile::parse(&bytes).ok()?;
    let id = file.primary_id;
    if file.icc_profile(id).ok()?.is_some() {
        return None;
    }
    let color = file.item_properties(id).ok()?.find_map(|p| match p {
        Property::Color(ColorInfo::Nclx {
            primaries,
            transfer,
            ..
        }) => Some((*primaries, *transfer)),
        _ => None,
    })?;
    if color != (1, 16) {
        return None;
    }
    let max_cll = file
        .content_light_level(id)
        .ok()?
        .map(|v| v.max_content_light_level as f32);
    let display = file
        .mastering_display_colour_volume(id)
        .ok()?
        .map(|v| v.max_display_mastering_luminance as f32 / 10_000.);
    Some(Profile {
        peak_nits: max_cll
            .filter(|&x| x > 0.)
            .or_else(|| display.filter(|&x| x > 0.)),
    })
}

pub(in crate::still) fn decode(
    reader: &mut Input,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    options: &heifer::Options,
    control: &heifer::DecodeControl,
) -> Result<Option<Image>, String> {
    let metadata = profile(reader);
    reader.rewind().map_err(|e| e.to_string())?;
    let Some(Profile { peak_nits }) = metadata else {
        return Ok(None);
    };
    request.check()?;
    let wide = heifer::decode_reader_with_control(&mut *reader, options, control)
        .map_err(|e| e.to_string())?;
    if wide.bit_depth != 10 || wide.has_alpha {
        reader.rewind().map_err(|e| e.to_string())?;
        return Ok(None);
    }
    let mut dst = request.allocate(wide.width, wide.height)?;
    if wide.data.len() != dst.pixels.len() {
        return Err("Unexpected PQ sample count.".into());
    }
    let linear: [f32; LEVELS] = std::array::from_fn(|code| pq(code as f32 / MAX));
    let peak = match peak_nits {
        Some(nits) => nits / WHITE,
        None => {
            let mut high = 0;
            for block in wide.data.chunks(65536) {
                request.check()?;
                for &[r, g, b, _] in block.as_chunks::<4>().0 {
                    high = high.max(r).max(g).max(b);
                }
            }
            linear[usize::from(high).min(LEVELS - 1)]
        }
    };
    let table = build_table(&linear, peak);
    for (src, out) in wide.data.chunks(65536).zip(dst.pixels.chunks_mut(65536)) {
        request.check()?;
        for (&[r, g, b, _], pixel) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0)
        {
            let top = usize::from(r.max(g).max(b));
            if top >= LEVELS {
                return Err("Invalid 10-bit AVIF sample.".into());
            }
            let row = &table[top * LEVELS..][..LEVELS];
            *pixel = [row[b as usize], row[g as usize], row[r as usize], 255];
        }
    }
    Ok(Some(dst))
}

// SMPTE ST 2084 inverse transfer, expressed in units of SDR reference white.
fn pq(code: f32) -> f32 {
    let p = code.powf(32. / 2523.);
    let ratio = (p - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * p);
    ratio.powf(16384. / 2610.) * (10_000. / WHITE)
}

fn scale(high: f32, peak: f32) -> f32 {
    if high <= 0.5 || peak <= 1. {
        return 1.;
    }
    let range = peak - 0.5;
    let t = ((high - 0.5) / range).clamp(0., 1.);
    (0.5 + range * t / (1. + (2. * range - 1.) * t)) / high
}

fn build_table(linear: &[f32; LEVELS], peak: f32) -> Vec<u8> {
    // Match the reference's interpolated sRGB transfer and the quantization
    // to source depth before rounding to 8-bit display values.
    const STEPS: usize = 4096;
    let srgb: [f32; STEPS + 1] = std::array::from_fn(|i| {
        let x = i as f32 / STEPS as f32;
        let y = if x <= 0.003_130_8 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        y * MAX
    });
    let mut table = vec![0; LEVELS * LEVELS];
    for (top, row) in table.as_chunks_mut::<LEVELS>().0.iter_mut().enumerate() {
        let factor = scale(linear[top], peak);
        for (out, &light) in row[..=top].iter_mut().zip(linear) {
            let x = (light * factor).min(1.) * STEPS as f32;
            let i = (x as usize).min(STEPS - 1);
            let f = x - i as f32;
            let q = (srgb[i] * (1. - f) + srgb[i + 1] * f).round() as u32;
            *out = ((q * 255 + 511) / 1023) as u8;
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pq_reference_white_black_and_highlights() {
        assert_eq!(pq(0.), 0.);
        assert!((pq(1.) * WHITE - 10_000.).abs() < 0.01);
        let linear = std::array::from_fn(|i| pq(i as f32 / MAX));
        for peak in [0.5, 1., 16., 10_000. / WHITE] {
            let table = build_table(&linear, peak);
            assert_eq!(table[0], 0);
            assert_eq!(table.last(), Some(&255));
            for (i, row) in table.as_chunks::<LEVELS>().0.iter().enumerate() {
                assert!(row[..=i].is_sorted());
            }
        }
    }

    #[test]
    #[ignore = "requires ULTRAPXL_PQ_DIR containing 10-bit BT.709 PQ AVIFs"]
    fn pq_pixels_match_reference() {
        let dir = std::env::var_os("ULTRAPXL_PQ_DIR").unwrap();
        let mut count = 0;
        for f in std::fs::read_dir(dir).unwrap() {
            let path = f.unwrap().path();
            if !path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("avif"))
            {
                continue;
            }
            let mut reader = Input::new(std::fs::File::open(&path).unwrap());
            if profile(&mut reader).is_none() {
                continue;
            }
            reader.rewind().unwrap();
            let opts = heifer::Options::new().with_max_threads(2);
            let ctl = heifer::DecodeControl::new();
            let mut reference =
                heifer::decode_reader_srgb_rgba8_with_control(reader, &opts, &ctl).unwrap();
            crate::premultiply_rgba(&mut reference.data);
            let mut decoder = crate::Decoder::default();
            let frame = decoder
                .decode_bounded(&path, crate::MAX_BYTES as usize)
                .unwrap();
            assert_eq!(decoder.last_backend(), "avif-pq");
            assert_eq!(
                (frame.width, frame.height),
                (reference.width, reference.height)
            );
            let differences = frame
                .pixels
                .iter()
                .zip(&reference.data)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differences, 0, "{path:?}");
            count += 1;
        }
        assert!(count > 0);
        eprintln!("Verified {count} PQ images");
    }
}
