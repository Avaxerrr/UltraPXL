mod stress;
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
fn performance_extends_only_a_contiguous_raw_run() {
    let mut v = Viewer::new(null_mut(), false);
    let files = [
        "1.dng", "2.arw", "3.nef", "4.cr2", "5.raf", "6.jpg", "7.cr3",
    ]
    .map(PathBuf::from);
    v.gallery.open(files[0].clone());
    v.gallery.set_files(files.to_vec());
    v.direction = 1;
    v.workers.set_raw_mode(ultrapxl_core::RawMode::Performance);
    assert_eq!(
        v.predictions(),
        [1, 2, 3, 4].map(|i| Some(files[i].as_path()))
    );
    v.gallery.navigate(1);
    assert_eq!(v.predictions()[3], None);
    v.gallery.navigate(3);
    v.direction = -1;
    assert_eq!(
        v.predictions(),
        [3, 2, 1, 0].map(|i| Some(files[i].as_path()))
    );
    v.workers.set_raw_mode(ultrapxl_core::RawMode::Balanced);
    assert_eq!(v.predictions()[2..], [None, None]);
    v.set_minimized(true);
    assert_eq!(v.predictions(), [None; 4]);
}

#[test]
fn performance_predicts_a_reversal_at_the_raw_boundary_without_moving() {
    let mut v = Viewer::new(null_mut(), false);
    let files: Vec<PathBuf> = ["1.dng", "2.dng", "3.dng"].map(PathBuf::from).into();
    v.gallery.open(files[2].clone());
    v.gallery.set_files(files.clone());
    v.direction = 1;
    assert_eq!(v.neighbors(), [None, None]);
    v.workers.set_raw_mode(ultrapxl_core::RawMode::Performance);
    assert_eq!(
        v.neighbors(),
        [Some(files[1].as_path()), Some(files[0].as_path())]
    );
    assert_eq!(v.gallery.current(), Some(files[2].as_path()));
    v.set_minimized(true);
    assert_eq!(v.neighbors(), [None, None]);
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
    mixed_format_route(50);
}

fn mixed_format_route(roundtrips: usize) -> usize {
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
    let route: Vec<_> = (0..roundtrips)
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
    route.len() - 1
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
        v.workers.order = Order(by, true, false);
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

#[test]
fn frame_step_does_not_resume_or_consume_a_second_frame() {
    for ext in ["gif", "webp", "apng"] {
        let mut v = Viewer::new(null_mut(), false);
        v.open(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../ultrapxl-image/src/animation/fixtures/slide.{ext}"
        )));
        settle(&mut v);
        v.start_animation();
        let until = Instant::now() + Duration::from_secs(5);
        for expected in [[0, 0, 255, 255], [255, 0, 0, 255], [0, 0, 255, 255]] {
            v.next_animation_frame();
            while !v.tick(Instant::now()).0 {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            assert_eq!(v.animation_state(), (true, true));
            assert_eq!(v.tick(until), (false, None));
            assert_eq!(v.file().unwrap().1.image.pixel(0, 0), expected);
        }
        v.open(sample("grid.png"));
        assert!(!v.single_step);
    }
}

#[test]
fn page_change_replaces_the_texture_and_preserves_file_selection() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(960, 540, 96, false);
    let tiff = sample("../still/pages.tiff");
    v.open(tiff.clone());
    settle(&mut v);
    let selection = v.gallery.index();
    let first = v.gallery.generation();
    assert_eq!(v.page().unwrap().count, 2);
    assert_eq!(
        (
            v.file().unwrap().1.image.width,
            v.file().unwrap().1.image.height
        ),
        (3, 2)
    );
    v.change_page(-1);
    assert_eq!(first, v.gallery.generation());
    v.change_page(1);
    assert!(v.file().is_none());
    v.accept(Event::Loaded(first, Err("stale".into())));
    settle(&mut v);
    assert_eq!(selection, v.gallery.index());
    assert_ne!(first, v.gallery.generation());
    let (_, photo, _) = v.file().unwrap();
    assert_eq!((photo.image.width, photo.image.height), (2, 3));
    assert_eq!(photo.image.pixel(0, 0), [13, 13, 13, 255]);
    assert!(v.model().details.contains("Page 2 / 2"));
    v.change_page(-1);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    assert!(v.page().is_none());
    assert_eq!(v.file().unwrap().0, sample("grid.bmp"));
}

