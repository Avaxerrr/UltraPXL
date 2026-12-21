use super::*;
use std::{ptr::null_mut, time::Duration};

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("ultrapxl-image/tests/fixtures")
        .join(name)
}

fn settle(v: &mut Viewer) {
    for _ in 0..10 {
        if !v.loading && !v.gallery.is_scanning() {
            return;
        }
        let msg = v.workers.wait_event();
        v.accept(msg);
    }
    panic!("pending viewer work");
}

#[test]
fn path_to_worker_to_view_with_early_navigation() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(1200, 800, 144, false);
    v.open(sample("grid.bmp"));
    v.navigate(1);
    settle(&mut v);
    let next = v.file().unwrap();
    assert_eq!(next.0, sample("grid.gif"));
    assert_eq!((next.1.image.width, next.1.image.height), (3, 2));
    assert!(v.view.is_fit());
    v.view.rotate(true);
    v.navigate(-1);
    assert!(
        v.file().is_none(),
        "an old frame cannot be copied or deleted"
    );
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, sample("grid.bmp"));
    assert_eq!(v.view.turns(), 0);
}

#[test]
fn minimize_during_open_suppresses_late_prediction_and_preserves_selected_photo() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.gif"));
    v.set_minimized(true);
    settle(&mut v);
    assert!(v.predicted_neighbor().is_none());
    let (_, shown, _) = v.file().unwrap();
    v.set_minimized(false);
    assert!(Arc::ptr_eq(&shown, &v.file().unwrap().1));
    assert_eq!(v.predicted_neighbor(), Some(sample("grid.jpeg").as_path()));
    // A reverse tap arriving before the first paint overrides forward prediction.
    assert!(!v.step(-1, false, Instant::now()));
    assert_eq!(v.predicted_neighbor(), Some(sample("grid.bmp").as_path()));
}

#[test]
fn resize_restores_fit_label_and_zoom_out_availability() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(800, 600, 96, false);
    v.view.set_image(4000, 2000);
    v.zoom(1.25, None);
    assert_eq!(v.model().zoom, "25%");
    assert!(v.model().can_zoom_out);
    v.resize(2400, 1800, 96, false);
    assert_eq!(v.model().zoom, "Fit");
    assert!(!v.model().can_zoom_out);
}

#[test]
fn stale_error_and_listing_cannot_replace_a_revisited_photo() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.png"));
    let first = v.gallery.generation();
    v.open(sample("grid.jpeg"));
    v.open(sample("grid.png"));
    settle(&mut v);
    let (_, photo, _) = v.file().unwrap();
    let count = v.gallery.len();
    v.accept(Event::Loaded(first, Err("too late".into())));
    v.accept(Event::Listed(1, vec![]));
    assert!(Arc::ptr_eq(&photo, &v.file().unwrap().1));
    assert_eq!(v.gallery.len(), count);
    assert!(v.error.is_none());
}

#[test]
fn rapid_jumps_keep_the_latest_frame_and_the_next_discrete_tap() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    for _ in 0..128 {
        v.navigate(isize::MAX);
        v.navigate(isize::MIN);
    }
    v.navigate(isize::MAX);
    assert!(!v.step(-1, false, Instant::now()));
    settle(&mut v);
    assert_eq!(v.gallery.index(), Some(v.gallery.len() - 1));
    let previous = v.gallery.neighbor(-1).unwrap().to_owned();
    assert!(v.can_interact());
    assert!(v.did_paint(Instant::now()));
    assert!(v.advance_pending());
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, previous);
}

#[test]
fn missing_file_keeps_folder_navigation_usable() {
    let mut v = Viewer::new(null_mut(), true);
    v.open(sample("unavailable.jpg"));
    settle(&mut v);
    assert!(v.error.is_some());
    assert!(v.file().is_none());
    v.navigate(isize::MIN);
    settle(&mut v);
    assert!(v.error.is_none());
    assert!(v.file().is_some());
}

#[test]
fn held_arrows_wait_for_presentation_and_do_not_build_a_backlog() {
    let mut v = Viewer::new(null_mut(), false);
    let mut now = Instant::now();
    v.open(sample("grid.bmp"));
    settle(&mut v);
    let n = v.gallery.len();
    assert!(n >= 5);
    for index in (0..n).chain((0..n - 1).rev()) {
        let dir = if index == n - 1 || v.direction == -1 {
            -1
        } else {
            1
        };
        assert_eq!(v.gallery.index(), Some(index));
        // A repeat during a slow decode cannot invalidate the pending frame.
        for _ in 0..20 {
            now += Duration::from_millis(33);
            assert!(!v.step(dir, true, now));
        }
        settle(&mut v);
        // The decode completed, but WM_PAINT hasn't drawn it.
        assert!(!v.step(dir, true, now));
        assert!(!v.did_paint(now));
        assert!(!v.step(dir, true, now + Duration::from_millis(20)));
        assert!(!v.advance_pending());
        now += Duration::from_millis(70);
        if dir == -1 && index == 0 {
            break;
        }
        assert!(v.step(dir, true, now));
        assert!(
            !v.did_paint(now),
            "a loading placeholder must not advance navigation"
        );
        assert!(!v.advance_pending());
    }
    assert!(v.taps.is_empty());
}

