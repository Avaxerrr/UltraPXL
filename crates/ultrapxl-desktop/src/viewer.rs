//! Window-local presentation state and the bridge to pure viewer policies.
use crate::{
    prefs::BrowseSpeed,
    runtime::{Event, Photo, Workers},
    ui::{self, Button, Model},
};
use std::{
    collections::VecDeque,
    fmt::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use ultrapxl_core::{Gallery, Viewport};

pub mod audio;
mod inspection;
mod video;
use inspection::Inspection;
pub use video::Status as VideoStatus;
#[cfg(test)]
mod tests;
use windows_sys::Win32::Foundation::HWND;

// Keep preview texture keys separate from incremental gallery generations
// and the descending serials used by animation frames.
fn preview_id(id: u64) -> u64 {
    id ^ (1 << 63)
}

fn selected_track<'a>(tracks: &'a serde_json::Value, kind: &str) -> Option<&'a serde_json::Value> {
    tracks
        .as_array()?
        .iter()
        .find(|t| t["type"] == kind && t["selected"] == true && t["albumart"] != true)
}

fn bitrate(value: &serde_json::Value) -> Option<u64> {
    value.as_f64().map(|v| v.round() as u64).filter(|&v| v > 0)
}

fn rate_label(bits: Option<u64>) -> String {
    match bits {
        Some(n) if n >= 1_000_000 => format!("{:.2} Mbps", n as f64 / 1e6),
        Some(n) if n >= 1000 => format!("{:.0} kbps", n as f64 / 1e3),
        Some(n) => format!("{n} bps"),
        None => "Unavailable".into(),
    }
}

