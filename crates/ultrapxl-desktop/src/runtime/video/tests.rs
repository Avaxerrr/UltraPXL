use super::*;
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

pub(crate) struct Recorded(mpsc::Receiver<(Value, Option<Revision>)>);

impl Recorded {
    pub(crate) fn try_recv(&self) -> Result<Value, mpsc::TryRecvError> {
        self.0.try_recv().map(|(cmd, _)| cmd)
    }
    pub(crate) fn try_iter(&self) -> impl Iterator<Item = Value> + '_ {
        self.0.try_iter().map(|(cmd, _)| cmd)
    }
}

impl Session {
    pub(crate) fn with_events() -> (Self, mpsc::Sender<(u64, Event)>) {
        let (mut session, _) = Self::record_commands();
        let (tx, rx) = mpsc::channel();
        session.rx = rx;
        (session, tx)
    }

    pub(crate) fn record_commands() -> (Self, Recorded) {
        let (tx, commands) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        (
            Self {
                tx,
                rx,
                selection: 0,
                child: Arc::default(),
            },
            Recorded(commands),
        )
    }
}

#[test]
fn shader_cache_is_optional_and_stays_in_the_profile() {
    assert!(shader_cache(Path::new("relative")).is_none());
    let profile = std::env::temp_dir().join(format!(
        "UltraPXL shader test {}",
        windows::core::GUID::new().unwrap().to_u128()
    ));
    std::fs::create_dir(&profile).unwrap();
    let dir = profile.join("VideoShaders");
    std::fs::write(&dir, b"occupied").unwrap();
    assert!(shader_cache(&profile).is_none());
    assert_eq!(std::fs::read(&dir).unwrap(), b"occupied");
    std::fs::remove_file(&dir).unwrap();
    let option = shader_cache(&profile).unwrap();
    assert!(dir.is_dir());
    assert_eq!(Some(option.clone()), shader_cache(&profile));
    assert_eq!(
        option,
        format!("--gpu-shader-cache-dir={}", dir.display()).as_str()
    );
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_dir(profile).unwrap();
}

#[test]
fn replacing_a_movie_discards_old_frames_and_eof_notifications() {
    let (mut s, commands) = Session::record_commands();
    let (events, rx) = mpsc::channel();
    s.rx = rx;
    for message in [
        json!({"event":"playback-restart"}),
        json!({"name":"eof-reached","data":true}),
        json!({"name":"time-pos","data":71.0}),
    ] {
        events.send((0, Event::Message(message))).unwrap();
    }
    let path = Path::new(r"C:\Video\第二部.mkv");
    assert!(s.replace(path, None));
    assert_eq!(
        commands.try_recv().unwrap(),
        json!(["loadfile", path, "replace"])
    );
    assert!(s.next().is_none());
    events
        .send((1, Event::Message(json!({"event":"playback-restart"}))))
        .unwrap();
    assert!(matches!(s.next(),Some(Event::Message(v)) if v["event"]=="playback-restart"));
}

#[test]
fn extensions_keep_subtitles_and_stills_out_of_video() {
    for extension in EXTENSIONS {
        let path = PathBuf::from(format!("clip.{}", extension.to_uppercase()));
        assert!(supported(&path));
        assert!(!ultrapxl_image::supported(&path));
    }
    assert!(subtitle(Path::new("clip.Srt")));
    assert!(!supported(Path::new("clip.srt")));
    assert!(!supported(Path::new("mp4")));
    assert!(!supported(Path::new("clip.mp4.jpg")));
}

fn check_rotated_previews(dir: &Path) {
    let cancel = ultrapxl_image::Cancellation::default();
    let mut strip = preview::Strip::default();
    for codec in ["libx264", "libx265"] {
        for angle in [90, 270] {
            let path = dir.join(format!("{codec}-{angle}.mp4"));
            let image = strip.decode(&path, &cancel).expect("rotated video preview");
            assert_eq!((image.width, image.height), (72, 128), "{path:?}");
            // Check entire rows away from the red/blue boundary. Sampling a
            // few pixels can miss repeated bands caused by a wrong row pitch.
            for (y, row) in image
                .as_bgra()
                .unwrap()
                .as_chunks::<{ 72 * 4 }>()
                .0
                .iter()
                .enumerate()
            {
                if (60..68).contains(&y) {
                    continue;
                }
                let blue = (y < 64) == (angle == 90);
                assert!(
                    row.as_chunks::<4>().0.iter().all(|&[b, g, r, a]| {
                        a == 255
                            && g < 60
                            && if blue {
                                b > 180 && r < 60
                            } else {
                                r > 180 && b < 60
                            }
                    }),
                    "{path:?} incorrect row {y}"
                );
            }
        }
    }
}

