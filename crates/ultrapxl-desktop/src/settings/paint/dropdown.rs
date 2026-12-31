//! Keep list contents owner-drawn. A single native theme owns the scrollbar
//! from idle through hover and the modal thumb-tracking loop.
use super::*;
use windows_sys::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo, SetWindowTheme};

pub(crate) fn list_theme(list: HWND, dark: bool) {
    // A post-paint overlay can't prevent the native scrollbar from drawing
    // directly during input. Let Windows draw every state, including its
    // high-contrast fallback, and keep native scrolling and accessibility.
    let theme = if high_contrast().is_some() {
        null()
    } else if dark {
        windows_sys::w!("DarkMode_Explorer")
    } else {
        windows_sys::w!("Explorer")
    };
    // SAFETY: the list is owned by the calling dialog and theme names are static.
    unsafe { SetWindowTheme(list, theme, null()) };
}

pub(super) fn size(combo: HWND, row: i32) {
    // SAFETY: the dropdown and the selected value share a native combo.
    // Leave room for the border around the closed selection.
    unsafe {
        SendMessageW(combo, CB_SETITEMHEIGHT, 0, row as isize);
        SendMessageW(
            combo,
            CB_SETITEMHEIGHT,
            usize::MAX,
            (row - 6).max(1) as isize,
        );
    }
}

fn popup(combo: HWND) -> Option<HWND> {
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the combo owns the popup and is destroyed with the dialog.
    (unsafe { GetComboBoxInfo(combo, &mut info) } != 0 && !info.hwndList.is_null())
        .then_some(info.hwndList)
}

pub(super) fn init(combo: HWND, dark: bool) {
    if let Some(list) = popup(combo) {
        round_window(list);
        list_theme(list, dark);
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
        let transitions = popup(GetDlgItem(dialog, FADE)).unwrap();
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
