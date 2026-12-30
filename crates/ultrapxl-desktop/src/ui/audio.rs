//! Shared DIP geometry for pointer, keyboard and Direct2D in listening mode.
use super::*;
use crate::{
    commands::audio::{
        Action::{self, *},
        FREQ, Panel,
    },
    viewer::audio::Player,
};
use windows::Win32::Graphics::Direct2D::{
    Common::D2D_RECT_F as Rect, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
};
mod queue;
pub struct Layout {
    pub items: Vec<(Action, Rect)>,
    pub pane: Option<Rect>,
    pub rows: usize,
    pub(super) info: Option<panels::Information<'static>>,
    top: f32,
    width: f32,
    bottom: f32,
}
fn inside(r: Rect, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
impl Layout {
    pub fn info_limit(&self) -> usize {
        self.info.as_ref().map_or(0, panels::Information::limit)
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.items
            .iter()
            .find(|(_, r)| inside(*r, x, y))
            .map(|(a, _)| *a)
    }
    pub fn frac(&self, id: Action, x: f32, y: f32) -> f32 {
        self.items
            .iter()
            .find(|(a, _)| *a == id)
            .map_or(0., |(_, r)| {
                if matches!(id, Eq(_)) {
                    (r.bottom - y - 8.) / (r.bottom - r.top - 16.)
                } else {
                    (x - r.left) / (r.right - r.left)
                }
            })
            .clamp(0., 1.)
    }
    pub fn new(m: &Model<'_>, a: &Player) -> Self {
        let (w, h) = (m.w, m.h);
        let top = if m.mini {
            28.
        } else if m.fullscreen {
            0.
        } else {
            TITLE_HEIGHT
        };
        let mut items = vec![];
        let mut add = |id, x: f32, y: f32, width: f32, height: f32| {
            items.push((id, rect(x - width / 2., y - height / 2., width, height)))
        };
        let mut width = w;
        let compact = h - top < 338.;
        let wave_h = if compact {
            26.
        } else {
            ((h - top) * 0.115).clamp(38., 72.)
        };
        let bottom = h - 103. - wave_h;
        let panel = if m.mini { Panel::None } else { a.panel };
        let mut rows = 0;
        let mut info = None;
        let pane = if panel == Panel::None {
            None
        } else {
            let size = if w >= 850. {
                (w * 0.35).clamp(326., 440.)
            } else {
                w
            };
            width = w - size;
            let r = rect(width, top, size, bottom - top - 6.);
            // Keep the close control distinct from the active panel's toggle.
            // Keyboard traversal, hit testing and painting all use the action as identity.
            add(Show(Panel::None), w - 24., top + 20., 32., 30.);
            match panel {
                Panel::Queue => rows = queue::layout(a, r, compact, &mut add),
                Panel::Info => {
                    let mut details = a.source.information();
                    details.insert(0, ("File", m.title.to_owned()));
                    info = Some(panels::Information::new(
                        r,
                        m.location,
                        details.into(),
                        a.source.info_offset,
                    ));
                }
                Panel::Lyrics => {
                    let line = if compact { 28. } else { 36. };
                    rows = ((r.bottom - top - 42.) / line).floor().max(0.) as usize;
                    let count = a.source.lines.len();
                    let offset = a
                        .lyrics_offset
                        .unwrap_or_else(|| a.source.line().unwrap_or(0).saturating_sub(rows / 2));
                    let start = offset.min(count.saturating_sub(rows));
                    for (row, i) in (start..count).take(rows).enumerate() {
                        let cy = top + 42. + (row as f32 + 0.5) * line;
                        add(Line(i), width + size / 2., cy, size - 20., line - 2.)
                    }
                }
                Panel::Equalizer => {
                    add(PresetMenu, w - 154., top + 20., 78., 30.);
                    add(Preset(0), w - 76., top + 20., 64., 30.);
                    let height = (r.bottom - r.top - 81.).max(32.);
                    for i in 0..10 {
                        let col = (size - 24.) / 10.;
                        add(
                            Eq(i),
                            width + 12. + (i as f32 + 0.5) * col,
                            top + 60. + height / 2.,
                            col - 1.,
                            height,
                        );
                    }
                }
                _ => {}
            }
            Some(r)
        };
        if width > 0. && !m.mini && bottom - top >= 165. {
            for (n, (panel, len)) in [
                (Panel::Queue, 78.),
                (Panel::Lyrics, 70.),
                (Panel::Equalizer, 90.),
                (Panel::Info, 58.),
            ]
            .into_iter()
            .enumerate()
            {
                add(
                    Show(panel),
                    width / 2. + [-117., -38., 47., 126.][n],
                    bottom - 29.,
                    len,
                    30.,
                );
            }
        }
        let edge = (w * 0.045).clamp(18., 64.);
        add(Seek, w / 2., bottom + wave_h / 2., w - edge * 2., wave_h);
        let y = h - 44.;
        let center = w / 2.;
        let step = if w < 470. { 42. } else { 50. };
        let skips = w >= 730.;
        add(Toggle, center, y, 48., 48.);
        for dir in [-1., 1.] {
            add(
                if dir < 0. { Prev } else { Next },
                center + step * dir,
                y,
                34.,
                36.,
            );
            if skips {
                add(
                    Skip(dir as i32 * a.prefs.skip as i32),
                    center + step * 2. * dir,
                    y,
                    38.,
                    36.,
                )
            }
            if w >= 440. {
                add(
                    if dir < 0. { Shuffle } else { Repeat },
                    center + step * dir * if skips { 3. } else { 2. },
                    y,
                    36.,
                    36.,
                )
            }
        }
        if w >= 830. {
            add(Segment, center + 201., y, 44., 36.);
        }
        add(Mute, edge + 12., y, 32., 34.);
        if w >= 620. {
            add(Volume, edge + 82., y, 90., 32.)
        }
        if w >= 590. {
            add(Speed(0), w - edge - 107., y, 58., 34.)
        }
        add(Mini, w - edge - 51., y, 34., 34.);
        add(Menu, w - edge - 11., y, 34., 34.);
        Self {
            items,
            pane,
            info,
            rows,
            top,
            width,
            bottom,
        }
    }
}
fn text(p: &Paint<'_>, s: &str, style: Style, ink: u32, x: f32, y: f32, w: f32) {
    if w <= 4. {
        return;
    }
    let label = shorten(s, w, |line| p.text.width(line, style));
    p.label(&label, style, ink, x, y);
}
fn hero(
    p: &Paint<'_>,
    c: &Palette,
    a: &Player,
    l: &Layout,
    mini: bool,
    resources: &mut panels::Resources,
) -> Result<()> {
    if l.width <= 0. {
        return Ok(());
    }
    let w = l.width;
    let h = l.bottom
        - l.top
        - if !mini && l.bottom - l.top >= 165. {
            50.
        } else {
            0.
        };
    let stacked = w < 540. && h > 320.;
    let size = if stacked {
        (h - 133.).min(w * 0.58)
    } else {
        (h - 24.).min(w * 0.34).min(380.)
    }
    .max(0.);
    let gap = (w * 0.044).clamp(14., 52.);
    let origin = ((w - size - gap - 432.) / 2.).max(gap);
    let cx = if stacked { w / 2. } else { origin + size / 2. };
    let cy = l.top + if stacked { size / 2. + 12. } else { h / 2. };
    if size >= 38. {
        let bounds = rect(cx - size / 2., cy - size / 2., size, size);
        p.fill(bounds, 9., c.title);
        if let Some(frame) = &a.source.cover {
            let ratio = size / frame.width.max(frame.height) as f32;
            let (dw, dh) = (frame.width as f32 * ratio, frame.height as f32 * ratio);
            let dest = rect(cx - dw / 2., cy - dh / 2., dw, dh);
            let image = resources.cover(p.target, frame)?;
            // SAFETY: this bitmap belongs to the current render target.
            unsafe {
                p.target.DrawBitmap(
                    image,
                    Some(&dest),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                )
            }
        } else {
            p.dot(cx, cy, size * 0.414, c.panel);
            for n in 0..6 {
                let r = size * (0.23 + n as f32 * 0.027);
                p.border(rect(cx - r, cy - r, r * 2., r * 2.), r, c.edge, 0.8);
            }
            p.dot(cx, cy, size * 0.177, c.accent);
            p.dot(cx, cy, size * 0.043, c.title);
        }
    }
    let x = if stacked { gap } else { origin + size + gap };
    let width = w - x - gap;
    let tall = h >= 185. && !stacked;
    let center = if stacked { l.top + size + 72. } else { cy };
    let label = |s: &str, style, ink, dy| {
        if stacked {
            let t = shorten(s, width, |s| p.text.width(s, style));
            p.center(&t, style, ink, w / 2., center + dy)
        } else {
            text(p, s, style, ink, x, center + dy, width)
        }
    };
    if tall {
        label("NOW PLAYING", Style::Label, c.accent, -78.)
    }
    let title = if !a.ready && a.error.is_none() {
        "Opening audio…"
    } else {
        a.title()
    };
    label(
        title,
        if h < 130. {
            Style::Body
        } else {
            Style::Heading
        },
        c.text,
        if h < 100. { -10. } else { -29. },
    );
    let artist = a.artist();
    let album = [a.source.album.as_str(), &a.source.year]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    label(
        if artist.is_empty() { &album } else { artist },
        Style::Body,
        c.accent,
        if h < 100. { 11. } else { 1. },
    );
    if !artist.is_empty() && !album.is_empty() && h >= 126. {
        label(&album, Style::Caption, c.muted, 24.)
    }
    if h >= 100. {
        label(
            &a.source.format(),
            Style::Meta,
            c.muted,
            if tall {
                63.
            } else if h >= 126. {
                48.
            } else {
                25.
            },
        )
    }
    if a.prefs.spectrum
        && h >= 254.
        && !stacked
        && let Some(levels) = a
            .source
            .samples
            .as_ref()
            .and_then(|s| s.bands(a.source.time))
    {
        for (i, &v) in levels.iter().enumerate() {
            let height = 2. + v as f32 / 9.;
            p.fill(
                rect(x + i as f32 * 10., center + 109. - height, 6., height),
                2.,
                c.accent,
            )
        }
    }
    Ok(())
}
fn hint(a: &Player) -> Option<String> {
    let action = a.hover.or(a.focus)?;
    let label = |s| a.prefs.keys.label(action, s, "  ·  ");
    Some(match action {
        Toggle => {
            let verb = if a.ended {
                "Replay"
            } else if a.paused || !a.ready {
                "Play"
            } else {
                "Pause"
            };
            a.prefs
                .keys
                .label(Toggle, &format!("{verb}  ·  Space"), " or ")
        }
        Show(Panel::None) => "Close panel  ·  Esc".into(),
        Show(Panel::Queue) => label("Play queue"),
        Show(Panel::Info) => label("Audio information"),
        Show(Panel::Lyrics) => label("Lyrics"),
        Show(Panel::Equalizer) => label("Equalizer"),
        Prev => label("Previous track"),
        Next => label("Next track"),
        Mute | Volume => label(&format!(
            "{}  ·  {}%",
            if a.prefs.muted { "Muted" } else { "Volume" },
            a.prefs.volume
        )),
        Skip(d) => format!("Seek {d:+} seconds"),
        Select(_) => "Drag to move  \u{b7}  Shift+click to play next".into(),
        SavePlaylist => label("Save entire queue"),
        ClearSearch => "Clear search".into(),
        FindTrack => label("Search queue"),
        Mini => label("Mini player"),
        Shuffle => label("Shuffle"),
        Repeat => label(["Repeat off", "Repeat track", "Repeat queue"][a.prefs.repeat as usize]),
        Segment if a.segment_end.is_some() => label("Clear A–B repeat"),
        Segment if a.segment_start.is_some() => label("Set repeat end (B)"),
        Segment => label("Set repeat start (A)"),
        PresetMenu => "Manage equalizer presets".into(),
        Speed(_) => a.prefs.keys.label(EditSpeed, "Custom speed", "  ·  "),
        Menu => "Playback options".into(),
        Move(_, d) => match d {
            0 => "Remove from queue",
            -1 => "Move up",
            _ => "Move down",
        }
        .into(),
        Eq(i) => format!("{} Hz  ·  {:+} dB", FREQ[i], a.prefs.bands[i]),
        _ => return None,
    })
}
fn timeline(p: &Paint<'_>, c: &Palette, a: &Player, r: Rect) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let y = r.top + h / 2.;
    let fraction = if a.ended {
        1.
    } else {
        (a.position() / a.duration().max(0.001)) as f32
    };
    let x = r.left + w * fraction;
    if let Some(samples) = &a.source.samples
        && !samples.peaks.is_empty()
        && a.source.duration > 0.
    {
        let count = (w / 3.).floor() as usize;
        let start = a.queue.current().map_or(0., |t| t.start);
        for i in 0..count {
            let index = |i: usize| {
                (((start + a.duration() * i as f64 / count as f64) / a.source.duration)
                    * samples.peaks.len() as f64) as usize
            };
            let lo = index(i).min(samples.peaks.len() - 1);
            let hi = index(i + 1).clamp(lo + 1, samples.peaks.len());
            let peak = samples.peaks[lo..hi].iter().copied().max().unwrap_or(0);
            let height = 2. + (h - 4.) * (peak as f32 / 32768.).sqrt();
            let px = r.left + i as f32 * 3.;
            p.fill(
                rect(px, y - height / 2., 2., height),
                1.,
                if px <= x { c.accent } else { c.disabled },
            );
        }
    } else {
        p.fill(rect(r.left, y - 2., w, 4.), 2., c.edge);
        p.fill(rect(r.left, y - 2., w * fraction, 4.), 2., c.accent);
    }
    if let Some(start) = a.segment_start {
        let at = |time: f64| r.left + w * (time / a.duration().max(0.001)).clamp(0., 1.) as f32;
        let left = at(start);
        let marker = |x| {
            p.fill(rect(x - 1., r.top, 2., h), 1., c.text);
            p.fill(rect(x - 3., r.top, 6., 4.), 1., c.text);
        };
        marker(left);
        if let Some(end) = a.segment_end {
            let right = at(end);
            marker(right);
            p.fill(rect(left, r.top, (right - left).max(1.), 2.), 1., c.text);
        }
    }
    p.fill(rect(x - 1., r.top, 2., h), 1., c.accent);
    p.dot(x, y, 4., c.accent);
    let end = video_time(a.duration());
    let end_width = p.text.width(&end, Style::Time);
    p.label(
        &video_time(a.position()),
        Style::Time,
        c.muted,
        r.left,
        r.bottom + 13.,
    );
    p.label(
        &end,
        Style::Time,
        c.muted,
        r.right - end_width,
        r.bottom + 13.,
    );
    let msg = if let Some(err) = a.error {
        err.into()
    } else if a.scrubbing() {
        video::clock(a.position(), true)
    } else if let Some((s, _)) = a.notice.filter(|(_, t)| t.elapsed().as_secs() < 3) {
        s.into()
    } else if a.hover == Some(Seek) {
        video::clock(a.cursor as f64 * a.duration(), true)
    } else if let Some(hint) = hint(a) {
        hint
    } else if let Some(start) = a.segment_start {
        match a.segment_end {
            Some(end) => format!(
                "A {}  –  B {}",
                video::clock(start, true),
                video::clock(end, true)
            ),
            None => format!("A {}  ·  Set B to repeat", video::clock(start, true)),
        }
    } else if let Some(sleep) = a.sleep {
        format!(
            "Sleep in {} min",
            sleep
                .saturating_duration_since(std::time::Instant::now())
                .as_secs()
                .div_ceil(60)
        )
    } else if a.queue.len() > 0 {
        format!("{} / {}", a.queue.index + 1, a.queue.len())
    } else {
        String::new()
    };
    let msg = shorten(&msg, w - 2. * (end_width + 12.), |s| {
        p.text.width(s, Style::Meta)
    });
    p.center(
        &msg,
        Style::Meta,
        if a.error.is_some() {
            c.warning
        } else {
            c.muted
        },
        r.left + w / 2.,
        r.bottom + 13.,
    );
}
pub(super) fn draw(
    p: &Paint<'_>,
    m: &Model<'_>,
    c: &Palette,
    a: &Player,
    resources: &mut panels::Resources,
) -> Result<()> {
    let l = Layout::new(m, a);
    p.fill(rect(0., 0., m.w, m.h), 0., c.panel);
    hero(p, c, a, &l, m.mini, resources)?;
    if m.mini {
        p.label("UltraPXL", Style::Label, c.muted, 16., 17.)
    }
    if let Some(r) = l.pane {
        p.fill(r, 0., c.title);
        let label = match a.panel {
            Panel::Queue => "Play queue",
            Panel::Info => "Audio information",
            Panel::Lyrics => "Lyrics",
            _ => "Equalizer",
        };
        p.label(label, Style::Label, c.text, r.left + 18., r.top + 20.);
        if let Some(info) = &l.info {
            info.draw(p, c);
        }
        if a.panel == Panel::Queue && a.queue.visible_count() == 0 && l.rows > 0 {
            let message = if a.queue.query().is_empty() {
                "Queue is empty"
            } else {
                "No matching tracks"
            };
            p.center(
                message,
                Style::Caption,
                c.muted,
                (r.left + r.right) * 0.5,
                (r.top + 76. + r.bottom) * 0.5,
            );
        }
        if a.panel == Panel::Lyrics && a.source.lines.is_empty() {
            p.center(
                "No lyrics found",
                Style::Body,
                c.muted,
                (r.left + r.right) / 2.,
                (r.top + r.bottom) / 2.,
            )
        }
    }
    for &(id, r) in &l.items {
        let (x, y) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
        let hot = a.hover == Some(id) || a.pressed == Some(id);
        let active = match id {
            Repeat => a.prefs.repeat != 0,
            Segment => a.segment_start.is_some(),
            Shuffle => a.queue.shuffled,
            Show(panel) => panel != Panel::None && panel == a.panel,
            Select(i) => a.queue.index == i,
            Line(i) => a.source.line() == Some(i),
            _ => false,
        };
        let ink = if active || hot { c.accent } else { c.text };
        if (hot || active) && !matches!(id, Seek | Toggle | Volume) {
            p.fill(r, 6., if hot { c.hover } else { c.pressed })
        }
        if a.focus == Some(id) {
            p.border(r, 6., c.accent, 1.5)
        }
        let center = |s: &str| p.center(s, Style::Label, ink, x, y);
        let icon = |s: &str| p.center(s, Style::Icon, ink, x, y);
        match id {
            Seek => timeline(p, c, a, r),
            Toggle => {
                p.dot(x, y, if hot { 23. } else { 21. }, c.accent);
                p.center(
                    if a.ended {
                        "\u{e72c}"
                    } else if a.paused || !a.ready {
                        "\u{e768}"
                    } else {
                        "\u{e769}"
                    },
                    Style::Icon,
                    c.on_accent,
                    x,
                    y,
                );
            }
            Prev => icon("\u{e892}"),
            Next => icon("\u{e893}"),
            Shuffle => icon("\u{e8b1}"),
            Segment => center("A–B"),
            Repeat => icon(if a.prefs.repeat == 1 {
                "\u{e8ed}"
            } else {
                "\u{e8ee}"
            }),
            Skip(s) => {
                let d = s.signum() as f32;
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
                p.center(&s.abs().to_string(), Style::Meta, ink, x, y + 1.);
            }
            Mute => icon(if a.prefs.muted {
                "\u{e74f}"
            } else if a.prefs.volume < 34 {
                "\u{e993}"
            } else if a.prefs.volume < 67 {
                "\u{e994}"
            } else {
                "\u{e995}"
            }),
            Volume => {
                let level = a.prefs.volume as f32 / 200.;
                let x = r.left + (r.right - r.left) * level;
                let color = if a.prefs.muted {
                    c.disabled
                } else if level > 0.5 {
                    c.boost
                } else {
                    c.accent
                };
                p.fill(rect(r.left, y - 2., r.right - r.left, 4.), 2., c.edge);
                p.fill(rect(r.left, y - 2., x - r.left, 4.), 2., color);
                p.fill(rect((r.left + r.right) / 2., y - 4., 1., 8.), 0., c.muted);
                p.dot(x, y, 5., color);
            }
            Mini => icon(if m.mini { "\u{e73f}" } else { "\u{e8a7}" }),
            Menu => icons::glyph(p, Button::Menu, x, y, ink, c.panel, m)?,
            Speed(_) => center(&format!("{}×", a.prefs.rate as f32 / 100.)),
            Show(Panel::None) => icon("\u{e711}"),
            Show(Panel::Queue) => center("Queue"),
            Show(Panel::Info) => center("Info"),
            Show(Panel::Lyrics) => center("Lyrics"),
            Show(Panel::Equalizer) => center("Equalizer"),
            SavePlaylist => center("Save"),
            FindTrack => queue::field(p, c, a, r),
            ClearSearch => icon("\u{e711}"),
            Add(_) => center("+ Add track"),
            Select(i) => queue::row(p, c, a, r, i, ink),
            Move(_, d) => p.center(
                match d {
                    -1 => "↑",
                    1 => "↓",
                    _ => "×",
                },
                Style::Body,
                ink,
                x,
                y,
            ),
            Line(i) => text(
                p,
                &a.source.lines[i].1,
                Style::Body,
                ink,
                r.left + 8.,
                y,
                r.right - r.left - 16.,
            ),
            PresetMenu => center("Presets"),
            Preset(_) => center("Reset"),
            Eq(i) => {
                let b = a.prefs.bands[i];
                let h = r.bottom - r.top - 16.;
                let cy = y - h * b as f32 / 24.;
                p.fill(rect(x - 2., y - h / 2., 4., h), 2., c.edge);
                p.fill(rect(x - 2., cy.min(y), 4., (cy - y).abs()), 2., c.accent);
                p.dot(x, cy, 5., c.accent);
                p.center(&format!("{b:+}"), Style::Meta, ink, x, r.top - 9.);
                let f = FREQ[i];
                p.center(
                    &if f >= 1000 {
                        format!("{}k", f / 1000)
                    } else {
                        f.to_string()
                    },
                    Style::Meta,
                    c.muted,
                    x,
                    r.bottom + 9.,
                );
            }
            _ => {}
        }
    }
    Ok(())
}

#[test]
fn hints_follow_audio_shortcuts_and_keep_the_fixed_play_key() {
    let mut a = Player::open(
        0,
        "song.mp3".into(),
        Default::default(),
        Default::default(),
        vec!["song.mp3".into()],
    );
    a.focus = Some(Toggle);
    a.paused = true;
    assert_eq!(hint(&a).as_deref(), Some("Play  ·  Space or K"));
    a.prefs.keys = crate::commands::audio::keys::Keys::parse("play=Y;eq=Ctrl+G");
    assert_eq!(hint(&a).as_deref(), Some("Play  ·  Space or Y"));
    a.focus = Some(Show(Panel::Equalizer));
    assert_eq!(hint(&a).as_deref(), Some("Equalizer  ·  Ctrl+G"));
    a.focus = Some(Show(Panel::None));
    assert_eq!(hint(&a).as_deref(), Some("Close panel  ·  Esc"));
    a.panel = Panel::Equalizer;
    a.act(Show(Panel::None));
    assert_eq!(a.panel, Panel::None);
}
