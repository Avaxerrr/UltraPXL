//! File-specific timing, chapter navigation and playback preferences.
use super::*;
use crate::prefs::CaptionStyle;

#[derive(Clone)]
pub struct Chapter {
    pub time: f64,
    pub title: String,
}
impl Status {
    pub(super) fn read_chapters(&mut self, data: &Value) {
        self.chapters = data
            .as_array()
            .into_iter()
            .flatten()
            .take(2048)
            .filter_map(|row| {
                let time = row["time"].as_f64().filter(|t| t.is_finite() && *t >= 0.)?;
                let title = row["title"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(60)
                    .collect();
                Some(Chapter { time, title })
            })
            .collect();
        self.chapters.sort_by(|a, b| a.time.total_cmp(&b.time));
    }
    pub fn current_chapter(&self) -> Option<usize> {
        self.chapters
            .partition_point(|c| c.time <= self.time + 0.05)
            .checked_sub(1)
    }
    pub fn near_chapter(&self, forward: bool) -> Option<usize> {
        let next = self.current_chapter().map_or(0, |i| i + 1);
        if forward {
            (next < self.chapters.len()).then_some(next)
        } else {
            next.checked_sub(2)
        }
    }
}
impl Movie {
    pub(super) fn chapter(&mut self, index: usize) {
        if let Some(c) = self.status.chapters.get(index) {
            let label = format!("Chapter {}   {}", index + 1, c.title);
            self.seek(c.time);
            self.feedback(&label);
        }
    }
    pub(super) fn check_segment(&mut self, target: f64) {
        if let (Some(a), Some(b)) = (self.status.segment_start, self.status.segment_end)
            && !(a..b).contains(&target)
        {
            self.clear_segment();
        }
    }
    pub(super) fn clear_segment(&mut self) {
        if self.status.segment_end.take().is_some() {
            self.set("ab-loop-b", "no");
            self.set("ab-loop-a", "no");
        }
        self.status.segment_start = None;
        self.feedback("A–B repeat off");
    }
    pub(super) fn segment(&mut self) {
        if !self.status.ready || self.status.duration <= 0. {
            return;
        }
        let t = self.status.time;
        if self.status.segment_end.is_some() {
            self.clear_segment();
        } else if let Some(start) = self.status.segment_start {
            if t - start < 0.1 {
                self.feedback("Choose an end at least 0.1 s after A");
                return;
            }
            self.status.segment_end = Some(t);
            self.set("ab-loop-a", start);
            self.set("ab-loop-b", t);
            self.seek(start);
            self.feedback(&format!("Repeating   {start:.2} – {t:.2} s"));
        } else if t + 0.1 <= self.status.duration {
            // Keep a lone point local. Sending A alone loops to end of file.
            self.status.segment_start = Some(t);
            self.feedback(&format!("A   {t:.2} s   ·   Q to set B"));
        } else {
            self.feedback("Choose a start before the end");
        }
    }
    pub(super) fn delay(&mut self, subtitle: bool, ms: i32) {
        let (value, key, label) = if subtitle {
            (&mut self.status.subtitle_delay, "sub-delay", "Subtitles")
        } else {
            (&mut self.status.audio_delay, "audio-delay", "Audio")
        };
        *value = if ms == 0 {
            0
        } else {
            value.saturating_add(ms).clamp(-30_000, 30_000)
        };
        let delay = *value;
        self.set(key, delay as f64 / 1000.);
        self.feedback(&format!("{label}   {delay:+} ms"));
    }
    pub(super) fn apply_captions(&self) {
        let prefs = self.status.caption_prefs;
        let style = prefs.style;
        self.set("sub-scale", prefs.size as f64 / 100.);
        self.set(
            "sub-ass-override",
            if style == CaptionStyle::Original {
                "scale"
            } else {
                "force"
            },
        );
        self.set(
            "sub-color",
            if style == CaptionStyle::Yellow {
                "#FFDF52"
            } else {
                "#FFFFFF"
            },
        );
        self.set(
            "sub-border-style",
            if style == CaptionStyle::Boxed {
                "opaque-box"
            } else {
                "outline-and-shadow"
            },
        );
        self.set(
            "sub-outline-size",
            if style == CaptionStyle::Original {
                1.65
            } else {
                2.5
            },
        );
    }
    pub(super) fn apply_decoder(&self) {
        let software = self.status.software;
        self.set("hwdec", if software { "no" } else { "auto-safe" });
        self.feedback(if software {
            "Software decoding"
        } else {
            "Automatic decoding"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Transport::*;
    #[test]
    fn chapters_are_ordered_and_skip_bad_entries() {
        let mut m = Movie::default();
        m.status.read_chapters(
            &json!([{"time":7,"title":"Two\n"},{"time":0},{"time":-1},{"title":"No time"}]),
        );
        assert_eq!(m.status.chapters.len(), 2);
        assert_eq!(m.status.chapters[1].title, "Two");
        m.control(NextChapter(true));
        assert_eq!(m.status.time, 7.);
        assert!(m.status.near_chapter(true).is_none());
        m.control(NextChapter(false));
        assert_eq!(m.status.time, 0.);
    }
    #[test]
    fn segment_requires_ordered_points_and_clears_on_escape_seek() {
        let (s, rx) = Session::record_commands();
        let mut m = Movie {
            session: Some(s),
            ..Default::default()
        };
        m.status.ready = true;
        m.status.duration = 30.;
        m.status.time = 5.;
        m.control(Segment);
        m.control(Segment);
        assert!(m.status.segment_end.is_none());
        assert!(!rx.try_iter().any(|v| v[1] == "ab-loop-a"));
        m.status.time = 9.;
        m.control(Segment);
        assert_eq!(m.status.time, 5.);
        m.seek(8.);
        assert_eq!(m.status.segment_end, Some(9.));
        m.seek(11.);
        assert_eq!(m.status.segment_start, None);
        assert!(rx.try_iter().any(|v| v[1] == "ab-loop-b" && v[2] == "no"));
    }
    #[test]
    fn timing_is_bounded_and_independent() {
        let mut m = Movie::default();
        m.control(Delay {
            subtitle: true,
            ms: 50,
        });
        m.control(Delay {
            subtitle: false,
            ms: -31000,
        });
        assert_eq!(
            (m.status.audio_delay, m.status.subtitle_delay),
            (-30000, 50)
        );
        m.control(Delay {
            subtitle: true,
            ms: 0,
        });
        assert_eq!(m.status.subtitle_delay, 0);
    }
}
