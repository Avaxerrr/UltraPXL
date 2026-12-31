//! An input-transparent native canvas. A warm player keeps its host hidden
//! between movies. Keep synchronous Win32 calls outside the App borrow.
use super::*;

pub(super) struct Surface {
    generation: u64,
    hwnd: HWND,
    bounds: Option<[i32; 4]>,
}
pub(super) fn update_hdr(a: &mut App) {
    let preference = a.prefs.playback.hdr;
    if a.viewer.video().is_some() {
        let active = preference == crate::prefs::VideoHdr::Passthrough && a.renderer.hdr_output();
        a.viewer.video_hdr(preference, active);
        if a.viewer.video().is_some_and(|v| !v.ready) {
            a.viewer.video_preview_output(a.renderer.sdr_output());
        }
    }
}

pub(super) fn updated(hwnd: HWND) {
    let (changed, advanced) = with(|a| {
        let v = &mut a.viewer;
        let visible = v.video().is_some_and(|s| s.ready);
        let changed =
            v.video_events() && (!visible || !v.fullscreen || v.chrome || v.error.is_some());
        (changed, v.follow_video(a.prefs.playback.after))
    });
    if advanced || with(|a| a.viewer.mini && a.viewer.error.is_some()) {
        refresh(hwnd);
    } else if changed {
        repaint(hwnd);
    }
    instances::video_changed(hwnd);
    deliver_capture(hwnd);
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
    let mut reuse = null_mut();
    if let Some(s) = retired {
        let warm = with(|a| a.viewer.parked_video());
        unsafe {
            KillTimer(parent, START_VIDEO);
            KillTimer(parent, VIDEO_PROGRESS);
            if warm && !s.hwnd.is_null() {
                ShowWindow(s.hwnd, SW_HIDE);
                reuse = s.hwnd;
            } else if !s.hwnd.is_null() {
                DestroyWindow(s.hwnd);
            }
        }
    }
    let pending = with(|a| {
        let v = &a.viewer;
        if a.surface.is_none() && v.video().is_some() && v.error.is_none() {
            a.surface = Some(Surface {
                generation: v.gallery.generation(),
                hwnd: reuse,
                bounds: None,
            });
            update_hdr(a);
            return Some(a.held.as_ref().is_some_and(hold::HeldKey::repeating));
        }
        None
    });
    if let Some(repeating) = pending {
        // Avoid flashing the loading label on fast switches.
        unsafe { SetTimer(parent, VIDEO_PROGRESS, 400, None) };
        // Only a held key can pass through a movie without booting a
        // decoder. Otherwise overlap startup with the first window paint.
        if !repeating || unsafe { SetTimer(parent, START_VIDEO, 165, None) } == 0 {
            start(parent);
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
        with(|a| a.viewer.resize_video_picture(w, h));
        unsafe {
            SetWindowPos(hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}
pub(super) fn start(parent: HWND) {
    unsafe {
        KillTimer(parent, START_VIDEO);
    }
    if with(|a| {
        if let Some(s) = &a.surface
            && s.generation == a.viewer.gallery.generation()
            && !s.hwnd.is_null()
            && a.viewer.parked_video()
        {
            a.viewer.start_video(s.hwnd as usize);
            return true;
        }
        false
    }) {
        return;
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
            WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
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

pub(super) fn deliver_capture(hwnd: HWND) {
    use runtime::video::capture::Output;
    let Some(output) = with(|a| a.viewer.take_capture()) else {
        return;
    };
    // File dialogs and clipboard ownership can pump messages. Never keep
    // the App borrow alive while Windows handles either operation.
    match output {
        Output::Copy(frame) => {
            if shell::copy_frame(hwnd, &frame) {
                with(|a| a.viewer.video_feedback("Frame copied"));
            }
        }
        Output::Save(bytes) => {
            if let Some((source, time)) = with(|a| a.viewer.capture_source()) {
                let path = shell::save_frame(hwnd, &source, time);
                with(|a| a.viewer.save_capture(path, bytes));
            }
        }
        Output::Saved => with(|a| a.viewer.video_feedback("Frame saved")),
        Output::Failed => shell::warn(hwnd, "Could not capture or save this video frame."),
    }
    if with(|a| a.viewer.follow_video(a.prefs.playback.after)) {
        refresh(hwnd);
    }
}
