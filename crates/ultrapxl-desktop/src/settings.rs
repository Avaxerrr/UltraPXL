//! Modal settings editor. All changes stay in a temporary copy until Save.
pub(crate) mod layout;
pub(crate) mod paint;
use crate::{
    commands::shortcuts::{ACTIONS, Chord, Shortcuts, key_label, keys},
    prefs::{BrowseSpeed, SLIDE_RANGE, Settings, SortBy},
    shell::{warn, wide},
};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::EM_SETLIMITTEXT, WindowsAndMessaging::*},
};

const DARK: i32 = 101;
const TOP: i32 = 102;
const GRID: i32 = 103;
const STRIP: i32 = 104;
const WHEEL: i32 = 105;
const SORT: i32 = 106;
const DESC: i32 = 107;
const SPEED: i32 = 108;
const INTERVAL: i32 = 109;
const ACTION: i32 = 110;
const KEY: i32 = 111;
const CTRL: i32 = 112;
const SHIFT: i32 = 113;
const NOTE: i32 = 114;
const RESET: i32 = 115;
const RAW_PREVIEW: i32 = 116;
const KEEP: i32 = 117;
const LOOP: i32 = 118;
const ZOOM: i32 = 119;
const SYSTEM: i32 = 120;
const MEMORY: i32 = 121;
pub(crate) const CLOSE: i32 = 122;

pub fn show(owner: HWND, mut edit: Settings) -> Option<Settings> {
    let _drawing = paint::Smoothing::start();
    let template = layout::dialog();
    // SAFETY: the DWORD-aligned template and the editable copy outlive this
    // synchronous native dialog. Only this thread uses the pointer.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template.as_ptr().cast(),
            owner,
            Some(callback),
            (&raw mut edit) as isize,
        )
    };
    if result == -1 {
        warn(owner, "Couldn't open the settings window.");
    }
    (result == IDOK as isize).then_some(edit)
}

fn check(hwnd: HWND, id: i32, value: bool) {
    // SAFETY: synchronous checkbox message with no pointer arguments.
    unsafe {
        SendDlgItemMessageW(hwnd, id, BM_SETCHECK, usize::from(value), 0);
    }
}
fn checked(hwnd: HWND, id: i32) -> bool {
    // SAFETY: queries a checkbox in this dialog on the UI thread.
    unsafe { SendDlgItemMessageW(hwnd, id, BM_GETCHECK, 0, 0) == 1 }
}
fn choose(hwnd: HWND, id: i32, index: usize) {
    // SAFETY: native combo box validates the index.
    unsafe {
        SendDlgItemMessageW(hwnd, id, CB_SETCURSEL, index, 0);
    }
}
fn index(hwnd: HWND, id: i32) -> usize {
    // SAFETY: query only. A missing selection wraps to usize::MAX, which
    // is rejected by get() before any indexing.
    unsafe { SendDlgItemMessageW(hwnd, id, CB_GETCURSEL, 0, 0) as usize }
}
fn add(hwnd: HWND, id: i32, text: &str) {
    // SAFETY: the combo box copies the terminated text during the call.
    unsafe {
        SendDlgItemMessageW(hwnd, id, CB_ADDSTRING, 0, wide(text).as_ptr() as isize);
    }
}

fn load(hwnd: HWND, s: Settings) {
    check(hwnd, DARK, s.dark);
    check(hwnd, TOP, s.topmost);
    check(hwnd, GRID, s.checkerboard);
    check(hwnd, STRIP, s.thumbnails);
    check(hwnd, MEMORY, s.show_memory);
    check(hwnd, WHEEL, s.wheel);
    check(hwnd, RAW_PREVIEW, s.raw_preview);
    check(hwnd, DESC, s.descending);
    check(hwnd, KEEP, s.keep_zoom);
    check(hwnd, LOOP, s.loop_slides);
    check(hwnd, SYSTEM, s.follow_theme);
    for (i, value) in [10, 20, 40].into_iter().enumerate() {
        add(hwnd, ZOOM, &format!("{value}%"));
        if value == s.zoom_percent {
            choose(hwnd, ZOOM, i);
        }
    }
    for (i, mode) in SortBy::ALL.into_iter().enumerate() {
        add(hwnd, SORT, mode.label());
        if mode == s.sort {
            choose(hwnd, SORT, i);
        }
    }
    for (i, (speed, name)) in BrowseSpeed::ALL
        .into_iter()
        .zip(["Fast", "Medium", "Slow"])
        .enumerate()
    {
        add(
            hwnd,
            SPEED,
            &format!("{name} ({} ms)", speed.interval().as_millis()),
        );
        if speed == s.speed {
            choose(hwnd, SPEED, i);
        }
    }
    // SAFETY: numeric input, no pointers cross the message boundary.
    unsafe {
        SendDlgItemMessageW(hwnd, INTERVAL, EM_SETLIMITTEXT, 6, 0);
        SetDlgItemInt(hwnd, INTERVAL, s.slide_ms, 0);
    }
    for action in ACTIONS {
        add(hwnd, ACTION, action.name);
    }
    for code in keys() {
        add(hwnd, KEY, &key_label(code));
    }
    choose(hwnd, ACTION, 0);
    show_chord(hwnd, s.shortcuts);
    status(hwnd, s.shortcuts);
}

