//! Single-window native event loop. Never hold an App borrow across a
//! modal shell call, SetWindowPos, or other synchronous message dispatch.
use crate::{
    commands::{
        self,
        Command::{self, *},
    },
    prefs::Settings,
    render::Renderer,
    runtime,
    shell::{self, wide},
    ui::{self, Button::*},
    viewer::Viewer,
};
use std::{
    cell::RefCell,
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};
use windows::core::{Error, Result};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*, Input::KeyboardAndMouse::*, Shell::DragAcceptFiles, WindowsAndMessaging::*,
        },
    },
    core::w,
};

mod access;
mod adjust;
mod frame;
use frame::{dimensions, fullscreen, monitor, placement};

mod actions;
use actions::{dispatch, menu, open, slides};

mod hold;
pub(crate) mod instances;

mod audio;
mod pointer;
mod preview;
mod transport;
mod video;
use pointer::{hit_test, local, point, pointer_move};

struct App {
    viewer: Viewer,
    music: Option<transport::Transport>,
    renderer: Renderer,
    prefs: Settings,
    initial_playback: crate::prefs::Playback,
    initial_audio: crate::prefs::Listening,
    restore: Option<WINDOWPLACEMENT>,
    scroll: f32,
    held: Option<hold::HeldKey>,
    title_generation: Option<u64>,
    first_paint: bool,
    slide_errors: usize,
    surface: Option<video::Surface>,
    timeline: preview::Timeline,
    panel: Option<adjust::Panel>,
    last_pointer: Option<(i32, i32)>,
}
thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
}
fn with<T: Default>(f: impl FnOnce(&mut App) -> T) -> T {
    APP.with(|slot| {
        slot.try_borrow_mut()
            .ok()
            .and_then(|mut app| app.as_mut().map(f))
            .unwrap_or_default()
    })
}

const SLIDES: usize = 1;
const HIDE: usize = 2;
const NEXT_TAP: usize = 3;
const REPEAT: usize = 4;
const PROGRESS: usize = 5;
const ANIMATE: usize = 6;
const SETTLE_FIT: usize = 16;
const START_VIDEO: usize = 18;
const VIDEO_CLICK: usize = 19;
const VIDEO_PROGRESS: usize = 21;
const RAM_SAMPLE: usize = 17;

fn sample_memory(hwnd: HWND) {
    if with(|a| {
        if !a.prefs.show_memory
            || a.viewer.fullscreen
            || a.viewer.gallery.is_empty()
            || a.viewer.loading
        {
            return false;
        }
        let label = runtime::resident_memory().unwrap_or_else(|| "RAM  —".into());
        a.viewer.update_memory(label)
    }) {
        repaint(hwnd);
    }
}

fn memory_timer(hwnd: HWND) {
    let enabled = with(|a| {
        if !a.prefs.show_memory {
            a.viewer.update_memory(String::new());
        }
        a.prefs.show_memory && !a.viewer.fullscreen
    });
    // SAFETY: window-local timer with no callback. No polling while
    // minimized or in fullscreen, or when the readout is disabled.
    unsafe {
        if enabled && IsIconic(hwnd) == 0 {
            SetTimer(hwnd, RAM_SAMPLE, 2000, None);
            sample_memory(hwnd);
        } else {
            KillTimer(hwnd, RAM_SAMPLE);
        }
    }
}
const PRECISION_FAILED: u32 = WM_APP + 13;
fn animate(hwnd: HWND) {
    let (changed, due) = with(|a| a.viewer.tick(Instant::now()));
    // SAFETY: the window owns one one-shot timer. A worker notification
    // wakes it again if the following frame was still decoding.
    unsafe {
        KillTimer(hwnd, ANIMATE);
        if let Some(delay) = due {
            SetTimer(
                hwnd,
                ANIMATE,
                delay.as_nanos().div_ceil(1_000_000).max(1) as u32,
                None,
            );
        }
    }
    if changed {
        repaint(hwnd);
    }
}
const MOUSE_LEAVE: u32 = 0x02A3;
fn repaint(hwnd: HWND) {
    // SAFETY: null rect invalidates this window's client area.
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
}
fn update_title(hwnd: HWND) {
    let title = with(|a| {
        let generation = a.viewer.gallery.generation();
        if a.title_generation == Some(generation) {
            return None;
        }
        a.title_generation = Some(generation);
        let name = a.viewer.model().title;
        Some(if name.is_empty() {
            wide("UltraPXL")
        } else {
            wide(format!("{name} — UltraPXL"))
        })
    });
    if let Some(title) = title {
        // SAFETY: the synchronous call uses a live terminated string. No
        // application borrow is held during message dispatch.
        unsafe { SetWindowTextW(hwnd, title.as_ptr()) };
    }
}

