//! Worker-side, source-based photo editing. Keep straight (unassociated) RGBA16
//! until output conversion. The display cache is never an export source.
use crate::{Cancellation, Decoder, Image, MAX_BYTES, animation::Animation};
use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageFormat, ImageReader, Rgba, imageops};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

mod adjust;
mod dct;
mod encode;
mod markup;
pub use dct::JpegTransform;
#[cfg(test)]
mod tests;
pub use adjust::Adjust;
pub use encode::{Options, WebpTags};
pub use markup::Mark;

type Raster = ImageBuffer<Rgba<u16>, Vec<u16>>;
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub depth: u8,
    pub alpha: bool,
    pub profile: bool,
    pub exif: bool,
    pub display_fallback: bool,
    jpeg: Option<(u32, u32, u8)>,
    pub dpi: u16,
}
#[derive(Clone)]
pub struct Picture {
    pub info: Info,
    pixels: Raster,
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    let len = Image::byte_len(width, height)? * 2;
    if len > MAX_BYTES as usize || len > 128 << 20 && !crate::can_open_large(len as u64) {
        return Err("Photo edit exceeds 67 MP or available memory. Try a smaller image.".into());
    }
    Ok(())
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Picture {
    pub fn open(
        path: &Path,
        page: u32,
        frame: u32,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        if frame > 0 {
            let mut animation = Animation::open(path)?.ok_or("This file has no animation.")?;
            for i in 0..=frame {
                if cancel() {
                    return Err("Cancelled.".into());
                }
                let next = animation
                    .next_frame()?
                    .ok_or("Frame is outside this animation.")?;
                if i == frame {
                    return Self::from_view(next.image.into());
                }
            }
        }
        if page == 0 {
            let file = File::open(path).map_err(error)?;
            let len = file.metadata().map_err(error)?.len();
            let mut input = BufReader::with_capacity(64 << 10, file);
            let head = input.fill_buf().map_err(error)?;
            let grid = if head.starts_with(b"\xff\xd8") && len <= 16 << 20 {
                crate::jpeg::edit_grid(head)
            } else {
                None
            };
            let dpi = dct::density(head);
            let mut reader = ImageReader::new(input)
                .with_guessed_format()
                .map_err(error)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(32768);
            limits.max_image_height = Some(32768);
            reader.limits(limits);
            if matches!(
                reader.format(),
                Some(
                    ImageFormat::Jpeg
                        | ImageFormat::Png
                        | ImageFormat::WebP
                        | ImageFormat::Tiff
                        | ImageFormat::Bmp
                        | ImageFormat::Farbfeld
                        | ImageFormat::Pnm
                        | ImageFormat::Qoi
                )
            ) && !(reader.format() == Some(ImageFormat::Jpeg) && len > 64 << 20)
                && let Ok(mut decoder) = reader.into_decoder()
            {
                let (w, h) = decoder.dimensions();
                check_size(w, h)?;
                let color = decoder.color_type();
                let depth = (color.bits_per_pixel() / u16::from(color.channel_count())) as u8;
                let mut exif = decoder
                    .exif_metadata()
                    .ok()
                    .flatten()
                    .filter(|m| m.len() <= 1 << 20);
                if let Some(data) = &mut exif
                    && data.starts_with(b"Exif\0\0")
                {
                    data.drain(..6);
                }
                let orientation = exif
                    .as_deref()
                    .and_then(image::metadata::Orientation::from_exif_chunk)
                    .or_else(|| decoder.orientation().ok())
                    .unwrap_or(image::metadata::Orientation::NoTransforms);
                let icc = decoder
                    .icc_profile()
                    .ok()
                    .flatten()
                    .filter(|p| crate::color::Transform::source(p).is_ok());
                if depth <= 16
                    && let Ok(mut image) = DynamicImage::from_decoder(decoder)
                {
                    image.apply_orientation(orientation);
                    let info = Info {
                        width: image.width(),
                        height: image.height(),
                        depth,
                        alpha: color.has_alpha(),
                        profile: icc.is_some(),
                        exif: exif.is_some(),
                        display_fallback: false,
                        jpeg: grid.map(|(x, y)| (x, y, orientation.to_exif())),
                        dpi,
                    };
                    return Ok(Self {
                        pixels: image.into_rgba16(),
                        info,
                        icc,
                        exif,
                    });
                }
            }
        }
        let mut decoder = Decoder::default();
        let admit = |bytes| bytes <= MAX_BYTES as usize / 2;
        let token = Cancellation::default();
        let source = if page > 0
            || path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("ico"))
        {
            decoder.decode_page(path, page, admit, &token)?
        } else {
            decoder.decode_for_display(path, admit, &token)?
        };
        Self::from_view(source)
    }
    fn from_view(source: crate::Frame) -> Result<Self, String> {
        let (width, height) = (source.width, source.height);
        check_size(width, height)?;
        let mut alpha = false;
        let pixels = Raster::from_fn(width, height, |x, y| {
            let rgba = source.rgba(x, y);
            alpha |= rgba[3] != 255;
            Rgba(rgba.map(|v| u16::from(v) * 257))
        });
        Ok(Self {
            pixels,
            info: Info {
                width,
                height,
                depth: 8,
                alpha,
                profile: false,
                exif: false,
                display_fallback: true,
                jpeg: None,
                dpi: 0,
            },
            icc: None,
            exif: None,
        })
    }
    pub fn size(&self) -> (u32, u32) {
        self.pixels.dimensions()
    }
    pub fn to_srgb(&mut self) -> Result<(), String> {
        if let Some(p) = self.icc.take() {
            crate::color::apply_rgb16(&p, &mut self.pixels)?;
        }
        Ok(())
    }
    pub fn resize(&mut self, w: u32, h: u32, method: &str) -> Result<(), String> {
        use imageops::FilterType::*;
        if self.size() == (w, h) {
            return Ok(());
        }
        check_size(w, h)?;
        // imageops uses a float RGBA intermediate of source width × target height.
        if u64::from(self.pixels.width()) * u64::from(h) * 16 > MAX_BYTES {
            return Err("Resize needs too much temporary memory.".into());
        }
        let filter = match method {
            "nearest" => Nearest,
            "linear" => Triangle,
            "cubic" => CatmullRom,
            _ => Lanczos3,
        };
        let alpha = self.info.alpha && method != "nearest";
        if alpha {
            associate(&mut self.pixels, true)
        }
        self.pixels = imageops::resize(&self.pixels, w, h, filter);
        if alpha {
            associate(&mut self.pixels, false)
        }
        Ok(())
    }
    pub fn transform(
        &mut self,
        crop: Option<[u32; 4]>,
        turns: u8,
        flip_x: bool,
        flip_y: bool,
        angle: f64,
    ) -> Result<(), String> {
        if let Some([x, y, w, h]) = crop {
            let (sw, sh) = self.size();
            if w == 0 || h == 0 || x >= sw || y >= sh || w > sw - x || h > sh - y {
                return Err("Crop must fit inside the original image.".into());
            }
            if (w, h) != (sw, sh) {
                self.pixels = imageops::crop_imm(&self.pixels, x, y, w, h).to_image();
            }
        }
        match turns % 4 {
            1 => self.pixels = imageops::rotate90(&self.pixels),
            2 => imageops::rotate180_in_place(&mut self.pixels),
            3 => self.pixels = imageops::rotate270(&self.pixels),
            _ => {}
        }
        if flip_x {
            imageops::flip_horizontal_in_place(&mut self.pixels)
        }
        if flip_y {
            imageops::flip_vertical_in_place(&mut self.pixels)
        }
        if !angle.is_finite() || angle.abs() > 180. {
            return Err("Invalid straightening angle.".into());
        }
        if angle != 0. {
            let (w, h) = self.size();
            let (cx, cy) = ((w - 1) as f32 * 0.5, (h - 1) as f32 * 0.5);
            let (s, c) = (angle as f32).to_radians().sin_cos();
            // Zoom enough to keep the rotated image covering the output.
            let scale = c.abs() + s.abs() * w.max(h) as f32 / w.min(h) as f32;
            if self.info.alpha {
                associate(&mut self.pixels, true)
            }
            self.pixels = Raster::from_fn(w, h, |x, y| {
                let x = (x as f32 - cx) / scale;
                let y = (y as f32 - cy) / scale;
                imageops::interpolate_bilinear(
                    &self.pixels,
                    (x * c + y * s + cx).clamp(0., 2. * cx),
                    (y * c - x * s + cy).clamp(0., 2. * cy),
                )
                .unwrap()
            });
            if self.info.alpha {
                associate(&mut self.pixels, false)
            }
        }
        Ok(())
    }

    pub fn preview(mut self) -> Result<Image, String> {
        self.to_srgb()?;
        let (width, height) = self.size();
        let mut pixels = DynamicImage::ImageRgba16(self.pixels)
            .into_rgba8()
            .into_raw();
        crate::premultiply_rgba(&mut pixels);
        Ok(Image {
            width,
            height,
            pixels,
        })
    }
}

fn associate(pixels: &mut Raster, forward: bool) {
    for p in pixels.pixels_mut() {
        let a = u32::from(p[3]);
        if a == 65535 {
            continue;
        }
        for c in &mut p.0[..3] {
            let v = u32::from(*c);
            *c = if forward {
                (v * a + 32767) / 65535
            } else {
                (v * 65535 + a / 2).checked_div(a).unwrap_or(0).min(65535)
            } as u16;
        }
    }
}
