mod about;
pub mod audio;
mod guide;
mod popup;
pub(crate) mod shortcuts;
use crate::{
    prefs::{AfterVideo, BrowseSpeed, Settings},
    shell::wide,
    ui::Button::{self, *},
    viewer::Viewer,
};
pub use about::show_about;
pub use guide::show_help;
pub use shortcuts::{Shortcuts, key};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Toggle,
    Skip(i32),
    Chapter(usize),
    NextChapter(bool),
    Segment,
    ClearSegment,
    Delay { subtitle: bool, ms: i32 },
    Style(crate::prefs::CaptionStyle),
    CaptionSize(u16),
    Software(bool),
    ToggleDecoder,
    Jump(u8),
    Volume(i16),
    SetVolume(u8),
    Mute,
    Rate(u16),
    Loop,
    Track(bool, u64),
    Cycle(bool),
    Frame(bool),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoAspect {
    #[default]
    Original,
    Wide,
    Classic,
    Square,
    Cinema,
}
impl VideoAspect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Wide => "16:9",
            Self::Classic => "4:3",
            Self::Square => "1:1",
            Self::Cinema => "2.39:1",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Aspect(VideoAspect),
    SaveFrame,
    Video(Transport),
    VideoEnd(AfterVideo),
    SkipOptions,
    MiniPlayer,
    SetSkip(u16),
    RememberPositions,
    Click(Button),
    Page(i32),
    Pan(i8, i8),
    Fit,
    Actual,
    Home,
    End,
    Escape,
    Copy,
    CopyPath,
    CopyAlpha,
    HighPrecision,
    OpenWith,
    Wallpaper,
    Reveal,
    Properties,
    Theme,
    Wheel,
    Speed(BrowseSpeed),
    Help,
    About,
    Info,
    Compare,
    Histogram,
    Pixel,
    KeepZoom,
    Print,
    Preferences,
    Animation,
    FrameStep,
    LoopSlides,
    SystemTheme,
    Topmost,
    Checkerboard,
    Thumbnails,
    Memory,
    LoadSub,
}

pub fn down(key: u16) -> bool {
    // SAFETY: querying the keyboard state in the message loop.
    unsafe { GetKeyState(key.into()) < 0 }
}

pub struct Options {
    movie: Option<crate::viewer::VideoStatus>,
    ready: bool,
    can_play: bool,
    precision_available: bool,
    precision_active: bool,
    playing: bool,
    dark: bool,
    high_contrast: bool,
    prefs: Settings,
    animated: bool,
    paused: bool,
    info: bool,
    compare: bool,
    histogram: bool,
    pixel: bool,
    speed: BrowseSpeed,
    fullscreen: bool,
    mini: bool,
    selected: bool,
    page: Option<ultrapxl_image::Page>,
}

// Submenus share the parent's command IDs in TrackPopupMenu.
fn speed_menu(current: BrowseSpeed, commands: &mut Vec<Command>) -> HMENU {
    // SAFETY: the caller owns the returned menu. AppendMenuW copies its label.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        for speed in BrowseSpeed::ALL {
            let name = match speed {
                BrowseSpeed::Fast => "Fast",
                BrowseSpeed::Medium => "Medium",
                BrowseSpeed::Slow => "Slow",
            };
            let label = wide(format!("{name}\t{} ms", speed.interval().as_millis()));
            commands.push(Command::Speed(speed));
            AppendMenuW(menu, MF_STRING, commands.len(), label.as_ptr());
            if speed == current {
                let id = commands.len() as u32;
                CheckMenuRadioItem(menu, id, id, id, MF_BYCOMMAND);
            }
        }
        menu
    }
}

// The parent owns successfully attached submenus. On failure, keep
// commands reachable in the parent instead of leaking a native handle.
fn group(parent: HMENU, label: &str) -> HMENU {
    // SAFETY: all menus live until the parent popup returns.
    unsafe {
        let child = CreatePopupMenu();
        if child.is_null() {
            return parent;
        }
        if AppendMenuW(parent, MF_POPUP, child as usize, wide(label).as_ptr()) == 0 {
            DestroyMenu(child);
            return parent;
        }
        child
    }
}

