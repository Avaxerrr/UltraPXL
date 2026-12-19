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
        let msg = v
            .workers
            .results
            .recv_timeout(Duration::from_secs(5))
            .expect("worker timed out");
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
