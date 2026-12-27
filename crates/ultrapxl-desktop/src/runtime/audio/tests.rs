use super::*;

#[test]
fn only_the_current_manual_load_waits_for_a_snapshot() {
    let mut entries = Entries::default();
    let load = json!(["loadfile", "song", "replace"]);
    let last = |token: u64| json!({"request_id": token * REQUEST_STRIDE + SNAPSHOT.len() as u64});
    entries.request(1, &load);
    entries.request(2, &load);
    entries.request(3, &json!(["loadfile", "next", "append"]));
    entries.route(&mut last(1));
    entries.route(&mut json!({"request_id": 2 * REQUEST_STRIDE + 1}));
    assert_eq!(entries.opening, Some(2));
    entries.route(&mut last(2));
    assert!(entries.opening.is_none());
    entries.request(4, &load);
    entries.route(&mut json!({"request_id": 4 * REQUEST_STRIDE, "error":"failed"}));
    assert!(entries.opening.is_none());
}

#[test]
#[ignore = "requires the optional mpv runtime and generated fixtures"]
fn decoded_audio_replacement_replies() {
    let dir = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap())
        .with_file_name("audio-fixtures");
    let files = [("01.mp3", "mp3"), ("02.flac", "flac"), ("03.opus", "opus")];
    let started = Instant::now();
    let deck = Deck::start(0).unwrap();
    for step in 0..=16 {
        let index = [0, 1, 2, 1][step % 4];
        let (name, codec) = files[index];
        let start = if step == 0 { started } else { Instant::now() };
        deck.set("pause", true);
        deck.load(&Track::file(dir.join(name)), false);
        deck.set("pause", false);
        let mut loaded = None;
        loop {
            assert!(start.elapsed() < Duration::from_secs(4), "{name}");
            let Some(v) = deck.next() else {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            assert!(v["event"] != "failed" && v["reason"] != "error", "{v}");
            if v["event"] == "file-loaded" {
                loaded = Some(start.elapsed());
            }
            if v["name"] == "audio-codec-name" && !v["data"].is_null() {
                assert_eq!(v["data"], codec);
                if let Some(ready) = loaded {
                    eprintln!(
                        "audio step={step} file={name} loaded_us={} codec_us={}",
                        ready.as_micros(),
                        start.elapsed().as_micros()
                    );
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[test]
#[ignore = "requires the optional mpv runtime and generated fixtures"]
fn decoded_audio_analysis() {
    let path = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap());
    let cancel = ultrapxl_image::Cancellation::default();
    let now = Instant::now();
    let job = analysis::Job::start(0, path.clone(), 30., false, true).unwrap();
    let mut waveform = false;
    for r in &job.rx {
        if let analysis::Result::Wave(samples) = r {
            eprintln!(
                "{} bins and {} frames in {:?}",
                samples.peaks.len(),
                samples.spectrum.len(),
                now.elapsed()
            );
            if samples.spectrum.len() < 590 {
                continue;
            }
            assert!((590..=610).contains(&samples.spectrum.len()));
            assert!(samples.spectrum[5][5] > samples.spectrum[5][1]);
            waveform = true;
        }
    }
    assert!(waveform);
    let (frame, png) = crate::runtime::video::preview::artwork(
        &path.with_file_name("audio-fixtures").join("01.mp3"),
        &cancel,
    )
    .expect("attached art");
    assert_eq!(frame.width, 512);
    assert!(png.starts_with(b"\x89PNG"));
    let long = path.with_file_name("long.flac");
    let start = Instant::now();
    let run = |path: PathBuf| {
        analysis::Job::start(0, path, 1861., false, false)
            .unwrap()
            .rx
            .iter()
            .filter_map(|r| match r {
                analysis::Result::Wave(w) => Some(w),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let results = run(long.clone());
    let last = results.last().unwrap();
    assert_eq!(last.peaks.len(), 1600);
    assert!(last.spectrum.is_empty());
    eprintln!(
        "31 min waveform in {:?}, {} updates",
        start.elapsed(),
        results.len()
    );
    let hit = run(long);
    assert!(Arc::ptr_eq(last, &hit[0]));
}

#[test]
#[ignore = "requires the optional mpv runtime and generated fixtures"]
fn decoded_audio_formats() {
    let dir =
        PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap()).with_file_name("formats");
    let mut count = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        assert!(song(&path));
        let d = Deck::start(0).unwrap();
        d.load(&Track::file(path.clone()), false);
        d.set("pause", false);
        let now = Instant::now();
        let (mut codec, mut output, mut rate, mut seek, mut advanced) =
            (String::new(), false, 0, false, false);
        while now.elapsed() < Duration::from_secs(4) {
            if let Some(v) = d.next() {
                let data = &v["data"];
                if v["event"] == "end-file" || v["event"] == "failed" {
                    panic!("{path:?} {v}")
                }
                if data.is_null() {
                    continue;
                }
                match v["name"].as_str().unwrap_or_default() {
                    "audio-codec-name" => codec = data.as_str().unwrap().into(),
                    "current-ao" => output = data == "null",
                    "audio-params" => {
                        rate = data["samplerate"].as_u64().unwrap_or_default();
                        if path.ends_with("hires.flac") {
                            assert_eq!(rate, 192000);
                            assert_eq!(data["channel-count"], 8, "{data}");
                        }
                    }
                    "time-pos" if data.as_f64().unwrap() > 1.9 && seek => {
                        advanced = true;
                        break;
                    }
                    "time-pos" if data.as_f64().unwrap() > 0.08 && !seek => {
                        d.send(json!(["seek", 2, "absolute+exact"]));
                        seek = true
                    }
                    _ => {}
                }
            } else {
                std::thread::sleep(Duration::from_millis(8))
            }
        }
        eprintln!(
            "{:?} {codec} {rate} Hz, null output {output}, seek {advanced}",
            path.file_name().unwrap()
        );
        assert!(!codec.is_empty() && output && rate > 0 && advanced);
        count += 1;
    }
    assert!(count >= 24);
}

/// Measure a continuous two-file render independently of the audio device.
/// Both inputs are exactly one second at 48 kHz with the same phase.
#[test]
#[ignore = "requires the optional mpv runtime and generated fixtures"]
fn decoded_audio_output() {
    let input = PathBuf::from(std::env::var_os("ULTRAPXL_ANALYSIS").unwrap())
        .with_file_name("calibration.flac");
    let render = |label: &str, option: &str| {
        let output = input.with_file_name(format!("{label}.raw"));
        let mut child = player_command()
            .unwrap()
            .args([
                "--player-operation-mode=cplayer",
                "--no-video",
                "--ao=pcm",
                "--ao-pcm-waveheader=no",
                "--audio-format=s16",
                "--audio-channels=mono",
                "--audio-samplerate=48000",
                "--gapless-audio=yes",
                "--prefetch-playlist=yes",
                "--idle=no",
                "--keep-open=no",
                option,
            ])
            .arg(format!("--ao-pcm-file={}", output.display()))
            .arg("--")
            .arg(&input)
            .arg(&input)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(8) {
                let _ = child.kill();
                panic!("Offline audio render stalled")
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(child.wait().unwrap().success());
        let raw = std::fs::read(&output).unwrap();
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|&b| i16::from_le_bytes(b))
            .collect::<Vec<_>>()
    };
    let base = render("flat", "--speed=1");
    assert_eq!(base.len(), 96000);
    assert!(
        base[..48000]
            .iter()
            .zip(&base[48000..])
            .all(|(&a, &b)| a.abs_diff(b) <= 3)
    );
    let peak = |v: &[i16]| v[3000..43000].iter().copied().max().unwrap() as f32;
    let eq = render("band", "--af=lavfi=[equalizer=f=1000:t=o:w=1:g=-6]");
    let gain = render("gain", "--replaygain=track");
    let rate = render("rate", "--speed=1.25");
    eprintln!(
        "PCM frames {}, at 1.25x {}, peaks flat {}, -6 dB band {}, ReplayGain {}",
        base.len(),
        rate.len(),
        peak(&base),
        peak(&eq),
        peak(&gain)
    );
    for output in [&eq, &gain] {
        assert!((0.47..0.53).contains(&(peak(output) / peak(&base))))
    }
    assert!((74000..79500).contains(&rate.len()));
    let mut prefs = crate::prefs::Listening::default();
    prefs.volume = 200;
    let filters = crate::viewer::audio::filters(prefs);
    let boost = render("boost", &format!("--af={filters}"));
    let loud = render("loud", &format!("--af=lavfi=[volume=8],{filters}"));
    eprintln!("200% peak {}, overload peak {}", peak(&boost), peak(&loud));
    assert!((1.98..2.02).contains(&(peak(&boost) / peak(&base))));
    assert!((0.96..0.995).contains(&(peak(&loud) / 32768.)));
    assert!(loud.iter().all(|v| v.unsigned_abs() < 32767));
}
