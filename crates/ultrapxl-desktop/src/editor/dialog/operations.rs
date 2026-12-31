use super::*;
use crate::runtime::media::{self, PreviewClock, TrackedChild};
use std::{os::windows::ffi::OsStringExt, process::Stdio};
pub(super) struct Player {
    child: TrackedChild,
    clock: PreviewClock,
    timeline: av::SampleTimeline,
    _file: worker::Scratch,
}
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn choose(
    h: HWND,
    title: &str,
    filter: &str,
    src: &Path,
    ext: &str,
    save: bool,
) -> Option<PathBuf> {
    let stem = src.file_stem()?.to_string_lossy();
    let mut buf = if save {
        wide(format!(
            "{}-edited.{ext}",
            stem.chars().take(160).collect::<String>()
        ))
    } else {
        vec![]
    };
    buf.resize(32768, 0);
    let dir = wide(src.parent()?);
    let caption = wide(title);
    let default = wide(ext);
    let filter = wide(filter);
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrInitialDir: dir.as_ptr(),
        lpstrDefExt: default.as_ptr(),
        lpstrTitle: caption.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if !save {
                OFN_FILEMUSTEXIST
            } else if ext == "upxl" {
                OFN_OVERWRITEPROMPT
            } else {
                0
            },
        ..Default::default()
    };
    // SAFETY: buffers and double-terminated filter outlive the synchronous dialog.
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut spec)
        } else {
            GetOpenFileNameW(&mut spec)
        }
    };
    (ok != 0).then(|| {
        PathBuf::from(std::ffi::OsString::from_wide(
            &buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())],
        ))
    })
}
impl Session {
    pub(super) fn busy(&self) -> bool {
        !matches!(self.state, State::Idle | State::Preview)
    }
    fn enable(&self, id: i32, on: bool) {
        // SAFETY: only direct native editor controls are addressed.
        unsafe {
            EnableWindow(GetDlgItem(self.h, id), on as i32);
        }
    }
    fn locked(&self, locked: bool) {
        for id in (INPUT..INPUT + ROWS as i32)
            .chain(CHOICE..CHOICE + ROWS as i32)
            .chain(SWITCH..SWITCH + ROWS as i32)
            .chain(TAB..TAB + Page::pages(self.s.kind).len() as i32)
            .chain([
                SAVE, SAVE_AS, SAMPLE, EXTRA, EXTRA2, IDOK, UNDO, REDO, RESET, COMPARE, SWATCH,
                APPLY_CROP,
            ])
        {
            self.enable(id, !locked)
        }
        set(self.h, IDCANCEL, if locked { "Cancel" } else { "Close" });
    }
    fn timer(&mut self) {
        // Re-arming on every mouse move would postpone live scrubbing
        // indefinitely while the pointer is still moving.
        if self.timer_on {
            return;
        }
        // SAFETY: the window owns timer 1 until completion or destruction.
        unsafe {
            self.timer_on = SetTimer(self.h, 1, 33, None) != 0;
        }
    }
    pub(super) fn run(&mut self, task: Task, state: State) {
        self.stop_sample();
        if matches!(state, State::Preview | State::Compression) {
            self.refresh_at = None;
        } else if self.state == State::Preview {
            self.refresh_at = Some(Instant::now());
        }
        self.state = state;
        self.last_percent = 0;
        if self.busy() {
            self.locked(true)
        }
        let mut r = self.form.r.clone();
        if self.compare && state == State::Preview {
            r.edits = Edits {
                page: r.edits.page,
                frame: r.edits.frame,
                ..Default::default()
            };
            r.output = Output::default();
        } else if self.framing && state == State::Preview {
            // The guide uses the oriented source. These operations happen
            // after cropping and only belong in the result preview.
            r.edits.crop = None;
            r.edits.width = 0;
            r.edits.height = 0;
            r.edits.straighten = 0.;
            r.edits.marks.clear();
        }
        self.worker.submit(&self.s, task, &r, self.revision);
        self.timer();
        self.invalidate();
    }
    pub(super) fn compare(&mut self, value: bool) {
        if self.busy() || self.drag.is_some() || self.compare == value {
            return;
        }
        self.compare = value;
        if self.state == State::Preview {
            self.worker.job.cancel();
            self.state = State::Idle;
        }
        set(
            self.h,
            COMPARE,
            if value { "Show edits" } else { "Original" },
        );
        self.preview(0)
    }
    pub(super) fn preview(&mut self, delay: u64) {
        self.stop_sample();
        if self.s.kind != Kind::Audio && self.revision.is_some() {
            let when = Instant::now() + Duration::from_millis(delay);
            self.refresh_at = Some(self.refresh_at.map_or(when, |t| t.min(when)));
            self.timer()
        }
        self.invalidate()
    }
    fn finish(&mut self, done: Done) {
        match done {
            Done::Ready(info) => {
                self.revision = Some(info.revision);
                self.project = info.project;
                self.form.r = info.recipe;
                self.form.linked = self.form.r.edits.width == 0 || self.form.r.edits.height == 0;
                self.form.presets = project::presets(self.s.kind);
                self.saved = self.form.r.clone();
                self.s.dim = info.dim;
                self.form.dim = info.dim;
                self.form.hdr = info.hdr;
                self.form.ext = self
                    .s
                    .path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if self.s.kind == Kind::Video {
                    self.thumbnails =
                        worker::Filmstrip::start(self.s.path.clone(), info.duration, info.hdr)
                }
                self.s.fps = info.fps;
                if info.duration > 0. {
                    self.s.duration = info.duration
                }
                if self.s.kind == Kind::Audio && self.s.peaks.is_none() {
                    self.wave = runtime::audio::analysis::Job::start(
                        0,
                        self.s.path.clone(),
                        self.s.duration,
                        false,
                        false,
                    )
                }
                if self.form.at >= self.s.duration || self.form.at == 0. {
                    self.form.at = self.form.r.edits.start
                }
                self.status(info.note, false);
                self.rebuild();
                self.preview(0)
            }
            Done::Relink => {
                if confirm(
                    self.h,
                    "The original is missing or has changed. Locate a matching copy?",
                ) && let Some(path) = choose(
                    self.h,
                    "Locate the original media",
                    "Media\0*.*\0",
                    &self.s.path,
                    "",
                    false,
                ) {
                    self.s.path = path;
                    self.run(Task::Init(self.project.clone()), State::Opening)
                } else {
                    self.done = true
                }
            }
            Done::Image(img, bytes, bins, dim) => {
                self.bins = *bins;
                if let Some(size) = dim {
                    self.s.dim = size;
                    self.form.dim = size;
                }
                self.image = Some(img);
                if let Some(n) = bytes {
                    self.encoded = Some((self.form.r.clone(), n));
                    self.status(
                        format!(
                            "Encoded preview  ·  {:.1} KiB  ·  Hold Space for the original.",
                            n as f64 / 1024.
                        ),
                        false,
                    )
                } else if self.warning && self.invalid.is_none() {
                    self.status("", false)
                }
            }
            Done::Audio => {}
            Done::Sample(file, timeline) => match self.play(file, timeline) {
                Ok(()) => self.status("Playing a short preview", false),
                Err(e) => self.status(e, true),
            },
            Done::Saved(path) => {
                self.saved = self.form.r.clone();
                self.status(format!("Saved edits  ·  {}", path.display()), false);
                self.project = Some(path);
                if self.after_save {
                    self.done = true
                }
            }
            Done::Review(summary) => {
                let ext = &self.form.r.output.format;
                let message = format!(
                    "Export a new {} copy?\n\n{}\n\nThe original stays unchanged. Save edits separately to keep an editable project.",
                    ext.to_uppercase(),
                    summary
                );
                if confirm(self.h, &message)
                    && let Some(path) = choose(
                        self.h,
                        "Export a new copy",
                        &format!("{} file\0*.{ext}\0", ext.to_uppercase()),
                        &self.s.path,
                        ext,
                        true,
                    )
                {
                    self.run(Task::Export(path), State::Export)
                }
            }
            Done::Exported(path, err) => {
                self.status(
                    format!("Exported  ·  {}  {err}", path.display()),
                    !err.is_empty(),
                );
            }
        }
    }
    pub(super) fn tick(&mut self) {
        if self.state == State::Idle
            && self.player.is_none()
            && self.refresh_at.is_some_and(|t| Instant::now() >= t)
        {
            let pos = self.form.at.min(
                (self.s.duration
                    - if self.s.fps > 0. {
                        1. / self.s.fps
                    } else {
                        0.05
                    })
                .max(0.),
            );
            self.run(Task::Preview(pos, self.form.hdr), State::Preview)
        }
        if self.state != State::Idle {
            if let Some(result) = self.worker.poll() {
                let prev = self.state;
                self.state = State::Idle;
                if prev != State::Preview {
                    self.locked(false)
                }
                match result {
                    Ok(value) => self.finish(value),
                    Err(e) if prev == State::Opening => {
                        shell::warn(self.h, &e);
                        self.done = true
                    }
                    Err(e) => {
                        if self.after_save
                            && prev == State::Saving
                            && !confirm(
                                self.h,
                                &format!(
                                    "{e}\n\nKeep editing? Choosing No will discard unsaved changes."
                                ),
                            )
                        {
                            self.done = true;
                        }
                        self.after_save = false;
                        if prev == State::Preview && self.refresh_at.is_some() {
                            return;
                        }
                        if prev == State::Preview {
                            self.image = None
                        }
                        self.status(e, true);
                    }
                }
                self.invalidate()
            } else {
                let percent = self.worker.job.percent.load(Ordering::Relaxed);
                if percent != self.last_percent {
                    self.last_percent = percent;
                    self.invalidate()
                }
            }
        }
        if let Some(strip) = &self.thumbnails {
            match strip.rx.try_recv() {
                Ok(img) => {
                    self.strip = Some(img);
                    self.thumbnails = None;
                    self.invalidate()
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.thumbnails = None,
                Err(_) => (),
            }
        }
        if let Some(w) = &self.wave {
            loop {
                match w.rx.try_recv() {
                    Ok(runtime::audio::analysis::Result::Wave(samples)) => {
                        self.s.peaks = Some(samples);
                        self.invalidate()
                    }
                    Ok(_) => {}
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.wave = None;
                        break;
                    }
                }
            }
        }
        if let Some(p) = &mut self.player {
            let mut position = p.clock.poll().map(|at| p.timeline.position(at));
            let finished = match p.child.try_wait() {
                Ok(None) => None,
                Ok(Some(status)) => Some(status.success()),
                Err(_) => Some(false),
            };
            if finished == Some(true) {
                position = Some(p.timeline.end());
            }
            if let Some(at) = position {
                self.sample_position(at);
            }
            if let Some(success) = finished {
                self.stop_sample();
                self.status(
                    if success {
                        ""
                    } else {
                        "Preview playback failed."
                    },
                    !success,
                );
            }
        }
        if self.player.is_none()
            && self.refresh_at.is_none()
            && self.state == State::Idle
            && self.wave.is_none()
            && self.thumbnails.is_none()
        {
            // SAFETY: idle sessions do not poll.
            unsafe {
                KillTimer(self.h, 1);
                self.timer_on = false;
            }
        }
    }
    pub(super) fn save(&mut self, as_new: bool, close: bool) {
        let path = if as_new {
            choose(
                self.h,
                "Save edits as",
                "UltraPXL edits\0*.upxl\0",
                &self.s.path,
                "upxl",
                true,
            )
        } else {
            Some(
                self.project
                    .clone()
                    .unwrap_or_else(|| project::default_path(&self.s.path, project::storage())),
            )
        };
        if let Some(p) = path {
            self.after_save = close;
            self.run(Task::Save(p), State::Saving);
        }
    }
    pub(super) fn close(&mut self) {
        if self.state == State::Opening {
            self.done = true;
            return;
        }
        if self.busy() {
            if self.state != State::Saving {
                self.worker.job.cancel();
                self.status("Cancelling…", false)
            }
            return;
        }
        self.stop_sample();
        if self.invalid.is_some() {
            if confirm(
                self.h,
                "An entry is incomplete. Discard unsaved changes and close?",
            ) {
                self.done = true
            }
            return;
        }
        if self.saved == self.form.r {
            self.done = true;
            return;
        }
        let auto = project::storage() != project::Storage::Manual;
        let answer = if auto {
            IDYES
        } else {
            // SAFETY: parent and terminated strings remain live across the prompt.
            unsafe {
                MessageBoxW(self.h,wide("Save your editable .upxl project before closing?\nYour original file will remain unchanged.").as_ptr(),wide("Quick Edit").as_ptr(),MB_YESNOCANCEL|MB_ICONQUESTION)
            }
        };
        match answer {
            IDYES => self.save(false, true),
            IDNO => self.done = true,
            _ => (),
        }
    }
    pub(super) fn extra(&mut self, second: bool) {
        let e = &mut self.form.r.edits;
        match self.page {
            Page::Adjust if second => self.histogram = !self.histogram,
            Page::Adjust => {
                e.exposure = 0.;
                e.brightness = 0;
                e.contrast = 0;
                e.saturation = 0;
                e.temperature = 0;
                e.highlights = 0;
                e.shadows = 0;
                e.sharpen = 0;
                e.denoise = 0;
            }
            Page::Transform => {
                if second {
                    self.form.precise = !self.form.precise;
                } else {
                    e.crop = None
                }
            }
            Page::Markup => {
                if second {
                    e.marks.clear()
                } else {
                    e.marks.pop();
                }
            }
            Page::Trim => {
                if second {
                    e.end = self.form.at
                } else {
                    e.start = self.form.at
                }
            }
            Page::Tags => {
                if second {
                    e.artwork = None;
                    self.form.r.output.artwork = false
                } else if let Some(path) = choose(
                    self.h,
                    "Choose album artwork",
                    "Cover art\0*.png;*.jpg;*.jpeg\0",
                    &self.s.path,
                    "",
                    false,
                ) {
                    e.artwork = Some(path);
                    self.form.r.output.artwork = true;
                }
            }
            Page::Export | Page::Advanced => {
                if second {
                    self.page = if self.page == Page::Advanced {
                        Page::Export
                    } else {
                        Page::Advanced
                    }
                } else {
                    self.form.r.output = Output {
                        format: self.form.r.output.format.clone(),
                        ..Default::default()
                    };
                    self.form.selected.clear()
                }
            }
            Page::Presets => {
                if second {
                    self.form.r.output = recommended(self.s.kind, &self.s.path);
                    self.form.selected.clear()
                } else {
                    let name = self.form.preset.trim();
                    if self
                        .form
                        .presets
                        .iter()
                        .any(|(n, _)| n.eq_ignore_ascii_case(name))
                        && !confirm(self.h, "Replace this export preset?")
                    {
                        return;
                    }
                    match project::save_preset(self.s.kind, Some(name), &self.form.r.output) {
                        Err(e) => self.status(e, true),
                        Ok(()) => {
                            self.form.presets = project::presets(self.s.kind);
                            self.form.selected = name.into();
                            self.status("Export preset saved.", false)
                        }
                    }
                }
            }
        }
    }
    pub(super) fn sample(&mut self) {
        if self.player.is_some() {
            self.stop_sample();
            self.status("", false);
            return;
        }
        if self.compare {
            self.compare(false)
        }
        self.set_frame(false);
        if self.s.kind == Kind::Photo {
            self.run(Task::Compression, State::Compression)
        } else {
            self.run(Task::Sample(self.form.at), State::Sample)
        }
    }
    pub(super) fn sample_position(&mut self, at: f64) {
        let at = (at * 1000.).round() / 1000.;
        if at == self.form.at {
            return;
        }
        self.form.at = at;
        if self.page == Page::Trim
            && let Some(row) = self.rows.first_mut()
        {
            row.value = at.to_string();
            set(self.h, INPUT, &row.value);
        }
        // Include the cap even at the first and last pixel of the track.
        let (top, bottom) = if self.s.kind == Kind::Audio {
            (96, 222)
        } else {
            (226, 276)
        };
        let dirty = area(self.h, RAIL + 8, top, PANEL - 8, bottom);
        // SAFETY: refresh the timeline and readout without rebuilding controls.
        unsafe {
            InvalidateRect(self.h, &dirty, 0);
        }
    }

