//! The video surface ends at this two-row transport, including in fullscreen.
use super::*;
use Button::*;
pub(super) const HEIGHT: f32 = 78.;
fn clock(seconds: f64) -> String {
    let t = seconds.max(0.) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
pub(super) fn controls(m: &Model<'_>, out: &mut Vec<Control>) {
    let Some(s) = m.video else { return };
    let y = m.h - 28.;
    let mut add = |id, x, width, enabled| {
        out.push(Control {
            id,
            bounds: if id == Seek {
                rect(70., m.h - HEIGHT + 2., m.w - 140., 26.)
            } else {
                rect(x - width / 2., y - 18., width, 36.)
            },
            enabled,
        })
    };
    let ok = m.error.is_none();
    add(Seek, 0., 0., s.ready && s.duration > 0.);
    add(Mute, 25., 34., ok && s.audio());
    if m.w >= 550. {
        add(Volume, 85., 84., ok && s.audio());
    }
    if m.w >= 840. && !m.fullscreen {
        add(Strip, 157., 36., true);
        add(Details, 193., 36., ok);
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
    pub fn slider(&self, id: Button, x: f32) -> Option<f64> {
        if self.video.is_none() || !matches!(id, Seek | Volume) {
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
    p.center(
        &clock(if let Some(preview) = s.preview {
            preview * s.duration
        } else if s.ended && s.duration > 0. {
            s.duration
        } else {
            s.time
        }),
        Style::Caption,
        if s.preview.is_some() {
            c.accent
        } else {
            c.text
        },
        38.,
        top + 15.,
    );
    let end = if s.duration > 0. {
        clock(s.duration)
    } else {
        "–:––".into()
    };
    p.center(&end, Style::Caption, c.muted, m.w - 38., top + 15.);
    if m.w >= 960. {
        let label = match m.focus.or(m.hover) {
            Some(Volume | Mute) if s.audio() => {
                if s.sound.muted {
                    "Muted".into()
                } else {
                    format!("{}%", s.sound.volume)
                }
            }
            Some(id) if !matches!(id, Open | Minimize | Maximize | Close | Menu) => {
                m.control_label(id).into()
            }
            _ => m.position.into(),
        };
        p.label(&label, Style::Caption, c.muted, 232., m.h - 28.);
    }
}
pub(super) fn button(p: &Paint<'_>, m: &Model<'_>, c: &Palette, b: &Control) -> Result<bool> {
    let Some(s) = m.video else { return Ok(false) };
    if !matches!(
        b.id,
        Seek | Volume | Transport | Mute | Forward | Rewind | Loop | Rate | Captions | Tracks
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
    if matches!(b.id, Seek | Volume) {
        let progress = if b.id == Volume {
            if s.sound.muted {
                0.
            } else {
                s.sound.volume as f32 / 100.
            }
        } else if s.ended {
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
            if b.id == Seek
                && let Some(fraction) = s.preview
            {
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
                line(3., -3., 4., 0.);
                line(4., 0., 3., 3.);
                if s.sound.volume >= 50 {
                    line(7., -6., 9., 0.);
                    line(9., 0., 7., 6.);
                }
            }
        }
        Rewind | Forward => {
            let d = if b.id == Forward { 1. } else { -1. };
            p.center("10", Style::Meta, ink, x, y + 2.);
            line(-8. * d, -6., -5. * d, -9.);
            line(-5. * d, -9., 7. * d, -9.);
            line(7. * d, -9., 3. * d, -12.);
            line(7. * d, -9., 3. * d, -6.);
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
