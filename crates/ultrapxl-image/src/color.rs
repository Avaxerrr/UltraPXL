//! SDR color transforms. Decoded photos stay in sRGB. Only display copies
//! should receive the optional monitor transform.
mod embedded;
#[cfg(test)]
mod tests;

use crate::Cancellation;
use moxcms::{
    ColorProfile, DataColorSpace, Layout, ParsingOptions, RenderingIntent, Transform8BitExecutor,
    TransformOptions,
};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    sync::Arc,
};

pub const MAX_PROFILE: usize = 4 << 20;
const BLOCK: usize = 4096;
const INVALID: &str = "Invalid or unsupported ICC profile.";

#[derive(Clone)]
pub struct Transform(Arc<Transform8BitExecutor>);

fn profile(bytes: &[u8], space: DataColorSpace) -> Result<ColorProfile, String> {
    if bytes.len() > MAX_PROFILE || bytes.get(36..40) != Some(b"acsp") {
        return Err(INVALID.into());
    }
    let options = ParsingOptions {
        max_profile_size: MAX_PROFILE + 1,
        max_allowed_clut_size: MAX_PROFILE,
        ..Default::default()
    };
    let profile = ColorProfile::new_from_slice_with_options(bytes, options).map_err(|_| INVALID)?;
    if profile.color_space != space {
        return Err(INVALID.into());
    }
    Ok(profile)
}

fn options() -> TransformOptions {
    TransformOptions {
        rendering_intent: RenderingIntent::RelativeColorimetric,
        allow_use_cicp_transfer: false,
        ..Default::default()
    }
}

// Compare actual matrix and transfer functions, not a profile's descriptive
// name. Allow the quantization of ICC v2 lookup tables and fixed-point XYZ.
fn is_srgb(p: &ColorProfile, srgb: &ColorProfile) -> bool {
    if p.lut_a_to_b_colorimetric.is_some()
        || p.lut_b_to_a_colorimetric.is_some()
        || p.lut_a_to_b_perceptual.is_some()
        || p.lut_b_to_a_perceptual.is_some()
    {
        return false;
    }
    let channels = [
        (&p.red_colorant, &srgb.red_colorant, &p.red_trc),
        (&p.green_colorant, &srgb.green_colorant, &p.green_trc),
        (&p.blue_colorant, &srgb.blue_colorant, &p.blue_trc),
    ];
    channels.into_iter().all(|(a, b, trc)| {
        if (a.x - b.x).abs() > 0.0003 || (a.y - b.y).abs() > 0.0003 || (a.z - b.z).abs() > 0.0003 {
            return false;
        }
        let Some(curve) = trc.as_ref().and_then(|v| v.make_linear_evaluator().ok()) else {
            return false;
        };
        (0..=255).all(|v| {
            let x = v as f32 / 255.;
            let target = if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            };
            (curve.evaluate_value(x) - target).abs() < 0.00005
        })
    })
}

impl Transform {
    /// Tagged RGB to sRGB. A usable identity profile costs no pixel pass.
    pub fn source(bytes: &[u8]) -> Result<Option<Self>, String> {
        Self::rgb(bytes, false)
    }

    /// sRGB to the given SDR monitor profile. Apply only to display copies.
    pub fn monitor(bytes: &[u8]) -> Result<Option<Self>, String> {
        Self::rgb(bytes, true)
    }

    fn rgb(bytes: &[u8], monitor: bool) -> Result<Option<Self>, String> {
        let p = profile(bytes, DataColorSpace::Rgb)?;
        let srgb = ColorProfile::new_srgb();
        if is_srgb(&p, &srgb) {
            return Ok(None);
        }
        let (src, dst) = if monitor { (&srgb, &p) } else { (&p, &srgb) };
        src.create_transform_8bit(Layout::Rgb, dst, Layout::Rgb, options())
            .map(|t| Some(Self(t)))
            .map_err(|_| INVALID.into())
    }

