//! Window-owned listening session. A replacement drops its private receiver,
//! so a late notification can never update a different selection.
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
    pub bitrate: u64,
    pub lines: Vec<(Option<f64>, String)>,
    pub cover: Option<Arc<ultrapxl_image::Frame>>,
    pub samples: Option<Arc<analysis::Samples>>,
    pub duration: f64,
    pub time: f64,
    job: Option<analysis::Job>,
    sidecar: bool,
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
        if self.bitrate > 0 {
            out.push(format!("{} kbps", self.bitrate))
        }
        out.join("  ·  ")
    }
    pub fn line(&self) -> Option<usize> {
        self.lines
            .partition_point(|(t, _)| t.is_some_and(|v| v <= self.time))
            .checked_sub(1)
    }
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
    outgoing: Option<Fade>,
    queued: Option<usize>,
    started: bool,
    pub paused: bool,
    pub ended: bool,
    pub ready: bool,
    pub error: Option<&'static str>,
    pub panel: Panel,
    pub offset: usize,
    pub lyrics_offset: Option<usize>,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub cursor: f32,
    pub drag: Option<f64>,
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
        // Start the selected track without waiting for a potentially large
        // folder to finish enumerating. Playlists resolve on the worker.
        let selected = (queue.is_empty() && audio::song(&path)).then(|| Track::file(path.clone()));
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("audio queue".into())
            .spawn(move || {
                let _ = tx.send(if queue.is_empty() {
                    audio::list::scan(path, order)
                } else {
                    (queue.into_iter().map(Track::file).collect(), 0)
                });
                audio::wake(window)
            });
        let mut player = Self {
            window,
            scan: Some(rx),
            prefs,
            queue: Queue::default(),
            source: Source::default(),
            deck: None,
            outgoing: None,
            queued: None,
            started: false,
            paused: false,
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
        if let Some(track) = selected {
            player.queue = Queue::new(vec![track], 0);
            player.play(0, 0.);
        }
        player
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
        self.drag.unwrap_or_else(|| {
            (self.source.time - self.queue.current().map_or(0., |t| t.start))
                .max(0.)
                .min(self.duration())
        })
    }
    fn error(&mut self, msg: &'static str) {
        self.outgoing = None;
        self.deck = None;
        self.error = Some(msg);
        self.paused = true;
        self.ready = false;
        self.queued = None;
    }
    fn reset(&mut self, index: usize) {
        self.queue.index = index;
        self.selected = self.queue.current().map(|t| t.path.clone());
        self.source = Source::default();
        self.offset = index.saturating_sub(2);
        self.lyrics_offset = None;
        self.drag = None;
        self.focus = None;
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
        if let Some(old) = self.deck.take()
            && fade > 0.
        {
            self.outgoing = Some(Fade { old, seconds: fade })
        }
        self.reset(index);
        self.started = false;
        let Ok(deck) = Deck::start(self.window) else {
            self.error("Could not start audio playback.");
            return;
        };
        let p = self.prefs;
        deck.set("volume", if self.outgoing.is_some() { 0 } else { p.volume });
        deck.set("mute", p.muted);
        deck.set("speed", p.rate as f64 / 100.);
        if self.device != "auto" {
            deck.set("audio-device", self.device.as_str())
        }
        deck.set("replaygain", ["no", "track", "album"][p.gain as usize]);
        if let Some(filter) = equalizer(p.bands) {
            deck.set("af", filter)
        }
        deck.load(&track, false);
        deck.set("pause", false);
        self.deck = Some(deck);
    }
    fn plan(&mut self) {
        let Some(deck) = &self.deck else { return };
        if !self.ready {
            return;
        }
        let next = self.queue.upcoming(self.prefs.repeat);
        let fade = self.prefs.fade > 0 && self.duration() > 2. && next != Some(self.queue.index);
        let append = next.filter(|_| !fade);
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
    fn levels(&mut self) {
        let Some(deck) = &self.deck else { return };
        let volume = self.prefs.volume as f64;
        let mut incoming = volume;
        if let Some(f) = &self.outgoing {
            let ratio = (self.position() / f.seconds).clamp(0., 1.);
            // mpv's volume control has a cubic amplitude curve.
            incoming = volume * ratio.cbrt();
            f.old.set("volume", volume * (1. - ratio).cbrt());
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
                self.plan()
            }
            Some("property-change") => {
                let data = &v["data"];
                if data.is_null() {
                    return;
                }
                let n = data.as_f64().unwrap_or_default();
                match v["name"].as_str().unwrap_or_default() {
                    "time-pos" => {
                        self.source.time = n;
                        self.progress()
                    }
                    "pause" => self.paused = data == true,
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
                    "audio-bitrate" => self.source.bitrate = (n / 1000.).round() as u64,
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
                        if let Some(track) = data.as_array().and_then(|a| {
                            a.iter()
                                .find(|t| t["type"] == "audio" && t["selected"] == true)
                        }) {
                            if let Some(depth) =
                                track["demux-bits-per-sample"].as_u64().or_else(|| {
                                    let pcm = track["codec"].as_str()?.strip_prefix("pcm_")?;
                                    pcm.get(1..3)?.parse().ok()
                                })
                            {
                                self.source.depth = depth;
                            }
                            if self.source.bitrate == 0 {
                                self.source.bitrate =
                                    track["demux-bitrate"].as_u64().unwrap_or_default() / 1000
                            }
                        }
                    }
                    "metadata" => {
                        if let Some(tags) = data.as_object() {
                            for (k, v) in tags {
                                let Some(s) = v.as_str() else { continue };
                                let field = match k.to_ascii_lowercase().as_str() {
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
                                .collect()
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
            deck.cadence(if self.outgoing.is_some() {
                32
            } else if self.prefs.fade > 0 || (self.prefs.spectrum && !minimized) {
                50
            } else if minimized {
                200
            } else {
                100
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
                        self.queue = Queue::new(entries, index);
                        self.play(index, 0.)
                    } else if self.queue.len() == 1 {
                        self.queue = Queue::new(entries, index);
                        self.offset = index.saturating_sub(2);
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
            && self.source.job.is_none()
            && let Some(embedded) = self.source.embedded
            && let Some(track) = self.queue.current()
        {
            self.source.job = analysis::Job::start(
                self.window,
                track.path.clone(),
                self.source.duration,
                embedded,
            )
        }
        if let Some(job) = &self.source.job {
            for r in job.rx.try_iter() {
                match r {
                    analysis::Result::Depth(n) => self.source.depth = n,
                    analysis::Result::Cover(frame) => self.source.cover = Some(Arc::new(frame)),
                    analysis::Result::Lines(lines) => {
                        self.source.sidecar = true;
                        self.source.lines = lines
                    }
                    analysis::Result::Wave(data) => self.source.samples = Some(data),
                }
            }
        }
        if self.sleep.is_some_and(|t| t <= Instant::now()) {
            self.sleep = None;
            self.set("pause", true);
            self.paused = true;
        }
    }
    pub fn seek(&mut self, value: f64) {
        self.drag = None;
        if self.outgoing.take().is_some() {
            self.levels()
        }
        if let Some(t) = self.queue.current()
            && let Some(deck) = &self.deck
        {
            let p = t.start + value.clamp(0., (self.duration() - 0.025).max(0.));
            self.source.time = p;
            self.ended = false;
            deck.send(json!(["seek", p, "absolute+exact"]));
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
                self.paused = !self.paused;
                self.set("pause", self.paused)
            }
            Prev | Next if self.queue.len() > 0 => {
                let n = self.queue.len();
                self.play(
                    (self.queue.index + if action == Prev { n - 1 } else { 1 }) % n,
                    0.,
                )
            }
            Restart => self.seek(0.),
            Skip(by) => self.seek(self.position() + by as f64),
            SkipSize(n) => self.prefs.skip = n,
            Select(i) => self.play(i, 0.),
            Shuffle => {
                self.queue.shuffle();
                self.offset = self.queue.index.saturating_sub(2);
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
                if let Level(by) = action {
                    self.prefs.volume = (self.prefs.volume as i32 + by).clamp(0, 200) as u8;
                    self.prefs.muted = self.prefs.volume == 0;
                } else {
                    self.prefs.muted = !self.prefs.muted;
                    if self.prefs.volume == 0 {
                        self.prefs.volume = 60
                    }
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
                self.focus = None;
                self.panel = if self.panel == panel {
                    Panel::None
                } else {
                    panel
                };
                self.lyrics_offset = None;
                self.offset = self.queue.index.saturating_sub(2)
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
            Band(_, _) | Preset(_) => {
                match action {
                    Band(i, n) => self.prefs.bands[i] = n,
                    Preset(i) => self.prefs.bands = PRESETS[i].1,
                    _ => unreachable!(),
                }
                self.set("af", equalizer(self.prefs.bands).unwrap_or_default())
            }
            _ => {}
        }
    }
}
fn equalizer(bands: [i8; 10]) -> Option<String> {
    let mut filters = Vec::new();
    let max = bands.into_iter().max()?.max(0);
    if max > 0 {
        filters.push(format!("volume=-{max}dB"))
    }
    for (f, g) in FREQ.into_iter().zip(bands) {
        if g != 0 {
            filters.push(format!("equalizer=f={f}:t=o:w=1:g={g}"))
        }
    }
    (!filters.is_empty()).then(|| format!("lavfi=[{}]", filters.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    fn wait(p: &mut Player, check: impl Fn(&Player) -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            p.drain();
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
        assert_eq!(p.title(), "Deep Water");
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
        for _ in 0..4 {
            p.act(Prev);
            std::thread::sleep(Duration::from_millis(30));
            p.act(Next)
        }
        wait(&mut p, |p| p.position() > 0.1);
        assert_eq!(p.queue.index, 2);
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
