use super::*;

fn model() -> Model<'static> {
    Model {
        video: None,
        audio: None,
        mini: false,
        linear: None,
        reference: None,
        probe: None,
        histogram: None,
        checkerboard: false,
        info: false,
        location: None,
        offset: 0,
        strip: false,
        tiles: &[],
        rows: &[],
        note: None,
        note_is_error: false,
        w: 800.,
        h: 480.,
        dark: false,
        fullscreen: false,
        chrome: true,
        maximized: false,
        title: "test.png",
        position: "2 / 3",
        details: "800 × 480",
        file_size: "1.2 MB",
        memory: "",
        hovered_tile: None,
        zoom: "Fit",
        can_zoom_out: false,
        empty: false,
        error: None,
        loading: false,
        has_image: true,
        playing: false,
        can_prev: true,
        can_next: true,
        focus: None,
        contrast: None,
        hover: None,
        pressed: None,
    }
}

#[test]
fn location_wraps_without_losing_non_ascii_folders_or_scroll_range() {
    let path = std::path::Path::new(
        r"C:\Users\Photos\旅行\📷\A very long folder name for the camera samples",
    );
    let mut m = Model {
        w: 360.,
        h: 190.,
        info: true,
        location: Some(path),
        ..model()
    };
    let info = m.information();
    assert_eq!(info.location.concat(), path.to_string_lossy());
    assert!(info.limit() > 0);
    m.w = 800.;
    m.h = 480.;
    assert_eq!(m.info_limit(), 0);
}

#[test]
fn info_thumb_scales_with_the_visible_rows_and_reaches_both_ends() {
    let rows = vec![("Key", String::new()); 48];
    let mut m = Model {
        info: true,
        rows: &rows,
        ..model()
    };
    let first = m.information().thumb().unwrap();
    assert_eq!(first.top, TITLE_HEIGHT + 45.);
    m.offset = usize::MAX;
    let last = m.information().thumb().unwrap();
    assert!((last.bottom - (m.h - layout::FOOTER - 5.)).abs() < 0.01);
    m.strip = true;
    let shorter = m.information().thumb().unwrap();
    assert!(shorter.bottom - shorter.top < first.bottom - first.top);
    m.rows = &rows[..2];
    assert!(m.information().thumb().is_none());
}

#[test]
fn hit_testing_matches_each_visible_control() {
    for w in [360., 399., 400., 449., 450., 551., 552., 560., 800., 2560.] {
        for fullscreen in [true, false] {
            let m = Model {
                w,
                h: 300.,
                fullscreen,
                ..model()
            };
            let l = Layout::new(&m);
            for button in &l.controls {
                let b = button.bounds;
                assert!(b.left >= 0. && b.right <= w && b.top >= 0. && b.bottom <= m.h);
                assert_eq!(
                    hit(&m, (b.left + b.right) / 2., (b.top + b.bottom) / 2.),
                    button.enabled.then_some(button.id)
                );
            }
            for id in [Button::Previous, Button::Next, Button::Zoom, Button::Menu] {
                assert!(l.controls.iter().any(|b| b.id == id));
            }
        }
    }
}

#[test]
fn zoom_out_stops_accepting_clicks_at_fit() {
    let mut m = model();
    let layout = Layout::new(&m);
    let minus = layout
        .controls
        .iter()
        .find(|b| b.id == Button::ZoomOut)
        .unwrap();
    let x = (minus.bounds.left + minus.bounds.right) / 2.;
    let y = (minus.bounds.top + minus.bounds.bottom) / 2.;
    assert_eq!(hit(&m, x, y), None);
    m.can_zoom_out = true;
    assert_eq!(hit(&m, x, y), Some(Button::ZoomOut));
}

#[test]
fn changing_files_disables_file_actions_but_keeps_next_enabled() {
    let m = Model {
        loading: true,
        ..model()
    };
    let l = Layout::new(&m);
    let enabled = |id| l.controls.iter().any(|b| b.id == id && b.enabled);
    assert!(!enabled(Button::Delete));
    assert!(enabled(Button::Next));
}

#[test]
fn fullscreen_can_hide_all_controls_without_rescaling_the_photo() {
    let m = Model {
        fullscreen: true,
        chrome: false,
        ..model()
    };
    assert!(Layout::new(&m).controls.is_empty());
    assert_eq!(canvas(m.w, m.h, m.fullscreen), (0., 0., m.w, m.h));
}

