//! Audio shortcuts are editable alongside photo shortcuts. Identical chords
//! in the two contexts are independent, including Ctrl+S and Ctrl+R.
use super::{
    Action::{self, *},
    Panel,
};
use crate::commands::shortcuts::Chord;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(crate) struct Binding {
    id: &'static str,
    pub name: &'static str,
    action: Action,
    default: Chord,
}

const fn bind(
    id: &'static str,
    name: &'static str,
    action: Action,
    key: u16,
    ctrl: bool,
) -> Binding {
    Binding {
        id,
        name,
        action,
        default: Chord {
            key,
            ctrl,
            shift: false,
        },
    }
}

pub(crate) const BINDINGS: &[Binding] = &[
    bind("play", "Audio play / pause", Toggle, VK_K, false),
    bind("prev", "Audio previous track", Prev, VK_P, false),
    bind("next", "Audio next track", Next, VK_N, false),
    bind("restart", "Audio restart", Restart, VK_0, false),
    bind("mute", "Audio mute", Mute, VK_M, false),
    bind("shuffle", "Audio shuffle", Shuffle, VK_S, false),
    bind("repeat", "Audio repeat", Repeat, VK_R, false),
    bind("segment", "Audio A–B repeat", Segment, VK_B, false),
    bind("queue", "Audio queue", Show(Panel::Queue), VK_Q, false),
    bind("find", "Audio find track", FindTrack, VK_F, true),
    bind("save", "Audio save playlist", SavePlaylist, VK_S, true),
    bind("lyrics", "Audio lyrics", Show(Panel::Lyrics), VK_L, false),
    bind("eq", "Audio equalizer", Show(Panel::Equalizer), VK_E, false),
    bind("spectrum", "Audio spectrum", Spectrum, VK_V, false),
    bind("mini", "Audio mini player", Mini, VK_F8, false),
    bind("full", "Audio fullscreen", Full, VK_F11, false),
    bind("slower", "Audio slower", Rate(-5), VK_OEM_4, false),
    bind("faster", "Audio faster", Rate(5), VK_OEM_6, false),
    bind("speed", "Audio custom speed", EditSpeed, VK_R, true),
    bind("info", "Audio information", Show(Panel::Info), VK_I, false),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Keys(pub [Chord; BINDINGS.len()]);

impl Default for Keys {
    fn default() -> Self {
        Self(std::array::from_fn(|i| BINDINGS[i].default))
    }
}

impl Keys {
    pub fn conflict(&self) -> Option<String> {
        for (i, c) in self.0.iter().enumerate() {
            if c.key == 0 {
                continue;
            }
            if c.ctrl && c.shift && c.key == VK_E {
                return Some("Ctrl+Shift+E opens Quick Edit.".into());
            }
            if c.ctrl && !c.shift && matches!(c.key, VK_O | VK_OEM_COMMA) {
                return Some(format!("{} is reserved for Open or Settings.", c.label()));
            }
            if let Some(j) = self.0[..i].iter().position(|other| other == c) {
                return Some(format!(
                    "{} is assigned to both {} and {}.",
                    c.label(),
                    BINDINGS[j].name,
                    BINDINGS[i].name
                ));
            }
        }
        None
    }

    pub fn lookup(&self, key: u16, ctrl: bool, shift: bool) -> Option<Action> {
        let key = match key {
            VK_NUMPAD0..=VK_NUMPAD9 => VK_0 + key - VK_NUMPAD0,
            _ => key,
        };
        self.0
            .iter()
            .position(|&c| key != 0 && c == Chord { key, ctrl, shift })
            .map(|i| BINDINGS[i].action)
    }

    pub fn label(&self, action: Action, name: &str, separator: &str) -> String {
        if let Some(i) = BINDINGS.iter().position(|b| b.action == action)
            && self.0[i].key != 0
        {
            return format!("{name}{separator}{}", self.0[i].label());
        }
        name.to_owned()
    }

    pub fn encode(&self) -> String {
        BINDINGS
            .iter()
            .zip(self.0)
            .filter(|(b, c)| b.default != *c)
            .map(|(b, c)| format!("{}={}", b.id, c.label()))
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn parse(s: &str) -> Self {
        let mut keys = Self::default();
        for entry in s.split(';') {
            if let Some((id, label)) = entry.split_once('=')
                && let Some(i) = BINDINGS.iter().position(|b| b.id == id)
                && let Some(c) = Chord::parse(label)
            {
                keys.0[i] = c;
            }
        }
        // Older profiles may already use I. Preserve those assignments and
        // leave the new Info shortcut unbound in that case.
        if let Some(i) = BINDINGS.iter().position(|b| b.action == Show(Panel::Info))
            && keys.0[i] == BINDINGS[i].default
            && keys
                .0
                .iter()
                .enumerate()
                .any(|(j, c)| j != i && *c == keys.0[i])
        {
            keys.0[i] = Chord::default();
        }
        if keys.conflict().is_some() {
            Self::default()
        } else {
            keys
        }
    }
}

#[test]
fn audio_conflicts_and_rebinding() {
    let mut keys = Keys::default();
    assert!(keys.conflict().is_none());
    assert_eq!(keys.lookup(VK_S, true, false), Some(SavePlaylist));
    assert_eq!(keys.lookup(VK_S, false, false), Some(Shuffle));
    assert_eq!(keys.lookup(VK_OEM_4, false, false), Some(Rate(-5)));
    assert_eq!(keys.lookup(VK_I, false, false), Some(Show(Panel::Info)));
    let legacy = Keys::parse("play=I");
    assert_eq!(legacy.lookup(VK_I, false, false), Some(Toggle));
    assert_eq!(Keys::parse(&legacy.encode()), legacy);
    keys.0[0] = keys.0[1];
    assert!(keys.conflict().is_some());
    assert_eq!(Keys::parse("play=Ctrl+O"), Keys::default());
    keys = Keys::parse("play=Ctrl+Shift+,;prev=None;slower=]");
    assert_eq!(keys, Keys::default()); // conflicts with faster
    keys = Keys::parse("play=Ctrl+Shift+,;prev=None;slower=Ctrl+[");
    assert_eq!(keys.lookup(VK_K, false, false), None);
    assert_eq!(keys.lookup(VK_OEM_COMMA, true, true), Some(Toggle));
    assert_eq!(keys.label(Prev, "Previous", " "), "Previous");
    assert_eq!(keys.label(Rate(-5), "Slower", " "), "Slower Ctrl+[");
    assert_eq!(Keys::parse(&keys.encode()), keys);
}
