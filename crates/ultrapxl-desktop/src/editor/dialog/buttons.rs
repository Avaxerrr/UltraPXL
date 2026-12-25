//! Native buttons retain focus, accelerators and accessibility names.
//! The same icon font is used by the viewer's playback controls.
use super::*;
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Controls::{
            DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, ODT_BUTTON,
            WM_MOUSELEAVE,
        },
        Shell::{DefSubclassProc, SetWindowSubclass},
    },
};

pub(super) fn init(h: HWND, id: i32) {
    // SAFETY: the subclass has no associated data beyond its child lifetime.
    unsafe {
        SetWindowSubclass(GetDlgItem(h, id), Some(hover), 1, 0);
    }
}
unsafe extern "system" fn hover(
    h: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    // SAFETY: leave all button input with the original window procedure.
    unsafe {
        if msg == WM_MOUSEMOVE {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_QUERY,
                ..Default::default()
            };
            TrackMouseEvent(&mut track);
            if track.hwndTrack != h || track.dwFlags & TME_LEAVE == 0 {
                track.hwndTrack = h;
                track.dwFlags = TME_LEAVE;
                TrackMouseEvent(&mut track);
                InvalidateRect(h, std::ptr::null(), 0);
            }
        } else if matches!(msg, WM_MOUSELEAVE | WM_ENABLE | WM_SETTEXT) {
            InvalidateRect(h, std::ptr::null(), 0);
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

pub(super) fn select(h: HWND, id: i32, active: bool) {
    // SAFETY: only the dialog owns these buttons' application data.
    unsafe {
        let button = GetDlgItem(h, id);
        if SetWindowLongPtrW(button, GWLP_USERDATA, active as isize) != active as isize {
            InvalidateRect(button, std::ptr::null(), 0);
        }
    }
}

pub(super) fn icon(c: &Canvas, dc: HDC, r: RECT, glyph: u16, ink: u32, size: i32) {
    // SAFETY: the short-lived font is deselected before deletion.
    unsafe {
        let mut spec = LOGFONTW {
            lfHeight: -c.px(size),
            lfWeight: FW_NORMAL as i32,
            lfQuality: CLEARTYPE_QUALITY,
            ..Default::default()
        };
        let face = wide("Segoe MDL2 Assets");
        spec.lfFaceName[..face.len()].copy_from_slice(&face);
        let font = CreateFontIndirectW(&spec);
        if !font.is_null() {
            let old = SelectObject(dc, font);
            c.text(&[glyph], r, ink, DT_CENTER | DT_NOPREFIX);
            SelectObject(dc, old);
            DeleteObject(font);
        }
    }
}
pub(super) fn draw(parent: HWND, item: &DRAWITEMSTRUCT) -> bool {
    if item.CtlType != ODT_BUTTON {
        return false;
    }
    let h = item.hwndItem;
    let id = item.CtlID as i32;
    let dc = item.hDC;
    let c = Canvas::new(h, dc);
    let r = item.rcItem;
    // SAFETY: synchronous owner draw for a live editor button. The selected
    // tool is stored on its button so re-entrant draws need no session borrow.
    let (dark, over, active) = unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        (
            SendDlgItemMessageW(parent, settings::DARK, BM_GETCHECK, 0, 0) != 0,
            WindowFromPoint(pt) == h,
            GetWindowLongPtrW(h, GWLP_USERDATA) != 0,
        )
    };
    let p = paint::colors(dark);
    if id == SWATCH {
        // SAFETY: the editor stored an RGB integer with this button.
        let rgb = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) } as u32;
        c.panel(r, 0, p.panel, p.panel);
        c.panel(
            r,
            6,
            rgb,
            if over || item.itemState & ODS_FOCUS != 0 {
                p.accent
            } else {
                p.edge
            },
        );
        return true;
    }
    let enabled = item.itemState & ODS_DISABLED == 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let focused = item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
    let tool = (TAB..TAB + 6).contains(&id);
    let name = text(parent, id);
    let sheet = if matches!(id, EXTRA | EXTRA2) {
        p.panel
    } else {
        p.title
    };
    let highlighted =
        active || id == COMPARE && name == "Show edits" || id == SAMPLE && name == "Stop preview";
    let primary = (id == IDOK || id == APPLY_CROP && name == "Apply crop") && enabled;
    let fill = if primary {
        if over || pressed {
            view::blend(p.accent, p.text, 15)
        } else {
            p.accent
        }
    } else if enabled && pressed {
        p.pressed
    } else if highlighted {
        view::blend(sheet, p.accent, if over { 24 } else { 15 })
    } else if enabled && over {
        p.hover
    } else if matches!(id, SAMPLE | EXTRA | EXTRA2) {
        view::blend(sheet, p.text, 7)
    } else {
        sheet
    };
    let edge = if focused {
        if primary { p.text } else { p.accent }
    } else {
        fill
    };
    let ink = if !enabled {
        p.disabled
    } else if primary {
        p.on_accent
    } else if highlighted {
        p.accent
    } else if tool && !over {
        p.muted
    } else {
        p.text
    };
    c.panel(r, 0, sheet, sheet);
    if fill != sheet || focused {
        c.panel(r, if tool { 9 } else { 6 }, fill, edge)
    }
    if id == IDCANCEL {
        if name == "Cancel" {
            icon(&c, dc, r, 0xe71a, p.warning, 16)
        } else {
            c.mark(r.right / 2, r.bottom / 2, ink, paint::Mark::Close)
        }
        return true;
    }
    if tool {
        let (glyph, label) = match name.as_str() {
            "Adjust" => (0xe9e9, "Adjust"),
            "Crop & size" => (0xe7a8, "Crop"),
            "Markup" => (0xe70f, "Markup"),
            "Trim & sound" => (0xe8c6, "Trim"),
            "Tags & art" => (0xe8ec, "Tags"),
            "Export" => (0xe896, "Output"),
            "Advanced" => (0xe713, "Advanced"),
            _ => (0xe8f1, "Presets"),
        };
        let split = r.bottom * 56 / 100;
        icon(
            &c,
            dc,
            RECT {
                top: c.px(3),
                bottom: split,
                ..r
            },
            glyph,
            ink,
            18,
        );
        view::label(
            &c,
            label,
            RECT {
                top: split - c.px(1),
                bottom: r.bottom - c.px(3),
                ..r
            },
            ink,
            DT_CENTER,
        );
        if active {
            c.panel(
                RECT {
                    left: 0,
                    right: c.px(3),
                    top: r.bottom / 3,
                    bottom: r.bottom * 2 / 3,
                },
                2,
                p.accent,
                p.accent,
            );
        }
        return true;
    }
    let glyph = match id {
        APPLY_CROP if name == "Apply crop" => 0xe73e,
        APPLY_CROP => 0xe7a8,
        UNDO => 0xe7a7,
        REDO => 0xe7a6,
        RESET => 0xe72c,
        SAVE => 0xe74e,
        IDOK => 0xe896,
        COMPARE => 0xe7b3,
        SAMPLE if name == "Test compression" => 0xe721,
        SAMPLE if name == "Stop preview" => 0xe71a,
        SAMPLE => 0xe768,
        _ => 0,
    };
    let mut label_rect = r;
    if glyph != 0 {
        let mut size = Default::default();
        let txt = wide(&name);
        // SAFETY: the native button font was selected by Canvas.
        unsafe {
            GetTextExtentPoint32W(dc, txt.as_ptr(), (txt.len() - 1) as i32, &mut size);
        }
        let width = c.px(15);
        let left = ((r.right - size.cx - width - c.px(6)) / 2).max(c.px(2));
        icon(
            &c,
            dc,
            RECT {
                left,
                right: left + width,
                ..r
            },
            glyph,
            ink,
            14,
        );
        label_rect.left = left + width + c.px(6);
    }
    view::label(
        &c,
        &name,
        label_rect,
        ink,
        if glyph == 0 { DT_CENTER } else { 0 },
    );
    true
}
