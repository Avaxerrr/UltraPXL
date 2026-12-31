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

pub(crate) fn size(combo: HWND, row: i32) {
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

#[cfg(test)]
pub(crate) fn test_popup(combo: HWND) -> Option<HWND> {
    popup(combo)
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

pub(crate) fn init(combo: HWND, dark: bool) {
    if let Some(list) = popup(combo) {
        round_window(list);
        list_theme(list, dark);
    }
}