#[test]
fn repeat_deadline_tracks_first_draw_and_resets_after_a_slow_decode() {
    let mut v = Viewer::new(null_mut(), false);
    let now = Instant::now();
    v.open(sample("grid.bmp"));
    settle(&mut v);
    assert_eq!(v.repeat_wait(1, now), None);
    assert!(!v.did_paint(now));
    assert_eq!(v.repeat_wait(-1, now), None, "folder boundary");
    for speed in BrowseSpeed::ALL {
        v.speed = speed;
        let due = now + speed.interval();
        let early = due - Duration::from_micros(1);
        assert!(!v.did_paint(early));
        assert_eq!(v.repeat_wait(1, early), Some(Duration::from_micros(1)));
        assert!(!v.step(1, true, early));
        assert_eq!(v.repeat_wait(1, due), Some(Duration::ZERO));
    }
    let late = now + Duration::from_secs(1);
    assert!(v.step(1, true, late));
    assert_eq!(v.repeat_wait(1, late), None);
    settle(&mut v);
    let shown = late + Duration::from_secs(1);
    assert!(!v.did_paint(shown));
    assert_eq!(v.repeat_wait(1, shown), Some(v.speed.interval()));
    v.set_minimized(true);
    assert_eq!(v.repeat_wait(1, shown), None);
    v.set_minimized(false);
    assert!(v.step(1, false, shown), "taps bypass the repeat delay");
}

#[test]
fn discrete_presses_survive_a_slow_listing_and_decode_in_order() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.bmp"));
    let now = Instant::now();
    for dir in [1, 1, 1, -1] {
        assert!(!v.step(dir, false, now));
    }
    let mut shown = Vec::new();
    loop {
        settle(&mut v);
        shown.push(v.gallery.index().unwrap());
        if !v.did_paint(now) {
            break;
        }
        assert!(v.advance_pending());
        assert!(!v.advance_pending());
    }
    assert_eq!(shown, [0, 1, 2, 3, 2]);
    assert!(v.step(1, false, now));
    assert!(!v.step(1, false, now));
    v.open(sample("grid.bmp"));
    settle(&mut v);
    assert!(!v.did_paint(now));
    assert_eq!(v.gallery.index(), Some(0));
}

#[test]
fn a_failed_decode_can_be_painted_then_advanced() {
    let mut v = Viewer::new(null_mut(), false);
    let now = Instant::now();
    v.open(sample("aaa-missing.jpg"));
    v.step(1, false, now);
    settle(&mut v);
    assert!(v.error.is_some());
    assert!(v.did_paint(now));
    assert!(v.advance_pending());
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, sample("grid.bmp"));
}

#[test]
fn mixed_format_burst_preserves_each_selection_and_releases_pixels() {
    // Opening a missing path keeps it in the sorted listing. Every pass
    // crosses an error in both directions without modifying the fixtures.
    let missing = sample("grid.jpg");
    assert!(!missing.exists());
    let mut files: Vec<_> = std::fs::read_dir(missing.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && ultrapxl_image::supported(path))
        .chain([missing.clone()])
        .collect();
    ultrapxl_core::sort_paths(&mut files);
    let images: Vec<_> = files
        .iter()
        .map(|p| (p != &missing).then(|| ultrapxl_image::decode(p).unwrap()))
        .collect();
    let mut v = Viewer::new(null_mut(), false);
    v.open(missing);
    settle(&mut v);
    v.navigate(isize::MIN);
    let mut now = Instant::now();
    let n = files.len();
    let route: Vec<_> = (0..50)
        .flat_map(|_| (0..n - 1).chain((1..n).rev()))
        .chain([0])
        .collect();
    // Enqueue taps before draining even one worker completion.
    for pair in route.windows(2) {
        assert!(!v.step(pair[1] as isize - pair[0] as isize, false, now));
    }
    let mut seen = Vec::new();
    for (step, &index) in route.iter().enumerate() {
        assert!(!v.can_interact());
        for _ in 0..32 {
            now += Duration::from_millis(10);
            assert!(!v.step(1, true, now));
        }
        settle(&mut v);
        assert_eq!(v.gallery.index(), Some(index));
        assert_eq!(v.gallery.current(), Some(files[index].as_path()));
        if let Some(expected) = &images[index] {
            let (_, photo, turns) = v.file().unwrap();
            assert_eq!(turns, 0);
            assert_eq!(photo.image.width, expected.width);
            assert_eq!(photo.image.height, expected.height);
            assert_eq!(photo.image.as_bgra().unwrap(), expected.pixels);
            seen.push(Arc::downgrade(&photo));
        } else {
            assert!(v.error.is_some() && v.photo.is_none());
        }
        let more = step + 1 < route.len();
        assert_eq!(v.did_paint(now), more);
        assert_eq!(v.advance_pending(), more);
    }
    v.set_minimized(true);
    let current = seen.pop().unwrap();
    assert!(current.upgrade().is_some());
    assert!(seen.iter().all(|photo| photo.upgrade().is_none()));
}