fn show_chord(hwnd: HWND, shortcuts: Shortcuts) {
    if let Some(c) = shortcuts.0.get(index(hwnd, ACTION)) {
        choose(hwnd, KEY, keys().position(|k| k == c.key).unwrap_or(0));
        check(hwnd, CTRL, c.ctrl);
        check(hwnd, SHIFT, c.shift);
    }
}

fn update_chord(hwnd: HWND, shortcuts: &mut Shortcuts) {
    let Some(slot) = shortcuts.0.get_mut(index(hwnd, ACTION)) else {
        return;
    };
    let key = keys().nth(index(hwnd, KEY)).unwrap_or(0);
    *slot = Chord {
        key,
        ctrl: key != 0 && checked(hwnd, CTRL),
        shift: key != 0 && checked(hwnd, SHIFT),
    };
    if key == 0 {
        check(hwnd, CTRL, false);
        check(hwnd, SHIFT, false);
    }
}

fn status(hwnd: HWND, shortcuts: Shortcuts) {
    note(hwnd, shortcuts.conflict().as_deref());
}

fn note(hwnd: HWND, error: Option<&str>) {
    let text = error.unwrap_or("Choose None to clear a shortcut. Save applies all changes.");
    // SAFETY: the static label stores only a flag for its warning color.
    // SetDlgItemTextW copies the UTF-16 text synchronously.
    unsafe {
        SetWindowLongPtrW(
            GetDlgItem(hwnd, NOTE),
            GWLP_USERDATA,
            error.is_some() as isize,
        );
        SetDlgItemTextW(hwnd, NOTE, wide(text).as_ptr());
    }
}

