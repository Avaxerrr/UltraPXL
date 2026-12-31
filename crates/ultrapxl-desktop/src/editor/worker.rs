//! One editor thread owns decoding and output files. Superseded previews
//! are discarded before decoding or publishing their result.
use super::*;
use crate::{
    runtime::{self, Revision},
    shell::wide,
};
use std::{fs, sync::mpsc, thread};
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

pub(super) struct Scratch {
    pub path: PathBuf,
    dir: PathBuf,
}
impl Scratch {
    pub(super) fn new(folder: &Path, ext: &str) -> Result<Self, String> {
        let id = windows::core::GUID::new()
            .map_err(|e| e.to_string())?
            .to_u128();
        let dir = folder.join(format!(".ultrapxl-{id:032x}"));
        fs::create_dir(&dir).map_err(|e| format!("Cannot create temporary output. {e}"))?;
        Ok(Self {
            path: dir.join(format!("render.{ext}")),
            dir,
        })
    }
    fn publish(self, dest: &Path) -> Result<(), String> {
        if !fs::metadata(&self.path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err("The encoder did not produce a file.".into());
        }
        // SAFETY: both paths are terminated. MoveFileW refuses replacement,
        // even when another writer wins the race after the file dialog.
        if unsafe { MoveFileW(wide(&self.path).as_ptr(), wide(dest).as_ptr()) } == 0 {
            return Err(format!(
                "Choose an unused filename. {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.dir);
    }
}

pub(super) enum Task {
    Init(Option<PathBuf>),
    Preview(f64, bool),
    Compression,
    Sample(f64),
    Save(PathBuf),
    Describe(Option<u64>),
    Export(PathBuf),
}
pub(super) struct Initial {
    pub revision: Revision,
    pub recipe: Recipe,
    pub project: Option<PathBuf>,
    pub dim: (u32, u32),
    pub duration: f64,
    pub fps: f64,
    pub hdr: bool,
    pub note: String,
}
pub(super) enum Done {
    Ready(Box<Initial>),
    Image(Preview, Option<u64>, Box<[u32; 128]>, Option<(u32, u32)>),
    Audio,
    Sample(Scratch, av::SampleTimeline),
    Saved(PathBuf),
    Review(String),
    Exported(PathBuf, String),
    Relink,
}
fn display(mut image: Preview, bytes: Option<u64>, dim: Option<(u32, u32)>) -> Done {
    let mut bins = Box::new([0; 128]);
    for (i, p) in image.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = u32::from(p[3]);
        if a > 0 {
            let y = (u32::from(p[0]) * 19 + u32::from(p[1]) * 183 + u32::from(p[2]) * 54) / (2 * a);
            bins[y.min(127) as usize] += 1;
        }
        if a < 255 {
            let width = image.width.max(1) as usize;
            let bg = if ((i % width) / 16 + (i / width) / 16).is_multiple_of(2) {
                164
            } else {
                206
            };
            for c in &mut p[..3] {
                *c = c.saturating_add(((255 - a) * bg / 255) as u8)
            }
            p[3] = 255;
        }
    }
    Done::Image(image, bytes, bins, dim)
}
pub(super) struct Filmstrip {
    job: Job,
    pub rx: mpsc::Receiver<Preview>,
}
impl Filmstrip {
    pub fn start(src: PathBuf, duration: f64, hdr: bool) -> Option<Self> {
        let job = Job::default();
        let token = job.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("Clip thumbnails".into())
            .spawn(move || {
                if let Ok(strip) = av::strip(&src, duration, hdr, &token) {
                    let _ = tx.send(strip);
                }
            })
            .ok()?;
        Some(Self { job, rx })
    }
}
impl Drop for Filmstrip {
    fn drop(&mut self) {
        self.job.cancel()
    }
}
struct Request {
    task: Task,
    recipe: Recipe,
    source: PathBuf,
    kind: Kind,
    dim: (u32, u32),
    duration: f64,
    revision: Option<Revision>,
    job: Job,
}
fn probe(req: &Request, explicit: Option<&Path>) -> Result<Done, String> {
    let src = &req.source;
    let k = req.kind;
    let rev = runtime::local_revision(src);
    if rev.is_none() && explicit.is_some() {
        return Ok(Done::Relink);
    }
    let revision = rev.ok_or("Quick Edit needs an available local file on a fixed drive.")?;
    let mut recipe = req.recipe.clone();
    let mut note = String::new();
    let mut saved = None;
    if let Some(path) = explicit.map(PathBuf::from).or_else(|| project::find(src)) {
        match project::load(&path) {
            Ok(doc) if doc.kind == k && doc.matches(src) => {
                recipe = doc.recipe;
                saved = Some(path);
                note = "Saved edits restored".into();
                if recipe.edits.artwork.take().is_some() {
                    note = "Edits restored. Select the cover image again to include it.".into()
                }
            }
            Err(e) if explicit.is_some() => return Err(e),
            _ if explicit.is_some() => return Ok(Done::Relink),
            _ => note = "Saved edits do not match this file. Use Save as for a new project.".into(),
        }
    }
    if saved.is_none()
        && let Some(last) = project::last(k, &recipe.output.format)
    {
        recipe.output = last
    }
    recipe.validate(k)?;
    let (w, h, duration, fps, hdr) = if k == Kind::Photo {
        let (w, h) = photo::info(src, &recipe)?;
        (w, h, 0., 0., false)
    } else {
        let info = av::info(src, &req.job)?;
        av::check_bounds(k, &recipe.edits, (info.0, info.1), info.2)?;
        info
    };
    if runtime::revision(src) != Some(revision) {
        return Err("Source changed during opening. Reopen Quick Edit.".into());
    }
    Ok(Done::Ready(Box::new(Initial {
        revision,
        recipe,
        project: saved,
        dim: (w, h),
        duration,
        fps,
        hdr,
        note,
    })))
}

fn process(req: &Request) -> Result<Done, String> {
    let Request {
        source: src,
        kind,
        recipe: r,
        job,
        task,
        revision,
        ..
    } = req;
    let k = *kind;
    if let Task::Init(path) = task {
        return probe(req, path.as_deref());
    }
    r.validate(k)?;
    let check = || {
        if job.cancelled() {
            Err("Cancelled".to_string())
        } else if revision.is_none() || runtime::revision(src) != *revision {
            Err("The original changed. Reopen Quick Edit.".into())
        } else {
            Ok(())
        }
    };
    check()?;
    match task {
        Task::Preview(time, hdr) => {
            let image = match k {
                Kind::Photo => photo::preview(src, r, 1440, job)?,
                Kind::Video => av::preview(src, r, *time, 1000, *hdr, job)?,
                Kind::Audio => return Ok(Done::Audio),
            };
            check()?;
            let dim = if k == Kind::Photo {
                Some(photo::info(src, r)?)
            } else {
                None
            };
            Ok(display(image, None, dim))
        }
        Task::Sample(time) => {
            let tmp = Scratch::new(
                &std::env::temp_dir(),
                if k == Kind::Audio { "m4a" } else { "mp4" },
            )?;
            let timeline = av::sample(src, k, r, *time, &tmp.path, job)?;
            check()?;
            Ok(Done::Sample(tmp, timeline))
        }
        Task::Compression => {
            let tmp = Scratch::new(&std::env::temp_dir(), &r.output.format)?;
            photo::export(src, r, &tmp.path, job)?;
            check()?;
            let size = fs::metadata(&tmp.path).map_err(|e| e.to_string())?.len();
            Ok(display(
                photo::preview(&tmp.path, &Recipe::default(), 1440, job)?,
                Some(size),
                None,
            ))
        }
        Task::Save(path) => {
            if k == Kind::Photo {
                photo::info(src, r)?;
            } else {
                av::check_bounds(k, &r.edits, req.dim, req.duration)?;
            }
            check()?;
            project::save(path, src, k, r)?;
            Ok(Done::Saved(path.clone()))
        }
        Task::Describe(tested) => {
            let summary = if k == Kind::Photo {
                photo::describe(src, r, *tested)?
            } else {
                av::describe(src, k, r, job)?
            };
            Ok(Done::Review(summary))
        }
        Task::Export(path) => {
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(&r.output.format))
                || path.try_exists().unwrap_or(true)
                || path
                    .file_name()
                    .is_none_or(|s| s.to_string_lossy().contains(':'))
            {
                return Err(format!(
                    "Choose a new .{} filename. Existing media is protected.",
                    r.output.format
                ));
            }
            let tmp = Scratch::new(
                path.parent().ok_or("Choose an output folder.")?,
                &r.output.format,
            )?;
            if k == Kind::Photo {
                photo::export(src, r, &tmp.path, job)?
            } else {
                av::export(src, k, r, &tmp.path, job)?
            }
            check()?;
            tmp.publish(path)?;
            let note = project::save_preset(k, None, &r.output)
                .err()
                .unwrap_or_default();
            Ok(Done::Exported(path.clone(), note))
        }
        Task::Init(_) => unreachable!(),
    }
}
pub(super) struct Worker {
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<(Job, Result<Done, String>)>,
    pub job: Job,
}
impl Worker {
    pub fn new() -> Result<Self, String> {
        let (tx, tasks) = mpsc::channel::<Request>();
        let (results, rx) = mpsc::channel();
        thread::Builder::new()
            .name("Quick Edit".into())
            .spawn(move || {
                for req in tasks {
                    if req.job.cancelled() {
                        continue;
                    }
                    let result = process(&req);
                    if results.send((req.job, result)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            rx,
            job: Job::default(),
        })
    }
    pub fn submit(&mut self, s: &Selection, task: Task, recipe: &Recipe, rev: Option<Revision>) {
        self.job.cancel();
        self.job = Job::default();
        let _ = self.tx.send(Request {
            task,
            recipe: recipe.clone(),
            source: s.path.clone(),
            kind: s.kind,
            dim: s.dim,
            duration: s.duration,
            revision: rev,
            job: self.job.clone(),
        });
    }
    pub fn poll(&self) -> Option<Result<Done, String>> {
        loop {
            match self.rx.try_recv() {
                Ok((job, value)) if Arc::ptr_eq(&self.job.stop, &job.stop) => return Some(value),
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => return Some(Err("The edit worker stopped. Reopen the editor.".into())),
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.job.cancel()
    }
}

#[test]
fn staged_publication_never_replaces_a_destination() {
    let dir = std::env::temp_dir();
    let original = Scratch::new(&dir, "png").unwrap();
    fs::write(&original.path, b"untouched").unwrap();
    let rendered = Scratch::new(&dir, "png").unwrap();
    fs::write(&rendered.path, b"new").unwrap();
    let tmp = rendered.dir.clone();
    assert!(rendered.publish(&original.path).is_err());
    assert!(!tmp.exists());
    assert_eq!(fs::read(&original.path).unwrap(), b"untouched");
    let dst = original.dir.join("copy.png");
    let rendered = Scratch::new(&dir, "png").unwrap();
    fs::write(&rendered.path, b"export").unwrap();
    rendered.publish(&dst).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"export");
    fs::remove_file(dst).unwrap();
}
