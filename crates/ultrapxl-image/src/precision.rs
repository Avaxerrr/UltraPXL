//! Explicit inspection only. Keep the regular SDR frame for fallback and export.
use crate::{Cancellation, Image};
use half::f16;
use image::ImageDecoder;
use std::{
    fs::File,
    io::{BufReader, Seek},
    path::Path,
};

/// Linear scRGB RGBA16F, premultiplied. 1.0 corresponds to 80 cd/m².
pub struct Linear {
    size: (u32, u32),
    bytes: Vec<u8>,
}
impl Linear {
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn count(&self) -> usize {
        self.size.0 as usize * self.size.1 as usize
    }
    pub(crate) fn push(&mut self, rgb: [f32; 3], alpha: f32) {
        for v in [rgb[0], rgb[1], rgb[2], alpha] {
            let sample = if v.is_finite() {
                v.clamp(-65504., 65504.)
            } else {
                0.
            };
            self.bytes
                .extend_from_slice(&f16::from_f32(sample).to_le_bytes());
        }
    }

    pub fn decode(
        path: &Path,
        codec: &str,
        size: (u32, u32),
        cancel: &Cancellation,
    ) -> Result<Self, String> {
        let len = Image::byte_len(size.0, size.1)? * 2;
        if len > 256 << 20 || size.0.max(size.1) > 16384 || !crate::can_open_large(len as u64) {
            return Err("High precision requires memory headroom and a frame up to 32 MP.".into());
        }
        if !cancel.current() {
            return Err("Cancelled".into());
        }
        let input = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(len)
            .map_err(|_| "Insufficient memory for high precision.")?;
        let mut out = Self { size, bytes };
        match codec {
            "avif-pq" | "avif-hlg" => crate::still::linear_avif(input, &mut out, cancel)?,
            "png16" => out.png(input, cancel)?,
            "hdr" | "exr" => out.float(input, codec, cancel)?,
            _ => return Err("High precision is unavailable for this format.".into()),
        }
        if out.bytes.len() != len || !cancel.current() {
            return Err("Incomplete precision frame.".into());
        }
        Ok(out)
    }

    fn png(&mut self, mut input: BufReader<File>, cancel: &Cancellation) -> Result<(), String> {
        if crate::orientation::read(&mut input).unwrap_or(1) != 1 {
            return Err("Rotated PNGs use SDR.".into());
        }
        input.rewind().map_err(|e| e.to_string())?;
        let mut d = png::Decoder::new_with_limits(input, png::Limits { bytes: 8 << 20 });
        d.set_ignore_text_chunk(true);
        let mut png = d.read_info().map_err(|e| e.to_string())?;
        let info = png.info();
        if info.size() != self.size
            || info.interlaced
            || info.bit_depth != png::BitDepth::Sixteen
            || info.icc_profile.is_some()
            || info.trns.is_some()
            || info.animation_control.is_some()
            || info.coding_independent_code_points.is_some()
            || (info.srgb.is_none() && (info.gama_chunk.is_some() || info.chrm_chunk.is_some()))
        {
            return Err(
                "Use a non-interlaced, untagged or sRGB 16-bit PNG without color-key transparency."
                    .into(),
            );
        }
        let n = info.color_type.samples();
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        for _ in 0..self.size.1 {
            if !cancel.current() {
                return Err("Cancelled".into());
            }
            let row = png
                .next_row()
                .map_err(|e| e.to_string())?
                .ok_or("Missing PNG row.")?;
            for px in row.data().chunks_exact(2 * n) {
                let sample =
                    |i: usize| u16::from_be_bytes([px[i * 2], px[i * 2 + 1]]) as f32 / 65535.;
                let a = if n == 2 || n == 4 { sample(n - 1) } else { 1. };
                let rgb = if n < 3 {
                    [sample(0); 3]
                } else {
                    [sample(0), sample(1), sample(2)]
                };
                self.push(rgb.map(|v| linear(v) * a), a);
            }
        }
        png.finish().map_err(|e| e.to_string())
    }

    fn float(
        &mut self,
        input: BufReader<File>,
        codec: &str,
        cancel: &Cancellation,
    ) -> Result<(), String> {
        let format = if codec == "exr" {
            image::ImageFormat::OpenExr
        } else {
            image::ImageFormat::Hdr
        };
        let decoder = image::ImageReader::with_format(input, format)
            .into_decoder()
            .map_err(|e| e.to_string())?;
        if decoder.dimensions() != self.size
            || !matches!(
                decoder.color_type(),
                image::ColorType::Rgb32F | image::ColorType::Rgba32F
            )
        {
            return Err("Unexpected floating-point format.".into());
        }
        let stride = decoder.color_type().bytes_per_pixel() as usize;
        let mut data = Vec::new();
        let len = self.count() * stride;
        data.try_reserve_exact(len)
            .map_err(|_| "Insufficient memory for floating-point input.")?;
        data.resize(len, 0);
        decoder.read_image(&mut data).map_err(|e| e.to_string())?;
        for row in data.chunks(stride * self.size.0 as usize) {
            if !cancel.current() {
                return Err("Cancelled".into());
            }
            for px in row.chunks_exact(stride) {
                let sample = |i: usize| f32::from_ne_bytes(px.as_chunks::<4>().0[i]);
                let a = if stride == 16 {
                    sample(3).clamp(0., 1.)
                } else {
                    1.
                };
                self.push([sample(0), sample(1), sample(2)], a);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stores_extended_light_including_negative_gamut_components() {
        let mut out = Linear {
            size: (1, 1),
            bytes: Vec::new(),
        };
        out.push([12.5, -0.125, 1.], 1.);
        let values = out
            .bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f16::from_le_bytes(*b).to_f32())
            .collect::<Vec<_>>();
        assert_eq!(values, [12.5, -0.125, 1., 1.]);
    }
    #[test]
    #[ignore = "requires ULTRAPXL_HDR_DIR with tagged AVIFs"]
    fn linear_hdr_keeps_highlights() {
        let mut tested = 0;
        for item in std::fs::read_dir(std::env::var_os("ULTRAPXL_HDR_DIR").unwrap()).unwrap() {
            let path = item.unwrap().path();
            if !crate::supported(&path) {
                continue;
            }
            let mut d = crate::Decoder::default();
            let sdr = d.decode_bounded(&path, 256 << 20).unwrap();
            if !matches!(d.last_backend(), "avif-pq" | "avif-hlg" | "png16") {
                continue;
            }
            let linear = Linear::decode(
                &path,
                d.last_backend(),
                (sdr.width, sdr.height),
                &Cancellation::default(),
            )
            .unwrap();
            assert_eq!(linear.bytes.len(), sdr.pixels.len() * 2);
            let max = linear
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f16::from_le_bytes(*b).to_f32())
                .fold(0., f32::max);
            eprintln!("{} peak {max}", d.last_backend());
            if d.last_backend().starts_with("avif") {
                assert!(max > 1.);
                tested += 1
            }
        }
        assert!(tested > 0);
    }
}
