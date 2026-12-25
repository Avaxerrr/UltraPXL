//! One binding table for dispatch, the editor, persisted options and shortcut labels.
use super::{Command::*, *};
use std::fmt::Write;

pub(crate) struct Action {
    id: &'static str,
    pub name: &'static str,
    command: Command,
    default: Chord,
}

const fn action(
    id: &'static str,
    name: &'static str,
    command: Command,
    key: u16,
    ctrl: bool,
    shift: bool,
) -> Action {
    Action {
        id,
        name,
        command,
        default: Chord { key, ctrl, shift },
    }
}

pub(crate) const ACTIONS: &[Action] = &[
    action("open", "Open file", Click(Open), VK_O, true, false),
    action("edit", "Quick Edit", Click(Edit), VK_E, true, true),
    action("reload", "Reload file", Click(Retry), VK_F2, false, false),
    action("reveal", "Show in folder", Reveal, VK_E, true, false),
    action("info", "File information", Info, VK_I, false, false),
    action("compare", "Pin for comparison", Compare, VK_C, false, false),
    action(
        "histogram",
        "RGB and luma histogram",
        Histogram,
        VK_H,
        false,
        false,
    ),
    action("pixel", "Pixel readout", Pixel, VK_P, false, false),
    action("print", "Print", Print, VK_P, true, false),
    action("copy", "Copy image or frame", Copy, VK_C, true, false),
    action(
        "save_frame",
        "Save video frame",
        SaveFrame,
        VK_S,
        true,
        false,
    ),
    action("copy_path", "Copy file path", CopyPath, VK_C, true, true),
    action("fit", "Fit to window", Fit, VK_0, true, false),
    action("actual", "Actual pixels", Actual, VK_1, true, false),
    action("left", "Rotate left", Click(Left), VK_R, true, true),
    action("right", "Rotate right", Click(Right), VK_R, true, false),
    action("slideshow", "Slideshow", Click(Play), VK_F5, false, false),
    action(
        "animation",
        "Pause or resume animation",
        Animation,
        VK_A,
        false,
        false,
    ),
    action(
        "fullscreen",
        "Fullscreen",
        Click(Fullscreen),
        VK_F11,
        false,
        false,
    ),
    action(
        "thumbnails",
        "Thumbnail strip",
        Thumbnails,
        VK_T,
        false,
        false,
    ),
    action(
        "checkerboard",
        "Transparency grid",
        Checkerboard,
        VK_B,
        false,
        false,
    ),
    action("topmost", "Always on top", Topmost, VK_T, true, false),
    action(
        "settings",
        "Settings",
        Preferences,
        VK_OEM_COMMA,
        true,
        false,
    ),
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Chord {
    pub key: u16,
    pub ctrl: bool,
    pub shift: bool,
}

// Exclude modifiers, menu keys (including F10), navigation and destructive actions.
pub(crate) fn keys() -> impl Iterator<Item = u16> {
    [0].into_iter()
        .chain(VK_A..=VK_Z)
        .chain(VK_0..=VK_9)
        .chain((VK_F2..=VK_F12).filter(|k| *k != VK_F10))
        .chain([VK_OEM_COMMA, VK_OEM_4, VK_OEM_6])
}

pub(crate) fn key_label(key: u16) -> String {
    match key {
        VK_A..=VK_Z | VK_0..=VK_9 => (key as u8 as char).to_string(),
        VK_F2..=VK_F12 => format!("F{}", key - VK_F1 + 1),
        VK_OEM_COMMA => ",".into(),
        VK_OEM_4 => "[".into(),
        VK_OEM_6 => "]".into(),
        _ => "None".into(),
    }
}

impl Chord {
    pub(crate) fn label(self) -> String {
        let ctrl = if self.ctrl { "Ctrl+" } else { "" };
        let shift = if self.shift { "Shift+" } else { "" };
        format!("{ctrl}{shift}{}", key_label(self.key))
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text == "None" {
            return Some(Self::default());
        }
        let (ctrl, text) = text
            .strip_prefix("Ctrl+")
            .map_or((false, text), |s| (true, s));
        let (shift, text) = text
            .strip_prefix("Shift+")
            .map_or((false, text), |s| (true, s));
        let key = keys().find(|&k| k != 0 && key_label(k) == text)?;
        Some(Self { key, ctrl, shift })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcuts(pub(crate) [Chord; ACTIONS.len()]);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(std::array::from_fn(|i| ACTIONS[i].default))
    }
}

impl Shortcuts {
    pub fn read(&mut self, id: &str, value: &str) {
        if let Some(i) = ACTIONS.iter().position(|a| a.id == id)
            && let Some(chord) = Chord::parse(value)
        {
            self.0[i] = chord;
        }
    }
    pub fn write(&self, text: &mut String) {
        for (a, c) in ACTIONS.iter().zip(self.0) {
            if c != a.default {
                let _ = writeln!(text, "key.{}={}", a.id, c.label());
            }
        }
    }
    pub fn conflict(&self) -> Option<String> {
        for (i, c) in self.0.iter().enumerate() {
            if c.key != 0
                && let Some(j) = self.0[..i].iter().position(|b| b == c)
            {
                return Some(format!(
                    "{} is assigned to both {} and {}.",
                    c.label(),
                    ACTIONS[j].name,
                    ACTIONS[i].name
                ));
            }
        }
        None
    }
    pub(crate) fn lookup(&self, key: u16, ctrl: bool, shift: bool) -> Option<Command> {
        let key = match key {
            VK_NUMPAD0..=VK_NUMPAD9 => VK_0 + (key - VK_NUMPAD0),
            _ => key,
        };
        let i = self
            .0
            .iter()
            .position(|c| c.key != 0 && *c == Chord { key, ctrl, shift })?;
        Some(ACTIONS[i].command)
    }
    // Alternate Windows keys follow the defaults. Explicit assignments
    // always win, and removing or remapping a command removes its aliases.
    fn alias(&self, command: Command) -> Option<Command> {
        ACTIONS
            .iter()
            .zip(self.0)
            .any(|(a, c)| a.command == command && a.default == c)
            .then_some(command)
    }
    pub(super) fn menu_label(&self, command: Command, text: &str) -> String {
        if let Some(i) = ACTIONS.iter().position(|a| a.command == command)
            && self.0[i].key != 0
        {
            return format!("{text}\t{}", self.0[i].label());
        }
        text.to_owned()
    }
}

// Default keys identify the transport operations below. Time and rate
// deltas are resolved against the current movie on every key press.
pub(crate) const VIDEO: &[(&str, &str, u16)] = &[
    ("play", "Play / pause", VK_K),
    ("back", "Skip backward", VK_J),
    ("forward", "Skip forward", VK_L),
    ("mute", "Mute", VK_M),
    ("repeat", "Repeat video", VK_R),
    ("section", "A–B repeat", VK_Q),
    ("slower", "Slower", VK_OEM_4),
    ("faster", "Faster", VK_OEM_6),
    ("audio", "Cycle audio tracks", VK_D),
    ("subs", "Cycle subtitles", VK_S),
    ("earlier", "Subtitles earlier", VK_Z),
    ("later", "Subtitles later", VK_X),
    ("sound_earlier", "Audio earlier", VK_F3),
    ("sound_later", "Audio later", VK_F4),
    ("prev", "Previous chapter", VK_F6),
    ("next", "Next chapter", VK_F7),
    ("mini", "Mini player", VK_F8),
    ("decoder", "Switch decoder", VK_F9),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoKeys(pub [Chord; VIDEO.len()]);
impl Default for VideoKeys {
    fn default() -> Self {
        Self(std::array::from_fn(|i| Chord {
            key: VIDEO[i].2,
            ..Default::default()
        }))
    }
}
impl VideoKeys {
    pub fn read(&mut self, id: &str, value: &str) {
        if let Some(i) = VIDEO.iter().position(|item| item.0 == id)
            && let Some(c) = Chord::parse(value)
        {
            self.0[i] = c;
        }
    }
    pub fn write(&self, text: &mut String) {
        for ((id, _, _), (c, default)) in
            VIDEO.iter().zip(self.0.into_iter().zip(Self::default().0))
        {
            if c != default {
                let _ = writeln!(text, "video_key.{id}={}", c.label());
            }
        }
    }
    pub(super) fn menu_label(
        &self,
        cmd: Command,
        text: &str,
        skip: u16,
        viewer: &Shortcuts,
    ) -> String {
        if matches!(cmd, Video(_) | MiniPlayer)
            && !matches!(cmd, Video(Transport::Rate(_) | Transport::Toggle))
        {
            for (i, &(_, _, key)) in VIDEO.iter().enumerate() {
                if video_command(key, 100, skip) == Some(cmd) {
                    let c = self.0[i];
                    if self.resolve(c.key, c.ctrl, c.shift, viewer) == Some(key) {
                        return format!("{text}\t{}", c.label());
                    }
                    break;
                }
            }
        }
        viewer.menu_label(cmd, text)
    }
    pub fn conflict(&self, viewer: &Shortcuts) -> Option<String> {
        for (i, c) in self.0.iter().enumerate() {
            if c.key == 0 {
                continue;
            }
            if (c.ctrl || c.shift || c.key != VIDEO[i].2)
                && let Some(j) = viewer.0.iter().position(|v| v == c)
            {
                return Some(format!(
                    "{} already controls {} in the viewer.",
                    c.label(),
                    ACTIONS[j].name
                ));
            }
            if c.ctrl && !c.shift && matches!(c.key, VK_O | VK_OEM_COMMA) {
                return Some(format!("{} is reserved for Open or Settings.", c.label()));
            }
            if let Some(j) = self.0[..i].iter().position(|other| other == c) {
                return Some(format!(
                    "{} is assigned to both {} and {}.",
                    c.label(),
                    VIDEO[j].1,
                    VIDEO[i].1
                ));
            }
        }
        None
    }
    fn resolve(&self, k: u16, ctrl: bool, shift: bool, bindings: &Shortcuts) -> Option<u16> {
        let chord = Chord {
            key: k,
            ctrl,
            shift,
        };
        if let Some(i) = self.0.iter().position(|&c| c == chord && k != 0) {
            // Keep existing user-defined viewer overrides of factory keys.
            if VIDEO[i].2 == k && !ctrl && !shift && bindings.lookup(k, false, false).is_some() {
                return None;
            }
            return Some(VIDEO[i].2);
        }
        if ctrl
            || shift
            || VIDEO.iter().any(|v| v.2 == k)
            || bindings.lookup(k, false, false).is_some()
        {
            return None;
        }
        Some(k)
    }
}
pub fn video_key(
    k: u16,
    speed: u16,
    skip: u16,
    bindings: &Shortcuts,
    video: &VideoKeys,
) -> Option<Command> {
    let ctrl = down(VK_CONTROL);
    let shift = down(VK_SHIFT);
    if ctrl && matches!(k, VK_LEFT | VK_RIGHT) {
        return Some(Video(Transport::Skip(if k == VK_LEFT { -5 } else { 5 })));
    }
    let k = video.resolve(k, ctrl, shift, bindings)?;
    video_command(k, speed, skip)
}
fn video_command(k: u16, speed: u16, skip: u16) -> Option<Command> {
    use super::Transport::*;
    Some(Video(match k {
        VK_MEDIA_PLAY_PAUSE | VK_K | VK_SPACE => Toggle,
        VK_F6 => NextChapter(false),
        VK_F7 => NextChapter(true),
        VK_F8 => return Some(MiniPlayer),
        VK_F9 => ToggleDecoder,
        VK_Q => Segment,
        VK_Z | VK_X => Delay {
            subtitle: true,
            ms: if k == VK_Z { -50 } else { 50 },
        },
        VK_F3 | VK_F4 => Delay {
            subtitle: false,
            ms: if k == VK_F3 { -50 } else { 50 },
        },
        VK_J => Skip(-i32::from(skip)),
        VK_L => Skip(skip.into()),
        VK_UP => Volume(5),
        VK_DOWN => Volume(-5),
        VK_M => Mute,
        VK_R => Loop,
        VK_OEM_4 => Rate(speed.saturating_sub(25)),
        VK_OEM_6 => Rate(speed + 25),
        VK_OEM_COMMA => Frame(true),
        VK_OEM_PERIOD => Frame(false),
        VK_S => Cycle(true),
        VK_D => Cycle(false),
        VK_0..=VK_9 => Jump((k - VK_0) as u8 * 10),
        _ => return None,
    }))
}
pub fn key(
    key: u16,
    bindings: &Shortcuts,
    can_pan: bool,
    preserve_browse: bool,
) -> Option<Command> {
    let ctrl = down(VK_CONTROL);
    resolve(
        key,
        bindings,
        ctrl,
        down(VK_SHIFT),
        can_pan && (ctrl || !preserve_browse),
    )
}

fn resolve(key: u16, bindings: &Shortcuts, ctrl: bool, shift: bool, pan: bool) -> Option<Command> {
    Some(match key {
        VK_LEFT if pan => Pan(1, 0),
        VK_RIGHT if pan => Pan(-1, 0),
        VK_UP if pan => Pan(0, 1),
        VK_DOWN if pan => Pan(0, -1),
        VK_ADD | VK_OEM_PLUS => Click(ZoomIn),
        VK_SUBTRACT | VK_OEM_MINUS => Click(ZoomOut),
        VK_PRIOR if ctrl => Page(-1),
        VK_NEXT if ctrl => Page(1),
        VK_LEFT | VK_PRIOR => Click(Previous),
        VK_RIGHT | VK_NEXT => Click(Next),
        VK_HOME => Home,
        VK_END => End,
        VK_ESCAPE => Escape,
        VK_DELETE => Click(Delete),
        VK_SPACE => Click(Play),
        VK_OEM_PERIOD if ctrl && !shift => return bindings.alias(Click(Right)),
        VK_OEM_PERIOD if !ctrl => FrameStep,
        VK_F1 => Help,
        VK_APPS => Click(Menu),
        VK_F10 if shift => Click(Menu),
        _ => {
            return bindings
                .lookup(key, ctrl, shift)
                .or_else(|| match (key, ctrl, shift) {
                    (VK_O, true, true) => bindings.alias(Click(Open)),
                    (VK_I, true, false) => bindings.alias(Info),
                    (VK_RETURN | VK_F, false, false) => bindings.alias(Click(Fullscreen)),
                    _ => None,
                });
        }
    })
}

pub fn help(prefs: &Settings) -> String {
    let bindings = &prefs.shortcuts;
    let mut text = String::from(
        "Previous / next\tLeft / Right or Page Up / Down\nTIFF page / icon\tCtrl+Page Up / Down\nFirst / last\tHome / End\nZoom\tCtrl+wheel or + / −\nBrowse\tShift+wheel or mouse Back / Forward\nFit and center\tDouble-click photo\nPan zoomed photo\tDrag or arrows (Ctrl+arrows if locked)\nControls\tTab / Shift+Tab, Enter or Space\nLeave controls\tEsc\nStop / exit fullscreen\tEsc\nSlideshow on photos\tSpace\nNext animation frame\t.\nProperties\tAlt+Enter\nMore options\tRight-click or Shift+F10\n\nVideo\nZoom video\tCtrl+wheel or + / −\nPan zoomed video\tDrag the picture\nPlay / pause / replay\tSpace\nSkip interval\tRight-click skip to adjust\nMilliseconds\tClick elapsed time\nSpeed control\tClick the speed label\nSkip 5 seconds\tCtrl+Left / Right\nJump to 0–90%\t0–9\nVolume\tUp / Down or wheel\nPrevious / next frame\t, / .\n",
    );
    for (&(_, name, key), c) in VIDEO.iter().zip(prefs.video_keys.0) {
        let label = if prefs.video_keys.resolve(c.key, c.ctrl, c.shift, bindings) == Some(key) {
            c.label()
        } else {
            "None".into()
        };
        let _ = writeln!(text, "{name}\t{label}");
    }
    text.push_str("\nAudio\nPlay / pause\tSpace\nSeek\tLeft / Right\nPrevious / next\tCtrl+Left / Right\nVolume\tUp / Down\nSettings\tCtrl+,\nQuick Edit\tCtrl+Shift+E\n");
    for (a, c) in super::audio::keys::BINDINGS
        .iter()
        .zip(prefs.listening.keys.0)
    {
        let _ = writeln!(text, "{}\t{}", a.name, c.label());
    }
    text.push_str("\nViewer shortcuts\n");
    for (a, c) in ACTIONS.iter().zip(bindings.0) {
        let extra = match a.command {
            Info if resolve(VK_I, bindings, true, false, false) == Some(Info) && c == a.default => {
                " or Ctrl+I"
            }
            Click(Right) if c == a.default => " or Ctrl+.",
            Click(Fullscreen) if c == a.default => {
                if bindings.lookup(VK_F, false, false).is_none() {
                    " or F or Enter"
                } else {
                    " or Enter"
                }
            }
            _ => "",
        };
        let _ = writeln!(text, "{}\t{}{extra}", a.name, c.label());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_bindings_drive_transport_menu_and_help() {
        let s = Settings::parse("video_key.back=Shift+Y\nvideo_key.repeat=None", false);
        let keys = &s.video_keys;
        let viewer = &s.shortcuts;
        assert_eq!(keys.resolve(VK_J, false, false, viewer), None);
        let key = keys.resolve(VK_Y, false, true, viewer).unwrap();
        let cmd = video_command(key, 100, 31).unwrap();
        assert_eq!(cmd, Video(Transport::Skip(-31)));
        assert_eq!(keys.menu_label(cmd, "Back", 31, viewer), "Back\tShift+Y");
        assert_eq!(
            keys.menu_label(Video(Transport::Loop), "Repeat", 31, viewer),
            "Repeat"
        );
        assert!(help(&s).contains("Skip backward\tShift+Y"));
        let mut duplicate = *keys;
        for value in ["K", "Ctrl+C", "Ctrl+,"] {
            duplicate.read("back", value);
            assert!(duplicate.conflict(viewer).is_some());
        }
        let old = Settings::parse("key.info=J", true);
        assert_eq!(
            old.video_keys.resolve(VK_J, false, false, &old.shortcuts),
            None
        );
    }
    #[test]
    fn defaults_are_unique_and_fixed_actions_are_reserved() {
        let s = Shortcuts::default();
        assert!(s.conflict().is_none());
        for (a, c) in ACTIONS.iter().zip(s.0) {
            assert_eq!(Some(c), Chord::parse(&c.label()));
            assert_eq!(s.lookup(c.key, c.ctrl, c.shift), Some(a.command));
        }
        assert_eq!(s.lookup(VK_NUMPAD1, true, false), Some(Actual));
        for k in ["Ctrl+Left", "F1", "Shift+F10", "Del", "Space", "Ctrl+0x0"] {
            assert!(Chord::parse(k).is_none());
        }
        for code in keys() {
            for shift in [true, false] {
                for ctrl in [true, false] {
                    if code == 0 {
                        continue;
                    }
                    let c = Chord {
                        key: code,
                        shift,
                        ctrl,
                    };
                    assert_eq!(Chord::parse(&c.label()), Some(c));
                }
            }
        }
    }

    #[test]
    fn windows_aliases_respect_rebinding_and_pan_context() {
        let mut s = Shortcuts::default();
        for (code, ctrl, cmd) in [
            (VK_I, true, Info),
            (VK_RETURN, false, Click(Fullscreen)),
            (VK_F, false, Click(Fullscreen)),
            (VK_OEM_PERIOD, true, Click(Right)),
            (VK_OEM_PERIOD, false, FrameStep),
            (VK_0, true, Fit),
            (VK_1, true, Actual),
            (VK_OEM_PLUS, true, Click(ZoomIn)),
            (VK_OEM_MINUS, true, Click(ZoomOut)),
            (VK_NEXT, false, Click(Next)),
            (VK_PRIOR, true, Page(-1)),
        ] {
            assert_eq!(resolve(code, &s, ctrl, false, true), Some(cmd));
        }
        for (key, command) in [
            (VK_LEFT, Pan(1, 0)),
            (VK_RIGHT, Pan(-1, 0)),
            (VK_UP, Pan(0, 1)),
            (VK_DOWN, Pan(0, -1)),
        ] {
            assert_eq!(resolve(key, &s, false, false, true), Some(command));
        }
        s.read("pixel", "Ctrl+I");
        assert_eq!(resolve(VK_I, &s, true, false, false), Some(Pixel));
        s.read("fullscreen", "None");
        assert_eq!(resolve(VK_RETURN, &s, false, false, false), None);
        s.read("right", "F");
        assert_eq!(resolve(VK_F, &s, false, false, false), Some(Click(Right)));
        assert_eq!(resolve(VK_OEM_PERIOD, &s, true, false, false), None);
    }

    #[test]
    fn rebind_disable_and_restore_navigation_without_duplicates() {
        let mut s = Shortcuts::default();
        s.read("open", "Ctrl+C");
        assert!(s.conflict().is_some());
        s.read("copy", "None");
        assert!(s.conflict().is_none());
        assert_eq!(s.menu_label(Copy, "Copy"), "Copy");
        assert_eq!(s.lookup(VK_O, true, false), None);
        assert_eq!(s.lookup(VK_C, true, false), Some(Click(Open)));
        assert_eq!(s.menu_label(Click(Open), "Open"), "Open\tCtrl+C");
        assert_eq!(
            resolve(VK_RIGHT, &s, false, false, false),
            Some(Click(Next))
        );
        assert_eq!(
            resolve(VK_PRIOR, &s, false, false, false),
            Some(Click(Previous))
        );
        assert_eq!(
            resolve(VK_SPACE, &s, false, false, false),
            Some(Click(Play))
        );
        assert_eq!(
            resolve(VK_DELETE, &s, false, false, false),
            Some(Click(Delete))
        );
    }
}
