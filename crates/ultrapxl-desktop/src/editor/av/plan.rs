//! One export plan powers both the confirmation and FFmpeg command.
use super::super::{AUDIO, FRAME_FORMATS, VIDEO, codecs};
use super::{Edits, Kind, Output, Recipe, Source};

#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub begin: f64,
    pub end: f64,
}

pub(super) struct Plan<'a> {
    pub e: &'a Edits,
    pub o: &'a Output,
    pub s: &'a Source,
    pub spans: Vec<Span>,
    pub seconds: f64,
    pub speed: f64,
    pub hardware: bool,
    pub video: Option<&'static str>,
    pub audio: Option<&'static str>,
    pub all_audio: bool,
    pub subs: Vec<u32>,
    pub cover: bool,
    pub timed: bool,
    pub sample: bool,
    pub width: u32,
    pub height: u32,
    pub offset: f64,
    pub total: f64,
}

fn video_codec(o: &Output, s: &Source) -> Result<&'static str, String> {
    let compatible = if let Some(frame) = FRAME_FORMATS.iter().find(|&&f| f == o.format) {
        std::slice::from_ref(frame)
    } else if VIDEO.contains(&o.format.as_str()) {
        let choices = &codecs(&o.format)[1..];
        if choices.is_empty() {
            return Err("Choose a supported video format.".into());
        }
        choices
    } else {
        return Err("Choose a supported video format.".into());
    };
    if o.codec == "auto" {
        if o.mode == "lossless" && o.format == "mkv" {
            return Ok("ffv1");
        }
        if s.color.transfer().is_some() && !o.tone_map && compatible.contains(&"hevc") {
            return Ok("hevc");
        }
        return Ok(compatible
            .iter()
            .copied()
            .find(|&x| x == s.video)
            .unwrap_or(compatible[0]));
    }
    compatible
        .iter()
        .copied()
        .find(|&x| x == o.codec)
        .ok_or_else(|| "That video encoder is not compatible with this container.".into())
}

fn audio_codec(o: &Output) -> Result<&'static str, String> {
    let format = o.format.as_str();
    if AUDIO.contains(&format) && o.codec != "auto" {
        return codecs(format)
            .iter()
            .copied()
            .find(|&name| name == o.codec)
            .ok_or_else(|| {
                match format {
                    "wav" | "aiff" => "Choose PCM or float for this format.",
                    "m4a" => "Choose AAC or ALAC for M4A.",
                    _ => "Choose the automatic encoder for this format.",
                }
                .into()
            });
    }
    Ok(match format {
        "wav" | "aiff" => "pcm",
        "flac" => "flac",
        "mp3" => "mp3",
        "aac" => "aac",
        "opus" | "webm" => "opus",
        "ogg" => "vorbis",
        "m4a" if o.mode == "lossless" => "alac",
        "mkv" if o.mode == "lossless" => "flac",
        "mov" if o.mode == "lossless" => "alac",
        _ => "aac",
    })
}

fn accepts_audio(f: &str, c: &str) -> bool {
    match f {
        "mp4" | "mov" => matches!(c, "aac" | "alac" | "ac3" | "eac3" | "mp3"),
        "m4a" => matches!(c, "aac" | "alac"),
        "webm" => matches!(c, "opus" | "vorbis"),
        "mkv" => true,
        "ogg" => c == "vorbis",
        "wav" => c.starts_with("pcm_") && c.ends_with("le"),
        "aiff" => c.starts_with("pcm_") && c.ends_with("be"),
        _ => f == c,
    }
}
fn accepts_video(f: &str, c: &str) -> bool {
    matches!(
        (f, c),
        ("mp4", "h264" | "hevc" | "av1" | "mpeg4" | "vp9")
            | ("mov", "h264" | "hevc" | "prores" | "mjpeg")
            | ("webm", "vp9" | "vp8" | "av1")
            | ("mkv", _)
    )
}

pub(in crate::editor) fn check_bounds(
    kind: Kind,
    e: &Edits,
    (width, height): (u32, u32),
    duration: f64,
) -> Result<(), String> {
    if kind == Kind::Video {
        dimensions(
            e,
            &Source {
                width,
                height,
                ..Default::default()
            },
        )?;
    }
    ranges(e, duration, None, 1., false)?;
    Ok(())
}

