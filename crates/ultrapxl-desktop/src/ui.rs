//! Native custom frame, image controls, and status. All dimensions are DIPs.
mod access;
pub use access::{Contrast, high_contrast};
mod draw;
mod inspection;
pub use inspection::{Placement, Probe, Reference};
mod panels;

mod icons;
mod layout;
#[cfg(test)]
mod tests;

use draw::{Paint, Style, Text, rect};
use layout::{Control, Layout};
pub use layout::{TITLE_HEIGHT, canvas, hit};
use windows::Win32::Graphics::Direct2D::{
    Common::D2D1_COLOR_F, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::core::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Open,
    Menu,
    Minimize,
    Maximize,
    Close,
    ZoomOut,
    Zoom,
    ZoomIn,
    Previous,
    Play,
    Next,
    Left,
    Right,
    Fullscreen,
    Delete,
    Retry,
}

pub struct Model<'a> {
    pub linear: Option<&'a ultrapxl_image::Linear>,
    pub reference: Option<&'a Reference>,
    pub probe: Option<Probe<'a>>,
    pub histogram: Option<&'a crate::runtime::extras::Histogram>,
    pub checkerboard: bool,
    pub info: bool,
    pub offset: usize,
    pub strip: bool,
    pub tiles: &'a [crate::runtime::extras::Tile],
    pub rows: &'a [(&'static str, String)],
    pub note: Option<&'a str>,
    pub w: f32,
    pub h: f32,
    pub dark: bool,
    pub fullscreen: bool,
    pub chrome: bool,
    pub maximized: bool,
    pub title: &'a str,
    pub position: &'a str,
    pub details: &'a str,
    pub zoom: &'a str,
    pub can_zoom_out: bool,
    pub empty: bool,
    pub error: Option<&'a str>,
    pub loading: bool,
    pub has_image: bool,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub focus: Option<Button>,
    pub contrast: Option<Contrast>,
    pub hover: Option<Button>,
    pub pressed: Option<Button>,
}

pub fn background(m: &Model<'_>) -> D2D1_COLOR_F {
    draw::color(
        m.contrast
            .map_or(if m.dark { 0x161719 } else { 0xf3f5f8 }, |c| c.0.panel),
        m.linear.is_some(),
    )
}

#[derive(Clone, Copy, PartialEq)]
struct Palette {
    text: u32,
    muted: u32,
    disabled: u32,
    title: u32,
    panel: u32,
    edge: u32,
    hover: u32,
    pressed: u32,
    accent: u32,
    on_accent: u32,
    warning: u32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                text: 0xf4f6f9,
                muted: 0xadb4bf,
                disabled: 0x727781,
                title: 0x1d1e21,
                panel: 0x292b30,
                edge: 0x41444b,
                hover: 0x3b3e45,
                pressed: 0x464a53,
                accent: 0x89beff,
                on_accent: 0x081f43,
                warning: 0xff8989,
            }
        } else {
            Self {
                text: 0x19202b,
                muted: 0x525d70,
                disabled: 0x929bab,
                title: 0xfdfdfe,
                panel: 0xffffff,
                edge: 0xd6dae1,
                hover: 0xe7ebf2,
                pressed: 0xdbe2ec,
                accent: 0x1658d7,
                on_accent: 0xffffff,
                warning: 0xc42b33,
            }
        }
    }
}

pub struct Ui {
    panels: panels::Resources,
    text: Text,
}
impl Ui {
    pub fn new() -> Result<Self> {
        Ok(Self {
            text: Text::new()?,
            panels: Default::default(),
        })
    }

