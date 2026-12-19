//! Small, version-independent preferences. No file history is stored.
use std::{fs, path::PathBuf};
use windows_sys::{
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
        System::Registry::*,
    },
    core::w,
};

pub struct Settings {
    pub dark: bool,
    pub wheel: bool,
    pub bounds: Option<RECT>,
    pub maximized: bool,
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("UltraPXL")
            .join("window.ini"),
    )
}
fn system_dark() -> bool {
    let mut n = 1u32;
    let mut size = 4;
    // SAFETY: the query accepts only a single DWORD in a four-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut n as *mut u32).cast(),
            &mut size,
        );
    }
    n == 0
}
impl Settings {
    pub fn load() -> Self {
        let mut settings = Self {
            dark: system_dark(),
            wheel: false,
            bounds: None,
            maximized: false,
        };
        let Some(s) = path().and_then(|p| fs::read_to_string(p).ok()) else {
            return settings;
        };
        for line in s.lines() {
            match line.split_once('=') {
                Some(("dark", v)) => settings.dark = v == "true",
                Some(("wheel", v)) => settings.wheel = v == "true",
                Some(("maximized", v)) => settings.maximized = v == "true",
                Some(("bounds", v)) => {
                    let coords = v
                        .split(',')
                        .filter_map(|x| x.parse::<i32>().ok())
                        .collect::<Vec<_>>();
                    if let &[left, top, right, bottom] = coords.as_slice() {
                        let r = RECT {
                            left,
                            top,
                            right,
                            bottom,
                        };
                        if (360..=32000).contains(&right.saturating_sub(left))
                            && (300..=32000).contains(&bottom.saturating_sub(top))
                            && !unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_null()
                        {
                            settings.bounds = Some(r);
                        }
                    }
                }
                _ => {}
            }
        }
        settings
    }
    pub fn save(&self) {
        if let (Some(file), Some(r)) = (path(), self.bounds) {
            let _ = fs::create_dir_all(file.parent().unwrap());
            let _ = fs::write(
                file,
                format!(
                    "dark={}\nwheel={}\nmaximized={}\nbounds={},{},{},{}\n",
                    self.dark, self.wheel, self.maximized, r.left, r.top, r.right, r.bottom
                ),
            );
        }
    }
}
