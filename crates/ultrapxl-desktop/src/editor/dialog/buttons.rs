//! Native buttons retain focus, accelerators and accessibility names.
//! The same icon font is used by the viewer's playback controls.
use super::*;
use windows_sys::Win32::UI::{
    Controls::{
        DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, ODT_BUTTON,
        WM_MOUSELEAVE,
    },
    Shell::{DefSubclassProc, SetWindowSubclass},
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
            paint::track_hover(h);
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

pub(super) enum Toggle {
    Crop,
    Compare,
    Preview,
    Cancel,
}

impl Toggle {
    pub(super) fn set(self, h: HWND, active: bool) {
        let (id, on, off) = match self {
            Self::Crop => (APPLY_CROP, "Apply crop", "Edit crop"),
            Self::Compare => (COMPARE, "Show edits", "Original"),
            Self::Preview => (SAMPLE, "Stop preview", "Play preview"),
            Self::Cancel => (IDCANCEL, "Cancel", "Close"),
        };
        select(h, id, active);
        set(h, id, if active { on } else { off });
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
pub(super) fn draw(parent: HWND, kind: Kind, dark: bool, item: &DRAWITEMSTRUCT) -> bool {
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
    let (over, active) = unsafe { (paint::hovered(h), GetWindowLongPtrW(h, GWLP_USERDATA) != 0) };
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
    let state = paint::Interaction::new(enabled, item.itemState & ODS_SELECTED != 0, over);
    let over = state == paint::Interaction::Hover;
    let focused = item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
    let tool = Page::pages(kind).get(id.wrapping_sub(TAB) as usize);
    let sheet = if matches!(id, EXTRA | EXTRA2) {
        p.panel
    } else {
        p.title
    };
    let highlighted = active && matches!(id, COMPARE | SAMPLE);
    let primary = (id == IDOK || id == APPLY_CROP && active) && enabled;
    c.panel(r, 0, sheet, sheet);
    let ink = if primary {
        c.primary(r, p, state, focused);
        p.on_accent
    } else if tool.is_some() {
        let color = c.navigation(r, p, state, active, focused);
        if enabled && !active && !over && state == paint::Interaction::Rest {
            p.muted
        } else {
            color
        }
    } else if matches!(id, SAMPLE | EXTRA | EXTRA2) && !highlighted {
        c.secondary(r, p, state, focused)
    } else {
        c.action(r, p, state, focused, highlighted)
    };
    if id == IDCANCEL {
        if active {
            icon(&c, dc, r, 0xe71a, p.warning, 16)
        } else {
            c.mark(r.right / 2, r.bottom / 2, ink, paint::Mark::Close)
        }
        return true;
    }
    if let Some(page) = tool {
        let (glyph, label) = match page {
            Page::Adjust => (0xe9e9, "Adjust"),
            Page::Transform => (0xe7a8, "Crop"),
            Page::Markup => (0xe70f, "Markup"),
            Page::Trim => (0xe8c6, "Trim"),
            Page::Tags => (0xe8ec, "Tags"),
            Page::Export => (0xe896, "Output"),
            Page::Advanced => (0xe713, "Advanced"),
            Page::Presets => (0xe8f1, "Presets"),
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
        return true;
    }
    let glyph = match id {
        APPLY_CROP if active => 0xe73e,
        APPLY_CROP => 0xe7a8,
        UNDO => 0xe7a7,
        REDO => 0xe7a6,
        RESET => 0xe72c,
        SAVE => 0xe74e,
        IDOK => 0xe896,
        COMPARE => 0xe7b3,
        SAMPLE if kind == Kind::Photo => 0xe721,
        SAMPLE if active => 0xe71a,
        SAMPLE => 0xe768,
        _ => 0,
    };
    let name = text(parent, id);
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