#[test]
fn empty_and_failed_files_offer_primary_actions() {
    let mut m = Model {
        empty: true,
        has_image: false,
        ..model()
    };
    for id in [Button::Open, Button::Retry] {
        let l = Layout::new(&m);
        let b = l.controls.iter().find(|b| b.id == id).unwrap().bounds;
        assert_eq!(hit(&m, m.w / 2., (b.top + b.bottom) / 2.), Some(id));
        m.empty = false;
        m.error = Some("Access denied");
    }
}

#[test]
fn filename_keeps_extension_and_unicode() {
    assert_eq!(
        shorten("🌄十二三四五六七八九.png", 9., |s| s.chars().count()
            as f32),
        "🌄十二三….png"
    );
}

#[test]
fn directwrite_measures_actual_labels_for_the_smallest_layout() {
    let text = Text::new().unwrap();
    for (label, style, available) in [
        ("UltraPXL", Style::Label, 84.),
        ("Drop a photo, video or audio file here", Style::Body, 320.),
        ("Open file", Style::Label, 110.),
        ("1600%", Style::Label, 58.),
    ] {
        let width = text.width(label, style);
        assert!(
            width > 0. && width < available,
            "{label} measured {width} DIPs"
        );
    }
}

#[test]
fn tab_and_backtab_visit_every_enabled_control_once() {
    for mut m in [
        model(),
        Model { w: 360., ..model() },
        Model {
            fullscreen: true,
            ..model()
        },
        Model {
            loading: true,
            ..model()
        },
        Model {
            error: Some("Missing file"),
            ..model()
        },
        Model {
            empty: true,
            has_image: false,
            ..model()
        },
    ] {
        let layout = Layout::new(&m);
        let mut forward = Vec::new();
        for _ in layout.controls.iter().filter(|c| c.enabled) {
            let id = m.tab_target(false).unwrap();
            assert!(!forward.contains(&id));
            assert!(!m.control_label(id).is_empty());
            m.focus = Some(id);
            assert_eq!(m.enabled_focus(), Some(id));
            forward.push(id);
        }
        assert_eq!(m.tab_target(false), forward.first().copied());
        m.focus = None;
        for &id in forward.iter().rev() {
            m.focus = m.tab_target(true);
            assert_eq!(m.focus, Some(id));
        }
        for disabled in layout.controls.iter().filter(|c| !c.enabled) {
            m.focus = Some(disabled.id);
            assert!(m.enabled_focus().is_none());
        }
    }
}

#[test]
fn control_names_and_focus_follow_live_state() {
    let mut m = model();
    m.focus = Some(Button::Delete);
    assert_eq!(m.enabled_focus(), Some(Button::Delete));
    m.loading = true;
    assert_eq!(m.enabled_focus(), None);
    m.loading = false;
    m.w = 360.;
    assert_eq!(m.enabled_focus(), None);
    m.maximized = true;
    m.playing = true;
    m.fullscreen = true;
    assert_eq!(m.control_label(Button::Maximize), "Restore");
    assert_eq!(m.control_label(Button::Play), "Stop slideshow");
    assert_eq!(m.control_label(Button::Fullscreen), "Exit fullscreen");
}

#[test]
fn viewer_labels_keep_contrast_on_both_themes() {
    let luminance = |rgb| {
        let c = draw::color(rgb, true);
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    };
    let check = |fg, bg| {
        let a = luminance(fg);
        let b = luminance(bg);
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(ratio >= 4.5, "{fg:06x} on {bg:06x} has contrast {ratio}");
    };
    for dark in [false, true] {
        let c = Palette::new(dark);
        for surface in [c.title, c.panel] {
            for ink in [c.text, c.muted, c.accent, c.warning] {
                check(ink, surface);
            }
        }
        check(c.on_accent, c.accent);
    }
}

#[test]
fn system_palette_changes_the_canvas_without_changing_the_saved_theme() {
    let mut m = model();
    let mut contrast = Palette::new(true);
    contrast.panel = 0x102030;
    m.contrast = Some(Contrast(contrast));
    assert_eq!(background(&m), draw::color(0x102030, false));
    assert!(!m.dark);
}

