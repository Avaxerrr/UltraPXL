//! Small themed native editor for audio timing and named EQ slots.
//! No player borrow spans a modal message loop.
use super::{
    Action::{self, *},
    HWND, shell, with,
};
use crate::{
    settings::{
        CLOSE,
        layout::{BUTTON, EDIT, STATIC, Template},
        paint,
    },
    ui::adjustment::Kind,
};
use std::{cell::RefCell, ptr::null};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{EM_SETLIMITTEXT, EM_SETSEL},
        Input::KeyboardAndMouse::GetFocus,
        WindowsAndMessaging::*,
    },
};

const FIELD: i32 = 201;
const NOTE: i32 = 202;
const WIDTH: u16 = 229;

struct Edit {
    action: Action,
    title: &'static str,
    dark: bool,
    initial: String,
    result: RefCell<Option<String>>,
}

fn speed(value: &str) -> Option<u16> {
    Kind::Speed.parse(value.trim())
}

impl Edit {
    fn template(&self) -> Vec<u32> {
        let mut t = Template::new(self.title, WIDTH, 106, WS_EX_COMPOSITED);
        t.item(CLOSE, BUTTON, 0, [WIDTH - 28, 5, 18, 16], "Close");
        let delete = matches!(self.action, DeletePreset(_));
        let label = match self.action {
            EditSpeed => "Playback rate (0.25× to 4.00×)",
            EditSkip => "Seek interval in seconds (1 to 999)",
            DeletePreset(_) => "Delete this saved preset?",
            _ => "Preset name (up to 24 characters)",
        };
        t.item(-1, STATIC, 0, [14, 29, 201, 11], label);
        if delete {
            t.item(
                -1,
                STATIC,
                0,
                [14, 47, 201, 12],
                &self.initial.replace('&', "&&"),
            );
        } else {
            t.item(
                FIELD,
                EDIT,
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
                [20, 47, 189, 11],
                "",
            );
            t.item(NOTE, STATIC, 0, [14, 66, 201, 12], "");
        }
        t.item(
            IDOK,
            BUTTON,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            [99, 81, 55, 17],
            if delete { "Delete" } else { "&Save" },
        );
        t.item(IDCANCEL, BUTTON, WS_TABSTOP, [160, 81, 55, 17], "Cancel");
        t.finish()
    }
    fn validate(&self, value: &str) -> Option<&'static str> {
        match self.action {
            EditSkip if Kind::Skip.parse(value).is_none() => {
                Some("Enter a whole number from 1 to 999.")
            }
            EditSpeed if speed(value).is_none() => {
                Some("Use 0.25 to 4.00 with up to two decimals.")
            }
            SavePreset(_) if value.is_empty() || value.chars().any(char::is_control) => {
                Some("Enter a preset name.")
            }
            _ => None,
        }
    }
}

