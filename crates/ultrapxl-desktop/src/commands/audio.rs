pub(crate) mod keys;
use super::{HWND, group, popup, wide};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Queue,
    Lyrics,
    Info,
    Equalizer,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    Prev,
    Next,
    Restart,
    Skip(i32),
    Seek,
    Volume,
    Mute,
    Level(i32),
    Rate(i32),
    Speed(u16),
    QuickEdit,
    EditSpeed,
    EditSkip,
    SavePreset(usize),
    DeletePreset(usize),
    PresetMenu,
    Shuffle,
    Repeat,
    Segment,
    ClearSegment,
    Remember,
    Bands([i8; 10]),
    FindTrack,
    ClearSearch,
    SavePlaylist,
    Show(Panel),
    Select(usize),
    Line(usize),
    Move(usize, isize),
    Add(bool),
    Eq(usize),
    Band(usize, i8),
    Preset(usize),
    Gain(u8),
    Spectrum,
    Output(usize),
    Fade(u8),
    Sleep(u16),
    Mixed,
    Mini,
    Menu,
    SkipSize(u16),
    Theme,
    Open,
    Full,
    Reveal,
    Clear,
    Settings,
}
pub const PRESETS: [(&str, [i8; 10]); 6] = [
    ("Flat", [0; 10]),
    ("Bass boost", [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
    ("Vocal clarity", [-3, -2, -1, 1, 3, 4, 3, 2, 0, -1]),
    ("Rock", [4, 3, 1, -1, -2, 0, 2, 3, 4, 4]),
    ("Acoustic", [3, 2, 1, 0, 2, 3, 2, 2, 3, 2]),
    ("Treble boost", [0, 0, 0, 0, 0, 1, 2, 3, 4, 5]),
];
pub const FREQ: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

pub struct MenuState {
    prefs: crate::prefs::Listening,
    devices: Vec<(String, String)>,
    device: String,
    shuffle: bool,
    dark: Option<bool>,
    sleep: bool,
    segment: bool,
    looping: bool,
}
impl MenuState {
    pub fn read(v: &crate::viewer::Viewer) -> Option<Self> {
        let a = v.audio.as_ref()?;
        Some(Self {
            prefs: a.prefs,
            devices: a.devices.clone(),
            device: a.device.clone(),
            shuffle: a.queue.shuffled,
            dark: v.contrast.is_none().then_some(v.dark),
            sleep: a.sleep.is_some(),
            segment: a.segment_start.is_some(),
            looping: a.segment_end.is_some(),
        })
    }
    pub fn show(&self, hwnd: HWND, x: i32, y: i32, scope: Action) -> Option<Action> {
        use Action::*;
        let p = self.prefs;
        // SAFETY: Local menu owns all submenus. No viewer borrow is held
        // while the modal loop dispatches playback notifications.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let mut actions = Vec::new();
            let mut item = |parent, label: &str, action, checked: bool| {
                let label = p.keys.label(action, label, "\t");
                actions.push(action);
                AppendMenuW(
                    parent,
                    MF_STRING | if checked { MF_CHECKED } else { 0 },
                    actions.len(),
                    wide(&label).as_ptr(),
                );
            };
            let presets = |eq, item: &mut dyn FnMut(_, &str, Action, bool)| {
                for (i, (name, bands)) in PRESETS.iter().enumerate() {
                    item(eq, name, Preset(i), *bands == p.bands)
                }
                let mut slots = Vec::new();
                for (i, slot) in p.presets().enumerate() {
                    slots.push(slot.map(|(name, bands)| {
                        let title = format!("{}. {}", i + 1, name.replace('&', "&&"));
                        item(eq, &title, Bands(bands), bands == p.bands);
                        title
                    }));
                }
                let save = group(eq, "Save current bands as");
                let mut delete = None;
                for (i, slot) in slots.into_iter().enumerate() {
                    if let Some(title) = slot {
                        item(save, &format!("Replace {title}…"), SavePreset(i), false);
                        item(
                            *delete.get_or_insert_with(|| group(eq, "Delete preset")),
                            &title,
                            DeletePreset(i),
                            false,
                        );
                    } else {
                        item(
                            save,
                            &format!("New preset {}…", i + 1),
                            SavePreset(i),
                            false,
                        );
                    }
                }
            };
            if scope == PresetMenu {
                presets(menu, &mut item);
                let result = popup::track(hwnd, menu, x, y, self.dark);
                return actions.get(result.checked_sub(1)? as usize).copied();
            }
            let rate = if scope == Speed(0) {
                menu
            } else {
                item(menu, "Open…\tCtrl+O", Open, false);
                item(menu, "Quick Edit…\tCtrl+Shift+E", QuickEdit, false);
                item(menu, "Show in folder", Reveal, false);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                item(menu, "Play queue", Show(Panel::Queue), false);
                let queue = group(menu, "Manage queue");
                item(queue, "Add track…", Add(false), false);
                item(queue, "Play next…", Add(true), false);
                item(queue, "Find track…", FindTrack, false);
                item(queue, "Save playlist…", SavePlaylist, false);
                item(queue, "Keep current only", Clear, false);
                item(queue, "Browse all media types on next open", Mixed, p.mixed);
                let play = group(menu, "Playback");
                item(play, "Shuffle", Shuffle, self.shuffle);
                item(
                    play,
                    ["Repeat off", "Repeat track", "Repeat queue"][p.repeat as usize],
                    Repeat,
                    p.repeat != 0,
                );
                let segment = if self.looping {
                    "Clear A–B repeat"
                } else if self.segment {
                    "Set repeat end (B)"
                } else {
                    "Set repeat start (A)"
                };
                item(play, segment, Segment, self.segment);
                if self.segment && !self.looping {
                    item(play, "Cancel repeat start", ClearSegment, false);
                }
                item(play, "Remember listening positions", Remember, p.remember);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                let eq = group(menu, "Equalizer");
                item(eq, "Adjust bands", Show(Panel::Equalizer), false);
                presets(eq, &mut item);
                let gain = group(menu, "ReplayGain");
                for (i, label) in ["Off", "Track", "Album"].into_iter().enumerate() {
                    item(gain, label, Gain(i as u8), p.gain as usize == i)
                }
                let output = group(menu, "Audio output");
                for (i, (name, label)) in self.devices.iter().enumerate() {
                    item(
                        output,
                        &label.replace('&', "&&"),
                        Output(i),
                        *name == self.device,
                    )
                }
                let fade = group(play, "Track transitions");
                for n in [0, 2, 4, 6, 8, 12] {
                    item(
                        fade,
                        &if n == 0 {
                            "Gapless".into()
                        } else {
                            format!("Crossfade {n} seconds")
                        },
                        Fade(n),
                        p.fade == n,
                    )
                }
                let skip = group(play, "Seek interval");
                let intervals = [1, 5, 10, 15, 30, 60];
                for n in intervals {
                    item(skip, &format!("{n} seconds"), SkipSize(n), p.skip == n)
                }
                if intervals.contains(&p.skip) {
                    item(skip, "Custom interval…", EditSkip, false);
                } else {
                    item(
                        skip,
                        &format!("Custom interval ({} s)…", p.skip),
                        EditSkip,
                        true,
                    );
                }
                let timer = group(play, "Sleep timer");
                item(timer, "Off", Sleep(0), !self.sleep);
                for n in [5, 10, 15, 30, 45, 60, 90, 120] {
                    item(timer, &format!("{n} minutes"), Sleep(n), false)
                }
                let rate = group(play, "Playback speed");
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                item(menu, "Lyrics", Show(Panel::Lyrics), false);
                item(menu, "Audio information", Show(Panel::Info), false);
                item(menu, "Spectrum", Spectrum, p.spectrum);
                let view = group(menu, "Window");
                item(view, "Mini player", Mini, false);
                item(view, "Fullscreen", Full, false);
                item(view, "Toggle theme", Theme, false);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                item(menu, "Settings and shortcuts…\tCtrl+,", Settings, false);
                rate
            };
            item(rate, "Slower by 0.05×", Rate(-5), false);
            item(rate, "Faster by 0.05×", Rate(5), false);
            let rates = [25, 50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];
            if rates.contains(&p.rate) {
                item(rate, "Custom speed…", EditSpeed, false);
            } else {
                item(
                    rate,
                    &format!("Custom speed ({}×)…", p.rate as f32 / 100.),
                    EditSpeed,
                    true,
                );
            }
            for n in rates {
                item(
                    rate,
                    &format!("{}×", n as f32 / 100.),
                    Speed(n),
                    p.rate == n,
                )
            }
            let result = popup::track(hwnd, menu, x, y, self.dark);
            actions.get(result.checked_sub(1)? as usize).copied()
        }
    }
}
