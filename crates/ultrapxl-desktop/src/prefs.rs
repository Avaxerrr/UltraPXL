//! Small, version-independent preferences. No file names are stored.
mod audio;
mod opening;
pub use opening::{Opening, Reuse};
mod positions;
use crate::commands::Shortcuts;
pub use audio::Listening;
pub use positions::Positions;
use std::{fs, path::PathBuf, time::Duration};
pub use ultrapxl_core::RawMode;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Date,
    Size,
    Type,
}

impl SortBy {
    pub const ALL: [Self; 4] = [Self::Name, Self::Date, Self::Size, Self::Type];
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Date => "Date modified",
            Self::Size => "File size",
            Self::Type => "File type",
        }
    }
}

pub const SLIDE_RANGE: std::ops::RangeInclusive<u32> = 250..=600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoHdr {
    #[default]
    Automatic,
    Off,
    Passthrough,
}
impl VideoHdr {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Off, Self::Passthrough];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Off => "Off",
            Self::Passthrough => "HDR passthrough",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Automatic => "auto",
            Self::Off => "off",
            Self::Passthrough => "passthrough",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AfterVideo {
    #[default]
    Stop,
    Next,
    RepeatFolder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptionStyle {
    #[default]
    Original,
    White,
    Yellow,
    Boxed,
}
impl CaptionStyle {
    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::White => "White outline",
            Self::Yellow => "Yellow outline",
            Self::Boxed => "White on black",
        }
    }
    pub const ALL: [Self; 4] = [Self::Original, Self::White, Self::Yellow, Self::Boxed];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionPrefs {
    pub size: u16,
    pub style: CaptionStyle,
}
impl Default for CaptionPrefs {
    fn default() -> Self {
        Self {
            size: 100,
            style: CaptionStyle::Original,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playback {
    pub software: bool,
    pub hdr: VideoHdr,
    pub captions: CaptionPrefs,
    pub volume: u8,
    pub muted: bool,
    pub rate: u16,
    pub skip: u16,
    pub precise: bool,
    pub autoplay: bool,
    pub remember: bool,
    pub after: AfterVideo,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            software: false,
            hdr: VideoHdr::default(),
            captions: CaptionPrefs::default(),
            volume: 80,
            muted: false,
            rate: 100,
            skip: 10,
            precise: false,
            autoplay: true,
            remember: false,
            after: AfterVideo::Stop,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Startup {
    #[default]
    Restore,
    Center,
    Maximized,
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub opening: Opening,
    pub playback: Playback,
    pub video_keys: crate::commands::shortcuts::VideoKeys,
    pub startup: Startup,
    pub listening: Listening,
    pub dark: bool,
    pub wheel: bool,
    pub raw_preview: bool,
    pub raw_cache: bool,
    pub raw_gpu: bool,
    pub raw_mode: RawMode,
    pub speed: BrowseSpeed,
    pub checkerboard: bool,
    pub keep_zoom: bool,
    pub topmost: bool,
    pub thumbnails: bool,
    pub show_memory: bool,
    pub slide_ms: u32,
    pub zoom_percent: u8,
    pub loop_slides: bool,
    pub follow_theme: bool,
    pub sort: SortBy,
    pub descending: bool,
    pub shortcuts: Shortcuts,
    pub bounds: Option<RECT>,
    pub maximized: bool,
}
pub(crate) fn portable() -> bool {
    static PORTABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PORTABLE.get_or_init(|| {
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("UltraPXL.portable").is_file())
    })
}
pub(crate) fn data_dir() -> Option<PathBuf> {
    if portable() {
        return Some(std::env::current_exe().ok()?.with_file_name("Data"));
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("UltraPXL"))
}
fn path() -> Option<PathBuf> {
    Some(data_dir()?.join("window.ini"))
}
pub(crate) fn system_dark() -> bool {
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
        Self {
            opening: Opening::load(),
            ..Self::parse(&text, system_dark())
        }
    }
    pub(crate) fn parse(text: &str, dark: bool) -> Self {
        let mut settings = Self {
            opening: Opening::default(),
            playback: Playback::default(),
            video_keys: Default::default(),
            startup: Startup::default(),
            listening: Listening::default(),
            dark,
            wheel: false,
            raw_preview: true,
            raw_cache: false,
            raw_gpu: false,
            raw_mode: RawMode::Performance,
            speed: BrowseSpeed::default(),
            checkerboard: false,
            keep_zoom: false,
            topmost: false,
            thumbnails: false,
            show_memory: false,
            slide_ms: 3500,
            zoom_percent: 20,
            loop_slides: false,
            follow_theme: true,
            sort: SortBy::default(),
            descending: false,
            shortcuts: Shortcuts::default(),
            bounds: None,
            maximized: false,
        };
        let mut follow = None;
        for line in text.lines() {
            match line.split_once('=') {
                Some(("startup", "center")) => settings.startup = Startup::Center,
                Some(("startup", "maximized")) => settings.startup = Startup::Maximized,
                Some((k, v)) if k.starts_with("video_key.") => {
                    settings.video_keys.read(&k[10..], v)
                }
                Some(("listening", v)) => {
                    settings.listening = Listening::parse(v).unwrap_or_default()
                }
                Some(("video_hdr", v)) => {
                    settings.playback.hdr = VideoHdr::ALL
                        .into_iter()
                        .find(|m| m.key() == v)
                        .unwrap_or_default();
                }
                Some(("video_software", v)) => settings.playback.software = v == "true",
                Some(("video_caption_size", v)) => {
                    if let Ok(size @ 50..=200) = v.parse() {
                        settings.playback.captions.size = size;
                    }
                }
                Some(("video_caption_style", v)) => {
                    if let Some(style) = CaptionStyle::ALL.into_iter().find(|s| s.name() == v) {
                        settings.playback.captions.style = style;
                    }
                }
                Some(("video_volume", v)) => {
                    if let Ok(volume @ 0..=100) = v.parse() {
                        settings.playback.volume = volume;
                    }
                }
                Some(("video_muted", v)) => settings.playback.muted = v == "true",
                Some(("video_skip", v)) => {
                    if let Ok(seconds @ 1..=999) = v.parse() {
                        settings.playback.skip = seconds;
                    }
                }
                Some(("video_autoplay", v)) => settings.playback.autoplay = v != "false",
                Some(("video_precise", v)) => settings.playback.precise = v == "true",
                Some(("video_rate", v)) => {
                    if let Ok(rate @ 25..=400) = v.parse() {
                        settings.playback.rate = rate;
                    }
                }
                Some(("video_remember", v)) => settings.playback.remember = v == "true",
                Some(("video_after", v)) => {
                    settings.playback.after = match v {
                        "next" => AfterVideo::Next,
                        "repeat" => AfterVideo::RepeatFolder,
                        _ => AfterVideo::Stop,
                    }
                }
                Some(("follow_theme", v)) => follow = Some(v == "true"),
                Some(("dark", v)) => {
                    settings.dark = v == "true";
                    settings.follow_theme = false;
                }
                Some(("loop_slides", v)) => settings.loop_slides = v == "true",
                Some(("raw_mode", v)) => {
                    settings.raw_mode = match v {
                        "performance" => RawMode::Performance,
                        "balanced" => RawMode::Balanced,
                        _ => RawMode::Efficient,
                    }
                }
                Some(("raw_cache", v)) => settings.raw_cache = v == "true",
                Some(("raw_gpu", v)) => settings.raw_gpu = v == "true",
                Some(("raw_preview", v)) => settings.raw_preview = v != "false",
                Some(("wheel", v)) => settings.wheel = v == "true",
                Some(("keep_zoom", v)) => settings.keep_zoom = v == "true",
                Some(("checkerboard", v)) => settings.checkerboard = v == "true",
                Some(("topmost", v)) => settings.topmost = v == "true",
                Some(("show_memory", v)) => settings.show_memory = v == "true",
                Some(("thumbnails", v)) => settings.thumbnails = v == "true",
                Some(("descending", v)) => settings.descending = v == "true",
                Some(("zoom_percent", v)) => {
                    settings.zoom_percent = v
                        .parse()
                        .ok()
                        .filter(|x| matches!(x, 10 | 20 | 40))
                        .unwrap_or(20)
                }
                Some(("slide_ms", v)) => {
                    if let Ok(ms) = v.parse()
                        && SLIDE_RANGE.contains(&ms)
                    {
                        settings.slide_ms = ms;
                    }
                }
                Some(("sort", v)) => {
                    settings.sort = SortBy::ALL
                        .into_iter()
                        .find(|mode| mode.label() == v)
                        .unwrap_or_default();
                }
                Some((k, v)) if k.starts_with("key.") => settings.shortcuts.read(&k[4..], v),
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
        if let Some(value) = follow {
            settings.follow_theme = value;
        }
        if settings.follow_theme {
            settings.dark = dark;
        }
        if settings.shortcuts.conflict().is_some() {
            settings.shortcuts = Shortcuts::default();
        }
        if settings.video_keys.conflict(&settings.shortcuts).is_some() {
            settings.video_keys = Default::default()
        }
        settings.playback.muted |= settings.playback.volume == 0;
        settings
    }
    fn serialize(&self, r: RECT) -> String {
        let mut text = format!(
            "dark={}\nwheel={}\nraw_preview={}\nraw_cache={}\nraw_gpu={}\nraw_mode={}\nbrowse_ms={}\nmaximized={}\nbounds={},{},{},{}\n",
            self.dark,
            self.wheel,
            self.raw_preview,
            self.raw_cache,
            self.raw_gpu,
            match self.raw_mode {
                RawMode::Efficient => "efficient",
                RawMode::Balanced => "balanced",
                RawMode::Performance => "performance",
            },
            self.speed.interval().as_millis(),
            self.maximized,
            r.left,
            r.top,
            r.right,
            r.bottom
        );
        text.push_str(&format!(
            "follow_theme={}\nloop_slides={}\n",
            self.follow_theme, self.loop_slides
        ));
        text.push_str(&format!("zoom_percent={}\n", self.zoom_percent));
        text.push_str(&format!(
            "checkerboard={}\ntopmost={}\nthumbnails={}\nslide_ms={}\nsort={}\ndescending={}\n",
            self.checkerboard,
            self.topmost,
            self.thumbnails,
            self.slide_ms,
            self.sort.label(),
            self.descending
        ));
        if self.show_memory {
            text.push_str("show_memory=true\n");
        }
        if self.keep_zoom {
            text.push_str("keep_zoom=true\n");
        }
        let playback = self.playback;
        if !playback.autoplay {
            text.push_str("video_autoplay=false\n");
        }
        if playback != Playback::default() {
            text.push_str(&format!(
                "video_hdr={}\nvideo_software={}\nvideo_caption_size={}\nvideo_caption_style={}\n",
                playback.hdr.key(),
                playback.software,
                playback.captions.size,
                playback.captions.style.name()
            ));
            let after = match playback.after {
                AfterVideo::Stop => "stop",
                AfterVideo::Next => "next",
                AfterVideo::RepeatFolder => "repeat",
            };
            text.push_str(&format!(
                "video_volume={}\nvideo_muted={}\nvideo_rate={}\nvideo_remember={}\nvideo_after={after}\nvideo_skip={}\nvideo_precise={}\n",
                playback.volume.min(100), playback.muted, playback.rate, playback.remember, playback.skip, playback.precise
            ));
        }
        if self.listening != Listening::default() {
            text.push_str(&format!("listening={}\n", self.listening.encode()));
        }
        match self.startup {
            Startup::Restore => {}
            Startup::Center => text.push_str("startup=center\n"),
            Startup::Maximized => text.push_str("startup=maximized\n"),
        }
        self.video_keys.write(&mut text);
        self.shortcuts.write(&mut text);
        text
    }
    pub fn save(mut self, initial_playback: Playback, initial_audio: Listening) {
        if let (Some(file), Some(r)) = (path(), self.bounds) {
            // A photo window often outlives both players. Preserve the
            // settings of each player that this window did not change.
            if let Ok(text) = fs::read_to_string(&file) {
                let latest = Self::parse(&text, self.dark);
                if self.playback == initial_playback {
                    self.playback = latest.playback;
                }
                if self.listening == initial_audio {
                    self.listening = latest.listening;
                }
            }
            let _ = fs::create_dir_all(file.parent().unwrap());
            let temp = file.with_extension(format!("{}.tmp", std::process::id()));
            if fs::write(&temp, self.serialize(r)).is_ok() && fs::rename(&temp, file).is_err() {
                let _ = fs::remove_file(temp);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_starts_at_eighty_percent_unless_a_profile_overrides_it() {
        let initial = Settings::parse("", true).playback;
        assert_eq!((initial.volume, initial.muted), (80, false));
        let muted = Settings::parse("video_volume=37\nvideo_muted=true", true);
        assert_eq!((muted.playback.volume, muted.playback.muted), (37, true));
        assert_eq!(
            Settings::parse(&muted.serialize(RECT::default()), false).playback,
            muted.playback
        );
    }

    #[test]
    fn playback_preferences_round_trip_and_reject_invalid_values() {
        let invalid = "video_volume=101\nvideo_rate=500\nvideo_muted=no\nvideo_remember=1\nvideo_after=bad\nvideo_skip=0\nvideo_skip=1000\nvideo_precise=1\nvideo_hdr=unsupported";
        assert_eq!(
            Settings::parse(invalid, false).playback,
            Playback::default()
        );
        for (hdr, after) in VideoHdr::ALL.into_iter().zip([
            AfterVideo::Next,
            AfterVideo::Stop,
            AfterVideo::RepeatFolder,
        ]) {
            let mut s = Settings::parse("", true);
            s.playback = Playback {
                software: true,
                hdr,
                captions: CaptionPrefs {
                    size: 125,
                    style: CaptionStyle::Boxed,
                },
                volume: 37,
                muted: false,
                rate: 167,
                skip: 42,
                precise: true,
                autoplay: false,
                remember: true,
                after,
            };
            assert_eq!(
                Settings::parse(&s.serialize(RECT::default()), false).playback,
                s.playback
            );
        }
        assert!(
            Settings::parse("video_volume=0\nvideo_muted=false", true)
                .playback
                .muted
        );
    }

    #[test]
    fn optional_media_preferences_upgrade_old_profiles() {
        let mut s = Settings::parse(
            "startup=maximized\nvideo_key.forward=Y\nlistening=40,0,150,2,0,1,0,1,7,0,0,0,0,0,0,0,0,0,0,1",
            true,
        );
        assert_eq!(s.startup, Startup::Maximized);
        assert_eq!(s.listening.volume, 40);
        assert!(s.listening.remember && s.listening.audible_scrub && s.playback.autoplay);
        assert_eq!(s.listening.scrub_ms, 90);
        assert_ne!(s.video_keys, Default::default());
        s.listening.audible_scrub = false;
        for ms in [0, 50, 90, 160] {
            s.listening.scrub_ms = ms;
            let restored = Settings::parse(&s.serialize(RECT::default()), false);
            assert_eq!(restored.startup, s.startup);
            assert_eq!(restored.video_keys, s.video_keys);
            assert_eq!(restored.listening, s.listening);
        }
    }
    #[test]
    fn existing_settings_keep_the_original_repeat_interval() {
        let old = Settings::parse("dark=false\nwheel=true\nmaximized=true\n", true);
        assert!(!old.dark && old.wheel && old.maximized && old.raw_preview);
        assert_eq!(old.speed.interval(), Duration::from_millis(65));
        for invalid in ["", "browse_ms=0", "browse_ms=9999", "browse_ms=bad"] {
            assert_eq!(Settings::parse(invalid, false).speed, BrowseSpeed::Fast);
        }
    }

    #[test]
    fn raw_mode_round_trips_independently_of_camera_previews() {
        assert!(!Settings::parse("", false).raw_gpu);
        let gpu = Settings::parse("raw_gpu=true", false);
        let read = Settings::parse(&gpu.serialize(RECT::default()), false);
        assert!(read.raw_gpu && !read.raw_cache);
        assert!(!Settings::parse("", false).raw_cache);
        let enabled = Settings::parse("raw_cache=true", false);
        assert!(Settings::parse(&enabled.serialize(RECT::default()), false).raw_cache);
        assert_eq!(Settings::parse("", false).raw_mode, RawMode::Performance);
        assert_eq!(
            Settings::parse("raw_mode=bad", false).raw_mode,
            RawMode::Efficient
        );
        for mode in [RawMode::Efficient, RawMode::Balanced, RawMode::Performance] {
            let mut s = Settings::parse("raw_preview=false", false);
            s.raw_mode = mode;
            let read = Settings::parse(&s.serialize(RECT::default()), false);
            assert_eq!(read.raw_mode, mode);
            assert!(!read.raw_preview);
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

    #[test]
    fn viewer_options_are_validated_and_round_trip() {
        for invalid in ["0", "249", "600001", "35s"] {
            let s = Settings::parse(&format!("slide_ms={invalid}\nsort=bad"), false);
            assert_eq!(s.slide_ms, 3500);
            assert_eq!(s.sort, SortBy::Name);
        }
        for sort in SortBy::ALL {
            let mut s = Settings::parse(
                "key.open=Ctrl+Shift+Z\nslide_ms=6750\ncheckerboard=true\nthumbnails=true\nraw_preview=false\ntopmost=true\ndescending=true",
                false,
            );
            s.sort = sort;
            s.keep_zoom = true;
            s.show_memory = true;
            let loaded = Settings::parse(&s.serialize(RECT::default()), true);
            assert!(!loaded.raw_preview && loaded.keep_zoom && loaded.show_memory);
            assert_eq!(loaded.slide_ms, 6750);
            assert_eq!(loaded.sort, sort);
            assert!(
                loaded.checkerboard && loaded.thumbnails && loaded.topmost && loaded.descending
            );
            assert_eq!(loaded.shortcuts, s.shortcuts);
            assert_ne!(loaded.shortcuts, Shortcuts::default());
        }
        let conflict = Settings::parse("key.open=Ctrl+C", false);
        assert_eq!(conflict.shortcuts, Shortcuts::default());
    }
}

#[test]
fn looping_is_optional_and_system_theme_tracks_changes_across_restarts() {
    let mut s = Settings::parse("", true);
    assert!(s.follow_theme && s.dark && !s.loop_slides);
    s.loop_slides = true;
    let restored = Settings::parse(&s.serialize(RECT::default()), false);
    assert!(!restored.dark && restored.follow_theme && restored.loop_slides);
    assert!(!Settings::parse("dark=false", true).dark);
}
