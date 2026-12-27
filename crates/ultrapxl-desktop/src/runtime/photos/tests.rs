use super::*;
use ultrapxl_image::Image;

const AMPLE: CachePolicy = CachePolicy { bytes: 224 << 20 };
const NONE: [Option<&Path>; 2] = [None, None];

fn fake() -> Arc<Photo> {
    Arc::new(Photo {
        revision: Revision::default(),
        decode_us: 0,
        codec: "test",
        candidate: false,
        image: Image {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        }
        .into(),
    })
}

#[test]
fn fallback_after_a_cache_read_charges_the_new_buffer_once() {
    let mut q = Queue::default();
    let path = Path::new("sample.nef");
    q.predict([Some(path), None], AMPLE);
    let (job, _) = q.prediction().unwrap();
    assert!(q.reserve(path, 80, 100));
    assert!(q.reserve(path, 40, 100));
    assert_eq!(q.reserved(), 40);
    q.finish(job, None, AMPLE);
    assert_eq!(q.reserved(), 0);
}

#[test]
fn nearest_reserves_first_and_both_decoders_share_one_budget() {
    let mut q = Queue::default();
    let near = Path::new("068.jpg");
    let far = Path::new("069.jpg");
    q.predict([Some(near), Some(far)], AMPLE);
    assert_eq!(q.prediction().unwrap().0, near);
    assert!(q.prediction().is_none());
    let small = 1280 * 845 * 4;
    let large = 12316 * 4218 * 4;
    assert!(q.reserve(near, small, AMPLE.bytes));
    assert_eq!(q.prediction().unwrap().0, far);
    assert!(!q.reserve(far, large, large));
    assert!(q.reserve(far, large, AMPLE.bytes));
    assert_eq!(q.occupied(), small + large);
    assert!(q.prediction().is_none());
    q.discard();
    assert_eq!(
        q.occupied(),
        small + large,
        "in-flight allocations remain charged"
    );
    q.finish(far.into(), Some(Prepared::Final(fake())), AMPLE);
    q.finish(near.into(), Some(Prepared::Final(fake())), AMPLE);
    assert_eq!(
        q.occupied(),
        0,
        "minimize rejects late speculative completions"
    );
}

#[test]
fn selecting_an_in_flight_prediction_reuses_the_result_even_when_minimized() {
    let mut q = Queue::default();
    let path = Path::new("pending.png");
    q.predict([Some(path), None], AMPLE);
    let (job, cancel) = q.prediction().unwrap();
    assert_eq!(job, path);
    q.select(7, path, None, NONE, AMPLE);
    assert!(q.selection().is_none(), "never start a second decoder");
    q.discard();
    assert!(cancel.current(), "minimizing keeps the promoted decode");
    assert!(q.reserve(path, 4, 0), "selected images are exempt");
    let photo = fake();
    q.finish(path.into(), Some(Prepared::Final(photo.clone())), AMPLE);
    let loaded = q.selection().unwrap();
    assert_eq!(loaded.id, 7);
    assert!(matches!(loaded.hit, Some(Prepared::Final(hit)) if Arc::ptr_eq(&hit, &photo)));
    assert_eq!(q.occupied(), 0);
}

#[test]
fn superseding_a_slow_prediction_never_blocks_an_unrelated_selection() {
    let mut q = Queue::default();
    let slow = Path::new("slow.tif");
    let other = Path::new("other.png");
    q.predict([Some(slow), None], AMPLE);
    q.prediction().unwrap();
    q.select(1, slow, None, NONE, AMPLE);
    q.select(2, other, None, NONE, AMPLE);
    assert_eq!(q.selection().unwrap().path, other);
    assert!(!q.reserve(slow, 4, AMPLE.bytes));
    q.finish(slow.into(), None, AMPLE);
    assert!(q.selection().is_none());
    assert!(q.prediction().is_none());
}

