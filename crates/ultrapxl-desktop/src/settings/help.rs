//! Read-only Settings help. Rich Edit owns wrapping, selection, copying and scrolling.
use super::*;
use crate::ui::dialog::{self as paint, BUTTON, Canvas, HEADER, Template, bgr};
use windows::Win32::{Foundation::COLORREF, UI::Controls::RichEdit as rich};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, POINT, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::Controls::EM_SETSEL,
};

const TEXT: i32 = 500;
const WIDTH: u16 = 350;
const HEIGHT: u16 = 258;

struct Document<'a> {
    title: &'a str,
    dark: bool,
    text: String,
    headings: Vec<rich::CHARRANGE>,
}

impl<'a> Document<'a> {
    fn new(title: &'a str, dark: bool) -> Self {
        Self {
            title,
            dark,
            text: String::new(),
            headings: Vec::new(),
        }
    }

    fn section(&mut self, heading: &str, body: &str) {
        // Rich Edit counts one CR per line break and uses UTF-16 offsets.
        if !self.text.is_empty() {
            self.text.push_str("\r\r");
        }
        if !heading.is_empty() {
            let start = self.text.encode_utf16().count() as i32;
            self.headings.push(rich::CHARRANGE {
                cpMin: start,
                cpMax: start + heading.encode_utf16().count() as i32,
            });
            self.text.push_str(heading);
            self.text.push('\r');
        }
        self.text
            .push_str(&body.replace("\r\n", "\n").replace('\n', "\r"));
    }

    fn page(title: &'a str, page: i32, dark: bool) -> Self {
        let mut doc = Self::new(title, dark);
        for paragraph in guidance(page).split("\n\n") {
            let (heading, body) = paragraph.split_once('\n').unwrap_or(("", paragraph));
            doc.section(heading, body);
        }
        doc
    }

    fn licenses(dark: bool) -> Self {
        let mut doc = Self::new("UltraPXL licenses", dark);
        // Keep the license paragraphs, letting the control wrap them to the display.
        let license = include_str!("../../../../LICENSE").replace("\r\n", "\n");
        let mut paragraphs = license.trim_end().split("\n\n");
        let heading = paragraphs.next().unwrap_or_default();
        let body = paragraphs
            .map(|p| p.replace('\n', " "))
            .collect::<Vec<_>>()
            .join("\n\n");
        doc.section(heading, &body);
        doc.section(
            "Optional runtimes",
            "See the video folder for mpv notices and the raw folder for LibRaw notices. Packaged dependency notices are in THIRD-PARTY.txt.",
        );
        doc
    }

    fn template(&self) -> Vec<u32> {
        let mut dialog = Template::new(self.title, WIDTH, HEIGHT, 0);
        dialog.control(
            TEXT,
            &wide("RICHEDIT50W"),
            WS_CLIPSIBLINGS
                | WS_TABSTOP
                | WS_VSCROLL
                | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
            [20, HEADER + 9, WIDTH - 36, HEIGHT - HEADER - 28],
            "",
        );
        dialog.item(CLOSE, BUTTON, WS_TABSTOP, [WIDTH - 28, 5, 18, 16], "Close");
        dialog.finish()
    }

    fn style(&self, edit: HWND) {
        let palette = paint::colors(self.dark);
        let mut selection = rich::CHARRANGE::default();
        let mut scroll = POINT::default();
        let mut format = rich::CHARFORMATW {
            cbSize: size_of::<rich::CHARFORMATW>() as u32,
            dwMask: rich::CFM_COLOR | rich::CFM_BOLD | rich::CFM_SIZE,
            crTextColor: COLORREF(bgr(palette.text)),
            yHeight: 200, // 10 pt in twips
            ..Default::default()
        };
        // SAFETY: all buffers live through their synchronous messages. Do not
        // move the reader's selection or scroll position on a color change.
        unsafe {
            SendMessageW(edit, rich::EM_EXGETSEL, 0, (&raw mut selection) as isize);
            SendMessageW(edit, rich::EM_GETSCROLLPOS, 0, (&raw mut scroll) as isize);
            SendMessageW(edit, WM_SETREDRAW, 0, 0);
            SendMessageW(edit, rich::EM_SETBKGNDCOLOR, 0, bgr(palette.panel) as isize);
            SendMessageW(
                edit,
                rich::EM_SETCHARFORMAT,
                rich::SCF_ALL as usize,
                (&raw const format) as isize,
            );
            format.crTextColor = COLORREF(bgr(palette.accent));
            format.dwEffects = rich::CFE_BOLD;
            format.yHeight = 220;
            for heading in &self.headings {
                SendMessageW(
                    edit,
                    EM_SETSEL,
                    heading.cpMin as usize,
                    heading.cpMax as isize,
                );
                SendMessageW(
                    edit,
                    rich::EM_SETCHARFORMAT,
                    rich::SCF_SELECTION as usize,
                    (&raw const format) as isize,
                );
            }
            SendMessageW(edit, rich::EM_EXSETSEL, 0, (&raw const selection) as isize);
            SendMessageW(edit, rich::EM_SETSCROLLPOS, 0, (&raw const scroll) as isize);
            SendMessageW(edit, WM_SETREDRAW, 1, 0);
            paint::reading_list(edit, self.dark);
        }
    }
}

