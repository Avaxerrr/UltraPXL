//! Directory discovery and photo scheduling run independently.
pub mod extras;
mod photos;
pub mod playback;
use crate::prefs::SortBy;
pub use photos::LoadProfile;
use photos::Photos;

use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        mpsc::{self, SyncSender},
    },
    thread,
};
use ultrapxl_core::CachePolicy;
use ultrapxl_image::{Cancellation, Decoder, Image, supported};
use windows_sys::Win32::{
    Foundation::HWND,
    System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const READY: u32 = WM_APP + 5;
#[cfg(test)]
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64, u64, u64);

pub fn revision(path: &Path) -> Option<Revision> {
    let m = fs::metadata(path).ok()?;
    m.is_file()
        .then(|| Revision(m.creation_time(), m.last_write_time(), m.file_size()))
}

pub struct Photo {
    pub image: ultrapxl_image::Frame,
    pub revision: Revision,
    pub candidate: bool,
    // The original decode may have happened entirely before selection.
    decode_us: u128,
    codec: &'static str,
}

pub enum Event {
    Listed(u64, Vec<PathBuf>),
    Preview(u64, Arc<Photo>),
    Loaded(u64, Result<Arc<Photo>, String>),
}

/// Each producer has one completion slot. A new request immediately retires
/// an unread result, and an obsolete decode cannot queue a full-size frame.
#[derive(Default)]
struct Completions {
    session: u64,
    generation: u64,
    listing: Option<Event>,
    photo: Option<Event>,
}

impl Completions {
    fn select(&mut self, generation: u64) {
        self.generation = generation;
        self.photo = None;
    }

    // Post one wake per batch, even if both workers finish before the UI pumps.
    fn publish(&mut self, event: Event) -> bool {
        let wake = self.listing.is_none() && self.photo.is_none();
        match event {
            Event::Listed(id, _) if id == self.session => self.listing = Some(event),
            // Preview and final result share a slot. A fast final decode
            // replaces a preview the UI hasn't consumed yet.
            Event::Loaded(id, _) | Event::Preview(id, _) if id == self.generation => {
                self.photo = Some(event)
            }
            _ => return false,
        }
        wake
    }

    fn take(&mut self) -> Option<Event> {
        // A pending early jump can invalidate the old photo when the list arrives.
        self.listing.take().or_else(|| self.photo.take())
    }
}

// Reuse the directory worker, which is normally idle during browsing, to
// release large pixel allocations off the input thread. A scan always wins.
enum FolderJob {
    Scan(u64, PathBuf, Option<Arc<OnceLock<PathBuf>>>, Order),
    Release(Arc<Photo>),
}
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

fn decode(
    decoder: &mut Decoder,
    path: &Path,
    rev: Revision,
    admit: impl FnOnce(usize) -> bool,
    cancel: &Cancellation,
) -> Result<Arc<Photo>, String> {
    let start = std::time::Instant::now();
    let image = decoder.decode_for_display(path, admit, cancel)?;
    let decode_us = start.elapsed().as_micros();
    if !cancel.current() {
        return Err("Decode superseded.".into());
    }
    if revision(path) != Some(rev) {
        return Err("The file changed while opening. Try again.".into());
    }
    Ok(Arc::new(Photo {
        image,
        revision: rev,
        decode_us,
        codec: decoder.last_backend(),
        candidate: decoder.animation_candidate(),
    }))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Order(pub SortBy, pub bool);

impl Order {
    fn apply(self, files: &mut [PathBuf]) {
        // Always resolve ties in deterministic natural name order.
        ultrapxl_core::sort_paths(files);
        match self.0 {
            SortBy::Name => {}
            SortBy::Date => {
                files.sort_by_cached_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
            }
            SortBy::Size => files.sort_by_cached_key(|p| fs::metadata(p).ok().map(|m| m.len())),
            SortBy::Type => {
                files.sort_by_cached_key(|p| p.extension().unwrap_or_default().to_ascii_lowercase())
            }
        }
        if self.1 {
            files.reverse();
        }
    }
}
fn list(path: &Path, order: Order) -> Vec<PathBuf> {
    let Some(dir) = path.parent().and_then(|p| fs::read_dir(p).ok()) else {
        return Vec::new();
    };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|f| !f.is_dir()))
        .map(|e| e.path())
        .filter(|p| supported(p))
        .collect();
    order.apply(&mut files);
    files
}

pub struct Workers {
    scan: Mailbox<FolderJob>,
    pub order: Order,
    photos: Photos,
    results: Arc<Mutex<Completions>>,
    #[cfg(test)]
    wake_test: mpsc::Receiver<()>,
}

impl Workers {
    pub fn set_raw_previews(&self, enabled: bool) {
        self.photos.set_raw_previews(enabled);
    }

