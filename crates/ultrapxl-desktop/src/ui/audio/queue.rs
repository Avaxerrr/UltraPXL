use super::*;

// Only materialize controls for on-screen rows. All actions carry positions
// in playback order, never offsets into a filtered list.
pub(super) fn layout(
    a: &Player,
    r: Rect,
    compact: bool,
    add: &mut impl FnMut(Action, f32, f32, f32, f32),
) -> usize {
    let size = r.right - r.left;
    let query = !a.queue.query().is_empty();
    let clear = if query { 32. } else { 0. };
    add(SavePlaylist, r.right - 172., r.top + 20., 54., 30.);
    add(Add(false), r.right - 93., r.top + 20., 94., 30.);
    add(
        FindTrack,
        r.left + (size - clear) / 2.,
        r.top + 55.,
        size - 20. - clear,
        28.,
    );
    if query {
        add(ClearSearch, r.right - 24., r.top + 55., 28., 28.);
    }
    let line = if compact { 28. } else { 36. };
    let rows = ((r.bottom - r.top - 76.) / line).floor().max(0.) as usize;
    let count = a.queue.visible_count();
    let start = a.offset.min(count.saturating_sub(rows));
    for (row, visible) in (start..count).take(rows).enumerate() {
        let Some(i) = a.queue.visible_at(visible) else {
            break;
        };
        let cy = r.top + 76. + (row as f32 + 0.5) * line;
        let buttons = if query { 40. } else { 98. };
        add(
            Select(i),
            r.left + (size - buttons) / 2.,
            cy,
            size - buttons - 16.,
            line - 2.,
        );
        if !query {
            if i > 0 {
                add(Move(i, -1), r.right - 81., cy, 28., line - 2.);
            }
            if i + 1 < count {
                add(Move(i, 1), r.right - 52., cy, 28., line - 2.);
            }
        }
        if i != a.queue.index {
            add(Move(i, 0), r.right - 23., cy, 28., line - 2.);
        }
    }
    rows
}

pub(super) fn field(p: &Paint<'_>, c: &Palette, a: &Player, r: Rect, outline: bool) {
    let y = (r.top + r.bottom) / 2.;
    let focused = a.focus == Some(FindTrack);
    if !focused && !outline {
        p.border(r, 6., c.edge, 1.);
    }
    p.center("\u{e721}", Style::Icon, c.muted, r.left + 17., y);
    let count = if a.queue.query().is_empty() {
        a.queue.len().to_string()
    } else {
        format!("{} / {}", a.queue.visible_count(), a.queue.len())
    };
    let right = r.right - 10. - p.text.width(&count, Style::Meta);
    p.label(&count, Style::Meta, c.muted, right, y);
    let x = r.left + 34.;
    let width = right - x - 10.;
    let query = a.queue.query();
    if query.is_empty() {
        text(
            p,
            &a.prefs.keys.label(FindTrack, "Search queue", "   "),
            Style::Caption,
            c.muted,
            x + 3.,
            y,
            width - 3.,
        );
    } else {
        // Keep the typing end in view even in the narrowest panel.
        let mut start = 0;
        let mut end = query.len();
        while start < end {
            let mid = query.floor_char_boundary((start + end) / 2);
            if p.text.width(&query[mid..], Style::Caption) > width - 4. {
                start = query.ceil_char_boundary(mid + 1);
            } else {
                end = mid;
            }
        }
        let slice = &query[start..];
        let length = p.text.width(slice, Style::Caption);
        let selected = focused && a.queue.query_selected();
        if selected {
            p.fill(rect(x - 1., y - 10., length + 2., 20.), 2., c.accent);
        } else if focused {
            p.fill(rect(x + length + 2., y - 8., 1., 16.), 0., c.accent);
        }
        p.label(
            slice,
            Style::Caption,
            if selected { c.on_accent } else { c.text },
            x,
            y,
        );
    }
    if focused && query.is_empty() {
        p.fill(rect(x, y - 8., 1., 16.), 0., c.accent);
    }
}

pub(super) fn row(p: &Paint<'_>, c: &Palette, a: &Player, r: Rect, i: usize, ink: u32) {
    let Some(t) = a.queue.get(i) else {
        return;
    };
    let active = a.queue.index == i;
    let y = (r.top + r.bottom) * 0.5;
    let gutter = if a.queue.len() >= 1000 { 50. } else { 36. };
    p.center(
        &(i + 1).to_string(),
        Style::Meta,
        if active || a.hover == Some(Select(i)) || a.pressed == Some(Select(i)) {
            ink
        } else {
            c.muted
        },
        r.left + gutter / 2.,
        y,
    );
    let title = if active { a.title() } else { t.label() };
    let label = if t.artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title}  \u{b7}  {}", t.artist)
    };
    text(
        p,
        &label,
        Style::Caption,
        ink,
        r.left + gutter,
        y,
        r.right - r.left - gutter - 6.,
    );
    if let Some(Select(source)) = a.pressed
        && a.hover == Some(Select(i))
        && source != i
    {
        let edge = if source < i {
            r.bottom + 1.
        } else {
            r.top - 1.
        };
        p.fill(rect(r.left, edge - 1., r.right - r.left, 2.), 1., c.accent);
    }
}

#[test]
fn filtered_queue_only_materializes_visible_rows_at_real_positions() {
    // Opening a nonexistent playlist never starts the audio deck.
    let mut p = Player::open(
        0,
        "missing.cue".into(),
        Default::default(),
        Default::default(),
        vec![],
    );
    for i in 0..1000 {
        let name = if i % 2 == 0 { "even" } else { "odd" };
        p.queue.add(
            crate::runtime::audio::Track::file(format!("{name}{i}.mp3").into()),
            false,
        );
    }
    p.queue.search("odd".into());
    p.offset = 998;
    let mut ids = vec![];
    let r = rect(0., 0., 326., 240.);
    let rows = layout(&p, r, false, &mut |id, _, _, _, _| ids.push(id));
    assert_eq!(rows, 4);
    assert!(ids.contains(&ClearSearch));
    assert!(ids.contains(&Select(993)));
    assert!(ids.contains(&Select(999)));
    assert!(!ids.contains(&Select(996)));
    assert!(ids.len() <= 4 + 2 * rows);
}
