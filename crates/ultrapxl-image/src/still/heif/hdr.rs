//! Fast SDR display of opaque 10-bit HDR AVIFs. Keep heifer 1.7's color
//! interpretation (hdr.rs and icc.rs) while evaluating the inverse transfer
//! once per possible code. Explicit nclx only. ICC and unrecognized color
//! metadata use the regular color-managed path.
use super::{HeifFile, Image, Input, Property, Request, headers};
use heifer_isobmff::boxes::ColorInfo;
use std::io::Seek;

const WHITE: f32 = 203.;
const LEVELS: usize = 1024;
const MAX: f32 = (LEVELS - 1) as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mapping {
    Pq709,
    Pq2020,
    Hlg2020,
}

impl Mapping {
    fn from_nclx(primaries: u16, transfer: u16) -> Option<Self> {
        match (primaries, transfer) {
            (1, 16) => Some(Self::Pq709),
            (9, 16) => Some(Self::Pq2020),
            (9, 18) => Some(Self::Hlg2020),
            _ => None,
        }
    }

    fn backend(self) -> &'static str {
        match self {
            Self::Pq709 | Self::Pq2020 => "avif-pq",
            Self::Hlg2020 => "avif-hlg",
        }
    }

    fn inverse(self, code: f32) -> f32 {
        match self {
            Self::Pq709 | Self::Pq2020 => pq(code),
            // BT.2100 HLG inverse OETF. The display transfer depends on
            // luminance, so it must run on the complete pixel below.
            Self::Hlg2020 if code <= 0.5 => code * code / 3.,
            Self::Hlg2020 => (((code - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.,
        }
    }

    fn display_light(self, scene: [f32; 3]) -> [f32; 3] {
        if self != Self::Hlg2020 {
            return scene;
        }
        let y = 0.2627 * scene[0] + 0.678 * scene[1] + 0.0593 * scene[2];
        let gain = y.powf(0.2) * (1000. / WHITE);
        scene.map(|v| v * gain)
    }
}

struct Profile {
    mapping: Mapping,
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
    let mapping = Mapping::from_nclx(color.0, color.1)?;
    let max_cll = file
        .content_light_level(id)
        .ok()?
        .map(|v| v.max_content_light_level as f32);
    let display = file
        .mastering_display_colour_volume(id)
        .ok()?
        .map(|v| v.max_display_mastering_luminance as f32 / 10_000.);
    Some(Profile {
        mapping,
        peak_nits: max_cll
            .filter(|&x| x > 0.)
            .or_else(|| display.filter(|&x| x > 0.)),
    })
}

// This explicit inspection path retains absolute luminance and
// extended primaries. It never goes through the SDR highlight curve.
pub(crate) fn linear_avif(
    mut reader: Input,
    out: &mut crate::Linear,
    cancel: &crate::Cancellation,
) -> Result<(), String> {
    let mapping = profile(&mut reader)
        .ok_or("Unsupported HDR metadata.")?
        .mapping;
    reader.rewind().map_err(|e| e.to_string())?;
    let options = heifer::Options::new()
        .with_fallback_to_coded_color(true)
        .with_max_threads(2)
        .with_max_pixels(out.count() as u64);
    let control = heifer::DecodeControl::new();
    let stop = control.clone();
    let token = cancel.clone();
    let control = control.with_progress(move |_| {
        if !token.current() {
            stop.cancel()
        }
    });
    let src = heifer::decode_reader_with_control(reader, &options, &control)
        .map_err(|e| e.to_string())?;
    if (src.width, src.height) != out.size()
        || src.bit_depth != 10
        || src.has_alpha
        || src.data.len() != out.count() * 4
    {
        return Err("Unexpected AVIF layout.".into());
    }
    let table: [f32; LEVELS] = std::array::from_fn(|v| mapping.inverse(v as f32 / MAX));
    for block in src.data.chunks(65536) {
        if !cancel.current() {
            return Err("Cancelled".into());
        }
        for &[r, g, b, _] in block.as_chunks::<4>().0 {
            let mut light =
                mapping.display_light([r, g, b].map(|v| table[usize::from(v).min(LEVELS - 1)]));
            if mapping != Mapping::Pq709 {
                light = rec2020_to_srgb(light);
            }
            out.push(light.map(|v| v * (WHITE / 80.)), 1.);
        }
    }
    Ok(())
}

pub(in crate::still) fn decode(
    reader: &mut Input,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    options: &heifer::Options,
    control: &heifer::DecodeControl,
) -> Result<Option<(Image, &'static str)>, String> {
    let metadata = profile(reader);
    reader.rewind().map_err(|e| e.to_string())?;
    let Some(Profile { mapping, peak_nits }) = metadata else {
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
        return Err("Unexpected HDR sample count.".into());
    }
    let linear: [f32; LEVELS] = std::array::from_fn(|code| mapping.inverse(code as f32 / MAX));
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
            mapping.display_light([linear[usize::from(high).min(LEVELS - 1)]; 3])[0]
        }
    };
    render(
        &wide.data,
        &mut dst.pixels,
        request.cancel,
        mapping,
        &linear,
        peak,
    )?;
    Ok(Some((dst, mapping.backend())))
}

