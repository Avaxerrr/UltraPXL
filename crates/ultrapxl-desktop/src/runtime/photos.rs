//! The foreground lane stays available even if both neighboring files have
//! slow, non-interruptible codecs. Only metadata and scheduling use the mutex.
use super::{Event, Photo, Revision, budget, decode, revision};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use ultrapxl_core::CachePolicy;
use ultrapxl_image::Decoder;

const BURST: Duration = Duration::from_secs(1);
const IDLE: Duration = Duration::from_secs(4);
type Entry = (PathBuf, Arc<Photo>);

/// Diagnostic values for one selection. Decode time includes background
/// work, so it must never be added to the foreground wait.
#[derive(Default, Clone, Copy)]
pub struct LoadProfile {
    pub source: &'static str,
    pub lookup_us: u128,
    pub revision_us: u128,
    pub decode_us: u128,
    pub reserved_bytes: usize,
    pub cached_bytes: usize,
}

struct Selection {
    first_neighbor: Option<Arc<OnceLock<PathBuf>>>,
    profile: Option<LoadProfile>,
    id: u64,
    path: PathBuf,
    hit: Option<Arc<Photo>>,
}

impl Selection {
    fn load(&mut self, decoder: &mut Decoder) -> Result<Arc<Photo>, String> {
        let started = self.profile.as_ref().map(|_| Instant::now());
        let rev = revision(&self.path)
            .ok_or("Can't access this file. It may have moved or been deleted.")?;
        if let (Some(start), Some(info)) = (started, &mut self.profile) {
            info.revision_us = start.elapsed().as_micros();
        }
        if let Some(photo) = self.hit.take()
            && photo.revision == rev
        {
            return Ok(photo);
        }
        if let Some(info) = &mut self.profile {
            info.source = "demand";
        }
        decode(decoder, &self.path, rev, |_| true)
    }
}

struct Flight {
    path: PathBuf,
    bytes: usize,
}

#[derive(Default)]
struct Queue {
    opening: Option<u64>,
    closed: bool,
    profile: Option<LoadProfile>,
    pending: Option<Selection>,
    wanted: Vec<PathBuf>,
    ready: Vec<Entry>,
    history: Option<Entry>,
    running: Vec<Flight>,
    thin_at: Option<Instant>,
    expiry: Option<Instant>,
}

impl Queue {
    fn select(
        &mut self,
        id: u64,
        path: &Path,
        previous: Option<Entry>,
        neighbors: [Option<&Path>; 2],
        policy: CachePolicy,
    ) -> Option<Arc<Photo>> {
        let start = self.profile.as_ref().map(|_| Instant::now());
        let mut retired = self.history.take();
        let history = retired.as_ref().is_some_and(|(p, _)| p == path);
        let hit = if history {
            retired.take().map(|(_, p)| p)
        } else {
            self.ready
                .iter()
                .position(|(p, _)| p == path)
                .map(|i| self.ready.swap_remove(i).1)
        };
        let cold = hit.is_none() && !self.running.iter().any(|job| job.path == path);
        let profile = start.map(|t| LoadProfile {
            lookup_us: t.elapsed().as_micros(),
            source: if history {
                "history"
            } else if hit.is_some() {
                "ready"
            } else if cold {
                "demand"
            } else {
                "in_flight"
            },
            ..Default::default()
        });
        self.pending = Some(Selection {
            first_neighbor: None,
            profile,
            id,
            path: path.into(),
            hit,
        });
        self.history = previous;
        // Publish the new selection and travel direction atomically. A
        // running neighbor must never see a transient empty prediction list.
        self.predict(neighbors, policy);
        if cold {
            // Don't launch more decoders against a cold foreground read.
            // Viewer::accept refreshes the plan when the frame arrives.
            self.wanted
                .retain(|p| self.running.iter().any(|job| job.path == *p));
        }
        retired.map(|(_, photo)| photo)
    }

    // Startup can still be inside Direct2D initialization. If the scan
    // already supplied a neighbor, use that time after the first decode.
    // A newer selection, inspection, or minimize invalidates the hint.
    fn prime(&mut self, id: u64, next: &Path, policy: CachePolicy) {
        if self.opening == Some(id) {
            self.predict([Some(next), None], policy);
        }
    }

