//! The video surface ends at this two-row transport, including in fullscreen.
use super::*;
use Button::*;
pub(super) const HEIGHT: f32 = 78.;
pub(super) fn clock(seconds: f64, precise: bool) -> String {
    let ms = (seconds.max(0.) * 1000.).round() as u64;
    let t = if precise {
        ms / 1000
    } else {
        seconds.max(0.) as u64
    };
    let mut text = if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    };
    if precise {
        text.push_str(&format!(".{:03}", ms % 1000));
    }
    text
}
fn inset(duration: f64) -> f32 {
    if duration >= 3599.9995 { 98. } else { 76. }
}
pub(super) fn controls(m: &Model<'_>, out: &mut Vec<Control>) {
    let Some(s) = m.video else { return };
    let y = m.h - 28.;
    let pad = inset(s.duration);
    let mut add = |id, x, width, enabled| {
        out.push(Control {
            id,
            bounds: if id == Seek {
                rect(pad, m.h - HEIGHT + 2., (m.w - pad * 2.).max(14.), 26.)
            } else if id == Clock {
                rect(0., m.h - HEIGHT + 2., pad, 26.)
            } else {
                rect(x - width / 2., y - 18., width, 36.)
            },
            enabled,
        })
    };
    let ok = m.error.is_none();
    add(Clock, 0., 0., true);
    add(Seek, 0., 0., s.ready && s.duration > 0.);
    add(Mute, 25., 34., ok && s.audio());
    if m.w >= 520. && !m.fullscreen {
        add(Strip, 64., 36., true);
        add(Details, 102., 36., ok);
    }
    let x = m.w / 2.;
    let skip = m.w >= 580.;
    let gap = if skip { 88. } else { 48. };
    add(Previous, x - gap, 36., m.can_prev);
    add(Next, x + gap, 36., m.can_next);
    add(Transport, x, 42., ok);
    if skip {
        add(Rewind, x - 46., 40., s.ready);
        add(Forward, x + 46., 40., s.ready);
    }
    add(Fullscreen, m.w - 25., 36., true);
    add(Tracks, m.w - 63., 36., true);
    if m.w >= 470. {
        add(Rate, m.w - 114., 62., ok);
    }
    if m.w >= 680. {
        add(Loop, m.w - 165., 36., ok);
    }
    if m.w >= 740. {
        add(
            Captions,
            m.w - 204.,
            40.,
            s.tracks.iter().any(|t| t.subtitles),
        );
    }
}

impl Model<'_> {
    pub fn timeline_preview(&self, scale: f32, ms: u64) -> Option<([i32; 4], String)> {
        let v = self.video?;
        let pad = inset(v.duration) + 6.;
        let x = v.preview? as f32 * (self.w - 2. * pad) + pad;
        let width = 164.;
        let height = 118.;
        let left = (x - width / 2.).clamp(6., (self.w - width - 6.).max(6.));
        let top = self.h - HEIGHT - height - 3.;
        if top < 0. || self.w < width + 12. {
            return None;
        }
        let bounds = [left, top, width, height].map(|n| (n * scale).round() as i32);
        Some((bounds, clock(ms as f64 / 1000., true)))
    }

    pub fn slider(&self, id: Button, x: f32) -> Option<f64> {
        if self.video.is_none() || id != Seek {
            return None;
        }
        let r = Layout::new(self)
            .controls
            .into_iter()
            .find(|c| c.enabled && c.id == id)?
            .bounds;
        Some(((x - r.left - 6.) / (r.right - r.left - 12.)).clamp(0., 1.) as f64)
    }
}

