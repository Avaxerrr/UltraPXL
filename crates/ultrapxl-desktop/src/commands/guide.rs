//! Scrollable F1 reference. Keep the text in native list items so keyboard
//! navigation and accessibility tools can read the current bindings.
use super::{Settings, shortcuts};
use crate::{
    settings::{
        CLOSE,
        layout::{BUTTON, HEADER, Template},
        paint::{self, Canvas, bgr},
    },
    shell::wide,
    ui::Palette,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_SELECTED},
        WindowsAndMessaging::*,
    },
};

const TITLE: &str = "Keyboard shortcuts";
const LIST: i32 = 100;
const LISTBOX: u16 = 0x83;

struct Guide {
    dark: bool,
    colors: Palette,
    rows: Vec<Vec<u16>>,
}

impl Guide {
    fn new(text: &str, dark: bool) -> Self {
        Self {
            dark,
            colors: paint::colors(dark),
            rows: text.lines().filter(|s| !s.is_empty()).map(wide).collect(),
        }
    }
}

fn template() -> Vec<u32> {
    let mut dialog = Template::new(TITLE, 330, 248, 0);
    dialog.item(CLOSE, BUTTON, 0, [302, 5, 18, 16], "Close");
    dialog.item(
        LIST,
        LISTBOX,
        WS_TABSTOP
            | WS_VSCROLL
            | (LBS_OWNERDRAWFIXED | LBS_NOINTEGRALHEIGHT | LBS_HASSTRINGS) as u32,
        [10, HEADER + 4, 310, 208],
        "",
    );
    dialog.finish()
}

pub fn show_help(hwnd: HWND, bindings: &Settings, dark: bool) {
    let _drawing = paint::Smoothing::start();
    let text = shortcuts::help(bindings);
    let guide = Guide::new(&text, dark);
    // SAFETY: the template and immutable guide outlive the modal dialog.
    unsafe {
        if DialogBoxIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            template().as_ptr().cast(),
            hwnd,
            Some(callback),
            (&raw const guide) as isize,
        ) == -1
        {
            MessageBoxW(hwnd, wide(text).as_ptr(), wide(TITLE).as_ptr(), MB_OK);
        }
    }
}

fn draw_row(item: &DRAWITEMSTRUCT, row: &[u16], colors: Palette) {
    let dc = item.hDC;
    let mut rect = item.rcItem;
    let selected = item.itemState & ODS_SELECTED != 0;
    let mut parts = row.splitn(2, |&c| c == 9);
    let name = parts.next().unwrap_or_default();
    let hint = parts.next();
    let (bg, fg, detail) = if selected {
        (colors.accent, colors.on_accent, colors.on_accent)
    } else if hint.is_some() {
        (colors.panel, colors.text, colors.muted)
    } else {
        (colors.title, colors.accent, colors.accent)
    };
    let canvas = Canvas::new(item.hwndItem, dc);
    canvas.row(
        rect,
        if selected { colors.panel } else { bg },
        selected.then_some(bg),
    );
    let pad = (rect.bottom - rect.top) / 2;
    rect.left += pad;
    rect.right -= pad;
    canvas.text(name, rect, fg, DT_NOPREFIX);
    if let Some(keys) = hint {
        canvas.text(keys, rect, detail, DT_NOPREFIX | DT_RIGHT);
    }
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: the dialog's user data refers only to the immutable guide in show_help.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let Some(guide) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Guide).as_ref() else {
            return 0;
        };
        match msg {
            WM_INITDIALOG => {
                paint::frame_init(hwnd, guide.dark);
                if guide.dark && crate::ui::high_contrast().is_none() {
                    windows_sys::Win32::UI::Controls::SetWindowTheme(
                        GetDlgItem(hwnd, LIST),
                        windows_sys::w!("DarkMode_Explorer"),
                        std::ptr::null(),
                    );
                }
                let mut row = RECT {
                    bottom: 16,
                    ..Default::default()
                };
                MapDialogRect(hwnd, &mut row);
                SendDlgItemMessageW(hwnd, LIST, LB_SETITEMHEIGHT, 0, row.bottom as isize);
                for text in &guide.rows {
                    SendDlgItemMessageW(hwnd, LIST, LB_ADDSTRING, 0, text.as_ptr() as isize);
                }
                SendDlgItemMessageW(hwnd, LIST, LB_SETCURSEL, 0, 0);
                1
            }
            WM_CTLCOLORLISTBOX => {
                SetDCBrushColor(wp as HDC, bgr(guide.colors.panel));
                GetStockObject(DC_BRUSH) as isize
            }
            WM_DRAWITEM if wp == LIST as usize && lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                if let Some(row) = guide.rows.get(item.itemID as usize) {
                    draw_row(item, &row[..row.len() - 1], guide.colors);
                }
                1
            }
            WM_COMMAND if matches!(wp as u16 as i32, IDOK | IDCANCEL | CLOSE) => {
                EndDialog(hwnd, IDOK as isize);
                1
            }
            _ => paint::frame(hwnd, msg, wp, lp, TITLE, guide.dark),
        }
    }
}

#[test]
fn shortcut_dialog_exposes_all_bindings_to_keyboard_navigation() {
    let guide = Guide::new(&shortcuts::help(&Settings::parse("", true)), true);
    // SAFETY: this unshown dialog is destroyed before the guide goes out of scope.
    unsafe {
        let hwnd = CreateDialogIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            template().as_ptr().cast(),
            std::ptr::null_mut(),
            Some(callback),
            (&raw const guide) as isize,
        );
        assert!(!hwnd.is_null());
        let list = GetDlgItem(hwnd, LIST);
        let count = SendMessageW(list, LB_GETCOUNT, 0, 0);
        assert_eq!(count as usize, guide.rows.len());
        assert!(count as usize > shortcuts::ACTIONS.len());
        assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), 0);
        let end = count as usize - 1;
        SendMessageW(list, LB_SETCURSEL, end, 0);
        assert!(SendMessageW(list, LB_GETTOPINDEX, 0, 0) > 0);
        DestroyWindow(hwnd);
    }
}
