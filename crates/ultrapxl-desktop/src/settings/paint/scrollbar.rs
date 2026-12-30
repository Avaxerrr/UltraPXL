//! A clipped sibling supplies just the scrollbar pixels. Windows still hit-tests
//! the original scrollbar and owns capture, thumb tracking and accessibility.
use super::*;
use windows_sys::Win32::UI::Controls::STATE_SYSTEM_INVISIBLE;

// Each dialog has a single scrollable reading area.
const BAR: i32 = 709;

pub(crate) fn reading_list(list: HWND, dark: bool) {
    list_theme(list, dark);
    // SAFETY: the dialog owns both controls and outlives their subclasses.
    unsafe {
        let parent = GetParent(list);
        let mut bar = GetDlgItem(parent, BAR);
        if high_contrast().is_some() {
            if !bar.is_null() {
                SetWindowSubclass(list, Some(watch), 0, 0);
                ShowWindow(bar, SW_HIDE);
            }
            return;
        }
        if bar.is_null() {
            bar = CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                windows_sys::w!("STATIC"),
                null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                parent,
                BAR as _,
                GetModuleHandleW(null()),
                null(),
            );
            if bar.is_null() {
                return;
            }
        }
        if SetWindowSubclass(bar, Some(paint_bar), list as usize, dark as usize) != 0
            && SetWindowSubclass(list, Some(watch), 0, bar as usize) != 0
        {
            align(list, bar);
        } else {
            ShowWindow(bar, SW_HIDE);
        }
    }
}

fn info(list: HWND) -> Option<SCROLLBARINFO> {
    let mut s = SCROLLBARINFO {
        cbSize: size_of::<SCROLLBARINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: s has the required size and is writable throughout the query.
    if unsafe { GetScrollBarInfo(list, OBJID_VSCROLL, &mut s) } != 0
        && s.rgstate[0] & STATE_SYSTEM_INVISIBLE == 0
        && s.xyThumbBottom > s.xyThumbTop
    {
        Some(s)
    } else {
        None
    }
}

fn align(list: HWND, bar: HWND) {
    // SAFETY: same-parent coordinates, measured from Windows after layout.
    unsafe {
        let Some(mut s) =
            info(list).filter(|_| GetWindowLongW(list, GWL_STYLE) as u32 & WS_VISIBLE != 0)
        else {
            ShowWindow(bar, SW_HIDE);
            return;
        };
        let r = &mut s.rcScrollBar;
        let mut current = RECT::default();
        if GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE != 0
            && GetWindowRect(bar, &mut current) != 0
            && EqualRect(&current, r) != 0
        {
            InvalidateRect(bar, null(), 0);
            return;
        }
        MapWindowPoints(
            std::ptr::null_mut(),
            GetParent(bar),
            (r as *mut RECT).cast(),
            2,
        );
        SetWindowPos(
            bar,
            HWND_TOP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(bar, null(), 0);
    }
}

unsafe extern "system" fn watch(
    list: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    // SAFETY: forward every message to the native control. Its sibling can
    // disappear during synchronous callbacks, including dialog destruction.
    unsafe {
        let bar = data as HWND;
        let tracking =
            matches!(msg, WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK) && wp == HTVSCROLL as usize;
        if tracking && !bar.is_null() {
            // Windows runs a nested loop until release. A normal row click or
            // text selection can also capture the mouse, so mark only this loop.
            SetWindowLongPtrW(bar, GWLP_USERDATA, 1);
            InvalidateRect(bar, null(), 0);
        }
        let result = DefSubclassProc(list, msg, wp, lp);
        if bar.is_null() || IsWindow(bar) == 0 {
            return result;
        }
        if tracking {
            SetWindowLongPtrW(bar, GWLP_USERDATA, 0);
            InvalidateRect(bar, null(), 0);
        }
        match msg {
            WM_SHOWWINDOW if wp == 0 => {
                ShowWindow(bar, SW_HIDE);
            }
            WM_NCDESTROY => {
                DestroyWindow(bar);
            }
            WM_WINDOWPOSCHANGED | WM_STYLECHANGED | WM_PAINT | LB_SETCURSEL => align(list, bar),
            WM_NCMOUSEMOVE | WM_NCMOUSELEAVE | WM_CAPTURECHANGED | WM_MOUSEWHEEL | WM_KEYDOWN
            | WM_VSCROLL | LB_SETTOPINDEX => {
                if msg == WM_NCMOUSEMOVE {
                    let mut event = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_NONCLIENT | TME_LEAVE,
                        hwndTrack: list,
                        ..Default::default()
                    };
                    TrackMouseEvent(&mut event);
                }
                InvalidateRect(bar, null(), 0);
            }
            _ => {}
        }
        result
    }
}

unsafe extern "system" fn paint_bar(
    bar: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    dark: usize,
) -> isize {
    // SAFETY: paint only our own client area, never the list's nonclient DC.
    unsafe {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT as isize,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(bar, &mut ps);
                let list = id as HWND;
                if let Some(s) = info(list) {
                    let mut r = RECT::default();
                    GetClientRect(bar, &mut r);
                    let mut pt = POINT::default();
                    let hot = GetCursorPos(&mut pt) != 0 && PtInRect(&s.rcScrollBar, pt) != 0;
                    let active = GetWindowLongPtrW(bar, GWLP_USERDATA) != 0;
                    let buffer = Surface::new(dc, (r.right, r.bottom));
                    let dest = buffer.as_ref().map_or(dc, |b| b.dc);
                    let c = Canvas::drawing(dest, GetDpiForWindow(list) as i32);
                    let p = colors(dark != 0);
                    c.panel(r, 0, p.panel, p.panel);
                    let mid = r.right / 2;
                    let over = hot || active;
                    let half = c.px(if over { 3 } else { 2 });
                    let ink = if active {
                        p.accent
                    } else if hot {
                        p.muted
                    } else {
                        p.disabled
                    };
                    if over {
                        c.mark(mid, s.dxyLineButton / 2, p.muted, Mark::Up);
                        c.mark(mid, r.bottom - s.dxyLineButton / 2, p.muted, Mark::Down);
                    }
                    c.panel(
                        RECT {
                            left: mid - half,
                            right: mid + half,
                            top: s.xyThumbTop,
                            bottom: s.xyThumbBottom,
                        },
                        if over { 3 } else { 2 },
                        ink,
                        ink,
                    );
                    if buffer.is_some() {
                        BitBlt(dc, 0, 0, r.right, r.bottom, dest, 0, 0, SRCCOPY);
                    }
                }
                EndPaint(bar, &ps);
                0
            }
            _ => DefSubclassProc(bar, msg, wp, lp),
        }
    }
}

#[test]
fn scrollbar_tracks_the_shortcut_list_without_taking_input() {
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
        let bar = GetDlgItem(h, BAR);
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
                let s = info(list).unwrap();
                assert_ne!(EqualRect(&s.rcScrollBar, &bounds), 0);
                assert_ne!(GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                let last = SendMessageW(list, LB_GETCOUNT, 0, 0) - 1;
                SendMessageW(list, LB_SETCURSEL, last as usize, 0);
                assert!(info(list).unwrap().xyThumbTop > s.xyThumbTop);
                page(h, GENERAL);
                assert_eq!(GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                page(h, SHORTCUTS);
                assert_eq!(GetDlgItem(h, BAR), bar);
                assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), last);
            }
        } else {
            assert!(bar.is_null());
        }
        DestroyWindow(h);
    }
}
