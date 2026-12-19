use super::{Button, Model, draw::rect};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub const TITLE_HEIGHT: f32 = 44.;
const FOOTER: f32 = 72.;

pub fn canvas(w: f32, h: f32, fullscreen: bool) -> (f32, f32, f32, f32) {
    if fullscreen {
        (0., 0., w, h)
    } else {
        (0., TITLE_HEIGHT, w, (h - TITLE_HEIGHT - FOOTER).max(0.))
    }
}

pub fn hit(m: &Model<'_>, x: f32, y: f32) -> Option<Button> {
    // Panning in the canvas is a high frequency path. Only lay out controls
    // when there can actually be a button under the pointer.
    if !m.empty && m.error.is_none() && y < m.h - FOOTER && (m.fullscreen || y >= TITLE_HEIGHT) {
        return None;
    }
    Layout::new(m).controls.iter().find_map(|b| {
        let r = b.bounds;
        (b.enabled && x >= r.left && x < r.right && y >= r.top && y < r.bottom).then_some(b.id)
    })
}

pub(super) struct Control {
    pub id: Button,
    pub bounds: D2D_RECT_F,
    pub enabled: bool,
}

/// Single source of truth for pointer interaction and painting. Avoid
/// hiding navigation when an unreadable image is selected.
pub(super) struct Layout {
    pub controls: Vec<Control>,
    pub title_end: f32,
    pub content_y: f32,
    pub show_art: bool,
    pub bar: Option<D2D_RECT_F>,
    pub dividers: Vec<f32>,
}

impl Layout {
    pub fn new(m: &Model<'_>) -> Self {
        use Button::*;
        let (_, top, _, height) = canvas(m.w, m.h, m.fullscreen);
        let mut l = Self {
            controls: Vec::with_capacity(16),
            title_end: m.w,
            content_y: top
                + height / 2.
                + if m.empty && !m.fullscreen {
                    FOOTER / 2. - 12.
                } else {
                    0.
                },
            show_art: height >= 285.,
            bar: None,
            dividers: Vec::with_capacity(4),
        };
        if !m.fullscreen {
            for id in [Close, Maximize, Minimize, Menu, Open] {
                if id == Open && m.empty {
                    continue;
                }
                let width = match id {
                    Open if m.w >= 560. => 80.,
                    Menu | Open => 40.,
                    _ => 46.,
                };
                l.title_end -= width;
                let bounds = if matches!(id, Open | Menu) {
                    rect(l.title_end, 4., width, TITLE_HEIGHT - 8.)
                } else {
                    rect(l.title_end, 0., width, TITLE_HEIGHT)
                };
                l.controls.push(Control {
                    id,
                    bounds,
                    enabled: true,
                });
                if id == Minimize {
                    l.title_end -= 7.;
                }
            }
        }
        if m.empty || m.error.is_some() {
            let id = if m.empty { Open } else { Retry };
            let center = l.content_y + if m.empty && l.show_art { 88. } else { 51. };
            l.controls.push(Control {
                id,
                bounds: rect(m.w / 2. - 74., center - 20., 148., 40.),
                enabled: true,
            });
        }
        if !m.empty && (!m.fullscreen || m.chrome) {
            l.toolbar(m);
        }
        l
    }

    fn toolbar(&mut self, m: &Model<'_>) {
        use Button::*;
        let y = (m.h - FOOTER / 2.).round();
        let compact = m.w < 552.;
        let unit = if compact { 32. } else { 40. };
        let mut x = 6.;
        let start = self.controls.len();
        let mut add = |id, divider: bool, enabled| {
            if divider {
                x += 5.;
                self.dividers.push(x);
                x += 6.;
            }
            let width = if id == Zoom { 62. } else { unit };
            self.controls.push(Control {
                id,
                bounds: rect(x, y - 19., width, 38.),
                enabled,
            });
            x += width;
        };
        let ready = m.has_image && !m.loading && m.error.is_none();
        add(ZoomOut, false, ready && m.can_zoom_out);
        add(Zoom, false, ready);
        add(ZoomIn, false, ready);
        add(Previous, true, m.can_prev);
        if m.w >= 400. {
            add(
                Play,
                false,
                m.playing || (ready && (m.can_prev || m.can_next)),
            );
        }
        add(Next, false, m.can_next);
        if m.w >= 450. {
            add(Left, true, ready);
            add(Right, false, ready);
        }
        add(Fullscreen, true, true);
        if !compact {
            add(Delete, true, ready);
        }
        if m.fullscreen {
            add(Menu, false, true);
        }
        let width = x + 6.;
        let left = ((m.w - width) / 2.).floor();
        self.bar = Some(rect(left, y - 24., width, 48.));
        for b in &mut self.controls[start..] {
            b.bounds.left += left;
            b.bounds.right += left;
        }
        for x in &mut self.dividers {
            *x += left;
        }
    }
}
