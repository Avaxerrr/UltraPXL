//! Window-local transport. Each movie accepts only its own playback events.
use super::*;
use crate::runtime::video::capture::{Capture, Output};
use crate::{
    commands::Transport,
    prefs::{AfterVideo, Playback, Positions, VideoHdr},
    runtime::video::{
        Event, HDR_OFF, PROFILE_5_OFF, Session, TRANSFER, dolby_profile, hdr_format,
        preview::Openings,
    },
};
use serde_json::{Value, json};
mod options;
mod picture;

#[derive(Clone, Copy)]
pub struct Sound {
    pub volume: u8,
    pub muted: bool,
}
impl Default for Sound {
    fn default() -> Self {
        Playback::default().into()
    }
}
impl From<Playback> for Sound {
    fn from(playback: Playback) -> Self {
        Self {
            volume: playback.volume,
            muted: playback.muted,
        }
    }
}
#[derive(Clone, Default)]
pub struct Status {
    pub chapters: Vec<options::Chapter>,
    pub segment_start: Option<f64>,
    pub segment_end: Option<f64>,
    pub audio_delay: i32,
    pub subtitle_delay: i32,
    pub caption_prefs: crate::prefs::CaptionPrefs,
    pub software: bool,
    pub zoom: f64,
    pub aspect: crate::commands::VideoAspect,
    pub time: f64,
    pub duration: f64,
    pub preview: Option<f64>,
    pub paused: bool,
    pub ended: bool,
    pub looping: bool,
    pub speed: u16,
    pub skip: u16,
    pub precise: bool,
    pub inspect_time: bool,
    pub sound: Sound,
    pub tracks: Vec<Track>,
    pub ready: bool,
    pub opening: Option<Arc<ultrapxl_image::Frame>>,
    pub show_progress: bool,
}
#[derive(Clone)]
pub struct Track {
    pub subtitles: bool,
    pub id: u64,
    pub name: String,
    pub selected: bool,
}
impl Status {
    pub fn audio(&self) -> bool {
        self.tracks.iter().any(|t| !t.subtitles)
    }
    pub fn captions(&self) -> bool {
        self.tracks.iter().any(|t| t.subtitles && t.selected)
    }
}
struct Scrub {
    was_paused: bool,
    requested: f64,
    sent: Option<Instant>,
    coarse: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum HdrOutput {
    #[default]
    Automatic,
    Off(&'static str),
    Passthrough,
}

#[derive(Default)]
pub(super) struct Movie {
    picture: picture::Picture,
    pub(super) capture: Option<Capture>,
    capture_time: f64,
    pub(super) status: Status,
    session: Option<Session>,
    pub(super) parked: Option<Session>,
    pub(super) revision: Option<crate::runtime::Revision>,
    pub(super) rows: crate::runtime::extras::Rows,
    properties: Value,
    scrub: Option<Scrub>,
    resume_after_minimize: bool,
    resume_at: Option<f64>,
    advance_on_end: bool,
    pending_next: bool,
    decoder_pending: bool,
    requested_hdr: VideoHdr,
    applied_hdr: HdrOutput,
    sdr_output: bool,
    sparse_keyframes: bool,
}
impl Movie {
    pub(super) fn park(&mut self) -> Option<Session> {
        if self.status.ready {
            let session = self.session.take()?;
            session.park().then_some(session)
        } else {
            // A held key may skip starting several movies in a row.
            self.parked.take()
        }
    }
    pub(super) fn new(sound: Sound) -> Self {
        Self {
            status: Status {
                speed: 100,
                skip: 10,
                sound,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    fn send(&self, cmd: Value) {
        if let Some(s) = &self.session {
            s.send(cmd)
        }
    }
    fn set(&self, key: &str, value: impl Into<Value>) {
        self.send(json!(["set_property", key, value.into()]))
    }
    fn pause(&mut self, paused: bool) {
        // mpv pauses itself on the last frame. Preserve the user's intent
        // separately so an explicitly paused seek to the end stays there.
        self.advance_on_end = !paused;
        self.status.paused = paused;
        if !paused {
            self.status.inspect_time = false;
        }
        if self.status.ready {
            self.set("pause", paused);
        }
    }
    pub(super) fn minimize(&mut self, minimized: bool) {
        if minimized {
            self.status.opening = None;
            self.resume_after_minimize = !self.end_drag().unwrap_or(self.status.paused);
            self.pause(true);
        } else if self.resume_after_minimize {
            self.resume_after_minimize = false;
            self.pause(false);
        }
    }
    // Above unity use linear amplitude gain before the peak limiter.
    // Adjust the existing filter during a drag to avoid rebuilding the audio chain.
    fn gain(&self) {
        if self.status.sound.volume > 100 {
            let gain = (self.status.sound.volume as f64 / 100.).to_string();
            self.send(json!(["af-command", "boost", "volume", gain, "volume"]));
        }
    }
    fn sound(&self, old: u8) {
        let sound = self.status.sound;
        self.set("volume", sound.volume.min(100));
        if sound.volume > 100 {
            if old <= 100 {
                self.send(json!([
                    "af",
                    "add",
                    crate::runtime::media::boost_filter("1")
                ]));
            }
            self.gain();
        } else if old > 100 {
            self.send(json!(["af", "remove", "@boost"]));
        }
        self.set("mute", sound.muted);
    }
    fn seek(&mut self, t: f64) {
        self.check_segment(t);
        self.status.ended = false;
        self.status.time = t.max(0.);
        self.send(json!(["seek", self.status.time, "absolute+exact"]));
    }
    // Let the decoder present a frame before starting another preview.
    // The slider itself holds the newest target, including any reversals.
    fn request_preview(&mut self, slow: bool) {
        if let Some(drag) = &mut self.scrub
            && drag.sent.is_none()
            && (drag.coarse || drag.requested != self.status.time)
        {
            // A short jump on 4K60 can still span many expensive frames.
            // Once behind, follow keyframes during a fast sweep. A small
            // movement, a stationary pointer or release refines exactly.
            let delta = (drag.requested - self.status.time).abs();
            let dense = self.properties["container-fps"]
                .as_f64()
                .unwrap_or_default()
                >= 50.
                && ["dwidth", "dheight"]
                    .iter()
                    .any(|&k| self.properties[k].as_u64().unwrap_or_default() >= 3840);
            drag.coarse = if self.sparse_keyframes {
                false
            } else if dense {
                (slow || drag.coarse) && delta >= 0.12
            } else {
                slow && delta >= 8.
            };
            drag.requested = self.status.time;
            drag.sent = Some(Instant::now());
            if drag.coarse {
                self.send(json!(["seek", self.status.time, "absolute+keyframes"]));
            } else {
                self.seek(self.status.time);
            }
        }
    }
    fn end_drag(&mut self) -> Option<bool> {
        let drag = self.scrub.take()?;
        self.status.inspect_time = false;
        if drag.coarse || drag.requested != self.status.time {
            self.seek(self.status.time);
        }
        Some(drag.was_paused)
    }
    fn finish_scrub(&mut self) {
        if let Some(paused) = self.end_drag() {
            self.pause(paused);
        }
    }
    fn scrub(&mut self, fraction: f64, finish: bool) {
        self.status.preview = None;
        self.status.time = fraction.clamp(0., 1.) * self.status.duration;
        self.check_segment(self.status.time);
        if finish {
            self.finish_scrub();
        } else if self.scrub.is_none() {
            self.status.inspect_time = true;
            self.scrub = Some(Scrub {
                was_paused: self.status.paused,
                requested: self.status.time,
                sent: Some(Instant::now()),
                coarse: false,
            });
            self.pause(true);
            self.seek(self.status.time);
        } else {
            self.request_preview(false);
        }
    }
    fn dolby_profile(&self) -> Option<u64> {
        selected_track(&self.properties["track-list"], "video").and_then(dolby_profile)
    }

    // The player resets both options at each file boundary. A fresh Movie
    // therefore always starts with automatic output, even in a warm session.
    fn apply_hdr(&mut self) -> bool {
        let mode = match self.requested_hdr {
            _ if hdr_format(&self.properties[TRANSFER]).is_none() => HdrOutput::Automatic,
            VideoHdr::Automatic => HdrOutput::Automatic,
            VideoHdr::Passthrough => HdrOutput::Passthrough,
            VideoHdr::Off if self.dolby_profile() == Some(5) => HdrOutput::Off(PROFILE_5_OFF),
            VideoHdr::Off => HdrOutput::Off(HDR_OFF),
        };
        let old = self.applied_hdr;
        if old == mode {
            return false;
        }
        self.applied_hdr = mode;
        if old == HdrOutput::Passthrough || mode == HdrOutput::Passthrough {
            self.set(
                "target-colorspace-hint-mode",
                if mode == HdrOutput::Passthrough {
                    "source"
                } else {
                    "target"
                },
            );
        }
        // Retag the decoded HDR levels for display only. Clipping highlights
        // still performs a transfer conversion and does not preserve levels.
        let filter = match (old, mode) {
            (_, HdrOutput::Off(filter)) => filter,
            (HdrOutput::Off(_), _) => "",
            _ => return false,
        };
        self.send(json!(["vf", "set", filter]));
        true
    }

    fn message(&mut self, v: Value) -> Result<(), &'static str> {
        if v["request_id"] == 543 {
            if v["error"] != "success"
                && let Some(task) = &self.capture
            {
                task.fail();
            }
            return Ok(());
        }
        if v["event"] == "playback-restart" {
            if let Some(drag) = &mut self.scrub {
                if drag.coarse
                    && let Some(actual) = v["preview-time"].as_f64()
                {
                    // A distant keyframe can repeatedly show the opening
                    // picture on a short clip. Don't use it for later drags.
                    let tolerance = (self.status.duration * 0.25).clamp(2., 10.);
                    self.sparse_keyframes |= (actual - drag.requested).abs() > tolerance;
                }
                let slow = drag
                    .sent
                    .take()
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(80));
                self.request_preview(slow);
            } else if !self.status.ready {
                if selected_track(&self.properties["track-list"], "video").is_none() {
                    return Err("No playable video track.");
                }
                // Changing the format filter re-renders the paused first frame.
                // Keep the child hidden until mpv confirms that restart.
                if self.apply_hdr() {
                    return Ok(());
                }
                self.status.ready = true;
                self.status.opening = None;
                if self.decoder_pending {
                    self.apply_decoder();
                    self.decoder_pending = false;
                }
                self.sound(100);
                self.apply_captions();
                self.set("speed", self.status.speed as f64 / 100.);
                if self.status.looping {
                    self.set("loop-file", "inf");
                }
                self.opening_feedback(true);
                self.pause(self.status.paused);
            }
            return Ok(());
        }
        let Some(name) = v["name"].as_str() else {
            return Ok(());
        };
        let data = &v["data"];
        match name {
            "chapter-list" => self.status.read_chapters(data),
            "time-pos" => {
                if self.scrub.is_none()
                    && let Some(t) = data.as_f64()
                {
                    self.status.time = t.max(0.);
                }
            }
            "pause" => {
                if self.status.ready && self.scrub.is_none() {
                    self.status.paused = data == true;
                }
            }
            "eof-reached" => {
                if self.scrub.is_none() {
                    self.status.ended = data == true;
                    self.pending_next = self.status.ended && self.advance_on_end;
                }
            }
            _ => {
                if name == "track-list" {
                    // A live sample belongs to the previously selected stream.
                    for (kind, key) in [("video", "video-bitrate"), ("audio", "audio-bitrate")] {
                        let old = selected_track(&self.properties[name], kind);
                        if old.is_some()
                            && old.map(|t| &t["id"]) != selected_track(data, kind).map(|t| &t["id"])
                        {
                            self.properties[key] = Value::Null;
                        }
                    }
                }
                self.properties[name] = data.clone();
                if self.status.ready
                    && ((name == TRANSFER && data.is_string())
                        || (name == "track-list"
                            && selected_track(data, "video").is_some()
                            && self.properties[TRANSFER].is_string()))
                {
                    self.apply_hdr();
                }
                if name == "audio-params" && self.status.ready && !data.is_null() {
                    self.gain();
                }
                if name == "duration" {
                    self.status.duration = data.as_f64().unwrap_or_default().max(0.);
                    self.opening_feedback(false);
                }
                if name == "track-list" {
                    self.status.tracks = data
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|t| {
                            let subtitles = match t["type"].as_str()? {
                                "audio" => false,
                                "sub" => true,
                                _ => return None,
                            };
                            let id = t["id"].as_u64()?;
                            let label = ["lang", "title", "codec"]
                                .iter()
                                .filter_map(|k| t[*k].as_str())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            let name = format!(
                                "{id}   {}",
                                label
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .take(62)
                                    .collect::<String>()
                            );
                            Some(Track {
                                subtitles,
                                id,
                                name,
                                selected: t["selected"] == true,
                            })
                        })
                        .collect();
                }
                self.metadata();
            }
        }
        Ok(())
    }
    // A seek, a loop or an HDR filter change can all restart playback.
    // Announce the source only at the first visible frame of each movie.
    fn opening_feedback(&mut self, first_frame: bool) {
        let resumed = if self.status.ready
            && self.status.duration > 0.
            && let Some(time) = self.resume_at.take()
            && time < self.status.duration - 3.
        {
            self.seek(time);
            true
        } else {
            false
        };
        const RESUMED: &str = "Resumed   ·   0 to restart";
        if first_frame && hdr_format(&self.properties[TRANSFER]).is_some() {
            let mut text = match self.applied_hdr {
                HdrOutput::Off(_) => "HDR video · Tone mapping off",
                HdrOutput::Automatic => "HDR video · Adjusted for your display",
                HdrOutput::Passthrough => "HDR video · Passthrough requested",
            }
            .to_owned();
            if resumed {
                text.push('\n');
                text.push_str(RESUMED);
            }
            self.send(json!(["show-text", text, 1500]));
        } else if resumed {
            self.feedback(RESUMED);
        }
    }
    fn metadata(&mut self) {
        let p = &self.properties;
        let mut rows = vec![];
        if let Some(rev) = self.revision {
            rows.push(("File size", format!("{:.2} MB", rev.bytes as f64 / 1e6)));
        }
        if let Some((w, h)) = self.display_dimensions() {
            rows.push(("Dimensions", format!("{w} × {h}")));
        }
        if let Some(format) = hdr_format(&p[TRANSFER]) {
            let source = self.dolby_profile().map_or_else(
                || format.to_owned(),
                |profile| format!("Dolby Vision (profile {profile})"),
            );
            rows.push(("HDR source", source));
        }
        if let Some(fps) = p["container-fps"].as_f64() {
            rows.push(("Frame rate", format!("{fps:.2} fps")));
        }
        for (label, key) in [
            ("Video", "video-format"),
            ("Decoder", "hwdec-current"),
            ("Audio", "audio-codec-name"),
        ] {
            if let Some(text) = p[key].as_str() {
                rows.push((
                    label,
                    if text == "no" {
                        "Software".into()
                    } else {
                        text.to_uppercase()
                    },
                ));
            }
        }
        for (kind, key, label) in [
            ("video", "video-bitrate", "Video bitrate"),
            ("audio", "audio-bitrate", "Audio bitrate"),
        ] {
            if let Some(track) = selected_track(&p["track-list"], kind) {
                let rate = bitrate(&track["demux-bitrate"]).or_else(|| bitrate(&p[key]));
                rows.push((label, rate_label(rate)));
            }
        }
        if let Some(rate) = p["audio-params"]["samplerate"].as_u64() {
            rows.push((
                "Sound",
                format!(
                    "{} · {rate} Hz",
                    p["audio-params"]["channels"].as_str().unwrap_or("")
                ),
            ));
        }
        for track in &self.status.tracks {
            rows.push((
                if track.subtitles {
                    "Subtitles"
                } else {
                    "Audio track"
                },
                if track.selected {
                    format!("✓  {}", track.name)
                } else {
                    track.name.clone()
                },
            ));
        }
        self.rows = rows;
    }
    fn feedback(&self, text: &str) {
        self.send(json!(["show-text", text, 900]));
    }
    fn volume(&mut self, value: u8) {
        let old = self.status.sound.volume;
        self.status.sound.volume = value.min(200);
        self.status.sound.muted = value == 0;
        self.sound(old);
    }
    fn control(&mut self, action: Transport) {
        use Transport::*;
        match action {
            Chapter(index) => self.chapter(index),
            NextChapter(forward) => {
                if let Some(index) = self.status.near_chapter(forward) {
                    self.chapter(index)
                }
            }
            Segment => self.segment(),
            ClearSegment => self.clear_segment(),
            Delay { subtitle, ms } => self.delay(subtitle, ms),
            CaptionSize(size) => {
                self.status.caption_prefs.size = size.clamp(50, 200);
                self.apply_captions();
            }
            Style(style) => {
                self.status.caption_prefs.style = style;
                self.apply_captions();
            }
            Software(_) | ToggleDecoder => {
                let software = if let Software(value) = action {
                    value
                } else {
                    !self.status.software
                };
                self.status.software = software;
                if self.status.ready {
                    self.apply_decoder();
                } else {
                    self.decoder_pending = true;
                }
            }
            Toggle => {
                if self.status.ended {
                    self.seek(0.);
                    self.pause(false);
                } else {
                    self.pause(!self.status.paused);
                }
            }
            Skip(seconds) => {
                if self.status.duration > 0. {
                    self.seek((self.status.time + seconds as f64).clamp(0., self.status.duration));
                } else {
                    self.send(json!(["seek", seconds, "relative+exact"]));
                }
            }
            Jump(percent) => self.seek(self.status.duration * percent as f64 / 100.),
            Volume(delta) => self.volume(
                i16::from(self.status.sound.volume)
                    .saturating_add(delta)
                    .clamp(0, 200) as u8,
            ),
            SetVolume(value) => self.volume(value),
            Mute => {
                let s = &mut self.status.sound;
                s.muted = !s.muted;
                if !s.muted && s.volume == 0 {
                    s.volume = 50;
                }
                self.sound(self.status.sound.volume);
            }
            Rate(percent) => {
                self.status.speed = percent.clamp(25, 400);
                self.set("speed", self.status.speed as f64 / 100.);
            }
            Loop => {
                self.status.looping = !self.status.looping;
                self.set("loop-file", if self.status.looping { "inf" } else { "no" });
            }
            Track(sub, id) => {
                let key = if sub { "sid" } else { "aid" };
                if id == 0 {
                    self.set(key, "no");
                } else {
                    self.set(key, id);
                }
            }
            Cycle(sub) => self.send(json!([
                "osd-msg",
                "cycle",
                if sub { "sub" } else { "audio" }
            ])),
            Frame(back) => {
                self.status.inspect_time = true;
                self.pause(true);
                self.send(json!([if back {
                    "frame-back-step"
                } else {
                    "frame-step"
                }]));
            }
        }
        match action {
            Volume(_) | Mute if self.status.audio() => {
                let sound = self.status.sound;
                if sound.muted {
                    self.feedback("Muted");
                } else {
                    self.feedback(&format!("Volume  {}%", sound.volume));
                }
            }
            Loop => self.feedback(if self.status.looping {
                "Loop on"
            } else {
                "Loop off"
            }),
            Rate(_) => self.feedback(&format!("Speed  {}×", self.status.speed as f32 / 100.)),
            Toggle => self.feedback(if self.status.paused {
                "Paused"
            } else {
                "Playing"
            }),
            _ => {}
        }
    }
}
impl Viewer {
    pub fn load_playback(&mut self, playback: Playback) {
        self.sound = playback.into();
        self.autoplay = playback.autoplay;
        self.video_rate = playback.rate;
        self.caption_prefs = playback.captions;
        self.software_video = playback.software;
        self.allow_hdr_preview = playback.hdr == VideoHdr::Off;
        self.configure_time(playback.skip, playback.precise);
        self.positions = playback.remember.then(Positions::load);
    }
    pub(crate) fn apply_playback(&mut self, old: Playback, new: Playback) {
        if old.remember != new.remember {
            self.remember_positions(new.remember)
        }
        self.configure_time(new.skip, new.precise);
        if old.volume != new.volume {
            self.sound.volume = new.volume
        }
        if old.muted != new.muted {
            self.sound.muted = new.muted
        }
        self.autoplay = new.autoplay;
        self.video_rate = new.rate;
        self.software_video = new.software;
        let allow_hdr = new.hdr == VideoHdr::Off;
        if self.allow_hdr_preview != allow_hdr {
            // Cancel in-flight decodes too. A frame prepared for Off must
            // never be shown before mapped or passthrough playback.
            self.allow_hdr_preview = allow_hdr;
            self.video_openings = None;
            if let Some(movie) = &mut self.movie {
                movie.status.opening = None;
            }
            if self.video().is_some_and(|s| !s.ready) {
                self.prepare_video_opening();
            } else {
                self.prepare_video_neighbors();
            }
        }
        self.caption_prefs = new.captions;
        if let Some(m) = &mut self.movie {
            if old.volume != new.volume || old.muted != new.muted {
                let previous = m.status.sound.volume;
                m.status.sound = self.sound;
                m.sound(previous);
            }
            if old.rate != new.rate {
                m.control(Transport::Rate(new.rate))
            }
            if old.software != new.software {
                m.control(Transport::Software(new.software))
            }
            if old.captions != new.captions {
                m.status.caption_prefs = new.captions;
                m.apply_captions();
            }
            if old.after != new.after && m.status.looping {
                m.control(Transport::Loop)
            }
        }
    }
    pub fn configure_time(&mut self, skip: u16, precise: bool) {
        self.video_skip = skip.clamp(1, 999);
        self.video_precise = precise;
        if let Some(m) = &mut self.movie {
            m.status.skip = self.video_skip;
            m.status.precise = precise;
        }
    }
    pub fn remember_positions(&mut self, enabled: bool) {
        self.positions = enabled.then(Positions::default);
        if !enabled {
            let cleared = Positions::clear();
            if let Some(movie) = &mut self.movie {
                movie.resume_at = None;
                movie.feedback(if cleared {
                    "Saved positions cleared"
                } else {
                    "Could not clear saved positions"
                });
            }
        }
    }
    pub(super) fn remember_video(&mut self) {
        if !self.playing
            && let Some(positions) = &mut self.positions
            && let Some(movie) = &self.movie
            && movie.status.ready
            && movie.status.duration > 0.
            && let Some(key) = movie.revision.and_then(|rev| rev.position_key())
        {
            let time = if movie.status.ended {
                0.
            } else {
                movie.status.time
            };
            positions.update(key, time, movie.status.duration);
        }
    }
    pub fn save_playback(&self, playback: &mut Playback) {
        playback.volume = self.sound.volume.min(100);
        playback.muted = self.sound.muted;
        playback.rate = self.video_rate;
        playback.captions = self.caption_prefs;
        playback.software = self.software_video;
    }
    pub fn close_video(&mut self) {
        self.remember_video();
        self.movie = None;
        self.video_openings = None;
        if let Some(positions) = &self.positions {
            positions.save();
        }
    }
    pub fn video(&self) -> Option<&Status> {
        self.movie.as_ref().map(|m| &m.status)
    }
    /// Consume a natural end only once. Manual navigation and slides keep
    /// the full gallery order, including still photos.
    pub fn follow_video(&mut self, mode: AfterVideo) -> bool {
        let Some(movie) = &mut self.movie else {
            return false;
        };
        if self.gallery.is_scanning()
            || movie.capture.is_some()
            || !std::mem::take(&mut movie.pending_next)
            || mode == AfterVideo::Stop
            || self.playing
            || self.minimized
            || self.error.is_some()
            || !self.taps.is_empty()
            || !movie.status.ready
            || !movie.status.ended
            || movie.status.segment_end.is_some()
            || movie.status.looping
            || movie.scrub.is_some()
        {
            return false;
        }
        let Some(index) = self.gallery.index() else {
            return false;
        };
        // Respect the user's sort order. Repeat a single video without
        // reopening it (or traversing all the photos between movies).
        let end = if mode == AfterVideo::RepeatFolder {
            index
        } else {
            0
        };
        let delta = (index + 1..self.gallery.len())
            .chain(0..end)
            .map(|next| next as isize - index as isize)
            .find(|&d| {
                self.gallery
                    .neighbor(d)
                    .is_some_and(crate::runtime::video::supported)
            });
        if let Some(d) = delta {
            // Play on open controls manual browsing. Following an explicit
            // play-next preference continues the current playback session.
            let advanced = self.advance(d, Instant::now());
            if advanced && let Some(next) = &mut self.movie {
                next.pause(false);
            }
            return advanced;
        }
        if mode == AfterVideo::RepeatFolder {
            movie.seek(0.);
            movie.pause(false);
        }
        false
    }
    pub fn parked_video(&self) -> bool {
        self.movie.as_ref().is_some_and(|m| m.parked.is_some())
    }
    fn prepare_openings(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || !Openings::available() {
            self.video_openings = None;
            return;
        }
        if self.video_openings.is_none() {
            self.video_openings = Openings::start(self.window, self.allow_hdr_preview);
        }
        if let Some(openings) = &mut self.video_openings {
            // Cold startup overlaps swap-chain creation. Presentation still
            // requires a confirmed SDR output. Skip work on known HDR outputs.
            let map_hdr = self
                .movie
                .as_ref()
                .is_none_or(|m| !m.status.ready || m.sdr_output);
            openings.prepare(paths, map_hdr);
        }
    }
    pub(super) fn prepare_video_opening(&mut self) {
        if !self.minimized
            && self.movie.as_ref().is_some_and(|m| m.parked.is_none())
            && self.video_openings.is_none()
            && let Some(path) = self.gallery.current()
        {
            self.prepare_openings(vec![path.to_owned()]);
        }
    }
    pub(super) fn prepare_video_neighbors(&mut self) {
        if self.window == 0
            || self.minimized
            || self.gallery.is_scanning()
            || self.loading
            || !self.taps.is_empty()
            || self.video().is_some_and(|s| !s.ready)
        {
            return;
        }
        if self.error.is_some()
            || self
                .photo
                .as_ref()
                .is_some_and(|(_, p)| p.image.bgra_len() > 64 << 20)
        {
            self.video_openings = None;
            return;
        }
        if self.movie.is_none() && !self.can_interact() {
            return;
        }
        let paths = [self.direction, -self.direction]
            .into_iter()
            .filter_map(|d| self.gallery.neighbor(d))
            .filter(|p| crate::runtime::video::supported(p))
            .map(Path::to_owned)
            .collect();
        self.prepare_openings(paths);
    }
    pub(crate) fn video_preview_output(&mut self, sdr: bool) {
        if let Some(m) = &mut self.movie {
            if m.sdr_output && !sdr && !self.allow_hdr_preview && m.status.opening.is_some() {
                // Revalidate on a monitor change. Only ordinary SDR pictures
                // are usable when the new output has no confirmed SDR target.
                m.status.opening = self
                    .video_openings
                    .as_ref()
                    .and_then(|cache| cache.visible(self.gallery.current()?, m.revision?, false));
            }
            m.sdr_output = sdr;
        }
    }

    pub(crate) fn video_hdr(&mut self, preference: VideoHdr, hdr_output: bool) {
        if let Some(movie) = &mut self.movie {
            movie.requested_hdr = match preference {
                VideoHdr::Passthrough if !hdr_output => VideoHdr::Automatic,
                mode => mode,
            };
            if movie.status.ready {
                movie.apply_hdr();
            }
        }
    }

    pub fn video_progress(&mut self) -> bool {
        if let Some(m) = &mut self.movie
            && !m.status.ready
        {
            m.status.show_progress = true;
            return m.status.opening.is_none();
        }
        false
    }
    pub fn start_video(&mut self, surface: usize) {
        if let Some(m) = &mut self.movie
            && m.session.is_none()
            && let Some(path) = self.gallery.current()
        {
            if let Some(mut session) = m.parked.take()
                && session.replace(
                    path,
                    self.video_openings
                        .as_ref()
                        .and_then(|c| c.hdr_revision(path)),
                )
            {
                m.session = Some(session);
                return;
            }
            match Session::start(self.window, surface, path.to_owned(), self.software_video) {
                Ok(s) => {
                    m.session = Some(s);
                    self.prepare_video_opening();
                }
                Err(_) => self.fail_video("Cannot start video worker."),
            }
        }
    }
    pub fn fail_video(&mut self, message: &str) {
        if let Some(m) = &mut self.movie {
            m.session = None;
            m.parked = None;
            self.video_openings = None;
            m.status.opening = None;
            m.status.ready = false;
        }
        self.error = Some(message.into());
    }
    pub fn video_events(&mut self) -> bool {
        let Some(m) = &mut self.movie else {
            return false;
        };
        let ready = m.status.ready;
        let mut changed = false;
        while let Some(event) = m.session.as_ref().and_then(Session::next) {
            // Opening produces a burst of metadata before the first frame.
            // Repainting the empty canvas can block that frame on a present.
            changed = ready;
            let result = match event {
                Event::Opened { rev, hdr_off } => {
                    m.revision = Some(rev);
                    if hdr_off {
                        m.applied_hdr = HdrOutput::Off(HDR_OFF);
                    }
                    if !self.playing
                        && let Some(positions) = &self.positions
                    {
                        m.resume_at = rev.position_key().and_then(|id| positions.get(id));
                    }
                    Ok(())
                }
                Event::Message(v) => m.message(v),
                Event::Error(msg) => Err(msg),
            };
            if let Err(msg) = result {
                self.fail_video(msg);
                return true;
            }
        }
        if !ready && m.status.ready {
            changed = true;
            self.prepare_video_neighbors();
        } else if !m.status.ready
            && m.status.opening.is_none()
            && m.resume_at.is_none()
            && let (Some(cache), Some(rev), Some(path)) =
                (&self.video_openings, m.revision, self.gallery.current())
            && let Some(frame) = cache.visible(path, rev, m.sdr_output)
        {
            m.status.opening = Some(frame);
            changed = true;
        }
        changed
    }
    pub fn capture_frame(&mut self, save: bool) {
        if let Some(m) = &mut self.movie
            && m.status.ready
        {
            if m.capture.is_some() {
                m.feedback("Frame capture in progress");
            } else if let Ok((job, cmd)) = Capture::start(self.window, save) {
                m.capture = Some(job);
                m.capture_time = m.status.time;
                m.send(cmd);
            } else {
                m.feedback("Could not capture frame");
            }
        }
    }
    pub fn take_capture(&mut self) -> Option<Output> {
        let m = self.movie.as_mut()?;
        let output = m.capture.as_ref()?.poll()?;
        if !matches!(output, Output::Save(_)) {
            m.capture = None;
        }
        Some(output)
    }
    pub fn capture_source(&self) -> Option<(PathBuf, f64)> {
        Some((
            self.gallery.current()?.to_owned(),
            self.movie.as_ref()?.capture_time,
        ))
    }
    pub fn save_capture(&mut self, path: Option<PathBuf>, png: Vec<u8>) {
        if let Some(m) = &mut self.movie {
            let Some(path) = path else {
                m.capture = None;
                return;
            };
            m.capture = Capture::save(self.window, path, png).ok();
            if m.capture.is_none() {
                m.feedback("Could not save frame");
            }
        }
    }
    pub fn video_feedback(&self, message: &str) {
        if let Some(m) = &self.movie {
            m.feedback(message);
        }
    }
    pub fn subtitles(&self, path: &Path) {
        if let Some(m) = &self.movie {
            m.send(json!(["sub-add", path.to_string_lossy(), "select"]));
        }
    }
    pub fn transport(&mut self, cmd: Transport) {
        if let Some(m) = &mut self.movie
            && self.error.is_none()
        {
            m.control(cmd);
            self.sound = m.status.sound;
            self.video_rate = m.status.speed;
            self.software_video = m.status.software;
            self.caption_prefs = m.status.caption_prefs;
        }
    }
    pub fn preview_seek(&mut self, fraction: Option<f64>) -> bool {
        self.movie
            .as_mut()
            .is_some_and(|m| std::mem::replace(&mut m.status.preview, fraction) != fraction)
    }
    pub fn slider(&mut self, id: Button, fraction: f64, finish: bool) {
        if id == Button::Seek
            && let Some(m) = &mut self.movie
        {
            m.scrub(fraction, finish);
        }
    }
    pub fn finish_scrub(&mut self) {
        if let Some(m) = &mut self.movie {
            m.finish_scrub();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Transport::*;
    fn movie_gallery() -> Viewer {
        let mut v = Viewer::new(std::ptr::null_mut(), false);
        v.gallery.open("3.mp4".into());
        v.gallery
            .set_custom_order(vec!["3.mp4".into(), "2.jpg".into(), "1.mkv".into()]);
        v.begin(None);
        v
    }

    #[test]
    fn opening_picture_is_temporary_and_never_enables_playback() {
        let mut v = movie_gallery();
        assert!(!v.video().unwrap().show_progress);
        assert!(v.video_progress());
        let frame = Arc::new(ultrapxl_image::Frame::from_rgb(1, 1, vec![0, 1, 2]).unwrap());
        v.movie.as_mut().unwrap().status.opening = Some(frame.clone());
        assert!(!v.video_progress());
        assert!(!v.video().unwrap().ready && v.displayed().is_none());
        v.navigate(2);
        assert!(v.video().unwrap().opening.is_none());
        assert!(!v.video().unwrap().show_progress);
        let m = v.movie.as_mut().unwrap();
        m.status.opening = Some(frame.clone());
        m.message(json!({"name":"track-list","data":[{"type":"video","selected":true}]}))
            .unwrap();
        m.message(json!({"event":"playback-restart"})).unwrap();
        assert!(m.status.ready && m.status.opening.is_none());
        v.navigate(-2);
        v.movie.as_mut().unwrap().status.opening = Some(frame);
        v.fail_video("Broken movie");
        assert!(v.video().unwrap().opening.is_none());
    }
    #[test]
    fn hdr_opening_waits_for_the_filtered_frame_and_live_modes_follow_the_display() {
        for transfer in ["pq", "hlg", "bt.1886", "srgb"] {
            let mut viewer = movie_gallery();
            viewer.video_hdr(VideoHdr::Off, false);
            let (session, commands) = Session::record_commands();
            let m = viewer.movie.as_mut().unwrap();
            m.session = Some(session);
            m.message(json!({"name":"track-list","data":[{"type":"video","selected":true}]}))
                .unwrap();
            m.message(json!({"name":TRANSFER,"data":transfer})).unwrap();
            let restart = json!({"event":"playback-restart"});
            m.message(restart.clone()).unwrap();
            let hdr = matches!(transfer, "pq" | "hlg");
            if hdr {
                assert!(!m.status.ready);
                let filter = commands.try_recv().unwrap();
                assert_eq!(
                    filter,
                    json!([
                        "vf",
                        "set",
                        "format=dolbyvision=no:hdr10plus=no,format=gamma=bt.1886:primaries=bt.709"
                    ])
                );
                m.message(restart).unwrap();
            }
            assert!(m.status.ready);
            let opened: Vec<_> = commands.try_iter().collect();
            assert!(!opened.iter().any(|c| c[0] == "vf"));
            let messages: Vec<_> = opened.into_iter().filter(|c| c[0] == "show-text").collect();
            if hdr {
                let format = transfer.to_uppercase();
                assert_eq!(
                    messages,
                    [json!(["show-text", "HDR video · Tone mapping off", 1500])]
                );
                assert!(m.rows.contains(&("HDR source", format)));
            } else {
                assert!(messages.is_empty());
            }
            m.message(json!({"event":"playback-restart"})).unwrap();
            assert!(commands.try_recv().is_err());
            viewer.video_hdr(VideoHdr::Passthrough, false);
            if hdr {
                assert_eq!(commands.try_recv().unwrap(), json!(["vf", "set", ""]));
            }
            assert!(commands.try_recv().is_err());
            for (active, hint) in [(true, "source"), (false, "target")] {
                viewer.video_hdr(VideoHdr::Passthrough, active);
                viewer.video_hdr(VideoHdr::Passthrough, active);
                if hdr {
                    assert_eq!(
                        commands.try_recv().unwrap(),
                        json!(["set_property", "target-colorspace-hint-mode", hint])
                    );
                }
                assert!(commands.try_recv().is_err());
            }
        }
    }

    #[test]
    fn opening_metadata_waits_for_a_visible_change_before_repainting() {
        let mut viewer = movie_gallery();
        let (session, events) = Session::with_events();
        viewer.movie.as_mut().unwrap().session = Some(session);
        let send = |v| events.send((0, Event::Message(v))).unwrap();
        send(json!({"name":"track-list","data":[{"type":"video","selected":true}]}));
        send(json!({"name":TRANSFER,"data":"pq"}));
        assert!(!viewer.video_events());
        send(json!({"event":"playback-restart"}));
        assert!(viewer.video_events());
        assert!(viewer.video().unwrap().ready);
        send(json!({"name":"time-pos","data":0.25}));
        assert!(viewer.video_events());
        assert!(!viewer.video_events());
    }

    #[test]
    fn profile_five_keeps_its_color_matrix_in_off_mode() {
        let (session, commands) = Session::record_commands();
        let mut movie = Movie {
            session: Some(session),
            requested_hdr: VideoHdr::Off,
            ..Default::default()
        };
        let track = |profile| {
            json!({"name":"track-list","data":[
                {"type":"video","selected":false,"dolby-vision-profile":8},
                {"type":"video","selected":true,"dolby-vision-profile":profile}
            ]})
        };
        let restart = json!({"event":"playback-restart"});
        movie.message(track(5)).unwrap();
        movie.message(json!({"name":TRANSFER,"data":"pq"})).unwrap();
        movie.message(restart.clone()).unwrap();
        assert!(!movie.status.ready);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["vf", "set", "format=gamma=bt.1886:primaries=bt.709"])
        );
        movie.message(restart).unwrap();
        assert!(movie.status.ready);
        assert!(
            movie
                .rows
                .contains(&("HDR source", "Dolby Vision (profile 5)".into()))
        );
        assert!(!commands.try_iter().any(|cmd| cmd[0] == "vf"));
        movie.message(track(8)).unwrap();
        assert_eq!(commands.try_recv().unwrap(), json!(["vf", "set", HDR_OFF]));
        movie.message(track(5)).unwrap();
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["vf", "set", PROFILE_5_OFF])
        );
        movie.requested_hdr = VideoHdr::Automatic;
        assert!(movie.apply_hdr());
        assert_eq!(commands.try_recv().unwrap(), json!(["vf", "set", ""]));
    }

