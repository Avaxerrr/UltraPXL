//! Shared launch policy. Save on Apply, so another open viewer cannot
//! overwrite a newer policy when it saves its placement on exit.
use serde::{Deserialize, Serialize};
use std::{fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reuse {
    New,
    Same,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opening {
    pub photos: Reuse,
    pub videos: Reuse,
    pub audio: Reuse,
    pub pause: bool,
    pub resume: bool,
    pub focus: bool,
}
impl Default for Opening {
    fn default() -> Self {
        Self {
            photos: Reuse::New,
            videos: Reuse::Same,
            audio: Reuse::Same,
            pause: true,
            resume: true,
            focus: true,
        }
    }
}
impl Opening {
    pub fn load() -> Self {
        super::data_dir()
            .and_then(|d| fs::read(d.join("opening.json")).ok())
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(self) -> io::Result<()> {
        let dir = super::data_dir().ok_or_else(|| io::Error::other("Missing profile"))?;
        fs::create_dir_all(&dir)?;
        let temp = dir.join(format!("opening-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(&self)?)?;
        fs::rename(temp, dir.join("opening.json"))
    }
}
#[test]
fn partial_policy_preserves_independent_defaults() {
    let prefs: Opening = serde_json::from_str(r#"{"photos":"Recent","pause":false}"#).unwrap();
    assert_eq!(
        prefs,
        Opening {
            photos: Reuse::Recent,
            pause: false,
            ..Default::default()
        }
    );
    assert_eq!(
        serde_json::from_slice::<Opening>(&serde_json::to_vec(&prefs).unwrap()).unwrap(),
        prefs
    );
}