    /// Convert premultiplied BGRA without allocating a second full frame.
    /// Alpha never passes through the ICC engine.
    pub fn apply(&self, pixels: &mut [u8], cancel: &Cancellation) -> Result<(), String> {
        if !pixels.len().is_multiple_of(4) {
            return Err("Invalid BGRA buffer.".into());
        }
        let mut input = vec![0; BLOCK * 3];
        let mut output = vec![0; BLOCK * 3];
        for block in pixels.chunks_mut(BLOCK * 4) {
            if !cancel.current() {
                return Err("Decode superseded.".into());
            }
            let rows = block.as_chunks_mut::<4>().0;
            let len = rows.len() * 3;
            for (&[b, g, r, a], rgb) in rows.iter().zip(input.as_chunks_mut::<3>().0) {
                *rgb = match a {
                    255 => [r, g, b],
                    0 => [0; 3],
                    a => {
                        [r, g, b].map(|x| ((x.min(a) as u16 * 255 + a as u16 / 2) / a as u16) as u8)
                    }
                };
            }
            self.0
                .transform(&input[..len], &mut output[..len])
                .map_err(|_| INVALID)?;
            for (bgra, &[r, g, b]) in rows.iter_mut().zip(output.as_chunks::<3>().0) {
                let a = bgra[3];
                let [b, g, r] = if a == 255 {
                    [b, g, r]
                } else {
                    [b, g, r].map(|x| ((x as u16 * a as u16 + 127) / 255) as u8)
                };
                *bgra = [b, g, r, a];
            }
        }
        Ok(())
    }
}

pub(crate) fn cmyk(bytes: &[u8]) -> Result<Arc<Transform8BitExecutor>, String> {
    profile(bytes, DataColorSpace::Cmyk)?
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgb,
            options(),
        )
        .map_err(|_| INVALID.into())
}

/// Straight RGBA16 working pixels. Avoid rounding through the display transform.
pub(crate) fn apply_rgb16(bytes: &[u8], pixels: &mut [u16]) -> Result<(), String> {
    let source = profile(bytes, DataColorSpace::Rgb)?;
    let srgb = ColorProfile::new_srgb();
    if is_srgb(&source, &srgb) {
        return Ok(());
    }
    let t = source
        .create_transform_16bit(Layout::Rgb, &srgb, Layout::Rgb, options())
        .map_err(|_| INVALID)?;
    let mut input = vec![0u16; BLOCK * 3];
    let mut output = vec![0u16; BLOCK * 3];
    for part in pixels.chunks_mut(BLOCK * 4) {
        let end = part.len() / 4 * 3;
        for (rgb, p) in input
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(part.as_chunks::<4>().0)
        {
            rgb.copy_from_slice(&p[..3]);
        }
        t.transform(&input[..end], &mut output[..end])
            .map_err(|_| INVALID)?;
        for (p, rgb) in part
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(output.as_chunks::<3>().0)
        {
            p[..3].copy_from_slice(rgb);
        }
    }
    Ok(())
}

/// Look for an ICC profile on supported file types, leaving the input at
/// the start. Malformed or non-RGB tags never prevent opening a photo.
pub(crate) fn embedded(reader: &mut BufReader<File>) -> Option<Transform> {
    embedded::read(reader)
        .ok()
        .flatten()
        .and_then(|p| Transform::source(&p).ok().flatten())
}

pub fn profile_status(reader: &mut BufReader<File>) -> &'static str {
    if reader
        .fill_buf()
        .is_ok_and(|head| head.starts_with(b"8BPS"))
    {
        return crate::still::psd::profile_status(reader).unwrap_or("Invalid or unsupported");
    }
    match embedded::read(reader) {
        Ok(Some(data)) => rgb_status(&data),
        Ok(None) => "No supported profile",
        Err(()) => "Invalid or unsupported",
    }
}

pub(crate) fn rgb_status(data: &[u8]) -> &'static str {
    match Transform::source(data) {
        Ok(Some(_)) => "Converted to sRGB",
        Ok(None) => "sRGB",
        Err(_) => "Invalid or unsupported",
    }
}
