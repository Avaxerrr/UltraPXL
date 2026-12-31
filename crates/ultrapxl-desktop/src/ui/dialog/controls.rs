//! Custom visuals over standard Win32 input, focus and accessibility.
use super::*;
use windows_sys::Win32::UI::{Controls::WM_MOUSELEAVE, Shell::DefSubclassProc};

/// Subscribe once on entry. A leave notification schedules the other repaint.
pub(crate) fn track_hover(hwnd: HWND) {
    // SAFETY: the caller is handling mouse input on this window's thread.
    unsafe {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_QUERY,
            ..Default::default()
        };
        TrackMouseEvent(&mut track);
        if track.hwndTrack != hwnd || track.dwFlags & TME_LEAVE == 0 {
            track.dwFlags = TME_LEAVE;
            track.hwndTrack = hwnd;
            TrackMouseEvent(&mut track);
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

pub(crate) fn hovered(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    // SAFETY: the screen point is used only after the query succeeds.
    unsafe { GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == hwnd }
}

#[derive(Clone, Copy)]
pub(crate) enum Theme {
    Fixed(bool),
    Toggle(u16),
}

pub(crate) fn attach(child: HWND, face: &'static Face, theme: Theme) {
    // A fixed palette occupies 0 or 1. A live theme reads its dialog checkbox.
    let data = match theme {
        Theme::Fixed(dark) => usize::from(dark),
        Theme::Toggle(id) => 2 + usize::from(id),
    };
    // SAFETY: the immutable face outlives every control. Reattaching the
    // same face updates its theme without changing the native command ID.
    unsafe {
        SetWindowSubclass(
            child,
            Some(control),
            std::ptr::from_ref(face) as usize,
            data,
        );
    }
}

unsafe extern "system" fn control(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    data: usize,
) -> isize {
    // SAFETY: Win32 dispatches on the UI thread. Do not retain the control
    // or its DC across calls. All input stays with the native control.
    unsafe {
        // Only attach registers this callback, with a static Face as its ID.
        let face = *(id as *const Face);
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                draw_control(hwnd, dc, face, data);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_PRINTCLIENT => {
                draw_control(hwnd, wp as HDC, face, data);
                return 0;
            }
            WM_MOUSEMOVE => track_hover(hwnd),
            _ => (),
        }
        // BUTTON paints checkmarks and focus rectangles directly during these
        // messages. Defer just that drawing to our WM_PAINT. WM_SETREDRAW can
        // change WS_VISIBLE, so leave hidden controls and combo boxes alone.
        let defer = matches!(msg, BM_SETCHECK | BM_SETSTATE | WM_SETFOCUS | WM_KILLFOCUS)
            && !matches!(face, Face::Choice)
            && IsWindowVisible(hwnd) != 0;
        if defer {
            SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        }
        let ret = DefSubclassProc(hwnd, msg, wp, lp);
        if defer {
            SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        }
        if matches!(
            msg,
            BM_SETCHECK
                | BM_SETSTATE
                | WM_MOUSELEAVE
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_ENABLE
                | WM_SETTEXT
                | WM_UPDATEUISTATE
                | CB_SETCURSEL
                | CB_SHOWDROPDOWN
                | WM_KEYDOWN
                | WM_LBUTTONUP
                | WM_LBUTTONDOWN
        ) && IsWindow(hwnd) != 0
        {
            InvalidateRect(hwnd, null(), 0);
        }
        ret
    }
}

fn draw_control(hwnd: HWND, dc: HDC, face: Face, data: usize) {
    use super::widgets::Widget;
    // SAFETY: capture native state synchronously, without retaining any
    // borrowed pointers after the paint or print call.
    unsafe {
        let dark = match data {
            0 => false,
            1 => true,
            _ => SendDlgItemMessageW(GetParent(hwnd), (data - 2) as i32, BM_GETCHECK, 0, 0) == 1,
        };
        let pressed = if matches!(face, Face::Choice) {
            SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0
        } else {
            SendMessageW(hwnd, BM_GETSTATE, 0, 0) & BST_PUSHED as isize != 0
        };
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect);
        let over = hovered(hwnd);
        let cues = SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32;
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) as usize;
        let widget = Widget {
            face,
            label: &buf[..len],
            interaction: Interaction::new(IsWindowEnabled(hwnd) != 0, pressed, over),
            focus: GetFocus() == hwnd && cues & UISF_HIDEFOCUS == 0,
            hide_mnemonic: cues & UISF_HIDEACCEL != 0,
            checked: matches!(face, Face::Navigation | Face::Switch)
                && SendMessageW(hwnd, BM_GETCHECK, 0, 0) == 1,
        };
        widget.draw(&Canvas::new(hwnd, dc), rect, colors(dark));
    }
}
