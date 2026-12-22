//! Audio listening preferences are independent of movies and never store paths.
use crate::commands::audio::keys::Keys;

const SLOTS: usize = 4;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preset {
    name: [u16; 24],
    bands: [i8; 10],
}
impl Preset {
    fn new(name: &str, bands: [i8; 10]) -> Option<Self> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().any(char::is_control)
            || bands.iter().any(|b| !(-12..=12).contains(b))
        {
            return None;
        }
        let mut p = Self {
            name: [0; 24],
            bands,
        };
        for (i, c) in name.encode_utf16().enumerate() {
            *p.name.get_mut(i)? = c;
        }
        Some(p)
    }
    fn name(self) -> String {
        let n = self
            .name
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(self.name.len());
        String::from_utf16_lossy(&self.name[..n])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listening {
    pub volume: u8,
    pub muted: bool,
    pub rate: u16,
    pub repeat: u8,
    pub fade: u8,
    pub gain: u8,
    pub bands: [i8; 10],
    pub spectrum: bool,
    pub scrub_ms: u16,
    pub audible_scrub: bool,
    pub mixed: bool,
    pub remember: bool,
    pub skip: u16,
    pub keys: Keys,
    presets: [Option<Preset>; SLOTS],
}
impl Default for Listening {
    fn default() -> Self {
        Self {
            volume: 60,
            muted: false,
            rate: 100,
            repeat: 0,
            fade: 0,
            gain: 0,
            bands: [0; 10],
            spectrum: false,
            scrub_ms: 90,
            audible_scrub: true,
            mixed: false,
            remember: false,
            skip: 10,
            keys: Keys::default(),
            presets: [None; SLOTS],
        }
    }
}
impl Listening {
    pub fn presets(&self) -> impl Iterator<Item = Option<(String, [i8; 10])>> + '_ {
        self.presets
            .iter()
            .map(|slot| slot.map(|p| (p.name(), p.bands)))
    }

    pub fn save_preset(&mut self, index: usize, name: Option<&str>) -> bool {
        let Some(slot) = self.presets.get_mut(index) else {
            return false;
        };
        *slot = match name {
            None => None,
            Some(s) => match Preset::new(s, self.bands) {
                Some(p) => Some(p),
                None => return false,
            },
        };
        true
    }

    pub(super) fn parse(s: &str) -> Option<Self> {
        let mut parts = s.splitn(3, '|');
        let mut values = parts.next()?.split(',').map(str::parse::<i32>);
        let mut next = |min, max| values.next()?.ok().filter(|v| (min..=max).contains(v));
        let volume = next(0, 100)? as u8;
        let mut p = Self {
            volume,
            muted: next(0, 1)? == 1 || volume == 0,
            rate: next(25, 400)? as u16,
            repeat: next(0, 2)? as u8,
            fade: next(0, 12)? as u8,
            gain: next(0, 2)? as u8,
            spectrum: next(0, 1)? == 1,
            mixed: next(0, 1)? == 1,
            skip: next(1, 999)? as u16,
            ..Default::default()
        };
        for b in &mut p.bands {
            *b = next(-12, 12)? as i8
        }
        // Old profiles end at the last band. An invalid optional section
        // must not change the saved volume, mute state or other controls.
        p.remember = next(0, 1) == Some(1);
        if let Some(ms @ (0 | 50 | 90 | 160)) = next(0, 160) {
            p.scrub_ms = ms as u16;
        }
        p.audible_scrub = next(0, 1) != Some(0);
        p.keys = Keys::parse(parts.next().unwrap_or_default());
        if let Some(json) = parts.next()
            && let Ok(slots) = serde_json::from_str::<[Option<(String, [i8; 10])>; SLOTS]>(json)
        {
            p.presets = slots.map(|slot| slot.and_then(|(name, bands)| Preset::new(&name, bands)));
        }
        Some(p)
    }
    pub(super) fn encode(&self) -> String {
        let base = [
            self.volume.min(100) as i32,
            self.muted as i32,
            self.rate as i32,
            self.repeat as i32,
            self.fade as i32,
            self.gain as i32,
            self.spectrum as i32,
            self.mixed as i32,
            self.skip as i32,
        ]
        .into_iter()
        .chain(self.bands.map(i32::from))
        .chain([
            self.remember as i32,
            self.scrub_ms.into(),
            self.audible_scrub.into(),
        ])
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
        let mut value = format!("{base}|{}", self.keys.encode());
        if self.presets.iter().any(Option::is_some)
            && let Ok(presets) = serde_json::to_string(&self.presets().collect::<Vec<_>>())
        {
            value.push('|');
            value.push_str(&presets);
        }
        value
    }
}
#[test]
fn listening_levels_are_bounded_and_separate() {
    let p = Listening {
        bands: [-2; 10],
        rate: 135,
        gain: 2,
        mixed: true,
        ..Default::default()
    };
    assert_eq!(Listening::parse(&p.encode()), Some(p));
    assert!(Listening::parse("200,0,100,0").is_none());
    assert_eq!(
        Listening::parse(&Listening { volume: 200, ..p }.encode())
            .unwrap()
            .volume,
        100
    );
}

#[test]
fn audio_legacy_options_and_named_presets_round_trip() {
    let old = "51,1,137,2,0,0,0,0,10,0,1,0,-1,0,0,0,0,0,-2";
    let mut p = Listening::parse(old).unwrap();
    assert!(!p.remember && p.muted);
    assert!(p.presets().all(|v| v.is_none()));
    p.remember = true;
    p.keys = Keys::parse("play=Ctrl+Shift+K");
    assert!(p.save_preset(2, Some("Quiet | 音楽 & Bass")));
    assert!(!p.save_preset(2, Some("invalid\nname")));
    assert!(!p.save_preset(2, Some(&"x".repeat(25))));
    let original = p.bands;
    p.bands = [1; 10];
    assert_eq!(Listening::parse(&p.encode()), Some(p));
    assert_eq!(p.presets().nth(2).flatten().unwrap().1, original);
    assert!(p.save_preset(2, None));
    assert!(
        Listening::parse(&p.encode())
            .unwrap()
            .presets()
            .all(|v| v.is_none())
    );
    assert_eq!(
        Listening::parse(&format!("{old}|prev=K|oops")),
        Listening::parse(old)
    );
}
