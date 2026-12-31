//! Dialog widgets. Render a snapshot on any dialog canvas without querying
//! the window tree, handling messages or owning native resources.
use super::{Canvas, Mark, Palette, RECT};
use crate::ui::adjustment;
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_HIDEPREFIX, DT_NOPREFIX, DT_RIGHT, GetTextExtentPoint32W,
};

const CONTROL_RADIUS: i32 = 6;

impl Canvas {
    pub(crate) fn primary(&self, rect: RECT, p: Palette, state: Interaction, focus: bool) {
        let pressed = state == Interaction::Pressed;
        let over = state == Interaction::Hover;
        let fill = p.accent;
        let edge = if pressed {
            p.on_accent
        } else if over {
            p.text
        } else {
            fill
        };
        self.panel(rect, CONTROL_RADIUS, fill, edge);
        if focus {
            // A dark inner keyline remains visible on the light
            // primary button and vice versa in the light theme.
            let pad = self.px(2);
            let inner = RECT {
                left: rect.left + pad,
                top: rect.top + pad,
                right: rect.right - pad,
                bottom: rect.bottom - pad,
            };
            self.panel(inner, 4, fill, p.on_accent);
        }
    }

    /// Sidebar items and the editor tool rail keep their own contents.
    /// The same selection, disabled and keyboard focus treatments surround them.
    pub(crate) fn navigation(
        &self,
        rect: RECT,
        p: Palette,
        state: Interaction,
        selected: bool,
        focus: bool,
    ) -> u32 {
        if selected {
            self.highlight(rect, p);
            if focus {
                let outline = RECT {
                    left: rect.left + self.px(3),
                    right: rect.right - self.px(3),
                    top: rect.top + 1,
                    bottom: rect.bottom - 1,
                };
                self.panel(outline, 5, p.hover, p.accent);
            }
            return p.on_surface(p.hover, p.accent);
        }
        self.action(rect, p, state, focus, false)
    }

    pub(crate) fn action(
        &self,
        rect: RECT,
        p: Palette,
        state: Interaction,
        focus: bool,
        selected: bool,
    ) -> u32 {
        let fill = state.fill(p, if selected { p.hover } else { p.title });
        if selected || focus || matches!(state, Interaction::Hover | Interaction::Pressed) {
            self.panel(
                rect,
                CONTROL_RADIUS,
                fill,
                if focus { p.accent } else { fill },
            );
        }
        let ink = if state == Interaction::Disabled {
            p.disabled
        } else if selected {
            p.accent
        } else {
            p.text
        };
        p.on_surface(fill, ink)
    }

    pub(crate) fn secondary(&self, rect: RECT, p: Palette, state: Interaction, focus: bool) -> u32 {
        let fill = state.fill(p, p.panel);
        let edge = if focus {
            p.accent
        } else if state == Interaction::Hover {
            p.muted
        } else {
            p.edge
        };
        self.panel(rect, CONTROL_RADIUS, fill, edge);
        p.on_surface(
            fill,
            if state == Interaction::Disabled {
                p.disabled
            } else {
                p.text
            },
        )
    }

    pub(crate) fn section_heading(&self, title: &str, rect: RECT, p: Palette) {
        self.heading(title, rect, p.accent, 17);
    }

    /// Keep the native edit responsible for the caret, selection and text.
    pub(crate) fn field(&self, r: RECT, p: Palette, focused: bool, invalid: bool) {
        let edge = if invalid {
            p.warning
        } else if focused {
            p.accent
        } else {
            p.edge
        };
        self.panel(r, CONTROL_RADIUS, p.title, edge);
        if focused {
            let inset = self.px(CONTROL_RADIUS);
            let line = RECT {
                left: r.left + inset,
                right: r.right - inset,
                top: r.bottom - self.px(2),
                bottom: r.bottom,
            };
            if line.left < line.right {
                self.panel(line, 0, edge, edge);
            }
        }
    }

    pub(super) fn list_item(&self, mut rect: RECT, selected: bool, p: Palette) -> (RECT, u32) {
        self.panel(rect, 0, p.panel, p.panel);
        if selected {
            let pad = self.px(2) - 1;
            self.highlight(
                RECT {
                    top: rect.top + pad,
                    bottom: rect.bottom - pad,
                    ..rect
                },
                p,
            );
        }
        rect.left += self.px(14);
        rect.right -= self.px(6);
        (
            rect,
            if selected && p.hover == p.accent {
                p.on_accent
            } else {
                p.text
            },
        )
    }

