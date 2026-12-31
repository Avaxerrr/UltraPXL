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
    if v.fullscreen && !v.mini {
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
    if v.mini {
        return if dy < 28. { HTCAPTION } else { HTCLIENT };
    }
    if dy < ui::TITLE_HEIGHT {
        match v.hit(x, y) {
            None => HTCAPTION,
            Some(Maximize) => HTMAXBUTTON,
            _ => HTCLIENT,
        }
    } else {
        HTCLIENT
    }
}

// Preserve non-client hover notifications for the Windows 11 Snap flyout.
pub(super) fn caption_hover(hwnd: HWND, over: bool) {
    if over {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE | TME_NONCLIENT,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: window-local leave notification with no callback.
        unsafe {
            TrackMouseEvent(&mut track);
        }
    }
    let changed = with(|a| {
        let v = &mut a.viewer;
        if over == (v.hover == Some(Maximize)) {
            return false;
        }
        v.hover = over.then_some(Maximize);
        true
    });
    if changed {
        repaint(hwnd);
    }
}

pub(super) fn wheel(hwnd: HWND, point: (f32, f32), delta: f32) {
    access::clear(hwnd);
    hold::cancel(hwnd);
    if adjust::wheel(hwnd, point, delta) {
        return;
    }
    if with(|a| a.viewer.scroll_info(point, delta)) {
        repaint(hwnd);
        return;
    }
    let navigate =
        !commands::down(VK_CONTROL) && (commands::down(VK_SHIFT) || with(|a| a.prefs.wheel));
    let strip = with(|a| {
        let v = &a.viewer;
        v.model().on_strip(point.0 / v.scale, point.1 / v.scale)
    });
    if !strip && commands::down(VK_CONTROL) && with(|a| a.viewer.video().is_some()) {
        with(|a| a.viewer.zoom_video(delta, point));
    } else if !strip && !navigate && with(|a| a.viewer.video().is_some()) {
        dispatch(
            hwnd,
            Video(commands::Transport::Volume(
                (delta * 5.).round().clamp(-100., 100.) as i16,
            )),
        );
    } else if strip || navigate {
        let count = with(|a| {
            a.scroll += delta;
            let n = a.scroll.trunc();
            a.scroll -= n;
            n as isize
        });
        if count != 0 {
            with(|a| {
                if strip {
                    // Preserve each detent while a slow photo is loading.
                    for _ in 0..count.unsigned_abs() {
                        a.viewer.step(-count.signum(), false, Instant::now());
                    }
                } else {
                    a.viewer.navigate(-count);
                }
            });
            refresh(hwnd);
        }
    } else {
        let changed = with(|a| {
            if !a.viewer.can_interact() || (delta <= 0. && a.viewer.view.is_fit()) {
                return false;
            }
            let factor = 1. + f32::from(a.prefs.zoom_percent) * 0.01;
            a.viewer.zoom(factor.powf(delta), Some(point));
            true
        });
        if changed {
            repaint(hwnd);
        }
    }
}

pub(super) fn press(hwnd: HWND, p: POINT, double: bool) {
    // Capture and timer changes belong to this window and run outside App borrows.
    access::clear(hwnd);
    hold::cancel(hwnd);
    let (x, y) = (p.x as f32, p.y as f32);
    if adjust::press(hwnd, (x, y), double) {
        return;
    }
    if double && with(|a| a.viewer.hit(x, y) == Some(Rate)) {
        adjust::close(hwnd);
        dispatch(hwnd, Video(commands::Transport::Rate(100)));
        return;
    }
    if with(|a| {
        let v = &a.viewer;
        let (dx, dy) = (x / v.scale, y / v.scale);
        v.model().on_info(dx, dy) && dx >= v.w - 38. && dy < ui::TITLE_HEIGHT + 40.
    }) {
        dispatch(hwnd, Info);
        return;
    }
    if let Some(delta) = with(|a| {
        a.viewer
            .model()
            .tile_at(x / a.viewer.scale, y / a.viewer.scale)
    }) {
        if delta != 0 && !double {
            with(|a| a.viewer.navigate(delta));
            refresh(hwnd);
        }
        return;
    }
    let hit = with(|a| a.viewer.hit(x, y));
    let canvas_hit = with(|a| {
        let v = &a.viewer;
        let (_, top, width, height) = v.model().canvas();
        x / v.scale < width && (top..top + height).contains(&(y / v.scale))
    });
    if hit.is_none()
        && canvas_hit
        && with(|a| a.viewer.video().is_some() && a.viewer.error.is_none())
    {
        if double {
            unsafe {
                KillTimer(hwnd, VIDEO_CLICK);
            }
            dispatch(hwnd, Click(Fullscreen));
        } else if with(|a| a.viewer.video().is_some_and(|s| s.zoom > 0.)) {
            unsafe {
                SetCapture(hwnd);
            }
            with(|a| a.viewer.start_video_drag((x, y)));
        } else {
            unsafe {
                SetTimer(hwnd, VIDEO_CLICK, GetDoubleClickTime(), None);
            }
        }
        return;
    }
    if double && hit.is_none() && canvas_hit {
        if with(|a| a.viewer.gallery.is_empty()) {
            dispatch(hwnd, Click(Open));
        } else {
            dispatch(hwnd, Fit);
        }
    } else {
        unsafe {
            SetCapture(hwnd);
        }
        with(|a| {
            let v = &mut a.viewer;
            v.pressed = hit;
            video::slider(v, x, false);
            if hit.is_none() && canvas_hit && !v.loading && v.photo.is_some() {
                v.drag = Some((x, y));
            }
        });
        repaint(hwnd);
    }
}

