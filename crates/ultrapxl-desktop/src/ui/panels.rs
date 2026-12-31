//! Optional controls use the same DIP geometry for draw, hit testing and Fit.
use super::*;
use std::sync::Arc;
use ultrapxl_image::Image;
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
};

pub(super) struct Information<'a> {
    bounds: D2D_RECT_F,
    rows: std::borrow::Cow<'a, [(&'static str, String)]>,
    pub(super) location: Vec<String>,
    offset: usize,
}
impl<'a> Information<'a> {
    pub(super) fn new(
        bounds: D2D_RECT_F,
        folder: Option<&std::path::Path>,
        rows: std::borrow::Cow<'a, [(&'static str, String)]>,
        offset: usize,
    ) -> Self {
        // Use the same monospace columns for scrolling and painting. Allow
        // two cells for wide characters and prefer breaks at folder boundaries.
        let columns = ((bounds.right - bounds.left - 28.) / 7.25).floor().max(2.) as usize;
        let mut location = vec![];
        if let Some(path) = folder {
            let path = path.to_string_lossy();
            let mut rest = path.as_ref();
            while !rest.is_empty() {
                let mut end = 0;
                let mut used = 0;
                for ch in rest.chars() {
                    used += if ch.is_ascii() { 1 } else { 2 };
                    if used > columns {
                        break;
                    }
                    end += ch.len_utf8();
                }
                if end < rest.len()
                    && let Some(i) = rest[..end].rfind(['\\', '/'])
                {
                    end = i + 1;
                }
                location.push(rest[..end].to_owned());
                rest = &rest[end..];
            }
        }
        Self {
            bounds,
            rows,
            location,
            offset,
        }
    }
    fn count(&self) -> usize {
        self.rows.len() + self.location.len() + usize::from(!self.location.is_empty())
    }
    pub(super) fn limit(&self) -> usize {
        let lines = ((self.bounds.bottom - self.bounds.top - 40.) / 27.)
            .floor()
            .max(1.) as usize;
        self.count().saturating_sub(lines)
    }
    pub(super) fn thumb(&self) -> Option<D2D_RECT_F> {
        let r = self.bounds;
        let limit = self.limit();
        let track = r.bottom - r.top - 50.;
        if limit == 0 || track <= 0. {
            return None;
        }
        let visible = (self.count() - limit) as f32 / self.count() as f32;
        let thumb = (track * visible).max(16.).min(track);
        let offset = (track - thumb) * self.offset.min(limit) as f32 / limit as f32;
        Some(rect(r.right - 7., r.top + 45. + offset, 4., thumb))
    }
    pub(super) fn draw(&self, p: &Paint<'_>, c: &Palette) {
        let r = self.bounds;
        let width = r.right - r.left;
        let x = r.left + 14.;
        if let Some(bar) = self.thumb() {
            // This indicates position only. There is no thumb capture here.
            let (radius, ink) = c.scroll_thumb(false, false);
            p.fill(bar, radius as f32, ink);
        }
        let skip = self.offset.min(self.limit());
        let mut cy = r.top + 55.;
        if !self.location.is_empty() {
            if skip == 0 {
                p.label("Location", Style::Meta, c.muted, x, cy);
                cy += 27.;
            }
            for line in self.location.iter().skip(skip.saturating_sub(1)) {
                if cy + 12. > r.bottom {
                    return;
                }
                p.label(line, Style::Time, c.text, x, cy);
                cy += 27.;
            }
        }
        let label_width = if width < 235. { 0. } else { 97. };
        let header = self.count() - self.rows.len();
        for (name, value) in self.rows.iter().skip(skip.saturating_sub(header)) {
            if cy + 12. > r.bottom {
                break;
            }
            let line = if label_width == 0. {
                format!("{name}  {value}")
            } else {
                p.label(name, Style::Meta, c.muted, x, cy);
                value.clone()
            };
            let text = shorten(&line, width - label_width - 28., |s| {
                p.text.width(s, Style::Caption)
            });
            p.label(&text, Style::Caption, c.text, x + label_width, cy);
            cy += 27.;
        }
    }
}

