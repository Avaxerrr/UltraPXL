//! Window-local transport. A new selection replaces the entire event receiver.
use super::*;
use crate::{
    commands::Transport,
    runtime::video::{Event, Session},
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Sound {
    pub volume: u8,
    pub muted: bool,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            volume: 80,
            muted: true,
        }
    }
}
#[derive(Clone, Default)]
pub struct Status {
    pub time: f64,
    pub duration: f64,
    pub preview: Option<f64>,
    pub paused: bool,
    pub ended: bool,
    pub looping: bool,
    pub speed: u16,
    pub sound: Sound,
    pub tracks: Vec<Track>,
    pub ready: bool,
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
    busy: bool,
}

#[derive(Default)]
pub(super) struct Movie {
    pub(super) status: Status,
    session: Option<Session>,
    pub(super) revision: Option<crate::runtime::Revision>,
    pub(super) rows: crate::runtime::extras::Rows,
    properties: Value,
    scrub: Option<Scrub>,
    resume: bool,
}
impl Movie {
    pub(super) fn new(sound: Sound) -> Self {
        Self {
            status: Status {
                speed: 100,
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
        self.status.paused = paused;
        if self.status.ready {
            self.set("pause", paused);
        }
    }
    pub(super) fn minimize(&mut self, minimized: bool) {
        if minimized {
            self.resume = !self.end_drag().unwrap_or(self.status.paused);
            self.pause(true);
        } else if self.resume {
            self.resume = false;
            self.pause(false);
        }
    }
    fn sound(&self) {
        self.set("volume", self.status.sound.volume);
        self.set("mute", self.status.sound.muted);
    }
    fn seek(&mut self, t: f64) {
        self.status.ended = false;
        self.status.time = t.max(0.);
        self.send(json!(["seek", self.status.time, "absolute+exact"]));
    }
    // Let the decoder present a frame before starting another preview.
    // The slider itself holds the newest target, including any reversals.
    fn request_preview(&mut self) {
        if let Some(drag) = &mut self.scrub
            && !drag.busy
            && drag.requested != self.status.time
        {
            drag.requested = self.status.time;
            drag.busy = true;
            self.seek(self.status.time);
        }
    }
    fn end_drag(&mut self) -> Option<bool> {
        let drag = self.scrub.take()?;
        if drag.requested != self.status.time {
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
        if finish {
            self.finish_scrub();
        } else if self.scrub.is_none() {
            self.scrub = Some(Scrub {
                was_paused: self.status.paused,
                requested: self.status.time,
                busy: true,
            });
            self.pause(true);
            self.seek(self.status.time);
        } else {
            self.request_preview();
        }
    }
    fn message(&mut self, v: Value) -> Result<(), &'static str> {
        if v["event"] == "playback-restart" {
            if let Some(drag) = &mut self.scrub {
                drag.busy = false;
                self.request_preview();
            } else if !self.status.ready {
                if !self.properties["track-list"]
                    .as_array()
                    .is_some_and(|tracks| {
                        tracks.iter().any(|t| {
                            t["type"] == "video" && t["selected"] == true && t["albumart"] != true
                        })
                    })
                {
                    return Err("No playable video track.");
                }
                self.status.ready = true;
                self.sound();
                self.set("speed", self.status.speed as f64 / 100.);
                if self.status.looping {
                    self.set("loop-file", "inf");
                }
                self.pause(self.status.paused);
            }
            return Ok(());
        }
        let Some(name) = v["name"].as_str() else {
            return Ok(());
        };
        let data = &v["data"];
        match name {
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
                }
            }
            _ => {
                self.properties[name] = data.clone();
                if name == "duration" {
                    self.status.duration = data.as_f64().unwrap_or_default().max(0.);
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
    fn metadata(&mut self) {
        let p = &self.properties;
        let mut rows = vec![];
        if let Some(rev) = self.revision {
            rows.push(("File size", format!("{:.2} MB", rev.bytes as f64 / 1e6)));
        }
        if let (Some(w), Some(h)) = (p["dwidth"].as_u64(), p["dheight"].as_u64()) {
            rows.push(("Dimensions", format!("{w} × {h}")));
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
    fn control(&mut self, action: Transport) {
        use Transport::*;
        match action {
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
            Volume(delta) => {
                let s = &mut self.status.sound;
                s.volume = s.volume.saturating_add_signed(delta).min(100);
                s.muted = s.volume == 0;
                self.sound();
            }
            Mute => {
                let s = &mut self.status.sound;
                s.muted = !s.muted;
                if !s.muted && s.volume == 0 {
                    s.volume = 50;
                }
                self.sound();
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
            Skip(_) | Jump(_) => self.send(json!(["show-progress"])),
            _ => {}
        }
    }
}
impl Viewer {
    pub fn close_video(&mut self) {
        self.movie = None;
    }
    pub fn video(&self) -> Option<&Status> {
        self.movie.as_ref().map(|m| &m.status)
    }
    pub fn start_video(&mut self, surface: usize) {
        if let Some(m) = &mut self.movie
            && m.session.is_none()
            && let Some(path) = self.gallery.current()
        {
            match Session::start(self.window, surface, path.to_owned()) {
                Ok(s) => m.session = Some(s),
                Err(_) => self.fail_video("Cannot start video worker."),
            }
        }
    }
    pub fn fail_video(&mut self, message: &str) {
        if let Some(m) = &mut self.movie {
            m.session = None;
            m.status.ready = false;
        }
        self.error = Some(message.into());
    }
    pub fn video_events(&mut self) -> bool {
        let Some(m) = &mut self.movie else {
            return false;
        };
        let mut changed = false;
        while let Some(event) = m.session.as_ref().and_then(Session::next) {
            changed = true;
            let result = match event {
                Event::Opened(rev) => {
                    m.revision = Some(rev);
                    Ok(())
                }
                Event::Message(v) => m.message(v),
                Event::Error(msg) => Err(msg),
            };
            if let Err(msg) = result {
                self.fail_video(msg);
                break;
            }
        }
        changed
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
        }
    }
    pub fn preview_seek(&mut self, fraction: Option<f64>) -> bool {
        self.movie
            .as_mut()
            .is_some_and(|m| std::mem::replace(&mut m.status.preview, fraction) != fraction)
    }
    pub fn slider(&mut self, id: Button, fraction: f64, finish: bool) {
        if let Some(m) = &mut self.movie {
            match id {
                Button::Seek => m.scrub(fraction, finish),
                Button::Volume => {
                    let volume = (fraction * 100.).round() as i8;
                    self.transport(Transport::Volume(volume - self.sound.volume as i8));
                }
                _ => {}
            }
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
        assert_eq!(m.status.sound.volume, 100);
        assert!(!m.status.sound.muted);
        m.control(Volume(-100));
        assert!(m.status.sound.muted);
        m.control(Mute);
        assert!(m.status.sound.volume > 0);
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
