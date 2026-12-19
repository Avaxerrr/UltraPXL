//! Directory discovery and image loading run independently. One worker owns
//! the single predicted frame, so selecting it never starts a duplicate decode.
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::Duration,
};
use ultrapxl_core::CachePolicy;
use ultrapxl_image::{Image, supported};
use windows_sys::Win32::{
    Foundation::HWND,
    System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const READY: u32 = WM_APP + 5;
const IDLE: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64, u64, u64);

pub fn revision(path: &Path) -> Option<Revision> {
    let m = fs::metadata(path).ok()?;
    m.is_file()
        .then(|| Revision(m.creation_time(), m.last_write_time(), m.file_size()))
}

pub struct Photo {
    pub image: Image,
    pub revision: Revision,
}

pub enum Event {
    Listed(u64, Vec<PathBuf>),
    Loaded(u64, Result<Arc<Photo>, String>),
}

// Only explicit jumps like Home/End, opening a different file, or replacing
// a prediction supersede work. Sequential steps are paced by the viewer.
struct Mailbox<T> {
    pending: Arc<Mutex<Option<T>>>,
    wake: SyncSender<()>,
}
impl<T: Send + 'static> Mailbox<T> {
    fn spawn(name: &str, mut process: impl FnMut(T) + Send + 'static) -> Self {
        let (wake, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(Mutex::new(None));
        let slot = pending.clone();
        thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let job = slot.lock().unwrap().take();
                    if let Some(job) = job {
                        process(job);
                    }
                }
            })
            .expect("worker thread");
        Self { pending, wake }
    }
    fn send(&self, job: T) {
        *self.pending.lock().unwrap() = Some(job);
        let _ = self.wake.try_send(());
    }
}

fn budget() -> CachePolicy {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: initialized output with size required by GlobalMemoryStatusEx.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    CachePolicy::for_memory(ok.then_some((status.ullAvailPhys, status.dwMemoryLoad)))
}

fn decode(path: &Path, rev: Revision, limit: usize) -> Result<Arc<Photo>, String> {
    let image = ultrapxl_image::decode_bounded(path, limit)?;
    if revision(path) != Some(rev) {
        return Err("The file changed while opening. Try again.".into());
    }
    Ok(Arc::new(Photo {
        image,
        revision: rev,
    }))
}

#[derive(Default)]
struct Lookahead(Option<(PathBuf, Arc<Photo>)>);

impl Lookahead {
    fn select(&mut self, path: &Path) -> Result<Arc<Photo>, String> {
        let cached = self.0.take();
        let rev =
            revision(path).ok_or("Can't access this file. It may have moved or been deleted.")?;
        if let Some((predicted, photo)) = cached
            && predicted == path
            && photo.revision == rev
        {
            return Ok(photo);
        }
        decode(path, rev, usize::MAX)
    }

    fn prepare(&mut self, path: PathBuf) {
        self.0 = None;
        let limit = budget().bytes;
        if limit == 0 || path.to_string_lossy().starts_with(r"\\") {
            return;
        }
        // Skip offline/cloud placeholders, reparse points and large encoded files.
        let Ok(m) = fs::symlink_metadata(&path) else {
            return;
        };
        if !m.is_file()
            || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
            || m.len() > limit as u64
        {
            return;
        }
        let rev = Revision(m.creation_time(), m.last_write_time(), m.file_size());
        if let Ok(photo) = decode(&path, rev, limit) {
            self.0 = Some((path, photo));
        }
    }
}

fn list(path: &Path) -> Vec<PathBuf> {
    let Some(dir) = path.parent().and_then(|p| fs::read_dir(p).ok()) else {
        return Vec::new();
    };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|f| !f.is_dir()))
        .map(|e| e.path())
        .filter(|p| supported(p))
        .collect();
    ultrapxl_core::sort_paths(&mut files);
    files
}

enum Job {
    Select(u64, PathBuf),
    Predict(PathBuf),
    Discard,
}

pub struct Workers {
    scan: Mailbox<(u64, PathBuf)>,
    // A single pending request plus a wakeup. The worker drops its own
    // decoded pixels on timeout, including when the window is minimized.
    pending: Arc<Mutex<Option<Job>>>,
    wake: SyncSender<()>,
    pub results: Receiver<Event>,
}

impl Workers {
    pub fn new(hwnd: HWND) -> Self {
        let (tx, results) = mpsc::sync_channel(2);
        let id = hwnd as usize;
        let notify = move |event| {
            if tx.send(event).is_ok() && id != 0 {
                // SAFETY: only a wake-up, no pointers cross threads.
                unsafe {
                    PostMessageW(id as HWND, READY, 0, 0);
                }
            }
        };
        let scanned = notify.clone();
        let scan = Mailbox::spawn("folder", move |(session, path): (u64, PathBuf)| {
            scanned(Event::Listed(session, list(&path)))
        });
        let (wake, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(Mutex::new(None));
        let slot = pending.clone();
        thread::Builder::new()
            .name("photos".into())
            .spawn(move || {
                let mut cache = Lookahead::default();
                loop {
                    if cache.0.is_some() {
                        match rx.recv_timeout(IDLE) {
                            Err(RecvTimeoutError::Timeout) => {
                                cache.0 = None;
                                continue;
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                            Ok(()) => {}
                        }
                    } else if rx.recv().is_err() {
                        break;
                    }
                    let job = slot.lock().unwrap().take();
                    match job {
                        Some(Job::Select(generation, path)) => {
                            notify(Event::Loaded(generation, cache.select(&path)))
                        }
                        Some(Job::Predict(path)) => cache.prepare(path),
                        Some(Job::Discard) => cache.0 = None,
                        None => {}
                    }
                }
            })
            .expect("photo worker");
        Self {
            scan,
            pending,
            wake,
            results,
        }
    }
    pub fn scan(&self, session: u64, path: PathBuf) {
        self.scan.send((session, path))
    }
    pub fn select(&self, generation: u64, path: &Path) {
        *self.pending.lock().unwrap() = Some(Job::Select(generation, path.into()));
        let _ = self.wake.try_send(());
    }
    pub fn prepare(&self, path: Option<&Path>) {
        let mut pending = self.pending.lock().unwrap();
        if !matches!(*pending, Some(Job::Select(..))) {
            *pending = Some(path.map_or(Job::Discard, |p| Job::Predict(p.into())));
            let _ = self.wake.try_send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_hit_transfers_ownership_and_checks_source_revision() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("ultrapxl-image/tests/fixtures/grid.png");
        let rev = revision(&path).unwrap();
        let photo = decode(&path, rev, usize::MAX).unwrap();
        let mut cache = Lookahead(Some((path.clone(), photo.clone())));
        assert!(Arc::ptr_eq(&cache.select(&path).unwrap(), &photo));
        assert!(cache.0.is_none());
        let wrong = Arc::new(Photo {
            revision: Revision(0, 0, 0),
            image: Image {
                width: 1,
                height: 1,
                pixels: vec![0; 4],
            },
        });
        cache.0 = Some((path.clone(), wrong.clone()));
        assert!(!Arc::ptr_eq(&cache.select(&path).unwrap(), &wrong));
        assert!(cache.0.is_none());
    }
}
