use super::*;

pub(super) fn point(l: LPARAM) -> POINT {
    POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    }
}
pub(super) fn local(hwnd: HWND, l: LPARAM) -> (f32, f32) {
    let mut p = point(l);
    unsafe {
        ScreenToClient(hwnd, &mut p);
    }
    (p.x as f32, p.y as f32)
}

pub(super) fn hit_test(v: &Viewer, x: f32, y: f32) -> u32 {
    if v.fullscreen {
        return HTCLIENT;
    }
    let (dx, dy) = (x / v.scale, y / v.scale);
    if !v.maximized {
        let edge = 6.;
        let left = dx < edge;
        let right = dx >= v.w - edge;
        if dy < edge {
            return if left {
                HTTOPLEFT
            } else if right {
                HTTOPRIGHT
            } else {
                HTTOP
            };
        }
        if dy >= v.h - edge {
            return if left {
                HTBOTTOMLEFT
            } else if right {
                HTBOTTOMRIGHT
            } else {
                HTBOTTOM
            };
        }
        if left {
            return HTLEFT;
        }
        if right {
            return HTRIGHT;
        }
    }
    if dy < ui::TITLE_HEIGHT && v.hit(x, y).is_none() {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

pub(super) fn pointer_move(hwnd: HWND, p: POINT) {
    let (x, y) = (p.x as f32, p.y as f32);
    let changed = with(|a| {
        let v = &mut a.viewer;
        let mut changed = !v.chrome;
        if v.fullscreen {
            v.chrome = true;
            unsafe {
                SetTimer(hwnd, HIDE, 1900, None);
            }
        }
        if let Some((old_x, old_y)) = v.drag {
            let before = v.view.center();
            v.view.pan(x - old_x, y - old_y);
            v.drag = Some((x, y));
            changed |= v.view.center() != before;
        }
        let hover = v.hit(x, y);
        if hover != v.hover {
            changed = true;
            v.hover = hover;
        }
        changed
    });
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        TrackMouseEvent(&mut track);
    }
    if changed {
        repaint(hwnd);
    }
}
