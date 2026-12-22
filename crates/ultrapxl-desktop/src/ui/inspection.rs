//! Non-interactive overlays in the image canvas. The pointer and renderer
//! share a physical-pixel transform, including exact-size pixel alignment.
use super::*;
use crate::runtime::{Photo, extras::Histogram};
use std::sync::Arc;
use ultrapxl_core::Viewport;
use ultrapxl_image::Frame;

pub struct Reference {
    pub id: u64,
    pub photo: Arc<Photo>,
    pub title: String,
}

pub struct Probe<'a> {
    pub view: &'a Viewport,
    pub current: &'a Frame,
    pub cursor: Option<(f32, f32)>,
    pub ratio: f32,
}

pub struct Placement {
    pub a: f32,
    pub s: f32,
    pub x: f32,
    pub y: f32,
}

impl Placement {
    pub fn new(img: &Frame, view: &Viewport, ratio: f32, canvas: (f32, f32, f32, f32)) -> Self {
        let (cx, cy) = view.center();
        let (a, s) = match view.turns() % 4 {
            1 => (0., 1.),
            2 => (-1., 0.),
            3 => (0., -1.),
            _ => (1., 0.),
        };
        let width = img.width as f32 * view.scale();
        let height = img.height as f32 * view.scale();
        let snap = |v: f32| if view.scale() == 1. { v.round() } else { v };
        Self {
            a,
            s,
            x: snap(canvas.0 * ratio + cx - (a * width - s * height) * 0.5),
            y: snap(canvas.1 * ratio + cy - (s * width + a * height) * 0.5),
        }
    }

    fn sample(&self, cursor: (f32, f32), scale: f32, img: &Frame) -> Option<(u32, u32)> {
        let dx = cursor.0 + 0.5 - self.x;
        let dy = cursor.1 + 0.5 - self.y;
        let x = (self.a * dx + self.s * dy) / scale;
        let y = (self.a * dy - self.s * dx) / scale;
        ((0. ..img.width as f32).contains(&x) && (0. ..img.height as f32).contains(&y))
            .then_some((x as u32, y as u32))
    }
}

impl Probe<'_> {
    fn read(&self, m: &Model<'_>) -> Option<(u32, u32, [u8; 4])> {
        let cursor = self.cursor?;
        let (px, py) = (cursor.0 / self.ratio, cursor.1 / self.ratio);
        let mut canvas = m.active_canvas();
        let linked;
        let (view, img) = if let Some(left) = m.reference
            && px < canvas.0
        {
            canvas = m.reference_canvas();
            let img = &left.photo.image;
            linked = self.view.linked(img.width, img.height);
            (&linked, img)
        } else {
            (self.view, self.current)
        };
        let (x, y, w, h) = canvas;
        if !(x..x + w).contains(&px) || !(y..y + h).contains(&py) {
            return None;
        }
        let placement = Placement::new(img, view, self.ratio, canvas);
        let (x, y) = placement.sample(cursor, view.scale(), img)?;
        Some((x, y, img.rgba(x, y)))
    }
}