fn dimensions(e: &Edits, s: &Source) -> Result<(u32, u32), String> {
    let (mut w, mut h) = (s.width, s.height);
    if let Some([x, y, width, height]) = e.crop {
        if width == 0 || height == 0 || x.saturating_add(width) > w || y.saturating_add(height) > h
        {
            return Err("Keep the crop inside the video frame.".into());
        }
        (w, h) = (width, height);
    }
    if !e.turns.is_multiple_of(2) {
        std::mem::swap(&mut w, &mut h)
    }
    if w == 0 || h == 0 {
        return Err("Cannot read the source video dimensions.".into());
    }
    let even = |x: f64| (((x / 2.).round() * 2.) as u32).max(2);
    let (w, h) = match (e.width, e.height) {
        (0, 0) => (w, h),
        (0, height) => (
            even(f64::from(height) * f64::from(w) / f64::from(h)),
            height,
        ),
        (width, 0) => (width, even(f64::from(width) * f64::from(h) / f64::from(w))),
        pair => pair,
    };
    if w > 32768 || h > 32768 || u64::from(w) * u64::from(h) > 120_000_000 {
        return Err("Video export exceeds the frame size limit. Reduce width or height.".into());
    }
    Ok((w, h))
}

fn ranges(
    e: &Edits,
    duration: f64,
    sample: Option<f64>,
    speed: f64,
    frame: bool,
) -> Result<Vec<Span>, String> {
    if e.start < 0.
        || e.end < 0.
        || !e.start.is_finite()
        || !e.end.is_finite()
        || e.end > 0. && e.end <= e.start
    {
        return Err("Choose an end time after the start.".into());
    }
    if frame {
        return Ok(vec![Span {
            begin: e.start,
            end: 0.,
        }]);
    }
    if duration > 0. && (e.start >= duration || e.end > duration + 0.1) {
        return Err("Choose a time range within the source duration.".into());
    }
    let mut ranges = Vec::new();
    if e.cut {
        if e.start > 0. {
            ranges.push(Span {
                begin: 0.,
                end: e.start,
            });
        }
        if e.end > 0. && (duration <= 0. || e.end < duration - 0.001) {
            ranges.push(Span {
                begin: e.end,
                end: 0.,
            });
        }
        if ranges.is_empty() {
            return Err("The cut would remove the entire clip.".into());
        }
    } else {
        ranges.push(Span {
            begin: e.start,
            end: e.end,
        })
    }
    if let Some(t) = sample {
        // Play again at the end of the retained selection starts it over.
        let last = ranges.last().unwrap().end;
        let end = if last > 0. { last } else { duration };
        let t = if end > 0. && t >= end - 0.001 && t <= duration.max(end) + 0.001 {
            ranges[0].begin
        } else {
            t
        };
        let mut remaining = 6. * speed;
        let mut result = vec![];
        for span in &ranges {
            let start = t.max(span.begin);
            let mut end = start + remaining;
            if span.end > 0. {
                end = end.min(span.end)
            }
            if duration > 0. {
                end = end.min(duration)
            }
            if end - start > 0.001 {
                result.push(Span { begin: start, end });
                remaining -= end - start
            }
        }
        if result.is_empty() {
            return Err("Move the playhead inside the retained range.".into());
        }
        return Ok(result);
    }
    Ok(ranges)
}