#[test]
fn failed_prediction_has_no_retry_loop_and_does_not_prevent_opening() {
    let mut q = Queue::default();
    let path = Path::new("too-large.bmp");
    q.predict([Some(path), None], AMPLE);
    q.prediction().unwrap();
    assert!(!q.reserve(path, AMPLE.bytes + 1, AMPLE.bytes));
    q.finish(path.into(), None, AMPLE);
    assert!(q.prediction().is_none());
    q.select(2, path, None, NONE, AMPLE);
    assert!(q.selection().unwrap().hit.is_none());
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("ultrapxl-image/tests/fixtures/grid.png")
}

#[test]
fn reverse_uses_shared_pixels_and_checks_the_file_revision() {
    let mut q = Queue::default();
    let path = fixture();
    let mut decoder = Decoder::default();
    let actual = decode(
        &mut decoder,
        &path,
        revision(&path).unwrap(),
        None,
        |_| true,
        &Cancellation::default(),
    )
    .unwrap();
    let history = Some((path.clone(), actual.clone()));
    q.select(1, Path::new("next.jpg"), history, NONE, AMPLE);
    q.select(2, &path, None, NONE, AMPLE);
    assert!(Arc::ptr_eq(
        &q.selection().unwrap().load(&mut decoder).unwrap(),
        &actual
    ));
    q.ready.push((path.clone(), Prepared::Final(fake())));
    q.select(3, &path, None, NONE, AMPLE);
    let refreshed = q.selection().unwrap().load(&mut decoder).unwrap();
    assert_eq!(refreshed.image.as_bgra(), actual.image.as_bgra());
    assert_eq!(refreshed.revision, actual.revision);
    assert_eq!(q.occupied(), 0);
}

#[test]
fn back_and_second_neighbor_expire_early_then_idle_drops_the_last_frame() {
    let mut q = Queue::default();
    let near = Path::new("1");
    let far = Path::new("2");
    q.select(
        1,
        Path::new("0"),
        Some(("back".into(), fake())),
        [Some(near), Some(far)],
        AMPLE,
    );
    assert!(q.prediction().is_none(), "a cold load gets priority");
    q.selection().unwrap();
    q.predict([Some(near), Some(far)], AMPLE);
    for path in [near, far] {
        assert_eq!(q.prediction().unwrap().0, path);
        assert!(q.reserve(path, 4, AMPLE.bytes));
        q.finish(path.into(), Some(Prepared::Final(fake())), AMPLE);
    }
    assert_eq!(q.occupied(), 12);
    q.expire(q.thin_at.unwrap());
    assert_eq!(q.occupied(), 4);
    assert_eq!(q.ready[0].0, near);
    assert!(q.prediction().is_none());
    q.expire(q.expiry.unwrap());
    assert_eq!(q.occupied(), 0);
    assert!(q.prediction().is_none());
}

#[test]
fn nearest_can_displace_history_and_pressure_releases_all_predictions() {
    let mut q = Queue::default();
    let near = Path::new("next.png");
    let tiny = CachePolicy { bytes: 4 };
    q.select(
        1,
        Path::new("0"),
        Some(("back".into(), fake())),
        [Some(near), Some(Path::new("far"))],
        tiny,
    );
    q.selection().unwrap();
    q.predict([Some(near), Some(Path::new("far"))], tiny);
    assert_eq!(q.prediction().unwrap().0, near);
    assert!(q.reserve(near, 4, tiny.bytes));
    assert!(q.history.is_none());
    q.finish(near.into(), Some(Prepared::Final(fake())), tiny);
    assert_eq!(q.occupied(), 4);
    assert!(q.prediction().is_none());
    q.predict([Some(near), None], CachePolicy { bytes: 0 });
    assert_eq!(q.occupied(), 0);
    assert!(q.prediction().is_none());
}

#[test]
fn repeating_a_prediction_preserves_ready_pixels_until_pressure_cancels_it() {
    let mut q = Queue::default();
    let path = Path::new("photo.tiff");
    let neighbors = [Some(path), None];
    q.predict(neighbors, AMPLE);
    let (job, _) = q.prediction().unwrap();
    assert!(q.reserve(&job, 4, AMPLE.bytes));
    let frame = fake();
    let weak = Arc::downgrade(&frame);
    q.finish(job, Some(Prepared::Final(frame)), AMPLE);
    q.predict(neighbors, AMPLE);
    assert!(q.prediction().is_none());
    assert!(weak.upgrade().is_some());
    q.predict(neighbors, CachePolicy { bytes: 0 });
    assert!(weak.upgrade().is_none());
}