pub(super) fn draw(p: &Paint<'_>, m: &Model<'_>, c: &Palette) {
    if m.empty || m.error.is_some() || !m.has_image {
        return;
    }
    let (x, y, w, h) = m.canvas();
    if let Some(left) = m.reference {
        let (right, _, half, _) = m.active_canvas();
        p.fill(rect(right - 2., y, 2., h), 0., c.edge);
        if half >= 80. && h > 60. {
            let current = if m.loading { "Opening…" } else { m.title };
            for (start, kind, name) in [(x, "Pinned", &*left.title), (right, "Current", current)] {
                let caption = format!("{kind}   {name}");
                let label = shorten(&caption, half - 36., |s| p.text.width(s, Style::Meta));
                let width = p.text.width(&label, Style::Meta);
                p.fill(rect(start + 8., y + 8., width + 18., 24.), 6., c.panel);
                p.label(&label, Style::Meta, c.text, start + 17., y + 20.);
            }
        }
    }
    let bottom = y + h
        - if m.fullscreen && m.chrome {
            layout::FOOTER + 10.
        } else {
            10.
        };
    if let Some(probe) = &m.probe
        && w >= 140.
        && bottom > y + 40.
    {
        let (label, color) = if let Some((x, y, [r, g, b, a])) = probe.read(m) {
            let hex = u32::from_be_bytes([0, r, g, b]);
            (
                format!("X {x}   Y {y}     #{hex:06X}     R {r}  G {g}  B {b}  A {a}"),
                Some(hex),
            )
        } else {
            ("Move over a photo to sample a pixel".into(), None)
        };
        let label = shorten(&label, w - 56., |s| p.text.width(s, Style::Meta));
        let width = p.text.width(&label, Style::Meta) + 42.;
        // Move the badge away from the sample when inspecting the bottom edge.
        let cy = if probe
            .cursor
            .is_some_and(|(_, py)| py / probe.ratio > bottom - 36.)
        {
            y + if m.reference.is_some() { 52. } else { 24. }
        } else {
            bottom - 14.
        };
        p.fill(rect(x + 8., cy - 14., width, 28.), 7., c.panel);
        p.dot(x + 23., cy, 7., c.muted);
        p.dot(x + 23., cy, 6., color.unwrap_or(c.panel));
        p.label(&label, Style::Meta, c.text, x + 36., cy);
    }
    if let Some(bins) = m.histogram
        && w >= 168.
        && h >= 175.
    {
        let right = x + w - 9.;
        let top = y + if m.reference.is_some() { 40. } else { 9. };
        histogram(p, c, bins, right, top, (w - 18.).min(286.));
    }
}

fn histogram(p: &Paint<'_>, c: &Palette, bins: &Histogram, right: f32, y: f32, w: f32) {
    let left = right - w;
    p.fill(rect(left, y, w, 105.), 8., c.panel);
    p.label("RGB + luma", Style::Label, c.text, left + 10., y + 14.);
    p.label("0 – 255", Style::Meta, c.muted, right - 54., y + 14.);
    let step = (w - 20.) / 255.;
    let base = y + 95.;
    p.segment((left + 10., base), (right - 10., base), c.edge, 1.);
    let peak = bins.iter().flatten().copied().max().unwrap_or(0).max(1);
    let scale = 65. / (peak as f32).sqrt();
    let colors = [0xe25555, 0x41b877, 0x5997ff, c.text];
    for (channel, color) in bins.iter().zip(colors) {
        let point = |i: usize| {
            (
                left + 10. + i as f32 * step,
                base - (channel[i] as f32).sqrt() * scale,
            )
        };
        for i in 1..256 {
            if channel[i - 1] != 0 || channel[i] != 0 {
                p.segment(point(i - 1), point(i), color, 1.25);
            }
        }
    }
}

#[test]
fn pointer_follows_rendered_pixels_at_every_turn_and_fractional_dpi() {
    let img = Frame::from_gray(3, 2, vec![0, 1, 2, 3, 4, 5]).unwrap();
    let mut view = Viewport::default();
    view.resize(150., 100.);
    view.set_image(3, 2);
    view.actual();
    for turn in 0..4 {
        let pos = Placement::new(&img, &view, 1.25, (11., 5., 120., 80.));
        let origin = (if turn % 2 == 0 { 88. } else { 89. }, 56.);
        for y in 0..2 {
            for x in 0..3 {
                let (dx, dy) = match turn {
                    0 => (x, y),
                    1 => (1 - y, x),
                    2 => (2 - x, 1 - y),
                    _ => (y, 2 - x),
                };
                let xy = (origin.0 - 1. + dx as f32, origin.1 - 1. + dy as f32);
                assert_eq!(pos.sample(xy, 1., &img), Some((x, y)), "turn {turn}");
            }
        }
        assert!(pos.sample((0., 0.), 1., &img).is_none());
        view.rotate(true);
    }
}