    #[test]
    fn cached_hdr_off_opens_on_the_first_render_and_rechecks_the_source() {
        for (transfer, expected) in [("pq", true), ("hlg", true), ("bt.1886", false)] {
            let (session, commands) = Session::record_commands();
            let mut movie = Movie {
                session: Some(session),
                requested_hdr: VideoHdr::Off,
                applied_hdr: HdrOutput::Off(HDR_OFF),
                ..Default::default()
            };
            movie
                .message(json!({"name":"track-list","data":[{"type":"video","selected":true}]}))
                .unwrap();
            movie
                .message(json!({"name":TRANSFER,"data":transfer}))
                .unwrap();
            movie.message(json!({"event":"playback-restart"})).unwrap();
            assert_eq!(movie.status.ready, expected);
            if expected {
                assert!(!commands.try_iter().any(|cmd| cmd[0] == "vf"));
            } else {
                assert_eq!(commands.try_recv().unwrap(), json!(["vf", "set", ""]));
                movie.message(json!({"event":"playback-restart"})).unwrap();
                assert!(movie.status.ready);
            }
        }
    }

    #[test]
    fn hdr_resume_has_one_message_and_changing_processing_clears_the_opening() {
        let mut v = movie_gallery();
        let off = Playback {
            hdr: VideoHdr::Off,
            ..Playback::default()
        };
        v.load_playback(off);
        assert!(v.allow_hdr_preview);
        v.movie.as_mut().unwrap().status.opening = Some(Arc::new(
            ultrapxl_image::Frame::from_rgb(1, 1, vec![0, 1, 2]).unwrap(),
        ));
        v.apply_playback(off, Playback::default());
        assert!(!v.allow_hdr_preview);
        let m = v.movie.as_mut().unwrap();
        assert!(m.status.opening.is_none());
        let (session, commands) = Session::record_commands();
        m.session = Some(session);
        m.resume_at = Some(4.);
        m.message(json!({"name":"duration","data":30})).unwrap();
        m.message(json!({"name":"track-list","data":[{
            "type":"video","selected":true,"dolby-vision-profile":8
        }]}))
        .unwrap();
        m.message(json!({"name":TRANSFER,"data":"pq"})).unwrap();
        assert!(
            m.rows
                .contains(&("HDR source", "Dolby Vision (profile 8)".into()))
        );
        m.message(json!({"event":"playback-restart"})).unwrap();
        m.message(json!({"name":"duration","data":30})).unwrap();
        m.message(json!({"event":"playback-restart"})).unwrap();
        let feedback: Vec<_> = commands
            .try_iter()
            .filter(|c| c[0] == "show-text")
            .collect();
        assert_eq!(
            feedback,
            [json!([
                "show-text",
                "HDR video · Adjusted for your display\nResumed   ·   0 to restart",
                1500
            ])]
        );
    }