#[test]
fn live_folder_refreshes_in_place_and_tracks_renames_and_removal() {
    use std::fs;

    fn update(v: &mut Viewer) {
        for _ in 0..10 {
            let msg = v.workers.wait_event();
            let refreshed = matches!(msg, Event::Refreshed(_, _));
            v.accept(msg);
            if refreshed {
                settle(v);
                v.did_paint(Instant::now());
                return;
            }
        }
        panic!("missing live folder update");
    }
    let dir = std::env::temp_dir().join(format!(
        "UltraPXL-live-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("choice.png");
    let next = dir.join("next.png");
    let renamed = dir.join("zzz.png");
    fs::copy(sample("grid.png"), &path).unwrap();
    let mut v = Viewer::new(null_mut(), false);
    v.workers.watch_folders();
    v.open(path.clone());
    settle(&mut v);
    v.did_paint(Instant::now());
    let old = v.file().unwrap().1;
    fs::copy(sample("grid.png"), &next).unwrap();
    update(&mut v);
    assert_eq!(v.gallery.len(), 2);
    assert!(Arc::ptr_eq(&old, &v.file().unwrap().1));

    fs::copy(sample("grid.bmp"), &path).unwrap();
    update(&mut v);
    let updated = v.file().unwrap().1;
    assert_ne!(old.revision, updated.revision);
    assert_eq!(
        updated.image.as_bgra().unwrap(),
        ultrapxl_image::decode(&sample("grid.bmp")).unwrap().pixels
    );

    fs::rename(&path, &renamed).unwrap();
    update(&mut v);
    assert_eq!(v.file().unwrap().0, renamed);
    fs::remove_file(&renamed).unwrap();
    update(&mut v);
    assert_eq!(v.file().unwrap().0, next);
    fs::remove_file(&next).unwrap();
    update(&mut v);
    assert!(v.gallery.is_empty());
    assert!(v.file().is_none());
    assert!(!v.loading);
    drop(v);
    fs::remove_dir(dir).unwrap();
}

#[test]
fn comparison_pins_only_the_snapshot_and_releases_on_exit() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(1002, 600, 96, false);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    let pinned = Arc::downgrade(&v.file().unwrap().1);
    v.toggle_compare();
    v.resize(1002, 600, 96, false);
    assert_eq!(v.model().active_canvas().2, 500.);
    assert_eq!(v.model().reference_canvas().2, 500.);
    v.zoom(4., None);
    v.view.rotate(true);
    v.open(sample("grid.png"));
    assert!(!v.can_interact());
    settle(&mut v);
    let current = v.file().unwrap();
    assert_eq!(current.0, sample("grid.png"));
    assert_eq!(v.view.scale(), 4.);
    assert_eq!(current.2, 1);
    let m = v.model();
    let left = m.reference.unwrap();
    assert_eq!(left.title, "grid.bmp");
    assert!(Arc::ptr_eq(&left.photo, &pinned.upgrade().unwrap()));
    assert!(!Arc::ptr_eq(&left.photo, &current.1));
    v.toggle_compare();
    assert!(v.model().reference.is_none());
    assert_eq!(v.model().active_canvas().2, 1002.);
}

#[test]
fn keep_zoom_is_opt_in_and_fresh_opens_reset_it() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(800, 600, 96, false);
    let prefs = crate::prefs::Settings::parse("keep_zoom=true", false);
    v.configure(&prefs);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    v.zoom(5., None);
    v.view.rotate(true);
    v.navigate(1);
    settle(&mut v);
    assert_eq!(v.view.scale(), 5.);
    assert_eq!(v.view.turns(), 0);
    v.open(sample("grid.png"));
    settle(&mut v);
    assert!(v.view.is_fit());
    v.configure(&crate::prefs::Settings::parse("", false));
    v.zoom(4., None);
    v.navigate(-1);
    settle(&mut v);
    assert!(v.view.is_fit());
}

