//! Skin the popup frame while the combo's list keeps native scrolling,
//! hit testing, keyboard navigation and accessibility.
use super::*;
use windows_sys::Win32::UI::{
    Controls::{COMBOBOXINFO, GetComboBoxInfo},
    Shell::DefSubclassProc,
};

pub(super) fn init(dialog: HWND, combo: HWND) {
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the combo owns the popup and is destroyed with the dialog.
    unsafe {
        if GetComboBoxInfo(combo, &mut info) != 0 && !info.hwndList.is_null() {
            round_window(info.hwndList);
            SetWindowSubclass(info.hwndList, Some(list), 0, dialog as usize);
        }
    }
}

unsafe extern "system" fn list(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    // SAFETY: let Windows update the scroll range and track the pointer.
    // It can repaint the bar directly on input without sending WM_NCPAINT.
    unsafe {
        if !matches!(
            msg,
            WM_NCPAINT
                | WM_PAINT
                | WM_VSCROLL
                | WM_MOUSEWHEEL
                | WM_NCMOUSEMOVE
                | WM_NCMOUSELEAVE
                | WM_NCLBUTTONDOWN
        ) || high_contrast().is_some()
        {
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        // Skip the native nonclient paint to avoid flashing a light track.
        let result = if msg == WM_NCPAINT {
            0
        } else {
            DefSubclassProc(hwnd, msg, wp, lp)
        };
        if IsWindowVisible(hwnd) == 0 {
            return result;
        }
        let dc = GetWindowDC(hwnd);
        if !dc.is_null() {
            frame(hwnd, dc, Palette::new(checked(data as HWND, DARK)));
            ReleaseDC(hwnd, dc);
        }
        result
    }
}

fn frame(hwnd: HWND, dc: HDC, p: Palette) {
    let mut bounds = RECT::default();
    let mut bar = SCROLLBARINFO {
        cbSize: size_of::<SCROLLBARINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: both rectangles use screen coordinates. The DC origin is
    // the top left of the whole popup, including the one-pixel frame.
    unsafe {
        GetWindowRect(hwnd, &mut bounds);
        let c = Canvas::new(hwnd, dc);
        let outer = RECT {
            right: bounds.right - bounds.left,
            bottom: bounds.bottom - bounds.top,
            ..Default::default()
        };
        SetDCBrushColor(dc, bgr(p.edge));
        FrameRect(dc, &outer, GetStockObject(DC_BRUSH));
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VSCROLL == 0
            || GetScrollBarInfo(hwnd, OBJID_VSCROLL, &mut bar) == 0
        {
            return;
        }
        let mut cursor = POINT::default();
        let over = GetCursorPos(&mut cursor) != 0 && PtInRect(&bar.rcScrollBar, cursor) != 0;
        OffsetRect(&mut bar.rcScrollBar, -bounds.left, -bounds.top);
        scrollbar(&c, p, &bar, over);
    }
}

fn scrollbar(c: &Canvas, p: Palette, bar: &SCROLLBARINFO, over: bool) {
    let r = bar.rcScrollBar;
    c.panel(r, 0, p.panel, p.panel);
    let x = (r.left + r.right) / 2;
    let half = bar.dxyLineButton / 2;
    c.mark(x, r.top + half, p.disabled, Mark::Up);
    c.mark(x, r.bottom - half, p.disabled, Mark::Down);
    if bar.xyThumbBottom > bar.xyThumbTop {
        let w = c.px(4);
        let thumb = RECT {
            left: x - w / 2,
            right: x - w / 2 + w,
            top: r.top + bar.xyThumbTop,
            bottom: r.top + bar.xyThumbBottom,
        };
        let ink = if over { p.accent } else { p.disabled };
        c.panel(thumb, 2, ink, ink);
    }
}

#[test]
fn thumb_tracks_native_bounds_and_blends_with_each_theme() {
    let _drawing = Smoothing::start();
    // SAFETY: all drawing stays on the test bitmap, which is deselected
    // before the bitmap and DC are released.
    unsafe {
        let owner = GetDesktopWindow();
        let screen = GetDC(owner);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 48, 240);
        ReleaseDC(owner, screen);
        let old = SelectObject(dc, bitmap);
        let mut c = Canvas::new(owner, dc);
        for dpi in [96, 120, 144, 192] {
            c.dpi = dpi;
            let mut bar = SCROLLBARINFO {
                rcScrollBar: RECT {
                    left: 2,
                    top: 4,
                    right: 2 + c.px(17),
                    bottom: 232,
                },
                dxyLineButton: c.px(17),
                ..Default::default()
            };
            let x = 2 + c.px(17) / 2;
            for dark in [true, false] {
                let p = Palette::new(dark);
                bar.xyThumbTop = 45;
                bar.xyThumbBottom = 82;
                scrollbar(&c, p, &bar, false);
                assert_eq!(GetPixel(dc, x, 60), bgr(p.disabled));
                assert_eq!(GetPixel(dc, x, 150), bgr(p.panel));
                bar.xyThumbTop = 132;
                bar.xyThumbBottom = 169;
                scrollbar(&c, p, &bar, true);
                assert_eq!(GetPixel(dc, x, 60), bgr(p.panel));
                assert_eq!(GetPixel(dc, x, 150), bgr(p.accent));
            }
        }
        drop(c);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
}
