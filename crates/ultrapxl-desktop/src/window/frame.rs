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

pub(super) fn fullscreen(hwnd: HWND) {
    // SAFETY: save normal position and maximize state before switching styles.
    unsafe {
        SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        let saved = with(|a| a.restore.take());
        with(|a| {
            a.viewer.fullscreen = saved.is_none();
            if saved.is_some() {
                a.viewer.precision.clear();
            }
            a.viewer.chrome = true;
            a.viewer.hover = None;
        });
        if let Some(p) = saved {
            KillTimer(hwnd, HIDE);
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
            let r = monitor(hwnd).rcMonitor;
            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetWindowLongW(
                hwnd,
                GWL_STYLE,
                (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN) as i32,
            );
            SetWindowPos(
                hwnd,
                HWND_TOP,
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