fn refresh(hwnd: HWND) {
    unsafe {
        KillTimer(hwnd, VIDEO_CLICK);
    }
    if with(|a| {
        a.viewer.mini
            && a.viewer.audio.is_none()
            && (a.viewer.video().is_none() || a.viewer.error.is_some())
    }) {
        fullscreen(hwnd);
    }
    video::sync(hwnd);
    audio::sync(hwnd);
    instances::update_role(hwnd);
    update_title(hwnd);
    // Don't spend a synchronized present drawing the old image just to
    // flash an opening label. READY always schedules the new image at once.
    let pending =
        with(|a| a.viewer.loading && a.viewer.photo.is_some() && !a.viewer.showing_preview());
    // SAFETY: a window-local timer with no callback, canceled on completion.
    unsafe {
        if pending && SetTimer(hwnd, PROGRESS, 75, None) != 0 {
            return;
        }
        KillTimer(hwnd, PROGRESS);
    }
    repaint(hwnd);
}
fn paint(hwnd: HWND) {
    video::sync(hwnd);
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: pair BeginPaint and EndPaint, even on device loss.
    unsafe {
        BeginPaint(hwnd, &mut ps);
    }
    // Device setup can outlast decoding. Consume a completed first frame
    // before the first EndDraw instead of submitting an obsolete placeholder.
    let drained = with(|a| {
        if !std::mem::take(&mut a.first_paint) || (!a.viewer.loading && a.viewer.video().is_none())
        {
            return false;
        }
        let v = &mut a.viewer;
        if a.renderer
            .prepare_target(
                windows::Win32::Foundation::HWND(hwnd),
                v.scale * 96.,
                &v.model(),
                false,
            )
            .is_err()
        {
            a.renderer.reset();
        }
        if v.video().is_some() {
            video::update_hdr(a);
            a.viewer.video_events()
        } else {
            v.drain()
        }
    });
    if drained {
        video::sync(hwnd);
        update_title(hwnd);
    }
    let failed = with(|a| {
        let v = &mut a.viewer;
        let draw = |r: &mut Renderer| {
            r.paint(
                windows::Win32::Foundation::HWND(hwnd),
                v.scale * 96.,
                &v.model(),
                &v.view,
                v.displayed(),
            )
        };
        if draw(&mut a.renderer)
            .or_else(|_| {
                a.renderer.reset();
                draw(&mut a.renderer)
            })
            .is_ok()
        {
            let now = Instant::now();
            if v.precision.frame.is_some() && !a.renderer.using_precision() {
                v.precision.clear();
                unsafe {
                    PostMessageW(hwnd, PRECISION_FAILED, 0, 0);
                }
            }
            if a.renderer.needs_fit_timer() {
                unsafe {
                    SetTimer(hwnd, SETTLE_FIT, 1100, None);
                }
            }
            if v.did_paint(now) {
                // Give a queued distinct press its own displayed frame.
                unsafe {
                    SetTimer(hwnd, NEXT_TAP, 32, None);
                }
            } else if let Some(held) = &mut a.held {
                held.schedule(hwnd, v, now);
            }
            return false;
        }
        if v.photo.is_some() {
            v.display_failed();
            a.renderer.reset();
            return true;
        }
        false
    });
    unsafe {
        EndPaint(hwnd, &ps);
    }
    if failed {
        repaint(hwnd);
    }
}

