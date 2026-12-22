use super::*;
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

impl Session {
    pub(crate) fn record_commands() -> (Self, mpsc::Receiver<Value>) {
        let (tx, commands) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        (
            Self {
                tx,
                rx,
                child: Arc::default(),
            },
            commands,
        )
    }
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
    for codec in ["libx264", "libx265"] {
        for angle in [90, 270] {
            let path = dir.join(format!("{codec}-{angle}.mp4"));
            let image = decode_thumbnail(&path, &cancel).expect("rotated video preview");
            assert_eq!((image.width, image.height), (72, 128), "{path:?}");
            // Check entire rows away from the red/blue boundary. Sampling a
            // few pixels can miss repeated bands caused by a wrong row pitch.
            for (y, row) in image.pixels.as_chunks::<{ 72 * 4 }>().0.iter().enumerate() {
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

#[test]
#[ignore = "run tools/Test-Video.ps1 with the optional playback runtime"]
fn silent_playback() {
    let dir = PathBuf::from(std::env::var_os("ULTRAPXL_VIDEO_DIR").unwrap());
    check_rotated_previews(&dir.join("previews"));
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
        let mut paths = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| supported(p))
            .collect::<Vec<_>>();
        paths.sort();
        assert_eq!(paths.len(), 13);
        for path in paths {
            let preview = decode_thumbnail(&path, &ultrapxl_image::Cancellation::default());
            if path.ends_with("broken.mp4") {
                assert!(preview.is_none());
            } else {
                let image = preview.expect("missing video frame");
                assert_eq!((image.width, image.height), (128, 72));
                let pixels = image.pixels.as_chunks::<4>().0;
                assert!(pixels.iter().all(|p| p[3] == 255));
                assert!(pixels.iter().any(|p| p[2] > 180 && p[0] < 80));
                assert!(pixels.iter().any(|p| p[0] > 180 && p[2] < 80));
            }
            let start = Instant::now();
            let file = path.file_name().unwrap().to_str().unwrap();
            let s = Session::start(hwnd as usize, hwnd as usize, path.clone()).unwrap();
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
                while let Some(event) = s.next() {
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
        }
        DestroyWindow(hwnd);
    }
}
