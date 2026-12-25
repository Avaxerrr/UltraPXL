use super::*;
use std::{fs, time::SystemTime};

fn format_recipe(fmt: &str) -> Recipe {
    Recipe {
        output: Output {
            format: fmt.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
#[test]
fn untouched_streams_survive_independent_edits() {
    let s = Source {
        video: "h264".into(),
        width: 640,
        height: 360,
        audio: vec!["aac".into(), "aac".into()],
        subs: vec![(3, "mov_text".into())],
        seconds: 10.,
        ..Source::default()
    };
    let mut r = format_recipe("mp4");
    let plan = |r: &Recipe| {
        Plan::new(Kind::Video, r, &s, None).map(|p| (p.video, p.audio, p.all_audio, p.subs))
    };
    assert_eq!(
        plan(&r).unwrap(),
        (Some("copy"), Some("copy"), true, vec![3])
    );
    r.edits.mute = true;
    assert_eq!(plan(&r).unwrap().0, Some("copy"));
    assert_eq!(plan(&r).unwrap().1, None);
    r.edits.mute = false;
    r.edits.gain = -7.;
    assert_eq!(plan(&r).unwrap().0, Some("copy"));
    assert_eq!(plan(&r).unwrap().1, Some("aac"));
    r.edits.gain = 0.;
    r.edits.flip_y = true;
    assert_eq!(plan(&r).unwrap().1, Some("copy"));
    r.output.mode = "copy".into();
    assert!(plan(&r).is_err());
    r.output.mode = "lossless".into();
    assert!(plan(&r).is_err());
    r.output.format = "mkv".into();
    assert_eq!(plan(&r).unwrap().0, Some("ffv1"));
}
#[test]
fn cuts_and_ranges_obey_source_time_and_speed() {
    let s = Source {
        seconds: 20.,
        audio: vec!["flac".into()],
        ..Default::default()
    };
    let mut r = format_recipe("wav");
    r.edits.start = 5.;
    r.edits.end = 17.;
    r.edits.speed = 200;
    assert_eq!(Plan::new(Kind::Audio, &r, &s, None).unwrap().seconds, 6.);
    r.edits.cut = true;
    let p = Plan::new(Kind::Audio, &r, &s, None).unwrap();
    assert_eq!(p.seconds, 4.);
    assert_eq!(p.spans.len(), 2);
    assert_eq!(p.spans[1].begin, 17.);
    r.edits.start = 0.;
    r.edits.end = 20.;
    assert!(Plan::new(Kind::Audio, &r, &s, None).is_err());
}
fn ff(src: &Path, args: &[&str], dest: Option<&Path>) -> Vec<u8> {
    let mut c = Command::new(ffmpeg().unwrap());
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-n"]);
    if !src.as_os_str().is_empty() {
        c.arg("-i").arg(src);
    }
    c.args(args);
    if let Some(path) = dest {
        c.arg(path);
    }
    let out = c.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
#[ignore = "Requires the optional FFmpeg editing runtime. Generated media is never played."]
fn silent_av_exports() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("UltraPXL {nonce}"));
    fs::create_dir(&root).unwrap();
    let empty = Path::new("");
    let movie = root.join("sample 1.mp4");
    let sound = root.join("sample 2.flac");
    let job = Job::default();
    ff(
        empty,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=192x128:rate=24",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "24",
            "-c:a",
            "aac",
        ],
        Some(&movie),
    );
    ff(
        empty,
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.125*sin(2*PI*(440*t+23.125*t*t)):s=48000",
            "-t",
            "3",
            "-c:a",
            "flac",
        ],
        Some(&sound),
    );
    let hdr = root.join("wide.mp4");
    ff(
        &movie,
        &[
            "-color_primaries",
            "bt2020",
            "-colorspace",
            "bt2020nc",
            "-color_trc",
            "smpte2084",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p10le",
            "-t",
            "0.5",
            "-an",
        ],
        Some(&hdr),
    );
    let mut h = format_recipe("mp4");
    assert!(
        describe(&hdr, Kind::Video, &h, &job)
            .unwrap()
            .contains("original stream")
    );
    h.edits.width = 128;
    assert!(
        describe(&hdr, Kind::Video, &h, &job)
            .unwrap_err()
            .contains("HDR")
    );
    let unreadable = root.join("bad.mkv");
    fs::write(&unreadable, b"Not a valid Matroska file").unwrap();
    assert!(info(&unreadable, &job).is_err());
    let source = fs::read(&movie).unwrap();
    assert_eq!(info(&movie, &job).unwrap(), (192, 128, 3., 24.));
    let longer = root.join("longer.mp4");
    ff(
        empty,
        &[
            "-stream_loop",
            "5",
            "-i",
            movie.to_str().unwrap(),
            "-c",
            "copy",
        ],
        Some(&longer),
    );
    for (file, seconds) in [(&movie, 3.), (&longer, 18.)] {
        let at = std::time::Instant::now();
        let thumb = strip(file, seconds, &job).unwrap();
        assert_eq!(
            (thumb.width, thumb.height, thumb.pixels.len()),
            (960, 54, 960 * 54 * 4)
        );
        let rows = thumb.pixels.as_chunks::<{ 960 * 4 }>().0.iter();
        assert!(rows.clone().any(|r| r[0..384] != r[9 * 384..]));
        for i in 0..10 {
            assert!(rows.clone().any(|r| {
                r[i * 384..(i + 1) * 384]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|px| px[0] > 100 && px[3] == 255)
            }));
        }
        eprintln!("{seconds}s source strip in {:?}", at.elapsed());
    }
    let mut r = format_recipe("mp4");
    let copy = root.join("original-streams.mp4");
    assert!(
        describe(&movie, Kind::Video, &r, &job)
            .unwrap()
            .contains("original stream")
    );
    export(&movie, Kind::Video, &r, &copy, &job).unwrap();
    let subtitle = root.join("captions.srt");
    fs::write(&subtitle, "1\n00:00:00,100 --> 00:00:02,900\nHello\n").unwrap();
    let tracks = root.join("tracks.mkv");
    ff(
        &movie,
        &[
            "-i",
            subtitle.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "0:a",
            "-map",
            "0:a",
            "-map",
            "1:s",
            "-c",
            "copy",
        ],
        Some(&tracks),
    );
    let mut multi = format_recipe("mkv");
    for (end, name) in [(0., "remux.mkv"), (2., "trimmed.mkv")] {
        multi.edits.end = end;
        let dest = root.join(name);
        export(&tracks, Kind::Video, &multi, &dest, &job).unwrap();
        let probe = Source::read(&dest, &job).unwrap();
        assert_eq!((probe.audio.len(), probe.subs.len()), (2, 1));
    }
    let packets = |p: &Path| {
        ff(
            p,
            &["-map", "0:v", "-c", "copy", "-f", "data", "pipe:1"],
            None,
        )
    };
    assert_eq!(packets(&movie), packets(&copy));
    assert!(export(&movie, Kind::Video, &r, &movie, &job).is_err());
    r.output.mode = "copy".into();
    r.edits.start = 1.;
    r.edits.end = 2.;
    export(&movie, Kind::Video, &r, &root.join("fast.mp4"), &job).unwrap();
    r.output.mode = "auto".into();
    r.edits.crop = Some([0, 0, 128, 96]);
    r.edits.turns = 1;
    r.edits.flip_x = true;
    r.edits.brightness = -5;
    r.edits.saturation = 20;
    let prev = preview(&movie, &r, 1.2, 96, &job).unwrap();
    assert_eq!(
        (prev.width, prev.height, prev.pixels.len()),
        (72, 96, 72 * 96 * 4)
    );
    sample(&movie, Kind::Video, &r, 1., &root.join("sample.mp4"), &job).unwrap();
    r.edits.cut = true;
    r.edits.speed = 125;
    let cut = root.join("cut.mp4");
    export(&movie, Kind::Video, &r, &cut, &job).unwrap();
    let dim = info(&cut, &job).unwrap();
    assert_eq!((dim.0, dim.1), (96, 128));
    assert!((dim.2 - 1.6).abs() < 0.12, "duration {}", dim.2);
    let pcm = |p: &Path| ff(p, &["-f", "s32le", "pipe:1"], None);
    let original = pcm(&sound);
    let mut t = format_recipe("wav");
    t.edits.start = 1.;
    t.edits.end = 2.;
    let wave = root.join("piece.wav");
    export(&sound, Kind::Audio, &t, &wave, &job).unwrap();
    assert!(pcm(&wave) == original[192000..384000]);
    t.edits.cut = true;
    let wave = root.join("removed.wav");
    export(&sound, Kind::Audio, &t, &wave, &job).unwrap();
    assert!(pcm(&wave) == [&original[..192000], &original[384000..]].concat());
    // Test a deliberate sample-rate and channel change with triangular dither.
    t.output.depth = 16;
    t.output.sample_rate = 44100;
    t.output.channels = 2;
    t.output.dither = true;
    let dest = root.join("resampled.wav");
    export(&sound, Kind::Audio, &t, &dest, &job).unwrap();
    let resampled = Source::read(&dest, &job).unwrap();
    assert_eq!(
        (resampled.rate, resampled.channels, resampled.bits),
        (44100, 2, 16)
    );
    t.output = Output::default();
    let art = root.join("cover.jpg");
    ff(&movie, &["-frames:v", "1"], Some(&art));
    t.edits.artwork = Some(art);
    t.edits.title = "Audio test".into();
    t.edits.fade_in = 0.3;
    t.edits.fade_out = 0.5;
    t.edits.normalize = true;
    t.edits.gain = -3.;
    t.output.format = "flac".into();
    t.output.limiter = true;
    let tagged = root.join("album.flac");
    export(&sound, Kind::Audio, &t, &tagged, &job).unwrap();
    assert!(Source::read(&tagged, &job).unwrap().cover.is_some());
    sample(&sound, Kind::Audio, &t, 0., &root.join("clip.m4a"), &job).unwrap();
    let extract = root.join("extract.m4a");
    export(&movie, Kind::Video, &format_recipe("m4a"), &extract, &job).unwrap();
    assert!(Source::read(&extract, &job).unwrap().video.is_empty());
    // Compare raw planes to the original decoding over the same 12 frames.
    let video_pixels = |path: &Path| {
        ff(
            path,
            &[
                "-frames:v",
                "12",
                "-an",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "rawvideo",
                "pipe:1",
            ],
            None,
        )
    };
    let yuv = video_pixels(&movie);
    assert_eq!(yuv.len(), 192 * 128 * 3 / 2 * 12);
    for &(fmt, codec) in &[
        ("mp4", "h264"),
        ("mp4", "hevc"),
        ("mkv", "ffv1"),
        ("mov", "prores"),
        ("mp4", "av1"),
        ("webm", "vp9"),
        ("gif", "auto"),
        ("webp", "auto"),
        ("png", "auto"),
    ] {
        let mut r = format_recipe(fmt);
        r.edits.end = 0.5;
        r.output.codec = codec.into();
        let dest = root.join(format!("video-{codec}.{fmt}"));
        describe(&movie, Kind::Video, &r, &job).unwrap();
        export(&movie, Kind::Video, &r, &dest, &job)
            .unwrap_or_else(|msg| panic!("{fmt} {codec} {msg}"));
        assert!(dest.metadata().unwrap().len() > 100);
        if matches!(fmt, "mp4" | "mkv" | "webm" | "mov") {
            let encoded = video_pixels(&dest);
            assert_eq!(yuv.len(), encoded.len());
            let mse = yuv
                .iter()
                .zip(encoded)
                .map(|(x, y)| f64::from(x.abs_diff(y)).powi(2))
                .sum::<f64>()
                / yuv.len() as f64;
            let psnr = 10. * (255. * 255. / mse).log10();
            eprintln!("{codec} YUV PSNR {psnr:.2} dB");
            assert!(psnr > 28.);
            if codec == "ffv1" {
                assert_eq!(mse, 0.)
            }
        }
    }
    for &(fmt, codec) in &[
        ("mp3", "auto"),
        ("m4a", "alac"),
        ("m4a", "aac"),
        ("aac", "auto"),
        ("ogg", "auto"),
        ("opus", "auto"),
        ("aiff", "pcm"),
        ("wav", "float"),
    ] {
        let mut r = format_recipe(fmt);
        r.edits.end = 0.5;
        r.output.codec = codec.into();
        let dest = root.join(format!("audio-{codec}.{fmt}"));
        describe(&sound, Kind::Audio, &r, &job).unwrap();
        export(&sound, Kind::Audio, &r, &dest, &job)
            .unwrap_or_else(|msg| panic!("{fmt} {codec} {msg}"));
        assert_eq!(Source::read(&dest, &job).unwrap().audio.len(), 1);
        let decoded = pcm(&dest);
        if matches!(codec, "pcm" | "float" | "alac") {
            assert!(decoded == original[..96000], "{codec}")
        } else {
            let peak = decoded
                .as_chunks::<4>()
                .0
                .iter()
                .map(|x| i16::from_le_bytes([x[2], x[3]]).unsigned_abs())
                .max()
                .unwrap_or(0);
            assert!((1000..8000).contains(&peak), "Peak {peak} for {fmt}");
        }
    }
    // Cancellation must terminate the running process, not just its startup.
    let mut c = process::command().unwrap();
    c.args([
        "-loglevel",
        "error",
        "-progress",
        "pipe:1",
        "-re",
        "-f",
        "lavfi",
        "-i",
        "anullsrc",
        "-t",
        "10",
        "-f",
        "null",
        "-",
    ]);
    let cancel = Job::default();
    let token = cancel.clone();
    let timer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        token.cancel();
    });
    let start = std::time::Instant::now();
    assert_eq!(
        process::run(&mut c, &cancel, Mode::Export(10.)).unwrap_err(),
        "Cancelled."
    );
    timer.join().unwrap();
    eprintln!("Cancelled running FFmpeg after {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 5);
    assert!(fs::read(&movie).unwrap() == source);
    job.cancel();
    let cancelled = root.join("cancel.mp4");
    assert!(export(&movie, Kind::Video, &r, &cancelled, &job).is_err());
    assert!(!cancelled.exists());
    for entry in fs::read_dir(&root).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::remove_dir(root).unwrap();
}
