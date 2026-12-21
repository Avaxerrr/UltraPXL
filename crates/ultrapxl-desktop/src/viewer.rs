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

#[cfg(test)]
mod tests;
use windows_sys::Win32::Foundation::HWND;

// Keep preview texture keys separate from incremental gallery generations
// and the descending serials used by animation frames.
fn preview_id(id: u64) -> u64 {
    id ^ (1 << 63)
}

pub struct Viewer {
    pub gallery: Gallery,
    pub view: Viewport,
    pub workers: Workers,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub dark: bool,
    pub speed: BrowseSpeed,
    pub fullscreen: bool,
    pub maximized: bool,
    pub chrome: bool,
    pub hover: Option<Button>,
    pub pressed: Option<Button>,
    pub drag: Option<(f32, f32)>,
    pub playing: bool,
    pub error: Option<String>,
    pub loading: bool,
    pub photo: Option<(u64, Arc<Photo>)>,
    window: usize,
    animated: bool,
    paused: bool,
    player: crate::runtime::playback::Player,
    checkerboard: bool,
    thumbnails: bool,
    info: bool,
    info_scroll: usize,
    extras: crate::runtime::extras::Extras,
    session: u64,
    direction: isize,
    minimized: bool,
    fast_browse: bool,
    presented: Option<Instant>,
    taps: VecDeque<isize>,
    tap_armed: bool,
    title: String,
    position: String,
    details: String,
    zoom: String,
}
impl Viewer {
    pub fn new(hwnd: HWND, dark: bool) -> Self {
        Self {
            gallery: Gallery::default(),
            view: Viewport::default(),
            workers: Workers::new(hwnd),
            scale: 1.,
            w: 1.,
            h: 1.,
            dark,
            speed: BrowseSpeed::default(),
            fullscreen: false,
            maximized: false,
            chrome: true,
            hover: None,
            pressed: None,
            drag: None,
            playing: false,
            error: None,
            loading: false,
            photo: None,
            window: hwnd as usize,
            animated: false,
            paused: false,
            player: Default::default(),
            checkerboard: false,
            thumbnails: false,
            info: false,
            info_scroll: 0,
            extras: Default::default(),
            session: 0,
            direction: 1,
            minimized: false,
            fast_browse: false,
            presented: None,
            taps: VecDeque::new(),
            tap_armed: false,
            title: String::new(),
            details: String::new(),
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
        Model {
            checkerboard: self.checkerboard,
            strip: self.thumbnails,
            tiles: &self.extras.tiles,
            info: self.info,
            rows: &self.extras.rows,
            offset: self.info_scroll,
            note: if self.showing_preview() {
                Some("Camera preview · Developing RAW…")
            } else {
                self.player.note.as_deref()
            },
            w: self.w,
            h: self.h,
            dark: self.dark,
            fullscreen: self.fullscreen,
            chrome: self.chrome,
            maximized: self.maximized,
            title: &self.title,
            position: &self.position,
            details: &self.details,
            zoom: &self.zoom,
            empty: self.gallery.is_empty(),
            error: self.error.as_deref(),
            loading: self.loading,
            has_image: self.photo.is_some(),
            can_zoom_out: !self.view.is_fit(),
            playing: self.playing,
            can_prev: self.gallery.neighbor(-1).is_some(),
            can_next: self.gallery.neighbor(1).is_some(),
            hover: self.hover,
            pressed: self.pressed,
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Button> {
        ui::hit(&self.model(), x / self.scale, y / self.scale)
    }
    pub fn resize(&mut self, width: i32, height: i32, dpi: u32, maximized: bool) {
        self.scale = dpi as f32 / 96.;
        self.w = width as f32 / self.scale;
        self.h = height as f32 / self.scale;
        self.maximized = maximized;
        let (_, _, w, h) = self.model().canvas();
        self.view.resize(w * self.scale, h * self.scale);
        if self.view.is_fit() && self.zoom != "Fit" {
            self.update_zoom_label();
        }
    }
    pub fn set_minimized(&mut self, minimized: bool) {
        if minimized != self.minimized {
            self.minimized = minimized;
            if minimized {
                self.workers.discard();
                self.extras.clear();
            } else {
                self.prepare();
                self.refresh_extras();
            }
        }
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
        if let Some((_, photo)) = self.displayed() {
            let (mut w, mut h) = (photo.image.width, photo.image.height);
            if self.view.turns() % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let ext = self
                .gallery
                .current()
                .and_then(Path::extension)
                .and_then(|x| x.to_str())
                .unwrap_or("");
            write!(self.details, "{w} × {h}    {ext}").unwrap();
            self.details.make_ascii_uppercase();
        }
    }
    pub fn zoom(&mut self, amount: f32, point: Option<(f32, f32)>) {
        let (x, y, w, h) = self.model().canvas();
        let (cx, cy) = point
            .map(|(a, b)| (a - x * self.scale, b - y * self.scale))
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
    pub fn open(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.session += 1;
        self.taps.clear();
        self.direction = 1;
        self.gallery.open(path);
        self.begin(None);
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
    pub fn removed(&mut self) {
        self.taps.clear();
        self.gallery.remove_current();
        self.photo = None;
        self.begin(None);
    }
    fn begin(&mut self, previous: Option<(PathBuf, Arc<Photo>)>) {
        self.fast_browse &= previous.is_some();
        self.tap_armed = false;
        // Only the original poster is eligible for the navigation cache. Retain
        // the last composited frame for repaints until its replacement loads.
        if self.photo.is_some()
            && let Some((serial, frame)) = self.player.displayed()
        {
            self.photo = Some((serial, frame.clone()));
        }
        self.stop_media();
        self.presented = None;
        self.error = None;
        self.drag = None;
        self.loading = self.gallery.current().is_some();
        if let Some(path) = self.gallery.current() {
            self.workers.select(
                self.gallery.generation(),
                path,
                previous,
                self.neighbors(),
                self.gallery
                    .is_scanning()
                    .then_some((self.session, !self.minimized)),
            );
        } else {
            self.workers.discard();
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
    fn accept(&mut self, result: Event) {
        match result {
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
            }
            Event::Loaded(id, result) if id == self.gallery.generation() => {
                self.loading = false;
                match result {
                    Ok(photo) => {
                        self.view.set_image(photo.image.width, photo.image.height);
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
                }
            }
            _ => {}
        }
    }
    fn predicted_neighbor(&self) -> Option<&Path> {
        if (self.loading && self.photo.is_none())
            || self.minimized
            || self.gallery.is_scanning()
            || self
                .photo
                .as_ref()
                .is_some_and(|(_, p)| p.image.pixels.len() > ultrapxl_image::NORMAL_FRAME_BYTES)
        {
            return None;
        }
        let direction = self.taps.front().copied().unwrap_or(self.direction);
        self.gallery.neighbor(direction)
    }
    fn neighbors(&self) -> [Option<&Path>; 2] {
        let near = self.predicted_neighbor();
        let far = if near.is_some() && self.fast_browse && self.taps.is_empty() {
            self.gallery.neighbor(2 * self.direction)
        } else {
            None
        };
        [near, far]
    }
    fn prepare(&self) {
        self.workers.prepare(self.neighbors());
    }
    fn stop_media(&mut self) {
        self.player.stop();
        self.animated = false;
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
        if self.can_interact() || self.info {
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
        self.workers.set_raw_previews(prefs.raw_preview);
        self.speed = prefs.speed;
        self.dark = prefs.dark;
        self.set_grid(prefs.checkerboard);
        let changed = self.thumbnails != prefs.thumbnails;
        self.thumbnails = prefs.thumbnails;
        let order = crate::runtime::Order(prefs.sort, prefs.descending);
        if order != self.workers.order {
            self.workers.order = order;
            return self.gallery.current().map(PathBuf::from);
        }
        if changed {
            self.refresh_extras();
        }
        None
    }
    fn refresh_extras(&mut self) {
        self.info_scroll = 0;
        self.extras.clear();
        if (self.info || self.thumbnails)
            && self.can_interact()
            && !self.minimized
            && !self.gallery.is_scanning()
            && let Some(photo) = self.displayed().map(|(_, p)| p.clone())
        {
            self.extras.request(
                self.window,
                &self.gallery,
                &photo,
                self.info,
                self.thumbnails,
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
    pub fn toggle_animation(&mut self) {
        if !self.animated || !self.can_interact() {
            return;
        }
        if !self.player.active() {
            self.start_animation();
        } else {
            self.paused = !self.paused;
        }
    }
    pub fn tick(&mut self, now: Instant) -> (bool, Option<Duration>) {
        if self.paused || self.minimized || !self.animated {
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
        (changed, self.player.remaining(now))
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