    #[test]
    fn skip_and_time_settings_follow_selection_and_boost_is_session_only() {
        let mut v = movie_gallery();
        v.configure_time(47, true);
        v.transport(SetVolume(255));
        v.navigate(2);
        let s = v.video().unwrap();
        assert_eq!((s.skip, s.precise, s.sound.volume), (47, true, 200));
        let mut prefs = Playback::default();
        v.save_playback(&mut prefs);
        assert_eq!(prefs.volume, 100);
        v.transport(Volume(-200));
        assert!(v.video().unwrap().sound.muted);
    }
    #[test]
    fn gain_adjustment_reuses_one_limiter_and_restores_normal_volume() {
        let (session, commands) = Session::record_commands();
        let mut m = Movie {
            session: Some(session),
            ..Movie::default()
        };
        for value in [100, 101, 167, 200, 99] {
            m.control(SetVolume(value));
        }
        let all: Vec<_> = commands.try_iter().collect();
        let filters: Vec<_> = all.iter().filter(|v| v[0] == "af").collect();
        assert_eq!(filters.len(), 2);
        assert_eq!(filters[0][1], "add");
        assert!(filters[0][2].as_str().unwrap().contains("alimiter"));
        assert_eq!(filters[1][1], "remove");
        assert!(all.contains(&json!(["af-command", "boost", "volume", "2", "volume"])));
        assert!(
            !all.iter()
                .any(|v| v[1] == "volume" && v[2].as_u64().is_some_and(|n| n > 100))
        );
    }

