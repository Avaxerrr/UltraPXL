//! Window-local presentation state and the bridge to pure viewer policies.
use crate::{
    runtime::{Event, Photo, Workers},
    ui::{self, Button, Model},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use ultrapxl_core::{Gallery, Viewport};

#[cfg(test)]
mod tests;
use windows_sys::Win32::Foundation::HWND;

pub struct Viewer {
    pub gallery: Gallery,
    pub view: Viewport,
    pub workers: Workers,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub dark: bool,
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
    session: u64,
    direction: isize,
    presented: Option<Instant>,
    taps: VecDeque<isize>,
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
            session: 0,
            direction: 1,
            presented: None,
            taps: VecDeque::new(),
            title: String::new(),
            details: String::new(),
            position: String::new(),
            zoom: "Fit".into(),
        }
    }
    pub fn model(&self) -> Model<'_> {
        Model {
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
        let (_, _, w, h) = ui::canvas(self.w, self.h, self.fullscreen);
        self.view.resize(w * self.scale, h * self.scale);
    }
    pub fn update_labels(&mut self) {
        self.zoom = if self.view.is_fit() {
            "Fit".into()
        } else {
            format!("{:.0}%", self.view.scale() * 100.)
        };
        self.details.clear();
        if let Some((_, photo)) = &self.photo {
            let (mut w, mut h) = (photo.image.width, photo.image.height);
            if self.view.turns() % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let ext = self
                .gallery
                .current()
                .and_then(Path::extension)
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_uppercase();
            self.details = format!("{w} × {h}    {ext}");
        }
    }
    pub fn zoom(&mut self, amount: f32, point: Option<(f32, f32)>) {
        let (x, y, w, h) = ui::canvas(self.w, self.h, self.fullscreen);
        let (cx, cy) = point
            .map(|(a, b)| (a - x * self.scale, b - y * self.scale))
            .unwrap_or((0.5 * w * self.scale, 0.5 * h * self.scale));
        self.view.zoom_at(amount, cx, cy);
        self.update_labels();
    }
    pub fn open(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.session += 1;
        self.taps.clear();
        self.direction = 1;
        self.gallery.open(path.clone());
        self.begin();
        self.workers.scan(self.session, path);
    }
    /// A held key is a request to keep moving, not a backlog of future taps.
    /// Only take another step once the previous frame reached Direct2D EndDraw.
    pub fn step(&mut self, delta: isize, repeat: bool, now: Instant) -> bool {
        if self.gallery.is_empty() {
            return false;
        }
        if repeat {
            if self.gallery.is_scanning()
                || !self.taps.is_empty()
                || !self
                    .presented
                    .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(65))
            {
                return false;
            }
        } else if self.presented.is_none() || self.gallery.is_scanning() || !self.taps.is_empty() {
            self.taps.push_back(delta);
            return false;
        }
        self.advance(delta)
    }
    /// Called only after a successful paint. A repaint of the outgoing photo
    /// or a loading placeholder cannot unlock the next request.
    pub fn did_paint(&mut self, now: Instant) -> bool {
        if self.loading || self.gallery.is_empty() {
            return false;
        }
        self.presented.get_or_insert(now);
        !self.gallery.is_scanning() && !self.taps.is_empty()
    }
    pub fn advance_pending(&mut self) -> bool {
        if self.presented.is_none() || self.gallery.is_scanning() {
            return false;
        }
        while let Some(delta) = self.taps.pop_front() {
            if self.advance(delta) {
                return true;
            }
        }
        false
    }
    // Absolute jumps and multi-notch wheel requests intentionally supersede taps.
    pub fn navigate(&mut self, delta: isize) {
        self.taps.clear();
        self.advance(delta);
    }
    fn advance(&mut self, delta: isize) -> bool {
        let before = self.gallery.generation();
        self.direction = delta.signum();
        match delta {
            isize::MIN => self.gallery.home(),
            isize::MAX => self.gallery.end(),
            _ => self.gallery.navigate(delta),
        }
        if before != self.gallery.generation() {
            self.begin();
            return true;
        }
        false
    }
    pub fn removed(&mut self) {
        self.taps.clear();
        self.gallery.remove_current();
        self.photo = None;
        self.begin();
    }
    fn begin(&mut self) {
        self.presented = None;
        self.error = None;
        self.drag = None;
        self.loading = self.gallery.current().is_some();
        if let Some(path) = self.gallery.current() {
            self.workers.select(self.gallery.generation(), path);
        }
        self.identify();
    }
    fn identify(&mut self) {
        self.title = self
            .gallery
            .current()
            .and_then(Path::file_name)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.position = match self.gallery.index() {
            Some(i) if !self.gallery.is_scanning() => format!("{} / {}", i + 1, self.gallery.len()),
            _ => String::new(),
        };
    }
    pub fn drain(&mut self) {
        while let Ok(result) = self.workers.results.try_recv() {
            self.accept(result);
        }
    }
    fn accept(&mut self, result: Event) {
        match result {
            Event::Listed(session, files) if session == self.session => {
                let before = self.gallery.generation();
                self.gallery.set_files(files);
                if self.gallery.generation() != before {
                    self.begin();
                } else {
                    self.identify();
                    self.prepare();
                }
            }
            Event::Loaded(id, result) if id == self.gallery.generation() => {
                self.loading = false;
                match result {
                    Ok(photo) => {
                        self.view.set_image(photo.image.width, photo.image.height);
                        self.photo = Some((id, photo));
                        self.error = None;
                    }
                    Err(msg) => {
                        self.photo = None;
                        self.error = Some(msg);
                    }
                }
                self.update_labels();
                self.prepare();
            }
            _ => {}
        }
    }
    fn prepare(&self) {
        if self.loading || self.gallery.is_scanning() {
            return;
        }
        let direction = self.taps.front().copied().unwrap_or(self.direction);
        self.workers.prepare(self.gallery.neighbor(direction));
    }
    pub fn file(&self) -> Option<(PathBuf, Arc<Photo>, u8)> {
        let (id, photo) = self.photo.as_ref()?;
        if self.loading || *id != self.gallery.generation() {
            return None;
        }
        Some((
            self.gallery.current()?.into(),
            photo.clone(),
            self.view.turns(),
        ))
    }
}
