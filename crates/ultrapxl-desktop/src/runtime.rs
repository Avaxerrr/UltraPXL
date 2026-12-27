//! Directory discovery and photo scheduling run independently.
pub mod extras;
mod files;
mod photos;
pub(crate) mod updates;
mod watch;
pub(crate) use files::local_revision;
use files::speculative_revision;
pub use files::{Revision, revision};
pub mod audio;
pub(crate) mod media;
pub(crate) use media::shutdown_players;
pub mod playback;
pub mod precision;
pub mod video;
use crate::prefs::SortBy;
pub use photos::LoadProfile;
use photos::Photos;

use std::{
    fs,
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

pub type Predictions<'a> = [Option<&'a Path>; CachePolicy::MAX_RAW_AHEAD];

pub const READY: u32 = WM_APP + 5;
#[cfg(test)]
use std::time::Duration;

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
    Dirty(u64),
    Refreshed(u64, watch::Snapshot),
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
    dirty: Option<Event>,
    photo: Option<Event>,
}

impl Completions {
    fn select(&mut self, generation: u64) {
        self.generation = generation;
        self.photo = None;
    }

    // Post one wake per batch, even if both workers finish before the UI pumps.
    fn publish(&mut self, event: Event) -> bool {
        let wake = self.listing.is_none() && self.photo.is_none() && self.dirty.is_none();
        match event {
            Event::Listed(id, _) | Event::Refreshed(id, _) if id == self.session => {
                self.listing = Some(event)
            }
            Event::Dirty(id) if id == self.session => self.dirty = Some(event),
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
        self.listing
            .take()
            .or_else(|| self.photo.take())
            .or_else(|| self.dirty.take())
    }
}

// Reuse the directory worker, which is normally idle during browsing, to
// release large pixel allocations off the input thread. A scan always wins.
enum FolderJob {
    Scan(u64, PathBuf, Option<Arc<OnceLock<PathBuf>>>, Order, bool),
    Refresh(u64, u64, PathBuf, Option<Revision>, Order),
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

/// Private resident RAM is distinct from private commit and shared pages.
pub(crate) fn memory_counters()
-> Option<windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2> {
    // SAFETY: the current process pseudo-handle needs no close.
    process_memory(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() })
}

pub(crate) fn resident_memory() -> Option<String> {
    let mut total = memory_counters()?;
    media::include_players(&mut total);
    Some(if total.PrivateWorkingSetSize > 0 {
        format!("RAM  {} MiB", total.PrivateWorkingSetSize.div_ceil(1 << 20))
    } else {
        format!("WS  {} MiB", total.WorkingSetSize.div_ceil(1 << 20))
    })
}

fn process_memory(
    process: windows_sys::Win32::Foundation::HANDLE,
) -> Option<windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2> {
    use windows_sys::Win32::System::ProcessStatus::*;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the caller holds the process handle alive and the buffer
    // is initialized and sized for the extended structure.
    let ok = unsafe { K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), counters.cb) };
    (ok != 0).then_some(counters)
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
    page: Option<u32>,
    admit: impl FnOnce(usize) -> bool,
    cancel: &Cancellation,
) -> Result<Arc<Photo>, String> {
    let start = std::time::Instant::now();
    let image = match page {
        Some(index) => decoder.decode_page(path, index, admit, cancel)?,
        None => decoder.decode_for_display(path, admit, cancel)?,
    };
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
pub struct Order(pub SortBy, pub bool, pub bool);

impl Order {
    // Use the data Windows supplied during enumeration. Sorting a network
    // folder by size or date must not open every image or hydrate placeholders.
    fn list(
        self,
        path: &Path,
        movies: bool,
        mut visit: impl FnMut(&Path, &fs::DirEntry),
    ) -> Option<Vec<PathBuf>> {
        use std::os::windows::fs::MetadataExt;
        let mut keys = std::collections::HashMap::new();
        let mut files = Vec::new();
        for entry in fs::read_dir(path.parent()?).ok()? {
            let entry = entry.ok()?;
            if entry.file_type().ok()?.is_dir() {
                continue;
            }
            let file = entry.path();
            if !supported(&file)
                && file != path
                && !(movies && (video::supported(&file) || (self.2 && audio::song(&file))))
            {
                continue;
            }
            visit(&file, &entry);
            if matches!(self.0, SortBy::Date | SortBy::Size) {
                let m = entry.metadata().ok()?;
                let key = if self.0 == SortBy::Date {
                    m.last_write_time()
                } else {
                    m.file_size()
                };
                keys.insert(entry.file_name(), key);
            }
            files.push(file);
        }
        // Always resolve ties in deterministic natural name order.
        ultrapxl_core::sort_paths(&mut files);
        match self.0 {
            SortBy::Name => {}
            SortBy::Date | SortBy::Size => {
                files.sort_by_cached_key(|p| keys[p.file_name().unwrap()])
            }
            SortBy::Type => {
                files.sort_by_cached_key(|p| p.extension().unwrap_or_default().to_ascii_lowercase())
            }
        }
        if self.1 {
            files.reverse()
        }
        Some(files)
    }
}

pub struct Workers {
    scan: Mailbox<FolderJob>,
    live: bool,
    pub order: Order,
    photos: Photos,
    results: Arc<Mutex<Completions>>,
    #[cfg(test)]
    wake_test: mpsc::Receiver<()>,
}

impl Workers {
    pub fn set_raw_options(&self, dir: Option<PathBuf>, gpu: bool) -> bool {
        self.photos.set_raw_options(dir, gpu)
    }
    pub fn set_raw_mode(&self, mode: ultrapxl_core::RawMode) -> bool {
        self.photos.set_raw_mode(mode)
    }
    pub fn raw_mode(&self) -> ultrapxl_core::RawMode {
        self.photos.raw_mode()
    }
    pub fn set_raw_previews(&self, enabled: bool) -> bool {
        self.photos.set_raw_previews(enabled)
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
        let mut subscription = None;
        let scan = Mailbox::spawn("folder", move |job| match job {
            FolderJob::Scan(session, path, hint, order, live) => {
                drop(subscription.take());
                if live {
                    subscription = watch::Watch::start(&path, session, scanned.clone());
                }
                // The non-live benchmark deliberately measures only photos.
                let files = order.list(&path, live, |_, _| {}).unwrap_or_default();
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
                    && !video::supported(next)
                    && !audio::song(next)
                {
                    let _ = hint.set(next.to_owned());
                }
                scanned(Event::Listed(session, files));
            }
            FolderJob::Refresh(session, generation, path, expected, order) => {
                if let Some(snapshot) = watch::snapshot(generation, &path, expected, order) {
                    scanned(Event::Refreshed(session, snapshot));
                }
            }
            FolderJob::Release(photo) => drop(photo),
        });
        let photos = Photos::spawn(notify);
        Self {
            scan,
            live: false,
            order: Order::default(),
            photos,
            results,
            #[cfg(test)]
            wake_test,
        }
    }
    pub fn watch_folders(&mut self) {
        self.live = true;
    }
    pub fn refresh(&self, session: u64, generation: u64, path: &Path, expected: Option<Revision>) {
        self.scan.send(FolderJob::Refresh(
            session,
            generation,
            path.to_owned(),
            expected,
            self.order,
        ));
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
            results.dirty = None;
        }
        self.scan
            .send(FolderJob::Scan(session, path, hint, self.order, self.live))
    }
    pub fn select_page(&self, generation: u64, path: &Path, index: u32, source: Revision) {
        self.results.lock().unwrap().select(generation);
        if let Some(old) = self.photos.select_page(generation, path, index, source) {
            self.release(old);
        }
    }
    pub fn select(
        &self,
        generation: u64,
        path: &Path,
        previous: Option<(PathBuf, Arc<Photo>)>,
        neighbors: Predictions<'_>,
        opening: Option<(u64, bool)>,
    ) {
        self.results.lock().unwrap().select(generation);
        if video::supported(path) {
            self.photos.stop();
            if let Some((session, _)) = opening {
                self.scan(session, path.to_owned(), None);
            }
            return;
        }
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
    pub fn prepare(&self, neighbors: Predictions<'_>) {
        self.photos.predict(neighbors);
    }
    pub fn thin(&self) {
        self.photos.thin();
    }
    pub fn stop_photos(&self) {
        self.photos.stop();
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
                revision: Revision::default(),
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
            None,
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
