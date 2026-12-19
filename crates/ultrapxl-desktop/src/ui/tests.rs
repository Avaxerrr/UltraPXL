use super::*;

fn model() -> Model<'static> {
    Model {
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