#[test]
fn photo_actions_and_arrows_track_the_visible_canvas() {
    use Button::*;
    for width in [
        360., 439., 440., 479., 480., 519., 520., 559., 560., 619., 620., 760., 1280., 2560.,
    ] {
        for (strip, info) in [(false, false), (true, false), (false, true), (true, true)] {
            let m = Model {
                w: width,
                h: 300.,
                strip,
                info,
                ..model()
            };
            let l = Layout::new(&m);
            let bounds = |id| l.controls.iter().find(|b| b.id == id).unwrap().bounds;
            let (_, top, w, h) = m.canvas();
            assert_eq!(
                top + h,
                l.status.unwrap().top - if strip { 64. } else { 0. }
            );
            assert_eq!(hit(&m, 26., top + h / 2.), Some(Previous));
            assert_eq!(hit(&m, w - 26., top + h / 2.), Some(Next));
            assert_eq!(hit(&m, w / 2., top + h / 2.), None);
            if info {
                assert_eq!(hit(&m, width - 26., top + h / 2.), None);
            }
            for id in [Strip, Details, Zoom, Fullscreen] {
                assert!(bounds(id).top >= l.status.unwrap().top);
            }
            if width >= 620. {
                for id in [Left, Right, Delete] {
                    assert!(bounds(id).bottom <= TITLE_HEIGHT);
                }
            }
            for (i, first) in l.controls.iter().enumerate() {
                for other in &l.controls[..i] {
                    let (a, b) = (first.bounds, other.bounds);
                    assert!(
                        a.left >= b.right
                            || a.right <= b.left
                            || a.bottom <= b.top
                            || a.top >= b.bottom,
                        "overlap at {width}: {:?} {:?}",
                        first.id,
                        other.id
                    );
                }
            }
        }
    }
}

#[test]
fn hidden_arrows_leave_the_canvas_interactive_and_windowed_footer_available() {
    let mut m = Model {
        can_prev: false,
        ..model()
    };
    let mid = m.canvas().1 + m.canvas().3 * 0.5;
    assert_eq!(hit(&m, 26., mid), None);
    assert_eq!(hit(&m, m.w - 26., mid), Some(Button::Next));
    m.chrome = false;
    assert_eq!(hit(&m, m.w - 26., mid), None);
    assert_eq!(hit(&m, 26., m.h - 21.), Some(Button::Strip));
    assert_eq!(hit(&m, 62., m.h - 21.), Some(Button::Details));
    assert_eq!(hit(&m, m.w - 26., m.h - 21.), Some(Button::Fullscreen));
    assert!(
        !Layout::new(&m)
            .controls
            .iter()
            .any(|b| matches!(b.id, Button::Previous | Button::Next))
    );
}

#[test]
fn only_the_targeted_side_arrow_is_drawn() {
    use Button::*;
    for fullscreen in [false, true] {
        let mut m = Model {
            fullscreen,
            ..model()
        };
        let layout = Layout::new(&m);
        let shown = |m: &Model<'_>| {
            layout
                .controls
                .iter()
                .filter(|b| matches!(b.id, Previous | Next) && b.visible(m))
                .map(|b| b.id)
                .collect::<Vec<_>>()
        };
        let (_, top, width, h) = m.canvas();
        assert!(shown(&m).is_empty());
        for (x, id) in [(26., Previous), (width - 26., Next)] {
            m.hover = hit(&m, x, top + h / 2.);
            assert_eq!(shown(&m), [id]);
            m.hover = hit(&m, width / 2., top + h / 2.);
            assert!(shown(&m).is_empty());
            m.focus = Some(id);
            assert_eq!(shown(&m), [id]);
            m.focus = None;
        }
    }
}

#[test]
fn both_builtin_themes_have_a_neutral_surround() {
    let mut m = model();
    for dark in [false, true] {
        m.dark = dark;
        let p = Palette::new(dark);
        for color in [
            p.title, p.panel, p.text, p.muted, p.disabled, p.hover, p.pressed, p.edge,
        ] {
            let [_, r, g, b] = color.to_be_bytes();
            assert_eq!([r, g, b], [r; 3]);
        }
        let [_, r, g, b] = p.accent.to_be_bytes();
        assert!(b > g && g > r, "active controls keep the blue accent");
        let canvas = background(&m);
        assert_eq!(canvas.r, canvas.g);
        assert_eq!(canvas.g, canvas.b);
        if dark {
            assert!(p.title > 0x202020 && p.title < p.panel);
            assert!(canvas.r > draw::color(p.panel, false).r && canvas.r < 0.2);
        }
    }
}

#[test]
fn movie_transport_fits_each_width_and_leaves_fullscreen_clear() {
    use Button::*;
    let status = crate::viewer::VideoStatus {
        duration: 30.,
        ready: true,
        ..Default::default()
    };
    for width in 360..=1000 {
        let mut m = Model {
            video: Some(&status),
            has_image: false,
            w: width as f32,
            h: 300.,
            ..model()
        };
        for fullscreen in [false, true] {
            m.fullscreen = fullscreen;
            let controls = Layout::new(&m).controls;
            for (i, c) in controls.iter().enumerate() {
                let a = c.bounds;
                assert!(a.left >= 0. && a.right <= m.w && a.top >= 0. && a.bottom <= m.h);
                for other in &controls[..i] {
                    let b = other.bounds;
                    assert!(
                        a.left >= b.right
                            || a.right <= b.left
                            || a.bottom <= b.top
                            || a.top >= b.bottom,
                        "{width} {:?} {:?}",
                        c.id,
                        other.id
                    );
                }
            }
            assert_eq!(hit(&m, m.w / 2., m.h - 28.), Some(Transport));
            assert_eq!(m.slider(Seek, m.w / 2.), Some(0.5));
            assert_eq!(m.slider(Seek, m.w), Some(1.));
            assert_eq!(m.slider(Seek, 0.), Some(0.));
        }
        m.chrome = false;
        assert_eq!(m.canvas(), (0., 0., m.w, m.h));
        assert!(Layout::new(&m).controls.is_empty());
    }
}

