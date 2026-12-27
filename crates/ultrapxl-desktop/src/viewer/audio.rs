//! Window-owned listening session. Deck filters late events from replaced tracks.
use crate::{
    commands::audio::{Action, FREQ, PRESETS, Panel},
    prefs::Listening,
    runtime::{
        Order,
        audio::{self, Deck, Track, analysis},
    },
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
mod queue;
mod resume;
use queue::Queue;
#[derive(Default)]
pub struct Source {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub codec: String,
    pub sample_rate: u64,
    pub channels: String,
    pub depth: u64,
    declared_rate: Option<u64>,
    live_rate: Option<u64>,
    pub info_offset: usize,
    pub lines: Vec<(Option<f64>, String)>,
    pub cover: Option<Arc<ultrapxl_image::Frame>>,
    pub cover_png: Option<Arc<Vec<u8>>>,
    identity: Option<u64>,
    spoken: bool,
    pub samples: Option<Arc<analysis::Samples>>,
    pub duration: f64,
    pub time: f64,
    job: Option<analysis::Job>,
    sidecar: bool,
    pinned: bool,
    embedded: Option<bool>,
}
impl Source {
    pub fn format(&self) -> String {
        let mut out = vec![self.codec.to_uppercase()];
        if self.sample_rate > 0 {
            out.push(format!("{} kHz", self.sample_rate as f64 / 1000.))
        }
        if self.depth > 0 {
            out.push(format!("{} bit", self.depth))
        }
        if !self.channels.is_empty() {
            out.push(self.channels.clone())
        }
        if let Some(rate) = self.declared_rate.or(self.live_rate) {
            out.push(super::rate_label(Some(rate)))
        }
        out.join("  ·  ")
    }
    pub fn information(&self) -> crate::runtime::extras::Rows {
        let mut rows = vec![(
            "Audio bitrate",
            super::rate_label(self.declared_rate.or(self.live_rate)),
        )];
        if !self.codec.is_empty() {
            rows.push(("Codec", self.codec.to_uppercase()));
        }
        if self.sample_rate > 0 {
            rows.push(("Sample rate", format!("{} Hz", self.sample_rate)));
        }
        if !self.channels.is_empty() {
            rows.push(("Channels", self.channels.clone()));
        }
        if self.depth > 0 {
            rows.push(("Bit depth", format!("{} bit", self.depth)));
        }
        rows
    }
    pub fn line(&self) -> Option<usize> {
        self.lines
            .partition_point(|(t, _)| t.is_some_and(|v| v <= self.time))
            .checked_sub(1)
    }
}
// Keep only the newest pointer position between previews. Give each seek
// enough time to produce audible samples, even with a high-rate mouse.
struct Scrub {
    sent: Option<f64>,
    at: Instant,
}
struct Fade {
    old: Deck,
    seconds: f64,
}
pub struct Player {
    window: usize,
    scan: Option<mpsc::Receiver<(Vec<Track>, usize)>>,
    pub queue: Queue,
    pub source: Source,
    pub prefs: Listening,
    deck: Option<Deck>,
    resume: resume::Resume,
    pub segment_start: Option<f64>,
    pub segment_end: Option<f64>,
    outgoing: Option<Fade>,
    queued: Option<usize>,
    started: bool,
    pub paused: bool,
    video_pause: bool,
    pub ended: bool,
    pub ready: bool,
    pub error: Option<&'static str>,
    pub panel: Panel,
    pub offset: usize,
    pub lyrics_offset: Option<usize>,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub cursor: f32,
    drag: Option<Scrub>,
    pub devices: Vec<(String, String)>,
    pub device: String,
    pub sleep: Option<Instant>,
    pub selected: Option<PathBuf>,
    pub focus: Option<Action>,
    pub notice: Option<(&'static str, Instant)>,
    pub pending_file: Option<PathBuf>,
}
impl Player {
    pub fn open(
        window: usize,
        path: PathBuf,
        prefs: Listening,
        order: Order,
        queue: Vec<PathBuf>,
    ) -> Self {
        let mut player = Self {
            window,
            scan: None,
            prefs,
            queue: Queue::default(),
            source: Source::default(),
            deck: None,
            resume: resume::Resume::default(),
            segment_start: None,
            segment_end: None,
            outgoing: None,
            queued: None,
            started: false,
            paused: false,
            video_pause: false,
            ended: false,
            ready: false,
            error: None,
            panel: Panel::None,
            offset: 0,
            lyrics_offset: None,
            hover: None,
            pressed: None,
            cursor: 0.,
            drag: None,
            devices: Vec::new(),
            device: "auto".into(),
            sleep: None,
            selected: None,
            focus: None,
            notice: None,
            pending_file: None,
        };
        player.replace(path, order, queue);
        player
    }
    pub fn replace(&mut self, path: PathBuf, order: Order, queue: Vec<PathBuf>) {
        self.remember_track();
        self.source = Source::default();
        self.scan = None;
        self.pending_file = None;
        self.outgoing = None;
        self.focus = None;
        if !queue.is_empty() {
            self.queue = Queue::new(queue.into_iter().map(Track::file).collect(), 0);
            self.play(0, 0.);
            return;
        }
        // Start the selected song immediately. Discard late scans from
        // previous opens and keep the audio endpoint for direct replacements.
        if audio::song(&path) {
            self.queue = Queue::new(vec![Track::file(path.clone())], 0);
            self.play(0, 0.);
        } else {
            self.deck = None;
            self.queue = Queue::default();
            self.reset(0);
        }
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        let window = self.window;
        let _ = std::thread::Builder::new()
            .name("audio queue".into())
            .spawn(move || {
                let _ = tx.send(audio::list::scan(path, order));
                audio::wake(window);
            });
    }
    pub fn enqueue(&mut self, paths: Vec<PathBuf>) {
        // An explicit queue takes precedence over a pending folder scan.
        self.scan = None;
        let empty = self.queue.len() == 0;
        for path in paths {
            self.queue.add(Track::file(path), false);
        }
        if empty {
            self.play(0, 0.);
        } else {
            self.plan();
        }
        self.panel = Panel::Queue;
    }
    pub fn video_focus(&mut self, playing: bool, policy: crate::prefs::Opening) {
        if playing && policy.pause {
            if !self.paused && !self.ended && self.error.is_none() && self.deck.is_some() {
                self.video_pause = true;
                self.paused = true;
                self.set("pause", true);
            }
        } else if std::mem::take(&mut self.video_pause)
            && policy.resume
            && self.paused
            && !self.ended
            && self.error.is_none()
        {
            self.paused = false;
            self.set("pause", false);
        }
    }
    pub fn title(&self) -> &str {
        if let Some(t) = self.queue.current()
            && (!t.title.is_empty() || self.source.title.is_empty())
        {
            return t.label();
        }
        if self.source.title.is_empty() {
            "Audio"
        } else {
            &self.source.title
        }
    }
    pub fn artist(&self) -> &str {
        self.queue
            .current()
            .map(|t| t.artist.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.source.artist)
    }
    pub fn duration(&self) -> f64 {
        self.queue.current().map_or(0., |t| {
            (t.end.unwrap_or(self.source.duration) - t.start).max(0.)
        })
    }
    pub fn position(&self) -> f64 {
        (self.source.time - self.queue.current().map_or(0., |t| t.start)).clamp(0., self.duration())
    }
    fn error(&mut self, msg: &'static str) {
        self.outgoing = None;
        self.deck = None;
        self.drag = None;
        self.error = Some(msg);
        self.paused = true;
        self.ready = false;
        self.queued = None;
    }
    fn reset(&mut self, index: usize) {
        self.video_pause = false;
        self.remember_track();
        self.resume.reset();
        self.clear_segment();
        self.queue.index = index;
        self.selected = self.queue.current().map(|t| t.path.clone());
        self.source = Source::default();
        self.offset = self.queue.visible_current().saturating_sub(2);
        self.lyrics_offset = None;
        self.drag = None;
        if self.focus != Some(Action::FindTrack) {
            self.focus = None;
        }
        self.pressed = None;
        self.notice = None;
        self.ready = false;
        self.error = None;
        self.ended = false;
        self.paused = false;
        self.queued = None;
    }
    fn play(&mut self, index: usize, fade: f64) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        if !audio::song(&track.path) {
            self.pending_file = Some(track.path);
            return;
        }
        self.outgoing = None;
        if fade > 0.
            && let Some(old) = self.deck.take()
        {
            self.outgoing = Some(Fade { old, seconds: fade })
        }
        self.reset(index);
        self.started = false;
        let p = self.prefs;
        if let Some(deck) = &self.deck {
            // Keep the existing audio device and decoder process. Replacing
            // the playlist also cancels the old next-track prefetch.
            deck.set("pause", true);
            deck.set("volume", p.volume.min(100));
            deck.load(&track, false);
            deck.set("pause", false);
            return;
        }
        let Ok(deck) = Deck::start(self.window) else {
            self.error("Could not start audio playback.");
            return;
        };
        deck.set(
            "volume",
            if self.outgoing.is_some() {
                0
            } else {
                p.volume.min(100)
            },
        );
        deck.set("mute", p.muted);
        deck.set("speed", p.rate as f64 / 100.);
        if self.device != "auto" {
            deck.set("audio-device", self.device.as_str())
        }
        deck.set("replaygain", ["no", "track", "album"][p.gain as usize]);
        let filter = filters(p);
        if !filter.is_empty() {
            deck.set("af", filter)
        }
        deck.load(&track, false);
        deck.set("pause", false);
        self.deck = Some(deck);
    }
    fn clear_segment(&mut self) {
        self.segment_start = None;
        if self.segment_end.take().is_some() {
            self.set("ab-loop-a", "no");
            self.set("ab-loop-b", "no");
        }
    }
    fn segment(&mut self) {
        if !self.ready || self.duration() <= 0. {
            return;
        }
        let time = self.position();
        let message = if self.segment_end.is_some() {
            self.clear_segment();
            self.plan();
            "A–B repeat off"
        } else if let Some(start) = self.segment_start {
            if time - start < 0.1 {
                "Choose an end at least 0.1 s after A"
            } else {
                self.segment_end = Some(time);
                self.plan();
                let offset = self.queue.current().map_or(0., |t| t.start);
                self.seek(start);
                self.set("ab-loop-a", offset + start);
                self.set("ab-loop-b", offset + time);
                "Repeating A–B"
            }
        } else if time + 0.1 <= self.duration() {
            // A alone would make mpv repeat to EOF. Keep it local until B.
            self.resume.cancel();
            self.segment_start = Some(time);
            "Start set · Choose an end point"
        } else {
            "Choose a start before the end"
        };
        self.notice = Some((message, Instant::now()));
    }
    fn plan(&mut self) {
        let Some(deck) = &self.deck else { return };
        if !self.ready || self.drag.is_some() {
            return;
        }
        let next = self.queue.upcoming(self.prefs.repeat);
        let fade = self.prefs.fade > 0 && self.duration() > 2. && next != Some(self.queue.index);
        let append = next.filter(|_| !fade && self.segment_end.is_none());
        deck.send(json!(["playlist-clear"]));
        self.queued = append;
        if let Some(i) = append
            && let Some(track) = self.queue.get(i)
        {
            deck.load(track, true)
        }
    }
    fn set(&self, key: &str, value: impl Into<Value>) {
        let v = value.into();
        if let Some(deck) = &self.deck {
            deck.set(key, v.clone())
        }
        if let Some(f) = &self.outgoing {
            f.old.set(key, v)
        }
    }
    fn boost(&self) {
        if self.prefs.volume > 100 {
            let gain = (self.prefs.volume as f64 / 100.).to_string();
            let cmd = json!(["af-command", "boost", "volume", gain, "volume"]);
            if let Some(deck) = &self.deck {
                deck.send(cmd.clone());
            }
            if let Some(f) = &self.outgoing {
                f.old.send(cmd);
            }
        }
    }
    fn levels(&mut self) {
        let Some(deck) = &self.deck else { return };
        let volume = self.prefs.volume.min(100) as f64;
        let mut incoming = volume;
        if let Some(f) = &self.outgoing {
            let ratio = (self.position() / f.seconds).clamp(0., 1.);
            // Ease both endpoints while keeping the summed amplitude
            // bounded. mpv's native volume control has a cubic curve.
            let (new, old) = fade_levels(ratio);
            incoming = volume * new;
            f.old.set("volume", volume * old);
            if ratio >= 1. {
                self.outgoing = None
            }
        }
        deck.set("volume", incoming);
    }
    fn progress(&mut self) {
        if self.paused || !self.ready || self.drag.is_some() {
            return;
        }
        if self.outgoing.is_some() {
            self.levels();
            return;
        }
        let left = self.duration() - self.position();
        let fade = (self.prefs.fade as f64).min(self.duration() / 2.);
        if self.queued.is_none()
            && self.segment_end.is_none()
            && left > 0.
            && left <= fade
            && let Some(index) = self.queue.upcoming(self.prefs.repeat)
        {
            self.play(index, left)
        }
    }
    fn event(&mut self, v: Value) {
        match v["event"].as_str() {
            Some("failed") => self.error(if v["missing"] == true {
                "Install video\\mpv.exe beside UltraPXL to play audio."
            } else {
                "Audio player closed unexpectedly."
            }),
            Some("start-file") => {
                if self.started
                    && let Some(index) = self.queued
                {
                    self.reset(index)
                }
                self.started = true;
            }
            Some("end-file") if v["reason"] == "error" => {
                self.error("Can’t play this track. Check the file and audio output.")
            }
            Some("file-loaded") => {
                self.ready = true;
                // mpv recreates lavfi on format changes. Restore live gain.
                self.boost();
                self.plan()
            }
            Some("property-change") => {
                let data = &v["data"];
                if data.is_null() {
                    return;
                }
                let n = data.as_f64().unwrap_or_default();
                match v["name"].as_str().unwrap_or_default() {
                    // The pointer owns the clock until release, including
                    // lyrics, spectrum and saved listening position.
                    "time-pos" | "pause" | "eof-reached" if self.drag.is_some() => {}
                    // A paused decoder can report the buffered preroll
                    // after acknowledging an exact seek. Keep the chosen
                    // time visible until playback actually resumes.
                    "time-pos" if self.paused && self.source.pinned => {}
                    "time-pos" => {
                        self.source.pinned = false;
                        // At gapless A–B wrap mpv subtracts buffered output
                        // from the new timestamp, briefly reporting time
                        // before A. That audio is the tail of the same loop.
                        self.source.time =
                            if let (Some(a), Some(b)) = (self.segment_start, self.segment_end) {
                                let start = a + self.queue.current().map_or(0., |t| t.start);
                                start + (n - start).rem_euclid(b - a)
                            } else {
                                n
                            };
                        self.progress()
                    }
                    "pause" if !self.video_pause => self.paused = data == true,
                    "eof-reached" if data == true && self.ready => {
                        self.ended = true;
                        self.paused = true;
                        self.outgoing = None;
                    }
                    "duration" => {
                        let first = self.source.duration == 0.;
                        self.source.duration = n;
                        if first && self.prefs.fade > 0 {
                            self.plan()
                        }
                    }
                    "audio-codec-name" => {
                        self.source.codec = data.as_str().unwrap_or_default().into()
                    }
                    "audio-bitrate" => self.source.live_rate = super::bitrate(data),
                    "audio-params" => {
                        self.source.sample_rate = data["samplerate"].as_u64().unwrap_or_default();
                        self.source.channels =
                            data["channels"].as_str().unwrap_or_default().to_owned();
                    }
                    "track-list" => {
                        self.source.embedded =
                            Some(data.as_array().is_some_and(|tracks| {
                                tracks.iter().any(|t| t["albumart"] == true)
                            }));
                        let selected = super::selected_track(data, "audio");
                        self.source.declared_rate =
                            selected.and_then(|t| super::bitrate(&t["demux-bitrate"]));
                        if let Some(track) = selected
                            && let Some(depth) =
                                track["demux-bits-per-sample"].as_u64().or_else(|| {
                                    let pcm = track["codec"].as_str()?.strip_prefix("pcm_")?;
                                    pcm.get(1..3)?.parse().ok()
                                })
                        {
                            self.source.depth = depth;
                        }
                    }
                    "metadata" => {
                        if let Some(tags) = data.as_object() {
                            for (k, v) in tags {
                                let Some(s) = v.as_str() else { continue };
                                let field = match k.to_ascii_lowercase().as_str() {
                                    "genre" => {
                                        self.source.spoken = matches!(
                                            s.to_ascii_lowercase().as_str(),
                                            "audiobook" | "audio book" | "podcast" | "spoken word"
                                        );
                                        continue;
                                    }
                                    "title" => &mut self.source.title,
                                    "artist" => &mut self.source.artist,
                                    "album" => &mut self.source.album,
                                    "date" | "year" => &mut self.source.year,
                                    name if name.starts_with("lyrics")
                                        || name.starts_with("unsyncedlyrics") =>
                                    {
                                        if !self.source.sidecar {
                                            self.source.lines = audio::list::lyrics(s)
                                        }
                                        continue;
                                    }
                                    _ => continue,
                                };
                                *field = s.chars().take(500).collect();
                            }
                            self.queue
                                .remember_tags(&self.source.title, &self.source.artist);
                        }
                    }
                    "audio-device-list" => {
                        if let Some(list) = data.as_array() {
                            self.devices = list
                                .iter()
                                .filter_map(|v| {
                                    Some((
                                        v["name"].as_str()?.into(),
                                        v["description"].as_str()?.into(),
                                    ))
                                })
                                .collect();
                            if self.device != "auto"
                                && !self.devices.iter().any(|(name, _)| name == &self.device)
                            {
                                // Never switch from a removed headset to speakers while playing.
                                self.video_pause = false;
                                self.paused = true;
                                self.set("pause", true);
                                self.device = "auto".into();
                                self.set("audio-device", "auto");
                                self.notice = Some((
                                    "Output disconnected · Paused on default output",
                                    Instant::now(),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
            None if v["error"] != "success" => {
                self.notice = Some(("Playback option unavailable", Instant::now()))
            }
            _ => {}
        }
    }
    pub fn cadence(&self, minimized: bool) {
        if let Some(deck) = &self.deck {
            let near_fade = self.prefs.fade > 0
                && self.queued.is_none()
                && self.segment_end.is_none()
                && self.duration() - self.position() < self.prefs.fade as f64 + 1.;
            deck.cadence(if self.outgoing.is_some() {
                16
            } else if near_fade || (self.prefs.spectrum && !minimized) {
                50
            } else if minimized {
                250
            } else if self.panel != Panel::Lyrics
                && self.segment_start.is_none()
                && self.duration() > 600. * (f64::from(self.prefs.rate) / 100.)
            {
                // The elapsed clock shows whole seconds and the playhead
                // moves only a few pixels per second on long recordings.
                250
            } else {
                125
            })
        }
    }
    pub fn drain(&mut self) {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok((entries, index)) => {
                    self.scan = None;
                    if entries.is_empty() {
                        self.error("No local audio tracks found in this playlist.")
                    } else if self.queue.len() == 0 {
                        self.queue.scanned(entries, index);
                        self.play(index, 0.)
                    } else if self.queue.len() == 1 {
                        self.queue.scanned(entries, index);
                        self.offset = self.queue.visible_current().saturating_sub(2);
                        self.plan();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scan = None;
                    self.error("Could not read the queue.")
                }
                _ => {}
            }
        }
        while let Some(v) = self.deck.as_ref().and_then(Deck::next) {
            self.event(v)
        }
        if self.ready
            && self.source.duration > 0.
            && self
                .source
                .job
                .as_ref()
                .is_none_or(|job| job.spectrum != self.prefs.spectrum)
            && let Some(embedded) = self.source.embedded
            && let Some(track) = self.queue.current()
        {
            self.source.job = analysis::Job::start(
                self.window,
                track.path.clone(),
                self.source.duration,
                embedded,
                self.prefs.spectrum,
            )
        }
        if let Some(job) = &self.source.job {
            for r in job.rx.try_iter() {
                match r {
                    analysis::Result::Identity(id) => self.source.identity = Some(id),
                    analysis::Result::Depth(n) => self.source.depth = n,
                    analysis::Result::Cover(frame, png) => {
                        self.source.cover = Some(frame);
                        self.source.cover_png = Some(png);
                    }
                    analysis::Result::Lines(lines) => {
                        self.source.sidecar = true;
                        self.source.lines = lines
                    }
                    analysis::Result::Wave(data) => self.source.samples = Some(data),
                }
            }
        }
        self.resume_track();
        if let Some(message) = self.queue.poll_save() {
            self.notice = Some((message, Instant::now()));
        }
        if self.sleep.is_some_and(|t| t <= Instant::now()) {
            self.sleep = None;
            self.video_pause = false;
            self.set("pause", true);
            self.paused = true;
        }
    }
    pub(crate) fn apply_preferences(&mut self, prefs: Listening) {
        let old = self.prefs;
        self.prefs = prefs;
        if old.remember != prefs.remember {
            self.remember_enabled(prefs.remember)
        }
        if old.rate != prefs.rate {
            self.act(Action::Speed(prefs.rate))
        }
        if old.gain != prefs.gain {
            self.act(Action::Gain(prefs.gain))
        }
        if old.fade != prefs.fade || old.repeat != prefs.repeat {
            self.plan()
        }
        if old.muted != prefs.muted && prefs.muted {
            self.set("mute", true)
        }
        if old.bands != prefs.bands || (old.volume > 100) != (prefs.volume > 100) {
            self.set("af", filters(prefs));
        } else if old.volume != prefs.volume {
            self.boost()
        }
        if old.volume != prefs.volume {
            self.levels()
        }
        if old.muted != prefs.muted && !prefs.muted {
            self.set("mute", false)
        }
    }
    fn silent_drag(&self) -> bool {
        !self.prefs.audible_scrub || self.prefs.scrub_ms == 0
    }
    fn preview_interval(&self) -> Duration {
        Duration::from_millis(self.prefs.scrub_ms.into())
    }
    pub fn scrubbing(&self) -> bool {
        self.drag.is_some()
    }

    // Return the delay to the next preview if the pointer stops moving.
    pub fn scrub(&mut self, value: f64) -> Option<u32> {
        if !self.ready || self.duration() <= 0. {
            return None;
        }
        if self.drag.is_none() {
            // A preview near the end must not advance into the next song.
            if self.queued.take().is_some()
                && let Some(deck) = &self.deck
            {
                deck.send(json!(["playlist-clear"]));
            }
            if self.silent_drag() {
                self.set("pause", true);
            }
            self.drag = Some(Scrub {
                sent: None,
                at: Instant::now(),
            });
        }
        self.target(value);
        if self.prefs.scrub_ms == 0 {
            return None;
        }
        let drag = self.drag.as_ref()?;
        if drag.sent == Some(self.source.time) {
            return None;
        }
        if drag.sent.is_some()
            && let Some(remaining) = self.preview_interval().checked_sub(drag.at.elapsed())
        {
            return Some(remaining.as_millis() as u32 + 1);
        }
        self.preview_scrub();
        None
    }
    pub fn preview_scrub(&mut self) {
        if self.prefs.scrub_ms != 0
            && let Some(drag) = &mut self.drag
            && drag.sent != Some(self.source.time)
        {
            drag.sent = Some(self.source.time);
            drag.at = Instant::now();
            self.send_seek();
            // keep-open can pause the decoder at EOF during a long drag.
            if !self.paused && !self.silent_drag() {
                self.set("pause", false)
            }
        }
    }
    pub fn finish_scrub(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.source.pinned = self.paused;
            // Quick clicks already issued an exact seek on mouse down.
            if drag.sent != Some(self.source.time)
                || (!self.paused
                    && (self.silent_drag()
                        || drag.at.elapsed() >= self.preview_interval()
                        || self.duration() - self.position() < 0.5))
            {
                self.send_seek();
                self.set("pause", self.paused);
            }
            self.plan();
        }
    }
    pub fn seek(&mut self, value: f64) {
        self.target(value);
        if self.drag.is_some() {
            self.finish_scrub()
        } else {
            self.send_seek()
        }
    }
    fn target(&mut self, value: f64) {
        self.resume.cancel();
        if let (Some(a), Some(b)) = (self.segment_start, self.segment_end)
            && !(a..b).contains(&value)
        {
            self.clear_segment();
            self.plan();
        }
        if self.outgoing.take().is_some() {
            self.levels()
        }
        if let Some(t) = self.queue.current() {
            self.source.pinned = false;
            self.source.time = t.start + value.clamp(0., (self.duration() - 0.025).max(0.));
            self.ended = false;
        }
    }
    fn send_seek(&self) {
        if let Some(deck) = &self.deck {
            deck.send(json!(["seek", self.source.time, "absolute+exact"]));
        }
    }
    pub fn add(&mut self, path: PathBuf, next: bool) {
        if !audio::song(&path) {
            self.notice = Some(("Choose an audio track", Instant::now()));
            return;
        }
        self.queue.add(Track::file(path), next);
        if self.queue.len() == 1 {
            self.play(0, 0.)
        } else {
            self.plan()
        }
        self.panel = Panel::Queue;
    }
    pub fn act(&mut self, action: Action) {
        use Action::*;
        match action {
            Toggle if self.ended || self.error.is_some() => self.play(self.queue.index, 0.),
            Toggle => {
                self.video_pause = false;
                self.paused = !self.paused;
                self.set(
                    "pause",
                    self.paused || (self.scrubbing() && self.silent_drag()),
                )
            }
            Prev | Next if self.queue.len() > 0 => {
                let n = self.queue.len();
                self.play(
                    (self.queue.index + if action == Prev { n - 1 } else { 1 }) % n,
                    0.,
                )
            }
            Restart => self.seek(0.),
            Segment => self.segment(),
            ClearSegment => {
                let active = self.segment_end.is_some();
                self.clear_segment();
                if active {
                    self.plan();
                }
                self.notice = Some(("A–B repeat off", Instant::now()));
            }
            Remember => self.remember_enabled(!self.prefs.remember),
            Skip(by) => self.seek(self.position() + by as f64),
            SkipSize(n) => self.prefs.skip = n,
            Select(i) => self.play(i, 0.),
            Shuffle => {
                self.queue.shuffle();
                self.offset = self.queue.visible_current().saturating_sub(2);
                self.plan()
            }
            Repeat => {
                self.prefs.repeat = (self.prefs.repeat + 1) % 3;
                self.plan()
            }
            Move(i, d) => {
                self.queue.edit(i, d);
                self.plan()
            }
            Clear => {
                if let Some(t) = self.queue.current().cloned() {
                    self.queue = Queue::new(vec![t], 0);
                    self.offset = 0;
                    self.plan()
                }
            }
            Mute | Level(_) => {
                let old = self.prefs.volume;
                if let Level(by) = action {
                    self.prefs.volume = (self.prefs.volume as i32 + by).clamp(0, 200) as u8;
                    self.prefs.muted = self.prefs.volume == 0;
                } else {
                    self.prefs.muted = !self.prefs.muted;
                    if self.prefs.volume == 0 {
                        self.prefs.volume = 60
                    }
                }
                if (old > 100) != (self.prefs.volume > 100) {
                    self.set("af", filters(self.prefs));
                } else if old != self.prefs.volume {
                    self.boost();
                }
                self.levels();
                self.set("mute", self.prefs.muted);
            }
            Rate(d) => self.act(Speed((self.prefs.rate as i32 + d).clamp(25, 400) as u16)),
            Speed(rate) => {
                self.prefs.rate = rate;
                self.set("speed", rate as f64 / 100.)
            }
            Show(panel) => {
                self.source.info_offset = 0;
                self.focus = None;
                self.panel = if self.panel == panel {
                    Panel::None
                } else {
                    panel
                };
                self.lyrics_offset = None;
                self.offset = self.queue.visible_current().saturating_sub(2)
            }
            Line(i) => {
                if let Some((Some(t), _)) = self.source.lines.get(i) {
                    self.lyrics_offset = None;
                    self.seek(*t - self.queue.current().map_or(0., |t| t.start))
                }
            }
            Gain(g) => {
                self.prefs.gain = g;
                self.set("replaygain", ["no", "track", "album"][g as usize])
            }
            Spectrum => {
                self.prefs.spectrum = !self.prefs.spectrum;
                self.notice = Some((
                    if self.prefs.spectrum {
                        "Spectrum on"
                    } else {
                        "Spectrum off"
                    },
                    Instant::now(),
                ));
            }
            Sleep(minutes) => {
                self.sleep =
                    (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes as u64 * 60))
            }
            Fade(seconds) => {
                self.prefs.fade = seconds;
                self.plan()
            }
            Output(i) => {
                if let Some((device, _)) = self.devices.get(i) {
                    self.device = device.clone();
                    self.set("audio-device", device.as_str())
                }
            }
            Band(_, _) | Preset(_) | Bands(_) => {
                match action {
                    Band(i, n) => self.prefs.bands[i] = n,
                    Preset(i) => self.prefs.bands = PRESETS[i].1,
                    Bands(bands) => self.prefs.bands = bands,
                    _ => unreachable!(),
                }
                self.set("af", filters(self.prefs))
            }
            _ => {}
        }
    }
}
fn fade_levels(ratio: f64) -> (f64, f64) {
    let gain = ratio * ratio * (3. - 2. * ratio);
    (gain.cbrt(), (1. - gain).cbrt())
}

// Use the same 1–2× linear amplitude boost and peak ceiling as video.
// Keep EQ ahead of the limiter, and bypass both on flat unboosted audio.
pub(crate) fn filters(prefs: Listening) -> String {
    let bands = prefs.bands;
    let mut filters = Vec::new();
    let max = bands.into_iter().max().unwrap_or_default();
    if max > 0 {
        filters.push(format!("volume=-{max}dB"))
    }
    for (f, g) in FREQ.into_iter().zip(bands) {
        if g != 0 {
            filters.push(format!("equalizer=f={f}:t=o:w=1:g={g}"))
        }
    }
    let mut chain = Vec::new();
    if !filters.is_empty() {
        chain.push(format!("lavfi=[{}]", filters.join(",")));
    }
    if prefs.volume > 100 {
        let gain = prefs.volume as f64 / 100.;
        chain.push(crate::runtime::media::boost_filter(&gain.to_string()));
    }
    chain.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    #[test]
    fn audio_information_uses_track_rate_then_live_sample() {
        let mut player = Player::open(
            0,
            "song.mp3".into(),
            Listening::default(),
            Order::default(),
            vec!["song.mp3".into()],
        );
        player.event(json!({"event":"property-change", "name":"audio-bitrate", "data":191_999.6}));
        assert_eq!(player.source.information()[0].1, "192 kbps");
        player.event(
            json!({"event":"property-change", "name":"track-list", "data":[
                {"type":"audio","selected":false,"demux-bitrate":128_000},
                {"type":"audio","selected":true,"demux-bitrate":256_000}
            ]}),
        );
        assert_eq!(player.source.information()[0].1, "256 kbps");
        assert!(player.source.format().ends_with("256 kbps"));
        player.reset(0);
        assert_eq!(player.source.information()[0].1, "Unavailable");
    }
    #[test]
    fn fade_preserves_amplitude_at_every_step() {
        assert_eq!(fade_levels(0.), (0., 1.));
        assert_eq!(fade_levels(1.), (1., 0.));
        let mut last = 0.;
        for i in 1..=100 {
            let (a, b) = fade_levels(i as f64 / 100.);
            assert!(a > last);
            assert!((a.powi(3) + b.powi(3) - 1.).abs() < 1e-9);
            last = a;
        }
    }
    #[test]
    fn no_effects_on_flat_output_and_one_limiter_after_equalization() {
        let mut p = Listening::default();
        assert_eq!(filters(p), "");
        p.volume = 100;
        p.bands[5] = 3;
        let eq = filters(p);
        assert!(eq.contains("volume=-3dB,equalizer=f=1000"));
        p.volume = 150;
        let boosted = filters(p);
        assert!(boosted.starts_with(&eq));
        assert!(boosted.contains("@boost:lavfi=[volume=1.5,alimiter="));
        assert_eq!(boosted.matches("alimiter").count(), 1);
    }
    fn wait(p: &mut Player, check: impl Fn(&Player) -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            p.drain();
            p.cadence(false);
            if check(p) {
                return;
            }
            std::thread::sleep(Duration::from_millis(12))
        }
        panic!(
            "Timeout {} index {} / {}, position {} of {}, ready {} paused {} error {:?} notice {:?}",
            p.title(),
            p.queue.index,
            p.queue.len(),
            p.position(),
            p.duration(),
            p.ready,
            p.paused,
            p.error,
            p.notice
        )
    }
    #[test]
    fn scrub_uses_excerpt_time_and_releases_on_capture_loss() {
        let mut track = Track::file("disc.flac".into());
        track.start = 20.;
        track.end = Some(50.);
        let mut p = Player::open(
            0,
            track.path.clone(),
            Listening::default(),
            Order::default(),
            vec![track.path.clone()],
        );
        p.queue = Queue::new(vec![track], 0);
        p.ready = true;
        p.paused = true;
        p.source.duration = 65.;
        p.segment_start = Some(2.);
        p.segment_end = Some(8.);
        p.scrub(5.);
        assert_eq!(p.drag.as_ref().unwrap().sent, Some(25.));
        assert_eq!(p.segment_end, Some(8.));
        p.scrub(11.);
        assert!(p.segment_end.is_none());
        p.event(json!({"event":"property-change","name":"time-pos","data":23.}));
        assert_eq!(p.position(), 11.);
        p.finish_scrub();
        p.preview_scrub(); // late timer after capture loss
        p.event(json!({"event":"property-change","name":"time-pos","data":30.8}));
        assert!(!p.scrubbing() && p.paused && p.position() == 11.);
        p.act(Toggle);
        p.event(json!({"event":"property-change","name":"time-pos","data":32.}));
        assert_eq!(p.position(), 12.);
        let mut prefs = p.prefs;
        prefs.scrub_ms = 0;
        p.apply_preferences(prefs);
        assert!(p.scrub(4.).is_none());
        p.preview_scrub();
        assert_eq!(p.drag.as_ref().unwrap().sent, None);
        p.finish_scrub();
        assert_eq!(p.position(), 4.);
        assert!(!p.paused);
    }
    #[test]
    #[ignore = "requires the optional mpv runtime and generated fixtures"]
    fn decoded_audio_scrubbing() {
        // Check the decoder's reported position before releasing the
        // pointer. Observing the UI alone would also pass with a fake drag.
        fn decoder_at(p: &mut Player, target: f64) {
            let started = Instant::now();
            let mut last = None;
            while started.elapsed() < Duration::from_secs(2) {
                while let Some(event) = p.deck.as_ref().and_then(Deck::next) {
                    if event["name"] == "time-pos" {
                        last = event["data"].as_f64();
                    }
                    p.event(event);
                    if last.is_some_and(|v| (v - target).abs() < 0.2) {
                        eprintln!("decoder reached {target}s in {:?}", started.elapsed());
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            panic!(
                "decoder position {last:?}, wanted {target}, paused {}",
                p.paused
            );
        }
        let root = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap());
        let mut p = Player::open(
            0,
            root.with_file_name("audio-fixtures").join("01.mp3"),
            Listening::default(),
            Order::default(),
            vec![],
        );
        wait(&mut p, |p| {
            p.ready && p.position() > 0.1 && p.queued == Some(1) && p.source.sidecar
        });
        let pid = p.deck.as_ref().unwrap().pid();
        p.scrub(4.);
        decoder_at(&mut p, 4.);
        assert_eq!(p.position(), 4.);
        assert_eq!(p.source.line(), Some(1));
        assert!(p.scrubbing() && !p.paused && p.queued.is_none());
        p.drag.as_mut().unwrap().at = Instant::now();
        for i in 0..200 {
            p.scrub(if i % 2 == 0 { 6. } else { 1.5 });
        }
        assert_eq!(p.drag.as_ref().unwrap().sent, Some(4.));
        assert_eq!(p.source.line(), Some(0));
        p.preview_scrub();
        decoder_at(&mut p, 1.5);
        p.scrub(8.);
        p.preview_scrub();
        std::thread::sleep(Duration::from_millis(350));
        p.drain();
        assert_eq!(p.queue.index, 0);
        assert!(!p.ended && !p.paused);
        p.scrub(2.);
        p.preview_scrub();
        decoder_at(&mut p, 2.);
        p.seek(5.);
        decoder_at(&mut p, 5.);
        assert!(!p.scrubbing() && p.queued == Some(1));
        wait(&mut p, |p| p.position() > 5.2 && !p.paused);
        // EOF for an old preview can be waiting in IPC when the pointer
        // reverses and releases. It must not end the new selection.
        p.scrub(8.);
        std::thread::sleep(Duration::from_millis(250));
        p.seek(3.);
        decoder_at(&mut p, 3.);
        assert!(!p.ended, "late preview ended playback");
        wait(&mut p, |p| p.position() > 3.2 && !p.paused);
        p.act(Toggle);
        wait(&mut p, |p| p.paused);
        p.scrub(1.);
        decoder_at(&mut p, 1.);
        p.scrub(4.5);
        p.finish_scrub();
        decoder_at(&mut p, 4.5);
        std::thread::sleep(Duration::from_millis(270));
        p.drain();
        assert!(
            p.paused && (p.position() - 4.5).abs() < 0.08,
            "paused={} clock={}",
            p.paused,
            p.position()
        );
        p.scrub(3.);
        p.act(Next);
        p.finish_scrub();
        wait(&mut p, |p| {
            p.ready && p.queue.index == 1 && p.position() > 0.1
        });
        assert!(p.position() < 1. && !p.scrubbing());
        for ms in [50, 160, 0] {
            let mut prefs = p.prefs;
            prefs.audible_scrub = false;
            prefs.scrub_ms = ms;
            prefs.rate = 125;
            p.apply_preferences(prefs);
            p.scrub(1.5);
            if ms != 0 {
                decoder_at(&mut p, 1.5)
            }
            p.scrub(0.6);
            p.finish_scrub();
            decoder_at(&mut p, 0.6);
            wait(&mut p, |p| p.position() > 0.85 && !p.paused);
        }
        assert_eq!(p.deck.as_ref().unwrap().pid(), pid);
    }
    #[test]
    #[ignore = "requires the optional mpv runtime and generated fixtures"]
    fn decoded_audio_sessions() {
        let root = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap());
        let album = root.with_file_name("audio-fixtures");
        let mut p = Player::open(
            0,
            album.join("01.mp3"),
            Listening::default(),
            Order::default(),
            Vec::new(),
        );
        wait(&mut p, |p| {
            p.source.cover.is_some() && p.source.samples.is_some() && p.position() > 0.1
        });
        let policy = crate::prefs::Opening::default();
        p.video_focus(true, policy);
        assert!(p.paused && p.video_pause);
        p.video_focus(false, policy);
        assert!(!p.paused);
        p.act(Toggle);
        p.video_focus(true, policy);
        p.video_focus(false, policy);
        assert!(p.paused && !p.video_pause);
        p.act(Toggle);
        p.video_focus(true, policy);
        p.video_focus(
            false,
            crate::prefs::Opening {
                resume: false,
                ..policy
            },
        );
        assert!(p.paused && !p.video_pause);
        p.act(Toggle);
        let process = p.deck.as_ref().unwrap().pid();
        p.replace(album.join("03.opus"), Order::default(), Vec::new());
        wait(&mut p, |p| p.source.codec == "opus" && p.position() > 0.1);
        p.replace(album.join("01.mp3"), Order::default(), Vec::new());
        wait(&mut p, |p| {
            p.source.cover.is_some() && p.source.samples.is_some() && p.position() > 0.1
        });
        assert_eq!(p.deck.as_ref().unwrap().pid(), process);
        assert_eq!(p.title(), "Deep Water");
        assert!(p.source.information()[0].1.ends_with("kbps"));
        assert_eq!(p.artist(), "Studio Sessions");
        assert_eq!(p.queue.len(), 3);
        assert!(p.devices.iter().any(|(n, _)| n == "auto"));
        p.act(Toggle);
        wait(&mut p, |p| p.paused);
        p.act(Line(1));
        wait(&mut p, |p| p.position() > 2.9);
        p.act(Preset(1));
        p.act(Gain(1));
        p.act(Speed(125));
        p.act(Level(15));
        p.act(Mute);
        p.act(Toggle);
        wait(&mut p, |p| p.position() > 3.4 && !p.paused);
        assert!(p.notice.is_none(), "{:?}", p.notice);
        p.act(Preset(0));
        p.seek(7.6);
        wait(&mut p, |p| {
            p.queue.index == 1 && p.position() > 0.1 && p.source.sample_rate == 96000
        });
        assert_eq!(p.title(), "Second");
        wait(&mut p, |p| p.source.depth == 24);
        assert_eq!(p.source.artist, "");
        assert!(p.notice.is_none(), "{:?}", p.notice);
        p.act(Repeat);
        p.seek(7.6);
        wait(&mut p, |p| {
            p.queue.index == 1 && p.position() < 1. && p.position() > 0.1
        });
        p.act(Repeat);
        p.act(Fade(2));
        p.seek(6.5);
        wait(&mut p, |p| {
            p.outgoing.is_some() && p.queue.index == 2 && p.position() > 0.1
        });
        wait(&mut p, |p| p.outgoing.is_none() && p.position() > 1.);
        p.act(Repeat);
        p.act(Fade(0));
        p.seek(7.6);
        wait(&mut p, |p| p.ended);
        p.act(Toggle);
        wait(&mut p, |p| !p.ended && p.position() > 0.1);
        p.sleep = Some(Instant::now());
        p.drain();
        assert!(p.paused);
        let pid = p.deck.as_ref().unwrap().pid();
        let started = Instant::now();
        for i in 0..16 {
            p.act(Prev);
            if i < 4 {
                std::thread::sleep(Duration::from_millis(30));
            }
            p.act(Next)
        }
        wait(&mut p, |p| p.position() > 0.1 && p.source.codec == "opus");
        eprintln!(
            "32 reversals including 120ms waits, fresh Opus audio after {:?}",
            started.elapsed()
        );
        assert_eq!(p.deck.as_ref().unwrap().pid(), pid);
        assert_eq!(p.queue.index, 2);
        assert!(p.source.artist.is_empty());
        p.act(Preset(1));
        p.act(Level(75));
        p.act(Level(10));
        p.act(Level(40));
        p.act(Bands([0; 10]));
        p.act(Level(-120));
        wait(&mut p, |p| p.position() > 0.5);
        assert!(p.notice.is_none(), "{:?}", p.notice);
        // Simulate removal of the explicitly selected endpoint. The
        // replacement default must remain paused.
        p.device = "removed".into();
        p.event(json!({"event":"property-change","name":"audio-device-list",
            "data":[{"name":"auto","description":"Default"}]}));
        assert_eq!(p.device, "auto");
        assert!(p.paused);
        // Reordering can keep the next numeric index while changing the
        // actual file. The prequeued mpv entry must change too.
        p.act(Select(0));
        wait(&mut p, |p| p.ready && p.position() > 0.);
        p.act(Move(2, isize::MAX));
        p.seek(7.5);
        wait(&mut p, |p| p.queue.index == 1 && p.source.codec == "opus");
        drop(p);
        let mut cue = Player::open(
            0,
            root.with_file_name("cuts.cue"),
            Listening::default(),
            Order::default(),
            Vec::new(),
        );
        wait(&mut cue, |p| p.ready && p.position() > 0.);
        assert_eq!(cue.duration(), 3.);
        cue.seek(2.8);
        wait(&mut cue, |p| p.queue.index == 1 && p.position() > 0.);
        assert_eq!(cue.title(), "Part two");
        assert!(cue.position() < 1.);
        // A and B are relative to the selected CUE excerpt.
        cue.act(Fade(2));
        cue.seek(0.5);
        cue.act(Segment);
        cue.act(ClearSegment);
        assert!(cue.segment_start.is_none());
        cue.act(Segment);
        cue.act(Segment);
        assert!(cue.segment_end.is_none());
        cue.seek(1.1);
        cue.act(Segment);
        assert_eq!(cue.segment_start, Some(0.5));
        for _ in 0..2 {
            wait(&mut cue, |p| p.position() > 0.87);
            wait(&mut cue, |p| (0.49..0.8).contains(&p.position()));
            assert_eq!(cue.queue.index, 1);
        }
        cue.seek(1.8);
        assert!(cue.segment_start.is_none());
        wait(&mut cue, |p| p.position() > 2.1);
        let mut bad = Player::open(
            0,
            root.with_file_name("broken.mp3"),
            Listening::default(),
            Order::default(),
            Vec::new(),
        );
        wait(&mut bad, |p| p.error.is_some());
        bad.add(album.join("02.flac"), true);
        bad.act(Next);
        wait(&mut bad, |p| p.ready && p.position() > 0.);
    }
}
