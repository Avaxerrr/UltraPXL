//! Read and write non-destructive Quick Edit projects. The caller chooses
//! the media file. Paths inside a project are hints and are never opened
//! while parsing it. Run source matching and saves on the editor worker.
use super::{Kind, Recipe, is_project};
use crate::{runtime, shell::wide};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf, Prefix},
};

mod preferences;
pub(crate) use preferences::{Storage, last, presets, save_preset, set_storage, storage};

const VERSION: u32 = 1;
const LIMIT: usize = 4 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

fn home() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("UltraPXL");
    local_path(&path).then_some(path)
}

pub(crate) fn default_path(src: &Path, mode: Storage) -> PathBuf {
    if mode == Storage::Library {
        // Identity survives renames on the same drive. Using the revision
        // also keeps edits for a replaced file separate from the original.
        return home()
            .and_then(|root| {
                let key = runtime::local_revision(src)?.position_key()?;
                Some(root.join("Edits").join(format!("{key:016x}.upxl")))
            })
            .unwrap_or_default();
    }
    let mut name = src.as_os_str().to_owned();
    name.push(".upxl");
    PathBuf::from(name)
}

pub(crate) fn find(src: &Path) -> Option<PathBuf> {
    runtime::local_revision(src)?;
    let mut order = [Storage::Sidecar, Storage::Library];
    if storage() == Storage::Library {
        order.reverse()
    }
    order
        .into_iter()
        .map(|m| default_path(src, m))
        .find(|path| runtime::local_revision(path).is_some())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    source: PathBuf,
    kind: Kind,
    fingerprint: Fingerprint,
    recipe: Recipe,
}

pub(crate) struct Loaded {
    pub source: PathBuf,
    pub kind: Kind,
    pub recipe: Recipe,
    fingerprint: Fingerprint,
}

impl Loaded {
    pub fn matches(&self, src: &Path) -> bool {
        Fingerprint::read(src).is_ok_and(|(f, _)| f == self.fingerprint)
    }
}

// A stable content hint for renames and portable projects. Bound I/O on
// long movies to eight samples including the header and tail. A match is
// advisory and does not give a project permission to open another file.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    bytes: u64,
    sample: String,
}

