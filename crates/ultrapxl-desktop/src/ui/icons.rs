//! Resolution-independent glyphs. Coordinates are relative to the center of a button.
use super::{
    Button, Model,
    draw::{Paint, Style, rect},
};
use windows::core::Result;

/// The app mark's ridgelines, a play symbol in the sun and a waveform reflected in the lake.
pub(super) fn illustration(p: &Paint<'_>, x: f32, y: f32, c: &super::Palette) -> Result<()> {
    let at = |u: f32, v: f32| (x + u, y + v);
    let card = rect(x - 72., y - 40., 144., 80.);
    p.fill(card, 8., c.panel);
    p.border(card, 8., c.edge, 1.);
    p.fill(rect(x - 66., y - 34., 132., 68.), 4., 0x245289);
    for (u, v) in [(-52., -15.), (-12., -27.), (5., -18.), (49., -24.)] {
        p.dot(x + u, y + v, 1., 0x98d7ff);
    }
    let sun_x = x + 29.;
    p.dot(sun_x, y - 14., 12., 0xffdeb0);
    p.polygon(&[at(26., -20.), at(35.5, -14.5), at(26., -9.)], 0x173961)?;
    p.polygon(
        &[
            at(-66., 4.),
            at(-50., -5.),
            at(-43., 0.),
            at(-20., -23.),
            at(10., 7.),
            at(27., -5.),
            at(42., 3.),
            at(57., -10.),
            at(66., -3.),
            at(66., 19.),
            at(-66., 19.),
        ],
        0x78c8f4,
    )?;
    p.polygon(
        &[
            at(-43., 0.),
            at(-20., -23.),
            at(-7., -10.),
            at(-19., -14.),
            at(-25., -7.),
            at(-27., -10.),
        ],
        0xf4fbff,
    )?;
    p.polygon(
        &[
            at(-26., 16.),
            at(-20., -23.),
            at(10., 7.),
            at(27., -5.),
            at(42., 3.),
            at(57., -10.),
            at(50., 7.),
            at(66., 1.),
            at(66., 16.),
        ],
        0x347fca,
    )?;
    p.polygon(
        &[
            at(-66., -1.),
            at(-33., 11.),
            at(-17., 7.),
            at(6., 14.),
            at(36., 9.),
            at(66., 3.),
            at(66., 20.),
            at(-66., 20.),
        ],
        0x173961,
    )?;
    p.fill(rect(x - 66., y + 15., 132., 19.), 4., 0x21588a);
    p.fill(rect(x - 66., y + 15., 132., 5.), 0., 0x21588a);
    let reflection = [2., 4., 8., 5., 10., 6., 15., 9., 4., 8., 11., 5., 2.];
    for (i, height) in reflection.into_iter().enumerate() {
        let cx = sun_x + (i as f32 - 6.) * 4.;
        p.fill(
            rect(cx - 1.2, y + 24.5 - height / 2., 2.4, height),
            1.2,
            0x9bd8ff,
        );
    }
    Ok(())
}

pub(super) fn folder(p: &Paint<'_>, x: f32, y: f32, ink: u32) {
    p.border(rect(x - 7.5, y - 4., 15., 10.), 2., ink, 1.5);
    p.segment((x - 7.5, y - 2.), (x - 7.5, y - 6.5), ink, 1.5);
    p.segment((x - 8., y - 6.5), (x - 3., y - 6.5), ink, 1.5);
    p.segment((x - 3.5, y - 6.7), (x, y - 4.), ink, 1.5);
}

pub(super) fn memory(p: &Paint<'_>, x: f32, y: f32, ink: u32) {
    p.border(rect(x - 7., y - 4.5, 14., 8.), 1.5, ink, 1.3);
    for dx in [-4., 0., 4.] {
        p.fill(rect(x + dx - 1., y - 2., 2., 3.), 0.5, ink);
        p.fill(rect(x + dx - 1., y + 4., 2., 2.), 0.5, ink);
    }
}