fn render(
    src: &[u16],
    out: &mut [u8],
    cancel: &crate::Cancellation,
    mapping: Mapping,
    linear: &[f32; LEVELS],
    peak: f32,
) -> Result<(), String> {
    let srgb = Srgb::new();
    // For matching primaries, the brightest code and one channel fully
    // determine the result. On small images the 1 MiB table costs more
    // than doing the conversion directly.
    if mapping == Mapping::Pq709 && src.len() / 4 >= 128 * 1024 {
        let table = build_table(linear, peak, &srgb);
        return convert(src, out, cancel, |[r, g, b]| {
            let row = &table[r.max(g).max(b) * LEVELS..][..LEVELS];
            [row[b], row[g], row[r], 255]
        });
    }

    let direct = |codes: [usize; 3]| {
        let light = mapping.display_light(codes.map(|c| linear[c]));
        let factor = scale(light[0].max(light[1]).max(light[2]), peak);
        let rgb = light.map(|v| v * factor);
        let mixed = if mapping == Mapping::Pq709 {
            rgb
        } else {
            rec2020_to_srgb(rgb)
        };
        let [r, g, b] = mixed.map(|v| srgb.encode(v));
        [b, g, r, 255]
    };
    // AV1 decode has finished. Keep its two-thread ceiling and share
    // both buffers, splitting only at a pixel boundary.
    if src.len() / 4 >= 2_000_000 && std::thread::available_parallelism().is_ok_and(|n| n.get() > 1)
    {
        let done = std::thread::scope(|scope| -> Result<bool, String> {
            let mid = src.len() / 8 * 4;
            let (left, right) = out.split_at_mut(mid);
            let Ok(job) = std::thread::Builder::new()
                .spawn_scoped(scope, move || convert(&src[..mid], left, cancel, direct))
            else {
                return Ok(false);
            };
            let result = convert(&src[mid..], right, cancel, direct);
            job.join().map_err(|_| "HDR color conversion failed.")??;
            result?;
            Ok(true)
        })?;
        if done {
            return Ok(());
        }
    }
    convert(src, out, cancel, direct)
}

fn convert(
    src: &[u16],
    out: &mut [u8],
    cancel: &crate::Cancellation,
    map: impl Fn([usize; 3]) -> [u8; 4],
) -> Result<(), String> {
    for (src, out) in src.chunks(65536).zip(out.chunks_mut(65536)) {
        if !cancel.current() {
            return Err("Decode superseded.".into());
        }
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
            *pixel = map([r.into(), g.into(), b.into()]);
        }
    }
    Ok(())
}

