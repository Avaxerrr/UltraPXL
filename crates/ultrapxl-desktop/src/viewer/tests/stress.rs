//! Opt-in stress tests use real worker decodes for the mixed route and
//! synthetic file names to test large gallery snapshots without disk churn.
use super::*;

#[test]
#[ignore = "11,000 worker transitions with simulated draw completions"]
fn stress_ordered_worker_transitions() {
    let started = Instant::now();
    let transitions = mixed_format_route(1_100);
    assert!(transitions > 10_000);
    eprintln!(
        "{transitions} transitions incl. errors and reversals in {:?}",
        started.elapsed()
    );
}

#[test]
#[ignore = "100,001 paths, natural sorting and full traversal"]
fn stress_large_gallery_snapshot() {
    const COUNT: usize = 100_001;
    let file = |i: usize| PathBuf::from(format!("album/frame{i}.png"));
    let mut files: Vec<_> = (0..COUNT).rev().map(file).collect();
    let started = Instant::now();
    let mut gallery = Gallery::default();
    gallery.open(file(50_000));
    gallery.navigate(1);
    ultrapxl_core::sort_paths(&mut files);
    assert_eq!(
        ultrapxl_core::next_after(&files, &file(50_000)),
        Some(file(50_001).as_path())
    );
    gallery.set_files(files);
    assert_eq!(gallery.len(), COUNT);
    assert_eq!(gallery.index(), Some(50_001));
    let sorted = started.elapsed();
    gallery.home();
    for i in 0..COUNT {
        assert_eq!(gallery.current(), Some(file(i).as_path()));
        gallery.navigate(1);
    }
    assert_eq!(gallery.index(), Some(COUNT - 1));
    for i in (0..COUNT).rev() {
        assert_eq!(gallery.current(), Some(file(i).as_path()));
        gallery.navigate(-1);
    }
    assert_eq!(gallery.index(), Some(0));
    eprintln!(
        "{COUNT} paths sorted and installed in {sorted:?}, including traversal {:?}",
        started.elapsed()
    );
}