#[test]
fn profile_distinguishes_history_ready_and_promoted_decodes() {
    let mut q = Queue {
        profile: Some(LoadProfile::default()),
        ..Queue::default()
    };
    let path = Path::new("one.png");
    q.history = Some((path.to_owned(), fake()));
    q.select(1, path, None, NONE, AMPLE);
    assert_eq!(q.selection().unwrap().profile.unwrap().source, "history");
    q.ready.push((path.to_owned(), Prepared::Final(fake())));
    q.select(2, path, None, NONE, AMPLE);
    assert_eq!(q.selection().unwrap().profile.unwrap().source, "ready");
    q.predict([Some(path), None], AMPLE);
    let (job, _) = q.prediction().unwrap();
    q.select(3, path, None, NONE, AMPLE);
    q.finish(job, Some(Prepared::Final(fake())), AMPLE);
    assert_eq!(q.selection().unwrap().profile.unwrap().source, "in_flight");
}

#[test]
fn startup_hint_never_restores_canceled_or_replaced_work() {
    let near = Path::new("two.png");
    let mut q = Queue {
        opening: Some(4),
        ..Queue::default()
    };
    q.prime(3, near, AMPLE);
    assert!(q.prediction().is_none());
    q.prime(4, near, AMPLE);
    assert_eq!(q.prediction().unwrap().0, near);
    q.discard();
    q.finish(near.into(), Some(Prepared::Final(fake())), AMPLE);
    assert_eq!(q.occupied(), 0);
    q.opening = Some(5);
    q.discard();
    q.prime(5, near, AMPLE);
    assert!(q.prediction().is_none());
    q.opening = Some(6);
    q.select(7, Path::new("jump.tif"), None, NONE, AMPLE);
    q.prime(6, near, AMPLE);
    assert!(q.prediction().is_none());
    q.opening = Some(8);
    q.prime(8, near, CachePolicy { bytes: 0 });
    assert!(q.prediction().is_none());
}

#[test]
fn superseded_foreground_stops_but_current_selection_ignores_pressure() {
    let mut q = Queue::default();
    let path = fixture();
    q.select(1, &path, None, NONE, AMPLE);
    let mut first = q.selection().unwrap();
    q.select(2, &path, None, NONE, CachePolicy { bytes: 0 });
    let mut second = q.selection().unwrap();
    q.thin();
    q.discard();
    assert!(!first.cancel.current());
    assert!(second.cancel.current());
    let mut decoder = Decoder::default();
    assert!(first.load(&mut decoder).is_err());
    let photo = second.load(&mut decoder).unwrap();
    assert_eq!(photo.image.storage_len(), 24);
    assert_eq!(photo.codec, decoder.last_backend());
    assert!(!photo.codec.is_empty());
}

#[test]
fn canceled_flights_stay_charged_and_can_retry_on_reversal() {
    let mut q = Queue::default();
    let near = Path::new("near.png");
    let far = Path::new("far.jpg");
    let plan = [Some(near), Some(far)];
    q.predict(plan, AMPLE);
    let (_, first) = q.prediction().unwrap();
    assert!(q.reserve(near, 4, AMPLE.bytes));
    let (_, second) = q.prediction().unwrap();
    assert!(q.reserve(far, 4, AMPLE.bytes));
    q.expire(q.thin_at.unwrap());
    assert!(first.current());
    assert!(!second.current());
    assert_eq!(q.reserved(), 8);
    q.predict(plan, AMPLE);
    assert!(q.prediction().is_none(), "no parallel duplicate");
    q.finish(far.into(), None, AMPLE);
    assert_eq!(q.reserved(), 4);
    let (job, retry) = q.prediction().unwrap();
    assert_eq!(job, far);
    assert!(retry.current());
    q.predict(plan, CachePolicy { bytes: 0 });
    assert!(!first.current());
    assert!(!retry.current());
    q.finish(far.into(), None, AMPLE);
    q.finish(near.into(), None, AMPLE);
    assert_eq!(q.occupied(), 0);
    assert!(q.prediction().is_none());
}

