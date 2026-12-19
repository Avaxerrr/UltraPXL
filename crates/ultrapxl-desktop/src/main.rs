#![windows_subsystem = "windows"]
mod commands;
mod prefs;
mod render;
mod runtime;
mod shell;
mod ui;
mod viewer;
mod window;

fn main() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    // SAFETY: initialize the UI thread once and release its apartment after the event loop.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok();
    let result = init.and_then(|()| {
        let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
        let result = window::run(path);
        unsafe {
            CoUninitialize();
        }
        result
    });
    if let Err(error) = result {
        shell::warn(
            std::ptr::null_mut(),
            &format!("UltraPXL could not start.\n{error}"),
        );
    }
}
