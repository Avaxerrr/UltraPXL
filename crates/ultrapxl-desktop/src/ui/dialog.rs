//! Draw the surface of the dialog and its controls. Native Win32 controls
//! still own focus, accessibility, keyboard navigation and selection.
mod controls;
pub(crate) mod dropdown;
mod scrollbar;
mod shapes;
mod template;
mod widgets;
pub(crate) use template::{BUTTON, COMBO, EDIT, STATIC, Template};
pub(crate) const HEADER: u16 = 26;
pub(crate) const CLOSE: i32 = 122;
use crate::shell::wide;
use crate::ui::{Palette, high_contrast};
pub(crate) use controls::{Theme, attach, hovered, track_hover};
use dropdown::list_theme;
pub(crate) use scrollbar::reading_list;
#[cfg(test)]
pub(crate) use scrollbar::test_bar;
pub(crate) use shapes::{Mark, Smoothing};
use std::ptr::null;
pub(crate) use widgets::{Face, Interaction, Track, shortcut_columns};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_SELECTED, ODT_COMBOBOX, ODT_LISTBOX},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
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
    let face = match id {
        CLOSE => &Face::Close,
        IDOK => &Face::Primary,
        _ => &Face::Secondary,
    };
    // SAFETY: the control belongs to this live dialog.
    attach(unsafe { GetDlgItem(hwnd, id) }, face, Theme::Fixed(dark));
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
                let header = area(hwnd, 12, 0, 0, HEADER);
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
                if pt.y < area(hwnd, 0, 0, 0, HEADER).bottom {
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

pub(crate) fn control_colors(dc: HDC, ink: u32, bg: u32) -> isize {
    // SAFETY: the dialog borrows the control DC for WM_CTLCOLOR messages.
    unsafe {
        SetTextColor(dc, bgr(ink));
        SetBkColor(dc, bgr(bg));
        SetDCBrushColor(dc, bgr(bg));
        GetStockObject(DC_BRUSH) as isize
    }
}

pub(crate) fn draw_item(item: &DRAWITEMSTRUCT, dark: bool, shortcut_list: Option<u32>) -> isize {
    let shortcuts = item.CtlType == ODT_LISTBOX && Some(item.CtlID) == shortcut_list;
    if !shortcuts && item.CtlType != ODT_COMBOBOX {
        return 0;
    }
    let p = colors(dark);
    // SAFETY: native controls supply their own item and DC during WM_DRAWITEM.
    // Check the length before asking Windows to fill the fixed buffer.
    unsafe {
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
    }
    1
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
