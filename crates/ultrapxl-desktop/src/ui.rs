//! Native custom frame, image controls, and status. All dimensions are DIPs.
mod access;
pub use access::{Contrast, high_contrast};
pub(crate) mod dialog;
mod draw;
mod inspection;
pub use inspection::{Placement, Probe, Reference};
mod panels;

pub(crate) mod adjustment;
pub mod audio;
mod icons;
mod layout;
#[cfg(test)]
mod tests;
mod video;
pub(crate) use video::clock as media_clock;
pub(crate) fn video_time(t: f64) -> String {
    video::clock(t, false)
}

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
    Edit,
    Menu,
    Minimize,
    Maximize,
    Close,
    ZoomOut,
    Zoom,
    ZoomIn,
    Previous,
    Strip,
    Details,
    Play,
    Next,
    Left,
    Right,
    Fullscreen,
    Delete,
    Retry,
    Transport,
    Seek,
    Mute,
    Clock,
    Rewind,
    Forward,
    Rate,
    Loop,
    Captions,
    Tracks,
}

pub struct Model<'a> {
    pub audio: Option<&'a crate::viewer::audio::Player>,
    pub mini: bool,
    pub video: Option<&'a crate::viewer::VideoStatus>,
    pub linear: Option<&'a ultrapxl_image::Linear>,
    pub reference: Option<&'a Reference>,
    pub probe: Option<Probe<'a>>,
    pub histogram: Option<&'a crate::runtime::extras::Histogram>,
    pub checkerboard: bool,
    pub info: bool,
    pub location: Option<&'a std::path::Path>,
    pub offset: usize,
    pub strip: bool,
    pub tiles: &'a [crate::runtime::extras::Tile],
    pub rows: &'a [(&'static str, String)],
    pub note: Option<&'a str>,
    pub note_is_error: bool,
    pub w: f32,
    pub h: f32,
    pub dark: bool,
    pub fullscreen: bool,
    pub chrome: bool,
    pub maximized: bool,
    pub title: &'a str,
    pub position: &'a str,
    pub details: &'a str,
    pub file_size: &'a str,
    pub memory: &'a str,
    pub hovered_tile: Option<isize>,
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
            .map_or(if m.dark { 0x2e2e2e } else { 0xe2e2e2 }, |c| c.0.panel),
        m.linear.is_some(),
    )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Palette {
    pub(crate) text: u32,
    pub(crate) muted: u32,
    pub(crate) disabled: u32,
    pub(crate) title: u32,
    pub(crate) panel: u32,
    pub(crate) edge: u32,
    pub(crate) hover: u32,
    pub(crate) pressed: u32,
    pub(crate) accent: u32,
    pub(crate) on_accent: u32,
    pub(crate) warning: u32,
    pub(crate) boost: u32,
}

impl Palette {
    /// Windows high contrast can use the highlight color for hover and press.
    pub(crate) fn on_surface(&self, background: u32, normal: u32) -> u32 {
        if background == self.accent {
            self.on_accent
        } else {
            normal
        }
    }
    pub(crate) fn volume_ink(&self, level: u16, muted: bool) -> u32 {
        if muted {
            self.disabled
        } else if level > 100 {
            self.boost
        } else {
            self.accent
        }
    }

    pub(crate) fn scroll_thumb(&self, hot: bool, active: bool) -> (i32, u32) {
        let radius = if hot || active { 3 } else { 2 };
        let color = if active {
            self.accent
        } else if hot || self.hover == self.accent {
            self.muted
        } else {
            self.disabled
        };
        (radius, color)
    }

