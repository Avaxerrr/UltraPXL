#![windows_subsystem = "windows"]
mod benchmark;
mod commands;
mod editor;
mod prefs;
mod render;
mod runtime;
mod settings;
mod shell;
mod ui;
mod viewer;
mod window;

fn main() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    // SAFETY: initialize the UI thread once and release its apartment after the event loop.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok();
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let bench = first.as_deref() == Some(std::ffi::OsStr::new("--benchmark"));
    let result = init.map_err(|e| e.to_string()).and_then(|()| {
        let result = if bench {
            benchmark::run(args)
        } else {
            window::run(first.into_iter().chain(args).map(Into::into).collect())
                .map_err(|e| e.to_string())
        };
        unsafe {
            CoUninitialize();
        }
        result
    });
    if let Err(error) = result {
        if bench {
            eprintln!("{error}");
            std::process::exit(1);
        }
        shell::warn(
            std::ptr::null_mut(),
            &format!("UltraPXL could not start.\n{error}"),
        );
    }
}