    fn predict(&mut self, [near, far]: [Option<&Path>; 2], policy: CachePolicy) {
        self.opening = None;
        if policy.bytes == 0 {
            self.discard();
            return;
        }
        self.wanted.clear();
        self.wanted.extend(near.map(PathBuf::from));
        if policy.second_neighbor() {
            self.wanted.extend(far.map(PathBuf::from));
        }
        self.ready.retain(|(path, _)| self.wanted.contains(path));
        self.trim(policy.bytes);
        let now = Instant::now();
        self.thin_at = (self.history.is_some() || self.wanted.len() > 1).then_some(now + BURST);
        self.expiry = Some(now + IDLE);
    }

    fn expire(&mut self, now: Instant) {
        if self.expiry.is_some_and(|t| now >= t) {
            self.discard();
        } else if self.thin_at.is_some_and(|t| now >= t) {
            self.thin();
        }
    }

    fn thin(&mut self) {
        self.opening = None;
        self.thin_at = None;
        self.history = None;
        self.wanted.truncate(1);
        self.ready.retain(|(path, _)| self.wanted.contains(path));
    }

    fn discard(&mut self) {
        self.opening = None;
        self.wanted.clear();
        self.ready.clear();
        self.history = None;
        self.expiry = None;
        self.thin_at = None;
    }

    fn occupied(&self) -> usize {
        let ready: usize = self.ready.iter().map(|(_, p)| p.image.pixels.len()).sum();
        let reserved = self.reserved();
        let back = self
            .history
            .as_ref()
            .map_or(0, |(_, p)| p.image.pixels.len());
        ready + reserved + back
    }

    fn reserved(&self) -> usize {
        self.running
            .iter()
            .filter(|job| !self.pending.as_ref().is_some_and(|s| s.path == job.path))
            .map(|job| job.bytes)
            .sum()
    }

    fn trim_history(&mut self, limit: usize, total: usize) {
        let policy = CachePolicy { bytes: limit };
        if self
            .history
            .as_ref()
            .is_some_and(|(_, back)| !policy.retain_history(back.image.pixels.len(), total))
        {
            self.history = None;
        }
    }

    fn trim(&mut self, limit: usize) {
        self.trim_history(limit, self.occupied());
        while self.occupied() > limit {
            let Some((path, _)) = self.ready.pop() else {
                break;
            };
            self.wanted.retain(|p| p != &path);
        }
    }

    fn selection(&mut self) -> Option<Selection> {
        let pending = self.pending.as_ref()?;
        // Promote the prediction, including one still inside its decoder.
        if self.running.iter().any(|job| job.path == pending.path) {
            return None;
        }
        self.pending.take()
    }

    fn prediction(&mut self) -> Option<PathBuf> {
        // Give the nearest frame first access to the budget. The other
        // decoder may start as soon as those dimensions have been read.
        if self.running.iter().any(|job| job.bytes == 0) {
            return None;
        }
        let path = self
            .wanted
            .iter()
            .find(|p| {
                !self.running.iter().any(|job| job.path == **p)
                    && !self.ready.iter().any(|(ready, _)| ready == *p)
                    && !self.history.as_ref().is_some_and(|(back, _)| back == *p)
            })?
            .clone();
        self.running.push(Flight {
            path: path.clone(),
            bytes: 0,
        });
        Some(path)
    }

    fn reserve(&mut self, path: &Path, bytes: usize, limit: usize) -> bool {
        if self.closed {
            return false;
        }
        let selected = self.pending.as_ref().is_some_and(|s| s.path == path);
        if !selected && (!self.wanted.iter().any(|p| p == path) || bytes > limit) {
            return false;
        }
        let room = if selected { usize::MAX } else { limit - bytes };
        if !selected {
            self.trim_history(limit, self.occupied() + bytes);
        }
        if self.occupied() > room {
            return false;
        }
        self.running
            .iter_mut()
            .find(|job| job.path == path)
            .unwrap()
            .bytes = bytes;
        true
    }