    pub(crate) fn new(dark: bool) -> Self {
        if dark {
            Self {
                text: 0xf6f6f6,
                muted: 0xc6c6c6,
                disabled: 0x939393,
                title: 0x242424,
                panel: 0x2a2a2a,
                edge: 0x494949,
                hover: 0x3d3d3d,
                pressed: 0x484848,
                accent: 0x82cbff,
                on_accent: 0x09243d,
                warning: 0xff9299,
                boost: 0xffbe60,
            }
        } else {
            Self {
                text: 0x202020,
                muted: 0x555555,
                disabled: 0x888888,
                title: 0xf6f6f6,
                panel: 0xffffff,
                edge: 0xd2d2d2,
                hover: 0xe6e6e6,
                pressed: 0xd9d9d9,
                accent: 0x076bb7,
                on_accent: 0xffffff,
                warning: 0xc42b33,
                boost: 0x995500,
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
        if let Some(a) = m.audio {
            audio::draw(&p, m, &colors, a, &mut self.panels)?;
            if !m.fullscreen {
                title(&p, m, &colors, &layout, &mut self.panels)?;
                for control in &layout.controls {
                    button(&p, m, &colors, control)?;
                }
            }
            return Ok(());
        }
        if m.video.is_none_or(|s| s.opening.is_none()) {
            self.panels.album = None;
        }
        self.panels.draw(&p, m, &colors, monitor)?;
        if m.linear.is_none() {
            inspection::draw(&p, m, &colors);
        }
        if !m.fullscreen {
            title(&p, m, &colors, &layout, &mut self.panels)?;
        }
        if m.empty || m.error.is_some() {
            empty(&p, m, &colors, &layout)?;
        } else if let Some(s) = m.video.filter(|s| !s.ready) {
            let (x, y, w, h) = m.active_canvas();
            if let Some(frame) = &s.opening {
                p.fill(rect(x, y, w, h), 0., 0);
                let scale = (w / frame.width as f32).min(h / frame.height as f32);
                let (dw, dh) = (frame.width as f32 * scale, frame.height as f32 * scale);
                let dest = rect(x + (w - dw) / 2., y + (h - dh) / 2., dw, dh);
                let image = self.panels.cover(rt, frame)?;
                // SAFETY: the cached bitmap belongs to this render target.
                unsafe {
                    rt.DrawBitmap(
                        image,
                        Some(&dest),
                        1.,
                        windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            } else if s.show_progress {
                p.center(
                    "Opening video…",
                    Style::Body,
                    colors.muted,
                    x + w / 2.,
                    y + h / 2.,
                );
            }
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
            p.fill(rect((m.w - width) / 2., 18., width, 32.), 8., colors.panel);
            let ink = if m.note_is_error {
                colors.warning
            } else {
                colors.text
            };
            p.center(&visible, Style::Caption, ink, m.w / 2., 34.);
        }
        if m.video.is_some() && (!m.fullscreen || m.chrome) {
            video::footer(&p, m, &colors);
        } else if let Some(status) = layout.status {
            footer(&p, m, &colors, status, &layout.controls);
        }
        for control in layout.controls.iter().filter(|b| b.visible(m)) {
            button(&p, m, &colors, control)?;
            if control.enabled && m.focus == Some(control.id) {
                access::outline(&p, control, &colors);
            }
        }
        if let Some(active) = layout
            .controls
            .iter()
            .find(|b| Some(b.id) == m.focus.or(m.hover) && b.enabled)
            && m.pressed.is_none()
            && !matches!(
                active.id,
                Button::Minimize
                    | Button::Maximize
                    | Button::Close
                    | Button::Retry
                    | Button::Previous
                    | Button::Next
            )
            && !m.empty
            && m.video.is_none()
        {
            let bounds = active.bounds;
            let center = (bounds.left + bounds.right) / 2.;
            let y = if !m.fullscreen && bounds.top < TITLE_HEIGHT {
                TITLE_HEIGHT + 20.
            } else {
                bounds.top - 21.
            };
            hint(&p, m, &colors, active.id, center, y);
        }
        Ok(())
    }
}

fn footer(
    p: &Paint<'_>,
    m: &Model<'_>,
    c: &Palette,
    status: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
    controls: &[Control],
) {
    let y = (status.top + status.bottom) / 2.;
    p.fill(rect(0., status.top, m.w, layout::FOOTER), 0., c.title);
    p.fill(rect(0., status.top, m.w, 1.), 0., c.edge);
    let bounds = |id| controls.iter().find(|b| b.id == id).map(|b| b.bounds);
    if let (Some(minus), Some(plus)) = (bounds(Button::ZoomOut), bounds(Button::ZoomIn)) {
        // Keep the zoom steps and readout together on the same track.
        let track = rect(minus.left + 2., y - 14., plus.right - minus.left - 4., 28.);
        p.fill(track, 7., c.panel);
        p.border(track, 7., c.edge, 1.);
    }
    let mut x = status.left;
    let mut right = status.right;
    // Leave the navigation count visible first. Work from both ends so
    // long formats, large page counts and memory readings cannot overlap.
    let count = p.text.width(m.position, Style::Meta);
    if count > 0. && x + count + 12. <= right {
        p.fill(rect(x, y - 7., 1., 14.), 0., c.edge);
        x += 12.;
        p.label(m.position, Style::Meta, c.text, x, y);
        x += count + 12.;
    }
    let mut memory_visible = false;
    if !m.fullscreen && !m.memory.is_empty() {
        let width = p.text.width(m.memory, Style::Meta);
        if right - x >= width {
            memory_visible = true;
            right -= width;
            p.label(m.memory, Style::Meta, c.muted, right, y);
            right -= 12.;
        }
    }
    let details = if m.loading {
        "Opening image…"
    } else if m.error.is_some() {
        ""
    } else {
        m.details
    };
    for label in [details, m.file_size] {
        if label.is_empty() {
            break;
        }
        let width = p.text.width(label, Style::Meta);
        if x + width + 12. > right {
            break;
        }
        p.dot(x, y, 1.4, c.disabled);
        x += 12.;
        p.label(label, Style::Meta, c.muted, x, y);
        x += width + 12.;
        if m.loading {
            break;
        }
    }
    if memory_visible && right >= x + 16. {
        icons::memory(p, right - 4., y, c.muted);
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

fn wordmark(p: &Paint<'_>, m: &Model<'_>, c: &Palette, style: Style, left: f32, y: f32) {
    if m.contrast.is_some() {
        p.label("UltraPXL", style, c.text, left, y);
        return;
    }
    p.label("Ultra", style, c.text, left, y);
    p.label(
        "PXL",
        style,
        c.accent,
        left + p.text.width("Ultra", style),
        y,
    );
}

fn title(
    p: &Paint<'_>,
    m: &Model<'_>,
    c: &Palette,
    l: &Layout,
    resources: &mut panels::Resources,
) -> Result<()> {
    let y = TITLE_HEIGHT / 2.;
    p.fill(rect(0., 0., m.w, TITLE_HEIGHT), 0., c.title);
    p.fill(rect(0., TITLE_HEIGHT - 1., m.w, 1.), 0., c.edge);
    resources.logo(p, m, rect(14., y - 10., 20., 20.))?;
    let branded = m.w >= 520. || m.title.is_empty();
    let start = if branded {
        wordmark(p, m, c, Style::Label, 42., y);
        42. + p.text.width("UltraPXL", Style::Label) + 26.
    } else {
        44.
    };
    let available = l.title_end - start - 10.;
    if !m.title.is_empty() && available > 28. {
        if branded {
            p.fill(rect(start - 13., y - 7., 1., 14.), 0., c.edge);
        }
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
        p.label(
            &visible,
            Style::Caption,
            if m.loading { c.muted } else { c.text },
            start,
            y,
        );
    }
    if let Some(r) = l.controls.iter().find(|b| b.id == Button::Minimize) {
        p.fill(rect(r.bounds.left - 4., y - 7., 1., 14.), 0., c.edge);
    }
    Ok(())
}

fn empty(p: &Paint<'_>, m: &Model<'_>, c: &Palette, l: &Layout) -> Result<()> {
    let x = m.w / 2.;
    let y = l.content_y;
    if let Some(reason) = m.error {
        let reason = shorten(reason, m.w - 40., |s| p.text.width(s, Style::Body));
        p.center(
            if m.video.is_some() {
                "Can’t play video"
            } else {
                "Can’t open image"
            },
            Style::Heading,
            c.text,
            x,
            y - 32.,
        );
        p.center(&reason, Style::Body, c.muted, x, y + 3.);
    } else {
        if l.show_art {
            icons::illustration(p, x, y - 78., c)?;
        }
        let heading = y + if l.show_art { 3. } else { -36. };
        wordmark(
            p,
            m,
            c,
            Style::Heading,
            x - p.text.width("UltraPXL", Style::Heading) / 2.,
            heading,
        );
        p.center(
            "Drop a photo, video or audio file here",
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
    if id == Retry || (id == Open && m.empty) {
        p.fill(r, 8., c.accent);
        if over && m.contrast.is_none() {
            p.overlay(r, 8., c.on_accent, if down { 0.08 } else { 0.04 });
        }
        ink = c.on_accent;
        if id == Retry {
            p.center("Try again", Style::Label, ink, x, y);
        } else {
            icons::folder(p, x - 44., y, ink);
            p.center("Open file", Style::Label, ink, x + 12., y);
        }
        return Ok(());
    }
    if video::button(p, m, c, b)? {
        return Ok(());
    }
    let active = (id == Details && m.info) || (id == Strip && m.strip) || (id == Play && m.playing);
    if matches!(id, Previous | Next) && m.video.is_none() {
        let fill = if down {
            c.pressed
        } else if over {
            c.hover
        } else {
            c.panel
        };
        p.overlay(
            r,
            8.,
            fill,
            if over || m.contrast.is_some() {
                1.
            } else {
                0.76
            },
        );
        if m.contrast.is_some() && over {
            ink = c.on_accent;
        }
        return icons::glyph(p, id, x, y, ink, fill, m);
    }
    let inset = if matches!(id, Close | Minimize | Maximize) {
        5.
    } else {
        2.
    };
    let face = rect(
        r.left + inset,
        r.top + inset,
        r.right - r.left - inset * 2.,
        r.bottom - r.top - inset * 2.,
    );
    if (active || id == Open) && !over && m.contrast.is_none() {
        p.overlay(face, 6., c.accent, 0.10);
        ink = c.accent;
    }
    let fill = if down {
        c.pressed
    } else if over {
        c.hover
    } else {
        c.title
    };
    if over {
        match id {
            Close if m.contrast.is_none() => {
                p.fill(face, 6., if down { 0xba2530 } else { 0xca2635 });
                ink = 0xffffff;
            }
            _ => {
                p.fill(face, 6., fill);
                if id == Delete {
                    ink = c.warning;
                } else if !matches!(id, Minimize | Maximize) {
                    ink = c.accent;
                }
            }
        }
    }
    if active {
        if m.contrast.is_some() {
            p.border(face, 6., c.text, 2.);
        } else {
            ink = c.accent;
            p.fill(rect(x - 6., r.bottom - 2., 12., 2.), 1., c.accent);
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
        _ => icons::glyph(p, id, x, y, ink, fill, m)?,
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
