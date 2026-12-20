//! Look up the display profile on a worker. Windows reports no custom profile
//! (sRGB) for a normal SDR app on an Advanced Color desktop.
use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    os::windows::ffi::OsStringExt,
    ptr::null,
    sync::mpsc::{self, Receiver},
};
use ultrapxl_image::color::{MAX_PROFILE, Transform};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::*,
    UI::{
        ColorSystem::GetICMProfileW,
        WindowsAndMessaging::{PostMessageW, WM_APP},
    },
};

pub const UPDATED: u32 = WM_APP + 8;

#[derive(Default)]
pub struct Display {
    monitor: usize,
    pending: Option<Receiver<Option<Transform>>>,
    pub transform: Option<Transform>,
}

impl Display {
    pub fn refresh(&mut self, hwnd: HWND, force: bool) {
        // SAFETY: the procedure owns the live viewer window.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } as usize;
        if !force && monitor == self.monitor {
            return;
        }
        let win = hwnd as usize;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.monitor = monitor;
        // Replacing the receiver discards late replies from another screen.
        let _ = std::thread::Builder::new()
            .name("display profile".into())
            .spawn(move || {
                if tx.send(read_profile(monitor)).is_ok() {
                    // SAFETY: no references cross the window queue.
                    unsafe {
                        PostMessageW(win as HWND, UPDATED, 0, 0);
                    }
                }
            });
    }
    pub fn receive(&mut self) -> bool {
        if let Some(result) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) {
            self.pending = None;
            let changed = self.transform.is_some() || result.is_some();
            self.transform = result;
            return changed;
        }
        false
    }
}

fn read_profile(monitor: usize) -> Option<Transform> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut name = [0u16; 1024];
    let mut len = name.len() as u32;
    // SAFETY: monitor info includes space for its device name. The returned
    // HDC belongs to this thread and is released on every path.
    unsafe {
        if GetMonitorInfoW(monitor as _, &mut info.monitorInfo) == 0 {
            return None;
        }
        let dc = CreateDCW(
            windows_sys::core::w!("DISPLAY"),
            info.szDevice.as_ptr(),
            null(),
            null(),
        );
        if dc.is_null() {
            return None;
        }
        let ok = GetICMProfileW(dc, &mut len, name.as_mut_ptr());
        DeleteDC(dc);
        if ok == 0 {
            return None;
        }
    }
    let end = name.iter().position(|&c| c == 0)?;
    let file = File::open(OsString::from_wide(&name[..end])).ok()?;
    let mut data = Vec::new();
    file.take(MAX_PROFILE as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    Transform::monitor(&data).ok().flatten()
}