#[test]
fn a_selection_after_cancellation_falls_back_to_foreground_decode() {
    let mut q = Queue::default();
    let path = Path::new("one.png");
    q.predict([Some(path), None], AMPLE);
    let (_, cancel) = q.prediction().unwrap();
    q.expire(q.expiry.unwrap());
    assert!(!cancel.current());
    q.select(4, path, None, NONE, AMPLE);
    assert!(q.selection().is_none());
    q.finish(path.into(), None, AMPLE);
    let load = q.selection().unwrap();
    assert!(load.hit.is_none());
    assert!(load.cancel.current());
    assert_eq!(load.id, 4);
}

#[test]
fn shutdown_cancels_even_a_promoted_prediction() {
    let photos = Photos(Arc::new(Shared::default()));
    let (promoted, foreground) = {
        let mut q = photos.0.queue.lock().unwrap();
        let path = Path::new("one.jpg");
        q.predict([Some(path), None], AMPLE);
        let (_, promoted) = q.prediction().unwrap();
        q.select(1, path, None, NONE, AMPLE);
        (promoted, q.foreground.clone())
    };
    drop(photos);
    assert!(!promoted.current());
    assert!(!foreground.current());
}

#[test]
fn disabling_camera_previews_keeps_the_full_selection() {
    let mut q = Queue::default();
    let path = Path::new("photo.raf");
    q.select(1, path, None, NONE, AMPLE);
    assert!(q.selection().unwrap().raw_preview);
    q.skip_raw_preview = true;
    q.select(2, path, None, NONE, AMPLE);
    let job = q.selection().unwrap();
    assert!(!job.raw_preview);
    assert_eq!(job.path, path);
    assert!(job.cancel.current());
}

#[test]
fn packed_history_is_charged_by_expanded_size() {
    let mut q = Queue::default();
    let mut photo = fake();
    Arc::get_mut(&mut photo).unwrap().image =
        ultrapxl_image::Frame::from_gray(4, 4, vec![21; 16]).unwrap();
    q.history = Some(("old.png".into(), photo));
    assert_eq!(q.occupied(), 64);
    q.trim(32);
    assert!(q.history.is_none());
}

#[test]
fn performance_reuses_developed_raws_across_reversals_and_releases_them() {
    let mut q = Queue {
        raw_mode: RawMode::Performance,
        ..Queue::default()
    };
    let path = |n| PathBuf::from(format!("photo{n}.nef"));
    let first = fake();
    q.select(1, &path(1), Some((path(0), first.clone())), NONE, AMPLE);
    q.select(2, &path(2), Some((path(1), fake())), NONE, AMPLE);
    assert_eq!(q.occupied(), 8);
    q.predict([Some(&path(1)), Some(&path(0))], AMPLE);
    assert!(q.prediction().is_none());
    assert!(q.development().is_none());
    q.select(3, &path(0), Some((path(2), fake())), NONE, AMPLE);
    assert!(
        matches!(q.selection().unwrap().hit, Some(Prepared::Final(p)) if Arc::ptr_eq(&p, &first))
    );
    for n in 4..24 {
        q.select(n, &path(n), Some((path(n - 1), fake())), NONE, AMPLE);
    }
    assert_eq!(q.recent.len(), 16);
    q.predict(NONE, CachePolicy { bytes: 64 << 20 });
    assert!(q.recent.is_empty());
    q.discard();
    assert_eq!(q.occupied(), 0);
}