    fn reach_end(v: &mut Viewer) {
        let m = v.movie.as_mut().unwrap();
        m.status.ready = true;
        m.pause(false);
        m.message(json!({"name":"pause","data":true})).unwrap();
        m.message(json!({"name":"eof-reached","data":true}))
            .unwrap();
    }

    #[test]
    fn autoplay_applies_to_manual_opens_and_preserves_explicit_next_video() {
        let mut v = movie_gallery();
        let old = Playback::default();
        let new = Playback {
            autoplay: false,
            skip: 23,
            rate: 125,
            ..old
        };
        v.apply_playback(old, new);
        assert!(!v.video().unwrap().paused);
        v.navigate(2);
        let status = v.video().unwrap();
        assert!(status.paused);
        assert_eq!((status.speed, status.skip), (125, 23));
        reach_end(&mut v);
        assert!(v.follow_video(AfterVideo::RepeatFolder));
        assert!(!v.video().unwrap().paused);
    }

    #[test]
    fn next_video_respects_order_stop_repeat_and_manual_photo_browsing() {
        let mut v = movie_gallery();
        reach_end(&mut v);
        assert!(!v.follow_video(AfterVideo::Stop));
        assert!(!v.follow_video(AfterVideo::Next));
        reach_end(&mut v);
        assert!(v.follow_video(AfterVideo::Next));
        assert_eq!(v.gallery.index(), Some(2));
        reach_end(&mut v);
        assert!(!v.follow_video(AfterVideo::Next));
        reach_end(&mut v);
        assert!(v.follow_video(AfterVideo::RepeatFolder));
        assert_eq!(v.gallery.index(), Some(0));
        v.navigate(1);
        assert_eq!(v.gallery.index(), Some(1));
        assert!(v.video().is_none());
    }