pub(super) fn show(owner: HWND, action: Action) {
    let Some(edit) = with(|app| {
        let prefs = &app.viewer.audio.as_ref()?.prefs;
        let (title, initial) = match action {
            EditSkip => ("Custom seek interval", prefs.skip.to_string()),
            EditSpeed => ("Custom speed", format!("{:.2}", prefs.rate as f32 / 100.)),
            SavePreset(i) => (
                "Save equalizer preset",
                prefs
                    .presets()
                    .nth(i)?
                    .map_or_else(|| format!("Preset {}", i + 1), |p| p.0),
            ),
            DeletePreset(i) => ("Delete equalizer preset", prefs.presets().nth(i)??.0),
            _ => return None,
        };
        Some(Edit {
            action,
            title,
            dark: app.viewer.dark,
            initial,
            result: RefCell::new(None),
        })
    }) else {
        return;
    };
    let _drawing = paint::Smoothing::start();
    // SAFETY: the template and Edit outlive the synchronous call.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            edit.template().as_ptr().cast(),
            owner,
            Some(callback),
            (&raw const edit) as isize,
        )
    };
    if result == -1 {
        shell::warn(owner, "Could not open the audio editor.");
    }
    if result == IDOK as isize
        && let Some(text) = edit.result.into_inner()
    {
        with(|app| {
            if let Some(p) = &mut app.viewer.audio {
                let notice = match action {
                    EditSpeed => {
                        if let Some(rate) = speed(&text) {
                            p.act(Speed(rate));
                        }
                        return;
                    }
                    EditSkip => {
                        if let Some(seconds) = Kind::Skip.parse(&text) {
                            p.act(SkipSize(seconds));
                        }
                        return;
                    }
                    SavePreset(i) if p.prefs.save_preset(i, Some(&text)) => {
                        "Equalizer preset saved"
                    }
                    DeletePreset(i) if p.prefs.save_preset(i, None) => "Equalizer preset deleted",
                    _ => "Could not save preset",
                };
                p.notice = Some((notice, std::time::Instant::now()));
            }
        })
    }
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: Win32 supplies child controls and borrowed DCs for this dialog.
    // All string arguments are copied synchronously. The result is only
    // borrowed during assignment, never across a reentrant Windows call.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let Some(edit) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Edit).as_ref() else {
            return 0;
        };
        let p = paint::colors(edit.dark);
        match msg {
            WM_INITDIALOG => {
                paint::frame_init(hwnd, edit.dark);
                for id in [IDOK, IDCANCEL] {
                    paint::frame_button(hwnd, id, edit.dark);
                }
                if !matches!(edit.action, DeletePreset(_)) {
                    SendDlgItemMessageW(hwnd, FIELD, EM_SETLIMITTEXT, 24, 0);
                    SetDlgItemTextW(hwnd, FIELD, shell::wide(&edit.initial).as_ptr());
                    SendDlgItemMessageW(hwnd, FIELD, EM_SETSEL, 0, -1);
                }
                1
            }
            WM_COMMAND => {
                let event = (wp as u16 as i32, (wp >> 16) as u32);
                if matches!(
                    event,
                    (FIELD, EN_CHANGE | EN_SETFOCUS | EN_KILLFOCUS) | (IDOK, 0)
                ) {
                    let frame = paint::area(hwnd, 14, 43, WIDTH - 14, 62);
                    InvalidateRect(hwnd, &frame, 1);
                }
                match event {
                    (IDOK, 0) => {
                        let mut buf = [0u16; 25];
                        let n = GetDlgItemTextW(hwnd, FIELD, buf.as_mut_ptr(), buf.len() as i32);
                        let text = String::from_utf16_lossy(&buf[..n as usize]);
                        let value = text.trim();
                        if let Some(error) = edit.validate(value) {
                            SetDlgItemTextW(hwnd, NOTE, shell::wide(error).as_ptr());
                            SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, FIELD) as usize, 1);
                        } else {
                            *edit.result.borrow_mut() = Some(value.to_owned());
                            EndDialog(hwnd, IDOK as isize);
                        }
                    }
                    (IDCANCEL | CLOSE, 0) => {
                        EndDialog(hwnd, IDCANCEL as isize);
                    }
                    (FIELD, EN_CHANGE) => {
                        SetDlgItemTextW(hwnd, NOTE, shell::wide("").as_ptr());
                    }
                    _ => return 0,
                }
                1
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                let bg = p.title;
                let ink = if GetDlgCtrlID(lp as HWND) == NOTE {
                    p.warning
                } else {
                    p.text
                };
                SetTextColor(dc, paint::bgr(ink));
                SetBkColor(dc, paint::bgr(bg));
                SetDCBrushColor(dc, paint::bgr(bg));
                GetStockObject(DC_BRUSH) as isize
            }
            WM_ERASEBKGND => {
                paint::frame(hwnd, msg, wp, lp, edit.title, edit.dark);
                if !matches!(edit.action, DeletePreset(_)) {
                    paint::Canvas::new(hwnd, wp as HDC).field(
                        paint::area(hwnd, 14, 43, WIDTH - 14, 62),
                        p,
                        GetFocus() == GetDlgItem(hwnd, FIELD),
                        GetWindowTextLengthW(GetDlgItem(hwnd, NOTE)) != 0,
                    );
                }
                1
            }
            _ => paint::frame(hwnd, msg, wp, lp, edit.title, edit.dark),
        }
    }
}

#[test]
fn audio_speed_allows_decimal_comma_and_hundredths() {
    assert_eq!(speed(" 1,37 "), Some(137));
    assert_eq!(speed(".25"), Some(25));
    assert_eq!(speed("4"), Some(400));
    for s in ["4.01", ".24", "1.111", "1,2.3", "NaN"] {
        assert_eq!(speed(s), None);
    }
}

#[test]
fn hidden_audio_editors_initialize_and_reject_invalid_values() {
    use std::ptr::null_mut;
    for (action, initial, invalid) in [
        (EditSpeed, "1.37", "4.01"),
        (EditSkip, "17", "2.3"),
        (SavePreset(0), "Vocal boost", "   "),
    ] {
        let edit = Edit {
            action,
            title: "Audio editor",
            dark: true,
            initial: initial.into(),
            result: RefCell::new(None),
        };
        assert!(edit.validate(initial).is_none());
        // SAFETY: Exercise the production template without showing a window.
        // Destroy the dialog before the stack state goes out of scope.
        unsafe {
            let hwnd = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                edit.template().as_ptr().cast(),
                null_mut(),
                Some(callback),
                (&raw const edit) as isize,
            );
            assert!(!hwnd.is_null());
            assert_eq!(IsWindowVisible(hwnd), 0);
            let field = GetDlgItem(hwnd, FIELD);
            assert_eq!(GetNextDlgTabItem(hwnd, field, 0), GetDlgItem(hwnd, IDOK));
            let mut buf = [0; 25];
            let n = GetDlgItemTextW(hwnd, FIELD, buf.as_mut_ptr(), 25);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), initial);
            SetDlgItemTextW(hwnd, FIELD, shell::wide(invalid).as_ptr());
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            assert!(edit.result.borrow().is_none());
            assert!(GetWindowTextLengthW(GetDlgItem(hwnd, NOTE)) > 0);
            SetDlgItemTextW(hwnd, FIELD, shell::wide(initial).as_ptr());
            assert_eq!(GetWindowTextLengthW(GetDlgItem(hwnd, NOTE)), 0);
            DestroyWindow(hwnd);
        }
    }
}