#[test]
fn raw_modes_stage_previews_before_full_development_and_bound_depth() {
    let near = Path::new("one.nef");
    let far = Path::new("two.raf");
    for (mode, count) in [
        (RawMode::Efficient, 0),
        (RawMode::Balanced, 1),
        (RawMode::Performance, 2),
    ] {
        let mut q = Queue {
            raw_active: true,
            raw_mode: mode,
            developing: true,
            ..Queue::default()
        };
        q.predict([Some(near), Some(far)], AMPLE);
        for expected in [near, far].into_iter().take(count.max(1)) {
            let (path, _) = q.prediction().unwrap();
            assert_eq!(path, expected);
            assert!(q.development().is_none());
            q.finish(path, Some(Prepared::Preview(fake())), AMPLE);
        }
        assert!(q.prediction().is_none());
        assert!(q.development().is_none());
        q.developing = false;
        for expected in [near, far].into_iter().take(count) {
            let (path, _) = q.development().unwrap();
            assert_eq!(path, expected);
            assert!(q.development().is_none());
            q.finish(path, Some(Prepared::Final(fake())), AMPLE);
        }
        assert!(q.development().is_none());
        assert_eq!(q.ready.len(), count.max(1));
        q.expire(q.expiry.unwrap());
        assert_eq!(q.occupied(), 0);
    }
}

#[test]
fn distant_raw_waits_for_nearer_files_and_keeps_history() {
    let paths = ["1.nef", "2.nef", "3.nef", "4.nef"].map(Path::new);
    let mut q = Queue {
        raw_active: true,
        raw_mode: RawMode::Performance,
        history: Some(("back.nef".into(), fake())),
        ..Queue::default()
    };
    q.predict(paths.map(Some), AMPLE);
    for expected in &paths[..2] {
        let (jpeg, _) = q.prediction().unwrap();
        assert_eq!(jpeg, *expected);
        q.finish(jpeg, Some(Prepared::Preview(fake())), AMPLE);
    }
    assert!(q.prediction().is_none());
    for expected in &paths[..2] {
        let (job, _) = q.development().unwrap();
        assert_eq!(job, *expected);
        q.finish(job, Some(Prepared::Final(fake())), AMPLE);
    }
    let (third, _) = q.development().unwrap();
    assert_eq!(third, paths[2]);
    assert!(!q.reserve(&third, q.limits(AMPLE).bytes, q.limits(AMPLE).bytes));
    assert!(q.history.is_some());
    q.finish(third, None, AMPLE);
    let (fourth, cancel) = q.development().unwrap();
    assert_eq!(fourth, paths[3]);
    q.thin();
    assert!(!cancel.current());
    assert_eq!(q.wanted, &paths[..1]);
}

#[test]
fn selecting_a_distant_development_can_show_a_preview_without_losing_a_ready_final() {
    let path = Path::new("3.nef");
    for first in [true, false] {
        let mut q = Queue {
            raw_active: true,
            raw_mode: RawMode::Performance,
            ..Queue::default()
        };
        q.predict([Some(path), None], AMPLE);
        let (job, _) = q.development().unwrap();
        q.select(1, path, None, NONE, AMPLE);
        let preview = first.then(|| q.assist_preview().unwrap());
        q.finish(job, Some(Prepared::Final(fake())), AMPLE);
        assert!(q.assist_preview().is_none());
        if let Some(p) = preview {
            assert!(q.selection().is_none());
            q.resume(p);
        }
        assert!(matches!(
            q.selection().unwrap().hit,
            Some(Prepared::Final(_))
        ));
    }
}

#[test]
fn promoted_disk_read_only_starts_a_cold_jpeg_on_a_miss() {
    let path = Path::new("3.srw");
    for hit in [true, false] {
        let mut q = Queue {
            raw_active: true,
            raw_mode: RawMode::Performance,
            cache: Some(disk::Cache::new(PathBuf::from("cache"), false)),
            ..Queue::default()
        };
        q.predict([Some(path), None], AMPLE);
        let (job, _) = q.development().unwrap();
        q.select(1, path, None, NONE, AMPLE);
        assert!(q.assist_preview().is_none());
        if hit {
            q.finish(job, Some(Prepared::Final(fake())), AMPLE);
            assert!(matches!(
                q.selection().unwrap().hit,
                Some(Prepared::Final(_))
            ));
        } else {
            q.cache_miss(&job);
            assert!(q.assist_preview().is_some());
        }
    }
}

