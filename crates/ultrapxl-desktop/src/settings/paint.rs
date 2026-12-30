//! Draw the surface of the dialog and its controls. Native Win32 controls
//! still own focus, accessibility, keyboard navigation and selection.
mod controls;
mod dropdown;
mod shapes;
use super::*;
use crate::ui::{Palette, high_contrast};
use controls::control;
pub(crate) use dropdown::list_theme;
pub(crate) use shapes::{Mark, Smoothing};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_SELECTED, ODT_COMBOBOX, ODT_LISTBOX},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::*,
        Shell::SetWindowSubclass,
    },
};

pub(crate) fn colors(dark: bool) -> Palette {
    high_contrast().map_or_else(|| Palette::new(dark), |contrast| contrast.0)
}

pub(crate) fn bgr(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

pub(crate) fn area(hwnd: HWND, left: u16, top: u16, right: u16, bottom: u16) -> RECT {
    let mut r = RECT {
        left: left.into(),
        top: top.into(),
        right: right.into(),
        bottom: bottom.into(),
    };
    // SAFETY: the dialog maps the stack rectangle using its current font.
    unsafe { MapDialogRect(hwnd, &mut r) };
    r
}

pub(crate) struct Canvas {
    dc: HDC,
    saved: i32,
    dpi: i32,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: scoped to the supplied paint/print operation.
        unsafe {
            RestoreDC(self.dc, self.saved);
        }
    }
}

impl Canvas {
    pub(crate) fn new(hwnd: HWND, dc: HDC) -> Self {
        // SAFETY: the caller has a live dialog/control and a borrowed DC.
        // All stock objects are owned by the system.
        unsafe {
            let saved = SaveDC(dc);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(DC_PEN));
            SelectObject(dc, SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT);
            SetBkMode(dc, TRANSPARENT as i32);
            Self {
                dc,
                saved,
                dpi: GetDpiForWindow(hwnd) as i32,
            }
        }
    }

    pub(crate) fn px(&self, dip: i32) -> i32 {
        (dip * self.dpi + 48) / 96
    }

    pub(crate) fn panel(&self, r: RECT, radius: i32, fill: u32, edge: u32) {
        if radius > 0 && self.rounded(r, radius, fill, edge) {
            return;
        }
        // SAFETY: only changes the stock pen and brush in this saved DC.
        unsafe {
            SetDCBrushColor(self.dc, bgr(fill));
            SetDCPenColor(self.dc, bgr(edge));
            let d = self.px(2 * radius);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        }
    }

    pub(crate) fn highlight(&self, rect: RECT, p: Palette) {
        let hover = RECT {
            left: rect.left + self.px(4),
            top: rect.top + 1,
            right: rect.right - self.px(4),
            bottom: rect.bottom - 1,
        };
        self.panel(hover, 6, p.hover, p.hover);
        let y = (rect.top + rect.bottom) / 2;
        let bar = RECT {
            left: hover.left + 1,
            top: y - self.px(7),
            right: hover.left + self.px(4),
            bottom: y + self.px(7),
        };
        self.panel(bar, 2, p.accent, p.accent);
    }

    pub(crate) fn row(&self, mut r: RECT, panel: u32, selected: Option<u32>) {
        self.panel(r, 0, panel, panel);
        if let Some(fill) = selected {
            let pad = self.px(2);
            r.left += pad;
            r.right -= pad;
            r.top += 1;
            r.bottom -= 1;
            self.panel(r, 6, fill, fill);
        }
    }

    pub(crate) fn text(&self, text: &[u16], mut r: RECT, ink: u32, flags: u32) {
        // SAFETY: explicit UTF-16 length, writable local rectangle.
        unsafe {
            SetTextColor(self.dc, bgr(ink));
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | flags,
            );
        }
    }

    pub(crate) fn background(&self, hwnd: HWND, p: Palette) -> RECT {
        let mut bounds = RECT::default();
        // SAFETY: the DC belongs to this live dialog.
        unsafe {
            GetClientRect(hwnd, &mut bounds);
        }
        self.panel(bounds, 0, p.title, p.title);
        self.panel(bounds, 8, p.title, p.edge);
        bounds
    }

    pub(crate) fn heading(&self, title: &str, r: RECT, ink: u32, height: i32) {
        // SAFETY: derive from the dialog font, restoring it before deleting
        // the temporary semibold variant.
        unsafe {
            let mut spec = LOGFONTW::default();
            GetObjectW(
                GetCurrentObject(self.dc, OBJ_FONT as u32),
                size_of::<LOGFONTW>() as i32,
                (&raw mut spec).cast(),
            );
            spec.lfHeight = -self.px(height);
            spec.lfWeight = FW_SEMIBOLD as i32;
            let font = CreateFontIndirectW(&spec);
            let previous = SelectObject(self.dc, font);
            let label = wide(title);
            self.text(&label[..label.len() - 1], r, ink, DT_NOPREFIX);
            SelectObject(self.dc, previous);
            DeleteObject(font);
        }
    }
}

