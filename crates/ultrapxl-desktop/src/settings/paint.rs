//! Draw the surface of the dialog and its controls. Native Win32 controls
//! still own focus, accessibility, keyboard navigation and selection.
mod controls;
mod dropdown;
mod scrollbar;
mod shapes;
pub(super) mod widgets;
use super::*;
use crate::ui::{Palette, high_contrast};
use controls::control;
pub(crate) use controls::{hovered, track_hover};
use dropdown::list_theme;
pub(crate) use scrollbar::reading_list;
pub(crate) use shapes::{Mark, Smoothing};
pub(crate) use widgets::{Interaction, shortcut_columns};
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

pub(crate) struct Surface {
    pub(crate) dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    pub(crate) size: (i32, i32),
}
impl Surface {
    pub(crate) fn new(dest: HDC, size: (i32, i32)) -> Option<Self> {
        // SAFETY: the destination DC is borrowed only during construction.
        // The memory DC owns the selection until Drop restores it.
        unsafe {
            let dc = CreateCompatibleDC(dest);
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateCompatibleBitmap(dest, size.0, size.1);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let original = SelectObject(dc, bitmap);
            if original.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                original,
                size,
            })
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: deselect the bitmap before releasing either owned handle.
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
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
        unsafe {
            let canvas = Self::drawing(dc, GetDpiForWindow(hwnd) as i32);
            SelectObject(dc, SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT);
            canvas
        }
    }

    fn drawing(dc: HDC, dpi: i32) -> Self {
        // SAFETY: borrow the DC until Drop. The system owns the stock objects.
        unsafe {
            let saved = SaveDC(dc);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(DC_PEN));
            SetBkMode(dc, TRANSPARENT as i32);
            Self { dc, saved, dpi }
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

    pub(crate) fn inset_sheet(&self, bounds: RECT, parent: RECT, p: Palette) {
        // A tile includes its backdrop. Keep the original path if the
        // corners could overlap the outer border instead of flat title ink.
        let margin = self.px(8) + 2;
        if bounds.top - parent.top >= margin
            && parent.bottom - bounds.bottom >= margin
            && bounds.left - parent.left >= margin
            && parent.right - bounds.right >= margin
        {
            self.sheet(bounds, p.panel, p);
        } else {
            self.panel(bounds, 8, p.panel, p.edge);
        }
    }

    /// Nine-slice a rounded sheet. Only the corners need curved paths, so
    /// rasterize them at the target DPI and extend the straight parts.
    fn sheet(&self, bounds: RECT, fill: u32, p: Palette) {
        let corner = self.px(8) + 2;
        let side = corner * 2 + 1;
        if bounds.right - bounds.left >= side
            && bounds.bottom - bounds.top >= side
            && let Some(tile) = Surface::new(self.dc, (side, side))
        {
            let small = RECT {
                right: side,
                bottom: side,
                ..Default::default()
            };
            {
                let c = Canvas::drawing(tile.dc, self.dpi);
                c.panel(small, 0, p.title, p.title);
                c.panel(small, 8, fill, p.edge);
            }
            let spans = |start: i32, end: i32| {
                [
                    (start, corner, 0, corner),
                    (start + corner, end - start - 2 * corner, corner, 1),
                    (end - corner, corner, corner + 1, corner),
                ]
            };
            // SAFETY: both borrowed surfaces remain live through all copies.
            // The destination clipping region still excludes child controls.
            let mut ok = true;
            for (y, h, sy, sh) in spans(bounds.top, bounds.bottom) {
                for (x, w, sx, sw) in spans(bounds.left, bounds.right) {
                    ok &= unsafe {
                        StretchBlt(self.dc, x, y, w, h, tile.dc, sx, sy, sw, sh, SRCCOPY) != 0
                    };
                }
            }
            if ok {
                return;
            }
        }
        self.panel(bounds, 0, p.title, p.title);
        self.panel(bounds, 8, fill, p.edge);
    }
    pub(crate) fn background(&self, hwnd: HWND, p: Palette) -> RECT {
        let mut bounds = RECT::default();
        // SAFETY: the DC belongs to this live dialog.
        unsafe {
            GetClientRect(hwnd, &mut bounds);
        }
        self.sheet(bounds, p.title, p);
        bounds
    }

    /// Playback popovers have no dialog font. Respect the system smoothing setting.
    pub(crate) fn overlay_text(&self, semibold: bool, draw: impl FnOnce()) {
        // SAFETY: this canvas borrows a live DC for the whole drawing callback.
        unsafe {
            let weight = if semibold { FW_SEMIBOLD } else { FW_NORMAL };
            let font = CreateFontW(
                -self.px(13),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                DEFAULT_QUALITY as u32,
                0,
                windows_sys::w!("Segoe UI"),
            );
            if font.is_null() {
                draw();
                return;
            }
            let previous = SelectObject(self.dc, font);
            draw();
            SelectObject(self.dc, previous);
            DeleteObject(font);
        }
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
        let combo = GetDlgItem(hwnd, id);
        dropdown::init(combo, dark);
        dropdown::size(combo, area(hwnd, 0, 0, 0, 14).bottom);
        SetWindowSubclass(combo, Some(control), SORT as usize, 1 + dark as usize);
    }
}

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
            if LISTS.contains(&id) {
                dropdown::size(child, row);
            }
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
    redraw(hwnd, null());
}

