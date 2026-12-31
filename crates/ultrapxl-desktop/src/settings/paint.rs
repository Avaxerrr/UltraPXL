//! Settings-specific control roles, page layout and paint messages.
use super::*;
use crate::ui::dialog::{
    Canvas, Face, HEADER, Theme, area, attach, colors, control_colors, draw_item, dropdown, frame,
    frame_button, frame_init, reading_list,
};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::*,
    UI::{Controls::DRAWITEMSTRUCT, Input::KeyboardAndMouse::GetFocus},
};

pub(super) fn init(hwnd: HWND) {
    let dark = checked(hwnd, DARK);
    frame_init(hwnd, dark);
    init_section(hwnd, None);
}
pub(super) fn init_section(hwnd: HWND, page: Option<i32>) {
    // SAFETY: controls are children of this dialog. The native drop-down
    // and selection heights scale with the dialog's own font.
    unsafe {
        let row = area(hwnd, 0, 0, 0, 14).bottom;
        if page.is_none() {
            let actions = GetDlgItem(hwnd, ACTION);
            SendMessageW(actions, LB_SETITEMHEIGHT, 0, row as isize);
        }
        let mut child = GetWindow(hwnd, GW_CHILD);
        while !child.is_null() {
            let id = GetDlgCtrlID(child);
            if page.is_some() && section(id) != page {
                child = GetWindow(child, GW_HWNDNEXT);
                continue;
            }
            let face = match id {
                GENERAL..=ABOUT => Some(&Face::Navigation),
                IDOK => Some(&Face::Primary),
                IDCANCEL => Some(&Face::Secondary),
                REPORT => Some(&Face::FrameButton),
                RESET | CLEAR_KEY | DEFAULTS | UPDATES | PROFILE | LICENSE | HELP => {
                    Some(&Face::Button)
                }
                _ if LISTS.contains(&id) => {
                    dropdown::size(child, row);
                    Some(&Face::Choice)
                }
                TYPES | ACTION | BAND..=LAST_BAND => None,
                _ if section(id).is_some() && !is_edit(id) && id < 1200 => Some(&Face::Switch),
                _ => None,
            };
            if let Some(face) = face {
                attach(child, face, Theme::Toggle(DARK as u16));
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
    }
}

pub(super) fn refresh(hwnd: HWND) {
    redraw(hwnd, null());
}

pub(super) fn page_changed(hwnd: HWND) {
    // Page buttons invalidate themselves when their checked state changes.
    // Leave the unchanged title and the rest of the navigation alone.
    let panel = area(hwnd, 118, HEADER, layout::WIDTH, 288);
    redraw(hwnd, &panel);
}

fn redraw(hwnd: HWND, dirty: *const RECT) {
    // SAFETY: the optional rectangle lives through this synchronous repaint.
    unsafe {
        let dark = checked(hwnd, DARK);
        frame_button(hwnd, CLOSE, dark);
        // Page changes and live theme changes both arrive here.
        let page = current(hwnd);
        if page == SHORTCUTS {
            reading_list(GetDlgItem(hwnd, ACTION), dark);
        }
        for &id in LISTS {
            if section(id) == Some(page) {
                dropdown::init(GetDlgItem(hwnd, id), dark);
            }
        }
        RedrawWindow(
            hwnd,
            dirty,
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
    }
}

fn edit_rect(hwnd: HWND, id: i32) -> RECT {
    // SAFETY: both corners of the live child map into the parent.
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(GetDlgItem(hwnd, id), &mut r);
        MapWindowPoints(std::ptr::null_mut(), hwnd, (&raw mut r).cast(), 2);
        let pad = area(hwnd, 0, 0, 4, 2);
        InflateRect(&mut r, pad.right, pad.bottom);
        r
    }
}
pub(super) fn redraw_edit(hwnd: HWND, id: i32) {
    // SAFETY: request repaint of the focus ring around the native edit.
    unsafe {
        InvalidateRect(hwnd, &edit_rect(hwnd, id), 1);
    }
}

pub(crate) fn dialog(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: DCs and item data supplied by Win32 are valid for this call.
    unsafe {
        match msg {
            WM_ERASEBKGND => {
                let dark = checked(hwnd, DARK);
                frame(hwnd, msg, wp, lp, "Settings", dark);
                let p = colors(dark);
                let c = Canvas::new(hwnd, wp as HDC);
                let active = current(hwnd);
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                c.inset_sheet(
                    area(hwnd, 119, HEADER, layout::WIDTH - 10, layout::BOTTOM),
                    client,
                    p,
                );
                c.section_heading(
                    PAGES[(active - GENERAL) as usize],
                    area(hwnd, 134, 30, layout::RESET_LEFT - 7, 49),
                    p,
                );
                for id in [
                    INTERVAL, V_RATE, V_SKIP, V_VOLUME, SIZE, A_RATE, A_SKIP, A_VOLUME, KEY,
                ] {
                    if section(id) == Some(active) {
                        c.field(
                            edit_rect(hwnd, id),
                            p,
                            GetFocus() == GetDlgItem(hwnd, id),
                            false,
                        );
                    }
                }
                1
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let p = colors(checked(hwnd, DARK));
                let dc = wp as HDC;
                // Read-only EDIT controls receive WM_CTLCOLORSTATIC.
                let bg = if msg == WM_CTLCOLOREDIT || matches!(GetDlgCtrlID(lp as HWND), NOTE | KEY)
                {
                    p.title
                } else {
                    p.panel
                };
                let ink = match GetDlgCtrlID(lp as HWND) {
                    NOTE if GetWindowLongPtrW(lp as HWND, GWLP_USERDATA) != 0 => p.warning,
                    NOTE => p.muted,
                    _ => p.text,
                };
                control_colors(dc, ink, bg)
            }
            WM_DRAWITEM if lp != 0 => draw_item(
                &*(lp as *const DRAWITEMSTRUCT),
                checked(hwnd, DARK),
                Some(ACTION as u32),
            ),
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                if checked(hwnd, SYSTEM) {
                    check(hwnd, DARK, crate::prefs::system_dark());
                }
                refresh(hwnd);
                0
            }
            WM_NCHITTEST => frame(hwnd, msg, wp, lp, "Settings", false),
            _ => 0,
        }
    }
}

#[test]
fn changing_the_list_theme_preserves_scroll_and_selection() {
    let mut draft = Draft {
        settings: Settings::parse("", true),
        initial: SHORTCUTS,
    };
    // SAFETY: this hidden dialog owns both list controls. All messages are
    // synchronous and the dialog is destroyed before its draft goes away.
    unsafe {
        let dialog = CreateDialogIndirectParamW(
            GetModuleHandleW(null()),
            layout::dialog(draft.initial).as_ptr().cast(),
            std::ptr::null_mut(),
            Some(callback),
            (&raw mut draft) as isize,
        );
        assert!(!dialog.is_null());
        let actions = GetDlgItem(dialog, ACTION);
        page(dialog, AUDIO);
        let transitions = dropdown::test_popup(GetDlgItem(dialog, FADE)).unwrap();
        for (section, list) in [(SHORTCUTS, actions), (AUDIO, transitions)] {
            page(dialog, section);
            let count = SendMessageW(list, LB_GETCOUNT, 0, 0);
            assert!(count > 1);
            SendMessageW(list, LB_SETCURSEL, 1, 0);
            SendMessageW(list, LB_SETTOPINDEX, 0, 0);
            for dark in [false, true] {
                SendMessageW(list, WM_VSCROLL, SB_LINEDOWN as usize, 0);
                check(dialog, DARK, dark);
                refresh(dialog);
                assert_eq!(SendMessageW(list, LB_GETTOPINDEX, 0, 0), 1);
                SendMessageW(list, WM_VSCROLL, SB_LINEUP as usize, 0);
                assert_eq!(SendMessageW(list, LB_GETTOPINDEX, 0, 0), 0);
                assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), 1);
                assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), count);
            }
        }
        DestroyWindow(dialog);
    }
}