#[test]
fn listening_controls_remain_separate_and_reachable() {
    use crate::commands::audio::{Action, Panel};
    use crate::viewer::audio::Player;
    let mut player = Player::open(
        0,
        "song.mp3".into(),
        Default::default(),
        Default::default(),
        vec!["song.mp3".into()],
    );
    for panel in [
        Panel::None,
        Panel::Equalizer,
        Panel::Lyrics,
        Panel::Queue,
        Panel::Info,
    ] {
        player.panel = panel;
        for (w, h) in [
            (360., 300.),
            (440., 300.),
            (480., 270.),
            (590., 360.),
            (620., 510.),
            (730., 480.),
            (829., 300.),
            (830., 300.),
            (850., 460.),
            (1080., 640.),
            (1500., 960.),
        ] {
            let m = Model {
                w,
                h,
                location: Some(std::path::Path::new(r"C:\Music\Album")),
                mini: h < 300.,
                fullscreen: h < 300.,
                ..model()
            };
            let layout = audio::Layout::new(&m, &player);
            // Tab resolves the focused action to its first matching control.
            // A duplicate would send focus back to the start of a panel.
            for (i, (id, _)) in layout.items.iter().enumerate() {
                assert!(
                    !layout.items[..i].iter().any(|(earlier, _)| earlier == id),
                    "duplicate tab target {id:?} in {panel:?} at {w}x{h}"
                );
            }
            if panel == Panel::Info && !m.mini {
                assert_eq!(
                    layout.info.as_ref().unwrap().location.concat(),
                    r"C:\Music\Album"
                );
            }
            let present = |action| layout.items.iter().any(|(id, _)| *id == action);
            assert_eq!(present(Action::Segment), w >= 830.);
            assert_eq!(
                present(Action::PresetMenu),
                panel == Panel::Equalizer && !m.mini
            );
            assert_eq!(present(Action::FindTrack), panel == Panel::Queue && !m.mini);
            assert_eq!(
                present(Action::SavePlaylist),
                panel == Panel::Queue && !m.mini
            );
            for (i, &(id, r)) in layout.items.iter().enumerate() {
                assert!(
                    r.left >= 0. && r.right <= w && r.top >= 0. && r.bottom <= h,
                    "{w} {h} {panel:?} {id:?}"
                );
                for &(other, s) in layout.items.iter().skip(i + 1) {
                    assert!(
                        r.right <= s.left
                            || s.right <= r.left
                            || r.bottom <= s.top
                            || s.bottom <= r.top,
                        "{w} {h} {panel:?} {id:?} {other:?}"
                    );
                }
                assert_eq!(
                    layout.hit((r.left + r.right) / 2., (r.top + r.bottom) / 2.),
                    Some(id)
                );
            }
            for action in [
                Action::Toggle,
                Action::Next,
                Action::Prev,
                Action::Menu,
                Action::Seek,
                Action::Mute,
            ] {
                assert!(layout.items.iter().any(|(a, _)| *a == action))
            }
        }
    }
}

#[test]
fn highlighted_controls_keep_readable_ink_and_scrollbar_states() {
    for dark in [true, false] {
        let mut p = Palette::new(dark);
        assert_eq!(p.on_surface(p.hover, p.text), p.text);
        assert_eq!(p.volume_ink(110, false), p.boost);
        assert_eq!(p.volume_ink(180, true), p.disabled);
        assert_eq!(p.scroll_thumb(true, true), (3, p.accent));
        assert_eq!(p.scroll_thumb(false, false), (2, p.disabled));
        p.hover = p.accent;
        p.pressed = p.accent;
        assert_eq!(p.on_surface(p.hover, p.accent), p.on_accent);
        assert_eq!(p.on_surface(p.pressed, p.text), p.on_accent);
        assert_eq!(p.scroll_thumb(false, false), (2, p.muted));
    }
    assert_eq!(media_clock(3661.125, true), "1:01:01.125");
}