#[test]
fn promoted_raw_keeps_the_final_that_finishes_during_preview_delivery() {
    let path = Path::new("one.cr3");
    let mut q = Queue {
        raw_active: true,
        raw_mode: RawMode::Performance,
        ..Queue::default()
    };
    q.predict([Some(path), None], AMPLE);
    let (jpeg, _) = q.prediction().unwrap();
    q.finish(jpeg, Some(Prepared::Preview(fake())), AMPLE);
    let (job, cancel) = q.development().unwrap();
    q.select(1, path, None, NONE, AMPLE);
    assert!(cancel.current());
    let preview = q.assist_preview().unwrap();
    q.discard();
    assert!(cancel.current());
    let full = fake();
    q.finish(job, Some(Prepared::Final(full.clone())), AMPLE);
    assert!(q.selection().is_none());
    q.resume(preview);
    assert!(
        matches!(q.selection().unwrap().hit, Some(Prepared::Final(p)) if Arc::ptr_eq(&p, &full))
    );
}

#[test]
fn raw_predictions_handle_missing_jpegs_pressure_and_failed_development() {
    let path = Path::new("no-thumbnail.dng");
    let plan = [Some(path), None];
    let mut q = Queue {
        raw_active: true,
        raw_mode: RawMode::Performance,
        ..Queue::default()
    };
    q.predict(plan, AMPLE);
    let (jpeg, _) = q.prediction().unwrap();
    q.finish(jpeg, None, AMPLE);
    assert!(q.prediction().is_none());
    let (job, _) = q.development().unwrap();
    q.finish(job, None, AMPLE);
    assert!(q.development().is_none());
    assert!(q.prediction().is_none());
    q.discard();
    q.skip_raw_preview = true;
    q.predict(plan, AMPLE);
    assert!(q.prediction().is_none());
    let (job, token) = q.development().unwrap();
    assert!(q.reserve(&job, 100 << 20, q.limits(AMPLE).bytes));
    let low = CachePolicy { bytes: 64 << 20 };
    q.predict(plan, low);
    assert!(!token.current());
    assert_eq!(q.occupied(), 100 << 20);
    q.finish(job, Some(Prepared::Final(fake())), low);
    assert_eq!(q.occupied(), 0);
    assert!(q.development().is_none());
}

#[test]
fn camera_prediction_only_prepares_the_nearest_preview_and_expires() {
    let mut q = Queue::default();
    let near = Path::new("one.raf");
    let plan = [Some(near), Some(Path::new("two.cr3"))];
    let low = CachePolicy { bytes: 64 << 20 };
    q.predict(plan, low);
    assert!(q.prediction().is_none());
    q.predict(plan, AMPLE);
    let (path, _) = q.prediction().unwrap();
    assert_eq!(path, near);
    assert!(q.reserve(near, ultrapxl_image::MAX_PREVIEW_BYTES, AMPLE.bytes));
    assert_eq!(q.reserved(), 32 << 20);
    assert!(q.prediction().is_none());
    q.finish(path, Some(Prepared::Preview(fake())), low);
    assert_eq!(q.occupied(), 0);
    assert!(q.prediction().is_none());
    q.predict(plan, AMPLE);
    let (path, _) = q.prediction().unwrap();
    q.finish(path, Some(Prepared::Preview(fake())), AMPLE);
    assert_eq!(q.occupied(), 4);
    q.expire(q.expiry.unwrap());
    assert_eq!(q.occupied(), 0);
}