#[test]
fn continuous_reversals_and_reopens_never_install_an_obsolete_decode() {
    let mut v = Viewer::new(null_mut(), false);
    let first = sample("grid.bmp");
    let last = sample("grid.tiff");
    let expected = ultrapxl_image::decode(&first).unwrap();
    for _ in 0..32 {
        v.open(last.clone());
        v.navigate(isize::MIN);
        v.open(first.clone());
        settle(&mut v);
        v.did_paint(Instant::now());
        for delta in [1, -1, 1, -1] {
            assert!(v.step(delta, false, Instant::now()));
            v.set_minimized(true);
            settle(&mut v);
            v.set_minimized(false);
            assert!(!v.did_paint(Instant::now()));
        }
        let (path, photo, _) = v.file().unwrap();
        assert_eq!(path, first);
        assert_eq!(photo.image.as_bgra().unwrap(), expected.pixels);
    }
}

#[test]
fn second_prediction_follows_cadence_and_stops_on_inspection() {
    let mut v = Viewer::new(null_mut(), true);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    let now = Instant::now();
    v.did_paint(now);
    assert_eq!(v.neighbors(), [v.gallery.neighbor(1), None]);
    let slow = now + Duration::from_secs(1);
    assert!(v.step(1, false, slow));
    settle(&mut v);
    assert_eq!(v.neighbors(), [v.gallery.neighbor(1), None]);
    v.did_paint(slow);
    assert!(v.step(1, false, slow + Duration::from_millis(100)));
    settle(&mut v);
    assert_eq!(
        v.neighbors(),
        [v.gallery.neighbor(1), v.gallery.neighbor(2)]
    );
    assert!(v.neighbors()[1].is_some());
    let photo = v.file().unwrap().1;
    v.zoom(2., None);
    assert_eq!(v.neighbors(), [v.gallery.neighbor(1), None]);
    assert!(Arc::ptr_eq(&photo, &v.file().unwrap().1));
    v.set_minimized(true);
    assert_eq!(v.neighbors(), [None, None]);
}

#[test]
fn frequent_animation_repaints_do_not_starve_queued_taps() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.bmp"));
    let now = Instant::now();
    assert!(!v.step(1, false, now));
    settle(&mut v);
    assert!(v.did_paint(now));
    for ms in 1..=32 {
        assert!(!v.did_paint(now + Duration::from_millis(ms)));
    }
    assert!(v.advance_pending());
    settle(&mut v);
    assert_eq!(v.gallery.index(), Some(1));
}

#[test]
fn animated_selection_pauses_copies_displayed_pixels_and_cancels_on_navigation() {
    for ext in ["gif", "webp", "apng"] {
        let mut v = Viewer::new(null_mut(), false);
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../ultrapxl-image/src/animation/fixtures/slide.{ext}"
        ));
        v.open(path);
        settle(&mut v);
        assert!(v.file().unwrap().1.candidate);
        v.start_animation();
        let now = Instant::now();
        let limit = now + Duration::from_secs(4);
        while !v.tick(now).0 {
            assert!(Instant::now() < limit);
            std::thread::yield_now();
        }
        let frame = v.file().unwrap().1;
        assert_eq!(&frame.image.pixel(0, 0), &[0, 0, 255, 255]);
        v.toggle_animation();
        let later = now + Duration::from_millis(100);
        assert_eq!(v.tick(later), (false, None));
        v.set_minimized(true);
        v.toggle_animation();
        assert_eq!(v.tick(later), (false, None));
        v.set_minimized(false);
        while !v.tick(later).0 {
            assert!(Instant::now() < limit);
            std::thread::yield_now();
        }
        let frame = v.file().unwrap().1;
        assert_eq!(&frame.image.pixel(0, 0), &[255, 0, 0, 255]);
        v.open(sample("grid.png"));
        assert!(Arc::ptr_eq(&frame, v.displayed().unwrap().1));
        assert!(v.file().is_none());
        assert!(!v.animated);
        settle(&mut v);
        assert_eq!(v.tick(later), (false, None));
        assert_eq!(v.file().unwrap().1.image.width, 3);
    }
}