pub(super) fn glyph(
    p: &Paint<'_>,
    id: Button,
    x: f32,
    y: f32,
    ink: u32,
    fill: u32,
    m: &Model<'_>,
) -> Result<()> {
    use Button::*;
    let point = |dx: f32, dy: f32| (x + dx, y + dy);
    let line = |a, b, c, d| p.segment(point(a, b), point(c, d), ink, 1.6);
    match id {
        Open => folder(p, x, y, ink),
        Menu => {
            for dx in [-6., 0., 6.] {
                p.dot(x + dx, y, 1.6, ink);
            }
        }
        Minimize => p.fill(rect(x - 5., y, 10., 1.), 0., ink),
        Maximize => {
            if m.maximized {
                p.border(rect(x - 5., y - 3., 8., 8.), 1., ink, 1.);
                p.segment(point(-3., -5.), point(5., -5.), ink, 1.);
                p.segment(point(5., -5.), point(5., 3.), ink, 1.);
                p.segment(point(-3., -5.), point(-3., -3.), ink, 1.);
                p.segment(point(3., 3.), point(5., 3.), ink, 1.);
            } else {
                p.border(rect(x - 4.5, y - 4.5, 9., 9.), 1., ink, 1.);
            }
        }
        Close => {
            p.segment(point(-5., -5.), point(5., 5.), ink, 1.2);
            p.segment(point(-5., 5.), point(5., -5.), ink, 1.2);
        }
        ZoomIn | ZoomOut => {
            line(-6., 0., 6., 0.);
            if id == ZoomIn {
                line(0., -6., 0., 6.);
            }
        }
        Previous | Next => {
            let d = if id == Previous { -1. } else { 1. };
            line(-3. * d, -6., 3.5 * d, 0.5);
            line(3.5 * d, -0.5, -3. * d, 6.);
        }
        Strip => {
            p.border(rect(x - 4.5, y - 6., 9., 12.), 1.5, ink, 1.5);
            for dx in [-8., 8.] {
                p.fill(rect(x + dx - 0.8, y - 4.5, 1.6, 9.), 0.8, ink);
            }
        }
        Details => {
            p.border(rect(x - 7.5, y - 7.5, 15., 15.), 7.5, ink, 1.5);
            p.dot(x, y - 3.5, 1., ink);
            line(0., -1., 0., 4.);
        }
        Play if m.playing => {
            for dx in [-4.5, 1.5] {
                p.fill(rect(x + dx, y - 6., 3., 12.), 1., ink);
            }
        }
        Play => {
            p.border(rect(x - 8., y - 6., 16., 12.), 2., ink, 1.5);
            p.polygon(&[point(-1.8, -3.4), point(3.6, 0.), point(-1.8, 3.4)], ink)?;
        }
        Left | Right => {
            let d = if id == Left { -1. } else { 1. };
            // The title bar is opaque, so a quarter cutout leaves a smooth
            // arc without constructing geometry for every paint.
            p.border(rect(x - 6.5, y - 6.5, 13., 13.), 6.5, ink, 1.6);
            p.fill(rect(x + if d < 0. { -8. } else { 0. }, y, 8., 8.), 0., fill);
            line(2.8 * d, -2.8, 6.8 * d, 0.8);
            line(6. * d, 0.8, 9. * d, -3.5);
        }
        Fullscreen => {
            for dx in [-1., 1.] {
                for dy in [-1., 1.] {
                    let (a, b) = if m.fullscreen { (3., 8.) } else { (7., 2.) };
                    line(a * dx, a * dy, b * dx, a * dy);
                    line(a * dx, a * dy, a * dx, b * dy);
                    p.dot(x + a * dx, y + a * dy, 0.8, ink);
                }
            }
        }
        Edit => {
            line(-7., 7., -6., 2.);
            line(-7., 7., -2., 6.);
            line(-6., 2., 4., -8.);
            line(-2., 6., 8., -4.);
            line(4., -8., 8., -4.);
            line(1., -5., 5., -1.);
        }
        Delete => {
            p.border(rect(x - 5., y - 5., 10., 12.), 1.5, ink, 1.5);
            line(-7.5, -5., 7.5, -5.);
            line(-2.5, -8., 2.5, -8.);
            for dx in [-1.7, 1.7] {
                p.segment(point(dx, -2.), point(dx, 4.), ink, 1.3);
            }
        }
        Retry | Zoom | Transport | Seek | Mute | Clock | Rewind | Forward | Rate | Loop
        | Captions | Tracks => {}
    }
    Ok(())
}

pub(super) fn skip(p: &Paint<'_>, x: f32, y: f32, seconds: i32, ink: u32) -> Result<()> {
    let d = seconds.signum() as f32;
    let seconds = seconds.unsigned_abs();
    p.arc(
        (x + 9.53 * d, y - 4.5),
        (x, y - 10.),
        11.,
        d > 0.,
        true,
        ink,
    )?;
    p.polygon(
        &[(x - d, y - 14.), (x + 5. * d, y - 10.), (x - d, y - 6.)],
        ink,
    )?;
    p.center(
        &seconds.to_string(),
        if seconds > 99 {
            Style::Skip
        } else {
            Style::Meta
        },
        ink,
        x,
        y + 1.,
    );
    Ok(())
}

pub(super) fn speaker(
    p: &Paint<'_>,
    x: f32,
    y: f32,
    volume: u16,
    muted: bool,
    ink: u32,
    c: &super::Palette,
) -> Result<()> {
    let at = |a: f32, b: f32| (x + a, y + b);
    let line = |a, b, d, e| p.segment(at(a, b), at(d, e), ink, 1.65);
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
    if muted {
        line(3., -3., 9., 3.);
        line(3., 3., 9., -3.);
    } else {
        let waves = match volume {
            0..=33 => 1,
            34..=66 => 2,
            _ => 3,
        };
        let color = if volume > 100 && ink != c.on_accent {
            c.boost
        } else {
            ink
        };
        for i in 0..waves {
            let h = 2.6 + 2.2 * i as f32;
            let dx = 1.6 + 2.65 * i as f32;
            p.arc(at(dx, -h), at(dx, h), h * 1.5, true, false, color)?;
        }
    }

    Ok(())
}

pub(super) fn playback(
    p: &Paint<'_>,
    m: &Model<'_>,
    c: &super::Palette,
    x: f32,
    y: f32,
    ended: bool,
    paused: bool,
) -> Result<()> {
    if ended {
        glyph(p, Button::Right, x, y, c.on_accent, c.accent, m)?;
    } else if paused {
        p.polygon(
            &[(x - 4., y - 7.), (x + 7., y), (x - 4., y + 7.)],
            c.on_accent,
        )?;
    } else {
        for dx in [-5., 1.5] {
            p.fill(rect(x + dx, y - 6., 3.5, 12.), 1., c.on_accent);
        }
    }
    Ok(())
}
