//! Keyboard focus for custom controls. MSAA annotations describe the
//! focused virtual control on the client object without changing the title.
use super::*;

fn name(hwnd: HWND, label: Option<&str>) {
    use windows::Win32::{
        Foundation::HWND as Window,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Accessibility::{
            CLSID_AccPropServices, IAccPropServices, NotifyWinEvent, PROPID_ACC_NAME,
        },
    };
    use windows::core::PCWSTR;
    // SAFETY: live HWND on its STA. SetHwndPropStr copies the name before
    // return. COM and event calls run outside the thread-local App borrow.
    unsafe {
        let Ok(props): windows::core::Result<IAccPropServices> =
            CoCreateInstance(&CLSID_AccPropServices, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };
        let hwnd = Window(hwnd);
        let object = OBJID_CLIENT as u32;
        let event = if let Some(label) = label {
            let text = wide(format!("{label}, button"));
            if props
                .SetHwndPropStr(hwnd, object, 0, PROPID_ACC_NAME, PCWSTR(text.as_ptr()))
                .is_err()
            {
                return;
            }
            EVENT_OBJECT_FOCUS
        } else {
            let _ = props.ClearHwndProps(hwnd, object, 0, &[PROPID_ACC_NAME]);
            EVENT_OBJECT_NAMECHANGE
        };
        NotifyWinEvent(event, hwnd, OBJID_CLIENT, 0);
    }
}

pub(super) fn clear(hwnd: HWND) -> bool {
    if !with(|a| a.viewer.focus.take().is_some()) {
        return false;
    }
    name(hwnd, None);
    repaint(hwnd);
    true
}

pub(super) fn key(hwnd: HWND, key: u16, repeat: bool) -> bool {
    match key {
        VK_LEFT | VK_RIGHT if with(|a| matches!(a.viewer.focus, Some(Seek | Volume))) => {
            let delta = if key == VK_LEFT { -5 } else { 5 };
            dispatch(
                hwnd,
                Video(if with(|a| a.viewer.focus == Some(Seek)) {
                    commands::Transport::Skip(delta)
                } else {
                    commands::Transport::Volume(delta as i8)
                }),
            );
            true
        }
        VK_TAB => {
            hold::cancel(hwnd);
            let reverse = commands::down(VK_SHIFT);
            let label = with(|a| {
                let v = &mut a.viewer;
                v.chrome = true;
                v.focus = v.model().tab_target(reverse);
                v.focus.map(|id| v.model().control_label(id))
            });
            name(hwnd, label);
            repaint(hwnd);
            true
        }
        VK_SPACE | VK_RETURN if with(|a| a.viewer.focus.is_some()) => {
            if !repeat {
                if let Some(button) = with(|a| a.viewer.model().enabled_focus()) {
                    dispatch(hwnd, Click(button));
                    validate(hwnd);
                } else {
                    clear(hwnd);
                }
            }
            true
        }
        VK_ESCAPE => clear(hwnd),
        _ => false,
    }
}

pub(super) fn validate(hwnd: HWND) {
    if with(|a| a.viewer.focus.is_some() && a.viewer.model().enabled_focus().is_none()) {
        clear(hwnd);
    }
}