pub(crate) fn round_window(hwnd: HWND) {
    // SAFETY: the compositor copies the corner preference immediately.
    unsafe {
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );
    }
}

pub(crate) fn frame_init(hwnd: HWND, dark: bool) {
    round_window(hwnd);
    frame_button(hwnd, CLOSE, dark);
}

pub(crate) fn frame_button(hwnd: HWND, id: i32, dark: bool) {
    // The subclass ID picks a visual style without changing the command ID.
    let style = match id {
        CLOSE | IDOK => id,
        _ => IDCANCEL,
    };
    // SAFETY: zero means read the live Settings switch. Other dialogs
    // supply a fixed light (1) or dark (2) palette for their buttons.
    unsafe {
        SetWindowSubclass(
            GetDlgItem(hwnd, id),
            Some(control),
            style as usize,
            1 + dark as usize,
        );
    }
}

pub(crate) fn frame(hwnd: HWND, msg: u32, wp: usize, lp: isize, title: &str, dark: bool) -> isize {
    // SAFETY: Win32 provides a borrowed DC for erase and signed screen
    // coordinates for nonclient hit testing. Child controls hit-test first.
    unsafe {
        match msg {
            WM_ERASEBKGND => {
                let c = Canvas::new(hwnd, wp as HDC);
                let p = colors(dark);
                let bounds = c.background(hwnd, p);
                let header = area(hwnd, 12, 0, 0, layout::HEADER);
                let y = header.bottom / 2;
                for (i, offset) in [4, 12, 7].into_iter().enumerate() {
                    let cy = y + c.px(i as i32 * 6 + 6) - c.px(12);
                    let x = header.left;
                    let cx = x + c.px(offset);
                    c.panel(
                        RECT {
                            left: x,
                            top: cy,
                            right: x + c.px(17),
                            bottom: cy + c.px(1),
                        },
                        0,
                        p.accent,
                        p.accent,
                    );
                    c.panel(
                        RECT {
                            left: cx - c.px(2),
                            top: cy - c.px(2),
                            right: cx + c.px(3),
                            bottom: cy + c.px(3),
                        },
                        3,
                        p.accent,
                        p.accent,
                    );
                }
                c.heading(
                    title,
                    RECT {
                        left: header.left + c.px(28),
                        right: bounds.right - c.px(48),
                        ..header
                    },
                    p.text,
                    18,
                );
                1
            }
            WM_NCHITTEST => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                if pt.y < area(hwnd, 0, 0, 0, layout::HEADER).bottom {
                    SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as i32, HTCAPTION as isize);
                    1
                } else {
                    0
                }
            }
            _ => 0,
        }
    }
}

pub(crate) fn editor_switch(hwnd: HWND, id: i32, dark: bool) {
    // SAFETY: use the same keyboard-accessible checkbox style as Settings.
    unsafe {
        SetWindowSubclass(
            GetDlgItem(hwnd, id),
            Some(control),
            id as usize,
            1 + dark as usize,
        );
    }
}

pub(crate) fn editor_choice(hwnd: HWND, id: i32, dark: bool) {
    // SAFETY: this is a native dropdown using the same visuals as settings.
    unsafe {
        let row = area(hwnd, 0, 0, 0, 14).bottom;
        let combo = GetDlgItem(hwnd, id);
        dropdown::init(combo, dark);
        SendMessageW(combo, CB_SETITEMHEIGHT, 0, row as isize);
        SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, (row - 6) as isize);
        SetWindowSubclass(combo, Some(control), SORT as usize, 1 + dark as usize);
    }
}

