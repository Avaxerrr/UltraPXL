//! Queue-only input. Keep transport shortcuts out of the search field.
use super::*;
use crate::viewer::audio::Player;
pub(super) const SCROLL: usize = 25;

pub(super) fn focus(action: Action) {
    with(|a| {
        let Some(p) = a.viewer.audio.as_mut() else {
            return;
        };
        p.panel = Panel::Queue;
        p.focus = Some(FindTrack);
        if action == ClearSearch {
            p.queue.search(String::new());
            p.offset = p.queue.visible_current().saturating_sub(2);
        } else {
            p.queue.select_query(true);
        }
    })
}

pub(super) fn save(hwnd: HWND) {
    if with(|a| a.viewer.audio.as_ref().is_none_or(|p| p.queue.saving())) {
        return;
    }
    // Saving opens a modal loop. Do not hold a viewer borrow across it.
    if let Some(path) = shell::save_playlist(hwnd) {
        with(|a| {
            if let Some(p) = a.viewer.audio.as_mut() {
                p.queue.save(hwnd as usize, path);
                p.notice = Some(("Saving playlist…", std::time::Instant::now()));
            }
        });
    }
}

fn edit(op: impl FnOnce(&mut Player)) -> bool {
    with(|a| {
        let v = &mut a.viewer;
        let Some(p) = v.audio.as_mut() else {
            return false;
        };
        if v.mini || p.panel != Panel::Queue || p.focus != Some(FindTrack) {
            return false;
        }
        op(p);
        true
    })
}
pub(super) fn character(hwnd: HWND, unit: u16) -> bool {
    if unit < 32 {
        return false;
    }
    let handled = edit(|p| {
        p.queue.type_unit(unit);
        p.offset = 0;
    });
    if handled {
        repaint(hwnd);
    }
    handled
}

fn paste(hwnd: HWND) -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    // SAFETY: Windows owns the clipboard text. Copy at most 256 UTF-16
    // units, bounded by both the allocation and the first NUL.
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let handle = GetClipboardData(13); // CF_UNICODETEXT
        let mut text = None;
        if !handle.is_null() {
            let count = (GlobalSize(handle) / 2).min(256);
            let data = GlobalLock(handle).cast::<u16>();
            if !data.is_null() {
                let units = std::slice::from_raw_parts(data, count);
                let end = units.iter().position(|&x| x == 0).unwrap_or(count);
                text = Some(String::from_utf16_lossy(&units[..end]));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        text
    }
}

pub(super) fn key(hwnd: HWND, k: u16, repeat: bool) -> bool {
    if matches!(
        k,
        VK_TAB | VK_F2..=VK_F12 | VK_MEDIA_PREV_TRACK | VK_MEDIA_NEXT_TRACK | VK_MEDIA_PLAY_PAUSE
    ) {
        return false;
    }
    let ctrl = commands::down(VK_CONTROL);
    if ctrl && !matches!(k, VK_BACK | VK_DELETE | VK_A | VK_V) {
        return false;
    }
    if ctrl && k == VK_V && edit(|_| {}) {
        if !repeat && let Some(text) = paste(hwnd) {
            edit(|p| {
                p.queue.type_text(&text);
                p.offset = 0;
            });
            repaint(hwnd);
        }
        return true;
    }
    let mut action = None;
    let handled = edit(|p| match k {
        VK_ESCAPE => {
            p.queue.search(String::new());
            p.offset = p.queue.visible_current().saturating_sub(2);
            p.focus = None;
        }
        VK_RETURN if !repeat => {
            action = p.queue.visible_at(0).map(Select);
            if action.is_some() {
                p.focus = None;
            }
        }
        VK_BACK | VK_DELETE => {
            p.queue.backspace(ctrl || k == VK_DELETE);
            p.offset = 0;
        }
        VK_A if ctrl => p.queue.select_query(true),
        VK_END | VK_RIGHT => p.queue.select_query(false),
        _ => {}
    });
    if let Some(id) = action {
        perform(hwnd, id);
    } else if handled {
        repaint(hwnd);
    }
    handled
}

// Dragging onto the first or last visible row continuously reveals more
// tracks. Capture loss and releasing the mouse cancel the timer.
pub(super) fn scroll(hwnd: HWND) {
    let active = with(|app| {
        let v = &mut app.viewer;
        let Some(p) = v.audio.as_ref() else {
            return false;
        };
        let Some(Select(from)) = p.pressed else {
            return false;
        };
        if p.panel != Panel::Queue || v.mini {
            return false;
        }
        let Some(Select(to)) = p.hover else {
            return true;
        };
        if from == to {
            return true;
        }
        let rows = ui::audio::Layout::new(&v.model(), p).rows;
        if rows == 0 {
            return true;
        }
        let p = v.audio.as_mut().unwrap();
        let limit = p.queue.visible_count().saturating_sub(rows);
        let start = p.offset.min(limit);
        if start > 0 && p.queue.visible_at(start) == Some(to) {
            p.offset = start - 1;
            p.hover = p.queue.visible_at(p.offset).map(Select);
        } else if start < limit && p.queue.visible_at(start + rows - 1) == Some(to) {
            p.offset = start + 1;
            p.hover = p.queue.visible_at(start + rows).map(Select);
        } else {
            return true;
        }
        repaint(hwnd);
        true
    });
    if !active {
        // SAFETY: the queue timer carries no callback or pointers.
        unsafe {
            KillTimer(hwnd, SCROLL);
        }
    }
}