// Linear-light transform from heifer 1.7 primaries_matrix(9, Srgb).
// Keep D65 adaptation, f32 precision and operation order for pixel parity.
fn rec2020_to_srgb([r, g, b]: [f32; 3]) -> [f32; 3] {
    [
        1.660_227_2 * r - 0.587_546_7 * g - 0.072_836_52 * b,
        -0.124_553_75 * r + 1.132_925_4 * g - 0.008_350_432 * b,
        -0.018_155_597 * r - 0.100_603 * g + 1.118_998_5 * b,
    ]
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

const STEPS: usize = 4096;
struct Srgb([f32; STEPS + 1]);
impl Srgb {
    fn new() -> Self {
        // Match the reference's interpolated sRGB transfer and the quantization
        // to source depth before rounding to 8-bit display values.
        Self(std::array::from_fn(|i| {
            let x = i as f32 / STEPS as f32;
            let y = if x <= 0.003_130_8 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            y * MAX
        }))
    }

    fn encode(&self, light: f32) -> u8 {
        let x = light.clamp(0., 1.) * STEPS as f32;
        let i = (x as usize).min(STEPS - 1);
        let f = x - i as f32;
        let q = (self.0[i] * (1. - f) + self.0[i + 1] * f).round() as u32;
        ((q * 255 + 511) / 1023) as u8
    }
}

fn build_table(linear: &[f32; LEVELS], peak: f32, srgb: &Srgb) -> Vec<u8> {
    let mut table = vec![0; LEVELS * LEVELS];
    for (top, row) in table.as_chunks_mut::<LEVELS>().0.iter_mut().enumerate() {
        let factor = scale(linear[top], peak);
        for (out, &light) in row[..=top].iter_mut().zip(linear) {
            *out = srgb.encode(light * factor);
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
            let table = build_table(&linear, peak, &Srgb::new());
            assert_eq!(table[0], 0);
            assert_eq!(table.last(), Some(&255));
            for (i, row) in table.as_chunks::<LEVELS>().0.iter().enumerate() {
                assert!(row[..=i].is_sorted());
            }
        }
    }

    #[test]
    fn rec2020_matches_reference_and_preserves_channel_order() {
        let cancel = crate::Cancellation::default();
        // heifer 1.7 reference colors with MaxCLL = 3248 cd/m².
        let src = [109, 106, 97, 1023, 148, 194, 259, 1023];
        for (mapping, expected) in [
            (Mapping::Pq2020, [4, 6, 7, 255, 47, 26, 0, 255]),
            (Mapping::Hlg2020, [15, 17, 19, 255, 60, 44, 18, 255]),
        ] {
            let linear = std::array::from_fn(|i| mapping.inverse(i as f32 / MAX));
            let mut out = [0; 8];
            render(&src, &mut out, &cancel, mapping, &linear, 16.).unwrap();
            assert_eq!(out, expected);
        }
        assert_eq!(Mapping::from_nclx(9, 1), None);
        assert_eq!(Mapping::from_nclx(12, 16), None);
    }

    #[test]
    fn direct_conversion_and_lookup_agree_and_stop_on_cancellation() {
        let cancel = crate::Cancellation::default();
        let mapping = Mapping::Pq709;
        let linear = std::array::from_fn(|i| mapping.inverse(i as f32 / MAX));
        let codes: Vec<_> = (0..1024u16)
            .flat_map(|r| [r, 1023 - r, r / 2, 1023])
            .collect();
        let mut small = vec![0; codes.len()];
        render(&codes, &mut small, &cancel, mapping, &linear, 16.).unwrap();
        let large = codes.repeat(128);
        let mut out = vec![0; large.len()];
        render(&large, &mut out, &cancel, mapping, &linear, 16.).unwrap();
        assert_eq!(small, out[..small.len()]);
        assert!(
            render(
                &[1024, 0, 0, 1023],
                &mut [0; 4],
                &cancel,
                mapping,
                &linear,
                16.
            )
            .is_err()
        );
        cancel.cancel();
        assert!(render(&codes, &mut small, &cancel, mapping, &linear, 16.).is_err());
    }

    // SVT-AV1 encoded 10-bit limited-range luma ramps with eight chroma
    // bands. Check the actual AVIF container and channel order end to end.
    #[test]
    fn hdr_charts_match_reference() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/still/hdr");
        assert_eq!(verify_folder(dir), 3);
    }

    #[test]
    #[ignore = "requires ULTRAPXL_HDR_DIR containing 10-bit BT.709 PQ or BT.2020 PQ/HLG AVIFs"]
    fn hdr_pixels_match_reference() {
        let dir = std::env::var_os("ULTRAPXL_HDR_DIR").unwrap();
        assert!(verify_folder(dir) > 0);
    }

    fn verify_folder(dir: impl AsRef<std::path::Path>) -> usize {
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
            let Some(metadata) = profile(&mut reader) else {
                continue;
            };
            reader.rewind().unwrap();
            let opts = heifer::Options::new().with_max_threads(2);
            let ctl = heifer::DecodeControl::new();
            let start = std::time::Instant::now();
            let mut reference =
                heifer::decode_reader_srgb_rgba8_with_control(reader, &opts, &ctl).unwrap();
            crate::premultiply_rgba(&mut reference.data);
            let baseline = start.elapsed();
            let start = std::time::Instant::now();
            let mut decoder = crate::Decoder::default();
            let frame = decoder
                .decode_bounded(&path, crate::MAX_BYTES as usize)
                .unwrap();
            eprintln!(
                "{path:?} reference {baseline:?}, viewer {:?}",
                start.elapsed()
            );
            assert_eq!(decoder.last_backend(), metadata.mapping.backend());
            assert_eq!(
                (frame.width, frame.height),
                (reference.width, reference.height)
            );
            assert_eq!(frame.pixels.len(), reference.data.len());
            let differences = frame
                .pixels
                .iter()
                .zip(&reference.data)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differences, 0, "{path:?}");
            count += 1;
        }
        eprintln!("Verified {count} HDR images");
        count
    }
}