const STRIP: f32 = 64.;
impl Model<'_> {
    pub fn canvas(&self) -> (f32, f32, f32, f32) {
        let (x, y, mut w, mut h) = canvas(self.w, self.h, self.fullscreen);
        if !self.fullscreen {
            if self.info {
                w -= (w * 0.48).min(306.);
            }
            if self.strip {
                h = (h - STRIP).max(0.);
            }
        }
        if self.video.is_some() && (!self.fullscreen || self.chrome) {
            h = (h - video::HEIGHT + if self.fullscreen { 0. } else { layout::FOOTER }).max(0.);
        }
        (x, y, w, h)
    }
    pub fn active_canvas(&self) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = self.canvas();
        if self.reference.is_some() {
            let half = ((w - 2.) * 0.5).max(0.);
            (x + w - half, y, half, h)
        } else {
            (x, y, w, h)
        }
    }
    pub fn reference_canvas(&self) -> (f32, f32, f32, f32) {
        let (_, y, w, h) = self.active_canvas();
        (self.canvas().0, y, w, h)
    }
    pub fn on_info(&self, x: f32, y: f32) -> bool {
        let (_, top, w, h) = self.canvas();
        self.info
            && !self.fullscreen
            && !self.empty
            && self.error.is_none()
            && x >= w
            && y >= top
            && y < top + h
    }
    pub(super) fn information(&self) -> Information<'_> {
        let (_, y, w, h) = self.canvas();
        Information::new(
            rect(w, y, self.w - w, h),
            self.location,
            self.rows.into(),
            self.offset,
        )
    }
    pub fn info_limit(&self) -> usize {
        self.information().limit()
    }
    /// Keep an odd number of slots so the selection can stay centered.
    pub fn strip_capacity(&self) -> usize {
        if self.fullscreen || !self.strip {
            0
        } else if self.w >= 760. {
            9
        } else if self.w >= 560. {
            7
        } else if self.w >= 360. {
            5
        } else {
            3
        }
    }
    pub fn on_strip(&self, x: f32, y: f32) -> bool {
        let (_, top, _, height) = self.canvas();
        self.strip_capacity() > 0
            && !self.empty
            && (0. ..self.w).contains(&x)
            && (top + height..top + height + STRIP).contains(&y)
    }
    fn tile(&self, n: usize) -> D2D_RECT_F {
        let (_, top, _, h) = self.canvas();
        let count = self.tiles.len() as f32;
        let step = ((self.w - 20.) / count).min(84.);
        rect(
            (self.w - count * step) / 2. + n as f32 * step + 3.,
            top + h + 8.,
            step - 6.,
            48.,
        )
    }
    pub fn tile_at(&self, x: f32, y: f32) -> Option<isize> {
        if self.fullscreen || !self.strip || self.tiles.is_empty() {
            return None;
        }
        self.tiles.iter().enumerate().find_map(|(i, t)| {
            let r = self.tile(i);
            (x >= r.left && x < r.right && y >= r.top && y < r.bottom).then_some(t.delta)
        })
    }
}

#[derive(Default)]
pub(super) struct Resources {
    logo: Option<(usize, bool, ID2D1Bitmap)>,
    pub(super) album: Option<(Arc<ultrapxl_image::Frame>, ID2D1Bitmap)>,
    tiles: Vec<(Arc<Image>, ID2D1Bitmap)>,
    grid: Option<(bool, ID2D1BitmapBrush)>,
}

