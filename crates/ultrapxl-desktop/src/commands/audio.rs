use super::{HWND, group, popup, wide};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Queue,
    Lyrics,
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
    Shuffle,
    Repeat,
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
        })
    }
    pub fn show(&self, hwnd: HWND, x: i32, y: i32, only_rate: bool) -> Option<Action> {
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
                actions.push(action);
                AppendMenuW(
                    parent,
                    MF_STRING | if checked { MF_CHECKED } else { 0 },
                    actions.len(),
                    wide(label).as_ptr(),
                );
            };
            let rate = if only_rate {
                menu
            } else {
                item(menu, "Open…\tCtrl+O", Open, false);
                item(menu, "Play queue\tQ", Show(Panel::Queue), false);
                let queue = group(menu, "Manage queue");
                item(queue, "Add track…", Add(false), false);
                item(queue, "Play next…", Add(true), false);
                item(queue, "Keep current only", Clear, false);
                item(queue, "Browse all media types on next open", Mixed, p.mixed);
                item(menu, "Shuffle\tS", Shuffle, self.shuffle);
                item(
                    menu,
                    ["Repeat off\tR", "Repeat track\tR", "Repeat queue\tR"][p.repeat as usize],
                    Repeat,
                    p.repeat != 0,
                );
                item(menu, "Lyrics\tL", Show(Panel::Lyrics), false);
                item(menu, "Spectrum\tV", Spectrum, p.spectrum);
                let eq = group(menu, "Equalizer");
                item(eq, "Adjust bands\tE", Show(Panel::Equalizer), false);
                for (i, (name, bands)) in PRESETS.iter().enumerate() {
                    item(eq, name, Preset(i), *bands == p.bands)
                }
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
                let fade = group(menu, "Track transitions");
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
                let skip = group(menu, "Seek interval");
                for n in [1, 5, 10, 15, 30, 60] {
                    item(skip, &format!("{n} seconds"), SkipSize(n), p.skip == n)
                }
                let timer = group(menu, "Sleep timer");
                item(timer, "Off", Sleep(0), !self.sleep);
                for n in [5, 10, 15, 30, 45, 60, 90, 120] {
                    item(timer, &format!("{n} minutes"), Sleep(n), false)
                }
                let rate = group(menu, "Playback speed");
                item(menu, "Mini player\tF8", Mini, false);
                item(menu, "Fullscreen\tF11", Full, false);
                item(menu, "Show in folder", Reveal, false);
                item(menu, "Toggle theme", Theme, false);
                item(menu, "Settings…", Settings, false);
                rate
            };
            item(rate, "Slower by 0.05×\t[", Rate(-5), false);
            item(rate, "Faster by 0.05×\t]", Rate(5), false);
            for n in [25, 50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400] {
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