fn collect(hwnd: HWND, s: Settings) -> Result<Settings, (i32, String)> {
    if let Some(conflict) = s.shortcuts.conflict() {
        return Err((KEY, conflict));
    }
    let mut text = [0; 16];
    // SAFETY: the buffer has space for the edit's six digits and terminator.
    let len = unsafe { GetDlgItemTextW(hwnd, INTERVAL, text.as_mut_ptr(), text.len() as i32) };
    let slide_ms = String::from_utf16_lossy(&text[..len as usize])
        .parse::<u32>()
        .ok()
        .filter(|n| SLIDE_RANGE.contains(n))
        .ok_or_else(|| {
            (
                INTERVAL,
                "Enter a slideshow interval between 250 and 600000 milliseconds.".into(),
            )
        })?;
    Ok(Settings {
        dark: if checked(hwnd, SYSTEM) {
            crate::prefs::system_dark()
        } else {
            checked(hwnd, DARK)
        },
        follow_theme: checked(hwnd, SYSTEM),
        keep_zoom: checked(hwnd, KEEP),
        loop_slides: checked(hwnd, LOOP),
        zoom_percent: [10, 20, 40].get(index(hwnd, ZOOM)).copied().unwrap_or(20),
        topmost: checked(hwnd, TOP),
        checkerboard: checked(hwnd, GRID),
        thumbnails: checked(hwnd, STRIP),
        show_memory: checked(hwnd, MEMORY),
        wheel: checked(hwnd, WHEEL),
        raw_preview: checked(hwnd, RAW_PREVIEW),
        descending: checked(hwnd, DESC),
        sort: *SortBy::ALL
            .get(index(hwnd, SORT))
            .ok_or_else(|| (SORT, "Choose a sorting mode.".into()))?,
        speed: *BrowseSpeed::ALL
            .get(index(hwnd, SPEED))
            .ok_or_else(|| (SPEED, "Choose a browsing speed.".into()))?,
        slide_ms,
        ..s
    })
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: WM_INITDIALOG supplies the pointer from show(). Only copy the
    // value across Win32 calls, so reentrant notifications cannot alias &mut.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            load(hwnd, *(lp as *const Settings));
            paint::init(hwnd);
            return 1;
        }
        if msg != WM_COMMAND {
            return paint::dialog(hwnd, msg, wp, lp);
        }
        let edit = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Settings;
        if edit.is_null() {
            return 0;
        }
        let mut s = *edit;
        let id = wp as u16 as i32;
        match (id, (wp >> 16) as u32) {
            (IDOK, 0) => match collect(hwnd, s) {
                Ok(new) => {
                    *edit = new;
                    EndDialog(hwnd, IDOK as isize);
                }
                Err((field, error)) => {
                    note(hwnd, Some(&error));
                    SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, field) as usize, 1);
                }
            },
            (IDCANCEL | CLOSE, 0) => {
                EndDialog(hwnd, IDCANCEL as isize);
            }
            (DARK, 0) => {
                check(hwnd, SYSTEM, false);
                paint::refresh(hwnd);
            }
            (SYSTEM, 0) => {
                // Leaving system mode keeps the current palette. The switch
                // repaints itself even when the rest of the dialog stays put.
                if checked(hwnd, SYSTEM) {
                    let dark = crate::prefs::system_dark();
                    if checked(hwnd, DARK) != dark {
                        check(hwnd, DARK, dark);
                        paint::refresh(hwnd);
                    }
                }
            }
            (INTERVAL, EN_SETFOCUS | EN_KILLFOCUS) => paint::redraw_interval(hwnd),
            (INTERVAL, EN_CHANGE) => status(hwnd, s.shortcuts),
            (SORT | SPEED | ZOOM | ACTION | KEY, CBN_CLOSEUP) => {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
            }
            (ACTION, CBN_SELCHANGE) => show_chord(hwnd, s.shortcuts),
            (KEY, CBN_SELCHANGE) | (CTRL | SHIFT, 0) => {
                update_chord(hwnd, &mut s.shortcuts);
                *edit = s;
                status(hwnd, s.shortcuts);
            }
            (RESET, 0) => {
                s.shortcuts = Shortcuts::default();
                *edit = s;
                show_chord(hwnd, s.shortcuts);
                status(hwnd, s.shortcuts);
            }
            _ => return 0,
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows Settings briefly to read pixels between native messages"]
    fn switches_defer_native_drawing_until_custom_paint() {
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
        let _drawing = paint::Smoothing::start();
        let template = layout::dialog();
        let mut edit = Settings::parse("", crate::prefs::system_dark());
        edit.follow_theme = false;
        // SAFETY: the test owns this modeless dialog and all messages are
        // synchronous. Read the live surface before the next WM_PAINT.
        unsafe {
            let hwnd = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                template.as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw mut edit) as isize,
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            paint::refresh(hwnd);
            let switch = GetDlgItem(hwnd, SYSTEM);
            let sample = || {
                let mut r = RECT::default();
                GetClientRect(switch, &mut r);
                let dc = GetWindowDC(switch);
                let pixel = GetPixel(dc, 3, r.bottom / 2);
                ReleaseDC(switch, dc);
                pixel
            };
            let before = sample();
            assert_ne!(before, u32::MAX);
            SendMessageW(switch, WM_LBUTTONDOWN, 1, 0x000a000a);
            assert_eq!(sample(), before, "pressed checkbox painted over the switch");
            SendMessageW(switch, WM_LBUTTONUP, 0, 0x000a000a);
            assert!(checked(hwnd, SYSTEM));
            assert_eq!(sample(), before, "checkmark painted before WM_PAINT");
            assert_ne!(IsWindowVisible(switch), 0);
            assert_eq!(
                GetUpdateRect(GetDlgItem(hwnd, KEY), std::ptr::null_mut(), 0),
                0
            );
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn hidden_dialog_round_trips_controls_and_rejects_invalid_input() {
        let template = layout::dialog();
        let mut edit = Settings::parse("", true);
        // SAFETY: create the same template as the modal editor without
        // showing it, then destroy it before the stack copy goes away.
        unsafe {
            let hwnd = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                template.as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw mut edit) as isize,
            );
            assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
            assert_eq!(IsWindowVisible(hwnd), 0);
            let dialog_font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
            for control in [DARK, SORT, INTERVAL, IDOK] {
                assert_eq!(
                    SendDlgItemMessageW(hwnd, control, WM_GETFONT, 0, 0),
                    dialog_font
                );
            }
            let tab_order = [
                DARK,
                TOP,
                GRID,
                STRIP,
                WHEEL,
                RAW_PREVIEW,
                SYSTEM,
                KEEP,
                SORT,
                DESC,
                SPEED,
                INTERVAL,
                ZOOM,
                LOOP,
                ACTION,
                KEY,
                CTRL,
                SHIFT,
                RESET,
                MEMORY,
                IDOK,
                IDCANCEL,
                DARK,
            ];
            for pair in tab_order.windows(2) {
                let start = GetDlgItem(hwnd, pair[0]);
                let end = GetDlgItem(hwnd, pair[1]);
                assert!(!start.is_null() && !end.is_null());
                assert_eq!(GetNextDlgTabItem(hwnd, start, 0), end);
                assert_eq!(GetNextDlgTabItem(hwnd, end, 1), start);
            }
            assert!(checked(hwnd, DARK));
            let mut origin = windows_sys::Win32::Foundation::POINT { x: 10, y: 10 };
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut origin);
            let hit = SendMessageW(
                hwnd,
                WM_NCHITTEST,
                0,
                ((origin.y as isize) << 16) | origin.x as u16 as isize,
            );
            assert_eq!(hit, HTCAPTION as isize);
            assert!(!GetDlgItem(hwnd, CLOSE).is_null());
            check(hwnd, DARK, false);
            SendMessageW(hwnd, WM_COMMAND, DARK as usize, 0);
            assert!(!checked(hwnd, SYSTEM));
            assert!(!collect(hwnd, edit).unwrap().dark);
            assert!(edit.dark); // A preview never applies settings before Save.
            assert_ne!(
                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_COMPOSITED,
                0
            );
            let system = crate::prefs::system_dark();
            check(hwnd, DARK, !system);
            for follow in [true, false] {
                check(hwnd, SYSTEM, follow);
                SendMessageW(hwnd, WM_COMMAND, SYSTEM as usize, 0);
                assert_eq!(checked(hwnd, DARK), system);
                let pending = collect(hwnd, edit).unwrap();
                assert_eq!(pending.follow_theme, follow);
                assert_eq!(pending.dark, system);
            }
            check(hwnd, DARK, true);
            SendMessageW(hwnd, WM_COMMAND, DARK as usize, 0);
            assert_eq!(index(hwnd, SPEED), 0);
            check(hwnd, GRID, true);
            check(hwnd, STRIP, true);
            check(hwnd, MEMORY, true);
            assert!(checked(hwnd, RAW_PREVIEW));
            check(hwnd, RAW_PREVIEW, false);
            check(hwnd, DESC, true);
            choose(hwnd, SORT, 3);
            choose(hwnd, SPEED, 2);
            choose(hwnd, ZOOM, 2);
            check(hwnd, KEEP, true);
            check(hwnd, LOOP, true);
            SetDlgItemInt(hwnd, INTERVAL, 2, 0);
            assert!(matches!(collect(hwnd, edit), Err((INTERVAL, _))));
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            let invalid = || GetWindowLongPtrW(GetDlgItem(hwnd, NOTE), GWLP_USERDATA) != 0;
            assert!(invalid());
            SetDlgItemInt(hwnd, INTERVAL, 750, 0);
            assert!(!invalid());
            let select = |key| {
                choose(hwnd, KEY, keys().position(|k| k == key).unwrap());
                SendMessageW(
                    hwnd,
                    WM_COMMAND,
                    KEY as usize | ((CBN_SELCHANGE as usize) << 16),
                    0,
                );
            };
            select(b'C' as u16); // Ctrl+C already copies.
            assert!(matches!(collect(hwnd, edit), Err((KEY, _))));
            assert!(invalid());
            select(b'Z' as u16);
            assert!(!invalid());
            let s = collect(hwnd, edit).unwrap();
            assert_eq!(s.slide_ms, 750);
            assert_eq!(s.zoom_percent, 40);
            assert!(s.keep_zoom && s.loop_slides);
            assert_eq!(s.speed, BrowseSpeed::Slow);
            assert_eq!(s.sort, SortBy::Type);
            assert!(s.show_memory);
            assert!(s.descending && s.thumbnails && s.checkerboard && !s.raw_preview);
            assert_ne!(s.shortcuts, Shortcuts::default());
            SendMessageW(hwnd, WM_COMMAND, RESET as usize, 0);
            assert_eq!(edit.shortcuts, Shortcuts::default());
            DestroyWindow(hwnd);
        }
    }
}
