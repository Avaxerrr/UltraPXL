use super::*;

fn model() -> Model<'static> {
    Model {
        linear: None,
        reference: None,
        probe: None,
        histogram: None,
        checkerboard: false,
        info: false,
        offset: 0,
        strip: false,
        tiles: &[],
        rows: &[],
        note: None,
        w: 800.,
        h: 480.,
        dark: false,
        fullscreen: false,
        chrome: true,
        maximized: false,
        title: "test.png",
        position: "2 / 3",
        details: "800 × 480",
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
        ("Drop an image here or choose Open image", Style::Body, 320.),
        ("Open image", Style::Label, 110.),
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
fn system_palette_changes_the_canvas_without_changing_the_saved_theme() {
    let mut m = model();
    let mut contrast = Palette::new(true);
    contrast.panel = 0x102030;
    m.contrast = Some(Contrast(contrast));
    assert_eq!(background(&m), draw::color(0x102030, false));
    assert!(!m.dark);
}