impl Resources {
    pub(super) fn logo(&mut self, p: &Paint<'_>, m: &Model<'_>, bounds: D2D_RECT_F) -> Result<()> {
        let kind = if m.audio.is_some() {
            2
        } else if m.video.is_some() {
            1
        } else {
            0
        };
        if self
            .logo
            .as_ref()
            .is_none_or(|(id, linear, _)| *id != kind || *linear != p.linear)
        {
            let mut pixels = *[
                include_bytes!(concat!(env!("OUT_DIR"), "/UltraPXL.bgra")),
                include_bytes!(concat!(env!("OUT_DIR"), "/Video.bgra")),
                include_bytes!(concat!(env!("OUT_DIR"), "/Audio.bgra")),
            ][kind];
            if p.linear {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    let a = pixel[3] as f32;
                    if a > 0. {
                        for c in &mut pixel[..3] {
                            let s = *c as f32 / a;
                            let value = if s <= 0.04045 {
                                s / 12.92
                            } else {
                                ((s + 0.055) / 1.055).powf(2.4)
                            };
                            *c = (value * a).round() as u8;
                        }
                    }
                }
            }
            self.logo = Some((kind, p.linear, bitmap(p.target, 40, 40, &pixels, 96.)?));
        }
        // SAFETY: cached only for the lifetime of the current render target.
        unsafe {
            p.target.DrawBitmap(
                &self.logo.as_ref().unwrap().2,
                Some(&bounds),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        Ok(())
    }
    pub(super) fn cover(
        &mut self,
        rt: &ID2D1RenderTarget,
        frame: &Arc<ultrapxl_image::Frame>,
    ) -> Result<&ID2D1Bitmap> {
        if self
            .album
            .as_ref()
            .is_none_or(|(f, _)| !Arc::ptr_eq(f, frame))
        {
            let image = bitmap(
                rt,
                frame.width,
                frame.height,
                frame.as_bgra().expect("PNG output"),
                96.,
            )?;
            self.album = Some((frame.clone(), image))
        }
        Ok(&self.album.as_ref().unwrap().1)
    }
}
fn bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, pixels: &[u8], dpi: f32) -> Result<ID2D1Bitmap> {
    assert_eq!(pixels.len(), w as usize * h as usize * 4);
    // SAFETY: tightly packed premultiplied BGRA, copied synchronously.
    unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(pixels.as_ptr().cast()),
            w * 4,
            &D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
            },
        )
    }
}
impl Ui {
    pub fn reset_resources(&mut self) {
        self.panels = Resources::default();
    }
    pub fn checker(&mut self, rt: &ID2D1RenderTarget, bounds: D2D_RECT_F, dark: bool) {
        // SAFETY: brush and source belong to this target and drop on reset.
        unsafe {
            if self
                .panels
                .grid
                .as_ref()
                .is_none_or(|(theme, _)| *theme != dark)
            {
                let (a, b) = if dark { (49, 72) } else { (208, 246) };
                let data = [a, b, b, a].map(|v| [v, v, v, 255]);
                let Ok(tile) = bitmap(rt, 2, 2, data.as_flattened(), 8.) else {
                    return;
                };
                let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_WRAP,
                    extendModeY: D2D1_EXTEND_MODE_WRAP,
                    interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                };
                let Ok(brush) = rt.CreateBitmapBrush(&tile, Some(&props), None) else {
                    return;
                };
                self.panels.grid = Some((dark, brush));
            }
            if let Some((_, brush)) = &self.panels.grid {
                rt.FillRectangle(&bounds, brush);
            }
        }
    }
}
impl Resources {
    pub(super) fn draw(
        &mut self,
        p: &Paint<'_>,
        m: &Model<'_>,
        c: &Palette,
        monitor: Option<&ultrapxl_image::color::Transform>,
    ) -> Result<()> {
        self.tiles.retain(|(img, _)| {
            m.tiles
                .iter()
                .any(|t| t.image.as_ref().is_some_and(|a| Arc::ptr_eq(img, a)))
        });
        if m.fullscreen {
            return Ok(());
        }
        let (_, y, w, h) = m.canvas();
        if m.info && !m.empty && m.error.is_none() {
            let width = m.w - w;
            p.fill(rect(w, y, width, h), 0., c.title);
            p.fill(rect(w, y, 1., h), 0., c.edge);
            let mut title_x = w + 14.;
            if width >= 235. {
                icons::glyph(p, Button::Details, w + 22., y + 21., c.accent, c.title, m)?;
                title_x += 26.;
            }
            p.label(
                if m.video.is_some() {
                    "Video information"
                } else {
                    "Image information"
                },
                Style::Label,
                c.text,
                title_x,
                y + 21.,
            );
            icons::glyph(p, Button::Close, m.w - 19., y + 21., c.muted, c.title, m)?;
            p.fill(rect(w + 14., y + 40., width - 28., 1.), 0., c.edge);
            m.information().draw(p, c);
        }
        if let Some(note) = m.note {
            let line = shorten(note, w - 50., |s| p.text.width(s, Style::Meta));
            let badge = rect(8., y + 7., p.text.width(&line, Style::Meta) + 32., 28.);
            p.fill(badge, 6., c.panel);
            p.border(badge, 6., c.edge, 1.);
            if m.note_is_error {
                p.center("!", Style::Label, c.warning, 20., y + 21.);
            } else {
                p.dot(20., y + 21., 3., c.accent);
            }
            p.label(
                &line,
                Style::Meta,
                if m.note_is_error { c.warning } else { c.text },
                30.,
                y + 21.,
            );
        }
        if m.strip && !m.empty {
            p.fill(rect(0., y + h, m.w, STRIP), 0., c.title);
            p.fill(rect(0., y + h, m.w, 1.), 0., c.edge);
        }
        for (i, t) in m.tiles.iter().enumerate() {
            let r = m.tile(i);
            let (cx, cy) = ((r.left + r.right) / 2., (r.top + r.bottom) / 2.);
            let hovered = m.hovered_tile == Some(t.delta);
            p.fill(r, 6., if hovered { c.hover } else { c.panel });
            if let Some(img) = &t.image {
                let b = if let Some((_, b)) = self.tiles.iter().find(|(a, _)| Arc::ptr_eq(a, img)) {
                    b
                } else {
                    let mut copy;
                    let pixels = if let Some(t) = monitor {
                        copy = img.pixels.clone();
                        t.apply(&mut copy, &ultrapxl_image::Cancellation::default())
                            .map_err(|_| {
                                windows::core::Error::from(windows::Win32::Foundation::E_FAIL)
                            })?;
                        &copy
                    } else {
                        &img.pixels
                    };
                    self.tiles.push((
                        img.clone(),
                        bitmap(p.target, img.width, img.height, pixels, 96.)?,
                    ));
                    &self.tiles.last().unwrap().1
                };
                let scale = ((r.right - r.left - 6.) / img.width as f32)
                    .min((r.bottom - r.top - 6.) / img.height as f32);
                let (w, h) = (img.width as f32 * scale, img.height as f32 * scale);
                // SAFETY: the cached bitmap is owned by this render target.
                unsafe {
                    p.target.DrawBitmap(
                        b,
                        Some(&rect(cx - w / 2., cy - h / 2., w, h)),
                        1.,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            } else if t.pending {
                for dx in [-6., 0., 6.] {
                    p.dot(cx + dx, cy, 1.5, c.muted);
                }
            } else if t.audio {
                p.center("\u{e8d6}", Style::Icon, c.accent, cx, cy);
            } else if !t.video {
                p.border(rect(cx - 9., cy - 7., 18., 14.), 2., c.muted, 1.);
                p.dot(cx + 4., cy - 3., 1.5, c.muted);
                p.segment((cx - 9., cy + 4.), (cx - 3., cy - 2.), c.muted, 1.);
                p.segment((cx - 3., cy - 2.), (cx + 6., cy + 7.), c.muted, 1.);
            }
            if t.video && !t.pending {
                let (cx, cy) = if t.image.is_some() {
                    (r.right - 12., r.bottom - 12.)
                } else {
                    (cx, cy)
                };
                p.overlay(rect(cx - 8., cy - 8., 16., 16.), 8., 0, 0.74);
                p.polygon(
                    &[(cx - 2., cy - 3.5), (cx + 4., cy), (cx - 2., cy + 3.5)],
                    0xffffff,
                )?;
            }
            if t.delta == 0 {
                p.border(r, 6., c.accent, 2.);
                p.fill(rect(cx - 8., r.bottom + 3., 16., 2.), 1., c.accent);
            } else if hovered {
                p.border(r, 6., c.muted, 1.);
            }
        }
        Ok(())
    }
}
