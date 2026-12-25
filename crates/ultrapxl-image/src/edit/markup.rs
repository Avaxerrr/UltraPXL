use super::{Picture, Raster, adjust::box_blur, associate};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use image::{Rgba, imageops};

pub struct Mark<'a> {
    pub tool: &'a str,
    pub points: &'a [[f32; 2]],
    pub color: [u8; 3],
    pub size: f32,
    pub text: &'a str,
}

// Straight-alpha source over, including anti-aliased edge coverage.
fn blend(img: &mut Raster, x: i32, y: i32, color: [u16; 3], alpha: f32) {
    if alpha <= 0. || x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let p = &mut img[(x as u32, y as u32)];
    if alpha >= 1. {
        *p = Rgba([color[0], color[1], color[2], 65535]);
    } else {
        let back = (1. - alpha) * p[3] as f32 / 65535.;
        let a = alpha + back;
        for (v, c) in p.0.iter_mut().zip(color) {
            *v = ((f32::from(c) * alpha + f32::from(*v) * back) / a).round() as u16;
        }
        p[3] = (a * 65535.).round() as u16;
    }
}

fn line(img: &mut Raster, [ax, ay]: [f32; 2], [bx, by]: [f32; 2], color: [u16; 3], size: f32) {
    let radius = (size + 1.) * 0.5;
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = (dx * dx + dy * dy).max(0.0001);
    let x0 = ax.min(bx) - radius;
    let x1 = ax.max(bx) + radius;
    for y in ((ay.min(by) - radius) as i32).max(0)
        ..=((ay.max(by) + radius) as i32).min(img.height() as i32 - 1)
    {
        let v = y as f32 - ay;
        let (lo, hi) = if dy.abs() < 0.001 {
            (x0, x1)
        } else {
            let center = ax + dx * v / dy;
            let w = radius * (1. + (dx / dy).abs());
            (x0.max(center - w), x1.min(center + w))
        };
        for x in (lo as i32).max(0)..=(hi as i32).min(img.width() as i32 - 1) {
            let u = x as f32 - ax;
            let t = ((u * dx + v * dy) / len2).clamp(0., 1.);
            let dist = ((u - t * dx).powi(2) + (v - t * dy).powi(2)).sqrt();
            blend(img, x, y, color, radius - dist);
        }
    }
}

fn text(
    img: &mut Raster,
    [x, y]: [f32; 2],
    s: &str,
    color: [u16; 3],
    size: f32,
) -> Result<(), String> {
    let font_path =
        std::path::PathBuf::from(std::env::var_os("WINDIR").ok_or("Missing Windows directory.")?)
            .join("Fonts")
            .join("segoeui.ttf");
    let font =
        FontArc::try_from_vec(std::fs::read(font_path).map_err(|_| "Cannot read Segoe UI.")?)
            .map_err(|_| "Invalid font.")?;
    let font = font.as_scaled(size.clamp(1., 1024.));
    let mut at = point(x, y + font.ascent());
    for c in s.chars().take(1024) {
        if c == '\n' {
            at.x = x;
            at.y += font.height() + font.line_gap();
            continue;
        }
        if at.x >= img.width() as f32 {
            continue;
        }
        let mut glyph = font.scaled_glyph(c);
        glyph.position = at;
        at.x += font.h_advance(glyph.id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|u, v, a| {
                blend(
                    img,
                    bounds.min.x as i32 + u as i32,
                    bounds.min.y as i32 + v as i32,
                    color,
                    a,
                )
            });
        }
    }
    Ok(())
}

impl Picture {
    pub fn mark(&mut self, m: Mark<'_>, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        let (w, h) = self.size();
        let img = &mut self.pixels;
        let xy = |p: &[f32; 2]| {
            [
                p[0].clamp(0., 1.) * (w - 1) as f32,
                p[1].clamp(0., 1.) * (h - 1) as f32,
            ]
        };
        let color = m.color.map(|v| u16::from(v) * 257);
        let size = m.size.clamp(1., 1024.);
        let Some(a) = m.points.first().map(xy) else {
            return Ok(());
        };
        let b = m.points.last().map(xy).unwrap();
        let (x, y) = (a[0].min(b[0]).round() as u32, a[1].min(b[1]).round() as u32);
        let (rw, rh) = (
            a[0].max(b[0]).round() as u32 - x + 1,
            a[1].max(b[1]).round() as u32 - y + 1,
        );
        match m.tool {
            "pen" => {
                let mut prev = a;
                for p in m.points.iter().map(xy) {
                    if cancel() {
                        return Err("Cancelled.".into());
                    }
                    line(img, prev, p, color, size);
                    prev = p;
                }
            }
            "arrow" => {
                line(img, a, b, color, size);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = (size * 4. / dx.hypot(dy)).min(0.5);
                for f in [-0.5, 0.5] {
                    line(
                        img,
                        b,
                        [b[0] - t * (dx + f * dy), b[1] - t * (dy - f * dx)],
                        color,
                        size,
                    );
                }
            }
            "rectangle" => {
                for c in [[a[0], b[1]], [b[0], a[1]]] {
                    line(img, a, c, color, size);
                    line(img, b, c, color, size);
                }
            }
            "blur" => {
                let mut region = imageops::crop_imm(img, x, y, rw, rh).to_image();
                if self.info.alpha {
                    associate(&mut region, true)
                }
                for _ in 0..3 {
                    if cancel() {
                        return Err("Cancelled.".into());
                    }
                    box_blur(&mut region, size.round() as u32)
                }
                if self.info.alpha {
                    associate(&mut region, false)
                }
                imageops::replace(img, &region, x.into(), y.into());
            }
            "pixelate" => {
                let step = (size.round() as u32).max(2);
                for j in (y..y + rh).step_by(step as usize) {
                    for i in (x..x + rw).step_by(step as usize) {
                        let ew = (i + step).min(x + rw);
                        let eh = (j + step).min(y + rh);
                        let v = img[((i + ew) / 2, (j + eh) / 2)];
                        for b in j..eh {
                            for a in i..ew {
                                img[(a, b)] = v
                            }
                        }
                    }
                }
            }
            "text" => text(img, a, m.text, color, size)?,
            _ => return Err("Unsupported markup type.".into()),
        }
        Ok(())
    }
}
