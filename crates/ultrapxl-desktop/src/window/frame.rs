use super::*;

pub(super) fn dimensions(hwnd: HWND) {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut r);
        let dpi = GetDpiForWindow(hwnd);
        let maximized = IsZoomed(hwnd) != 0;
        if r.right > 0 && r.bottom > 0 {
            with(|a| a.viewer.resize(r.right, r.bottom, dpi.max(96), maximized));
        }
    }
}
pub(super) fn display_change(hwnd: HWND, msg: u32) {
    preview::clear(hwnd);
    if matches!(msg, WM_SETTINGCHANGE | WM_SYSCOLORCHANGE) {
        let contrast = ui::high_contrast();
        with(|a| a.viewer.contrast = contrast);
        repaint(hwnd);
    }
    if msg == WM_SETTINGCHANGE && with(|a| a.prefs.follow_theme) {
        let dark = crate::prefs::system_dark();
        with(|a| {
            a.prefs.dark = dark;
            a.viewer.dark = dark;
        });
        repaint(hwnd);
    }
    if with(|a| {
        a.viewer.precision.active() && (msg == WM_DISPLAYCHANGE || !a.renderer.hdr_output())
    }) {
        with(|a| a.viewer.precision.clear());
        repaint(hwnd);
    }
    with(|a| {
        a.renderer.display.refresh(hwnd, msg != WM_MOVE);
        video::update_hdr(a);
    });
}

pub(super) fn hide_chrome(hwnd: HWND) {
    // SAFETY: disarm only our own timer and hide the cursor over our client area.
    unsafe {
        if !with(|a| a.viewer.fullscreen) {
            KillTimer(hwnd, HIDE);
            return;
        }
        if with(|a| {
            let v = &mut a.viewer;
            if a.panel.is_none()
                && v.focus.is_none()
                && v.hover.is_none()
                && v.pressed.is_none()
                && v.drag.is_none()
            {
                v.chrome = false;
                true
            } else {
                false
            }
        }) {
            KillTimer(hwnd, HIDE);
            let mut point = POINT::default();
            if with(|a| a.viewer.video().is_some())
                && GetCursorPos(&mut point) != 0
                && WindowFromPoint(point) == hwnd
            {
                ScreenToClient(hwnd, &mut point);
                with(|a| a.last_pointer = Some((point.x, point.y)));
                SetCursor(null_mut());
            }
            repaint(hwnd);
        }
    }
}

pub(super) fn placement(hwnd: HWND) -> WINDOWPLACEMENT {
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe {
        GetWindowPlacement(hwnd, &mut p);
    }
    p
}
pub(super) fn monitor(hwnd: HWND) -> MONITORINFO {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info
}

pub(super) fn mini(hwnd: HWND) {
    if !with(|a| {
        a.viewer.video().is_some_and(|s| s.ready) || a.viewer.mini || a.viewer.audio.is_some()
    }) {
        return;
    }
    if with(|a| a.viewer.fullscreen && !a.viewer.mini) {
        fullscreen(hwnd);
    }
    set_mode(hwnd, true);
}
pub(super) fn fullscreen(hwnd: HWND) {
    set_mode(hwnd, false);
}
fn set_mode(hwnd: HWND, mini: bool) {
    // SAFETY: save normal position and maximize state before switching styles.
    unsafe {
        SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        let was_mini = with(|a| a.viewer.mini);
        let saved = with(|a| a.restore.take());
        with(|a| {
            a.viewer.fullscreen = saved.is_none();
            a.viewer.mini = mini && saved.is_none();
            if saved.is_some() {
                a.viewer.precision.clear();
            }
            a.viewer.chrome = true;
            a.viewer.hover = None;
        });
        if let Some(p) = saved {
            KillTimer(hwnd, HIDE);
            if was_mini {
                actions::pin(hwnd, with(|a| a.prefs.topmost));
            }
            SetWindowLongW(
                hwnd,
                GWL_STYLE,
                (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN) as i32,
            );
            SetWindowPlacement(hwnd, &p);
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        } else {
            let p = placement(hwnd);
            with(|a| a.restore = Some(p));
            let info = monitor(hwnd);
            let r = if mini {
                let work = info.rcWork;
                let scale = with(|a| a.viewer.scale);
                let margin = (16. * scale).round() as i32;
                let w = ((480. * scale).round() as i32).min(work.right - work.left - 2 * margin);
                let h = ((270. * scale).round() as i32).min(work.bottom - work.top - 2 * margin);
                RECT {
                    left: work.right - margin - w,
                    top: work.bottom - margin - h,
                    right: work.right - margin,
                    bottom: work.bottom - margin,
                }
            } else {
                info.rcMonitor
            };
            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetWindowLongW(
                hwnd,
                GWL_STYLE,
                (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN | if mini { WS_THICKFRAME } else { 0 })
                    as i32,
            );
            SetWindowPos(
                hwnd,
                if mini { HWND_TOPMOST } else { HWND_TOP },
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
            SetTimer(hwnd, HIDE, 1900, None);
        }
    }
    dimensions(hwnd);
    memory_timer(hwnd);
    repaint(hwnd);
}