impl<'a> Plan<'a> {
    pub fn new(
        kind: Kind,
        r: &'a Recipe,
        s: &'a Source,
        sample: Option<f64>,
    ) -> Result<Self, String> {
        let (e, o) = (&r.edits, &r.output);
        let f = o.format.as_str();
        let want_video = VIDEO.contains(&f) || FRAME_FORMATS.contains(&f);
        let audio_only = AUDIO.contains(&f);
        if !audio_only && (!want_video || kind != Kind::Video || s.video.is_empty()) {
            return Err("Choose a compatible video or audio output.".into());
        }
        if audio_only && s.audio.is_empty() {
            return Err("This file has no audio to export.".into());
        }
        if audio_only && e.mute {
            return Err("Turn off mute to export the audio track.".into());
        }
        let speed = if e.speed == 0 {
            1.
        } else {
            f64::from(e.speed) / 100.
        };
        if !(0.25..=4.).contains(&speed) {
            return Err("Speed must be between 0.25 and 4×.".into());
        }
        let spans = ranges(e, s.seconds, sample, speed, f == "png")?;
        let seconds = spans
            .iter()
            .map(|span| (if span.end > 0. { span.end } else { s.seconds } - span.begin).max(0.))
            .sum::<f64>()
            / speed;
        let timed = e.start > 0. || e.end > 0. || e.cut || sample.is_some();
        let copy = o.mode == "copy";
        let lossless = o.mode == "lossless";
        let auto = o.mode == "auto" || lossless;
        let changes_audio = e.gain != 0.
            || e.fade_in != 0.
            || e.fade_out != 0.
            || e.normalize
            || o.sample_rate > 0
            || o.channels > 0
            || o.dither
            || o.limiter;
        let changes_video = (s.color.transfer().is_some() && o.tone_map)
            || e.turns != 0
            || e.flip_x
            || e.flip_y
            || e.crop.is_some()
            || e.width > 0
            || e.height > 0
            || e.brightness != 0
            || e.contrast != 0
            || e.saturation != 0
            || o.fps != 0.;
        let (width, height) = if want_video {
            dimensions(e, s)?
        } else {
            (0, 0)
        };
        let mut offset = 0.;
        let mut total = seconds;
        if sample.is_some() {
            // Evaluate fades against the final edit clock, not the sample's
            // first and last frames.
            let at = spans[0].begin;
            let original = ranges(e, s.seconds, None, speed, false)?;
            total = 0.;
            for span in original {
                let end = if span.end > 0. { span.end } else { s.seconds };
                total += (end - span.begin).max(0.) / speed;
                offset += (end.min(at) - span.begin).max(0.) / speed;
            }
        }
        let want_audio = !s.audio.is_empty() && !e.mute && !FRAME_FORMATS.contains(&f);
        if copy
            && (e.cut
                || speed != 1.
                || want_video && changes_video
                || want_audio && changes_audio
                || o.target_mb > 0
                || o.bitrate > 0
                || o.depth > 0)
        {
            return Err(
                "Stream copy cannot apply these edits. Choose Automatic or Lossless.".into(),
            );
        }
        let auto_copy = auto && !timed && speed == 1. && o.target_mb == 0;
        let video = if want_video {
            let can_copy = accepts_video(f, &s.video);
            if copy && !can_copy {
                return Err("The source video cannot be copied into that format.".into());
            }
            if copy
                || (can_copy
                    && auto_copy
                    && !changes_video
                    && o.codec == "auto"
                    && o.bitrate == 0
                    && o.depth == 0
                    && o.chroma == "auto"
                    && o.crf == 0
                    && o.keyframe == 0
                    && !o.hardware)
            {
                Some("copy")
            } else {
                let v = video_codec(o, s)?;
                if s.color == super::source::Color::UnknownHdr {
                    return Err("Cannot identify a compatible HLG or PQ base layer. Use Stream copy to keep this video.".into());
                }
                if s.color.transfer().is_some() && !o.tone_map {
                    if FRAME_FORMATS.contains(&f) {
                        return Err("For GIF, WebP or PNG, set HDR output to Convert to SDR. Choose a movie format to preserve HDR.".into());
                    }
                    if o.depth == 8 {
                        return Err("Preserve HDR needs Automatic or 10-bit depth. Choose Convert to SDR for 8-bit video.".into());
                    }
                }
                if lossless && !matches!(v, "ffv1" | "png" | "webp") {
                    return Err("For lossless video encoding choose MKV with FFV1.".into());
                }
                if v == "ffv1"
                    && (o.depth > 0
                        || o.chroma != "auto"
                        || o.bitrate > 0
                        || o.target_mb > 0
                        || o.crf > 0
                        || o.keyframe > 0)
                {
                    return Err("FFV1 uses the processed pixel format. Reset depth and advanced encoding controls to Automatic.".into());
                }
                if v == "prores"
                    && (o.depth == 8
                        || o.bitrate > 0
                        || o.target_mb > 0
                        || o.crf > 0
                        || o.keyframe > 0)
                {
                    return Err("ProRes HQ uses 10-bit 4:2:2 output. Reset depth and advanced encoding controls to Automatic.".into());
                }
                if o.target_mb > 0 && seconds <= 0. {
                    return Err("Set an end time to target a file size.".into());
                }
                if usize::from(o.crf != 0)
                    + usize::from(o.target_mb != 0)
                    + usize::from(o.bitrate != 0)
                    > 1
                {
                    return Err(
                        "Set just one of CRF, bitrate or target size. Use 0 for the others.".into(),
                    );
                }
                if o.depth == 10 && matches!(v, "webp" | "gif") {
                    return Err("That encoder requires 8-bit output.".into());
                }
                Some(v)
            }
        } else {
            None
        };
        let audio = if want_audio {
            let can_copy = accepts_audio(f, &s.audio[0]);
            if copy && !can_copy {
                return Err("The original audio is incompatible with this container.".into());
            }
            if copy
                || (can_copy
                    && (auto_copy || !audio_only && !timed && speed == 1. && o.target_mb == 0)
                    && !changes_audio
                    && (!audio_only || o.codec == "auto" && o.bitrate == 0 && o.depth == 0))
            {
                Some("copy")
            } else {
                let a = match audio_codec(o)? {
                    "pcm"
                        if o.codec == "auto"
                            && o.depth == 0
                            && s.audio[0].starts_with("pcm_f32") =>
                    {
                        "float"
                    }
                    value => value,
                };
                if lossless && !matches!(a, "flac" | "pcm" | "alac" | "float") {
                    return Err(
                        "Lossless audio requires FLAC, PCM or ALAC. For movies, choose MKV.".into(),
                    );
                }
                if matches!(a, "flac" | "alac") && audio_only && o.depth > 24 {
                    return Err("Choose 16 or 24 bits, or WAV for 32-bit samples.".into());
                }
                if a == "mp3" && (o.bitrate > 320 || o.channels > 2 || o.sample_rate > 48000) {
                    return Err("MP3 supports up to 320 kbps, stereo and 48 kHz.".into());
                }
                if a == "opus" && !matches!(o.sample_rate, 0 | 8000 | 12000 | 16000 | 24000 | 48000)
                {
                    return Err("For Opus choose Automatic or 48 kHz.".into());
                }
                if a == "float" && !matches!(o.depth, 0 | 32) {
                    return Err("Floating-point export uses 32-bit samples.".into());
                }
                Some(a)
            }
        } else {
            None
        };
        // A joined timeline binds the first audio track at each seam.
        // A simple trim can apply one filter chain to every audio track.
        let all_audio = !audio_only
            && audio.is_some()
            && o.tracks
            && spans.len() == 1
            && (audio != Some("copy") || s.audio.iter().all(|a| accepts_audio(f, a)));
        let subs = if !audio_only && o.tracks && speed == 1. && !e.cut {
            s.subs
                .iter()
                .filter_map(|(index, codec)| match (f, codec.as_str()) {
                    ("mkv", _) | ("mp4" | "mov", "mov_text") | ("webm", "webvtt") => Some(*index),
                    _ => None,
                })
                .collect()
        } else {
            vec![]
        };
        let cover = audio_only && o.artwork && matches!(f, "mp3" | "m4a" | "flac");
        if !cover && o.artwork && e.artwork.is_some() && sample.is_none() {
            return Err("Custom artwork requires MP3, M4A or FLAC.".into());
        }
        if e.fade_out > 0. && seconds <= 0. {
            return Err("Set an end time for the fade out.".into());
        }
        Ok(Self {
            e,
            o,
            s,
            spans,
            seconds,
            speed,
            hardware: o.hardware
                && matches!(video, Some("hevc" | "h264" | "av1"))
                && matches!(o.chroma.as_str(), "auto" | "420")
                && !(video == Some("h264")
                    && (o.depth == 10 || (s.color.transfer().is_some() && !o.tone_map))),
            video,
            audio,
            all_audio,
            subs,
            cover,
            timed,
            sample: sample.is_some(),
            width,
            height,
            offset,
            total,
        })
    }
}

#[test]
fn editor_codec_choices_match_export_planning() {
    let source = Source::default();
    for &format in VIDEO.iter().chain(FRAME_FORMATS).chain(AUDIO) {
        let options = codecs(format);
        assert_eq!(options[0], "auto");
        if VIDEO.contains(&format) {
            assert!(options.len() > 1);
        }
        for &codec in options {
            let output = Output {
                format: format.into(),
                codec: codec.into(),
                ..Default::default()
            };
            let selected = if AUDIO.contains(&format) {
                audio_codec(&output)
            } else {
                video_codec(&output, &source)
            }
            .unwrap();
            if codec != "auto" {
                assert_eq!(selected, codec);
            }
        }
    }
}