#[test]
fn inspection_overlays_reject_stale_data_and_resample_current_photo() {
    let mut v = Viewer::new(null_mut(), false);
    v.resize(800, 600, 96, false);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    assert!(!v.track_pixel(Some((400., 300.))));
    assert!(v.model().probe.is_none() && v.model().histogram.is_none());
    v.toggle_readout();
    assert!(v.model().probe.is_some());
    v.toggle_histogram();
    v.open(sample("grid.png"));
    assert!(v.model().probe.is_none() && v.model().histogram.is_none());
    settle(&mut v);
    let until = Instant::now() + Duration::from_secs(5);
    while v.model().histogram.is_none() {
        v.update_extras();
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    let src = &v.displayed().unwrap().1.image;
    let mut expected = [0; 256];
    for y in 0..src.height {
        for x in 0..src.width {
            let [r, _, _, a] = src.rgba(x, y);
            if a != 0 {
                expected[r as usize] += 1;
            }
        }
    }
    assert_eq!(v.model().histogram.unwrap()[0], expected);
    v.toggle_histogram();
    assert!(v.model().histogram.is_none());
}

#[test]
#[ignore = "set ULTRAPXL_STRIP_DIR to a folder of at least nine local JPEGs, including large images"]
fn jpeg_strip_populates_all_nine_slots() {
    let path = PathBuf::from(std::env::var_os("ULTRAPXL_STRIP_DIR").unwrap());
    let mut files: Vec<_> = std::fs::read_dir(path)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
            })
        })
        .collect();
    files.sort();
    files.truncate(9);
    assert_eq!(files.len(), 9);
    let mut v = Viewer::new(null_mut(), false);
    v.thumbnails = true;
    v.resize(1200, 800, 96, false);
    v.open(files[0].clone());
    settle(&mut v);
    v.gallery.set_custom_order(files);
    v.refresh_extras();
    assert_eq!(v.extras.tiles.len(), 9);
    let start = Instant::now();
    loop {
        v.extras.drain();
        let missing: Vec<_> = v
            .extras
            .tiles
            .iter()
            .filter(|t| t.image.is_none())
            .map(|t| t.delta)
            .collect();
        if v.extras.tiles.iter().all(|t| !t.pending) {
            assert!(missing.is_empty(), "Missing offsets {missing:?}");
            eprintln!("All nine thumbnails ready after {:?}", start.elapsed());
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "Missing offsets {missing:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn unavailable_strip_slot_finishes_without_displacing_its_neighbors() {
    let mut v = Viewer::new(null_mut(), false);
    v.thumbnails = true;
    v.resize(1200, 800, 96, false);
    v.open(sample("grid.png"));
    settle(&mut v);
    v.gallery.set_custom_order(vec![
        sample("grid.png"),
        sample("missing.jpeg"),
        sample("grid.bmp"),
    ]);
    v.refresh_extras();
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.extras.tiles.iter().any(|t| t.pending) {
        v.extras.drain();
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let tiles = &v.extras.tiles;
    assert_eq!(tiles.len(), 3);
    assert!(tiles[0].image.is_some() && tiles[2].image.is_some());
    assert!(tiles[1].image.is_none());
    let m = v.model();
    let (_, top, _, height) = m.canvas();
    assert_eq!(m.tile_at(m.w / 2., top + height + 34.), Some(1));
}

#[test]
fn strip_refits_visible_slots_and_receives_every_worker_reply() {
    let mut v = Viewer::new(null_mut(), false);
    v.info = true;
    v.thumbnails = true;
    v.inspection.histogram = true;
    v.resize(1200, 800, 96, false);
    v.open(sample("grid.png"));
    settle(&mut v);
    // Synthetic order of repeated fixtures exercises a strip longer than
    // the bundled five-file directory, without writing to the fixtures.
    let files = (0..11)
        .map(|i| sample(if i == 5 { "grid.png" } else { "grid.bmp" }))
        .collect();
    v.gallery.set_custom_order(files);
    v.refresh_extras();
    let limit = Instant::now() + Duration::from_secs(5);
    loop {
        v.extras.drain();
        if v.extras.histogram.is_some()
            && v.extras.rows.len() > 4
            && v.extras.tiles.iter().all(|t| t.image.is_some())
        {
            break;
        }
        assert!(Instant::now() < limit);
        std::thread::yield_now();
    }
    assert_eq!(v.extras.tiles.len(), 9);
    assert_eq!(v.extras.tiles.first().unwrap().delta, -4);
    assert_eq!(v.extras.tiles.last().unwrap().delta, 4);
    for (width, dpi, slots) in [(1200, 96, 9), (1200, 192, 7), (900, 192, 5), (640, 192, 3)] {
        v.resize(width, 800, dpi, false);
        let m = v.model();
        assert_eq!(m.tiles.len(), slots);
        let (_, top, _, h) = m.canvas();
        assert!(m.on_strip(10., top + h + 10.));
        assert!(!m.on_strip(10., top + h - 1.));
        assert_eq!(m.tile_at(m.w * 0.5, top + h + 34.), Some(0));
    }
    v.fullscreen = true;
    v.resize(1200, 800, 96, false);
    assert!(v.extras.tiles.is_empty());
    assert!(!v.model().on_strip(600., 750.));
}

#[test]
fn footer_uses_cached_file_size_and_only_updates_changed_ram_labels() {
    let mut v = Viewer::new(null_mut(), true);
    v.resize(1200, 800, 96, false);
    v.open(sample("grid.bmp"));
    settle(&mut v);
    let before = v.model().canvas();
    assert_eq!(v.model().file_size, "78 B");
    assert!(v.model().memory.is_empty());
    assert!(v.update_memory("RAM  123 MiB".into()));
    assert!(!v.update_memory("RAM  123 MiB".into()));
    assert_eq!(v.model().memory, "RAM  123 MiB");
    assert!(v.update_memory(String::new()));
    assert!(v.model().memory.is_empty());
    assert_eq!(v.model().canvas(), before);
}

#[test]
fn mixed_folder_preserves_taps_across_a_failed_movie_and_a_reversal() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("UltraPXL-mixed-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let first = dir.join("1.png");
    let movie = dir.join("2.MKV");
    let last = dir.join("10.bmp");
    fs::copy(sample("grid.png"), &first).unwrap();
    fs::copy(sample("grid.bmp"), &last).unwrap();
    fs::write(&movie, b"invalid").unwrap();
    let mut v = Viewer::new(null_mut(), false);
    v.workers.watch_folders();
    v.open(first.clone());
    settle(&mut v);
    assert_eq!(v.gallery.len(), 3);
    let now = Instant::now();
    v.did_paint(now);
    assert_eq!(v.neighbors(), [None, None]);
    assert!(v.step(1, false, now));
    assert!(v.video().is_some());
    assert!(!v.loading && v.displayed().is_none() && v.file().is_none());
    assert!(!v.step(1, false, now));
    v.fail_video("No track");
    assert!(v.did_paint(now));
    assert!(v.advance_pending());
    assert!(v.video().is_none());
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, last);
    v.did_paint(now);
    assert!(v.step(-1, false, now));
    assert!(v.video().is_some());
    assert!(v.error.is_none());
    v.did_paint(now);
    assert!(v.step(-1, true, now + Duration::from_secs(1)));
    settle(&mut v);
    assert_eq!(v.file().unwrap().0, first);
    assert!(v.video().is_none());
    assert_eq!(fs::read(&movie).unwrap(), b"invalid");
    drop(v);
    for path in [first, movie, last] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