    pub fn draw(
        &mut self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        m: &Model<'_>,
        monitor: Option<&ultrapxl_image::color::Transform>,
    ) -> Result<()> {
        let p = Paint {
            target: rt,
            linear: m.linear.is_some(),
            text: &self.text,
            brush,
        };
        let colors = m.contrast.map_or_else(|| Palette::new(m.dark), |c| c.0);
        let layout = Layout::new(m);
        self.panels.draw(&p, m, &colors, monitor)?;
        if m.linear.is_none() {
            inspection::draw(&p, m, &colors);
        }
        if !m.fullscreen {
            title(&p, m, &colors, &layout)?;
        }
        if m.empty || m.error.is_some() {
            empty(&p, m, &colors, &layout)?;
        } else if m.loading && !m.has_image {
            p.center(
                "Opening image…",
                Style::Body,
                colors.muted,
                m.w / 2.,
                layout.content_y,
            );
        } else if m.fullscreen
            && (m.loading || (m.note.is_some() && (m.chrome || m.linear.is_none())))
        {
            let content = m
                .note
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Opening {}…", m.title));
            let visible = shorten(&content, m.w - 64., |s| p.text.width(s, Style::Caption));
            let width = p.text.width(&visible, Style::Caption) + 28.;
            p.fill(rect((m.w - width) / 2., 18., width, 32.), 9., colors.panel);
            p.center(&visible, Style::Caption, colors.text, m.w / 2., 34.);
        }
        if let Some(bounds) = layout.bar {
            p.fill(bounds, 15., colors.panel);
            p.border(bounds, 15., colors.edge, 1.);
            let cy = (bounds.top + bounds.bottom) / 2.;
            for x in &layout.dividers {
                p.fill(rect(*x, cy - 9., 1., 18.), 0., colors.edge);
            }
            if !m.fullscreen {
                let free = bounds.left - 36.;
                if free >= p.text.width(m.position, Style::Meta) {
                    p.label(m.position, Style::Meta, colors.muted, 18., cy);
                }
                let details = if m.loading {
                    "Opening image…"
                } else {
                    m.details
                };
                let width = p.text.width(details, Style::Meta);
                if free >= width {
                    p.label(details, Style::Meta, colors.muted, m.w - 18. - width, cy);
                }
            }
        }
        for control in &layout.controls {
            button(&p, m, &colors, control)?;
            if control.enabled && m.focus == Some(control.id) {
                access::outline(&p, control, &colors);
            }
        }
        if let Some(bounds) = layout.bar
            && let Some(active) = layout.controls.iter().find(|b| {
                Some(b.id) == m.focus.or(m.hover) && b.enabled && b.bounds.top >= bounds.top
            })
            && m.pressed.is_none()
        {
            let center = (active.bounds.left + active.bounds.right) / 2.;
            hint(&p, m, &colors, active.id, center, bounds.top - 21.);
        }
        Ok(())
    }
}

fn hint(p: &Paint<'_>, m: &Model<'_>, c: &Palette, id: Button, cx: f32, y: f32) {
    let label = m.control_label(id);
    let half = (p.text.width(label, Style::Meta) / 2.).ceil() + 10.;
    let x = cx.max(half + 5.).min(m.w - half - 5.);
    let r = rect(x - half, y - 13., half * 2., 26.);
    p.fill(r, 6., c.panel);
    p.border(r, 6., c.edge, 1.);
    p.center(label, Style::Meta, c.text, x, y);
}

fn title(p: &Paint<'_>, m: &Model<'_>, c: &Palette, l: &Layout) -> Result<()> {
    let y = TITLE_HEIGHT / 2.;
    p.fill(rect(0., 0., m.w, TITLE_HEIGHT), 0., c.title);
    p.fill(rect(0., TITLE_HEIGHT - 1., m.w, 1.), 0., c.edge);
    icons::logo(p, 24., y)?;
    let brand = "UltraPXL";
    p.label(brand, Style::Label, c.text, 45., y);
    let start = 45. + p.text.width(brand, Style::Label) + 29.;
    let available = l.title_end - start - 10.;
    if !m.title.is_empty() && available > 28. {
        p.fill(rect(start - 15., y - 7., 1., 14.), 0., c.edge);
        // The viewer can retain the preceding image during a decode. Keep
        // the pending name visibly distinct until the matching frame arrives.
        let pending;
        let title = if m.loading && m.has_image {
            pending = format!("Opening {}…", m.title);
            if available < p.text.width("Opening image…", Style::Caption) {
                "Opening…"
            } else {
                &pending
            }
        } else {
            m.title
        };
        let visible = shorten(title, available, |s| p.text.width(s, Style::Caption));
        p.label(&visible, Style::Caption, c.muted, start, y);
    }
    Ok(())
}

