//! Each native trackbar exposes the actual signed gain to assistive technology.
//! Draw and hit-test from the same geometry so positive gain is above zero.
use super::*;
use crate::ui::dialog::{Canvas, Track, colors};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::*,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
    },
};

pub(super) const STYLE: u32 = WS_TABSTOP | TBS_VERT | TBS_NOTICKS;
const TBM_GETPOS: u32 = WM_USER; // CommCtrl.h defines this as a direct alias.

pub(super) fn class() -> Vec<u16> {
    // SAFETY: register the slider class before Windows parses the dialog template.
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        });
    }
    wide("msctls_trackbar32")
}

pub(super) fn init(h: HWND) {
    for id in BAND..=LAST_BAND {
        // SAFETY: the parent owns all sliders throughout this modal dialog.
        unsafe {
            let slider = GetDlgItem(h, id);
            SendMessageW(slider, TBM_SETRANGEMIN, 0, -12);
            SendMessageW(slider, TBM_SETRANGEMAX, 0, 12);
            SetWindowSubclass(slider, Some(control), 0, 0);
        }
    }
}

pub(super) fn set(h: HWND, values: [i8; 10]) {
    for (i, v) in values.into_iter().enumerate() {
        // SAFETY: silent updates keep the preset selection intact.
        unsafe {
            let slider = GetDlgItem(h, BAND + i as i32);
            SendMessageW(slider, TBM_SETPOS, 0, v.into());
            InvalidateRect(slider, null(), 0);
        }
    }
}

pub(super) fn read(h: HWND) -> [i8; 10] {
    // SAFETY: each slider constrains its position to the signed range above.
    std::array::from_fn(|i| unsafe {
        SendDlgItemMessageW(h, BAND + i as i32, TBM_GETPOS, 0, 0) as i8
    })
}

fn track(hwnd: HWND) -> Track {
    let mut bounds = RECT::default();
    // SAFETY: this is the live trackbar client area, in scaled pixels.
    unsafe { GetClientRect(hwnd, &mut bounds) };
    Track::new(bounds)
}

fn draw(hwnd: HWND, dc: HDC) {
    // SAFETY: query only. Both the parent and slider outlive this paint.
    unsafe {
        let gain = SendMessageW(hwnd, TBM_GETPOS, 0, 0) as i32;
        let palette = colors(checked(GetParent(hwnd), DARK));
        track(hwnd).draw(&Canvas::new(hwnd, dc), palette, gain, GetFocus() == hwnd);
    }
}

unsafe extern "system" fn control(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    // SAFETY: all messages are on the owning dialog thread. The subclass
    // does not retain any state or device contexts between messages.
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                draw(hwnd, dc);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_PRINTCLIENT => {
                draw(hwnd, wp as HDC);
                return 0;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetFocus(hwnd);
                SetCapture(hwnd);
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if GetCapture() == hwnd => {}
            WM_MOUSEWHEEL => {
                // Keep native partial-notch accumulation while reversing the vertical axis.
                let delta = (wp >> 16) as i16;
                let wheel = ((delta.wrapping_neg() as u16 as usize) << 16) | (wp & 0xffff);
                return DefSubclassProc(hwnd, msg, wheel, lp);
            }
            WM_KEYDOWN | WM_KEYUP => {
                // Vertical trackbars normally put the minimum at the top.
                // TBS_DOWNISLEFT is ignored by older common control versions.
                let key = match wp as u16 {
                    VK_UP => VK_RIGHT,
                    VK_DOWN => VK_LEFT,
                    VK_PRIOR => VK_NEXT,
                    VK_NEXT => VK_PRIOR,
                    key => key,
                };
                return DefSubclassProc(hwnd, msg, key.into(), lp);
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                InvalidateRect(hwnd, null(), 0);
                return DefSubclassProc(hwnd, msg, wp, lp);
            }
            _ => return DefSubclassProc(hwnd, msg, wp, lp),
        }
        let gain = track(hwnd).gain((lp >> 16) as i16 as i32);
        if gain != SendMessageW(hwnd, TBM_GETPOS, 0, 0) {
            // TBM_SETPOSNOTIFY requires newer common controls. Explicitly
            // issue the same notification on all supported Windows themes.
            SendMessageW(hwnd, TBM_SETPOS, 0, gain);
            let drag = TB_THUMBTRACK as usize | ((gain as u16 as usize) << 16);
            SendMessageW(GetParent(hwnd), WM_VSCROLL, drag, hwnd as isize);
        }
        if msg == WM_LBUTTONUP {
            ReleaseCapture();
        }
        0
    }
}