#[test]
fn scrollbar_tracks_the_shortcut_list_without_taking_input() {
    use crate::ui::{dialog::test_bar, high_contrast};
    let mut draft = Draft {
        settings: Settings::parse("", true),
        initial: SHORTCUTS,
    };
    // SAFETY: the hidden dialog owns its list and decoration for the entire
    // test. All input is synchronous and the draft outlives the dialog.
    unsafe {
        let h = CreateDialogIndirectParamW(
            GetModuleHandleW(null()),
            layout::dialog(SHORTCUTS).as_ptr().cast(),
            std::ptr::null_mut(),
            Some(callback),
            (&raw mut draft) as isize,
        );
        assert!(!h.is_null());
        let list = GetDlgItem(h, ACTION);
        let bar = test_bar(list).0;
        if high_contrast().is_none() {
            assert!(!bar.is_null());
            assert_ne!(GetWindowLongW(list, GWL_STYLE) as u32 & WS_CLIPSIBLINGS, 0);
            assert_eq!(GetWindowLongW(bar, GWL_STYLE) as u32 & WS_TABSTOP, 0);
            assert_eq!(
                SendMessageW(bar, WM_NCHITTEST, 0, 0),
                HTTRANSPARENT as isize
            );
            for scope in [0, 1, 2, 0] {
                choose(h, SCOPE, scope);
                actions(h, &draft.settings);
                let mut bounds = RECT::default();
                GetWindowRect(bar, &mut bounds);
                let s = test_bar(list).1.unwrap();
                assert_ne!(EqualRect(&s.rcScrollBar, &bounds), 0);
                assert_ne!(GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                let last = SendMessageW(list, LB_GETCOUNT, 0, 0) - 1;
                SendMessageW(list, LB_SETCURSEL, last as usize, 0);
                assert!(test_bar(list).1.unwrap().xyThumbTop > s.xyThumbTop);
                page(h, GENERAL);
                assert_eq!(GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                page(h, SHORTCUTS);
                assert_eq!(test_bar(list).0, bar);
                assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), last);
            }
        } else {
            assert!(bar.is_null());
        }
        DestroyWindow(h);
    }
}
