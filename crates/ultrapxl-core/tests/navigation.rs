use std::path::{Path, PathBuf};
use ultrapxl_core::{Gallery, sort_paths};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn natural_order_is_numeric_and_deterministic_across_spelling_variants() {
    let expected = paths(&[
        "0.jpg",
        "000.jpg",
        "2.jpg",
        "10.jpg",
        "123456789012345678901234567890.jpg",
        "1000000000000000000000000000000.jpg",
        "image2-1.jpg",
        "Image2-2.jpg",
        "image2-2.jpg",
        "image02-2.jpg",
        "IMAGE2-10.jpg",
        "image10-1.jpg",
        "画像2.png",
        "画像10.png",
    ]);
    let mut actual = expected.clone();
    actual.reverse();
    sort_paths(&mut actual);
    assert_eq!(expected, actual);
}

#[test]
fn empty_and_last_file_boundaries_are_stable() {
    let mut gallery = Gallery::default();
    gallery.navigate(isize::MIN);
    gallery.end();
    gallery.home();
    gallery.remove_current();
    assert_eq!(gallery.generation(), 0);
    assert_eq!(gallery.index(), None);
    gallery.open("c".into());
    gallery.set_files(paths(&["a", "b", "c"]));
    let first_generation = gallery.generation();
    gallery.navigate(isize::MAX);
    assert_eq!(gallery.index(), Some(2));
    assert_eq!(first_generation, gallery.generation());
    assert_eq!(gallery.neighbor(1), None);
    assert_eq!(gallery.neighbor(-1), Some(Path::new("b")));
    gallery.navigate(isize::MIN);
    assert_eq!(gallery.index(), Some(0));
    assert_eq!(gallery.neighbor(-1), None);
}

#[test]
fn early_navigation_uses_the_requested_file_as_origin_once() {
    let mut gallery = Gallery::default();
    gallery.open("b".into());
    let generation = gallery.generation();
    gallery.navigate(2);
    gallery.navigate(-1);
    assert!(gallery.is_scanning());
    assert_eq!(gallery.current(), Some(Path::new("b")));
    assert_eq!(gallery.generation(), generation);
    gallery.set_files(paths(&["a", "b", "c", "d"]));
    assert_eq!(gallery.current(), Some(Path::new("c")));
    assert!(!gallery.is_scanning());
    gallery.set_files(paths(&["b", "c", "d"]));
    assert_eq!(gallery.index(), Some(1));
    assert_eq!(gallery.generation(), generation + 1);
}

#[test]
fn early_absolute_navigation_supersedes_pending_offsets() {
    let mut gallery = Gallery::default();
    gallery.open("a".into());
    gallery.navigate(isize::MAX);
    gallery.navigate(42);
    gallery.home();
    gallery.navigate(-1);
    gallery.navigate(1);
    gallery.set_files(paths(&["a", "b", "c", "d"]));
    assert_eq!(gallery.index(), Some(1));
    gallery.open("a".into());
    gallery.end();
    gallery.navigate(1);
    gallery.navigate(-1);
    gallery.set_files(paths(&["a", "b", "c", "d"]));
    assert_eq!(gallery.index(), Some(2));
}

#[test]
fn revisit_and_explicit_reopen_each_get_a_new_generation() {
    let mut gallery = Gallery::default();
    gallery.open("a".into());
    let a1 = gallery.generation();
    gallery.set_files(paths(&["a", "b"]));
    assert_eq!(gallery.generation(), a1);
    gallery.navigate(1);
    let b2 = gallery.generation();
    gallery.navigate(-1);
    let a3 = gallery.generation();
    assert!(a1 < b2 && b2 < a3);
    assert_eq!(gallery.current(), Some(Path::new("a")));
    gallery.open("a".into());
    assert!(gallery.generation() > a3);
}

#[test]
fn failed_scan_and_case_only_spelling_leave_the_photo_usable() {
    let mut gallery = Gallery::default();
    gallery.open("album/Photo.jpg".into());
    gallery.navigate(1);
    gallery.open("album/Photo.jpg".into());
    gallery.set_files(paths(&["album/photo.JPG", "album/zzz.jpg"]));
    assert_eq!(gallery.len(), 2);
    assert_eq!(gallery.index(), Some(0));
    gallery.open("album/Photo.jpg".into());
    gallery.set_files(vec![]);
    assert_eq!(gallery.current(), Some(Path::new("album/Photo.jpg")));
    assert!(!gallery.is_scanning());
}

#[test]
fn deleting_selects_next_then_previous_then_empty() {
    let mut gallery = Gallery::default();
    gallery.open("b".into());
    gallery.set_files(paths(&["a", "b", "c"]));
    let generation = gallery.generation();
    gallery.remove_current();
    assert_eq!(gallery.current(), Some(Path::new("c")));
    gallery.remove_current();
    assert_eq!(gallery.current(), Some(Path::new("a")));
    gallery.remove_current();
    assert_eq!(gallery.current(), None);
    assert_eq!(gallery.generation(), generation + 3);
    gallery.open("a".into());
    gallery.remove_current();
    gallery.set_files(paths(&["a"]));
    assert!(gallery.is_empty());
}

#[test]
fn large_folder_keeps_selected_identity() {
    let mut files: Vec<_> = (0..10_000)
        .rev()
        .map(|n| PathBuf::from(format!("album/shot{n}.jpg")))
        .collect();
    let mut gallery = Gallery::default();
    gallery.open("album/shot4999.jpg".into());
    sort_paths(&mut files);
    gallery.set_files(files);
    assert_eq!(gallery.index(), Some(4999));
    assert_eq!(gallery.neighbor(1), Some(Path::new("album/shot5000.jpg")));
}

#[test]
fn custom_listing_preserves_relative_navigation_and_spelling() {
    let mut gallery = ultrapxl_core::Gallery::default();
    gallery.open("B.jpg".into());
    gallery.navigate(1);
    gallery.set_custom_order(vec!["z.jpg".into(), "b.jpg".into(), "a.jpg".into()]);
    assert_eq!(gallery.current().unwrap(), std::path::Path::new("a.jpg"));
    assert_eq!(gallery.neighbor(-1).unwrap(), std::path::Path::new("B.jpg"));
    gallery.set_custom_order(vec![]);
    assert_eq!(gallery.current().unwrap(), std::path::Path::new("a.jpg"));
}

#[test]
fn refresh_tracks_path_rename_removed_neighbor_and_empty_folder() {
    let mut g = Gallery::default();
    g.open("b".into());
    g.set_files(paths(&["a", "b", "c"]));
    let first = g.generation();
    g.refresh(paths(&["x", "a", "b", "c"]), None);
    assert_eq!(g.index(), Some(2));
    assert_eq!(g.generation(), first);
    g.refresh(paths(&["new", "x", "a", "c"]), Some(Path::new("new")));
    assert_eq!(g.index(), Some(0));
    assert_eq!(g.generation(), first + 1);
    g.refresh(paths(&["a", "x", "c"]), None);
    assert_eq!(g.current(), Some(Path::new("x")));
    g.refresh(vec![], None);
    assert!(g.is_empty());
    assert!(g.current().is_none());
    assert_eq!(g.generation(), first + 3);
}