fn finish_press(v: &mut Viewer, (x, y): (f32, f32)) -> Option<ui::Button> {
    v.drag = None;
    let pressed = v.pressed.take()?;
    let inside = if pressed == Maximize {
        hit_test(v, x, y) == HTMAXBUTTON
    } else {
        v.hit(x, y) == Some(pressed)
    };
    inside.then_some(pressed)
}

/// Capture normally sends a client release even when the press began on
/// the caption. Both message paths consume the same press exactly once.
pub(super) fn release(hwnd: HWND, point: (f32, f32)) {
    if with(|a| a.viewer.video_click()) {
        // SAFETY: window-owned timer, cancelled by double-click or navigation.
        unsafe {
            SetTimer(hwnd, VIDEO_CLICK, GetDoubleClickTime(), None);
        }
    }
    let clicked = with(|a| {
        video::slider(&mut a.viewer, point.0, true);
        finish_press(&mut a.viewer, point)
    });
    // SAFETY: release only our capture, outside the borrow. This can
    // synchronously deliver WM_CAPTURECHANGED before dispatch.
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
    if let Some(id) = clicked {
        dispatch(hwnd, Click(id));
    }
    repaint(hwnd);
}

pub(super) fn pointer_move(hwnd: HWND, p: POINT) {
    let (x, y) = (p.x as f32, p.y as f32);
    let changed = with(|a| {
        let v = &mut a.viewer;
        let mut changed = video::slider(v, x, false) || v.track_pixel(Some((x, y)));
        let tile = v.model().tile_at(x / v.scale, y / v.scale);
        changed |= v.hover_tile(tile);
        // Moving an embedded child under a stationary mouse also emits
        // WM_MOUSEMOVE. It must not immediately undo fullscreen auto-hide.
        let moved = a.last_pointer.replace((p.x, p.y)) != Some((p.x, p.y));
        if v.fullscreen && (moved || v.video().is_none()) {
            if !v.chrome {
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
                }
            }
            changed |= !v.chrome;
            v.chrome = true;
            unsafe {
                SetTimer(hwnd, HIDE, 1900, None);
            }
        }
        if let Some((old_x, old_y)) = v.drag {
            if v.video().is_some() {
                v.drag_video(x, y);
            } else {
                let before = v.view.center();
                v.view.pan(x - old_x, y - old_y);
                v.drag = Some((x, y));
                changed |= v.view.center() != before;
            }
        }
        let hover = if v.drag.is_some() { None } else { v.hit(x, y) };
        if v.video().is_some() {
            let preview = if hover == Some(Seek) && v.pressed.is_none() && a.panel.is_none() {
                v.model().slider(Seek, x / v.scale)
            } else {
                None
            };
            changed |= v.preview_seek(preview);
        }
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

#[test]
fn maximize_hit_test_keeps_resize_edges_and_fullscreen_client() {
    let mut v = Viewer::new(std::ptr::null_mut(), true);
    for scale in [1, 2] {
        v.resize(900 * scale, 600 * scale, 96 * scale as u32, false);
        let hit = |x: f32, y: f32| hit_test(&v, x * scale as f32, y * scale as f32);
        assert_eq!(hit(831., 22.), HTMAXBUTTON);
        assert_eq!(hit(831., 2.), HTTOP);
        assert_eq!(hit(877., 22.), HTCLIENT);
        assert_eq!(hit(450., 22.), HTCAPTION);
    }
    v.fullscreen = true;
    assert_eq!(hit_test(&v, 1662., 44.), HTCLIENT);
}

#[test]
fn caption_click_requires_release_on_the_same_button() {
    let mut v = Viewer::new(std::ptr::null_mut(), true);
    for maximized in [false, true] {
        for scale in [1, 2] {
            v.resize(900 * scale, 600 * scale, 96 * scale as u32, maximized);
            let center = (831. * v.scale, 20. * v.scale);
            v.pressed = Some(Maximize);
            assert_eq!(finish_press(&mut v, center), Some(Maximize));
            assert_eq!(finish_press(&mut v, center), None);
            v.pressed = Some(Maximize);
            assert_eq!(finish_press(&mut v, (center.0, center.1 + 120.)), None);
            assert_eq!(finish_press(&mut v, center), None);
        }
    }
}