    #[test]
    fn repeating_the_only_video_restarts_in_place_once() {
        let mut v = movie_gallery();
        v.gallery
            .refresh(vec!["3.mp4".into(), "2.jpg".into()], None);
        reach_end(&mut v);
        let movie = v.movie.as_mut().unwrap();
        movie.status.time = 9.;
        let generation = v.gallery.generation();
        assert!(!v.follow_video(AfterVideo::RepeatFolder));
        assert_eq!(v.gallery.generation(), generation);
        let s = v.video().unwrap();
        assert_eq!(s.time, 0.);
        assert!(!s.paused && !s.ended);
        assert!(!v.follow_video(AfterVideo::RepeatFolder));
    }

    #[test]
    fn slides_looping_and_paused_seeks_do_not_auto_advance() {
        let mut v = movie_gallery();
        reach_end(&mut v);
        v.playing = true;
        assert!(!v.follow_video(AfterVideo::Next));
        v.playing = false;
        assert!(!v.follow_video(AfterVideo::Next));
        reach_end(&mut v);
        v.transport(Loop);
        assert!(!v.follow_video(AfterVideo::RepeatFolder));
        v.transport(Loop);
        let m = v.movie.as_mut().unwrap();
        m.pause(true);
        m.message(json!({"name":"eof-reached","data":true}))
            .unwrap();
        assert!(!v.follow_video(AfterVideo::Next));
        assert_eq!(v.gallery.index(), Some(0));
    }

