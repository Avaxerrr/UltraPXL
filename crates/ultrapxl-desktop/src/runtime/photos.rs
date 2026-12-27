//! The foreground lane stays available even if both neighboring files have
//! slow, non-interruptible codecs. Only metadata and scheduling use the mutex.
use super::{Event, Photo, Revision, budget, decode, revision, speculative_revision};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use ultrapxl_core::CachePolicy;
use ultrapxl_image::{Cancellation, Decoder};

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
    pub codec: &'static str,
    pub reserved_bytes: usize,
    pub cached_bytes: usize,
}

// Only a developed frame may satisfy a load, enter history or be exported.
enum Prepared {
    Final(Arc<Photo>),
    Preview(Arc<Photo>),
}

impl Prepared {
    fn bytes(&self) -> usize {
        match self {
            Self::Final(p) | Self::Preview(p) => p.image.bgra_len(),
        }
    }
}

fn camera_preview(path: &Path, rev: Revision, cancel: &Cancellation) -> Option<Arc<Photo>> {
    let image = ultrapxl_image::raw_preview(path, cancel)?;
    (cancel.current() && revision(path) == Some(rev)).then(|| {
        Arc::new(Photo {
            image: image.into(),
            revision: rev,
            candidate: false,
            decode_us: 0,
            codec: "camera preview",
        })
    })
}

struct Selection {
    page: Option<(u32, Revision)>,
    raw_preview: bool,
    assist_cold: bool,
    cancel: Cancellation,
    first_neighbor: Option<Arc<OnceLock<PathBuf>>>,
    profile: Option<LoadProfile>,
    id: u64,
    path: PathBuf,
    hit: Option<Prepared>,
}

impl Selection {
    fn preview(&mut self) -> Option<Arc<Photo>> {
        if !self.raw_preview
            || matches!(self.hit, Some(Prepared::Final(_)))
            || !ultrapxl_image::camera_raw(&self.path)
        {
            return None;
        }
        let rev = revision(&self.path)?;
        if let Some(Prepared::Preview(photo)) = self.hit.take()
            && photo.revision == rev
        {
            return Some(photo);
        }
        camera_preview(&self.path, rev, &self.cancel)
    }

    fn load(&mut self, decoder: &mut Decoder) -> Result<Arc<Photo>, String> {
        let started = self.profile.as_ref().map(|_| Instant::now());
        let rev = revision(&self.path)
            .ok_or("Can't access this file. It may have moved or been deleted.")?;
        if let (Some(start), Some(info)) = (started, &mut self.profile) {
            info.revision_us = start.elapsed().as_micros();
        }
        // A file-keyed prediction can only supply the default frame. Page
        // selections always validate the original file and decode explicitly.
        if let Some((index, source)) = self.page {
            if source != rev {
                return Err("The file changed. Reload before selecting a page.".into());
            }
            return decode(
                decoder,
                &self.path,
                rev,
                Some(index),
                |_| true,
                &self.cancel,
            );
        }
        if let Some(Prepared::Final(photo)) = self.hit.take()
            && photo.revision == rev
        {
            return Ok(photo);
        }
        if let Some(info) = &mut self.profile {
            info.source = "demand";
        }
        decode(decoder, &self.path, rev, None, |_| true, &self.cancel)
    }
}

struct Flight {
    cancel: Cancellation,
    path: PathBuf,
    bytes: usize,
}