fn check_openings(hwnd: HWND, dir: &Path) {
    if !preview::Openings::available() {
        println!("Skipping opening pictures under memory pressure");
        return;
    }
    let mut cache = preview::Openings::start(hwnd as usize, false).unwrap();
    let paths = [90, 270].map(|a| dir.join(format!("previews/libx264-{a}.mp4")));
    let hdr = ["smpte2084", "arib-std-b67"].map(|t| dir.join(format!("previews/{t}.mp4")));
    if preview::Openings::can_map() {
        cache.prepare(hdr.to_vec(), true);
        let start = Instant::now();
        for path in &hdr {
            let rev = revision(path).unwrap();
            while cache.visible(path, rev, true).is_none() {
                assert!(start.elapsed() < Duration::from_secs(10), "{path:?}");
                std::thread::sleep(Duration::from_millis(4));
            }
            assert!(cache.visible(path, rev, false).is_none());
            assert_eq!(cache.hdr_revision(path), None);
        }
    }
    cache.prepare(hdr.iter().chain(&paths).cloned().collect(), false);
    let start = Instant::now();
    for i in [0, 1, 0] {
        let path = &paths[i];
        let rev = revision(path).unwrap();
        let frame = loop {
            if let Some(frame) = cache.visible(path, rev, false) {
                break frame;
            }
            assert!(start.elapsed() < Duration::from_secs(6), "{path:?}");
            std::thread::sleep(Duration::from_millis(4));
        };
        assert_eq!(cache.hdr_revision(path), None);
        assert_eq!((frame.width, frame.height), (540, 960));
        let [r, _, b, _] = frame.rgba(270, 100);
        assert!(if i == 0 {
            b > 180 && r < 60
        } else {
            r > 180 && b < 60
        });
    }
    // The SDR requests were processed last. Neither HDR file should have
    // produced an unmanaged opening picture, even after a reversal.
    for path in &hdr {
        assert!(
            cache
                .visible(path, revision(path).unwrap(), false)
                .is_none()
        );
    }
    drop(cache);
    let mut off = preview::Openings::start(hwnd as usize, true).unwrap();
    off.prepare(hdr.to_vec(), false);
    let start = Instant::now();
    for path in hdr.iter().chain(hdr.iter().rev()) {
        let rev = revision(path).unwrap();
        while off.visible(path, rev, false).is_none() {
            assert!(start.elapsed() < Duration::from_secs(6), "{path:?}");
            std::thread::sleep(Duration::from_millis(4));
        }
        assert_eq!(off.hdr_revision(path), Some(rev));
    }
}