pub(super) fn page_changed(hwnd: HWND) {
    // Page buttons invalidate themselves when their checked state changes.
    // Leave the unchanged title and the rest of the navigation alone.
    let panel = area(hwnd, 118, layout::HEADER, layout::WIDTH, 288);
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
                    area(
                        hwnd,
                        119,
                        layout::HEADER,
                        layout::WIDTH - 10,
                        layout::BOTTOM,
                    ),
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
                    if shortcuts {
                        c.shortcut_row(item.rcItem, row, selected, p);
                    } else {
                        let (r, fg) = c.list_item(item.rcItem, selected, p);
                        c.text(row, r, fg, DT_NOPREFIX | DT_END_ELLIPSIS);
                    }
                } else {
                    c.panel(item.rcItem, 0, p.panel, p.panel);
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

#[test]
fn sliced_sheets_match_full_paths_at_each_scale() {
    use std::ptr::null_mut;
    let _drawing = Smoothing::start();
    // SAFETY: both test bitmaps own their DC and outlive the canvases.
    unsafe {
        let screen = GetDC(null_mut());
        let a = Surface::new(screen, (181, 128));
        let b = Surface::new(screen, (181, 128));
        ReleaseDC(null_mut(), screen);
        let (a, b) = (a.unwrap(), b.unwrap());
        let full = RECT {
            left: 0,
            top: 0,
            right: 181,
            bottom: 128,
        };
        let overlapping = RECT {
            left: 9,
            top: 13,
            right: 176,
            bottom: 122,
        };
        let inner = RECT {
            left: 30,
            top: 25,
            right: 160,
            bottom: 107,
        };
        for dpi in [96, 120, 144, 192] {
            let reference = Canvas::drawing(a.dc, dpi);
            let actual = Canvas::drawing(b.dc, dpi);
            for (dark, inset) in [(true, inner), (false, inner), (true, overlapping)] {
                let p = Palette::new(dark);
                reference.panel(full, 0, p.title, p.title);
                reference.panel(full, 8, p.title, p.edge);
                reference.panel(inset, 8, p.panel, p.edge);
                actual.sheet(full, p.title, p);
                actual.inset_sheet(inset, full, p);
                for y in 0..full.bottom {
                    for x in 0..full.right {
                        assert_eq!(
                            GetPixel(a.dc, x, y),
                            GetPixel(b.dc, x, y),
                            "{dpi} dpi at ({x},{y}), dark={dark}"
                        );
                    }
                }
            }
        }
    }
}