impl Options {
    pub fn from(v: &Viewer, prefs: &Settings) -> Self {
        Self {
            movie: v.video().cloned(),
            ready: v.can_interact(),
            precision_active: v.precision.active(),
            precision_available: v.can_interact()
                && !v.comparing()
                && !v.animation_state().0
                && v.displayed()
                    .is_some_and(|(_, p)| crate::runtime::precision::Inspection::supports(p)),
            can_play: v.can_interact() && v.gallery.len() > 1,
            playing: v.playing,
            dark: v.dark,
            high_contrast: v.contrast.is_some(),
            prefs: *prefs,
            animated: v.animation_state().0,
            paused: v.animation_state().1,
            info: v.model().info,
            compare: v.comparing(),
            histogram: v.histogram_enabled(),
            pixel: v.readout(),
            speed: v.speed,
            fullscreen: v.fullscreen,
            mini: v.mini,
            selected: v.gallery.current().is_some(),
            page: v.page(),
        }
    }
    pub fn popup(&self, hwnd: HWND, x: i32, y: i32, transport: bool) -> Option<Command> {
        use Command::*;
        // SAFETY: the menu is owned locally until TrackPopupMenu returns.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let mut cmds = Vec::new();
            let speeds = if transport {
                std::ptr::null_mut()
            } else {
                speed_menu(self.speed, &mut cmds)
            };
            let mut item = |parent, label: &str, cmd, enabled: bool, checked: bool| {
                cmds.push(cmd);
                let flags = MF_STRING
                    | if enabled { 0 } else { MF_GRAYED }
                    | if checked { MF_CHECKED } else { 0 };
                AppendMenuW(
                    parent,
                    flags,
                    cmds.len(),
                    wide(self.prefs.shortcuts.menu_label(cmd, label)).as_ptr(),
                );
            };
            let sep = |parent| {
                AppendMenuW(parent, MF_SEPARATOR, 0, std::ptr::null());
            };
            let ok = self.ready;
            let file_ok = ok || self.movie.is_some();
            if let Some(s) = &self.movie {
                let player = if transport {
                    menu
                } else {
                    group(menu, "&Video")
                };
                item(
                    player,
                    if s.paused || s.ended {
                        "Play\tSpace"
                    } else {
                        "Pause\tSpace"
                    },
                    Video(Transport::Toggle),
                    s.ready,
                    false,
                );
                item(
                    player,
                    &format!("Back {} s\tJ", s.skip),
                    Video(Transport::Skip(-i32::from(s.skip))),
                    s.ready,
                    false,
                );
                item(
                    player,
                    &format!("Forward {} s\tL", s.skip),
                    Video(Transport::Skip(s.skip.into())),
                    s.ready,
                    false,
                );
                item(
                    player,
                    "Previous frame\t,",
                    Video(Transport::Frame(true)),
                    s.ready,
                    false,
                );
                item(
                    player,
                    "Next frame\t.",
                    Video(Transport::Frame(false)),
                    s.ready,
                    false,
                );
                item(
                    player,
                    "Loop video\tR",
                    Video(Transport::Loop),
                    true,
                    s.looping,
                );
                let range = group(player, "A–B repeat");
                let action = if s.segment_end.is_some() {
                    "Stop repeating"
                } else if s.segment_start.is_some() {
                    "Set end (B)"
                } else {
                    "Set start (A)"
                };
                item(
                    range,
                    &format!("{action}\tQ"),
                    Video(Transport::Segment),
                    s.ready && s.duration > 0.,
                    false,
                );
                if let Some(a) = s.segment_start {
                    let end = s
                        .segment_end
                        .map_or_else(|| "…".into(), |b| format!("{b:.3}"));
                    item(
                        range,
                        &format!("Clear   {a:.3} – {end} s"),
                        Video(Transport::ClearSegment),
                        true,
                        false,
                    );
                }
                if !s.chapters.is_empty() {
                    let chapters = group(player, "Chapters");
                    item(
                        chapters,
                        "Previous chapter\tF6",
                        Video(Transport::NextChapter(false)),
                        s.near_chapter(false).is_some(),
                        false,
                    );
                    item(
                        chapters,
                        "Next chapter\tF7",
                        Video(Transport::NextChapter(true)),
                        s.near_chapter(true).is_some(),
                        false,
                    );
                    sep(chapters);
                    let current = s.current_chapter();
                    for (page, chunk) in s.chapters.chunks(20).enumerate() {
                        let start = page * 20;
                        let list = if s.chapters.len() > 20 {
                            group(chapters, &format!("{}–{}", start + 1, start + chunk.len()))
                        } else {
                            chapters
                        };
                        for (row, c) in chunk.iter().enumerate() {
                            let index = start + row;
                            let name = c.title.replace('&', "&&");
                            let label = format!(
                                "{}. {}\t{}",
                                index + 1,
                                name,
                                crate::ui::video_time(c.time)
                            );
                            item(
                                list,
                                &label,
                                Video(Transport::Chapter(index)),
                                s.ready,
                                Some(index) == current,
                            );
                        }
                    }
                }
                let next = group(player, "After playback");
                for (mode, name) in [
                    (AfterVideo::Stop, "Stop"),
                    (AfterVideo::Next, "Play next video"),
                    (AfterVideo::RepeatFolder, "Repeat videos in folder"),
                ] {
                    item(
                        next,
                        name,
                        VideoEnd(mode),
                        true,
                        self.prefs.playback.after == mode,
                    );
                }
                item(
                    player,
                    "Remember playback positions",
                    RememberPositions,
                    true,
                    self.prefs.playback.remember,
                );
                item(
                    player,
                    &format!("Skip interval…\t{} s", s.skip),
                    SkipOptions,
                    true,
                    false,
                );
                item(player, "Show milliseconds", Click(Clock), true, s.precise);
                let rate = group(player, "Playback speed");
                item(rate, "Adjust speed…", Click(Rate), true, false);
                for n in [25, 50, 75, 100, 125, 150, 175, 200, 250, 300, 400] {
                    item(
                        rate,
                        &format!("{}×", n as f32 / 100.),
                        Video(Transport::Rate(n)),
                        true,
                        s.speed == n,
                    );
                }
                item(
                    player,
                    "Mute\tM",
                    Video(Transport::Mute),
                    s.audio(),
                    s.sound.muted,
                );
                item(
                    player,
                    "Volume up\tUp",
                    Video(Transport::Volume(5)),
                    s.audio(),
                    false,
                );
                item(
                    player,
                    "Volume down\tDown",
                    Video(Transport::Volume(-5)),
                    s.audio(),
                    false,
                );
                for sub in [false, true] {
                    let tracks = group(player, if sub { "Subtitles" } else { "Audio track" });
                    if sub {
                        item(tracks, "Load subtitles…", LoadSub, s.ready, false);
                        let sizes = group(tracks, "Text size");
                        for size in [50, 75, 90, 100, 110, 125, 150, 175, 200] {
                            item(
                                sizes,
                                &format!("{size}%"),
                                Video(Transport::CaptionSize(size)),
                                true,
                                s.caption_prefs.size == size,
                            );
                        }
                        let style = group(tracks, "Text appearance");
                        for look in crate::prefs::CaptionStyle::ALL {
                            item(
                                style,
                                look.name(),
                                Video(Transport::Style(look)),
                                true,
                                s.caption_prefs.style == look,
                            );
                        }
                    }
                    let delay = if sub { s.subtitle_delay } else { s.audio_delay };
                    let timing = group(tracks, &format!("Timing   {delay:+} ms"));
                    for ms in [-1000i32, -500, -50, 0, 50, 500, 1000] {
                        let mut name = if ms == 0 {
                            "Reset timing".into()
                        } else {
                            format!(
                                "{} {} ms",
                                if ms < 0 { "Earlier" } else { "Later" },
                                ms.abs()
                            )
                        };
                        if ms.abs() == 50 {
                            name.push_str(match (sub, ms < 0) {
                                (true, true) => "\tZ",
                                (true, false) => "\tX",
                                (false, true) => "\tF3",
                                (false, false) => "\tF4",
                            });
                        }
                        item(
                            timing,
                            &name,
                            Video(Transport::Delay { subtitle: sub, ms }),
                            true,
                            false,
                        );
                    }
                    sep(tracks);
                    item(
                        tracks,
                        "Off",
                        Video(Transport::Track(sub, 0)),
                        true,
                        !s.tracks.iter().any(|t| t.subtitles == sub && t.selected),
                    );
                    for t in s.tracks.iter().filter(|t| t.subtitles == sub) {
                        item(
                            tracks,
                            &t.name.replace('&', "&&"),
                            Video(Transport::Track(sub, t.id)),
                            true,
                            t.selected,
                        );
                    }
                }
                item(
                    player,
                    "Picture in picture\tF8",
                    MiniPlayer,
                    s.ready || self.mini,
                    self.mini,
                );
                let decoder = group(player, "Video decoder");
                item(
                    decoder,
                    "Automatic (hardware when available)",
                    Video(Transport::Software(false)),
                    s.ready,
                    !s.software,
                );
                item(
                    decoder,
                    "Software only",
                    Video(Transport::Software(true)),
                    s.ready,
                    s.software,
                );
                sep(player);
                let picture = group(player, "Picture");
                item(
                    picture,
                    "Zoom in\t+",
                    Click(ZoomIn),
                    s.ready && s.zoom < 12.,
                    false,
                );
                item(
                    picture,
                    "Zoom out\t−",
                    Click(ZoomOut),
                    s.ready && s.zoom > -8.,
                    false,
                );
                item(picture, "Fit and center", Fit, s.ready, false);
                item(picture, "Actual pixels", Actual, s.ready, false);
                sep(picture);
                item(picture, "Rotate left", Click(Left), s.ready, false);
                item(picture, "Rotate right", Click(Right), s.ready, false);
                let aspect = group(picture, "Aspect ratio");
                for ratio in [
                    VideoAspect::Original,
                    VideoAspect::Wide,
                    VideoAspect::Classic,
                    VideoAspect::Square,
                    VideoAspect::Cinema,
                ] {
                    item(
                        aspect,
                        ratio.label(),
                        Aspect(ratio),
                        s.ready,
                        s.aspect == ratio,
                    );
                }
                item(player, "Copy video frame", Copy, s.ready, false);
                item(player, "Save video frame…", SaveFrame, s.ready, false);
                if transport {
                    let chosen =
                        popup::track(hwnd, menu, x, y, (!self.high_contrast).then_some(self.dark));
                    return cmds.get((chosen as usize).wrapping_sub(1)).copied();
                }
                sep(menu);
            }
            item(menu, "&Open file…", Click(Open), true, false);
            item(menu, "Reload file", Click(Retry), self.selected, false);
            item(menu, "Show in &folder", Reveal, file_ok, false);
            let file = group(menu, "&File actions");
            item(file, "Open with…", OpenWith, file_ok, false);
            item(file, "Properties\tAlt+Enter", Properties, file_ok, false);
            item(file, "Set as desktop wallpaper…", Wallpaper, ok, false);
            item(file, "Print…", Print, ok, false);
            sep(file);
            item(file, "Copy with transparency", CopyAlpha, ok, false);
            item(file, "Copy file path", CopyPath, file_ok, false);
            sep(file);
            item(file, "Move to Recycle Bin…\tDel", Click(Delete), ok, false);
            if self.movie.is_none() {
                item(menu, "&Copy image", Copy, ok, false);
            }
            sep(menu);
            let picture_ok = ok || self.movie.as_ref().is_some_and(|s| s.ready);
            item(menu, "Fit to window", Fit, picture_ok, false);
            item(menu, "Actual pixels", Actual, picture_ok, false);
            if let Some(page) = self.page {
                let kind = if page.icon { "icon" } else { "page" };
                item(
                    menu,
                    &format!("Previous {kind}\tCtrl+Page Up"),
                    Page(-1),
                    page.index > 0,
                    false,
                );
                item(
                    menu,
                    &format!("Next {kind}\tCtrl+Page Down"),
                    Page(1),
                    page.index + 1 < page.count,
                    false,
                );
            }
            item(
                menu,
                if self.movie.is_some() {
                    "Video &information"
                } else {
                    "Image &information"
                },
                Info,
                file_ok || self.info,
                self.info,
            );
            let inspect = group(menu, "I&nspect");
            if self.precision_available || self.precision_active {
                item(
                    inspect,
                    "High precision on HDR display",
                    HighPrecision,
                    true,
                    self.precision_active,
                );
            }
            item(
                inspect,
                if self.compare {
                    "Close comparison"
                } else {
                    "Pin on left for comparison"
                },
                Compare,
                ok || self.compare,
                self.compare,
            );
            item(
                inspect,
                "Pixel readout",
                Pixel,
                ok || self.pixel,
                self.pixel,
            );
            item(
                inspect,
                "RGB and luma histogram",
                Histogram,
                ok || self.histogram,
                self.histogram,
            );
            item(
                inspect,
                "Keep zoom and pan while browsing",
                KeepZoom,
                true,
                self.prefs.keep_zoom,
            );
            item(
                inspect,
                "Transparency grid",
                Checkerboard,
                true,
                self.prefs.checkerboard,
            );
            sep(inspect);
            item(inspect, "Rotate left", Click(Left), picture_ok, false);
            item(inspect, "Rotate right", Click(Right), picture_ok, false);
            item(
                menu,
                "Thumbnail strip",
                Thumbnails,
                true,
                self.prefs.thumbnails,
            );
            item(menu, "Fullscreen", Click(Fullscreen), true, self.fullscreen);
            sep(menu);
            let play = group(menu, "&Playback");
            item(
                play,
                if self.playing {
                    "Stop slideshow"
                } else {
                    "Slideshow"
                },
                Click(Play),
                self.can_play || self.playing,
                false,
            );
            item(
                play,
                "Loop slideshow",
                LoopSlides,
                true,
                self.prefs.loop_slides,
            );
            if self.animated {
                sep(play);
                item(
                    play,
                    if self.paused {
                        "Resume or replay animation"
                    } else {
                        "Pause animation"
                    },
                    Animation,
                    ok,
                    false,
                );
                item(play, "Next animation frame\t.", FrameStep, ok, false);
            }
            let view = group(menu, "&Window and input");
            item(view, "Show RAM usage", Memory, true, self.prefs.show_memory);
            item(view, "Always on top", Topmost, true, self.prefs.topmost);
            item(
                view,
                "Follow Windows theme",
                SystemTheme,
                true,
                self.prefs.follow_theme,
            );
            item(view, "Dark theme", Theme, true, self.dark);
            item(view, "Wheel changes images", Wheel, true, self.prefs.wheel);
            if !speeds.is_null()
                && AppendMenuW(
                    view,
                    MF_POPUP,
                    speeds as usize,
                    wide("Speed when holding arrow keys").as_ptr(),
                ) == 0
            {
                DestroyMenu(speeds);
            }
            item(menu, "&Settings…", Preferences, true, false);
            item(menu, "Keyboard shortcuts\tF1", Help, true, false);
            item(
                menu,
                concat!("&About UltraPXL\t", env!("CARGO_PKG_VERSION")),
                About,
                true,
                false,
            );
            let chosen = popup::track(hwnd, menu, x, y, (!self.high_contrast).then_some(self.dark));
            cmds.get((chosen as usize).wrapping_sub(1)).copied()
        }
    }
}

#[test]
fn speed_menu_dispatches_each_interval_and_marks_only_the_current_speed() {
    let mut commands = vec![Command::Wheel];
    let menu = speed_menu(BrowseSpeed::Medium, &mut commands);
    assert!(!menu.is_null());
    // SAFETY: inspect our own unshown popup, then release it.
    unsafe {
        assert_eq!(GetMenuItemCount(menu), 3);
        for (position, speed) in BrowseSpeed::ALL.into_iter().enumerate() {
            let id = GetMenuItemID(menu, position as i32);
            assert!(matches!(commands[id as usize - 1], Command::Speed(s) if s == speed));
            let checked = GetMenuState(menu, id, MF_BYCOMMAND) & MF_CHECKED != 0;
            assert_eq!(checked, speed == BrowseSpeed::Medium);
        }
        DestroyMenu(menu);
    }
}