    pub(super) fn stop_sample(&mut self) {
        if self.player.take().is_some() {
            visible(self.h, SCREEN, false);
            set(self.h, SAMPLE, "Play preview");
            self.note.clear();
            if self.s.kind == Kind::Video {
                self.refresh_at = Some(Instant::now());
                self.timer();
            }
            self.invalidate();
        }
    }
    fn play(&mut self, file: worker::Scratch, timeline: av::SampleTimeline) -> Result<(), String> {
        let mut cmd = media::player_command().map_err(|e| e.to_string())?;
        let clock =
            PreviewClock::attach(&mut cmd).map_err(|e| format!("Cannot track preview. {e}"))?;
        cmd.args([
            "--player-operation-mode=cplayer",
            "--sub-auto=no",
            "--audio-file-auto=no",
            "--volume=55",
        ]);
        if self.s.kind == Kind::Audio {
            cmd.arg("--vid=no");
        } else {
            // SAFETY: the embedded preview host lives until the player stops.
            let surface = unsafe { GetDlgItem(self.h, SCREEN) };
            cmd.arg(format!("--wid={}", surface as usize));
        }
        cmd.arg("--")
            .arg(&file.path)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = TrackedChild::spawn(&mut cmd).map_err(|e| format!("Cannot start mpv. {e}"))?;
        self.sample_position(timeline.position(0.));
        self.player = Some(Player {
            child,
            clock,
            timeline,
            _file: file,
        });
        visible(self.h, SCREEN, self.s.kind == Kind::Video);
        set(self.h, SAMPLE, "Stop preview");
        self.timer();
        Ok(())
    }
}