// SAFETY: this procedure is registered only for our single HWND. Win32
// guarantees message-specific pointer validity for the duration of the call.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if let Some(result) = instances::handle(hwnd, msg, wp, lp) {
            return result;
        }
        if audio::handle(hwnd, msg, wp, lp) {
            return 0;
        }
        match msg {
            WM_NCCALCSIZE => {
                if wp != 0 && IsZoomed(hwnd) != 0 && !with(|a| a.viewer.fullscreen) {
                    (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0] = monitor(hwnd).rcWork;
                }
                return 0;
            }
            WM_NCHITTEST => {
                let (x, y) = local(hwnd, lp);
                let code = with(|a| hit_test(&a.viewer, x, y));
                return code.max(HTCLIENT) as isize;
            }
            WM_NCMOUSEMOVE => {
                pointer::caption_hover(hwnd, wp == HTMAXBUTTON as usize);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_NCMOUSELEAVE => {
                pointer::caption_hover(hwnd, false);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            // Keep HTMAXBUTTON and native non-client hover for Snap. Track
            // the custom button ourselves since the native caption is gone.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wp == HTMAXBUTTON as usize => {
                access::clear(hwnd);
                hold::cancel(hwnd);
                SetCapture(hwnd);
                with(|a| {
                    a.viewer.pressed = Some(Maximize);
                    a.viewer.hover = Some(Maximize);
                });
                repaint(hwnd);
            }
            WM_NCLBUTTONUP if with(|a| a.viewer.pressed == Some(Maximize)) => {
                pointer::release(hwnd, local(hwnd, lp));
            }
            WM_NCLBUTTONDBLCLK if with(|a| a.viewer.mini) => fullscreen(hwnd),
            WM_NCLBUTTONDOWN => {
                access::clear(hwnd);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_GETMINMAXINFO => {
                let d = GetDpiForWindow(hwnd).max(96) as i32;
                (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: 360 * d / 96,
                    y: if with(|a| a.viewer.mini) { 260 } else { 300 } * d / 96,
                };
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                paint(hwnd);
                adjust::validate(hwnd);
                preview::sync(hwnd);
                access::validate(hwnd);
            }
            runtime::video::preview::UPDATED => preview::sync(hwnd),
            WM_DRAWITEM if wp == adjust::ID && lp != 0 => {
                adjust::draw(&*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT));
                return 1;
            }
            WM_DRAWITEM if wp == preview::ID && lp != 0 => {
                // SAFETY: Windows supplies this control's borrowed DRAWITEMSTRUCT.
                preview::draw(&*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT));
                return 1;
            }
            PRECISION_FAILED => {
                shell::warn(hwnd, "High precision unavailable. Restored SDR.");
                repaint(hwnd);
            }
            WM_SIZE => {
                adjust::close(hwnd);
                if with(|a| a.viewer.set_minimized(wp == SIZE_MINIMIZED as usize)) {
                    memory_timer(hwnd);
                }
                if wp != SIZE_MINIMIZED as usize {
                    dimensions(hwnd);
                    animate(hwnd);
                    repaint(hwnd);
                } else {
                    hold::cancel(hwnd);
                    KillTimer(hwnd, SETTLE_FIT);
                    with(|a| a.renderer.invalidate_pixels());
                }
            }
            WM_MOVE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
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
                    a.viewer.precision.active()
                        && (msg == WM_DISPLAYCHANGE || !a.renderer.hdr_output())
                }) {
                    with(|a| a.viewer.precision.clear());
                    repaint(hwnd);
                }
                with(|a| {
                    a.renderer.display.refresh(hwnd, msg != WM_MOVE);
                    video::update_hdr(a);
                });
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            crate::render::DISPLAY_UPDATED => {
                if with(|a| {
                    if !a.renderer.display.receive() {
                        return false;
                    }
                    a.renderer.invalidate_pixels();
                    true
                }) {
                    repaint(hwnd);
                }
            }
            WM_DPICHANGED => {
                let r = *(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                dimensions(hwnd);
            }
            WM_DROPFILES => {
                let paths = shell::dropped(wp as _);
                if paths.len() > 1 {
                    hold::cancel(hwnd);
                    slides(hwnd, false);
                    with(|a| a.viewer.open_queue(paths));
                    refresh(hwnd);
                } else if let Some(path) = paths.into_iter().next() {
                    if with(|a| a.viewer.video().is_some_and(|v| v.ready))
                        && runtime::video::subtitle(&path)
                    {
                        with(|a| a.viewer.subtitles(&path));
                    } else {
                        open(hwnd, path);
                    }
                }
            }
            runtime::precision::UPDATED => {
                let err = with(|a| a.viewer.precision.receive().err());
                if let Some(e) = err {
                    shell::warn(hwnd, &e);
                }
                repaint(hwnd);
            }
            runtime::video::UPDATED => {
                let (changed, advanced) = with(|a| {
                    let v = &mut a.viewer;
                    let visible = v.video().is_some_and(|s| s.ready);
                    let changed = v.video_events()
                        && (!visible || !v.fullscreen || v.chrome || v.error.is_some());
                    (changed, v.follow_video(a.prefs.playback.after))
                });
                if advanced || with(|a| a.viewer.mini && a.viewer.error.is_some()) {
                    refresh(hwnd);
                } else if changed {
                    repaint(hwnd);
                }
                instances::video_changed(hwnd);
                video::deliver_capture(hwnd);
            }
            WM_TIMER if wp == adjust::DISMISS => adjust::dismiss(hwnd),
            WM_TIMER if wp == START_VIDEO => video::start(hwnd),
            WM_TIMER if wp == VIDEO_PROGRESS => {
                KillTimer(hwnd, VIDEO_PROGRESS);
                if with(|a| a.viewer.video_progress()) {
                    repaint(hwnd);
                }
            }
            WM_TIMER if wp == VIDEO_CLICK => {
                KillTimer(hwnd, VIDEO_CLICK);
                if with(|a| a.viewer.video().is_some()) {
                    dispatch(hwnd, Click(Transport));
                }
            }
            runtime::playback::FRAME => animate(hwnd),
            WM_TIMER if wp == SETTLE_FIT => {
                KillTimer(hwnd, SETTLE_FIT);
                if with(|a| a.renderer.settle_fit()) {
                    repaint(hwnd);
                }
            }
            WM_TIMER if wp == RAM_SAMPLE => sample_memory(hwnd),
            WM_TIMER if wp == ANIMATE => animate(hwnd),
            runtime::extras::UPDATED => {
                if with(|a| a.viewer.update_extras()) {
                    repaint(hwnd);
                }
            }
            runtime::READY => {
                if with(|a| {
                    let changed = a.viewer.drain();
                    a.viewer.follow_video(a.prefs.playback.after) || changed
                }) {
                    refresh(hwnd);
                }
            }
            WM_TIMER if wp == PROGRESS => {
                KillTimer(hwnd, PROGRESS);
                if with(|a| a.viewer.loading) {
                    repaint(hwnd);
                }
            }
            WM_TIMER if wp == NEXT_TAP => {
                KillTimer(hwnd, NEXT_TAP);
                if with(|a| a.viewer.advance_pending()) {
                    refresh(hwnd);
                }
            }
            WM_TIMER if wp == REPEAT => hold::tick(hwnd),
            WM_TIMER if wp == SLIDES => {
                let action = with(|a| {
                    let v = &a.viewer;
                    if !v.playing || v.loading {
                        return None;
                    }
                    if let Some(s) = v.video()
                        && v.error.is_none()
                        && !s.ended
                    {
                        return None;
                    }
                    a.slide_errors =
                        if v.can_interact() || (v.video().is_some() && v.error.is_none()) {
                            0
                        } else {
                            a.slide_errors + 1
                        };
                    if v.gallery.len() < 2 || a.slide_errors >= v.gallery.len() {
                        Some(None)
                    } else if v.gallery.neighbor(1).is_some() {
                        Some(Some(Click(Next)))
                    } else if a.prefs.loop_slides {
                        Some(Some(Home))
                    } else {
                        Some(None)
                    }
                });
                match action {
                    Some(Some(cmd)) => dispatch(hwnd, cmd),
                    Some(None) => slides(hwnd, false),
                    None => {}
                }
            }
            WM_TIMER if wp == HIDE => {
                if !with(|a| a.viewer.fullscreen) {
                    KillTimer(hwnd, HIDE);
                    return 0;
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
            WM_KEYDOWN if adjust::key(hwnd, wp as u16) => {}
            WM_KEYDOWN if access::key(hwnd, wp as u16, lp & (1 << 30) != 0) => {}
            WM_KEYDOWN => {
                if let Some(cmd) = with(|a| {
                    let v = &a.viewer;
                    if let Some(s) = v.video()
                        && let Some(cmd) = commands::shortcuts::video_key(
                            wp as u16,
                            s.speed,
                            s.skip,
                            &a.prefs.shortcuts,
                            &a.prefs.video_keys,
                        )
                    {
                        return Some(cmd);
                    }
                    commands::key(
                        wp as u16,
                        &a.prefs.shortcuts,
                        v.view.can_pan() && v.can_interact(),
                        a.prefs.keep_zoom || v.comparing(),
                    )
                }) {
                    access::clear(hwnd);
                    if let Click(b @ (Next | Previous)) = cmd {
                        hold::keydown(hwnd, wp as u16, b, lp & (1 << 30) != 0);
                    } else if lp & (1 << 30) == 0
                        || matches!(
                            cmd,
                            Click(ZoomIn | ZoomOut)
                                | Pan(..)
                                | Video(
                                    commands::Transport::Volume(_)
                                        | commands::Transport::Skip(_)
                                        | commands::Transport::Frame(_)
                                )
                        )
                    {
                        dispatch(hwnd, cmd);
                    }
                } else {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                if with(|a| a.held.as_ref().is_some_and(|h| h.key == wp as u16)) {
                    hold::cancel(hwnd);
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_KILLFOCUS | WM_CANCELMODE | WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                adjust::close(hwnd);
                hold::cancel(hwnd);
                access::clear(hwnd);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_SYSKEYDOWN if wp == VK_RETURN as usize => dispatch(hwnd, Properties),
            WM_CONTEXTMENU => {
                let (x, y) = local(hwnd, lp);
                let hit = with(|a| {
                    if lp == -1 {
                        a.viewer.focus
                    } else {
                        a.viewer.hit(x, y)
                    }
                });
                if matches!(hit, Some(Rewind | Forward)) {
                    dispatch(hwnd, SkipOptions);
                } else {
                    menu(hwnd);
                }
            }
            WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => {
                access::clear(hwnd);
                match (wp >> 16) as u16 {
                    XBUTTON1 => dispatch(hwnd, Click(Previous)),
                    XBUTTON2 => dispatch(hwnd, Click(Next)),
                    _ => return DefWindowProcW(hwnd, msg, wp, lp),
                }
                return 1;
            }
            WM_MOUSEWHEEL => {
                access::clear(hwnd);
                hold::cancel(hwnd);
                let delta = (wp >> 16) as i16 as f32 / 120.;
                let point = local(hwnd, lp);
                if adjust::wheel(hwnd, point, delta) {
                    return 0;
                }
                if with(|a| a.viewer.scroll_info(point, delta)) {
                    repaint(hwnd);
                    return 0;
                }
                let navigate = !commands::down(VK_CONTROL)
                    && (commands::down(VK_SHIFT) || with(|a| a.prefs.wheel));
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
            WM_SETCURSOR
                if (lp as u16) == HTCLIENT as u16
                    && with(|a| {
                        a.viewer.fullscreen
                            && !a.viewer.mini
                            && !a.viewer.chrome
                            && a.viewer.video().is_some()
                    }) =>
            {
                SetCursor(null_mut());
                return 1;
            }
            WM_MOUSEMOVE => {
                let p = point(lp);
                if !adjust::movement(hwnd, (p.x as f32, p.y as f32)) {
                    pointer_move(hwnd, p);
                    adjust::hover(hwnd);
                }
            }
            MOUSE_LEAVE => {
                adjust::leave(hwnd);
                with(|a| {
                    a.viewer.hover = None;
                    a.viewer.preview_seek(None);
                    a.viewer.hover_tile(None);
                    a.viewer.track_pixel(None);
                });
                repaint(hwnd);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                access::clear(hwnd);
                hold::cancel(hwnd);
                let p = point(lp);
                let (x, y) = (p.x as f32, p.y as f32);
                if adjust::press(hwnd, (x, y), msg == WM_LBUTTONDBLCLK) {
                    return 0;
                }
                if msg == WM_LBUTTONDBLCLK && with(|a| a.viewer.hit(x, y) == Some(Rate)) {
                    adjust::close(hwnd);
                    dispatch(hwnd, Video(commands::Transport::Rate(100)));
                    return 0;
                }
                if with(|a| {
                    let v = &a.viewer;
                    let (dx, dy) = (x / v.scale, y / v.scale);
                    v.model().on_info(dx, dy) && dx >= v.w - 38. && dy < ui::TITLE_HEIGHT + 40.
                }) {
                    dispatch(hwnd, Info);
                    return 0;
                }
                if let Some(delta) = with(|a| {
                    a.viewer
                        .model()
                        .tile_at(x / a.viewer.scale, y / a.viewer.scale)
                }) {
                    if delta != 0 && msg == WM_LBUTTONDOWN {
                        with(|a| a.viewer.navigate(delta));
                        refresh(hwnd);
                    }
                    return 0;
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
                    if msg == WM_LBUTTONDBLCLK {
                        KillTimer(hwnd, VIDEO_CLICK);
                        dispatch(hwnd, Click(Fullscreen));
                    } else if with(|a| a.viewer.video().is_some_and(|s| s.zoom > 0.)) {
                        SetCapture(hwnd);
                        with(|a| a.viewer.start_video_drag((x, y)));
                    } else {
                        SetTimer(hwnd, VIDEO_CLICK, GetDoubleClickTime(), None);
                    }
                    return 0;
                }
                if msg == WM_LBUTTONDBLCLK && hit.is_none() && canvas_hit {
                    if with(|a| a.viewer.gallery.is_empty()) {
                        dispatch(hwnd, Click(Open));
                    } else {
                        dispatch(hwnd, Fit);
                    }
                } else {
                    SetCapture(hwnd);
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
            WM_LBUTTONUP => {
                let p = point(lp);
                if !adjust::release(hwnd, (p.x as f32, p.y as f32)) {
                    pointer::release(hwnd, (p.x as f32, p.y as f32));
                }
            }
            WM_CAPTURECHANGED => {
                adjust::capture_lost(hwnd);
                with(|a| {
                    a.viewer.finish_scrub();
                    a.viewer.pressed = None;
                    a.viewer.drag = None;
                });
                repaint(hwnd);
            }
            WM_CLOSE => {
                let p = with(|a| a.restore).unwrap_or_else(|| placement(hwnd));
                with(|a| {
                    a.viewer.save_playback(&mut a.prefs.playback);
                    Settings {
                        listening: a.viewer.listening,
                        dark: a.viewer.dark,
                        speed: a.viewer.speed,
                        bounds: Some(p.rcNormalPosition),
                        maximized: p.showCmd == SW_SHOWMAXIMIZED as u32,
                        ..a.prefs
                    }
                    .save(a.initial_playback, a.initial_audio)
                });
                with(|a| a.viewer.close_video());
                DestroyWindow(hwnd);
            }
            WM_DESTROY => {
                access::clear(hwnd);
                APP.with(|v| {
                    v.borrow_mut().take();
                });
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    0
}

pub fn run(mut paths: Vec<PathBuf>) -> Result<()> {
    // SAFETY: initialize the native window and run all UI and COM work on
    // the calling STA. Worker messages contain no borrowed memory.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if paths.first().is_some_and(|p| p.as_os_str() == "--edit") {
            if let Some(source) = crate::editor::Selection::direct(&paths[1..]) {
                crate::editor::show(null_mut(), source, None, Settings::load().dark);
            } else {
                shell::warn(
                    null_mut(),
                    "Choose one photo, video or audio file for Quick Edit.",
                );
            }
            return Ok(());
        }
        let h = GetModuleHandleW(null());
        let name = w!("UltraPXL.Viewer");
        let icon = std::ptr::without_provenance::<u16>(1);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedure),
            hInstance: h,
            lpszClassName: name,
            hIcon: LoadIconW(h, icon),
            hIconSm: LoadImageW(h, icon, IMAGE_ICON, 16, 16, LR_SHARED),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(Error::from_thread());
        }
        let prefs = Settings::load();
        let Some(launch) = instances::launch(&mut paths, prefs.opening) else {
            return Ok(());
        };
        let (x, y, w, hgt) = if let Some(r) = prefs
            .bounds
            .filter(|_| prefs.startup != crate::prefs::Startup::Center)
        {
            (r.left, r.top, r.right - r.left, r.bottom - r.top)
        } else {
            let w = (GetSystemMetrics(SM_CXSCREEN) * 4 / 5).min(1440);
            let h = (GetSystemMetrics(SM_CYSCREEN) * 4 / 5).min(940);
            (
                (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
                w,
                h,
            )
        };
        let hwnd = CreateWindowExW(
            0,
            name,
            w!("UltraPXL"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            w,
            hgt,
            null_mut(),
            null_mut(),
            h,
            null(),
        );
        if hwnd.is_null() {
            return Err(Error::from_thread());
        }
        let mut viewer = Viewer::new(hwnd, prefs.dark);
        viewer.listening = prefs.listening;
        viewer.load_playback(prefs.playback);
        viewer.contrast = ui::high_contrast();
        viewer.workers.watch_folders();
        viewer.configure(&prefs);
        let project = paths
            .first()
            .filter(|p| crate::editor::is_project(p))
            .cloned();
        if launch.selection {
            viewer.play_selection(paths);
        } else if project.is_none() {
            viewer.open_queue(paths);
        }
        let mut renderer = Renderer::new()?;
        renderer.display.refresh(hwnd, false);
        APP.with(|slot| {
            *slot.borrow_mut() = Some(App {
                viewer,
                music: None,
                renderer,
                prefs,
                initial_playback: prefs.playback,
                initial_audio: prefs.listening,
                restore: None,
                scroll: 0.,
                held: None,
                title_generation: None,
                first_paint: true,
                slide_errors: 0,
                surface: None,
                timeline: preview::Timeline::default(),
                panel: None,
                last_pointer: None,
            })
        });
        instances::register(hwnd, launch);
        DragAcceptFiles(hwnd, 1);
        if prefs.topmost {
            actions::pin(hwnd, true);
        }
        dimensions(hwnd);
        refresh(hwnd);
        ShowWindow(
            hwnd,
            if prefs.startup == crate::prefs::Startup::Maximized
                || (prefs.startup == crate::prefs::Startup::Restore && prefs.maximized)
            {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOW
            },
        );
        UpdateWindow(hwnd);
        memory_timer(hwnd);
        runtime::updates::schedule();
        if let Some(path) = project {
            open(hwnd, path);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            // Decide before dispatch. A printable shortcut that focuses the
            // queue search must not also insert itself into the new field.
            if msg.message != WM_KEYDOWN || msg.hwnd != hwnd || audio::accepts_text() {
                TranslateMessage(&msg);
            }
            DispatchMessageW(&msg);
        }
        runtime::shutdown_players();
        runtime::updates::apply_on_exit();
    }
    Ok(())
}