pub struct Viewer {
    pub gallery: Gallery,
    pub view: Viewport,
    pub workers: Workers,
    pub precision: crate::runtime::precision::Inspection,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub dark: bool,
    pub speed: BrowseSpeed,
    pub fullscreen: bool,
    pub maximized: bool,
    pub chrome: bool,
    pub focus: Option<Button>,
    pub contrast: Option<ui::Contrast>,
    pub hover: Option<Button>,
    pub pressed: Option<Button>,
    pub drag: Option<(f32, f32)>,
    pub playing: bool,
    pub error: Option<String>,
    pub loading: bool,
    pub photo: Option<(u64, Arc<Photo>)>,
    page: Option<(ultrapxl_image::Page, crate::runtime::Revision)>,
    movie: Option<video::Movie>,
    video_openings: Option<crate::runtime::video::preview::Openings>,
    pub audio: Option<Box<audio::Player>>,
    pub listening: crate::prefs::Listening,
    sound: video::Sound,
    video_rate: u16,
    autoplay: bool,
    caption_prefs: crate::prefs::CaptionPrefs,
    software_video: bool,
    allow_hdr_preview: bool,
    pub mini: bool,
    video_skip: u16,
    video_precise: bool,
    positions: Option<crate::prefs::Positions>,
    window: usize,
    animated: bool,
    paused: bool,
    single_step: bool,
    player: crate::runtime::playback::Player,
    checkerboard: bool,
    thumbnails: bool,
    info: bool,
    info_scroll: usize,
    inspection: Inspection,
    extras: crate::runtime::extras::Extras,
    session: u64,
    folder_dirty: bool,
    direction: isize,
    minimized: bool,
    fast_browse: bool,
    presented: Option<Instant>,
    taps: VecDeque<isize>,
    tap_armed: bool,
    title: String,
    position: String,
    details: String,
    file_size: String,
    memory: String,
    hovered_tile: Option<isize>,
    zoom: String,
}
impl Viewer {
    pub fn new(hwnd: HWND, dark: bool) -> Self {
        Self {
            gallery: Gallery::default(),
            view: Viewport::default(),
            workers: Workers::new(hwnd),
            precision: Default::default(),
            scale: 1.,
            w: 1.,
            h: 1.,
            dark,
            speed: BrowseSpeed::default(),
            fullscreen: false,
            maximized: false,
            chrome: true,
            focus: None,
            contrast: None,
            hover: None,
            pressed: None,
            drag: None,
            playing: false,
            error: None,
            loading: false,
            photo: None,
            page: None,
            movie: None,
            video_openings: None,
            audio: None,
            listening: Default::default(),
            sound: Default::default(),
            video_rate: 100,
            autoplay: true,
            caption_prefs: Default::default(),
            software_video: false,
            allow_hdr_preview: false,
            mini: false,
            video_skip: 10,
            video_precise: false,
            positions: None,
            window: hwnd as usize,
            animated: false,
            paused: false,
            single_step: false,
            player: Default::default(),
            checkerboard: false,
            thumbnails: false,
            info: false,
            info_scroll: 0,
            inspection: Default::default(),
            extras: Default::default(),
            session: 0,
            folder_dirty: false,
            direction: 1,
            minimized: false,
            fast_browse: false,
            presented: None,
            taps: VecDeque::new(),
            tap_armed: false,
            title: String::new(),
            details: String::new(),
            file_size: String::new(),
            memory: String::new(),
            hovered_tile: None,
            position: String::new(),
            zoom: "Fit".into(),
        }
    }
    /// Hidden submission benchmarks time the initial still, not playback.
    pub fn benchmark(hwnd: HWND) -> Self {
        let mut v = Self::new(hwnd, true);
        v.window = 0;
        v
    }
    pub fn model(&self) -> Model<'_> {
        let (note, note_is_error) = if self.precision.active() {
            let status = if self.precision.frame.is_some() {
                "High precision · Esc for SDR"
            } else {
                "Loading high precision…"
            };
            (Some(status), false)
        } else if self.showing_preview() {
            (Some("Camera preview · Developing RAW…"), false)
        } else {
            (self.player.note.as_deref(), self.player.note.is_some())
        };
        Model {
            video: self.video(),
            audio: self.audio.as_deref(),
            mini: self.mini,
            linear: self
                .precision
                .frame
                .as_ref()
                .filter(|_| self.fullscreen && self.can_interact()),
            reference: self.inspection.reference.as_ref(),
            probe: self.probe(),
            histogram: self.extras.histogram.as_deref(),
            checkerboard: self.checkerboard,
            strip: self.thumbnails,
            tiles: &self.extras.tiles,
            info: self.info,
            location: self.gallery.current().and_then(Path::parent),
            rows: self.movie.as_ref().map_or(&self.extras.rows, |m| &m.rows),
            offset: self.info_scroll,
            note,
            note_is_error,
            w: self.w,
            h: self.h,
            dark: self.dark,
            fullscreen: self.fullscreen,
            chrome: self.chrome,
            maximized: self.maximized,
            title: &self.title,
            position: &self.position,
            details: &self.details,
            file_size: &self.file_size,
            memory: &self.memory,
            hovered_tile: self.hovered_tile,
            zoom: &self.zoom,
            empty: self.gallery.is_empty(),
            error: self.error.as_deref(),
            loading: self.loading,
            has_image: self.photo.is_some(),
            can_zoom_out: !self.view.is_fit(),
            playing: self.playing,
            can_prev: self.gallery.neighbor(-1).is_some(),
            can_next: self.gallery.neighbor(1).is_some(),
            focus: self.focus,
            contrast: self.contrast,
            hover: self.hover,
            pressed: self.pressed,
        }
    }
    pub fn hover_tile(&mut self, tile: Option<isize>) -> bool {
        std::mem::replace(&mut self.hovered_tile, tile) != tile
    }
    pub fn update_memory(&mut self, next: String) -> bool {
        if self.memory == next {
            return false;
        }
        self.memory = next;
        true
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Button> {
        ui::hit(&self.model(), x / self.scale, y / self.scale)
    }
    pub fn resize(&mut self, width: i32, height: i32, dpi: u32, maximized: bool) {
        self.scale = dpi as f32 / 96.;
        self.w = width as f32 / self.scale;
        self.h = height as f32 / self.scale;
        self.maximized = maximized;
        let (_, _, w, h) = self.model().active_canvas();
        self.view.resize(w * self.scale, h * self.scale);
        if let Some(remembered) = &mut self.inspection.remembered {
            remembered.resize(w * self.scale, h * self.scale);
        }
        if self.view.is_fit() && self.zoom != "Fit" {
            self.update_zoom_label();
        }
        if self.thumbnails
            && (self.can_interact() || self.movie.is_some())
            && !self.minimized
            && self.model().strip_capacity().min(self.gallery.len()) != self.extras.tiles.len()
        {
            self.refresh_extras();
        }
    }
    pub fn set_minimized(&mut self, minimized: bool) -> bool {
        if minimized != self.minimized {
            self.minimized = minimized;
            if let Some(p) = &self.audio {
                p.cadence(minimized)
            }
            if let Some(m) = &mut self.movie {
                m.minimize(minimized);
            }
            if minimized {
                self.workers.discard();
                self.video_openings = None;
                self.extras.clear();
            } else {
                self.prepare();
                self.prepare_video_neighbors();
                self.refresh_extras();
            }
            return true;
        }
        false
    }
    fn update_zoom_label(&mut self) {
        self.zoom.clear();
        if self.view.is_fit() {
            self.zoom.push_str("Fit");
        } else {
            write!(self.zoom, "{:.0}%", self.view.scale() * 100.).unwrap();
        }
    }
    pub fn update_labels(&mut self) {
        self.update_zoom_label();
        self.details.clear();
        self.file_size.clear();
        if let Some((_, photo)) = self.displayed() {
            let (mut w, mut h) = (photo.image.width, photo.image.height);
            let bytes = photo.revision.bytes;
            if bytes >= 1_000_000 {
                write!(self.file_size, "{:.1} MB", bytes as f64 / 1_000_000.).unwrap();
            } else if bytes >= 1000 {
                write!(self.file_size, "{:.1} KB", bytes as f64 / 1000.).unwrap();
            } else {
                write!(self.file_size, "{bytes} B").unwrap();
            }
            if self.view.turns() % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let ext = self
                .gallery
                .current()
                .and_then(Path::extension)
                .and_then(|x| x.to_str())
                .unwrap_or("");
            write!(self.details, "{w} × {h}   ·   {ext}").unwrap();
            self.details.make_ascii_uppercase();
            if let Some((page, _)) = self.page {
                let name = if page.icon { "Icon" } else { "Page" };
                write!(
                    self.details,
                    "    {name} {} / {}",
                    page.index + 1,
                    page.count
                )
                .unwrap();
            }
        }
    }
    pub fn zoom(&mut self, amount: f32, point: Option<(f32, f32)>) {
        let model = self.model();
        let (x, y, w, h) = model.active_canvas();
        let (cx, cy) = point
            .map(|(a, b)| {
                let start = if a < x * self.scale && model.reference.is_some() {
                    model.reference_canvas().0
                } else {
                    x
                };
                (a - start * self.scale, b - y * self.scale)
            })
            .unwrap_or((0.5 * w * self.scale, 0.5 * h * self.scale));
        let was_fit = self.view.is_fit();
        self.view.zoom_at(amount, cx, cy);
        if was_fit && !self.view.is_fit() {
            self.inspect();
        }
        self.update_zoom_label();
    }
    /// Keep the nearest prediction, release extra burst frames on inspection.
    pub fn inspect(&mut self) {
        self.fast_browse = false;
        self.workers.thin();
    }
    pub fn open_queue(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths.len() > 1 && paths.iter().all(|p| crate::runtime::audio::song(p)) {
            for p in &mut paths {
                if let Ok(abs) = std::path::absolute(&*p) {
                    *p = abs
                }
            }
            self.gallery.open(paths[0].clone());
            self.listen(paths[0].clone(), paths);
        } else {
            self.open(paths.remove(0))
        }
    }
    pub fn open(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.session += 1;
        self.folder_dirty = false;
        self.taps.clear();
        self.direction = 1;
        self.gallery.open(path);
        self.begin(None);
        // Direct opens can start a silent picture before graphics setup.
        self.prepare_video_opening();
        if !self.comparing() {
            self.inspection.remembered = None;
        }
    }
    /// A repeat is due relative to the first successful draw of this frame.
    /// During a decode or scan, the next paint will schedule it instead.
    pub fn repeat_wait(&self, delta: isize, now: Instant) -> Option<Duration> {
        if self.minimized || self.gallery.is_scanning() || !self.taps.is_empty() {
            return None;
        }
        self.gallery.neighbor(delta)?;
        let elapsed = now.saturating_duration_since(self.presented?);
        Some(self.speed.interval().saturating_sub(elapsed))
    }
    /// A held key is a request to keep moving, not a backlog of future taps.
    pub fn step(&mut self, delta: isize, repeat: bool, now: Instant) -> bool {
        if self.gallery.is_empty() {
            return false;
        }
        if repeat {
            if self.repeat_wait(delta, now) != Some(Duration::ZERO) {
                return false;
            }
        } else if self.presented.is_none() || self.gallery.is_scanning() || !self.taps.is_empty() {
            let reverse = self.taps.is_empty() && delta != self.direction;
            self.taps.push_back(delta);
            if reverse {
                self.prepare();
            }
            return false;
        }
        self.advance(delta, now)
    }
    /// Called only after a successful paint. A repaint of the outgoing photo
    /// or a loading placeholder cannot unlock the next request.
    pub fn did_paint(&mut self, now: Instant) -> bool {
        // The user can move on once a labeled camera preview has actually
        // been drawn. Copy, print, zoom and the slideshow still wait for RAW.
        if (self.loading && !self.showing_preview()) || self.gallery.is_empty() {
            return false;
        }
        self.presented.get_or_insert(now);
        self.refresh_folder();
        // An animation repaint must not keep resetting the one-shot timer.
        if self.gallery.is_scanning() || self.taps.is_empty() || self.tap_armed {
            return false;
        }
        self.tap_armed = true;
        true
    }
    pub fn advance_pending(&mut self) -> bool {
        self.tap_armed = false;
        if self.presented.is_none() || self.gallery.is_scanning() {
            return false;
        }
        while let Some(delta) = self.taps.pop_front() {
            if self.advance(delta, Instant::now()) {
                return true;
            }
        }
        false
    }
    // Absolute jumps and multi-notch wheel requests intentionally supersede taps.
    pub fn navigate(&mut self, delta: isize) {
        self.taps.clear();
        self.advance(delta, Instant::now());
    }
    fn advance(&mut self, delta: isize, now: Instant) -> bool {
        let before = self.gallery.generation();
        let previous = if !self.minimized && matches!(delta, -1 | 1) && self.can_interact() {
            self.gallery
                .current()
                .zip(self.photo.as_ref())
                .map(|(path, (_, p))| (path.to_owned(), p.clone()))
        } else {
            None
        };
        self.direction = delta.signum();
        match delta {
            isize::MIN => self.gallery.home(),
            isize::MAX => self.gallery.end(),
            _ => self.gallery.navigate(delta),
        }
        if before != self.gallery.generation() {
            // Use the time since the frame actually drew. A slow decoder
            // shouldn't make a user holding Right look like a slow reader.
            self.fast_browse = previous.is_some()
                && self.presented.is_some_and(|t| {
                    now.saturating_duration_since(t) <= Duration::from_millis(350)
                });
            self.begin(previous);
            return true;
        }
        false
    }
    pub fn page(&self) -> Option<ultrapxl_image::Page> {
        self.page.filter(|_| !self.loading).map(|(page, _)| page)
    }
    pub fn change_page(&mut self, delta: i32) {
        let Some((mut page, revision)) = self.page else {
            return;
        };
        let Some(next) = page
            .index
            .checked_add_signed(delta)
            .filter(|&n| n < page.count)
        else {
            return;
        };
        if self.loading || self.gallery.is_empty() || next == page.index {
            return;
        }
        // The gallery still points to the same file. Its generation also
        // keys pending decode completions and uploaded textures.
        self.gallery.reload_current();
        self.taps.clear();
        self.reset_for_load();
        page.index = next;
        self.page = Some((page, revision));
        self.workers.select_page(
            self.gallery.generation(),
            self.gallery.current().unwrap(),
            next,
            revision,
        );
    }
    pub fn removed(&mut self) {
        self.taps.clear();
        self.gallery.remove_current();
        self.photo = None;
        self.begin(None);
    }
    fn reset_for_load(&mut self) {
        self.remember_view();
        self.tap_armed = false;
        // Only the original poster is eligible for the navigation cache. Retain
        // the last composited frame for repaints until its replacement loads.
        if self.photo.is_some()
            && let Some((serial, frame)) = self.player.displayed()
        {
            self.photo = Some((serial, frame.clone()));
        }
        if matches!(self.pressed, Some(Button::Seek)) {
            self.pressed = None;
        }
        self.stop_media();
        self.presented = None;
        self.error = None;
        self.drag = None;
        self.loading = self.gallery.current().is_some();
    }
    pub fn audio_events(&mut self) {
        let Some(audio) = &mut self.audio else { return };
        audio.drain();
        audio.cadence(self.minimized);
        self.listening = audio.prefs;
        if let Some(path) = audio.pending_file.take() {
            self.open(path);
            return;
        }
        if let Some(path) = audio.selected.take() {
            self.gallery.open(path.clone());
            self.gallery.set_files(vec![path]);
            self.identify();
        }
    }
    pub fn play_selection(&mut self, paths: Vec<PathBuf>) {
        if let Some(first) = paths.first() {
            self.gallery.open(first.clone());
            self.listen(first.clone(), paths);
        }
    }
    fn listen(&mut self, path: PathBuf, queue: Vec<PathBuf>) {
        let current = self.audio.take();
        self.reset_for_load();
        self.session += 1;
        self.workers.stop_photos();
        self.taps.clear();
        self.folder_dirty = false;
        self.playing = false;
        self.loading = false;
        self.pressed = None;
        self.hover = None;
        self.focus = None;
        if let Some((_, old)) = self.photo.take() {
            self.workers.release(old)
        }
        self.audio = Some(if let Some(mut player) = current {
            player.replace(path, self.workers.order, queue);
            player
        } else {
            Box::new(audio::Player::open(
                self.window,
                path,
                self.listening,
                self.workers.order,
                queue,
            ))
        });
        self.identify();
    }
    fn begin(&mut self, previous: Option<(PathBuf, Arc<Photo>)>) {
        if let Some(path) = self
            .gallery
            .current()
            .filter(|p| crate::runtime::audio::supported(p))
            .map(Path::to_owned)
        {
            self.listen(path, Vec::new());
            return;
        }
        self.fast_browse &= previous.is_some();
        let video = self
            .gallery
            .current()
            .is_some_and(crate::runtime::video::supported);
        let parked = if video && self.error.is_none() {
            self.movie.as_mut().and_then(video::Movie::park)
        } else {
            None
        };
        // A still between two movies ends playback, but its neighbors can
        // still reuse the same revision-checked opening pictures.
        let openings = self.video_openings.take();
        self.reset_for_load();
        if !self.gallery.is_scanning() && !self.gallery.is_empty() {
            self.video_openings = openings;
        }
        if let Some(path) = self.gallery.current() {
            self.workers.select(
                self.gallery.generation(),
                path,
                previous,
                self.predictions(),
                self.gallery
                    .is_scanning()
                    .then_some((self.session, !self.minimized)),
            );
        } else {
            self.workers.discard();
        }
        if video {
            if let Some((_, old)) = self.photo.take() {
                self.workers.release(old);
            }
            let mut movie = video::Movie::new(self.sound);
            movie.status.paused = !self.autoplay;
            movie.status.speed = self.video_rate;
            movie.status.caption_prefs = self.caption_prefs;
            movie.status.software = self.software_video;
            movie.status.skip = self.video_skip;
            movie.status.precise = self.video_precise;
            movie.parked = parked;
            if self.minimized {
                movie.minimize(true);
            }
            self.movie = Some(movie);
            self.loading = false;
            self.update_labels();
            self.refresh_extras();
        }
        self.identify();
    }
    fn identify(&mut self) {
        self.title.clear();
        if let Some(name) = self.gallery.current().and_then(Path::file_name) {
            self.title.push_str(&name.to_string_lossy());
        }
        self.position.clear();
        if let Some(i) = self.gallery.index()
            && !self.gallery.is_scanning()
        {
            write!(self.position, "{} / {}", i + 1, self.gallery.len()).unwrap();
        }
    }
    pub fn showing_preview(&self) -> bool {
        self.loading
            && self
                .photo
                .as_ref()
                .is_some_and(|(id, _)| *id == preview_id(self.gallery.generation()))
    }
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Some(result) = self.workers.take_event() {
            changed = true;
            self.accept(result);
        }
        changed
    }
    // Finish the in-flight selection before reconciling folder changes. A
    // snapshot for an earlier visit must never move a newer selection.
    fn refresh_folder(&mut self) {
        if self.folder_dirty
            && !self.loading
            && !self.gallery.is_scanning()
            && self.presented.is_some()
            && let Some(path) = self.gallery.current()
        {
            self.folder_dirty = false;
            self.workers.refresh(
                self.session,
                self.gallery.generation(),
                path,
                self.photo
                    .as_ref()
                    .map(|(_, p)| p.revision)
                    .or_else(|| self.movie.as_ref()?.revision),
            );
        }
    }
    fn accept(&mut self, result: Event) {
        if self.audio.is_some() {
            return;
        }
        match result {
            Event::Dirty(session) if session == self.session => {
                self.folder_dirty = true;
                self.refresh_folder();
            }
            Event::Refreshed(session, snapshot) if session == self.session => {
                if snapshot.generation != self.gallery.generation() {
                    self.folder_dirty = true;
                    self.refresh_folder();
                    return;
                }
                self.gallery
                    .refresh(snapshot.files, snapshot.renamed.as_deref());
                if snapshot.generation == self.gallery.generation() && snapshot.reload {
                    self.gallery.reload_current();
                }
                if snapshot.generation != self.gallery.generation() {
                    self.workers.discard();
                    if self.gallery.is_empty() {
                        self.taps.clear();
                        self.photo = None;
                    }
                    if self
                        .gallery
                        .current()
                        .is_some_and(|path| snapshot.unavailable.contains(path))
                    {
                        self.stop_media();
                        self.photo = None;
                        self.loading = false;
                        self.error =
                            Some("Choose Reload to open this offline or linked file.".into());
                        self.identify();
                    } else {
                        self.begin(None);
                    }
                } else {
                    self.identify();
                    self.prepare_video_neighbors();
                    if self.thumbnails {
                        self.refresh_extras();
                    }
                }
            }
            Event::Listed(session, files) if session == self.session => {
                let before = self.gallery.generation();
                if self.workers.order == Default::default() {
                    self.gallery.set_files(files);
                } else {
                    self.gallery.set_custom_order(files);
                }
                if self.gallery.generation() != before {
                    self.begin(None);
                } else {
                    self.identify();
                    if !self.loading {
                        self.refresh_extras();
                        self.prepare();
                        self.prepare_video_neighbors();
                    } else if self.showing_preview() {
                        self.prepare_camera_neighbor();
                    }
                }
            }
            Event::Preview(id, photo) if self.loading && id == self.gallery.generation() => {
                // A preview never enters history or export. The final version
                // needs a fresh texture upload, even at identical dimensions.
                self.view.set_image(photo.image.width, photo.image.height);
                if let Some((_, old)) = self.photo.replace((preview_id(id), photo)) {
                    self.workers.release(old);
                }
                self.update_labels();
                self.prepare_camera_neighbor();
            }
            Event::Loaded(id, result) if id == self.gallery.generation() => {
                self.loading = false;
                match result {
                    Ok(photo) => {
                        self.page = photo.image.page().map(|p| (p, photo.revision));
                        self.restore_view(photo.image.width, photo.image.height);
                        if let Some((_, old)) = self.photo.replace((id, photo)) {
                            self.workers.release(old);
                        }
                        self.error = None;
                        if self.window != 0 && self.photo.as_ref().is_some_and(|(_, p)| p.candidate)
                        {
                            self.start_animation();
                        }
                        self.refresh_extras();
                    }
                    Err(msg) => {
                        self.photo = None;
                        self.error = Some(msg);
                    }
                }
                self.update_labels();
                if !self.gallery.is_scanning() {
                    self.prepare();
                    self.prepare_video_neighbors();
                }
            }
            _ => {}
        }
    }
    fn prediction_direction(&self) -> isize {
        let direction = self.taps.front().copied().unwrap_or(self.direction);
        // At a RAW folder boundary the only possible next step is back.
        if self.gallery.neighbor(direction).is_none()
            && self
                .gallery
                .current()
                .is_some_and(ultrapxl_image::camera_raw)
            && self
                .gallery
                .neighbor(-direction)
                .is_some_and(ultrapxl_image::camera_raw)
            && self.workers.raw_mode() == ultrapxl_core::RawMode::Performance
        {
            -direction
        } else {
            direction
        }
    }

    fn predicted_neighbor(&self) -> Option<&Path> {
        if (self.loading && self.photo.is_none())
            || self.minimized
            || self.gallery.is_scanning()
            || self
                .inspection
                .reference
                .as_ref()
                .is_some_and(|r| r.photo.image.storage_len() > 64 << 20)
            || self
                .photo
                .as_ref()
                .is_some_and(|(_, p)| p.image.bgra_len() > ultrapxl_image::NORMAL_FRAME_BYTES)
        {
            return None;
        }
        self.gallery.neighbor(self.prediction_direction())
    }
    fn neighbors(&self) -> [Option<&Path>; 2] {
        let near = self.predicted_neighbor();
        let far = if near.is_some_and(ultrapxl_image::camera_raw) && self.taps.len() <= 1 {
            self.gallery
                .neighbor(2 * self.prediction_direction())
                .filter(|p| {
                    ultrapxl_image::camera_raw(p) || (self.fast_browse && self.taps.is_empty())
                })
        } else if near.is_some() && self.fast_browse && self.taps.is_empty() {
            self.gallery.neighbor(2 * self.direction)
        } else {
            None
        };
        [near, far].map(|p| {
            p.filter(|x| !crate::runtime::video::supported(x) && !crate::runtime::audio::song(x))
        })
    }
    fn predictions(&self) -> crate::runtime::Predictions<'_> {
        let [near, far] = self.neighbors();
        let mut plan = [None; ultrapxl_core::CachePolicy::MAX_RAW_AHEAD];
        plan[..2].copy_from_slice(&[near, far]);
        if near.is_some_and(ultrapxl_image::camera_raw)
            && far.is_some_and(ultrapxl_image::camera_raw)
            && self
                .gallery
                .current()
                .is_some_and(ultrapxl_image::camera_raw)
            && self.workers.raw_mode() == ultrapxl_core::RawMode::Performance
        {
            let direction = self.prediction_direction();
            for (i, slot) in plan.iter_mut().enumerate().skip(2) {
                *slot = self
                    .gallery
                    .neighbor(direction * (i as isize + 1))
                    .filter(|p| ultrapxl_image::camera_raw(p));
                if slot.is_none() {
                    break;
                }
            }
        }
        plan
    }

    // While LibRaw is busy, the queue only starts camera JPEGs.
    fn prepare_camera_neighbor(&self) {
        let mut plan = self.predictions();
        if plan[0].is_some_and(ultrapxl_image::camera_raw) {
            plan[1] = plan[1].filter(|p| ultrapxl_image::camera_raw(p));
            self.workers.prepare(plan);
        }
    }
    fn prepare(&self) {
        self.workers.prepare(self.predictions());
    }
    fn stop_media(&mut self) {
        if let Some(audio) = self.audio.take() {
            self.listening = audio.prefs;
        }
        self.remember_video();
        self.movie = None;
        self.video_openings = None;
        self.page = None;
        self.precision.clear();
        self.player.stop();
        self.animated = false;
        self.single_step = false;
        self.paused = false;
        self.extras.clear();
    }
    pub fn display_failed(&mut self) {
        self.stop_media();
        self.photo = None;
        self.error = Some("This image could not be displayed on this graphics device.".into());
    }
    pub fn animation_state(&self) -> (bool, bool) {
        (self.animated, self.paused)
    }
    pub fn toggle_info(&mut self) {
        if self.can_interact() || self.movie.is_some() || self.info {
            self.info = !self.info;
            self.refresh_extras();
        }
    }
    pub fn scroll_info(&mut self, point: (f32, f32), delta: f32) -> bool {
        let model = self.model();
        if !model.on_info(point.0 / self.scale, point.1 / self.scale) {
            return false;
        }
        let limit = model.info_limit();
        self.info_scroll = self
            .info_scroll
            .min(limit)
            .saturating_add_signed(-delta.signum() as isize)
            .min(limit);
        true
    }
    pub fn update_extras(&mut self) -> bool {
        self.extras.drain()
    }
    pub fn set_grid(&mut self, visible: bool) {
        self.checkerboard = visible;
    }
    pub fn configure(&mut self, prefs: &crate::prefs::Settings) -> Option<PathBuf> {
        let raw_changed = self.workers.set_raw_options(
            if prefs.raw_cache {
                crate::prefs::data_dir().map(|dir| dir.join("RawCache"))
            } else {
                None
            },
            prefs.raw_gpu,
        );
        let previews_changed = self.workers.set_raw_previews(prefs.raw_preview);
        if (self.workers.set_raw_mode(prefs.raw_mode) || previews_changed || raw_changed)
            && self.can_interact()
        {
            self.prepare();
        }
        self.inspection.keep_zoom = prefs.keep_zoom;
        self.speed = prefs.speed;
        self.dark = prefs.dark;
        self.set_grid(prefs.checkerboard);
        let changed = self.thumbnails != prefs.thumbnails;
        self.thumbnails = prefs.thumbnails;
        let order = crate::runtime::Order(prefs.sort, prefs.descending, prefs.listening.mixed);
        if order != self.workers.order {
            self.workers.order = order;
            // Apply folder rules at the next open without restarting a
            // movie or discarding a hand-edited listening queue.
            if self.audio.is_none() && self.movie.is_none() {
                return self.gallery.current().map(PathBuf::from);
            }
        }
        if changed {
            self.refresh_extras();
        }
        None
    }
    fn refresh_extras(&mut self) {
        self.hovered_tile = None;
        self.info_scroll = 0;
        self.extras.clear();
        let histogram = self.inspection.histogram && (!self.animated || self.paused);
        let capacity = self.model().strip_capacity();
        if self.movie.is_some() && capacity > 0 && !self.minimized && !self.gallery.is_scanning() {
            self.extras
                .request(self.window, &self.gallery, None, false, capacity, false);
        } else if (self.info || capacity > 0 || histogram)
            && self.can_interact()
            && !self.minimized
            && !self.gallery.is_scanning()
            && let Some(photo) = self.displayed().map(|(_, p)| p.clone())
        {
            self.extras.request(
                self.window,
                &self.gallery,
                Some(&photo),
                self.info,
                capacity,
                histogram,
            );
        }
    }
    pub fn displayed(&self) -> Option<(u64, &Arc<Photo>)> {
        self.player
            .displayed()
            .or_else(|| self.photo.as_ref().map(|(id, p)| (*id, p)))
    }
    fn start_animation(&mut self) {
        if let Some((_, photo)) = &self.photo
            && let Some(path) = self.gallery.current()
        {
            self.player
                .start(self.window, path.to_owned(), photo.revision);
            self.animated = true;
            self.paused = false;
        }
    }
    // Consume exactly one worker reply even when it arrives after the key
    // was released. No queued steps can survive a selection change.
    pub fn next_animation_frame(&mut self) {
        if self.animated && self.can_interact() {
            if !self.player.active() {
                self.start_animation();
            }
            self.player.advance_now();
            self.paused = true;
            self.single_step = true;
        }
    }
    pub fn toggle_animation(&mut self) {
        self.single_step = false;
        if !self.animated || !self.can_interact() {
            return;
        }
        if !self.player.active() {
            self.start_animation();
        } else {
            self.paused = !self.paused;
        }
        if self.inspection.histogram {
            self.refresh_extras();
        }
    }
    pub fn tick(&mut self, now: Instant) -> (bool, Option<Duration>) {
        if (self.paused && !self.single_step) || self.minimized || !self.animated {
            return (false, None);
        }
        let Some((_, source)) = &self.photo else {
            return (false, None);
        };
        let first = self.player.displayed().is_none();
        let changed = self.player.tick(source, now);
        if first
            && let Some((_, p)) = self.player.displayed()
            && (source.image.width, source.image.height) != (p.image.width, p.image.height)
        {
            self.view.set_image(p.image.width, p.image.height);
            self.update_labels();
            self.refresh_extras();
        }
        if !self.player.active() {
            self.animated = self.player.displayed().is_some();
            self.paused = self.animated;
        }
        if self.inspection.histogram && (!self.player.active() || (changed && self.single_step)) {
            self.refresh_extras();
        }
        if changed {
            self.single_step = false;
        }
        (
            changed,
            if self.paused {
                None
            } else {
                self.player.remaining(now)
            },
        )
    }
    pub fn can_interact(&self) -> bool {
        !self.loading
            && self
                .photo
                .as_ref()
                .is_some_and(|(id, _)| *id == self.gallery.generation())
    }
    pub fn file(&self) -> Option<(PathBuf, Arc<Photo>, u8)> {
        if !self.can_interact() {
            return None;
        }
        let (_, photo) = self.displayed()?;
        Some((
            self.gallery.current()?.into(),
            photo.clone(),
            self.view.turns(),
        ))
    }
}