fn check_timeline(path: PathBuf) {
    let mut timeline = preview::Timeline::start(0, path).unwrap();
    let mut frame_at = |fraction: f64| {
        let start = Instant::now();
        loop {
            if let Some((ms, frame)) = timeline.update(fraction, 9.) {
                assert!((ms as f64 - fraction * 9000.).abs() < 41.);
                assert_eq!((frame.width, frame.height), (192, 108));
                return frame;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "hover at {fraction}"
            );
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    let first = frame_at(0.15);
    let last = frame_at(0.85);
    assert_ne!(first.as_bgra(), last.as_bgra());
    assert!(Arc::ptr_eq(&first, &frame_at(0.15)));
}

#[test]
#[ignore = "run tools/Test-Video.ps1 with the optional playback runtime"]
fn silent_playback() {
    // Match window::run before starting any preview workers. Otherwise a
    // scaled desktop can give mpv a larger host than the requested pixels.
    // SAFETY: this isolated integration test owns the process and its windows.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::*;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dir = PathBuf::from(std::env::var_os("ULTRAPXL_VIDEO_DIR").unwrap());
    check_rotated_previews(&dir.join("previews"));
    check_timeline(dir.join("02.mp4"));
    // SAFETY: hidden, thread-owned window with no user data. Pump messages
    // while mpv creates its child, just as the viewer's window thread does.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            640,
            360,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        check_openings(hwnd, &dir);
        let mut paths = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| supported(p))
            .collect::<Vec<_>>();
        paths.sort();
        assert_eq!(paths.len(), 13);
        let mut strip = preview::Strip::default();
        for path in paths {
            let preview = strip.decode(&path, &ultrapxl_image::Cancellation::default());
            if path.ends_with("broken.mp4") {
                assert!(preview.is_none());
            } else {
                let image = preview.expect("missing video frame");
                assert_eq!((image.width, image.height), (128, 72));
                let pixels = image.as_bgra().unwrap().as_chunks::<4>().0;
                assert!(pixels.iter().all(|p| p[3] == 255));
                assert!(pixels.iter().any(|p| p[2] > 180 && p[0] < 80));
                assert!(pixels.iter().any(|p| p[0] > 180 && p[2] < 80));
            }
            let start = Instant::now();
            let file = path.file_name().unwrap().to_str().unwrap();
            let s = Session::start(hwnd as usize, hwnd as usize, path.clone(), false).unwrap();
            let mut ready = false;
            let mut sought = false;
            let mut restarted = false;
            let mut switched = false;
            let mut state = json!({});
            'play: loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                'events: while let Some(event) = s.next() {
                    match event {
                        Event::Message(v) if v["event"] == "playback-restart" => {
                            if !ready {
                                println!("{file} first restart {:?}", start.elapsed());
                                ready = true;
                                s.send(json!(["set_property", "pause", false]));
                            } else if sought {
                                restarted = true;
                            }
                        }
                        Event::Message(v) if v["event"] == "property-change" => {
                            state[v["name"].as_str().unwrap()] = v["data"].clone();
                            if ready && v["name"] == "time-pos" {
                                let t = v["data"].as_f64().unwrap_or_default();
                                if t > 0.35 && !sought {
                                    s.send(json!(["seek", 1.75, "absolute+exact"]));
                                    sought = true;
                                } else if restarted && t >= 1.75 {
                                    assert!(state["dwidth"].as_u64().is_some());
                                    if matches!(file, "02.mp4" | "tracks.mkv") {
                                        let tracks = state["track-list"].as_array().unwrap();
                                        assert!(tracks.iter().any(|t| t["type"] == "sub"
                                            && t["external"] == (file == "02.mp4")));
                                        if !switched {
                                            assert_eq!(state["audio-codec-name"], "aac");
                                            if file == "tracks.mkv" {
                                                s.send(json!(["set_property", "aid", 2]));
                                                s.send(json!(["set_property", "sid", 1]));
                                                switched = true;
                                                continue;
                                            }
                                        }
                                        if switched
                                            && (state["audio-codec-name"] != "opus"
                                                || !tracks.iter().any(|t| {
                                                    t["type"] == "sub" && t["selected"] == true
                                                }))
                                        {
                                            continue;
                                        }
                                        if state["audio-params"].is_null()
                                            || state["current-ao"].is_null()
                                            || !state["avsync"]
                                                .as_f64()
                                                .is_some_and(|d| d.abs() < 0.1)
                                        {
                                            continue;
                                        }
                                        assert_eq!(state["audio-params"]["samplerate"], 48000);
                                        for (kind, key) in
                                            [("video", "video-bitrate"), ("audio", "audio-bitrate")]
                                        {
                                            let stream = tracks
                                                .iter()
                                                .find(|t| {
                                                    t["type"] == kind && t["selected"] == true
                                                })
                                                .unwrap();
                                            let rate = stream["demux-bitrate"]
                                                .as_f64()
                                                .filter(|n| *n > 0.)
                                                .or_else(|| state[key].as_f64());
                                            // mpv can report the new codec and A/V sync before
                                            // the first live bitrate sample after a track switch.
                                            // Keep the same deadline and require both rates to pass.
                                            if !rate.is_some_and(|n| n > 0.) {
                                                continue 'events;
                                            }
                                        }
                                        println!("Audio output {}", state["current-ao"]);
                                    }
                                    println!(
                                        "{} {} {}s audio {} sync {}",
                                        state["video-format"],
                                        state["hwdec-current"],
                                        t,
                                        state["audio-codec-name"],
                                        state["avsync"]
                                    );
                                    assert_ne!(file, "broken.mp4");
                                    break 'play;
                                }
                            }
                        }
                        Event::Error(e) => {
                            assert_eq!(file, "broken.mp4", "{e} {state}");
                            assert!(!ready);
                            break 'play;
                        }
                        _ => {}
                    }
                }
                assert!(start.elapsed().as_secs() < 8, "{file} {state}");
                std::thread::sleep(Duration::from_millis(3));
            }
            if path.ends_with("02.mp4") {
                check_capture(&s);
            }
        }
        drop(strip);
        check_timing(hwnd, &dir);
        check_switches(hwnd, &dir);
        DestroyWindow(hwnd);
    }
}