#[derive(Default)]
struct Queue {
    skip_raw_preview: bool,
    developing: bool,
    foreground: Cancellation,
    opening: Option<u64>,
    closed: bool,
    profile: Option<LoadProfile>,
    pending: Option<Selection>,
    wanted: Vec<PathBuf>,
    ready: Vec<(PathBuf, Prepared)>,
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
            retired.take().map(|(_, p)| Prepared::Final(p))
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
        self.foreground.cancel();
        self.foreground = Cancellation::default();
        self.pending = Some(Selection {
            page: None,
            raw_preview: !self.skip_raw_preview,
            assist_cold: cold
                && self.developing
                && policy.camera_preview()
                && ultrapxl_image::camera_raw(path),
            cancel: self.foreground.clone(),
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
        if cold || (!history && ultrapxl_image::camera_raw(path)) {
            // Don't launch more decoders against a cold foreground read.
            // A prepared camera JPEG still leaves the sensor decode ahead.
            // Viewer::accept refreshes the plan once the preview arrives.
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
        // Allow one local camera JPEG only when memory is plentiful.
        // A speculative job never unpacks a RAW sensor.
        let allow_raw = !self.skip_raw_preview && policy.camera_preview();
        self.wanted.extend(
            near.filter(|p| allow_raw || !ultrapxl_image::camera_raw(p))
                .map(PathBuf::from),
        );
        if policy.second_neighbor() {
            self.wanted.extend(
                far.filter(|p| !ultrapxl_image::camera_raw(p))
                    .map(PathBuf::from),
            );
        }
        self.ready.retain(|(path, _)| self.wanted.contains(path));
        self.trim(policy.bytes);
        self.cancel_unused();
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
        self.cancel_unused();
    }

    fn discard(&mut self) {
        self.opening = None;
        self.wanted.clear();
        self.ready.clear();
        self.history = None;
        self.expiry = None;
        self.thin_at = None;
        self.cancel_unused();
    }

    fn cancel_unused(&self) {
        // A prediction promoted to the selection must survive inspection,
        // expiry and minimize. Canceled speculative allocations stay charged
        // until finish, even if the plan has already changed.
        for job in &self.running {
            let selected = self.pending.as_ref().is_some_and(|s| s.path == job.path);
            if self.closed || (!selected && !self.wanted.contains(&job.path)) {
                job.cancel.cancel();
            }
        }
    }

    // Charge the expanded size. A compact giant still must never enter
    // the preload or reversal cache simply because it has fewer channels.
    fn occupied(&self) -> usize {
        let ready: usize = self.ready.iter().map(|(_, p)| p.bytes()).sum();
        let reserved = self.reserved();
        let back = self.history.as_ref().map_or(0, |(_, p)| p.image.bgra_len());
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
            .is_some_and(|(_, back)| !policy.retain_history(back.image.bgra_len(), total))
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
        self.developing = ultrapxl_image::camera_raw(&pending.path);
        self.pending.take()
    }

    // A canceled sensor decode can still occupy the foreground worker.
    // A free worker can deliver a prepared JPEG or start a missing one
    // during cancellation. Move the selection so the final cannot overtake it.
    fn assist_preview(&mut self) -> Option<Selection> {
        self.pending.take_if(|s| {
            s.raw_preview && (matches!(s.hit, Some(Prepared::Preview(_))) || s.assist_cold)
        })
    }

    fn resume(&mut self, mut selection: Selection) {
        if selection.cancel.current() && !self.closed {
            debug_assert!(self.pending.is_none());
            selection.raw_preview = false;
            self.pending = Some(selection);
        }
    }

    fn prediction(&mut self) -> Option<(PathBuf, Cancellation)> {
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
        let cancel = Cancellation::default();
        self.running.push(Flight {
            cancel: cancel.clone(),
            path: path.clone(),
            bytes: 0,
        });
        Some((path, cancel))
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

    fn finish(&mut self, path: PathBuf, photo: Option<Prepared>, policy: CachePolicy) {
        let index = self
            .running
            .iter()
            .position(|job| job.path == path)
            .unwrap();
        let job = self.running.swap_remove(index);
        if let Some(pending) = &mut self.pending
            && pending.path == path
        {
            // A declined prediction falls back to the normal unrestricted load.
            pending.hit = photo;
        } else if self.wanted.contains(&path) {
            if matches!(photo, Some(Prepared::Preview(_))) && !policy.camera_preview() {
                self.wanted.retain(|p| p != &path);
            } else if let Some(photo) = photo {
                self.ready.push((path, photo));
                self.trim(policy.bytes);
            } else if job.cancel.current() {
                // Do not spin on unsupported, unavailable, or oversized files.
                // A canceled path wanted again after a reversal can retry.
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
    Preview(Selection),
    Predict(PathBuf, Cancellation),
}

impl Shared {
    fn next(&self, foreground: bool) -> Option<Job> {
        let mut q = self.queue.lock().unwrap();
        if foreground {
            q.developing = false;
        }
        while !q.closed {
            q.expire(Instant::now());
            let job = if foreground {
                q.selection().map(Job::Load)
            } else if let Some(selection) = q.assist_preview() {
                Some(Job::Preview(selection))
            } else {
                q.prediction()
                    .map(|(path, cancel)| Job::Predict(path, cancel))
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

    fn prepare(
        &self,
        decoder: &mut Decoder,
        path: &Path,
        cancel: &Cancellation,
    ) -> Option<Prepared> {
        let policy = budget();
        let limit = policy.bytes;
        if !cancel.current() || limit == 0 {
            return None;
        }
        let rev = speculative_revision(path)?;
        if ultrapxl_image::camera_raw(path) {
            if !policy.camera_preview()
                || !self.queue.lock().unwrap().reserve(
                    path,
                    ultrapxl_image::MAX_PREVIEW_BYTES,
                    limit,
                )
            {
                return None;
            }
            self.wake.notify_all();
            return camera_preview(path, rev, cancel).map(Prepared::Preview);
        }
        if rev.bytes > limit as u64 {
            return None;
        }
        decode(
            decoder,
            path,
            rev,
            None,
            |bytes| {
                let admitted = self.queue.lock().unwrap().reserve(path, bytes, limit);
                self.wake.notify_all();
                admitted
            },
            cancel,
        )
        .ok()
        .map(Prepared::Final)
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
                            Job::Preview(mut s) => {
                                if s.cancel.current()
                                    && let Some(frame) = s.preview()
                                {
                                    notify(Event::Preview(s.id, frame));
                                }
                                pool.queue.lock().unwrap().resume(s);
                                pool.wake.notify_all();
                            }
                            Job::Load(mut s) => {
                                if !s.cancel.current() {
                                    continue;
                                }
                                if let Some(frame) = s.preview() {
                                    notify(Event::Preview(s.id, frame));
                                }
                                let result = s.load(&mut decoder);
                                if !s.cancel.current() {
                                    continue;
                                }
                                if let (Some(mut info), Ok(photo)) = (s.profile, &result) {
                                    info.decode_us = photo.decode_us;
                                    info.codec = photo.codec;
                                    pool.queue.lock().unwrap().profile = Some(info);
                                }
                                let hint = s
                                    .first_neighbor
                                    .as_ref()
                                    .and_then(|cell| cell.get())
                                    .filter(|_| {
                                        result.as_ref().is_ok_and(|p| {
                                            p.image.bgra_len() <= ultrapxl_image::NORMAL_FRAME_BYTES
                                        })
                                    });
                                notify(Event::Loaded(s.id, result));
                                if let Some(next) = hint {
                                    let policy = budget();
                                    pool.queue.lock().unwrap().prime(s.id, next, policy);
                                    pool.wake.notify_all();
                                }
                            }
                            Job::Predict(path, cancel) => {
                                let photo = pool.prepare(&mut decoder, &path, &cancel);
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

    pub(super) fn set_raw_previews(&self, enabled: bool) {
        let mut q = self.0.queue.lock().unwrap();
        q.skip_raw_preview = !enabled;
        if !enabled {
            q.wanted.retain(|p| !ultrapxl_image::camera_raw(p));
            q.ready.retain(|(_, p)| matches!(p, Prepared::Final(_)));
            if let Some(pending) = &mut q.pending {
                pending.raw_preview = false;
            }
            q.cancel_unused();
        }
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

    pub(super) fn select_page(
        &self,
        id: u64,
        path: &Path,
        index: u32,
        source: Revision,
    ) -> Option<Arc<Photo>> {
        let policy = budget();
        let mut q = self.0.queue.lock().unwrap();
        let retired = q.select(id, path, None, [None, None], policy);
        let request = q.pending.as_mut().unwrap();
        request.page = Some((index, source));
        drop(q);
        self.0.wake.notify_all();
        retired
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

    pub(super) fn stop(&self) {
        let mut q = self.0.queue.lock().unwrap();
        q.foreground.cancel();
        q.pending = None;
        q.discard();
        self.0.wake.notify_all();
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
        q.foreground.cancel();
        q.discard();
        self.0.wake.notify_all();
    }
}

#[cfg(test)]
mod tests;