impl Fingerprint {
    fn read(src: &Path) -> Result<(Self, runtime::Revision)> {
        if !local_path(src) || is_project(src) {
            return Err("Choose a local source media file.".into());
        }
        let rev =
            runtime::local_revision(src).ok_or("Source media unavailable. Choose a local file.")?;
        let mut file = fs::File::open(src).map_err(|e| e.to_string())?;
        const CHUNK: u64 = 16 * 1024;
        let n = rev.bytes.div_ceil(CHUNK).min(8);
        let mut buf = [0; CHUNK as usize];
        let mut hash = 0xcbf29ce484222325_u64;
        for i in 0..n {
            let offset = if rev.bytes <= 8 * CHUNK {
                i * CHUNK
            } else {
                (u128::from(rev.bytes - CHUNK) * u128::from(i) / 7) as u64
            };
            let size = (rev.bytes - offset).min(CHUNK) as usize;
            file.seek(SeekFrom::Start(offset))
                .and_then(|_| file.read_exact(&mut buf[..size]))
                .map_err(|e| e.to_string())?;
            for &byte in &buf[..size] {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
        if n == 0 || runtime::local_revision(src) != Some(rev) {
            return Err("Source is empty or changed while reading.".into());
        }
        Ok((
            Self {
                bytes: rev.bytes,
                sample: format!("{hash:016x}"),
            },
            rev,
        ))
    }
}

fn valid_name(name: &std::ffi::OsStr) -> bool {
    let Some(s) = name.to_str() else { return false };
    if s.is_empty()
        || s.ends_with(['.', ' '])
        || s.contains([':', '/', '\\', '?', '*', '"', '<', '>', '|'])
        || s.chars().any(char::is_control)
    {
        return false;
    }
    let base = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        base.as_str(),
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p).is_some_and(|x| {
            matches!(
                x,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

// Reject UNC and device paths, alternate streams, and traversal in
// imported project hints. Only a bare leaf can be relative to the project.
fn local_path(path: &Path) -> bool {
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && matches!(parts.next(), Some(Component::RootDir))
        && path.file_name().is_some()
        && parts.all(|c| matches!(c, Component::Normal(s) if valid_name(s)))
}

fn hint(project: &Path, path: &Path) -> Result<PathBuf> {
    if valid_name(path.as_os_str()) {
        Ok(project.with_file_name(path))
    } else if local_path(path) {
        Ok(path.to_owned())
    } else {
        Err("Choose a local file for this project.".into())
    }
}

fn portable(project: &Path, path: &Path) -> Result<PathBuf> {
    if !local_path(path) {
        return Err("Choose a local file for this project.".into());
    }
    if project.parent() == path.parent() {
        return Ok(PathBuf::from(path.file_name().unwrap()));
    }
    Ok(path.to_owned())
}

pub(crate) fn load(path: &Path) -> Result<Loaded> {
    if !is_project(path) {
        return Err("Choose a .upxl project.".into());
    }
    let doc: Document = read(path)?;
    if doc.version != VERSION {
        return Err("Unsupported UltraPXL project version.".into());
    }
    doc.recipe.validate(doc.kind)?;
    let source = hint(path, &doc.source)?;
    if is_project(&source) {
        return Err("A project cannot reference another project.".into());
    }
    let mut recipe = doc.recipe;
    if let Some(art) = &mut recipe.edits.artwork {
        *art = hint(path, art)?;
    }
    Ok(Loaded {
        source,
        kind: doc.kind,
        recipe,
        fingerprint: doc.fingerprint,
    })
}

pub(crate) fn save(path: &Path, src: &Path, kind: Kind, recipe: &Recipe) -> Result<()> {
    if !is_project(path) || !local_path(path) {
        return Err("Choose a local .upxl destination.".into());
    }
    recipe.validate(kind)?;
    let (fingerprint, rev) = Fingerprint::read(src)?;
    let mut recipe = recipe.clone();
    if let Some(art) = &mut recipe.edits.artwork {
        *art = portable(path, art)?;
    }
    let doc = Document {
        version: VERSION,
        source: portable(path, src)?,
        kind,
        fingerprint,
        recipe,
    };
    if home().is_some_and(|dir| path.parent() == Some(&dir.join("Edits"))) {
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    }
    let prior = existing(path)?;
    if let Some(old) = prior {
        if old == rev {
            return Err("A project cannot replace its source.".into());
        }
        let existing = load(path)?;
        if existing.kind != kind || existing.fingerprint != doc.fingerprint {
            return Err("That project belongs to different media. Choose Save edits as.".into());
        }
    }
    if runtime::local_revision(src) != Some(rev) {
        return Err("Source changed. Reopen the file before saving.".into());
    }
    write(path, &doc, prior)
}

fn existing(path: &Path) -> Result<Option<runtime::Revision>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(_) => runtime::local_revision(path)
            .map(Some)
            .ok_or_else(|| "Choose a local, regular file.".into()),
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    if !local_path(path) || runtime::local_revision(path).is_none() {
        return Err("Choose a local file available offline.".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() > LIMIT {
        return Err("This file exceeds the 4 MiB edit limit.".into());
    }
    serde_json::from_slice(&data).map_err(|e| format!("Invalid Quick Edit file. {e}"))
}

fn write<T: Serialize + DeserializeOwned>(
    path: &Path,
    value: &T,
    prior: Option<runtime::Revision>,
) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT {
        return Err("Edits exceed the 4 MiB file limit.".into());
    }
    // Also catch non-finite numbers, which serialize to null.
    serde_json::from_slice::<T>(&bytes).map_err(|e| e.to_string())?;
    let id = windows::core::GUID::new()
        .map_err(|e| e.to_string())?
        .to_u128();
    let tmp = path.with_file_name(format!(".upxl-{id:032x}.tmp"));
    let mut f = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = f.write_all(&bytes).and_then(|()| f.sync_all());
    drop(f);
    let result = result.map_err(|e| e.to_string()).and_then(|()| {
        if existing(path)? != prior {
            return Err("This file changed while saving. Please try again.".into());
        }
        if prior.is_some() {
            return fs::rename(&tmp, path).map_err(|e| e.to_string());
        }
        // SAFETY: both paths are terminated. A new document must never
        // replace a file another writer just created under the same name.
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        if unsafe { MoveFileW(wide(&tmp).as_ptr(), wide(path).as_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests;
