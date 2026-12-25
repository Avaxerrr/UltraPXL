use super::{Button, Model, draw::rect};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub const TITLE_HEIGHT: f32 = 40.;
pub(super) const FOOTER: f32 = 42.;
const SIDE: f32 = 32.;
const INSET: f32 = 10.;

pub fn canvas(w: f32, h: f32, fullscreen: bool) -> (f32, f32, f32, f32) {
    if fullscreen {
        (0., 0., w, h)
    } else {
        (0., TITLE_HEIGHT, w, (h - TITLE_HEIGHT - FOOTER).max(0.))
    }
}

pub fn hit(m: &Model<'_>, x: f32, y: f32) -> Option<Button> {
    // Pointer motion over the photo normally needs no control allocation.
    if m.video.is_none()
        && !m.empty
        && m.error.is_none()
        && y < m.h - FOOTER
        && (m.fullscreen || y >= TITLE_HEIGHT)
    {
        let (_, top, width, height) = m.canvas();
        if !m.chrome
            || (y - top - height / 2.).abs() > 23.
            || (x > SIDE + INSET && x < width - SIDE - INSET)
        {
            return None;
        }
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

impl Control {
    // Keep the hit area and tab stop available even before an arrow is drawn.
    pub(super) fn visible(&self, m: &Model<'_>) -> bool {
        m.video.is_some()
            || !matches!(self.id, Button::Previous | Button::Next)
            || m.hover == Some(self.id)
            || m.focus == Some(self.id)
    }
}

/// Shared bounds for drawing, hit testing and keyboard focus. The footer
/// reserves space in windowed mode and overlays the photo in fullscreen.
pub(super) struct Layout {
    pub controls: Vec<Control>,
    pub title_end: f32,
    pub content_y: f32,
    pub show_art: bool,
    pub status: Option<D2D_RECT_F>,
}

impl Layout {
    pub fn new(m: &Model<'_>) -> Self {
        use Button::*;
        let (_, top, width, height) = if m.empty {
            canvas(m.w, m.h, m.fullscreen)
        } else {
            m.canvas()
        };
        // Failed selections have no information panel.
        let width = if m.error.is_some() { m.w } else { width };
        let mut l = Self {
            controls: Vec::with_capacity(18),
            title_end: m.w,
            content_y: top
                + height / 2.
                + if m.empty && !m.fullscreen {
                    FOOTER / 2. - 12.
                } else {
                    0.
                },
            show_art: height >= 285.,
            status: None,
        };
        let ready = m.has_image && !m.loading && m.error.is_none();
        if !m.fullscreen {
            for id in [
                Close, Maximize, Minimize, Menu, Open, Edit, Delete, Right, Left,
            ] {
                if (m.empty && matches!(id, Open | Edit | Delete | Left | Right))
                    || ((m.video.is_some() || m.audio.is_some())
                        && matches!(id, Delete | Left | Right))
                    || (id == Edit && m.w < 530.)
                    || (m.w < 620. && matches!(id, Delete | Left | Right))
                {
                    continue;
                }
                let width = match id {
                    Open if m.w >= 560. => 78.,
                    Menu | Open | Edit | Delete | Right | Left => 36.,
                    _ => 46.,
                };
                l.title_end -= width;
                let bounds = if matches!(id, Close | Minimize | Maximize) {
                    rect(l.title_end, 0., width, TITLE_HEIGHT)
                } else {
                    rect(l.title_end, 3., width, TITLE_HEIGHT - 6.)
                };
                l.controls.push(Control {
                    id,
                    bounds,
                    enabled: if id == Edit {
                        ready
                            || m.video.is_some_and(|s| s.ready)
                            || m.audio.is_some_and(|p| p.ready)
                    } else {
                        ready || !matches!(id, Delete | Right | Left)
                    },
                });
                if matches!(id, Minimize | Open) {
                    l.title_end -= 8.;
                }
            }
        }
        if m.audio.is_some() {
            return l;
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
        if m.video.is_some() {
            if !m.fullscreen || m.chrome {
                super::video::controls(m, &mut l.controls);
            }
            return l;
        }
        if !m.empty && m.chrome && height >= 64. && width >= 2. * (SIDE + INSET) {
            for (id, left, enabled) in [
                (Previous, INSET, m.can_prev),
                (Next, width - SIDE - INSET, m.can_next),
            ] {
                if enabled {
                    l.controls.push(Control {
                        id,
                        bounds: rect(left, top + height / 2. - 23., SIDE, 46.),
                        enabled,
                    });
                }
            }
        }
        if !m.empty && (!m.fullscreen || m.chrome) {
            l.footer(m, ready);
        }
        l
    }

    fn footer(&mut self, m: &Model<'_>, ready: bool) {
        use Button::*;
        let y = m.h - FOOTER / 2.;
        let unit = if m.w < 480. { 32. } else { 36. };
        let mut left = 8.;
        let mut right = m.w - 8.;
        let mut add = |id, x, width, enabled| {
            self.controls.push(Control {
                id,
                bounds: rect(x, y - 16., width, 32.),
                enabled,
            });
        };
        if !m.fullscreen {
            add(Strip, left, unit, true);
            left += unit;
            add(Details, left, unit, ready || m.info);
            left += unit;
        } else {
            add(Menu, left, unit, true);
            left += unit;
        }
        if m.w >= 440. || m.playing {
            add(
                Play,
                left,
                unit,
                m.playing || (ready && (m.can_prev || m.can_next)),
            );
            left += unit;
        }
        for (id, width, enabled) in [
            (Fullscreen, unit, true),
            (ZoomIn, unit, ready),
            (Zoom, 64., ready),
            (ZoomOut, unit, ready && m.can_zoom_out),
        ] {
            right -= width;
            add(id, right, width, enabled);
            if id == Fullscreen {
                right -= 8.;
            }
        }
        self.status = Some(rect(
            left + 10.,
            m.h - FOOTER,
            (right - left - 20.).max(0.),
            FOOTER,
        ));
    }
}