    pub fn new(hwnd: HWND) -> Self {
        let results = Arc::new(Mutex::new(Completions::default()));
        let ready = Arc::downgrade(&results);
        #[cfg(test)]
        let (signal, wake_test) = mpsc::sync_channel(1);
        let id = hwnd as usize;
        let notify = move |event| {
            let Some(ready) = ready.upgrade() else { return };
            if !ready.lock().unwrap().publish(event) {
                return;
            }
            #[cfg(test)]
            let _ = signal.try_send(());
            if id != 0 {
                // SAFETY: only a wake-up, no pointers cross threads.
                unsafe {
                    PostMessageW(id as HWND, READY, 0, 0);
                }
            }
        };
        let scanned = notify.clone();
        let scan = Mailbox::spawn("folder", move |job| match job {
            FolderJob::Scan(session, path, hint, order) => {
                let files = list(&path, order);
                if let Some(hint) = hint
                    && let Some(next) = if order == Order::default() {
                        ultrapxl_core::next_after(&files, &path)
                    } else {
                        files
                            .iter()
                            .position(|p| p == &path)
                            .and_then(|i| files.get(i + 1))
                            .map(PathBuf::as_path)
                    }
                {
                    let _ = hint.set(next.to_owned());
                }
                scanned(Event::Listed(session, files));
            }
            FolderJob::Release(photo) => drop(photo),
        });
        let photos = Photos::spawn(notify);
        Self {
            scan,
            order: Order::default(),
            photos,
            results,
            #[cfg(test)]
            wake_test,
        }
    }
    pub fn enable_profile(&self) {
        self.photos.enable_profile();
    }
    pub fn profile(&self) -> LoadProfile {
        self.photos.profile()
    }
    fn scan(&self, session: u64, path: PathBuf, hint: Option<Arc<OnceLock<PathBuf>>>) {
        {
            let mut results = self.results.lock().unwrap();
            results.session = session;
            results.listing = None;
        }
        self.scan
            .send(FolderJob::Scan(session, path, hint, self.order))
    }
    pub fn select(
        &self,
        generation: u64,
        path: &Path,
        previous: Option<(PathBuf, Arc<Photo>)>,
        neighbors: [Option<&Path>; 2],
        opening: Option<(u64, bool)>,
    ) {
        self.results.lock().unwrap().select(generation);
        let hint = opening
            .filter(|(_, visible)| *visible)
            .map(|_| Arc::new(OnceLock::new()));
        if let Some(old) = self
            .photos
            .select(generation, path, previous, neighbors, hint.clone())
        {
            self.release(old);
        }
        if let Some((session, _)) = opening {
            self.scan(session, path.to_owned(), hint);
        }
    }
    pub fn release(&self, old: Arc<Photo>) {
        if old.image.storage_len() >= 8 << 20 && Arc::strong_count(&old) == 1 {
            let mut slot = self.scan.pending.lock().unwrap();
            if slot.is_none() {
                *slot = Some(FolderJob::Release(old));
                let _ = self.scan.wake.try_send(());
            }
        }
    }
    pub fn prepare(&self, neighbors: [Option<&Path>; 2]) {
        self.photos.predict(neighbors);
    }
    pub fn thin(&self) {
        self.photos.thin();
    }
    pub fn discard(&self) {
        self.photos.discard();
    }
    pub fn take_event(&self) -> Option<Event> {
        self.results.lock().unwrap().take()
    }
    #[cfg(test)]
    pub fn wait_event(&self) -> Event {
        loop {
            if let Some(event) = self.take_event() {
                return event;
            }
            self.wake_test
                .recv_timeout(Duration::from_secs(5))
                .expect("worker timed out");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("ultrapxl-image/tests/fixtures/grid.png")
    }

    #[test]
    fn a_retired_frame_cannot_displace_a_new_folder_scan() {
        let workers = Workers::new(std::ptr::null_mut());
        let path = fixture();
        let large = || {
            Arc::new(Photo {
                revision: Revision(0, 0, 0),
                image: Image {
                    width: 2048,
                    height: 1024,
                    pixels: vec![0; 8 << 20],
                }
                .into(),
                decode_us: 0,
                codec: "test",
                candidate: false,
            })
        };
        let retired = large();
        let weak = Arc::downgrade(&retired);
        workers.release(retired);
        workers.scan(5, path.clone(), None);
        workers.release(large());
        let Event::Listed(5, files) = workers.wait_event() else {
            panic!("lost scan")
        };
        assert!(files.contains(&path));
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn superseding_an_unread_frame_releases_pixels_and_rejects_late_results() {
        let path = fixture();
        let mut decoder = Decoder::default();
        let photo = decode(
            &mut decoder,
            &path,
            revision(&path).unwrap(),
            |_| true,
            &Cancellation::default(),
        )
        .unwrap();
        let weak = Arc::downgrade(&photo);
        let mut queue = Completions::default();
        queue.select(1);
        assert!(queue.publish(Event::Loaded(1, Ok(photo))));
        queue.select(2);
        assert!(weak.upgrade().is_none());
        assert!(!queue.publish(Event::Loaded(1, Err("late".into()))));
        assert!(queue.take().is_none());
        assert!(queue.publish(Event::Loaded(2, Err("current".into()))));
        assert!(matches!(queue.take(), Some(Event::Loaded(2, _))));
    }

    #[test]
    fn listing_and_photo_share_one_wake_without_losing_either_event() {
        let mut queue = Completions {
            session: 2,
            ..Default::default()
        };
        queue.select(3);
        assert!(!queue.publish(Event::Listed(1, vec![])));
        assert!(queue.publish(Event::Loaded(3, Err("failed".into()))));
        assert!(!queue.publish(Event::Listed(2, vec![])));
        assert!(matches!(queue.take(), Some(Event::Listed(2, _))));
        assert!(matches!(queue.take(), Some(Event::Loaded(3, _))));
        assert!(queue.take().is_none());
    }
}