#[test]
fn custom_order_and_optional_panels_follow_selection() {
    use crate::{prefs::SortBy, runtime::Order};
    let mut v = Viewer::new(null_mut(), false);
    v.info = true;
    v.thumbnails = true;
    v.resize(1024, 768, 96, false);
    for by in [SortBy::Name, SortBy::Size, SortBy::Type, SortBy::Date] {
        v.workers.order = Order(by, true);
        v.open(sample("grid.png"));
        settle(&mut v);
        assert_eq!(v.gallery.current(), Some(sample("grid.png").as_path()));
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            v.extras.drain();
            if v.extras.rows.len() > 3
                && v.extras.tiles.len() == 5
                && v.extras.tiles.iter().all(|t| t.image.is_some())
            {
                break;
            }
            assert!(Instant::now() < limit);
            std::thread::yield_now();
        }
        assert_eq!(v.extras.rows[0].1, "3 × 2");
        let (_, top, width, height) = v.model().canvas();
        assert!(width < v.w);
        for (n, t) in v.extras.tiles.iter().enumerate() {
            assert_eq!(
                v.model()
                    .tile_at(512. + (n as f32 - 2.) * 84., top + height + 34.),
                Some(t.delta)
            );
        }
        v.navigate(isize::MIN);
        settle(&mut v);
        assert_eq!(v.gallery.index(), Some(0));
        let paths: Vec<_> = (0..5).map(|n| v.gallery.neighbor(n).unwrap()).collect();
        for pair in paths.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            assert!(match by {
                SortBy::Name | SortBy::Type => a.extension() >= b.extension(),
                SortBy::Size => a.metadata().unwrap().len() >= b.metadata().unwrap().len(),
                SortBy::Date =>
                    a.metadata().unwrap().modified().unwrap()
                        >= b.metadata().unwrap().modified().unwrap(),
            });
        }
    }
}

#[test]
fn display_failure_stops_playback_and_late_panels() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(480, 300, 96, false);
    v.open(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ultrapxl-image/src/animation/fixtures/slide.gif"),
    );
    settle(&mut v);
    v.start_animation();
    v.toggle_info();
    v.extras
        .rows
        .extend(vec![("Key", String::from("Value")); 8]);
    assert!(!v.scroll_info((10., 90.), -1.));
    assert!(v.scroll_info((460., 90.), -1.));
    assert_eq!(v.info_scroll, 1);
    v.display_failed();
    assert!(v.file().is_none());
    assert!(v.displayed().is_none());
    assert!(v.model().rows.is_empty());
    assert!(!v.update_extras());
    assert_eq!(v.animation_state(), (false, false));
    assert_eq!(v.tick(Instant::now()), (false, None));
    v.open(sample("grid.png"));
    settle(&mut v);
    assert!(v.can_interact());
    assert_eq!(v.info_scroll, 0);
}

#[test]
fn preview_cannot_be_exported_or_replace_the_developed_frame() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.png"));
    settle(&mut v);
    let old = v.gallery.generation();
    let preview = v.photo.as_ref().unwrap().1.clone();
    v.navigate(-1);
    let id = v.gallery.generation();
    v.accept(Event::Preview(old, preview.clone()));
    assert!(!v.showing_preview());
    v.accept(Event::Preview(id, preview.clone()));
    assert!(v.showing_preview() && v.model().note.is_some());
    assert!(!v.did_paint(Instant::now()));
    assert!(v.file().is_none());
    assert_ne!(v.displayed().unwrap().0, id);
    settle(&mut v);
    assert_eq!(v.displayed().unwrap().0, id);
    assert!(!v.showing_preview());
    v.accept(Event::Preview(id, preview));
    assert_eq!(v.displayed().unwrap().0, id);
    assert!(v.file().is_some());
}

#[test]
fn only_a_drawn_camera_preview_can_advance_queued_browsing() {
    let mut v = Viewer::new(null_mut(), false);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    let preview = v.photo.as_ref().unwrap().1.clone();
    v.navigate(1);
    let id = v.gallery.generation();
    assert!(!v.step(1, false, Instant::now()));
    assert!(!v.did_paint(Instant::now()));
    v.accept(Event::Preview(id, preview.clone()));
    assert!(!v.advance_pending());
    assert!(v.did_paint(Instant::now()));
    assert!(v.advance_pending());
    assert!(v.loading && !v.showing_preview());
    v.accept(Event::Loaded(id, Ok(preview)));
    assert!(v.file().is_none());
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, sample("grid.jpeg"));
}