pub(super) fn show(owner: HWND, page: i32) {
    let title = format!("UltraPXL · {} help", PAGES[(page - GENERAL) as usize]);
    display(owner, Document::page(&title, page, checked(owner, DARK)));
}

pub(super) fn licenses(owner: HWND) {
    display(owner, Document::licenses(checked(owner, DARK)));
}

fn display(owner: HWND, doc: Document<'_>) {
    // SAFETY: load only the system control, keeping its module and the borrowed
    // document alive until the modal dialog and all its children are destroyed.
    unsafe {
        let module = LoadLibraryExW(
            windows_sys::w!("msftedit.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if !module.is_null() {
            let result = DialogBoxIndirectParamW(
                GetModuleHandleW(null()),
                doc.template().as_ptr().cast(),
                owner,
                Some(callback),
                (&raw const doc) as isize,
            );
            FreeLibrary(module);
            if result != -1 {
                return;
            }
        }
        MessageBoxW(
            owner,
            wide(doc.text.replace('\r', "\r\n")).as_ptr(),
            wide(doc.title).as_ptr(),
            MB_OK,
        );
    }
}

// A reader shouldn't select the entire document when it gains dialog focus.
unsafe extern "system" fn reader(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    // SAFETY: forward the original message along the control's subclass chain.
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    if msg == WM_GETDLGCODE {
        result & !(DLGC_HASSETSEL as isize)
    } else {
        result
    }
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: display keeps the immutable document live for every dialog message.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let Some(doc) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Document).as_ref() else {
            return 0;
        };
        match msg {
            WM_INITDIALOG => {
                paint::frame_init(hwnd, doc.dark);
                let edit = GetDlgItem(hwnd, TEXT);
                SetWindowSubclass(edit, Some(reader), 0, 0);
                if SetWindowTextW(edit, wide(&doc.text).as_ptr()) == 0 {
                    EndDialog(hwnd, -1);
                    return 1;
                }
                doc.style(edit);
                1
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                doc.style(GetDlgItem(hwnd, TEXT));
                RedrawWindow(
                    hwnd,
                    null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
                );
                1
            }
            WM_ERASEBKGND => {
                paint::frame(hwnd, msg, wp, lp, doc.title, doc.dark);
                let mut bounds = RECT::default();
                GetClientRect(hwnd, &mut bounds);
                Canvas::new(hwnd, wp as HDC).inset_sheet(
                    paint::area(hwnd, 10, HEADER, WIDTH - 10, HEIGHT - 10),
                    bounds,
                    paint::colors(doc.dark),
                );
                1
            }
            WM_HELP => 1,
            WM_COMMAND if matches!(wp as u16 as i32, IDOK | IDCANCEL | CLOSE) => {
                EndDialog(hwnd, IDOK as isize);
                1
            }
            _ => paint::frame(hwnd, msg, wp, lp, doc.title, doc.dark),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Controls::{EM_GETFIRSTVISIBLELINE, EM_GETSEL, EM_LINESCROLL};

    #[test]
    fn help_preserves_all_sections_and_license_wording() {
        for page in GENERAL..=ABOUT {
            let doc = Document::page("Help", page, true);
            assert_eq!(doc.text.replace('\r', "\n"), guidance(page));
            let utf16 = wide(&doc.text);
            let headings: Vec<_> = doc
                .headings
                .iter()
                .map(|r| String::from_utf16(&utf16[r.cpMin as usize..r.cpMax as usize]).unwrap())
                .collect();
            assert_eq!(
                headings,
                guidance(page)
                    .split("\n\n")
                    .filter_map(|s| s.split_once('\n').map(|(h, _)| h))
                    .collect::<Vec<_>>()
            );
        }
        let licenses = Document::licenses(false);
        let (text, _) = licenses.text.split_once("\r\rOptional runtimes").unwrap();
        assert!(
            text.split_whitespace()
                .eq(include_str!("../../../../LICENSE").split_whitespace())
        );
    }

    #[test]
    fn reader_keeps_native_selection_and_scroll_on_color_change() {
        let doc = Document::licenses(true);
        // SAFETY: the hidden dialog and edit are destroyed before the backing
        // document goes out of scope or the Rich Edit module is released.
        unsafe {
            let module = LoadLibraryExW(
                windows_sys::w!("msftedit.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            assert!(!module.is_null());
            let h = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                doc.template().as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw const doc) as isize,
            );
            assert!(!h.is_null());
            let edit = GetDlgItem(h, TEXT);
            assert_eq!(GetNextDlgTabItem(h, edit, 0), GetDlgItem(h, CLOSE));
            assert_ne!(GetWindowLongW(edit, GWL_STYLE) & ES_READONLY, 0);
            assert_eq!(
                SendMessageW(edit, WM_GETDLGCODE, 0, 0) & DLGC_HASSETSEL as isize,
                0
            );
            assert_eq!(SendMessageW(edit, EM_GETSEL, 0, 0), 0);
            SendMessageW(edit, EM_SETSEL, 5, 10);
            SendMessageW(edit, EM_LINESCROLL, 0, 4);
            let line = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            assert!(line > 0);
            SendMessageW(h, WM_SYSCOLORCHANGE, 0, 0);
            assert_eq!(SendMessageW(edit, EM_GETSEL, 0, 0), 5 | (10 << 16));
            assert_eq!(SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0), line);
            DestroyWindow(h);
            FreeLibrary(module);
        }
    }
}
