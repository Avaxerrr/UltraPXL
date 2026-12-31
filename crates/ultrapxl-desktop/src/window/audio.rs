use super::{
    Command, HWND, LPARAM, MOUSE_LEAVE, WPARAM, commands, dispatch, frame, local, point, refresh,
    repaint, runtime, shell, transport, ui, update_title, with,
};
use commands::audio::{
    Action::{self, *},
    MenuState, Panel,
};
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
mod editor;
mod queue;
const TIMER: usize = 24;
const SCRUB: usize = 26;
pub(super) fn sync(hwnd: HWND) {
    with(|a| {
        let Some(p) = a.viewer.audio.as_ref() else {
            a.music = None;
            return;
        };
        if a.music.is_none() {
            a.music = transport::Transport::new(hwnd as usize).ok()
        }
        if let Some(music) = &mut a.music {
            let _ = music.update(
                p.ready && !p.paused && !p.ended,
                p.title(),
                p.artist(),
                &p.source.album,
                p.source.cover_png.as_ref(),
            );
        }
    })
}
fn update(hwnd: HWND) {
    let changed = with(|a| {
        let v = &mut a.viewer;
        if v.audio.is_none() {
            return false;
        }
        v.audio_events();
        a.prefs.listening = v.listening;
        v.audio.is_none()
    });
    if changed {
        refresh(hwnd);
        return;
    }
    sync(hwnd);
    update_title(hwnd);
    // SAFETY: a minimized window still drains events and owns the output.
    if unsafe { IsIconic(hwnd) } == 0 {
        repaint(hwnd)
    }
}
fn popup(hwnd: HWND, scope: Action) {
    let Some(menu) = with(|a| MenuState::read(&a.viewer)) else {
        return;
    };
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    if let Some(action) = menu.show(hwnd, p.x, p.y, scope) {
        perform(hwnd, action)
    }
}
fn perform(hwnd: HWND, action: Action) {
    if matches!(action, Show(_) | Add(_) | FindTrack) && with(|a| a.viewer.mini) {
        frame::mini(hwnd);
    }
    match action {
        Menu | Speed(0) | PresetMenu => return popup(hwnd, action),
        EditSpeed | EditSkip | SavePreset(_) | DeletePreset(_) => editor::show(hwnd, action),
        Mini => frame::mini(hwnd),
        Full => frame::fullscreen(hwnd),
        Open => dispatch(hwnd, Command::Click(ui::Button::Open)),
        Theme => dispatch(hwnd, Command::Theme),
        QuickEdit => dispatch(hwnd, Command::Click(ui::Button::Edit)),
        Settings => dispatch(hwnd, Command::Preferences),
        Reveal => dispatch(hwnd, Command::Reveal),
        Mixed => {
            // Apply at the next folder open. Preserve the current queue,
            // including explicit playlists, edits and duplicate tracks.
            with(|a| {
                let v = &mut a.viewer;
                if let Some(p) = v.audio.as_mut() {
                    p.prefs.mixed = !p.prefs.mixed;
                    a.prefs.listening = p.prefs;
                    v.workers.order.2 = p.prefs.mixed;
                    p.notice = Some((
                        "Folder setting saved for next open",
                        std::time::Instant::now(),
                    ));
                }
            });
        }
        FindTrack | ClearSearch => queue::focus(action),
        SavePlaylist => queue::save(hwnd),
        Add(next) => {
            if let Some(path) = shell::open(hwnd, false) {
                with(|a| {
                    if let Some(p) = &mut a.viewer.audio {
                        p.add(path, next)
                    }
                })
            }
        }
        _ => {
            if let Sleep(minutes) = action {
                unsafe {
                    KillTimer(hwnd, TIMER);
                    if minutes > 0 {
                        SetTimer(hwnd, TIMER, 1000, None);
                    }
                }
            }
            with(|a| {
                if let Some(p) = &mut a.viewer.audio {
                    p.act(action)
                }
            })
        }
    }
    update(hwnd)
}
pub(super) fn menu(hwnd: HWND) {
    popup(hwnd, Menu)
}
// Translate before dispatch only when an audio text field already has
// focus. A printable shortcut opening search must not enter its own letter.
pub(super) fn accepts_text() -> bool {
    with(|app| {
        app.viewer.audio.as_ref().is_none_or(|p| {
            !app.viewer.mini && p.panel == Panel::Queue && p.focus == Some(FindTrack)
        })
    })
}
fn key(hwnd: HWND, k: u16, repeat: bool) {
    if queue::key(hwnd, k, repeat) {
        return;
    }
    let ctrl = commands::down(VK_CONTROL);
    let shift = commands::down(VK_SHIFT);
    let Some((skip, full, panel, focus, keys, marking)) = with(|a| {
        let p = a.viewer.audio.as_ref()?;
        Some((
            p.prefs.skip as i32,
            a.viewer.fullscreen,
            p.panel,
            p.focus,
            p.prefs.keys,
            p.segment_start.is_some() && p.segment_end.is_none(),
        ))
    }) else {
        return;
    };
    let action = match k {
        VK_E if ctrl && shift => QuickEdit,
        VK_F1 => return dispatch(hwnd, Command::Help),
        VK_TAB => {
            with(|a| {
                let v = &mut a.viewer;
                let Some(p) = v.audio.as_ref() else { return };
                let layout = ui::audio::Layout::new(&v.model(), p);
                let n = layout.items.len();
                let current = layout.items.iter().position(|(id, _)| Some(*id) == p.focus);
                let first = if shift { n - 1 } else { 0 };
                let i = current.map_or(first, |i| (i + if shift { n - 1 } else { 1 }) % n);
                let p = v.audio.as_mut().unwrap();
                // A stationary cursor must not override the keyboard hint.
                p.hover = None;
                p.focus = Some(layout.items[i].0)
            });
            repaint(hwnd);
            return;
        }
        VK_ESCAPE if full => Full,
        VK_ESCAPE if panel != Panel::None => Show(panel),
        VK_ESCAPE if marking => ClearSegment,
        VK_ESCAPE => {
            with(|a| {
                if let Some(p) = &mut a.viewer.audio {
                    p.focus = None
                }
            });
            repaint(hwnd);
            return;
        }
        VK_RETURN => focus.unwrap_or(Toggle),
        VK_SPACE | VK_MEDIA_PLAY_PAUSE => Toggle,
        VK_MEDIA_PREV_TRACK | VK_PRIOR => Prev,
        VK_MEDIA_NEXT_TRACK | VK_NEXT => Next,
        VK_RIGHT if ctrl => Next,
        VK_LEFT if ctrl => Prev,
        VK_RIGHT | VK_LEFT => Skip(if k == VK_RIGHT { skip } else { -skip }),
        VK_UP | VK_DOWN => {
            let dir = if k == VK_UP { 1 } else { -1 };
            if let Some(Eq(i)) = focus {
                let value = with(|a| a.viewer.listening.bands[i]);
                Band(i, (value + dir).clamp(-12, 12))
            } else {
                Level(dir as i32 * 5)
            }
        }
        VK_HOME => Restart,
        VK_O if ctrl && !shift => Open,
        VK_OEM_COMMA if ctrl && !shift => Settings,
        VK_APPS => Menu,
        _ => match keys.lookup(k, ctrl, shift) {
            Some(action) => action,
            None if k == VK_O && ctrl && shift => Open,
            None if with(|a| {
                a.prefs.shortcuts.lookup(k, ctrl, shift) == Some(Command::Click(ui::Button::Edit))
            }) =>
            {
                QuickEdit
            }
            None => return,
        },
    };
    if !repeat
        || matches!(
            action,
            Skip(_) | Level(_) | Band(_, _) | Rate(_) | Next | Prev
        )
    {
        perform(hwnd, action)
    }
}
fn mouse(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    let (px, py) = if msg == WM_MOUSEWHEEL {
        local(hwnd, lp)
    } else {
        let pt = point(lp);
        (pt.x as f32, pt.y as f32)
    };
    let mut action = None;
    let mut capture = false;
    let mut drag_row = false;
    let mut preview_delay = None;
    let handled = with(|app| {
        let v = &mut app.viewer;
        let (x, y) = (px / v.scale, py / v.scale);
        let Some(p) = v.audio.as_ref() else {
            return false;
        };
        if v.pressed.is_some()
            || (!v.fullscreen
                && y < ui::TITLE_HEIGHT
                && p.pressed.is_none()
                && msg != WM_MOUSEWHEEL)
        {
            return false;
        }
        let layout = ui::audio::Layout::new(&v.model(), p);
        let hit = layout.hit(x, y);
        let p = v.audio.as_mut().unwrap();
        v.hover = None;
        p.hover = hit;
        if msg == WM_MOUSEWHEEL {
            let delta = ((wp >> 16) as i16 as f32 / 120.).round() as i32;
            if layout.pane.is_some_and(|r| x >= r.left && y <= r.bottom) {
                let shift = |n: usize, count: usize| {
                    n.saturating_add_signed(-3 * delta as isize)
                        .min(count.saturating_sub(layout.rows))
                };
                match p.panel {
                    Panel::Queue => p.offset = shift(p.offset, p.queue.visible_count()),
                    Panel::Info => {
                        let limit = layout.info_limit();
                        p.source.info_offset = p
                            .source
                            .info_offset
                            .min(limit)
                            .saturating_add_signed(-delta.signum() as isize)
                            .min(limit);
                    }
                    Panel::Lyrics => {
                        p.lyrics_offset = Some(shift(
                            p.lyrics_offset.unwrap_or_else(|| {
                                p.source.line().unwrap_or(0).saturating_sub(layout.rows / 2)
                            }),
                            p.source.lines.len(),
                        ))
                    }
                    Panel::Equalizer => {
                        if let Some(Eq(i)) = hit {
                            action = Some(Band(
                                i,
                                (p.prefs.bands[i] as i32 + delta).clamp(-12, 12) as i8,
                            ))
                        }
                    }
                    _ => {}
                }
            } else {
                action = Some(if hit == Some(Speed(0)) {
                    Rate(delta * 5)
                } else if hit == Some(Seek) {
                    Skip(delta * p.prefs.skip as i32)
                } else {
                    Level(delta * 5)
                })
            }
            return true;
        }
        if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            p.pressed = hit;
            p.focus = None;
            capture = hit.is_some();
            drag_row = matches!(hit, Some(Select(_)));
        }
        p.cursor = layout.frac(Seek, x, y);
        if let Some(id) = p.pressed {
            let fraction = layout.frac(id, x, y);
            match id {
                Seek => {
                    let t = p.duration() * fraction as f64;
                    if msg == WM_LBUTTONUP {
                        p.seek(t)
                    } else {
                        preview_delay = p.scrub(t);
                    }
                }
                Volume => {
                    action = Some(Level(
                        (fraction * 200.).round() as i32 - p.prefs.volume as i32,
                    ))
                }
                Eq(i) => {
                    let b = crate::ui::adjustment::eq_gain(fraction);
                    if p.prefs.bands[i] != b {
                        action = Some(Band(i, b))
                    }
                }
                Select(i)
                    if msg == WM_LBUTTONUP && matches!(hit, Some(Select(other)) if other != i) =>
                {
                    if let Some(Select(other)) = hit {
                        action = Some(Move(i, other as isize - i as isize));
                    }
                }
                Select(i)
                    if msg == WM_LBUTTONUP
                        && hit == Some(id)
                        && commands::down(VK_SHIFT)
                        && i != p.queue.index =>
                {
                    action = Some(Move(i, isize::MAX))
                }
                _ if msg == WM_LBUTTONUP && hit == Some(id) => action = Some(id),
                _ => {}
            }
        }
        if msg == WM_LBUTTONUP {
            p.pressed = None;
        }
        true
    });
    if handled {
        // SAFETY: changing capture may reenter the message loop.
        unsafe {
            if let Some(ms) = preview_delay {
                SetTimer(hwnd, SCRUB, ms, None);
            }
            if capture {
                SetCapture(hwnd);
                if drag_row {
                    SetTimer(hwnd, queue::SCROLL, 125, None);
                }
            }
            if msg == WM_LBUTTONUP && GetCapture() == hwnd {
                ReleaseCapture();
            }
            if msg == WM_MOUSEMOVE {
                let mut request = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut request);
            }
        }
        if let Some(action) = action {
            perform(hwnd, action)
        } else {
            repaint(hwnd)
        }
    }
    handled
}
pub(super) fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if msg == WM_CHAR {
        return queue::character(hwnd, wp as u16);
    }
    if msg == WM_TIMER && wp == queue::SCROLL {
        queue::scroll(hwnd);
        return true;
    }
    if msg == WM_TIMER && wp == SCRUB {
        // SAFETY: one-shot, window-local timer without a callback.
        unsafe {
            KillTimer(hwnd, SCRUB);
        }
        with(|a| {
            if let Some(p) = &mut a.viewer.audio {
                p.preview_scrub();
            }
        });
        return true;
    }
    if matches!(msg, WM_CAPTURECHANGED | WM_LBUTTONUP | WM_CANCELMODE)
        || (msg == WM_SIZE && wp == SIZE_MINIMIZED as usize)
    {
        // SAFETY: cancel only the window's drag timers.
        unsafe {
            KillTimer(hwnd, queue::SCROLL);
            KillTimer(hwnd, SCRUB);
        }
        if msg != WM_LBUTTONUP {
            with(|a| {
                if let Some(p) = &mut a.viewer.audio {
                    p.finish_scrub();
                    p.pressed = None;
                }
            });
        }
    }
    if msg == runtime::audio::UPDATED {
        update(hwnd);
        return true;
    }
    if msg == WM_TIMER && wp == TIMER {
        if with(|a| a.viewer.audio.as_ref().is_none_or(|p| p.sleep.is_none())) {
            unsafe {
                KillTimer(hwnd, TIMER);
            }
        } else {
            update(hwnd)
        }
        return true;
    }
    if !matches!(
        msg,
        WM_KEYDOWN
            | WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_MOUSEWHEEL
            | WM_CAPTURECHANGED
            | MOUSE_LEAVE
            | WM_CONTEXTMENU
            | WM_XBUTTONDOWN
            | transport::BUTTON
            | WM_APPCOMMAND
    ) || !with(|a| a.viewer.audio.is_some())
    {
        return false;
    }
    match msg {
        WM_KEYDOWN => key(hwnd, wp as u16, lp & (1 << 30) != 0),
        WM_CONTEXTMENU => menu(hwnd),
        WM_XBUTTONDOWN => perform(hwnd, if wp >> 16 == 1 { Prev } else { Next }),
        WM_APPCOMMAND => match (lp >> 16) & 0xfff {
            11 => perform(hwnd, Next),
            12 => perform(hwnd, Prev),
            14 => perform(hwnd, Toggle),
            _ => return false,
        },
        transport::BUTTON => {
            use windows::Media::SystemMediaTransportControlsButton as B;
            let paused = with(|a| a.viewer.audio.as_ref().is_some_and(|p| p.paused || p.ended));
            match B(wp as i32) {
                B::Next => perform(hwnd, Next),
                B::Previous => perform(hwnd, Prev),
                B::Play if paused => perform(hwnd, Toggle),
                B::Pause if !paused => perform(hwnd, Toggle),
                _ => {}
            }
        }
        MOUSE_LEAVE | WM_CAPTURECHANGED => {
            with(|a| {
                if let Some(p) = &mut a.viewer.audio {
                    p.hover = None;
                }
            });
            return false;
        }
        _ => return mouse(hwnd, msg, wp, lp),
    }
    true
}
