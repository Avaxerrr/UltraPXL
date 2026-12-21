//! Opt-in local benchmark. Exercise the real viewer, workers, and Direct2D
//! renderer on a fixed hidden window, independently of saved preferences.
//! Timing ends at CPU submission. Physical presentation is separate.
use crate::{
    render::{PaintProfile, Renderer},
    viewer::Viewer,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{ProcessStatus::*, Threading::GetCurrentProcess},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const WIDTH: i32 = 1440;
const HEIGHT: i32 = 940;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Surface {
    hwnd: HWND,
    immediate: bool,
}

impl Surface {
    fn new(immediate: bool) -> Result<Self> {
        // SAFETY: the system STATIC class needs no custom WndProc or state.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                WIDTH,
                HEIGHT,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Self { hwnd, immediate })
    }

    fn paint(&self, v: &mut Viewer, r: &mut Renderer) -> Result<(u128, PaintProfile)> {
        let start = Instant::now();
        let mut profile = PaintProfile::start(start, self.immediate);
        r.paint_profiled(
            windows::Win32::Foundation::HWND(self.hwnd),
            96.,
            &v.model(),
            &v.view,
            v.photo.as_ref().map(|(id, p)| (*id, p)),
            Some(&mut profile),
        )?;
        let elapsed = start.elapsed().as_micros();
        v.did_paint(Instant::now());
        Ok((elapsed, profile))
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: owned by this thread and destroyed after the renderer.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

fn wait_for_frame(v: &mut Viewer) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    while v.loading || v.gallery.is_scanning() {
        if Instant::now() >= deadline {
            return Err("Photo worker timed out".into());
        }
        // SAFETY: wait for the same posted worker notifications as the UI.
        // Pump messages for this thread without changing another window.
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Err("Benchmark interrupted".into());
                }
                DispatchMessageW(&msg);
            }
        }
        v.drain();
    }
    if let Some(err) = &v.error {
        return Err(err.clone().into());
    }
    Ok(())
}

struct Frame {
    wait: u128,
    fit: u128,
    actual: Option<u128>,
    first_fit_us: Option<u128>,
    startup_target_us: Option<u128>,
    paint: PaintProfile,
}

fn sample(out: &mut impl Write, phase: &str, v: &Viewer, frame: &Frame) -> Result<()> {
    let (id, photo) = v.photo.as_ref().ok_or("No frame")?;
    if *id != v.gallery.generation() {
        return Err("Stale frame".into());
    }
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: valid pseudo-handle and full output size. Leave unavailable
    // fields blank on Windows versions without extended counters.
    let ok = unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), counters.cb)
    };
    let img = &photo.image;
    write!(
        out,
        "{},{phase},{},{},{},{},{},",
        env!("CARGO_PKG_VERSION"),
        v.gallery.index().unwrap_or_default() + 1,
        img.width,
        img.height,
        frame.wait,
        frame.fit,
    )?;
    if let Some(actual) = frame.actual {
        write!(out, "{actual}")?;
    }
    write!(out, ",")?;
    if ok == 0 {
        write!(out, ",,")?;
    } else {
        if counters.PrivateWorkingSetSize > 0 {
            write!(out, "{}", counters.PrivateWorkingSetSize)?;
        }
        write!(
            out,
            ",{},{}",
            counters.PrivateUsage, counters.PeakWorkingSetSize
        )?;
    }
    let p = &frame.paint;
    write!(
        out,
        ",{},{},{},{},{},",
        p.target_us, p.upload, p.upload_us, p.record_us, p.end_draw_us
    )?;
    if let Some(first) = frame.first_fit_us {
        write!(out, "{first}")?;
    }
    let mode = if p.immediate { "immediate" } else { "default" };
    let load = v.workers.profile();
    write!(
        out,
        ",{mode},{},{},{},{},{},{},",
        load.source,
        load.lookup_us,
        load.revision_us,
        load.decode_us,
        load.reserved_bytes,
        load.cached_bytes
    )?;
    if let Some(setup) = frame.startup_target_us {
        write!(out, "{setup}")?;
    }
    writeln!(
        out,
        ",{},{},{},{},{}",
        p.backend,
        p.present_us,
        load.codec,
        img.storage_len(),
        img.bgra_len()
    )?;
    out.flush()?;
    Ok(())
}

