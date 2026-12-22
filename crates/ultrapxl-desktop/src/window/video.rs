//! An input-transparent native canvas. Keep synchronous Win32 calls outside
//! the App borrow, and never reuse a host across gallery generations.
use super::*;

pub(super) struct Surface {
    generation: u64,
    hwnd: HWND,
    bounds: Option<[i32; 4]>,
}
pub(super) fn sync(parent: HWND) {
    let retired = with(|a| {
        if a.surface.as_ref().is_some_and(|s| {
            s.generation != a.viewer.gallery.generation() || a.viewer.error.is_some()
        }) {
            a.surface.take()
        } else {
            None
        }
    });
    if let Some(s) = retired {
        unsafe {
            KillTimer(parent, START_VIDEO);
            if !s.hwnd.is_null() {
                DestroyWindow(s.hwnd);
            }
        }
    }
    let start = with(|a| {
        let v = &a.viewer;
        if a.surface.is_none() && v.video().is_some() && v.error.is_none() {
            a.surface = Some(Surface {
                generation: v.gallery.generation(),
                hwnd: null_mut(),
                bounds: None,
            });
            return Some(if v.gallery.is_scanning() {
                1
            } else if a.held.as_ref().is_some_and(hold::HeldKey::repeating) {
                165
            } else {
                75
            });
        }
        None
    });
    if let Some(delay) = start {
        // A held key can pass through a movie without booting a decoder.
        unsafe {
            SetTimer(parent, START_VIDEO, delay, None);
        }
    }
    let change = with(|a| {
        let v = &a.viewer;
        let surface = a.surface.as_mut()?;
        if surface.hwnd.is_null() || !v.video()?.ready {
            return None;
        }
        let (x, y, w, h) = v.model().active_canvas();
        let bounds = [x, y, w, h].map(|n| (n * v.scale).round() as i32);
        (surface.bounds.replace(bounds) != Some(bounds)).then_some((surface.hwnd, bounds))
    });
    if let Some((hwnd, [x, y, w, h])) = change {
        unsafe {
            SetWindowPos(hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}
pub(super) fn start(parent: HWND) {
    unsafe {
        KillTimer(parent, START_VIDEO);
    }
    let Some((w, h)) = with(|a| {
        let s = a.surface.as_ref()?;
        let v = &a.viewer;
        let (_, _, w, h) = v.model().active_canvas();
        (s.generation == v.gallery.generation() && s.hwnd.is_null())
            .then_some(((w * v.scale) as i32, (h * v.scale) as i32))
    }) else {
        return;
    };
    // SAFETY: the parent owns this disabled child. The video worker only
    // passes its numeric handle to mpv, which sizes its own child to fit.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            w!("STATIC"),
            null(),
            WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN,
            0,
            0,
            w,
            h,
            parent,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    with(|a| {
        if hwnd.is_null() {
            a.viewer.fail_video("Cannot create the video surface.");
        } else if let Some(s) = &mut a.surface {
            s.hwnd = hwnd;
            a.viewer.start_video(hwnd as usize);
        }
    });
    repaint(parent);
}

pub(super) fn slider(v: &mut Viewer, x: f32, finish: bool) -> bool {
    if let Some(id) = v.pressed
        && let Some(fraction) = v.model().slider(id, x / v.scale)
    {
        v.slider(id, fraction, finish);
        return true;
    }
    false
}
