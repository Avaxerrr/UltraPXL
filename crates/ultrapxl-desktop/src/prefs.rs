//! Small, version-independent preferences. No file history is stored.
use std::{fs, path::PathBuf, time::Duration};
use windows_sys::{
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
        System::Registry::*,
    },
    core::w,
};

/// Minimum time between a successful draw and the next held-key step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowseSpeed {
    #[default]
    Fast = 65,
    Medium = 100,
    Slow = 150,
}

impl BrowseSpeed {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Medium, Self::Slow];

    pub fn interval(self) -> Duration {
        Duration::from_millis(self as u64)
    }
}

pub struct Settings {
    pub dark: bool,
    pub wheel: bool,
    pub speed: BrowseSpeed,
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
        let text = path()
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_default();
        Self::parse(&text, system_dark())
    }
    fn parse(text: &str, dark: bool) -> Self {
        let mut settings = Self {
            dark,
            wheel: false,
            speed: BrowseSpeed::default(),
            bounds: None,
            maximized: false,
        };
        for line in text.lines() {
            match line.split_once('=') {
                Some(("dark", v)) => settings.dark = v == "true",
                Some(("wheel", v)) => settings.wheel = v == "true",
                Some(("browse_ms", v)) => {
                    let ms = v.parse::<u128>().ok();
                    settings.speed = BrowseSpeed::ALL
                        .into_iter()
                        .find(|s| Some(s.interval().as_millis()) == ms)
                        .unwrap_or_default();
                }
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
    fn serialize(&self, r: RECT) -> String {
        format!(
            "dark={}\nwheel={}\nbrowse_ms={}\nmaximized={}\nbounds={},{},{},{}\n",
            self.dark,
            self.wheel,
            self.speed.interval().as_millis(),
            self.maximized,
            r.left,
            r.top,
            r.right,
            r.bottom
        )
    }
    pub fn save(&self) {
        if let (Some(file), Some(r)) = (path(), self.bounds) {
            let _ = fs::create_dir_all(file.parent().unwrap());
            let _ = fs::write(file, self.serialize(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_settings_keep_the_original_repeat_interval() {
        let old = Settings::parse("dark=false\nwheel=true\nmaximized=true\n", true);
        assert!(!old.dark && old.wheel && old.maximized);
        assert_eq!(old.speed.interval(), Duration::from_millis(65));
        for invalid in ["", "browse_ms=0", "browse_ms=9999", "browse_ms=bad"] {
            assert_eq!(Settings::parse(invalid, false).speed, BrowseSpeed::Fast);
        }
    }

    #[test]
    fn browse_speed_round_trips_in_window_settings() {
        for speed in BrowseSpeed::ALL {
            let mut settings = Settings::parse("", true);
            settings.speed = speed;
            let text = settings.serialize(RECT::default());
            assert_eq!(Settings::parse(&text, false).speed, speed);
        }
    }
}
