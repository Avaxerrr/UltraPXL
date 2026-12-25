use super::{Picture, Raster, associate};
use image::Rgba;

#[derive(Default, PartialEq)]
pub struct Adjust {
    pub exposure: f64,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub temperature: i32,
    pub shadows: i32,
    pub highlights: i32,
    pub sharpen: u8,
    pub denoise: u8,
}

impl Picture {
    pub fn adjust(&mut self, a: &Adjust, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        if *a == Adjust::default() {
            return Ok(());
        }
        let signed = |i: i32| i.clamp(-100, 100) as f32 / 100.;
        let light = 2f32.powf(a.exposure.clamp(-10., 10.) as f32 / 2.2);
        let brightness = signed(a.brightness) * 0.5;
        let contrast = 2f32.powf(2. * signed(a.contrast));
        let saturation = 1. + signed(a.saturation);
        let warmth = signed(a.temperature) * 0.3;
        let highlights = signed(a.highlights);
        let shadows = signed(a.shadows);
        let curve: Vec<f32> = (0..=65535)
            .map(|v| {
                let x = (v as f32 / 65535. * light + brightness).clamp(0., 1.);
                let offset = 1.6 * x * (1. - x) * (highlights * x + shadows * (1. - x));
                ((x + offset - 0.5) * contrast + 0.5) * 65535.
            })
            .collect();
        for row in self.pixels.rows_mut() {
            if cancel() {
                return Err("Cancelled.".into());
            }
            for p in row {
                let [r, g, b, _] = p.0.map(|v| curve[v as usize]);
                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                for (color, value) in
                    p.0.iter_mut()
                        .zip([r * (1. + warmth), g, b * (1. - warmth)])
                {
                    *color = (luma + (value - luma) * saturation).round() as u16;
                }
            }
        }
        if a.sharpen != 0 || a.denoise != 0 {
            let mut blurred = self.pixels.clone();
            if self.info.alpha {
                associate(&mut blurred, true)
            }
            box_blur(&mut blurred, 1);
            if self.info.alpha {
                associate(&mut blurred, false)
            }
            let sharpen = a.sharpen as f32 / 45.;
            let smooth = a.denoise as f32 / 100.;
            for (p, b) in self.pixels.pixels_mut().zip(blurred.pixels()) {
                for (c, &other) in p.0[..3].iter_mut().zip(&b.0) {
                    let diff = f32::from(*c) - f32::from(other);
                    // Denoise low-contrast detail but retain edges.
                    let weight = (1. - diff.abs() / 10000.).max(0.);
                    *c = (f32::from(*c) + diff * (sharpen - weight * smooth)).round() as u16;
                }
            }
        }
        Ok(())
    }
}

// Sliding windows bound work by region area regardless of blur strength.
pub(super) fn box_blur(raster: &mut Raster, radius: u32) {
    let (w, h) = raster.dimensions();
    let mut tmp = vec![Rgba([0; 4]); w.max(h) as usize];
    for vertical in [false, true] {
        let (lines, len) = if vertical { (w, h) } else { (h, w) };
        for n in 0..lines {
            let loc = |i| if vertical { (n, i) } else { (i, n) };
            for i in 0..len {
                let (x, y) = loc(i);
                tmp[i as usize] = raster[(x, y)];
            }
            let mut sum = [0; 4];
            let mut left = 0u32;
            let mut right = 0u32;
            for i in 0..len {
                while left < i.saturating_sub(radius) {
                    for (v, c) in sum.iter_mut().zip(tmp[left as usize].0) {
                        *v -= u32::from(c)
                    }
                    left += 1;
                }
                while right < (i + radius + 1).min(len) {
                    for (v, c) in sum.iter_mut().zip(tmp[right as usize].0) {
                        *v += u32::from(c)
                    }
                    right += 1;
                }
                raster[loc(i)] = Rgba(sum.map(|v| (v / (right - left)) as u16));
            }
        }
    }
}
