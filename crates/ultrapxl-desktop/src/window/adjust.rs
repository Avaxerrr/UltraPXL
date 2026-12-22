//! Non-activating playback controls above the embedded player. The parent
//! keeps keyboard focus and captures slider drags outside the panel.
use super::*;
use crate::{
    commands::Transport as Action,
    settings::paint::Canvas,
    ui::adjustment::{Bounds, Kind, Part},
};
use windows_sys::Win32::{System::SystemServices::SS_OWNERDRAW, UI::Controls::DRAWITEMSTRUCT};

pub const ID: usize = 0x4f22;
pub const DISMISS: usize = 20;

pub struct Panel {
    hwnd: HWND,
    generation: u64,
    kind: Kind,
    bounds: Bounds,
    hot: Option<Part>,
    dragging: bool,
    dismissing: bool,
    input: Option<String>,
}
impl Panel {
    fn point(&self, v: &Viewer, p: (f32, f32)) -> (i32, i32) {
        (
            (p.0 / v.scale).floor() as i32 - self.bounds[0],
            (p.1 / v.scale).floor() as i32 - self.bounds[1],
        )
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        (0..self.bounds[2]).contains(&x) && (0..self.bounds[3]).contains(&y)
    }
}
pub fn close(parent: HWND) {
    if let Some(panel) = with(|a| a.panel.take()) {
        // SAFETY: remove state before any synchronous window messages.
        unsafe {
            KillTimer(parent, DISMISS);
            if panel.dragging && GetCapture() == parent {
                ReleaseCapture();
            }
            DestroyWindow(panel.hwnd);
        }
    }
}
pub fn validate(parent: HWND) {
    if with(|a| {
        a.panel.as_ref().is_some_and(|p| {
            let v = &a.viewer;
            v.gallery.generation() != p.generation
                || v.error.is_some()
                || v.video()
                    .is_none_or(|s| p.kind == Kind::Volume && !s.audio())
                || (v.fullscreen && !v.chrome)
        })
    }) {
        close(parent);
    }
}
pub fn redraw() {
    if let Some(hwnd) = with(|a| a.panel.as_ref().map(|p| p.hwnd)) {
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}
pub fn toggle(parent: HWND, kind: Kind) {
    let previous = with(|a| a.panel.as_ref().map(|p| p.kind));
    close(parent);
    if previous == Some(kind) {
        return;
    }
    let Some((bounds, scale, generation)) = with(|a| {
        let v = &mut a.viewer;
        let s = v.video()?;
        if v.error.is_some() || kind == Kind::Volume && !s.audio() {
            return None;
        }
        v.preview_seek(None);
        v.chrome = true;
        Some((
            kind.bounds(v.w.round() as i32, v.h.round() as i32),
            v.scale,
            v.gallery.generation(),
        ))
    }) else {
        return;
    };
    preview::sync(parent);
    let [l, t, w, h] = bounds.map(|n| (n as f32 * scale).round() as i32);
    // SAFETY: Windows owns this disabled, input-transparent child of parent.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            w!("STATIC"),
            null(),
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | SS_OWNERDRAW,
            l,
            t,
            w,
            h,
            parent,
            ID as HMENU,
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        with(|a| {
            a.panel = Some(Panel {
                hwnd,
                kind,
                bounds,
                generation,
                hot: None,
                dragging: false,
                dismissing: false,
                input: None,
            })
        });
        SetWindowPos(hwnd, HWND_TOP, l, t, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    repaint(parent);
}

fn apply(parent: HWND, kind: Kind, value: u16) {
    let command = match kind {
        Kind::Volume => Video(Action::SetVolume(value as u8)),
        Kind::Speed => Video(Action::Rate(value)),
        Kind::Skip => SetSkip(value),
    };
    with(|a| {
        if let Some(panel) = &mut a.panel {
            panel.input = None;
        }
    });
    dispatch(parent, command);
    if kind == Kind::Skip {
        redraw();
    }
}
fn commit(parent: HWND) {
    let value = with(|a| {
        let panel = a.panel.as_ref()?;
        Some((
            panel.kind,
            panel.input.as_ref().map(|text| panel.kind.parse(text)),
        ))
    });
    match value {
        Some((_, Some(None))) => redraw(),
        Some((kind, Some(Some(n)))) => {
            apply(parent, kind, n);
            close(parent);
        }
        _ => close(parent),
    }
}
pub fn leave(parent: HWND) {
    if with(|a| {
        a.panel.as_mut().is_some_and(|p| {
            p.hot = None;
            p.kind == Kind::Volume && !p.dragging && !std::mem::replace(&mut p.dismissing, true)
        })
    }) {
        unsafe {
            SetTimer(parent, DISMISS, 280, None);
        }
    }
}
pub fn dismiss(parent: HWND) {
    unsafe {
        KillTimer(parent, DISMISS);
    }
    if with(|a| {
        a.panel.as_mut().is_some_and(|p| {
            std::mem::take(&mut p.dismissing)
                && p.kind == Kind::Volume
                && !p.dragging
                && p.hot.is_none()
                && a.viewer.hover != Some(Mute)
        })
    }) {
        close(parent);
    }
}
pub fn movement(parent: HWND, point: (f32, f32)) -> bool {
    let Some((kind, inside, drag, x, changed)) = with(|a| {
        let panel = a.panel.as_mut()?;
        let (x, y) = panel.point(&a.viewer, point);
        let hot = panel.kind.hit(x, y);
        let changed = std::mem::replace(&mut panel.hot, hot) != hot;
        let inside = panel.contains(x, y);
        if inside || panel.dragging {
            panel.dismissing = false;
            a.viewer.hover = None;
            a.viewer.preview_seek(None);
        }
        Some((panel.kind, inside, panel.dragging, x, changed))
    }) else {
        return false;
    };
    if drag || inside {
        unsafe {
            KillTimer(parent, DISMISS);
        }
        if drag {
            adjust_slider(parent, kind, x);
        }
        if changed {
            redraw();
            repaint(parent);
        }
        return true;
    }
    if changed {
        redraw();
    }
    false
}
pub fn hover(parent: HWND) {
    let (speaker, active, volume) = with(|a| {
        (
            a.viewer.hover == Some(Mute) && a.viewer.pressed.is_none() && a.viewer.drag.is_none(),
            a.panel.is_some(),
            a.panel.as_ref().is_some_and(|p| p.kind == Kind::Volume),
        )
    });
    if speaker {
        if !active {
            toggle(parent, Kind::Volume);
        } else if volume {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    p.dismissing = false;
                }
            });
        }
        unsafe {
            KillTimer(parent, DISMISS);
        }
    } else if volume {
        leave(parent);
    }
}
fn adjust_slider(parent: HWND, kind: Kind, x: i32) {
    let value = kind.slider(x);
    if with(|a| {
        a.viewer.video().is_some_and(|s| {
            kind.value(s) != value || kind == Kind::Volume && s.sound.muted && value > 0
        })
    }) {
        apply(parent, kind, value);
    }
}
pub fn press(parent: HWND, point: (f32, f32), double: bool) -> bool {
    let Some((kind, inside, part, x, value, hit)) = with(|a| {
        let p = a.panel.as_ref()?;
        let v = &a.viewer;
        let (x, y) = p.point(v, point);
        Some((
            p.kind,
            p.contains(x, y),
            p.kind.hit(x, y),
            x,
            p.kind.value(v.video()?),
            v.hit(point.0, point.1),
        ))
    }) else {
        return false;
    };
    if !inside {
        if (kind == Kind::Speed && hit == Some(Rate)) || (kind == Kind::Volume && hit == Some(Mute))
        {
            return false;
        }
        close(parent);
        return kind != Kind::Volume && hit.is_none();
    }
    if kind == Kind::Volume {
        unsafe {
            KillTimer(parent, DISMISS);
        }
        with(|a| {
            if let Some(p) = &mut a.panel {
                p.dismissing = false;
            }
        });
    }
    match part {
        Some(Part::Slider) if !double => {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    p.dragging = true;
                }
            });
            unsafe {
                SetCapture(parent);
            }
            adjust_slider(parent, kind, x);
        }
        Some(Part::Reset | Part::Slider) => {
            apply(parent, kind, if kind == Kind::Skip { 10 } else { 100 })
        }
        Some(Part::Preset(n)) => {
            apply(parent, kind, n);
            close(parent);
        }
        Some(Part::Minus | Part::Plus) => apply(
            parent,
            kind,
            kind.adjust(value, if part == Some(Part::Minus) { -1 } else { 1 }),
        ),
        Some(Part::Field) => {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    p.input = Some(String::new());
                }
            });
            redraw();
        }
        Some(Part::Apply) => commit(parent),
        None => {}
    }
    true
}
pub fn capture_lost(parent: HWND) {
    if with(|a| {
        a.panel
            .as_mut()
            .is_some_and(|p| std::mem::take(&mut p.dragging))
    }) {
        close(parent);
    }
}
pub fn release(parent: HWND, point: (f32, f32)) -> bool {
    let Some((kind, x, inside)) = with(|a| {
        let p = a.panel.as_mut()?;
        if !std::mem::take(&mut p.dragging) {
            return None;
        }
        let (x, y) = p.point(&a.viewer, point);
        Some((p.kind, x, p.contains(x, y)))
    }) else {
        return false;
    };
    unsafe {
        ReleaseCapture();
    }
    adjust_slider(parent, kind, x);
    if !inside {
        leave(parent);
    }
    true
}
pub fn wheel(parent: HWND, point: (f32, f32), delta: f32) -> bool {
    let Some((kind, current)) = with(|a| {
        let v = &a.viewer;
        let s = v.video()?;
        let kind = if let Some(p) = &a.panel
            && {
                let (x, y) = p.point(v, point);
                p.contains(x, y)
            } {
            p.kind
        } else {
            match v.hit(point.0, point.1)? {
                Rate => Kind::Speed,
                Mute if s.audio() => Kind::Volume,
                _ => return None,
            }
        };
        Some((kind, kind.value(s)))
    }) else {
        return false;
    };
    let steps = delta.round().clamp(-20., 20.) as i32;
    if steps != 0 {
        apply(parent, kind, kind.adjust(current, steps));
    }
    true
}
pub fn key(parent: HWND, k: u16) -> bool {
    let Some((kind, value)) = with(|a| {
        let kind = a.panel.as_ref()?.kind;
        Some((kind, kind.value(a.viewer.video()?)))
    }) else {
        return false;
    };
    if k == VK_ESCAPE {
        close(parent);
        return true;
    }
    if kind == Kind::Volume {
        return false;
    }
    match k {
        VK_RETURN => commit(parent),
        VK_UP | VK_RIGHT | VK_DOWN | VK_LEFT => {
            let sign = if matches!(k, VK_UP | VK_RIGHT) { 1 } else { -1 };
            apply(parent, kind, kind.adjust(value, sign));
        }
        VK_BACK
        | VK_DELETE
        | VK_0..=VK_9
        | VK_NUMPAD0..=VK_NUMPAD9
        | VK_OEM_PERIOD
        | VK_OEM_COMMA
        | VK_DECIMAL => {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    let input = p.input.get_or_insert_default();
                    match k {
                        VK_BACK => {
                            input.pop();
                        }
                        VK_DELETE => input.clear(),
                        VK_OEM_PERIOD | VK_OEM_COMMA | VK_DECIMAL => {
                            if kind == Kind::Speed && !input.contains('.') {
                                input.push('.');
                            }
                        }
                        _ => {
                            if input.len() < 5 {
                                let zero = if k >= VK_NUMPAD0 { VK_NUMPAD0 } else { VK_0 };
                                input.push((b'0' + (k - zero) as u8) as char);
                            }
                        }
                    }
                }
            });
            redraw();
        }
        _ => {
            close(parent);
            return false;
        }
    }
    true
}

