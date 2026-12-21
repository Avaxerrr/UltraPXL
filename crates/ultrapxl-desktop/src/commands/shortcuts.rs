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
    action("open", "Open image", Click(Open), VK_O, true, false),
    action("reload", "Reload file", Click(Retry), VK_F2, false, false),
    action("reveal", "Show in folder", Reveal, VK_E, true, false),
    action("info", "Image information", Info, VK_I, false, false),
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
    action("copy", "Copy image", Copy, VK_C, true, false),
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
        .chain([VK_OEM_COMMA])
}

pub(crate) fn key_label(key: u16) -> String {
    match key {
        VK_A..=VK_Z | VK_0..=VK_9 => (key as u8 as char).to_string(),
        VK_F2..=VK_F12 => format!("F{}", key - VK_F1 + 1),
        VK_OEM_COMMA => ",".into(),
        _ => "None".into(),
    }
}

impl Chord {
    fn label(self) -> String {
        let ctrl = if self.ctrl { "Ctrl+" } else { "" };
        let shift = if self.shift { "Shift+" } else { "" };
        format!("{ctrl}{shift}{}", key_label(self.key))
    }

    fn parse(text: &str) -> Option<Self> {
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
    fn lookup(&self, key: u16, ctrl: bool, shift: bool) -> Option<Command> {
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
    pub(super) fn menu_label(&self, command: Command, text: &str) -> String {
        if let Some(i) = ACTIONS.iter().position(|a| a.command == command)
            && self.0[i].key != 0
        {
            return format!("{text}\t{}", self.0[i].label());
        }
        text.to_owned()
    }
}

pub fn key(key: u16, bindings: &Shortcuts) -> Option<Command> {
    Some(match key {
        VK_ADD | VK_OEM_PLUS => Click(ZoomIn),
        VK_SUBTRACT | VK_OEM_MINUS => Click(ZoomOut),
        VK_PRIOR if down(VK_CONTROL) => Page(-1),
        VK_NEXT if down(VK_CONTROL) => Page(1),
        VK_LEFT | VK_PRIOR => Click(Previous),
        VK_RIGHT | VK_NEXT => Click(Next),
        VK_HOME => Home,
        VK_END => End,
        VK_ESCAPE => Escape,
        VK_DELETE => Click(Delete),
        VK_SPACE => Click(Play),
        VK_OEM_PERIOD => FrameStep,
        VK_F1 => Help,
        VK_APPS => Click(Menu),
        VK_F10 if down(VK_SHIFT) => Click(Menu),
        _ => return bindings.lookup(key, down(VK_CONTROL), down(VK_SHIFT)),
    })
}

pub fn help(bindings: &Shortcuts) -> String {
    let mut text = String::from(
        "Previous / next\tLeft / Right or Page Up / Down\nTIFF page / icon\tCtrl+Page Up / Down\nFirst / last\tHome / End\nZoom\tWheel or + / −\nSwap wheel action\tHold Ctrl\nPan\tDrag the image\nControls\tTab / Shift+Tab, Enter or Space\nLeave controls\tEsc\nStop / exit fullscreen\tEsc\nSlideshow\tSpace\nNext animation frame\t.\nProperties\tAlt+Enter\nMore options\tRight-click or Shift+F10\n\nCustomizable in Settings\n",
    );
    for (a, c) in ACTIONS.iter().zip(bindings.0) {
        let _ = writeln!(text, "{}\t{}", a.name, c.label());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(key(VK_RIGHT, &s), Some(Click(Next)));
        assert_eq!(key(VK_PRIOR, &s), Some(Click(Previous)));
        assert_eq!(key(VK_SPACE, &s), Some(Click(Play)));
        assert_eq!(key(VK_DELETE, &s), Some(Click(Delete)));
    }
}
