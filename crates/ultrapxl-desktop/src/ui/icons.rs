//! Resolution-independent glyphs. Coordinates are relative to the center of a button.
use super::{
    Button, Model,
    draw::{Paint, rect},
};
use windows::core::Result;

pub(super) fn logo(p: &Paint<'_>, x: f32, y: f32) -> Result<()> {
    p.fill(rect(x - 10., y - 10., 20., 20.), 5., 0x2464e4);
    p.dot(x + 4., y - 4., 2., 0xa6f6fc);
    p.polygon(
        &[(x - 8., y + 5.), (x - 2., y - 5.), (x + 4., y + 5.)],
        0xffffff,
    )?;
    p.polygon(
        &[(x - 1., y + 5.), (x + 4., y - 1.), (x + 8., y + 5.)],
        0x94e5fb,
    )
}

/// A small landscape that expands the two peaks from the app mark.
pub(super) fn illustration(p: &Paint<'_>, x: f32, y: f32, dark: bool) -> Result<()> {
    let edge = if dark { 0x50617c } else { 0xb3c9ed };
    p.border(rect(x - 49., y - 46., 110., 76.), 9., edge, 1.5);
    p.fill(
        rect(x - 60., y - 36., 110., 76.),
        9.,
        if dark { 0x28374d } else { 0xffffff },
    );
    p.border(rect(x - 60., y - 36., 110., 76.), 9., edge, 1.);
    p.fill(rect(x - 54., y - 30., 98., 64.), 5., 0x96dcfc);
    p.dot(x + 20., y - 12., 10., 0xffebad);
    p.polygon(
        &[
            (x - 54., y + 5.),
            (x - 35., y - 14.),
            (x - 8., y + 10.),
            (x + 2., y + 2.),
            (x + 16., y + 19.),
            (x - 54., y + 22.),
        ],
        0x4188eb,
    )?;
    p.polygon(
        &[
            (x - 45., y - 4.),
            (x - 35., y - 14.),
            (x - 24., y - 4.),
            (x - 33., y - 7.),
            (x - 37., y - 4.),
            (x - 39., y - 7.),
        ],
        0xecf9ff,
    )?;
    p.polygon(
        &[
            (x - 35., y + 21.),
            (x + 10., y - 1.),
            (x + 20., y + 6.),
            (x + 33., y - 7.),
            (x + 44., y + 1.),
            (x + 44., y + 28.),
            (x - 35., y + 26.),
        ],
        0x1859b5,
    )?;
    p.fill(rect(x - 54., y + 14., 98., 20.), 5., 0x21467b);
    p.fill(rect(x - 54., y + 14., 98., 7.), 0., 0x21467b);
    p.fill(rect(x + 3., y + 17., 31., 2.), 1., 0x78bcfa);
    p.fill(rect(x + 12., y + 22., 15., 2.), 1., 0x78bcfa);
    p.fill(rect(x + 10., y + 27., 8., 2.), 1., 0x78bcfa);
    Ok(())
}

pub(super) fn folder(p: &Paint<'_>, x: f32, y: f32, ink: u32) {
    p.segment((x - 8., y - 6.), (x - 3., y - 6.), ink, 1.5);
    p.segment((x - 3.5, y - 6.), (x - 1., y - 4.), ink, 1.5);
    p.segment((x - 1.5, y - 4.), (x + 6., y - 4.), ink, 1.5);
    p.segment((x - 7.5, y - 6.), (x - 7.5, y + 6.), ink, 1.5);
    p.segment((x + 5.5, y - 4.), (x + 5.5, y - 1.), ink, 1.5);
    p.segment((x - 5.5, y - 1.), (x + 8., y - 1.), ink, 1.5);
    p.segment((x + 8., y - 1.6), (x + 6., y + 6.), ink, 1.5);
    p.segment((x - 5., y - 1.), (x - 7., y + 6.), ink, 1.5);
    p.segment((x - 8., y + 6.), (x + 6.5, y + 6.), ink, 1.5);
}

pub(super) fn glyph(
    p: &Paint<'_>,
    id: Button,
    x: f32,
    y: f32,
    ink: u32,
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
        Play if m.playing => {
            for dx in [-4.5, 1.5] {
                p.fill(rect(x + dx, y - 6., 3., 12.), 1., ink);
            }
        }
        Play => p.polygon(&[point(-3.8, -6.5), point(7., 0.), point(-3.8, 6.5)], ink)?,
        Left | Right => {
            let d = if id == Left { -1. } else { 1. };
            let mut previous = point(6.6 * d, 2.);
            for i in 1..=24 {
                let angle = (17. + i as f32 * 12.).to_radians();
                let next = point(angle.cos() * 7. * d, angle.sin() * 7.);
                p.segment(previous, next, ink, 1.6);
                previous = next;
            }
            line(3. * d, -6.5, 7. * d, -2.5);
            line(7. * d, -8., 7. * d, -2.);
            line(7.8 * d, -2.5, 2. * d, -2.5);
        }
        Fullscreen => {
            for dx in [-1., 1.] {
                for dy in [-1., 1.] {
                    let (a, b) = if m.fullscreen { (3., 8.) } else { (7., 2.) };
                    line(a * dx, a * dy, b * dx, a * dy);
                    line(a * dx, a * dy, a * dx, b * dy);
                }
            }
        }
        Delete => {
            p.border(rect(x - 5., y - 5., 10., 12.), 1.5, ink, 1.5);
            line(-7.5, -5., 7.5, -5.);
            line(-2.5, -8., 2.5, -8.);
            for dx in [-1.7, 1.7] {
                p.segment(point(dx, -2.), point(dx, 4.), ink, 1.3);
            }
        }
        Retry | Zoom => {}
    }
    Ok(())
}
