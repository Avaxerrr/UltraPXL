//! Editor storage policy and reusable encoder settings stay separate from
//! media instructions. Presets never include trims, file paths or tags.
use super::{Kind, Result, VERSION, existing, home, read, write};
use crate::editor::{Output, Recipe};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Storage {
    #[default]
    Manual,
    Sidecar,
    Library,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    kind: Kind,
    name: Option<String>,
    output: Output,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    version: u32,
    storage: Storage,
    presets: Vec<Entry>,
}

fn path() -> Result<PathBuf> {
    Ok(home()
        .ok_or("Local application data unavailable.")?
        .join("editor.json"))
}

impl Preferences {
    fn load(path: &Path) -> Result<Self> {
        if existing(path)?.is_none() {
            return Ok(Self {
                version: VERSION,
                storage: Storage::Manual,
                presets: Vec::new(),
            });
        }
        let prefs: Self = read(path)?;
        if prefs.version != VERSION {
            return Err("Unsupported editor preferences version.".into());
        }
        for p in &prefs.presets {
            validate(p.kind, p.name.as_deref(), &p.output)?;
        }
        Ok(prefs)
    }

    fn store(&mut self, kind: Kind, name: Option<&str>, output: &Output) -> Result<()> {
        let name = name.map(str::trim);
        validate(kind, name, output)?;
        let found = self.presets.iter_mut().find(|e| {
            e.kind == kind
                && match (name, e.name.as_ref()) {
                    (None, None) => e.output.format.eq_ignore_ascii_case(&output.format),
                    (Some(new), Some(old)) => new.to_lowercase() == old.to_lowercase(),
                    _ => false,
                }
        });
        let preset = Entry {
            kind,
            name: name.map(str::to_owned),
            output: output.clone(),
        };
        if let Some(slot) = found {
            *slot = preset;
        } else {
            if self
                .presets
                .iter()
                .filter(|e| e.kind == kind && e.name.is_some() == name.is_some())
                .count()
                >= 64
            {
                return Err("Preset limit reached. Reuse an existing preset name.".into());
            }
            self.presets.push(preset);
        }
        Ok(())
    }

    fn last(&self, kind: Kind, format: &str) -> Option<Output> {
        self.presets
            .iter()
            .find(|e| {
                e.kind == kind && e.name.is_none() && e.output.format.eq_ignore_ascii_case(format)
            })
            // An SDR conversion is specific to the clip or named preset.
            .map(|e| Output {
                tone_map: false,
                ..e.output.clone()
            })
    }

    fn named(self, kind: Kind) -> Vec<(String, Output)> {
        self.presets
            .into_iter()
            .filter(|e| e.kind == kind)
            .filter_map(|e| Some((e.name?, e.output)))
            .collect()
    }
}

fn validate(kind: Kind, name: Option<&str>, output: &Output) -> Result<()> {
    if let Some(s) = name
        && (s.trim().is_empty() || s.chars().count() > 64 || s.chars().any(char::is_control))
    {
        return Err("Use a preset name with 1 to 64 characters.".into());
    }
    Recipe {
        output: output.clone(),
        ..Recipe::default()
    }
    .validate(kind)
}

fn update(path: &Path, edit: impl FnOnce(&mut Preferences) -> Result<()>) -> Result<()> {
    // Last-used settings can be written by an export worker while the
    // preferences dialog is open. Re-read the complete file under the lock.
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = WRITING
        .lock()
        .map_err(|_| "Editor preferences unavailable.")?;
    std::fs::create_dir_all(path.parent().ok_or("Missing settings folder.")?)
        .map_err(|e| e.to_string())?;
    let prior = existing(path)?;
    let mut prefs = Preferences::load(path)?;
    edit(&mut prefs)?;
    write(path, &prefs, prior)
}

pub(crate) fn storage() -> Storage {
    path()
        .and_then(|p| Preferences::load(&p))
        .map(|p| p.storage)
        .unwrap_or_default()
}
pub(crate) fn set_storage(mode: Storage) -> Result<()> {
    update(&path()?, |p| {
        p.storage = mode;
        Ok(())
    })
}
pub(crate) fn last(kind: Kind, format: &str) -> Option<Output> {
    Preferences::load(&path().ok()?).ok()?.last(kind, format)
}
pub(crate) fn presets(kind: Kind) -> Vec<(String, Output)> {
    path()
        .and_then(|p| Preferences::load(&p))
        .map(|p| p.named(kind))
        .unwrap_or_default()
}
pub(crate) fn save_preset(kind: Kind, name: Option<&str>, out: &Output) -> Result<()> {
    update(&path()?, |p| p.store(kind, name, out))
}

#[test]
fn preferences_round_trip_and_keep_user_presets_separate_from_last_exports() {
    let folder = super::tests::Folder::new();
    let path = folder.0.join("editor.json");
    assert_eq!(Preferences::load(&path).unwrap().storage, Storage::Manual);
    let photo = Output {
        format: "jpg".into(),
        quality: 70,
        ..Output::default()
    };
    let video = Output {
        format: "mp4".into(),
        tone_map: true,
        ..Output::default()
    };
    let second = Output {
        quality: 98,
        ..photo.clone()
    };
    update(&path, |p| {
        p.storage = Storage::Library;
        p.store(Kind::Photo, None, &photo)?;
        p.store(Kind::Photo, None, &Output::default())?;
        p.store(Kind::Photo, Some("keep"), &photo)?;
        p.store(Kind::Video, None, &video)?;
        p.store(Kind::Video, Some("keep"), &video)
    })
    .unwrap();
    update(&path, |p| p.store(Kind::Photo, Some(" Keep  "), &second)).unwrap();
    let loaded = Preferences::load(&path).unwrap();
    assert_eq!(loaded.storage, Storage::Library);
    assert_eq!(loaded.last(Kind::Photo, "JPG"), Some(photo));
    assert_eq!(loaded.last(Kind::Photo, "png"), Some(Output::default()));
    assert_eq!(loaded.last(Kind::Audio, "jpg"), None);
    assert!(!loaded.last(Kind::Video, "mp4").unwrap().tone_map);
    assert_eq!(loaded.named(Kind::Photo), vec![("Keep".into(), second)]);
    assert_eq!(
        Preferences::load(&path).unwrap().named(Kind::Video),
        vec![("keep".into(), video.clone())]
    );
    let old = std::fs::read(&path).unwrap();
    assert!(update(&path, |p| p.store(Kind::Video, Some(" "), &video)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), old);
    std::fs::write(&path, b"broken").unwrap();
    assert!(update(&path, |p| p.store(Kind::Video, None, &video)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"broken");
}