#[test]
fn disabling_previews_drops_ready_pixels_and_cancels_speculative_work() {
    let photos = Photos(Arc::new(Shared::default()));
    let path = Path::new("one.raf");
    let cancel = {
        let mut q = photos.0.queue.lock().unwrap();
        q.predict([Some(path), None], AMPLE);
        let (job, _) = q.prediction().unwrap();
        q.finish(job, Some(Prepared::Preview(fake())), AMPLE);
        assert_eq!(q.occupied(), 4);
        drop(q);
        photos.set_raw_previews(false);
        assert_eq!(photos.profile().cached_bytes, 0);
        photos.set_raw_previews(true);
        let mut q = photos.0.queue.lock().unwrap();
        q.predict([Some(path), None], AMPLE);
        q.prediction().unwrap().1
    };
    photos.set_raw_previews(false);
    assert!(!cancel.current());
    let mut q = photos.0.queue.lock().unwrap();
    q.finish(path.into(), None, AMPLE);
    q.predict([Some(path), None], AMPLE);
    assert!(q.prediction().is_none());
}

#[test]
fn in_flight_camera_preview_never_satisfies_the_full_decode() {
    let mut q = Queue::default();
    let path = std::env::temp_dir().join(format!("ultrapxl-{}-preview.raf", std::process::id()));
    let file = std::fs::File::create_new(&path).unwrap();
    let mut photo = fake();
    Arc::get_mut(&mut photo).unwrap().revision = revision(&path).unwrap();
    q.predict([Some(&path), None], AMPLE);
    let (job, _) = q.prediction().unwrap();
    q.select(1, &path, None, NONE, AMPLE);
    assert!(q.selection().is_none());
    q.finish(job, Some(Prepared::Preview(photo.clone())), AMPLE);
    let mut selected = q.selection().unwrap();
    assert!(Arc::ptr_eq(&selected.preview().unwrap(), &photo));
    assert!(selected.hit.is_none());
    q.ready.push((path.clone(), Prepared::Preview(photo)));
    q.select(2, &path, None, NONE, AMPLE);
    file.set_len(1).unwrap();
    drop(file);
    let mut stale = q.selection().unwrap();
    assert!(stale.preview().is_none());
    std::fs::remove_file(&path).unwrap();
    assert!(stale.load(&mut Decoder::default()).is_err());
}

#[test]
fn cold_camera_preview_overlaps_only_a_busy_raw_with_spare_memory() {
    let mut q = Queue::default();
    let path = Path::new("one.cr3");
    q.select(1, path, None, NONE, AMPLE);
    assert!(q.assist_preview().is_none());
    let old = q.selection().unwrap();
    let low = CachePolicy { bytes: 64 << 20 };
    q.select(2, Path::new("two.nef"), None, NONE, low);
    assert!(!old.cancel.current());
    assert!(q.assist_preview().is_none());
    q.select(3, Path::new("image.jpg"), None, NONE, AMPLE);
    assert!(q.assist_preview().is_none());
    q.predict([Some(path), None], AMPLE);
    let (job, _) = q.prediction().unwrap();
    q.select(4, path, None, NONE, AMPLE);
    assert!(q.assist_preview().is_none());
    q.finish(job, None, AMPLE);
    q.select(5, path, None, NONE, AMPLE);
    let preview = q.assist_preview().unwrap();
    assert!(q.selection().is_none());
    q.resume(preview);
    assert!(q.assist_preview().is_none());
    let full = q.selection().unwrap();
    assert_eq!(full.id, 5);
    assert!(!full.raw_preview);
}

#[test]
fn assisted_preview_cannot_race_the_final_or_displace_a_new_selection() {
    let path = Path::new("one.cr3");
    let mut q = Queue::default();
    q.ready.push((path.into(), Prepared::Preview(fake())));
    q.select(1, path, None, NONE, AMPLE);
    let first = q.assist_preview().unwrap();
    assert!(q.selection().is_none());
    assert!(q.assist_preview().is_none());
    q.resume(first);
    assert!(q.assist_preview().is_none());
    let full = q.selection().unwrap();
    assert!(!full.raw_preview);
    assert_eq!(full.id, 1);

    q.ready.push((path.into(), Prepared::Preview(fake())));
    q.select(2, path, None, NONE, AMPLE);
    let obsolete = q.assist_preview().unwrap();
    q.select(3, Path::new("two.jpg"), None, NONE, AMPLE);
    assert!(!obsolete.cancel.current());
    q.resume(obsolete);
    assert_eq!(q.selection().unwrap().id, 3);
}