fn empty(p: &Paint<'_>, m: &Model<'_>, c: &Palette, l: &Layout) -> Result<()> {
    let x = m.w / 2.;
    let y = l.content_y;
    if let Some(reason) = m.error {
        let reason = shorten(reason, m.w - 40., |s| p.text.width(s, Style::Body));
        p.center("Can’t open image", Style::Heading, c.text, x, y - 32.);
        p.center(&reason, Style::Body, c.muted, x, y + 3.);
    } else {
        if l.show_art {
            icons::illustration(p, x, y - 78., m.dark)?;
        }
        let heading = y + if l.show_art { 3. } else { -36. };
        p.center("UltraPXL", Style::Heading, c.text, x, heading);
        p.center(
            "Drop an image here or choose Open image",
            Style::Body,
            c.muted,
            x,
            heading + 34.,
        );
    }
    Ok(())
}

fn button(p: &Paint<'_>, m: &Model<'_>, c: &Palette, b: &Control) -> Result<()> {
    use Button::*;
    let id = b.id;
    let r = b.bounds;
    let x = (r.left + r.right) / 2.;
    let y = (r.top + r.bottom) / 2.;
    let over = b.enabled && m.hover == Some(id);
    let down = over && m.pressed == Some(id);
    let mut ink = if b.enabled { c.text } else { c.disabled };
    let primary = if m.contrast.is_some() {
        c.accent
    } else if down {
        0x2655a8
    } else if over {
        0x2768de
    } else {
        c.accent
    };
    if id == Retry || (id == Open && m.empty) {
        p.fill(r, 9., primary);
        ink = if over && m.contrast.is_none() {
            0xffffff
        } else {
            c.on_accent
        };
        if id == Retry {
            p.center("Try again", Style::Label, ink, x, y);
        } else {
            icons::folder(p, x - 44., y, ink);
            p.center("Open image", Style::Label, ink, x + 12., y);
        }
        return Ok(());
    }
    if id == Play && b.enabled {
        p.dot(x, y, 16., primary);
        ink = if over && m.contrast.is_none() {
            0xffffff
        } else {
            c.on_accent
        };
    } else if over {
        let fill = if down { c.pressed } else { c.hover };
        match id {
            Close if m.contrast.is_none() => {
                p.fill(r, 0., if down { 0xba2530 } else { 0xca2635 });
                ink = 0xffffff;
            }
            Minimize | Maximize => p.fill(r, 0., fill),
            _ => {
                p.fill(
                    rect(
                        r.left + 2.,
                        r.top + 2.,
                        r.right - r.left - 4.,
                        r.bottom - r.top - 4.,
                    ),
                    8.,
                    fill,
                );
                if id == Delete {
                    ink = c.warning
                }
            }
        }
    }
    if m.contrast.is_some() && over {
        ink = c.on_accent;
    }
    match id {
        Zoom => p.center(m.zoom, Style::Label, ink, x, y),
        Open if r.right - r.left > 52. => {
            icons::folder(p, x - 22., y, ink);
            p.center("Open", Style::Label, ink, x + 12., y);
        }
        _ => icons::glyph(p, id, x, y, ink, m)?,
    }
    Ok(())
}

/// Fit the middle of a label to the measured available space, retaining
/// the extension and avoiding accidental splitting of UTF-8 code points.
fn shorten(text: &str, limit: f32, width: impl Fn(&str) -> f32) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if width(text) <= limit {
        return Cow::Borrowed(text);
    }
    let chars: Vec<_> = text.chars().collect();
    let candidate = |keep: usize| {
        let suffix = keep.div_ceil(2).min(12);
        chars[..keep - suffix]
            .iter()
            .copied()
            .chain(['…'])
            .chain(chars[chars.len() - suffix..].iter().copied())
            .collect::<String>()
    };
    let (mut lo, mut hi) = (0, chars.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if width(&candidate(mid)) <= limit {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Cow::Owned(candidate(lo))
}