fn first_file(input: &Path) -> Result<(PathBuf, usize)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(input)? {
        let entry = entry?;
        // Match the viewer's folder scan, including links to image files.
        if !entry.file_type()?.is_dir() && ultrapxl_image::supported(&entry.path()) {
            files.push(entry.path());
        }
    }
    ultrapxl_core::sort_paths(&mut files);
    let count = files.len();
    files
        .into_iter()
        .next()
        .map(|first| (first, count))
        .ok_or_else(|| "No supported images".into())
}

struct Options {
    dwell: Duration,
    roundtrip: bool,
    fit_only: bool,
    immediate: bool,
}

fn measure(input: PathBuf, output: PathBuf, options: Options, entered: Instant) -> Result<()> {
    let folder = input.is_dir();
    let (first, count) = if folder {
        first_file(&input)?
    } else {
        (input, 1)
    };
    if !first.is_file() || !ultrapxl_image::supported(&first) {
        return Err("Expected an image or a folder of images".into());
    }
    let surface = Surface::new(options.immediate)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::benchmark(surface.hwnd);
    v.workers.enable_profile();
    v.resize(WIDTH, HEIGHT, 96, false);
    let mut out = BufWriter::new(File::create_new(output)?);
    writeln!(
        out,
        concat!(
            "version,phase,position,width,height,wait_us,fit_draw_us,actual_draw_us,private_ws_bytes,private_commit_bytes,peak_total_ws_bytes,",
            "fit_target_us,fit_upload,fit_upload_us,fit_record_us,fit_end_draw_us,first_fit_us,presentation,",
            "source,lookup_us,revision_us,decode_us,reserved_bytes,cached_bytes,startup_target_us,backend,fit_present_us,codec,stored_frame_bytes,bgra_frame_bytes"
        )
    )?;
    let mut start = Instant::now();
    v.open(first);
    // Like the viewer, initialize the device while the worker is running.
    // This interval is already included in the first wait and first Fit.
    let setup = Instant::now();
    if renderer
        .prepare_target(
            windows::Win32::Foundation::HWND(surface.hwnd),
            96.,
            &v.model(),
            options.immediate,
        )
        .is_err()
    {
        renderer.reset();
    }
    let mut startup_target_us = Some(setup.elapsed().as_micros());
    // Check every selection against an independent route, including the turn.
    let returning = if options.roundtrip { count - 1 } else { 0 };
    let mut route = (0..count).chain((0..returning).rev()).peekable();
    while let Some(position) = route.next() {
        wait_for_frame(&mut v)?;
        let ready = Instant::now();
        let wait = ready.duration_since(start).as_micros();
        if folder && (v.gallery.len() != count || v.gallery.index() != Some(position)) {
            return Err("Unexpected photo order".into());
        }
        let (fit, paint) = surface.paint(&mut v, &mut renderer)?;
        let first_fit_us = startup_target_us.map(|_| entered.elapsed().as_micros());
        let actual = if options.fit_only {
            None
        } else {
            v.view.actual();
            v.update_labels();
            Some(surface.paint(&mut v, &mut renderer)?.0)
        };
        let frame = Frame {
            wait,
            fit,
            actual,
            first_fit_us,
            startup_target_us: startup_target_us.take(),
            paint,
        };
        sample(&mut out, "frame", &v, &frame)?;
        if !folder {
            if !options.fit_only {
                v.view.fit();
                v.update_labels();
                surface.paint(&mut v, &mut renderer)?;
            }
            let shown = Instant::now();
            for (ms, phase) in [(500, "500ms"), (5000, "5s"), (10000, "10s"), (30000, "30s")] {
                std::thread::sleep(Duration::from_millis(ms).saturating_sub(shown.elapsed()));
                sample(&mut out, phase, &v, &frame)?;
            }
            return Ok(());
        }
        let Some(&next) = route.peek() else { break };
        let direction = if next > position { 1 } else { -1 };
        // Include drawing in the interval so a slower renderer doesn't
        // get extra preload time.
        std::thread::sleep(options.dwell.saturating_sub(ready.elapsed()));
        start = Instant::now();
        if !v.step(direction, false, start) {
            return Err("Next image was not selected".into());
        }
    }
    Ok(())
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> std::result::Result<(), String> {
    let entered = Instant::now();
    const USAGE: &str = "Usage: UltraPXL --benchmark <image or folder> <new.csv> [dwell_ms] [roundtrip] [--fit-only] [--immediate]";
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    let input = PathBuf::from(input);
    let output = PathBuf::from(output);
    if !output
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        return Err("Expected a new .csv output path".into());
    }
    let mut options = Options {
        dwell: Duration::from_millis(100),
        roundtrip: false,
        fit_only: false,
        immediate: false,
    };
    let mut args = args.peekable();
    if let Some(ms) = args
        .peek()
        .and_then(|value| value.to_str()?.parse::<u32>().ok())
    {
        if !input.is_dir() {
            return Err("Dwell requires a folder".into());
        }
        options.dwell = Duration::from_millis(ms.into());
        args.next();
    }
    if args.next_if(|s| s == "roundtrip").is_some() {
        if !input.is_dir() {
            return Err("Roundtrip requires a folder".into());
        }
        options.roundtrip = true;
    }
    for arg in args {
        match arg.to_str() {
            Some("--fit-only") if !options.fit_only => options.fit_only = true,
            Some("--immediate") if !options.immediate => options.immediate = true,
            _ => return Err(USAGE.into()),
        }
    }
    measure(input, output, options, entered).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    mod gpu;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("ultrapxl-image/tests/fixtures")
    }

    #[test]
    fn rendering_reuses_compatible_bitmap_and_recovers_after_reset() -> Result<()> {
        let dir = fixtures();
        let surface = Surface::new(false)?;
        let mut renderer = Renderer::new()?;
        let mut viewer = Viewer::new(surface.hwnd, true);
        viewer.resize(WIDTH, HEIGHT, 96, false);
        viewer.open(dir.join("grid.bmp"));
        wait_for_frame(&mut viewer)?;
        assert_eq!(
            surface.paint(&mut viewer, &mut renderer)?.1.upload,
            "create"
        );
        let (first_id, first) = renderer.current_bitmap().unwrap();
        viewer.open(dir.join("grid.png"));
        wait_for_frame(&mut viewer)?;
        assert_eq!(surface.paint(&mut viewer, &mut renderer)?.1.upload, "reuse");
        let (second_id, second) = renderer.current_bitmap().unwrap();
        assert_ne!(first_id, second_id);
        assert_eq!(first, second);
        let before = viewer.file().unwrap().1;
        viewer.view.actual();
        viewer.view.rotate(true);
        viewer.update_labels();
        assert_eq!(surface.paint(&mut viewer, &mut renderer)?.1.upload, "none");
        assert_eq!(renderer.current_bitmap().unwrap().1, second);
        renderer.reset();
        assert!(renderer.current_bitmap().is_none());
        let (_, fallback) = surface.paint(&mut viewer, &mut renderer)?;
        assert_eq!(fallback.backend, "hwnd");
        assert_eq!(fallback.upload, "create");
        let (recovered_id, recovered) = renderer.current_bitmap().unwrap();
        assert_eq!(recovered_id, second_id);
        assert_ne!(recovered, second);
        assert!(std::sync::Arc::ptr_eq(&before, &viewer.file().unwrap().1));
        assert_eq!(viewer.view.turns(), 1);
        assert_eq!(viewer.view.scale(), 1.);
        Ok(())
    }

    #[test]
    fn benchmark_requires_an_explicit_csv_destination() {
        assert!(run(std::iter::empty()).is_err());
        assert!(run(["a.jpg", "a.jpg"].into_iter().map(OsString::from)).is_err());
    }

    fn report(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ultrapxl-{name}-{}-{}.csv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn benchmark_reports_stages_for_default_and_diagnostic_draws() -> Result<()> {
        for (mode, flags) in [
            ("default", &[][..]),
            ("immediate", &["--fit-only", "--immediate"][..]),
        ] {
            let input = fixtures();
            let output = report(mode);
            run([
                input.into_os_string(),
                output.clone().into_os_string(),
                "0".into(),
            ]
            .into_iter()
            .chain(flags.iter().map(OsString::from)))?;
            let csv = fs::read_to_string(&output)?;
            fs::remove_file(output)?;
            let mut lines = csv.lines();
            let header = lines.next().unwrap().split(',').collect::<Vec<_>>();
            for (index, row) in lines.enumerate() {
                let cells = row.split(',').collect::<Vec<_>>();
                assert_eq!(cells.len(), header.len());
                let value = |key: &str| cells[header.iter().position(|name| *name == key).unwrap()];
                let us = |key| value(key).parse::<u128>().unwrap();
                assert_eq!(value("presentation"), mode);
                assert_eq!(us("stored_frame_bytes"), us("bgra_frame_bytes"));
                assert_eq!(us("bgra_frame_bytes"), us("width") * us("height") * 4);
                assert!(matches!(value("codec"), "wic" | "jpeg" | "png" | "webp"));
                assert!(matches!(value("backend"), "flip" | "hwnd"));
                if mode == "immediate" {
                    assert_eq!(value("backend"), "hwnd");
                    assert_eq!(us("fit_present_us"), 0);
                }
                assert_eq!(value("actual_draw_us").is_empty(), !flags.is_empty());
                let stages = us("fit_target_us")
                    + us("fit_upload_us")
                    + us("fit_record_us")
                    + us("fit_end_draw_us")
                    + us("fit_present_us");
                assert!(stages <= us("fit_draw_us"));
                if index == 0 {
                    assert_eq!(value("source"), "demand");
                    assert!(us("startup_target_us") <= us("wait_us"));
                    assert!(us("first_fit_us") >= us("wait_us") + us("fit_draw_us"));
                } else {
                    assert!(value("first_fit_us").is_empty());
                    assert!(value("startup_target_us").is_empty());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn roundtrip_checks_order_and_preserves_existing_output() -> Result<()> {
        let input = fixtures();
        let output = report("roundtrip");
        let bench = |source: &Path, options: &[&str]| {
            run([source.into(), output.clone().into_os_string()]
                .into_iter()
                .chain(options.iter().map(OsString::from)))
        };
        assert!(bench(&input.join("grid.png"), &["0"]).is_err());
        assert!(bench(&input, &["-1"]).is_err());
        assert!(bench(&input, &["0", "unknown"]).is_err());
        assert!(bench(&input, &["0", "roundtrip", "extra"]).is_err());
        assert!(bench(&input, &["--fit-only", "--fit-only"]).is_err());
        assert!(bench(&input, &["--immediate", "--immediate"]).is_err());
        assert!(!output.exists());
        bench(&input, &["0", "roundtrip"])?;
        let csv = fs::read_to_string(&output)?;
        let positions: Vec<_> = csv
            .lines()
            .skip(1)
            .map(|line| line.split(',').nth(2).unwrap().parse::<usize>().unwrap())
            .collect();
        let count = first_file(&input)?.1;
        assert_eq!(positions.len(), 2 * count - 1);
        assert!(
            positions
                .iter()
                .copied()
                .eq((1..=count).chain((1..count).rev()))
        );
        assert!(bench(&input, &[]).is_err());
        assert_eq!(fs::read_to_string(&output)?, csv);
        fs::remove_file(output)?;
        Ok(())
    }
}
