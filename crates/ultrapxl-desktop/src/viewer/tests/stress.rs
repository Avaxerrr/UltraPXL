//! Opt-in stress tests use real worker decodes for the mixed route and
//! synthetic file names to test large gallery snapshots without disk churn.
use super::*;

#[test]
#[ignore = "requires ULTRAPXL_RAW_ROUTE with naturally ordered local RAW files and adjacent raw DLLs"]
fn camera_route_timings() {
    let mut paths: Vec<_> = std::fs::read_dir(std::env::var_os("ULTRAPXL_RAW_ROUTE").unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| ultrapxl_image::camera_raw(p))
        .collect();
    ultrapxl_core::sort_paths(&mut paths);
    let rapid = std::env::var_os("ULTRAPXL_RAW_RAPID").is_some();
    let mode = match std::env::var("ULTRAPXL_RAW_MODE").as_deref() {
        Ok("performance") => ultrapxl_core::RawMode::Performance,
        Ok("balanced") => ultrapxl_core::RawMode::Balanced,
        Ok("efficient") | Err(_) => ultrapxl_core::RawMode::Efficient,
        _ => panic!("unknown RAW mode"),
    };
    let dwell = std::env::var("ULTRAPXL_RAW_DWELL_MS")
        .map(|s| s.parse::<u64>().unwrap())
        .unwrap_or(0);
    assert!(paths.len() >= 3);
    let mut v = Viewer::new(null_mut(), false);
    v.workers.set_raw_mode(mode);
    v.workers.set_raw_options(
        std::env::var_os("ULTRAPXL_RAW_CACHE").map(PathBuf::from),
        std::env::var_os("ULTRAPXL_RAW_GPU").is_some(),
    );
    v.workers
        .set_raw_previews(std::env::var_os("ULTRAPXL_RAW_NO_PREVIEW").is_none());
    v.workers.enable_profile();
    v.resize(1200, 800, 96, false);
    for (step, i) in (0..paths.len())
        .chain((0..paths.len() - 1).rev())
        .enumerate()
    {
        let start = Instant::now();
        if step == 0 {
            v.open(paths[i].clone());
        } else {
            v.navigate(if step < paths.len() { 1 } else { -1 });
        }
        let mut preview = None;
        while v.loading || v.gallery.is_scanning() {
            if let Some(msg) = v.workers.take_event() {
                v.accept(msg);
                if v.showing_preview() {
                    assert!(v.file().is_none());
                    preview.get_or_insert(start.elapsed());
                }
            } else {
                assert!(start.elapsed() < Duration::from_secs(60));
                std::thread::sleep(Duration::from_micros(200));
            }
            if rapid
                && !v.gallery.is_scanning()
                && v.showing_preview()
                && step + 2 < 2 * paths.len()
            {
                break;
            }
        }
        let elapsed = start.elapsed();
        assert_eq!(v.gallery.current(), Some(paths[i].as_path()));
        if v.showing_preview() {
            eprintln!(
                "step={step} index={i} first_us={} preview only",
                elapsed.as_micros()
            );
            v.did_paint(Instant::now());
            std::thread::sleep(Duration::from_millis(65));
            continue;
        }
        let (path, _, _) = v.file().expect("missing final");
        assert_eq!(path, paths[i]);
        let profile = v.workers.profile();
        let codec = profile.codec;
        assert!(matches!(codec, "libraw" | "libraw-gpu" | "RAW disk cache"));
        let memory = crate::runtime::memory_counters().unwrap();
        eprintln!(
            "step={step} index={i} first_us={} final_us={} codec={} peak_mib={} private_mib={} source={} cached_mib={}",
            preview.unwrap_or(elapsed).as_micros(),
            elapsed.as_micros(),
            codec,
            memory.PeakWorkingSetSize >> 20,
            memory.PrivateWorkingSetSize >> 20,
            profile.source,
            profile.cached_bytes >> 20
        );
        v.did_paint(Instant::now());
        if step + 2 < 2 * paths.len() {
            std::thread::sleep(Duration::from_millis(dwell));
        }
    }
    std::thread::sleep(Duration::from_secs(5));
    eprintln!(
        "idle_mib={}",
        crate::runtime::memory_counters()
            .unwrap()
            .PrivateWorkingSetSize
            >> 20
    );
}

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
