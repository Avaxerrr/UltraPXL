//! Exact JPEG geometry. Never let the coefficient codec round a crop to
//! an earlier MCU boundary or discard a partial edge block.
use super::{Info, Options, Picture, encode::metadata, error};
use libjpeg_turbo_rs::{
    CropRegion, MarkerCopyMode, TransformOp, TransformOptions, decode::marker::MarkerReader,
    encode::marker_writer, transform_jpeg_with_options,
};
use std::{fs::File, io::Read, path::Path};

pub(super) fn density(head: &[u8]) -> u16 {
    if head.starts_with(b"\xff\xd8\xff\xe0")
        && head.get(6..11) == Some(b"JFIF\0")
        && head.len() >= 18
    {
        let x = u16::from_be_bytes([head[14], head[15]]);
        return match head[13] {
            1 => x,
            2 => (x as f32 * 2.54).round() as u16,
            _ => 0,
        };
    }
    if let Some(mut rest) = head.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        while rest.len() >= 12 {
            let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            if &rest[4..8] == b"IDAT" {
                break;
            }
            if &rest[4..8] == b"pHYs" && len == 9 && rest.get(16) == Some(&1) {
                let x = u32::from_be_bytes(rest[8..12].try_into().unwrap());
                return (x as f32 * 0.0254).round() as u16;
            }
            let Some(next) = rest.get(len + 12..) else {
                break;
            };
            rest = next;
        }
    }
    0
}

pub struct JpegTransform {
    op: TransformOp,
    crop: Option<CropRegion>,
    expected: (u32, u32),
}
impl Info {
    pub fn jpeg_transform(
        self,
        crop: Option<[u32; 4]>,
        turns: u8,
        flip_x: bool,
        flip_y: bool,
    ) -> Option<JpegTransform> {
        use TransformOp::*;
        let (mut gw, mut gh, orientation) = self.jpeg?;
        let (mut w, mut h) = (self.width, self.height);
        if w * h > 32_000_000 {
            return Option::None;
        }
        // EXIF rendered as quarter turns followed by a horizontal mirror.
        let (r, f) = match orientation {
            1 => (0, false),
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (1, true),
            6 => (1, false),
            7 => (3, true),
            8 => (3, false),
            _ => return Option::None,
        };
        if r % 2 == 1 {
            std::mem::swap(&mut gw, &mut gh)
        }
        let turns = turns % 4;
        let rotation = (r + if f { 4 - turns } else { turns } + 2 * u8::from(flip_y)) % 4;
        let op = match (rotation, f ^ flip_x ^ flip_y) {
            (0, false) => None,
            (0, true) => HFlip,
            (1, false) => Rot90,
            (1, true) => Transpose,
            (2, false) => Rot180,
            (2, true) => VFlip,
            (3, false) => Rot270,
            _ => Transverse,
        };
        if op != None && (!w.is_multiple_of(gw) || !h.is_multiple_of(gh)) {
            return Option::None;
        }
        let [mut x, mut y, mut cw, mut ch] = crop.unwrap_or([0, 0, w, h]);
        if cw == 0
            || ch == 0
            || x.checked_add(cw)? > w
            || y.checked_add(ch)? > h
            || !x.is_multiple_of(gw)
            || !y.is_multiple_of(gh)
            || cw + x != w && !cw.is_multiple_of(gw)
            || ch + y != h && !ch.is_multiple_of(gh)
        {
            return Option::None;
        }
        // libjpeg performs the crop in transformed coordinates.
        for _ in 0..turns {
            (x, y, cw, ch, w, h) = (h - y - ch, x, ch, cw, h, w);
        }
        if flip_x {
            x = w - x - cw
        }
        if flip_y {
            y = h - y - ch
        }
        Some(JpegTransform {
            op,
            crop: crop.map(|_| CropRegion {
                x: x as usize,
                y: y as usize,
                width: cw as usize,
                height: ch as usize,
            }),
            expected: (cw, ch),
        })
    }
}
impl JpegTransform {
    pub fn apply(
        self,
        source: &Path,
        picture: Picture,
        opts: &Options<'_>,
    ) -> Result<Vec<u8>, String> {
        drop(picture.pixels);
        let mut data = Vec::new();
        File::open(source)
            .map_err(error)?
            .take((16 << 20) + 1)
            .read_to_end(&mut data)
            .map_err(error)?;
        if data.len() > 16 << 20 || !data.ends_with(&[0xff, 0xd9]) {
            return Err(
                "Incomplete or oversized JPEG. Choose PNG to preserve the rendered pixels.".into(),
            );
        }
        let params = TransformOptions {
            op: self.op,
            crop: self.crop,
            perfect: true,
            copy_markers: MarkerCopyMode::None,
            progressive: opts.progressive,
            ..Default::default()
        };
        let mut output = transform_jpeg_with_options(&data, &params)
            .map_err(|e| format!("JPEG cannot be transformed exactly. Choose PNG. {e}"))?;
        let frame = MarkerReader::new(&output)
            .read_markers()
            .map_err(error)?
            .frame;
        if self.expected != (frame.width.into(), frame.height.into()) {
            return Err("JPEG has unaligned edges. Choose PNG.".into());
        }
        let mut tags = Vec::new();
        if opts.metadata
            && let Some(raw) = picture.exif
        {
            let bytes = metadata(raw, opts.gps, opts.dpi)?;
            if bytes.len() > 65527 {
                return Err("EXIF is too large for JPEG. Turn off Keep metadata.".into());
            }
            marker_writer::write_app1_exif(&mut tags, &bytes);
        }
        if let Some(profile) = picture.icc {
            marker_writer::write_app2_icc(&mut tags, &profile)
        }
        let start = if output.get(2..6) == Some(b"\xff\xe0\x00\x10")
            && output.get(6..11) == Some(b"JFIF\0")
        {
            20
        } else {
            2
        };
        output.splice(start..start, tags);
        Ok(output)
    }
}