    fn finish(&mut self, path: PathBuf, photo: Option<Arc<Photo>>, policy: CachePolicy) {
        self.running.retain(|job| job.path != path);
        if let Some(pending) = &mut self.pending
            && pending.path == path
        {
            // A declined prediction falls back to the normal unrestricted load.
            pending.hit = photo;
        } else if self.wanted.contains(&path) {
            if let Some(photo) = photo {
                self.ready.push((path, photo));
                self.trim(policy.bytes);
            } else {
                // Do not spin on unsupported, unavailable, or oversized files.
                self.wanted.retain(|p| p != &path);
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

enum Job {
    Load(Selection),
    Predict(PathBuf),
}

impl Shared {
    fn next(&self, foreground: bool) -> Option<Job> {
        let mut q = self.queue.lock().unwrap();
        while !q.closed {
            q.expire(Instant::now());
            let job = if foreground {
                q.selection().map(Job::Load)
            } else {
                q.prediction().map(Job::Predict)
            };
            if job.is_some() {
                return job;
            }
            q = match q.thin_at.or(q.expiry) {
                Some(t) => {
                    self.wake
                        .wait_timeout(q, t.saturating_duration_since(Instant::now()))
                        .unwrap()
                        .0
                }
                None => self.wake.wait(q).unwrap(),
            };
        }
        None
    }

    fn prepare(&self, decoder: &mut Decoder, path: &Path) -> Option<Arc<Photo>> {
        let limit = budget().bytes;
        if limit == 0 || path.to_string_lossy().starts_with(r"\\") {
            return None;
        }
        let m = fs::symlink_metadata(path).ok()?;
        // Skip reparse points, offline/cloud placeholders and large inputs.
        if !m.is_file()
            || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
            || m.len() > limit as u64
        {
            return None;
        }
        let rev = Revision(m.creation_time(), m.last_write_time(), m.file_size());
        decode(decoder, path, rev, |bytes| {
            let admitted = self.queue.lock().unwrap().reserve(path, bytes, limit);
            self.wake.notify_all();
            admitted
        })
        .ok()
    }
}

pub(super) struct Photos(Arc<Shared>);

impl Photos {
    pub(super) fn spawn(notify: impl Fn(Event) + Send + 'static + Clone) -> Self {
        let shared = Arc::new(Shared::default());
        for (name, foreground) in [("photo", true), ("near", false), ("ahead", false)] {
            let pool = shared.clone();
            let notify = notify.clone();
            thread::Builder::new()
                .name(name.into())
                .spawn(move || {
                    let mut decoder = Decoder::default();
                    while let Some(job) = pool.next(foreground) {
                        match job {
                            Job::Load(mut s) => {
                                let result = s.load(&mut decoder);
                                if let (Some(mut info), Ok(photo)) = (s.profile, &result) {
                                    info.decode_us = photo.decode_us;
                                    pool.queue.lock().unwrap().profile = Some(info);
                                }
                                let hint = s
                                    .first_neighbor
                                    .as_ref()
                                    .and_then(|cell| cell.get())
                                    .filter(|_| result.is_ok());
                                notify(Event::Loaded(s.id, result));
                                if let Some(next) = hint {
                                    let policy = budget();
                                    pool.queue.lock().unwrap().prime(s.id, next, policy);
                                    pool.wake.notify_all();
                                }
                            }
                            Job::Predict(path) => {
                                let photo = pool.prepare(&mut decoder, &path);
                                let policy = budget();
                                pool.queue.lock().unwrap().finish(path, photo, policy);
                                pool.wake.notify_all();
                            }
                        }
                    }
                })
                .expect("photo worker");
        }
        Self(shared)
    }

    pub(super) fn enable_profile(&self) {
        self.0.queue.lock().unwrap().profile = Some(LoadProfile::default());
    }

    pub(super) fn profile(&self) -> LoadProfile {
        let q = self.0.queue.lock().unwrap();
        let reserved_bytes = q.reserved();
        LoadProfile {
            cached_bytes: q.occupied() - reserved_bytes,
            reserved_bytes,
            ..q.profile.unwrap_or_default()
        }
    }

    pub(super) fn select(
        &self,
        id: u64,
        path: &Path,
        previous: Option<Entry>,
        neighbors: [Option<&Path>; 2],
        first_neighbor: Option<Arc<OnceLock<PathBuf>>>,
    ) -> Option<Arc<Photo>> {
        let policy = budget();
        let mut q = self.0.queue.lock().unwrap();
        let retired = q.select(id, path, previous, neighbors, policy);
        if first_neighbor.is_some() {
            q.opening = Some(id);
            q.pending.as_mut().unwrap().first_neighbor = first_neighbor;
        }
        drop(q);
        self.0.wake.notify_all();
        retired
    }

    pub(super) fn predict(&self, neighbors: [Option<&Path>; 2]) {
        let policy = budget();
        self.0.queue.lock().unwrap().predict(neighbors, policy);
        self.0.wake.notify_all();
    }

    pub(super) fn thin(&self) {
        self.0.queue.lock().unwrap().thin();
    }

    pub(super) fn discard(&self) {
        self.0.queue.lock().unwrap().discard();
        self.0.wake.notify_all();
    }
}

impl Drop for Photos {
    fn drop(&mut self) {
        let mut q = self.0.queue.lock().unwrap();
        q.closed = true;
        q.discard();
        self.0.wake.notify_all();
    }
}

#[cfg(test)]
mod tests;
