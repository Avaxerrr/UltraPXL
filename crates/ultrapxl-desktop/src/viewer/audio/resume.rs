//! Opt-in positions for long recordings and spoken audio. Keep ordinary
//! songs, excerpt ranges and the video history independent.
use super::*;
use crate::prefs::Positions;

#[derive(Default)]
pub(super) struct Resume {
    positions: Option<Positions>,
    applied: bool,
}
impl Resume {
    pub(super) fn reset(&mut self) {
        self.applied = false;
    }
    pub(super) fn cancel(&mut self) {
        self.applied = true;
    }
}

fn eligible(track: &Track, duration: f64, spoken: bool) -> bool {
    track.start == 0.
        && track.end.is_none()
        && duration > 6.
        && (duration >= 600.
            || spoken
            || track
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("m4b")))
}
impl Player {
    pub(super) fn remember_enabled(&mut self, enabled: bool) {
        self.prefs.remember = enabled;
        self.resume.cancel();
        if !enabled {
            self.resume.positions = None;
            if !Positions::clear_audio() {
                self.notice = Some(("Could not remove listening history", Instant::now()))
            }
        }
    }
    fn position_id(&self) -> Option<u64> {
        if !self.prefs.remember
            || !self.ready
            || !eligible(self.queue.current()?, self.duration(), self.source.spoken)
        {
            return None;
        }
        self.source.identity
    }
    pub(super) fn remember_track(&mut self) {
        if let Some(id) = self.position_id() {
            let duration = self.duration();
            let time = if self.ended {
                duration
            } else {
                self.source.time
            };
            let positions = self
                .resume
                .positions
                .get_or_insert_with(Positions::load_audio);
            positions.update(id, time, duration);
        }
    }
    pub(super) fn resume_track(&mut self) {
        if self.resume.applied {
            return;
        }
        let Some(id) = self.position_id() else { return };
        self.resume.cancel();
        // Never jump after a manual seek or midway through a transition.
        if self.source.time > 2. || self.outgoing.is_some() || self.drag.is_some() || self.ended {
            return;
        }
        if let Some(time) = self
            .resume
            .positions
            .get_or_insert_with(Positions::load_audio)
            .get(id)
            && time < self.duration() - 3.
        {
            self.seek(time);
            self.notice = Some(("Resumed listening", Instant::now()));
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.source.job = None;
        analysis::clear_cache();
        self.deck = None;
        self.outgoing = None;
        self.remember_track();
        if let Some(positions) = &self.resume.positions {
            positions.save_audio()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_form_positions_exclude_tracks_and_excerpts() {
        let mut t = Track::file("talk.MP3".into());
        assert!(!eligible(&t, 300., false));
        assert!(eligible(&t, 300., true));
        assert!(eligible(&t, 610., false));
        t.path = "book.M4B".into();
        assert!(eligible(&t, 120., false));
        t.end = Some(300.);
        assert!(!eligible(&t, 1100., true));
        t.end = None;
        t.start = 300.;
        assert!(!eligible(&t, 1100., true));
    }
}

#[test]
#[ignore = "requires the optional mpv runtime and an isolated test profile"]
fn decoded_audio_resume() {
    let root = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap());
    assert_eq!(
        root.parent().unwrap(),
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
    );
    let open = || {
        let mut prefs = Listening::default();
        prefs.remember = true;
        Player::open(
            0,
            root.with_file_name("long.flac"),
            prefs,
            Order::default(),
            vec![],
        )
    };
    let wait = |p: &mut Player, min: f64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            p.drain();
            if p.ready && p.source.identity.is_some() && p.position() > min {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("expected position >{min}, got {}", p.position())
    };
    let mut p = open();
    wait(&mut p, 0.);
    p.seek(721.);
    wait(&mut p, 720.);
    drop(p);
    let mut p = open();
    wait(&mut p, 720.);
    assert!(p.position() < 726.);
    p.remember_enabled(false);
    drop(p);
    let mut p = open();
    wait(&mut p, 0.2);
    assert!(p.position() < 3.);
}