    /// Both F1 and Settings store native list entries as action TAB shortcut.
    /// Reserve the measured shortcut first so a long action cannot overlap it.
    pub(crate) fn shortcut_row(&self, r: RECT, row: &[u16], selected: bool, p: Palette) {
        let (mut label, fg) = self.list_item(r, selected, p);
        let Some(split) = row.iter().position(|ch| *ch == 9) else {
            // Section heading in the F1 reference.
            self.text(
                row,
                label,
                if selected { fg } else { p.accent },
                DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            return;
        };
        label.right -= self.px(6);
        let keys = &row[split + 1..];
        if !keys.is_empty() {
            let mut size = windows_sys::Win32::Foundation::SIZE::default();
            // SAFETY: use the canvas font and the exact length of the borrowed slice.
            unsafe {
                GetTextExtentPoint32W(self.dc, keys.as_ptr(), keys.len() as i32, &mut size);
            }
            let ink = if selected || p.hover == p.accent {
                fg
            } else {
                p.accent
            };
            let key = shortcut_columns(&mut label, size.cx, self.px(16));
            self.text(keys, key, ink, DT_NOPREFIX | DT_RIGHT | DT_END_ELLIPSIS);
        }
        self.text(&row[..split], label, fg, DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

pub(crate) fn shortcut_columns(label: &mut RECT, width: i32, gap: i32) -> RECT {
    let available = (label.right - label.left).max(0);
    let gap = gap.min(available / 4);
    let key = RECT {
        left: label.right - width.min((available - gap) * 2 / 3),
        ..*label
    };
    label.right = key.left - gap;
    key
}

#[derive(Clone, Copy)]
pub(crate) enum Face {
    Navigation,
    Switch,
    Primary,
    Secondary,
    Button,
    FrameButton,
    Choice,
    Close,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Interaction {
    Disabled,
    Rest,
    Hover,
    Pressed,
}

impl Interaction {
    fn fill(self, p: Palette, rest: u32) -> u32 {
        match self {
            Self::Pressed => p.pressed,
            Self::Hover => p.hover,
            _ => rest,
        }
    }

    pub(crate) fn new(enabled: bool, pressed: bool, over: bool) -> Self {
        if !enabled {
            Self::Disabled
        } else if pressed {
            Self::Pressed
        } else if over {
            Self::Hover
        } else {
            Self::Rest
        }
    }
}

pub(super) struct Widget<'a> {
    pub face: Face,
    pub label: &'a [u16],
    pub interaction: Interaction,
    pub focus: bool,
    pub hide_mnemonic: bool,
    pub checked: bool,
}

impl Widget<'_> {
    pub(super) fn draw(&self, c: &Canvas, mut rect: RECT, p: Palette) {
        let cy = rect.bottom / 2;
        let enabled = self.interaction != Interaction::Disabled;
        let focus = self.focus && enabled;
        let over = self.interaction == Interaction::Hover;
        let pressed = self.interaction == Interaction::Pressed;
        let sheet = match self.face {
            Face::Navigation
            | Face::Primary
            | Face::Secondary
            | Face::Close
            | Face::FrameButton => p.title,
            _ => p.panel,
        };
        c.panel(rect, 0, sheet, sheet);
        let bg = self.interaction.fill(p, sheet);
        let ink = p.on_surface(bg, p.text);
        let label = self.label;
        let mut flags = if self.hide_mnemonic { DT_HIDEPREFIX } else { 0 };
        match self.face {
            Face::Navigation => {
                let ink = c.navigation(rect, p, self.interaction, self.checked, focus);
                rect.left += c.px(16);
                c.text(label, rect, ink, flags | DT_END_ELLIPSIS);
                return;
            }
            Face::Close => {
                let ink = c.action(rect, p, self.interaction, focus, false);
                c.mark(rect.right / 2, cy, ink, Mark::Close);
                return;
            }
            Face::Primary => {
                if !enabled {
                    c.panel(rect, CONTROL_RADIUS, p.panel, p.edge);
                    c.text(label, rect, p.muted, flags | DT_CENTER);
                    return;
                }
                c.primary(rect, p, self.interaction, focus);
                c.text(label, rect, p.on_accent, flags | DT_CENTER);
                return;
            }
            Face::Secondary => {
                let ink = c.secondary(rect, p, self.interaction, focus);
                c.text(label, rect, ink, flags | DT_CENTER);
                return;
            }
            Face::Button | Face::FrameButton | Face::Choice => {
                let list = matches!(self.face, Face::Choice);
                let fill = if over || pressed { bg } else { p.title };
                c.panel(
                    rect,
                    CONTROL_RADIUS,
                    fill,
                    if focus || (list && pressed) {
                        p.accent
                    } else if over {
                        p.muted
                    } else {
                        p.edge
                    },
                );
                if list {
                    let arrow = if pressed { Mark::Up } else { Mark::Down };
                    c.mark(rect.right - c.px(14), cy, ink, arrow);
                    rect.left += c.px(9);
                    rect.right -= c.px(25);
                    flags = DT_NOPREFIX | DT_END_ELLIPSIS;
                } else {
                    flags |= DT_CENTER;
                }
            }
            Face::Switch => {
                let on = self.checked;
                c.panel(rect, CONTROL_RADIUS, bg, if focus { p.accent } else { bg });
                let left = c.px(7);
                let track = RECT {
                    left,
                    top: cy - c.px(8),
                    right: left + c.px(30),
                    bottom: cy + c.px(8),
                };
                let (fill, outline) = if !enabled {
                    (sheet, p.edge)
                } else if on {
                    (p.accent, p.accent)
                } else {
                    (sheet, p.muted)
                };
                c.panel(track, 8, fill, outline);
                let x = if on {
                    track.right - c.px(8)
                } else {
                    track.left + c.px(8)
                };
                let knob = if on && enabled { p.on_accent } else { p.muted };
                let r = c.px(5);
                c.panel(
                    RECT {
                        left: x - r,
                        top: cy - r,
                        right: x + r,
                        bottom: cy + r,
                    },
                    5,
                    knob,
                    knob,
                );
                rect.left = track.right + c.px(8);
            }
        }
        c.text(label, rect, if !enabled { p.muted } else { ink }, flags);
    }
}
pub(crate) struct Track {
    bounds: RECT,
    top: i32,
    bottom: i32,
}

impl Track {
    pub(crate) fn new(bounds: RECT) -> Self {
        let top = bounds.bottom / 12;
        let bottom = (bounds.bottom * 3 / 4).max(top + 1);
        Self {
            bounds,
            top,
            bottom,
        }
    }

    pub(crate) fn gain(&self, y: i32) -> isize {
        let fraction =
            (self.bottom - y.clamp(self.top, self.bottom)) as f32 / (self.bottom - self.top) as f32;
        adjustment::eq_gain(fraction) as isize
    }

    fn y(&self, gain: i32) -> i32 {
        self.top
            + ((1. - adjustment::eq_fraction(gain as i8)) * (self.bottom - self.top) as f32).round()
                as i32
    }
    pub(crate) fn draw(&self, c: &Canvas, p: Palette, gain: i32, focus: bool) {
        c.panel(self.bounds, 0, p.panel, p.panel);
        if focus {
            c.panel(self.bounds, 5, p.panel, p.accent);
        }
        let x = self.bounds.right / 2;
        let rect = |r, top, bottom| RECT {
            left: x - r,
            right: x + r,
            top,
            bottom,
        };
        let y = self.y(gain);
        let zero = self.y(0);
        let line = c.px(2);
        c.panel(rect(line, self.top, self.bottom), 2, p.edge, p.edge);
        c.panel(rect(c.px(7), zero, zero + c.px(1)), 0, p.muted, p.muted);
        if gain != 0 {
            c.panel(rect(line, y.min(zero), y.max(zero)), 2, p.accent, p.accent);
        }
        let r = c.px(5);
        c.panel(rect(r, y - r, y + r), 5, p.accent, p.accent);
        let value = adjustment::gain_label(gain as i8);
        c.text(
            &value.encode_utf16().collect::<Vec<_>>(),
            RECT {
                top: self.bottom + r,
                ..self.bounds
            },
            p.text,
            DT_CENTER,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_columns_reserve_the_full_key_and_never_overlap() {
        for (width, key_width) in [(420, 86), (155, 800), (18, 20)] {
            let mut left = RECT {
                left: 10,
                right: 10 + width,
                ..Default::default()
            };
            let right = shortcut_columns(&mut left, key_width, 16);
            assert!(left.left < left.right && left.right < right.left);
            assert_eq!(right.right, 10 + width);
            if width == 420 {
                assert_eq!(right.right - right.left, key_width);
            }
        }
    }

    #[test]
    fn disabled_overrides_pressed_and_pressed_overrides_hover() {
        use Interaction::*;
        assert!(Interaction::new(false, true, true) == Disabled);
        assert!(Interaction::new(true, true, true) == Pressed);
        assert!(Interaction::new(true, false, true) == Hover);
        assert!(Interaction::new(true, false, false) == Rest);
    }

    #[test]
    fn equalizer_hit_test_matches_every_drawn_gain() {
        for dpi in [96, 120, 144, 192] {
            let track = Track::new(RECT {
                bottom: 88 * dpi / 96,
                ..Default::default()
            });
            for gain in -12..=12 {
                assert_eq!(track.gain(track.y(gain)), gain as isize);
            }
            assert_eq!(track.gain(-100), 12);
            assert_eq!(track.gain(track.bounds.bottom + 100), -12);
        }
    }
}
