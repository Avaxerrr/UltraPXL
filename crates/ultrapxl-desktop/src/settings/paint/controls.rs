//! Custom visuals over standard Win32 input, focus and accessibility.
use super::*;
use windows_sys::Win32::UI::{Controls::WM_MOUSELEAVE, Shell::DefSubclassProc};

fn is_list(id: i32) -> bool {
    LISTS.contains(&id)
}

pub(super) unsafe extern "system" fn control(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    data: usize,
) -> isize {
    // SAFETY: Win32 dispatches on the UI thread. Do not retain the control
    // or its DC across calls. All input stays with the native control.
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                draw_control(hwnd, dc, id as i32, data);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_PRINTCLIENT => {
                draw_control(hwnd, wp as HDC, id as i32, data);
                return 0;
            }
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_QUERY,
                    ..Default::default()
                };
                TrackMouseEvent(&mut track);
                if track.hwndTrack != hwnd || track.dwFlags & TME_LEAVE == 0 {
                    track.dwFlags = TME_LEAVE;
                    track.hwndTrack = hwnd;
                    TrackMouseEvent(&mut track);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            _ => (),
        }
        // BUTTON paints checkmarks and focus rectangles directly during these
        // messages. Defer just that drawing to our WM_PAINT. WM_SETREDRAW can
        // change WS_VISIBLE, so leave hidden controls and combo boxes alone.
        let defer = matches!(msg, BM_SETCHECK | BM_SETSTATE | WM_SETFOCUS | WM_KILLFOCUS)
            && !is_list(id as i32)
            && IsWindowVisible(hwnd) != 0;
        if defer {
            SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        }
        let ret = DefSubclassProc(hwnd, msg, wp, lp);
        if defer {
            SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        }
        if matches!(
            msg,
            BM_SETCHECK
                | BM_SETSTATE
                | WM_MOUSELEAVE
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_ENABLE
                | WM_SETTEXT
                | WM_UPDATEUISTATE
                | CB_SETCURSEL
                | CB_SHOWDROPDOWN
                | WM_KEYDOWN
                | WM_LBUTTONUP
                | WM_LBUTTONDOWN
        ) && IsWindow(hwnd) != 0
        {
            InvalidateRect(hwnd, null(), 0);
        }
        ret
    }
}

fn draw_control(hwnd: HWND, dc: HDC, id: i32, data: usize) {
    // SAFETY: drawing is synchronous on a borrowed DC. Native text copies
    // are bounded, and none of these read-only messages retain pointers.
    unsafe {
        let parent = GetParent(hwnd);
        let dark = if data == 0 {
            checked(parent, DARK)
        } else {
            data == 2
        };
        let p = colors(dark);
        let c = Canvas::new(hwnd, dc);
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect);
        let cy = rect.bottom / 2;
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let over = WindowFromPoint(pt) == hwnd;
        let focus = GetFocus() == hwnd
            && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0;
        let list = is_list(id);
        let pressed = if list {
            SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0
        } else {
            SendMessageW(hwnd, BM_GETSTATE, 0, 0) & BST_PUSHED as isize != 0
        };
        let sheet = if matches!(
            id,
            CLOSE | REPORT | RESET | IDOK | IDCANCEL | GENERAL..=ABOUT
        ) {
            p.title
        } else {
            p.panel
        };
        c.panel(rect, 0, sheet, sheet);
        let hovered = if pressed { p.pressed } else { p.hover };
        let bg = if pressed || over { hovered } else { sheet };
        let ink = if bg == p.accent { p.on_accent } else { p.text };
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) as usize;
        let label = &buf[..len];
        let mut flags = if SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) & UISF_HIDEACCEL as isize != 0
        {
            DT_HIDEPREFIX
        } else {
            0
        };
        match id {
            GENERAL..=ABOUT => {
                let selected = checked(parent, id);
                if selected {
                    c.highlight(rect, p);
                } else if over || pressed || focus {
                    c.panel(rect, 6, bg, if focus { p.accent } else { bg });
                }
                if focus && selected {
                    let mut outline = rect;
                    InflateRect(&mut outline, -c.px(3), -1);
                    c.panel(outline, 5, p.hover, p.accent);
                }
                rect.left += c.px(16);
                c.text(
                    label,
                    rect,
                    if selected && p.hover == p.accent {
                        p.on_accent
                    } else if selected {
                        p.accent
                    } else {
                        ink
                    },
                    flags | DT_END_ELLIPSIS,
                );
                return;
            }
            CLOSE => {
                c.panel(rect, 6, bg, if focus { p.accent } else { bg });
                c.mark(rect.right / 2, cy, ink, Mark::Close);
                return;
            }
            _ if id == IDOK || (matches!(id, CTRL | SHIFT) && checked(parent, id)) => {
                if IsWindowEnabled(hwnd) == 0 {
                    c.panel(rect, 6, p.panel, p.edge);
                    c.text(label, rect, p.muted, flags | DT_CENTER);
                    return;
                }
                let fill = p.accent;
                let edge = if pressed {
                    p.on_accent
                } else if over {
                    p.text
                } else {
                    fill
                };
                c.panel(rect, 6, fill, edge);
                if focus {
                    // A dark inner keyline remains visible on the light
                    // primary button and vice versa in the light theme.
                    let pad = c.px(2);
                    let inner = RECT {
                        left: pad,
                        top: pad,
                        right: rect.right - pad,
                        bottom: rect.bottom - pad,
                    };
                    c.panel(inner, 4, fill, p.on_accent);
                }
                c.text(label, rect, p.on_accent, flags | DT_CENTER);
                return;
            }
            _ if list
                || matches!(
                    id,
                    IDCANCEL
                        | REPORT
                        | RESET
                        | CTRL
                        | SHIFT
                        | DEFAULTS
                        | UPDATES
                        | PROFILE
                        | LICENSE
                        | HELP
                ) =>
            {
                let fill = if over || pressed {
                    bg
                } else if id == IDCANCEL {
                    p.panel
                } else {
                    p.title
                };
                c.panel(
                    rect,
                    6,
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
            _ => {
                c.panel(rect, 6, bg, if focus { p.accent } else { bg });
                let on = checked(parent, id);
                let left = c.px(7);
                let track = RECT {
                    left,
                    top: cy - c.px(8),
                    right: left + c.px(30),
                    bottom: cy + c.px(8),
                };
                let (fill, outline) = if IsWindowEnabled(hwnd) == 0 {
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
                let knob = if on && IsWindowEnabled(hwnd) != 0 {
                    p.on_accent
                } else {
                    p.muted
                };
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
        c.text(
            label,
            rect,
            if IsWindowEnabled(hwnd) == 0 {
                p.muted
            } else {
                ink
            },
            flags,
        );
    }
}
