use ultrapxl_core::Viewport;

fn viewport() -> Viewport {
    let mut view = Viewport::default();
    view.set_image(4000, 2000);
    view.resize(800.0, 600.0);
    view
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

#[test]
fn fit_preserves_bounds_across_aspect_ratios_and_rotations() {
    for width in [1, 17, 800, 8193, 32768] {
        for height in [1, 65, 600, 2160, 30000] {
            let mut view = viewport();
            view.set_image(width, height);
            for turns in 0..4 {
                assert!(view.is_fit());
                assert!(view.scale() > 0.0 && view.scale() <= 1.0);
                let (w, h) = if turns % 2 == 0 {
                    (width, height)
                } else {
                    (height, width)
                };
                let w = w as f32 * view.scale();
                let h = h as f32 * view.scale();
                assert!(w <= 800.001 && h <= 600.001);
                assert!(w > 799.999 || h > 599.999 || view.scale() == 1.0);
                assert_eq!(view.center(), (400.0, 300.0));
                view.rotate(true);
            }
            assert_eq!(view.turns(), 0);
        }
    }
}

#[test]
fn zoom_keeps_the_same_pixel_under_the_cursor_when_unclamped() {
    let mut view = viewport();
    view.actual();
    view.pan(30.0, -40.0);
    let (cx, cy) = view.center();
    let (x, y) = (125.0, 215.0);
    view.zoom_at(1.37, x, y);
    let (new_x, new_y) = view.center();
    close((x - new_x) / view.scale(), x - cx);
    close((y - new_y) / view.scale(), y - cy);
    view.zoom_at(1.0 / 1.37, x, y);
    close(view.center().0, cx);
    close(view.center().1, cy);
    close(view.scale(), 1.0);
}

#[test]
fn panning_clamps_at_edges_and_centers_the_short_axis() {
    let mut view = viewport();
    view.set_image(1000, 500);
    view.actual();
    view.pan(1000.0, -300.0);
    assert_eq!(view.center(), (500.0, 300.0));
    view.pan(-1000.0, 20.0);
    assert_eq!(view.center(), (300.0, 300.0));
    view.fit();
    assert_eq!(view.center(), (400.0, 300.0));
}

#[test]
fn resize_and_rotate_keep_the_manual_focus_point() {
    let mut view = viewport();
    view.actual();
    view.pan(200.0, -90.0);
    view.resize(1000.0, 800.0);
    assert_eq!(view.scale(), 1.0);
    assert_eq!(view.center(), (700.0, 310.0));
    view.rotate(true);
    assert_eq!(view.center(), (590.0, 600.0));
    view.rotate(false);
    assert_eq!(view.center(), (700.0, 310.0));
    view.rotate(false);
    view.set_image(100, 200);
    assert_eq!(view.turns(), 0);
    assert_eq!(view.scale(), 1.0);
    assert!(view.is_fit());
}

#[test]
fn extreme_zoom_and_minimized_canvas_are_finite() {
    let mut view = viewport();
    view.resize(0.0, 0.0);
    assert!(view.scale().is_finite() && view.scale() > 0.0);
    view.resize(800.0, 600.0);
    view.zoom_at(f32::MAX, 250.0, 400.0);
    assert_eq!(view.scale(), 64.0);
    view.zoom_at(1e-10, 250.0, 400.0);
    assert_eq!(view.scale(), 0.01);
    view.zoom_at(f32::NAN, 100.0, 100.0);
    view.pan(f32::NAN, f32::INFINITY);
    assert_eq!(view.center(), (400.0, 300.0));
}