pub(super) fn init(hwnd: HWND) {
    let dark = checked(hwnd, DARK);
    frame_init(hwnd, dark);
    // SAFETY: controls are children of this dialog. The native drop-down
    // and selection heights scale with the dialog's own font.
    unsafe {
        let row = area(hwnd, 0, 0, 0, 14).bottom;
        let actions = GetDlgItem(hwnd, ACTION);
        SendMessageW(actions, LB_SETITEMHEIGHT, 0, row as isize);
        for &id in LISTS {
            SendDlgItemMessageW(hwnd, id, CB_SETITEMHEIGHT, 0, row as isize);
            SendDlgItemMessageW(hwnd, id, CB_SETITEMHEIGHT, usize::MAX, (row - 6) as isize);
        }
        let mut child = GetWindow(hwnd, GW_CHILD);
        while !child.is_null() {
            let id = GetDlgCtrlID(child);
            if (GENERAL..=ABOUT).contains(&id)
                || matches!(id, HELP | REPORT | RESET | IDOK | IDCANCEL)
                || (section(id).is_some()
                    && !is_edit(id)
                    && id < 1200
                    && !matches!(id, TYPES | ACTION | BAND..=LAST_BAND))
            {
                SetWindowSubclass(child, Some(control), id as usize, 0);
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
    }
}

pub(super) fn refresh(hwnd: HWND) {
    // SAFETY: refresh the entire dialog including visible children.
    unsafe {
        let dark = checked(hwnd, DARK);
        frame_button(hwnd, CLOSE, dark);
        // Page changes and live theme changes both arrive here.
        let page = current(hwnd);
        if page == SHORTCUTS {
            list_theme(GetDlgItem(hwnd, ACTION), dark);
        }
        for &id in LISTS {
            if section(id) == Some(page) {
                dropdown::init(GetDlgItem(hwnd, id), dark);
            }
        }
        RedrawWindow(
            hwnd,
            null(),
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
                c.panel(
                    area(
                        hwnd,
                        119,
                        layout::HEADER,
                        layout::WIDTH - 10,
                        layout::BOTTOM,
                    ),
                    8,
                    p.panel,
                    p.edge,
                );
                c.heading(
                    PAGES[(active - GENERAL) as usize],
                    area(hwnd, 134, 30, layout::RESET_LEFT - 7, 49),
                    p.accent,
                    17,
                );
                for id in [
                    INTERVAL, V_RATE, V_SKIP, V_VOLUME, SIZE, A_RATE, A_SKIP, A_VOLUME, KEY,
                ] {
                    if section(id) == Some(active) {
                        c.panel(
                            edit_rect(hwnd, id),
                            5,
                            p.title,
                            if GetFocus() == GetDlgItem(hwnd, id) {
                                p.accent
                            } else {
                                p.edge
                            },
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
                SetTextColor(dc, bgr(ink));
                SetBkColor(dc, bgr(bg));
                SetDCBrushColor(dc, bgr(bg));
                GetStockObject(DC_BRUSH) as isize
            }
            WM_DRAWITEM if lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                let shortcuts = item.CtlType == ODT_LISTBOX && item.CtlID == ACTION as u32;
                if !shortcuts && item.CtlType != ODT_COMBOBOX {
                    return 0;
                }
                let p = colors(checked(hwnd, DARK));
                let c = Canvas::new(item.hwndItem, item.hDC);
                let selected = item.itemState & ODS_SELECTED != 0;
                let mut r = item.rcItem;
                c.panel(r, 0, p.panel, p.panel);
                if selected {
                    let inset = c.px(2) - 1;
                    c.highlight(
                        RECT {
                            top: r.top + inset,
                            bottom: r.bottom - inset,
                            ..r
                        },
                        p,
                    );
                }
                let fg = if selected && p.hover == p.accent {
                    p.on_accent
                } else {
                    p.text
                };
                r.left += c.px(14);
                r.right -= c.px(6);
                let mut buf = [0u16; 128];
                let i = item.itemID as usize;
                let (length, read) = if shortcuts {
                    (LB_GETTEXTLEN, LB_GETTEXT)
                } else {
                    (CB_GETLBTEXTLEN, CB_GETLBTEXT)
                };
                let len = SendMessageW(item.hwndItem, length, i, 0) as usize;
                if len < buf.len() {
                    SendMessageW(item.hwndItem, read, i, buf.as_mut_ptr() as isize);
                    let row = &buf[..len];
                    if shortcuts && let Some(split) = row.iter().position(|&ch| ch == 9) {
                        r.right -= c.px(6);
                        let key = &row[split + 1..];
                        let ink = if selected || high_contrast().is_some() {
                            fg
                        } else {
                            p.accent
                        };
                        c.text(key, r, ink, DT_NOPREFIX | DT_RIGHT);
                        let mut size = windows_sys::Win32::Foundation::SIZE::default();
                        GetTextExtentPoint32W(item.hDC, key.as_ptr(), key.len() as i32, &mut size);
                        r.right -= size.cx + c.px(16);
                        c.text(&row[..split], r, fg, DT_NOPREFIX | DT_END_ELLIPSIS);
                    } else {
                        c.text(row, r, fg, DT_NOPREFIX | DT_END_ELLIPSIS);
                    }
                }
                1
            }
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