pub fn draw(item: &DRAWITEMSTRUCT) {
    let Some((kind, value, hot, input, muted, c)) = with(|a| {
        let p = a.panel.as_ref()?;
        let s = a.viewer.video()?;
        let colors = a
            .viewer
            .contrast
            .map_or_else(|| ui::Palette::new(a.viewer.dark), |c| c.0);
        Some((
            p.kind,
            p.kind.value(s),
            p.hot,
            p.input.clone(),
            s.sound.muted,
            colors,
        ))
    }) else {
        return;
    };
    let dc = item.hDC;
    let canvas = Canvas::new(item.hwndItem, dc);
    let rect = |[x, y, w, h]: Bounds| RECT {
        left: canvas.px(x),
        top: canvas.px(y),
        right: canvas.px(x + w),
        bottom: canvas.px(y + h),
    };
    canvas.background(item.hwndItem, c);
    // SAFETY: the borrowed DC is live for this draw. Restore its font before deletion.
    unsafe {
        let font = CreateFontW(
            -canvas.px(13),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dc, font);
        let text = |label: &str, r: Bounds, ink: u32, flags: u32| {
            canvas.text(
                &label.encode_utf16().collect::<Vec<_>>(),
                rect(r),
                ink,
                flags | DT_NOPREFIX,
            )
        };
        let volume = kind == Kind::Volume;
        let speed = kind == Kind::Speed;
        let ink = if volume && value > 100 {
            c.boost
        } else {
            c.accent
        };
        if !volume {
            canvas.heading(
                if speed {
                    "Playback speed"
                } else {
                    "Skip interval"
                },
                rect([14, 6, 170, 30]),
                c.text,
                14,
            );
            text(&kind.label(value), [180, 6, 74, 30], ink, DT_RIGHT);
        }
        kind.parts(|part, r| {
            let [x, y, w, h] = r;
            let hover = Some(part) == hot;
            if part == Part::Slider {
                let left = x + 8;
                let cy = y + h / 2;
                let width = w - 16;
                let frac = if volume {
                    value as f32 / 200.
                } else {
                    (value as f32 - 25.) / 375.
                };
                let filled = (width as f32 * frac).round() as i32;
                let bar = |l, n, color| canvas.panel(rect([l, cy - 2, n, 4]), 2, color, color);
                bar(left, width, c.edge);
                if filled > 0 {
                    bar(
                        left,
                        filled,
                        if volume && muted {
                            c.disabled
                        } else {
                            c.accent
                        },
                    );
                }
                if volume {
                    let mid = left + width / 2;
                    if value > 100 && !muted {
                        bar(mid, filled - width / 2, c.boost);
                    }
                    canvas.panel(rect([mid, cy - 7, 1, 14]), 0, c.muted, c.muted);
                }
                let radius = if hover { 7 } else { 6 };
                let color = if volume && muted { c.muted } else { ink };
                canvas.panel(
                    rect([left + filled - radius, cy - radius, 2 * radius, 2 * radius]),
                    radius,
                    color,
                    color,
                );
                return;
            }
            let selected = part == Part::Preset(value);
            let field = part == Part::Field;
            let fill = if selected {
                c.accent
            } else if hover {
                c.hover
            } else {
                c.panel
            };
            let invalid = input
                .as_ref()
                .is_some_and(|s| !s.is_empty() && kind.parse(s).is_none());
            let border = if field && input.is_some() {
                if invalid { c.warning } else { c.accent }
            } else if field {
                c.edge
            } else {
                fill
            };
            canvas.panel(rect(r), 6, fill, border);
            let label = match part {
                Part::Field => input.as_ref().map_or_else(
                    || {
                        if speed {
                            "Type 0.25–4".into()
                        } else {
                            "Type 1–999 s".into()
                        }
                    },
                    |s| format!("{s}|"),
                ),
                Part::Preset(n) => kind.label(n),
                Part::Plus => "+".into(),
                Part::Minus => "−".into(),
                Part::Apply => "Apply".into(),
                Part::Reset if volume => kind.label(value),
                Part::Reset => "Reset".into(),
                Part::Slider => unreachable!(),
            };
            let color = if selected {
                c.on_accent
            } else if volume {
                if muted { c.muted } else { ink }
            } else if field && input.is_none() {
                c.muted
            } else {
                c.text
            };
            text(&label, r, color, DT_CENTER);
        });
        SelectObject(dc, old);
        DeleteObject(font);
    }
}
