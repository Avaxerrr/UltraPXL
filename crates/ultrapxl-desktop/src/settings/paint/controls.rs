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

fn is_list(id: i32) -> bool {
    LISTS.contains(&id)
}

pub(super) unsafe extern "system" fn control(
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
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                draw_control(hwnd, dc, id as i32, data);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_PRINTCLIENT => {
                draw_control(hwnd, wp as HDC, id as i32, data);
                return 0;
            }
            WM_MOUSEMOVE => track_hover(hwnd),
            _ => (),
        }
        // BUTTON paints checkmarks and focus rectangles directly during these
        // messages. Defer just that drawing to our WM_PAINT. WM_SETREDRAW can
        // change WS_VISIBLE, so leave hidden controls and combo boxes alone.
        let defer = matches!(msg, BM_SETCHECK | BM_SETSTATE | WM_SETFOCUS | WM_KILLFOCUS)
            && !is_list(id as i32)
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

fn draw_control(hwnd: HWND, dc: HDC, id: i32, data: usize) {
    use super::widgets::{Face, Interaction, Widget};
    // SAFETY: capture native state synchronously, without retaining any
    // borrowed pointers after the paint or print call.
    unsafe {
        let parent = GetParent(hwnd);
        let dark = if data == 0 {
            checked(parent, DARK)
        } else {
            data == 2
        };
        let face = match id {
            GENERAL..=ABOUT => Face::Navigation(checked(parent, id)),
            CLOSE => Face::Close,
            IDOK => Face::Primary,
            IDCANCEL => Face::Secondary,
            REPORT | RESET | CLEAR_KEY | DEFAULTS | UPDATES | PROFILE | LICENSE | HELP => {
                Face::Button
            }
            _ if is_list(id) => Face::Choice,
            _ => Face::Switch(checked(parent, id)),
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
            frame: matches!(id, CLOSE | REPORT | IDOK | IDCANCEL | GENERAL..=ABOUT),
        };
        widget.draw(&Canvas::new(hwnd, dc), rect, colors(dark));
    }
}