    #[test]
    fn speed_and_sound_follow_video_and_resume_is_applied_once() {
        let mut v = movie_gallery();
        v.transport(Volume(-25));
        v.transport(Rate(125));
        v.navigate(2);
        let mut playback = Playback::default();
        v.save_playback(&mut playback);
        assert_eq!(
            (playback.rate, playback.muted, playback.volume),
            (125, false, 55)
        );
        let m = v.movie.as_mut().unwrap();
        assert_eq!((m.status.speed, m.status.sound.volume), (125, 55));
        m.resume_at = Some(9.);
        m.message(json!({"name":"duration","data":60})).unwrap();
        m.message(json!({"name":"track-list","data":[{"type":"video","selected":true}]}))
            .unwrap();
        m.message(json!({"event":"playback-restart"})).unwrap();
        assert_eq!(m.status.time, 9.);
        m.control(Jump(0));
        m.message(json!({"event":"playback-restart"})).unwrap();
        assert_eq!(m.status.time, 0.);
    }

    #[test]
    fn skips_and_jumps_update_the_timeline_without_a_second_progress_bar() {
        let (session, rx) = Session::record_commands();
        let mut movie = Movie {
            session: Some(session),
            ..Default::default()
        };
        movie.status.duration = 120.;
        movie.control(Jump(50));
        assert_eq!(movie.status.time, 60.);
        movie.control(Skip(-5));
        assert_eq!(movie.status.time, 55.);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [
                json!(["seek", 60., "absolute+exact"]),
                json!(["seek", 55., "absolute+exact"])
            ]
        );
    }

    #[test]
    fn distant_keyframes_fall_back_to_exact_during_the_drag() {
        let (session, rx) = Session::record_commands();
        let mut m = Movie {
            session: Some(session),
            properties: json!({"container-fps":60,"dheight":3840}),
            ..Default::default()
        };
        m.status.duration = 8.;
        m.status.paused = true;
        m.scrub(0.125, false);
        m.scrub(0.5, false);
        m.scrub.as_mut().unwrap().sent = Some(Instant::now() - Duration::from_millis(100));
        m.message(json!({"event":"playback-restart"})).unwrap();
        m.scrub(0.75, false);
        m.message(json!({"event":"playback-restart","preview-time":0.}))
            .unwrap();
        assert!(m.sparse_keyframes);
        assert_eq!(
            rx.try_iter().last(),
            Some(json!(["seek", 6., "absolute+exact"]))
        );
    }
    #[test]
    fn short_dense_video_uses_keyframes_only_while_fast_motion_continues() {
        let (session, rx) = Session::record_commands();
        let mut m = Movie {
            session: Some(session),
            properties: json!({"container-fps":60,"dwidth":3840}),
            ..Movie::default()
        };
        m.status.duration = 8.;
        m.status.paused = true;
        m.scrub(0.125, false);
        m.scrub(0.25, false);
        m.scrub.as_mut().unwrap().sent = Some(Instant::now() - Duration::from_millis(100));
        m.message(json!({"event":"playback-restart"})).unwrap();
        m.scrub(0.125, false);
        m.message(json!({"event":"playback-restart"})).unwrap();
        m.message(json!({"event":"playback-restart"})).unwrap();
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                json!(["seek", 1., "absolute+exact"]),
                json!(["seek", 2., "absolute+keyframes"]),
                json!(["seek", 1., "absolute+keyframes"]),
                json!(["seek", 1., "absolute+exact"])
            ]
        );
    }
    #[test]
    fn slow_large_jump_refines_before_release_or_on_release() {
        for release in [false, true] {
            let (session, commands) = Session::record_commands();
            let mut m = Movie {
                session: Some(session),
                ..Movie::default()
            };
            m.status.duration = 600.;
            m.status.paused = true;
            m.scrub(0.1, false);
            assert_eq!(
                commands.try_recv().unwrap(),
                json!(["seek", 60., "absolute+exact"])
            );
            m.scrub(0.5, false);
            m.scrub.as_mut().unwrap().sent = Some(Instant::now() - Duration::from_millis(150));
            m.message(json!({"event":"playback-restart"})).unwrap();
            assert_eq!(
                commands.try_recv().unwrap(),
                json!(["seek", 300., "absolute+keyframes"])
            );
            if release {
                m.finish_scrub();
            } else {
                m.message(json!({"event":"playback-restart"})).unwrap();
            }
            assert_eq!(
                commands.try_recv().unwrap(),
                json!(["seek", 300., "absolute+exact"])
            );
            assert!(m.status.paused);
        }
    }
    #[test]
    fn live_scrub_seeks_between_keyframes_and_coalesces_rapid_reversals() {
        let (session, commands) = Session::record_commands();
        let mut m = Movie {
            session: Some(session),
            ..Movie::default()
        };
        m.status.ready = true;
        m.status.duration = 10.;
        let restart = json!({"event":"playback-restart"});
        m.scrub(0.125, false);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["set_property", "pause", true])
        );
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["seek", 1.25, "absolute+exact"])
        );
        for i in (25..100).rev() {
            m.scrub(i as f64 / 100., false);
        }
        assert_eq!(m.status.time, 2.5);
        assert!(commands.try_recv().is_err());
        m.message(restart.clone()).unwrap();
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["seek", 2.5, "absolute+exact"])
        );
        m.message(restart.clone()).unwrap();
        m.scrub(0.25, false);
        assert!(commands.try_recv().is_err());
        m.scrub(0.5, false);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["seek", 5., "absolute+exact"])
        );
        m.scrub(0.9, false);
        m.scrub(0.75, true);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["seek", 7.5, "absolute+exact"])
        );
        assert_eq!(
            commands.try_recv().unwrap(),
            json!(["set_property", "pause", false])
        );
        m.message(restart).unwrap();
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn capture_loss_and_minimize_end_a_drag_without_stray_audio() {
        for paused in [true, false] {
            let mut m = Movie::default();
            m.status.duration = 20.;
            m.status.paused = paused;
            m.scrub(0.25, false);
            m.scrub(0.9, false);
            m.finish_scrub();
            assert_eq!(m.status.time, 18.);
            assert_eq!(m.status.paused, paused);
            m.scrub(0.5, false);
            m.minimize(true);
            m.finish_scrub();
            assert!(m.status.paused && m.scrub.is_none());
            m.minimize(false);
            assert_eq!(m.status.paused, paused);
        }
    }

    #[test]
    fn scrub_keeps_pointer_time_then_restores_play_state() {
        for paused in [true, false] {
            let mut movie = Movie::default();
            movie.status.duration = 200.;
            movie.status.paused = paused;
            movie.scrub(0.3, false);
            movie.message(json!({"name":"time-pos","data":1})).unwrap();
            assert!(movie.status.paused);
            assert_eq!(movie.status.time, 60.);
            movie.scrub(0.75, true);
            assert_eq!(movie.status.time, 150.);
            assert_eq!(movie.status.paused, paused);
            movie.control(Skip(100));
            assert_eq!(movie.status.time, 200.);
            movie.control(Skip(-250));
            assert_eq!(movie.status.time, 0.);
        }
    }
    #[test]
    fn replay_and_minimize_preserve_intent() {
        let mut m = Movie::new(Default::default());
        m.status.paused = true;
        m.status.ended = true;
        m.status.time = 11.;
        m.minimize(true);
        m.minimize(false);
        assert!(m.status.paused);
        m.control(Toggle);
        assert!(!m.status.paused && !m.status.ended);
        assert_eq!(m.status.time, 0.);
        m.minimize(true);
        assert!(m.status.paused);
        m.minimize(false);
        assert!(!m.status.paused);
        m.control(Rate(0));
        assert_eq!(m.status.speed, 25);
        m.control(Volume(50));
        assert_eq!(m.status.sound.volume, 130);
        assert!(!m.status.sound.muted);
        m.control(Volume(-200));
        assert!(m.status.sound.muted);
        m.control(Mute);
        assert!(m.status.sound.volume > 0);
    }
    #[test]
    fn bitrates_follow_selected_streams_and_fall_back_to_live_samples() {
        let mut m = Movie::default();
        let video = json!({"type":"video","selected":true,"demux-bitrate":4_350_000});
        let audio = json!({"type":"audio","selected":true,"id":1,"demux-bitrate":0});
        let other = json!({"type":"audio","id":2,"demux-bitrate":320000});
        m.message(json!({"name":"track-list","data":[video,other,audio]}))
            .unwrap();
        assert!(m.rows.contains(&("Video bitrate", "4.35 Mbps".into())));
        assert!(m.rows.contains(&("Audio bitrate", "Unavailable".into())));
        m.message(json!({"name":"audio-bitrate","data":191999.7}))
            .unwrap();
        assert!(m.rows.contains(&("Audio bitrate", "192 kbps".into())));
        m.message(
            json!({"name":"track-list","data":[video,{"type":"audio","selected":true,"id":2}]}),
        )
        .unwrap();
        assert!(m.rows.contains(&("Audio bitrate", "Unavailable".into())));
        m.message(json!({"name":"track-list","data":[video]}))
            .unwrap();
        assert!(!m.rows.iter().any(|r| r.0 == "Audio bitrate"));
    }

    #[test]
    fn audio_only_cannot_start_video_and_track_changes_replace_metadata() {
        let mut m = Movie::default();
        let restart = json!({"event":"playback-restart"});
        m.message(json!({"name":"track-list","data":[{"type":"audio","id":1},{"type":"video","albumart":true,"selected":true}]})).unwrap();
        assert!(m.message(restart.clone()).is_err());
        assert!(m.status.audio());
        m.message(json!({"name":"track-list","data":[{"type":"video","selected":true},{"type":"sub","id":3,"selected":true,"lang":"en"}]})).unwrap();
        m.message(restart).unwrap();
        assert!(m.status.ready && m.status.captions() && !m.status.audio());
    }
}