pub(super) fn footer(p: &Paint<'_>, m: &Model<'_>, c: &Palette) {
    let Some(s) = m.video else { return };
    let top = m.h - HEIGHT;
    p.fill(rect(0., top, m.w, HEIGHT), 0., c.title);
    p.fill(rect(0., top, m.w, 1.), 0., c.edge);
    let pad = inset(s.duration);
    let precise = s.precise || s.inspect_time;
    let elapsed = if let Some(preview) = s.preview {
        preview * s.duration
    } else if s.ended && s.duration > 0. {
        s.duration
    } else {
        s.time
    };
    p.center(
        &clock(elapsed, precise),
        Style::Time,
        if s.preview.is_some() || m.hover == Some(Clock) {
            c.accent
        } else {
            c.text
        },
        pad * 0.5 + 2.,
        top + 15.,
    );
    let end = if s.duration > 0. {
        clock(s.duration, precise)
    } else {
        "–:––".into()
    };
    p.center(&end, Style::Time, c.muted, m.w - pad * 0.5 - 2., top + 15.);
    let left = if m.w >= 520. && !m.fullscreen {
        130.
    } else {
        53.
    };
    let room = m.w / 2. - if m.w >= 580. { 116. } else { 76. } - left;
    if room >= 52. {
        let width = |label: &str| p.text.width(label, Style::Caption);
        let label = match m.focus.or(m.hover) {
            Some(Mute) if s.audio() => {
                if s.sound.muted {
                    "Muted".into()
                } else {
                    format!("{}%", s.sound.volume)
                }
            }
            Some(id @ (Rewind | Forward)) => format!("{} {} s", m.control_label(id), s.skip),
            Some(id) if !matches!(id, Open | Minimize | Maximize | Close | Menu) => {
                m.control_label(id).into()
            }
            _ if !m.memory.is_empty() && !m.fullscreen && width(m.memory) <= room => {
                let both = format!("{}    {}", m.position, m.memory);
                if !m.position.is_empty() && width(&both) <= room {
                    both
                } else {
                    m.memory.into()
                }
            }
            _ => m.position.into(),
        };
        p.label(
            &shorten(&label, room, width),
            Style::Caption,
            c.muted,
            left,
            m.h - 28.,
        );
    }
}
pub(super) fn button(p: &Paint<'_>, m: &Model<'_>, c: &Palette, b: &Control) -> Result<bool> {
    let Some(s) = m.video else { return Ok(false) };
    if !matches!(
        b.id,
        Seek | Clock | Transport | Mute | Forward | Rewind | Loop | Rate | Captions | Tracks
    ) {
        return Ok(false);
    }
    let r = b.bounds;
    let (x, y) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
    let hot = b.enabled && (m.hover == Some(b.id) || m.pressed == Some(b.id));
    let active = (b.id == Loop && s.looping) || (b.id == Captions && s.captions());
    let mut ink = if !b.enabled {
        c.disabled
    } else if hot || active {
        c.accent
    } else {
        c.text
    };
    if b.id == Clock {
        return Ok(true);
    }
    if b.id == Seek {
        let progress = if s.ended {
            1.
        } else {
            (s.time / s.duration.max(0.001)).clamp(0., 1.) as f32
        };
        let left = r.left + 6.;
        let width = r.right - left - 6.;
        p.fill(rect(left, y - 2., width, 4.), 2., c.edge);
        if b.enabled {
            if progress > 0. {
                p.fill(rect(left, y - 2., width * progress, 4.), 2., c.accent);
            }
            let x_at = |t: f64| left + width * (t / s.duration).clamp(0., 1.) as f32;
            let mut last = left;
            for chapter in &s.chapters {
                let x = x_at(chapter.time);
                if x - last > 5. && x < left + width - 3. {
                    p.fill(rect(x - 0.75, y - 3., 1.5, 6.), 0., c.title);
                    last = x;
                }
            }
            if let Some(a) = s.segment_start {
                let start = x_at(a);
                p.fill(rect(start - 1., y - 7., 2., 14.), 1., c.boost);
                if let Some(b) = s.segment_end {
                    let end = x_at(b);
                    p.fill(rect(start, y - 2., end - start, 4.), 2., c.boost);
                    p.fill(rect(end - 1., y - 7., 2., 14.), 1., c.boost);
                }
            }
            if let Some(fraction) = s.preview {
                p.dot(left + width * fraction as f32, y, 4., c.text);
            }
            p.dot(
                left + width * progress,
                y,
                if hot { 7. } else { 5. },
                c.accent,
            );
        }
        return Ok(true);
    }
    if hot || active {
        p.fill(
            rect(r.left + 1., r.top + 1., r.right - r.left - 2., 34.),
            8.,
            if m.pressed == Some(b.id) {
                c.pressed
            } else {
                c.hover
            },
        );
        if m.contrast.is_some() {
            ink = c.on_accent;
        }
    }
    let at = |a: f32, b: f32| (x + a, y + b);
    let line = |a, b, d, e| p.segment(at(a, b), at(d, e), ink, 1.65);
    match b.id {
        Transport => {
            p.dot(
                x,
                y,
                if hot { 18. } else { 16. },
                if b.enabled { c.accent } else { c.disabled },
            );
            if s.ended {
                icons::glyph(p, Right, x, y, c.on_accent, c.accent, m)?;
            } else if s.paused || !b.enabled {
                p.polygon(&[at(-4., -7.), at(7., 0.), at(-4., 7.)], c.on_accent)?;
            } else {
                for dx in [-5., 1.5] {
                    p.fill(rect(x + dx, y - 6., 3.5, 12.), 1., c.on_accent);
                }
            }
        }
        Mute => {
            p.polygon(
                &[
                    at(-9., -3.),
                    at(-6., -3.),
                    at(-1., -7.),
                    at(-1., 7.),
                    at(-6., 3.),
                    at(-9., 3.),
                ],
                ink,
            )?;
            if s.sound.muted || !s.audio() {
                line(3., -3., 9., 3.);
                line(3., 3., 9., -3.);
            } else {
                let waves = match s.sound.volume {
                    0..=33 => 1,
                    34..=66 => 2,
                    _ => 3,
                };
                let color = if s.sound.volume > 100 { c.boost } else { ink };
                for i in 0..waves {
                    let h = 2.6 + 2.2 * i as f32;
                    let dx = 1.6 + 2.65 * i as f32;
                    p.arc(at(dx, -h), at(dx, h), h * 1.5, true, false, color)?;
                }
            }
        }
        Rewind | Forward => {
            let d = if b.id == Forward { 1. } else { -1. };
            p.arc(at(9.53 * d, -4.5), at(0., -10.), 11., d > 0., true, ink)?;
            p.polygon(&[at(-d, -14.), at(5. * d, -10.), at(-d, -6.)], ink)?;
            p.center(
                &s.skip.to_string(),
                if s.skip > 99 {
                    Style::Skip
                } else {
                    Style::Meta
                },
                ink,
                x,
                y + 1.,
            );
        }
        Rate => p.center(
            &format!("{}×", s.speed as f32 / 100.),
            Style::Label,
            ink,
            x,
            y,
        ),
        Captions => {
            p.border(rect(x - 11., y - 8., 22., 16.), 3., ink, 1.5);
            p.center("CC", Style::Meta, ink, x, y);
        }
        Loop => {
            for d in [-1., 1.] {
                line(-8. * d, 2. * d, -8. * d, -5. * d);
                line(-8. * d, -5. * d, 5. * d, -5. * d);
                line(5. * d, -5. * d, 2. * d, -8. * d);
                line(5. * d, -5. * d, 2. * d, -2. * d);
            }
        }
        Tracks => icons::glyph(p, Menu, x, y, ink, c.title, m)?,
        _ => {}
    }
    Ok(true)
}

#[test]
fn precision_rolls_over_and_keeps_the_scrub_target_stable() {
    assert_eq!(clock(59.9996, true), "1:00.000");
    assert_eq!(clock(59.9996, false), "0:59");
    assert_eq!(clock(3601.012, true), "1:00:01.012");
    assert_eq!(clock(-1., true), "0:00.000");
    assert_eq!(clock(1. / 30., true), "0:00.033");
    assert_eq!(inset(3.), inset(3599.));
}