fn check_capture(session: &Session) {
    use capture::{Capture, Output};
    session.send(json!(["set_property", "pause", true]));
    for save in [false, true] {
        let (capture, cmd) = Capture::start(0, save).unwrap();
        session.send(cmd);
        let start = Instant::now();
        loop {
            // SAFETY: dispatch messages for this test's hidden host while
            // the player reads its surface. Never touch the clipboard.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            if let Some(output) = capture.poll() {
                let image = match output {
                    Output::Copy(image) if !save => image,
                    Output::Save(bytes) if save => ultrapxl_image::Decoder::video_frame(
                        &bytes,
                        8 << 20,
                        &ultrapxl_image::Cancellation::default(),
                    )
                    .unwrap(),
                    _ => panic!("frame capture failed"),
                };
                assert_eq!((image.width, image.height), (1280, 720));
                assert!(
                    image
                        .as_bgra()
                        .unwrap()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[2] > 180 && p[0] < 80)
                );
                break;
            }
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

// Exercise the same IPC connection across changes in codec, resolution,
// tracks and direction. Each test source contains silence or no sound.
fn check_switches(hwnd: HWND, dir: &Path) {
    let clips = [
        ("02.mp4", "h264", "aac"),
        ("switch/vp8.webm", "vp8", "vorbis"),
        ("switch/archive.mkv", "ffv1", "flac"),
        ("switch/avc.mp4", "h264", "ac3"),
        ("switch/legacy.avi", "mpeg4", "mp3"),
        ("previews/smpte2084.mp4", "hevc", ""),
        ("switch/hevc.mkv", "hevc", "eac3"),
        ("previews/arib-std-b67.mp4", "hevc", ""),
        ("04.mkv", "hevc", ""),
        ("06.mp4", "av1", ""),
        ("tracks.mkv", "h264", "aac"),
    ];
    let rounds = std::env::var("ULTRAPXL_SWITCH_ROUNDS")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 100);
    let mut session =
        Session::start(hwnd as usize, hwnd as usize, dir.join(clips[0].0), false).unwrap();
    let mut timings = vec![];
    for (i, &(name, video, audio)) in clips
        .iter()
        .chain(clips.iter().rev())
        .cycle()
        .take(rounds * clips.len() * 2)
        .enumerate()
    {
        let start = Instant::now();
        if i > 0 {
            session.park();
            let path = dir.join(name);
            let prediction = match name {
                "previews/smpte2084.mp4" => revision(&path),
                // Simulate a cached entry that has since been replaced.
                "previews/arib-std-b67.mp4" => Some(Revision::default()),
                _ => None,
            };
            assert!(session.replace(&path, prediction));
        }
        let mut props = json!({});
        let mut started = false;
        let mut sought = false;
        'clip: loop {
            // SAFETY: pump the test thread's hidden window while mpv draws.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            while let Some(event) = session.next() {
                match event {
                    Event::Opened { hdr_off, .. } => {
                        assert_eq!(hdr_off, name == "previews/smpte2084.mp4")
                    }
                    Event::Error(e) => panic!("{name}: {e}"),
                    Event::Message(v) if v["event"] == "property-change" => {
                        props[v["name"].as_str().unwrap()] = v["data"].clone();
                    }
                    Event::Message(v) if v["event"] == "playback-restart" => {
                        if !started {
                            if i > 0 {
                                timings.push(start.elapsed().as_millis());
                                assert_eq!(props["pause"], true, "{name} {props}");
                                assert!(props["duration"].as_f64().unwrap() > 2.);
                            }
                            match name {
                                "previews/smpte2084.mp4" => {
                                    assert_eq!(props[TRANSFER], "pq");
                                    assert_eq!(props["video-out-params/gamma"], "bt.1886");
                                }
                                "previews/arib-std-b67.mp4" => {
                                    assert_eq!(props[TRANSFER], "hlg");
                                    assert_eq!(props["video-out-params/gamma"], "hlg");
                                }
                                _ => assert!(hdr_format(&props[TRANSFER]).is_none()),
                            }
                            session.send(json!(["seek", 1.25, "absolute+exact"]));
                            started = true;
                        } else if !sought {
                            session.send(json!(["set_property", "pause", false]));
                            sought = true;
                        }
                    }
                    _ => (),
                }
                if sought && props["time-pos"].as_f64().unwrap_or(0.) > 1.35 {
                    assert_eq!(props["video-format"], video, "{name} {props}");
                    assert_eq!(
                        props["audio-codec-name"].as_str().unwrap_or_default(),
                        audio,
                        "{name} {props}"
                    );
                    assert!(
                        props["track-list"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|track| track["type"] == "video")
                    );
                    break 'clip;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "switch {i} {name}: {props}"
            );
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    timings.sort_unstable();
    println!(
        "{} replacements, median {} ms, p95 {} ms",
        timings.len(),
        timings[timings.len() / 2],
        timings[timings.len() * 95 / 100]
    );
}

// Exercise the actual mpv clock and file boundary. The source is digital silence.
fn check_timing(hwnd: HWND, dir: &Path) {
    let mut player =
        Session::start(hwnd as usize, hwnd as usize, dir.join("02.mp4"), true).unwrap();
    let mut props = json!({});
    let mut starts = 0;
    let pump = |player: &Session,
                props: &mut Value,
                starts: &mut usize,
                done: &dyn Fn(&Value, usize) -> bool| {
        let start = Instant::now();
        loop {
            // SAFETY: messages belong to this test's hidden window thread.
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = player.next() {
                match e {
                    Event::Error(msg) => panic!("timing test: {msg}"),
                    Event::Message(v) if v["event"] == "property-change" => {
                        props[v["name"].as_str().unwrap()] = v["data"].clone();
                    }
                    Event::Message(v) if v["event"] == "playback-restart" => *starts += 1,
                    _ => (),
                }
                if done(props, *starts) {
                    return;
                }
            }
            assert!(
                start.elapsed().as_secs() < 6,
                "restart {starts}, audio {}, sub {}, time {}, loop {} / {}, scale {}",
                props["audio-delay"],
                props["sub-delay"],
                props["time-pos"],
                props["ab-loop-a"],
                props["ab-loop-b"],
                props["sub-scale"]
            );
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    // mpv may report its decoder just after the first restart. Wait for
    // both asynchronous observations before checking software-only mode.
    pump(&player, &mut props, &mut starts, &|p, n| {
        n > 0 && p["hwdec-current"].is_string()
    });
    assert_eq!(props["hwdec-current"], "no");
    for (key, value) in [
        ("audio-delay", 0.1),
        ("sub-delay", -0.25),
        ("sub-scale", 1.5),
        ("ab-loop-a", 1.),
        ("ab-loop-b", 2.),
    ] {
        player.send(json!(["set_property", key, value]));
    }
    player.send(json!(["seek", 1., "absolute+exact"]));
    player.send(json!(["set_property", "pause", false]));
    pump(&player, &mut props, &mut starts, &|p, _| {
        p["time-pos"].as_f64().is_some_and(|t| t >= 1.6)
    });
    assert_eq!(props["audio-delay"], 0.1);
    assert_eq!(props["sub-delay"], -0.25);
    assert_eq!(props["sub-scale"], 1.5);
    pump(&player, &mut props, &mut starts, &|p, _| {
        p["time-pos"]
            .as_f64()
            .is_some_and(|t| (0.95..1.45).contains(&t))
    });
    player.park();
    assert!(player.replace(&dir.join("tracks.mkv"), None));
    starts = 0;
    pump(&player, &mut props, &mut starts, &|p, n| {
        n > 0
            && p["audio-delay"].as_f64() == Some(0.)
            && p["sub-delay"].as_f64() == Some(0.)
            && !p["ab-loop-a"].is_number()
            && !p["ab-loop-b"].is_number()
    });
    println!("Software decode, audio/subtitle timing, A–B wrap and file reset passed");
}
