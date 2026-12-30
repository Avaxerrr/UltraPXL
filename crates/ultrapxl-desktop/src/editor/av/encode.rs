use super::plan::Plan;
use std::process::Command;

impl Plan<'_> {
    pub fn video_rate(&self) -> u32 {
        if self.o.target_mb != 0 && self.seconds > 0. {
            let total = f64::from(self.o.target_mb) * 7900. / self.seconds;
            return ((total as u32).saturating_sub(if self.audio.is_some() {
                self.audio_total_rate()
            } else {
                0
            }))
            .max(1);
        }
        self.o.bitrate
    }
    pub fn audio_total_rate(&self) -> u32 {
        self.audio_rate().saturating_mul(if self.all_audio {
            self.s.audio.len() as u32
        } else {
            1
        })
    }
    pub fn audio_rate(&self) -> u32 {
        if self.video.is_none() && self.o.bitrate != 0 {
            return self.o.bitrate;
        }
        match self.o.mode.as_str() {
            "small" => 96,
            "balanced" => 160,
            _ if self.audio == Some("mp3") => 320,
            _ => 256,
        }
    }
    pub fn depth(&self) -> u8 {
        if self.video.is_none() && self.o.depth != 0 {
            return self.o.depth;
        }
        match self.s.bits {
            16 => 16,
            32 if self.audio == Some("pcm") => 32,
            _ => 24,
        }
    }
    pub fn bit10(&self) -> bool {
        if self.s.color.transfer().is_some() {
            return !self.o.tone_map || self.o.depth == 10;
        }
        self.o.depth == 10
            || (self.o.depth == 0
                && self.s.video_bits > 8
                && !(self.hardware && self.video == Some("h264")))
    }
}

fn video_name<'a>(codec: &'a str, p: &Plan) -> &'a str {
    match (codec, p.hardware) {
        ("h264", true) => "h264_nvenc",
        ("hevc", true) => "hevc_nvenc",
        ("av1", true) => "av1_nvenc",
        ("h264", _) => "libx264",
        ("hevc", _) => "libx265",
        ("av1", _) => "libsvtav1",
        ("vp9", _) => "libvpx-vp9",
        ("prores", _) => "prores_ks",
        ("webp", _) => "libwebp_anim",
        _ => codec,
    }
}

pub(super) fn video(c: &mut Command, p: &Plan, codec: &str) -> Result<(), String> {
    let o = p.o;
    c.args(["-c:v", video_name(codec, p)]);
    if codec == "copy" {
        if p.s.dolby && o.format == "mp4" {
            // MP4 writes the Dolby Vision configuration box only at this
            // compliance level. Leave the original video packets untouched.
            c.args(["-strict", "unofficial"]);
        }
        return Ok(());
    }
    if let Some(transfer) = p.s.color.transfer() {
        if o.tone_map {
            if !matches!(codec, "gif" | "png" | "webp") {
                c.args([
                    "-color_primaries",
                    "bt709",
                    "-colorspace",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-color_range",
                    "tv",
                ]);
            }
        } else {
            c.args([
                "-color_primaries",
                "bt2020",
                "-colorspace",
                "bt2020nc",
                "-color_trc",
                transfer,
                "-color_range",
                if p.s.full_range { "pc" } else { "tv" },
            ]);
        }
    }
    c.args(["-threads:v", "4"]);
    if o.fps == 0. && !matches!(codec, "gif" | "webp" | "png") {
        c.args(["-fps_mode:v", "vfr", "-enc_time_base:v", "filter"]);
    }
    let tier = match o.preset.as_str() {
        "fast" => 0,
        "slow" => 2,
        _ => 1,
    };
    match codec {
        "png" => {
            c.args([
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-compression_level",
                &o.compression.to_string(),
                "-pix_fmt",
                if p.bit10() { "rgb48be" } else { "rgb24" },
            ]);
        }
        "gif" => {
            c.args(["-loop", "0"]);
        }
        "webp" => {
            c.args([
                "-loop",
                "0",
                "-quality",
                &o.quality.to_string(),
                "-lossless",
                if o.mode == "lossless" { "1" } else { "0" },
            ]);
        }
        "ffv1" => {
            c.args(["-level:v", "3", "-slicecrc", "1"]);
            if p.s.color.transfer().is_some() && !o.tone_map && p.s.video_bits < 10 {
                c.args([
                    "-pix_fmt",
                    if p.s.full {
                        "yuv444p10le"
                    } else {
                        "yuv420p10le"
                    },
                ]);
            }
        }
        "prores" => {
            c.args(["-profile:v", "3", "-pix_fmt", "yuv422p10le"]);
        }
        _ => {
            let crf = if o.crf != 0 {
                o.crf
            } else {
                let base = if matches!(codec, "vp9" | "av1") {
                    23
                } else if codec == "hevc" {
                    19
                } else {
                    17
                };
                base + match o.mode.as_str() {
                    "balanced" => 5,
                    "small" => 11,
                    _ => 0,
                }
            };
            if p.hardware {
                c.args(["-preset", ["p2", "p4", "p6"][tier]]);
            } else {
                match codec {
                    "av1" => {
                        c.args(["-preset", ["10", "8", "5"][tier], "-svtav1-params", "lp=4"]);
                    }
                    "vp9" => {
                        c.args(["-cpu-used", ["6", "4", "2"][tier], "-row-mt", "1"]);
                    }
                    _ => {
                        c.args(["-preset", ["veryfast", "medium", "slow"][tier]]);
                        if codec == "hevc" {
                            c.args(["-x265-params", "pools=4:frame-threads=2:log-level=error"]);
                        }
                    }
                }
            }
            if codec == "hevc" && matches!(o.format.as_str(), "mov" | "mp4") {
                c.args(["-tag:v", "hvc1"]);
            }
            let bitrate = p.video_rate();
            if bitrate > 0 {
                if bitrate < 32 {
                    return Err("Target size is too small for this clip.".into());
                }
                c.args(["-b:v", &format!("{bitrate}k")]);
            } else if p.hardware {
                c.args(["-rc", "vbr", "-cq", &crf.to_string(), "-b:v", "0"]);
            } else {
                c.args(["-crf", &crf.to_string()]);
                if codec == "vp9" {
                    c.args(["-b:v", "0"]);
                }
            }
            if o.keyframe > 0 {
                c.args(["-g", &o.keyframe.to_string()]);
            }
            let pix = if p.hardware && p.bit10() {
                "p010le".to_owned()
            } else {
                let chroma = match o.chroma.as_str() {
                    "444" => "444",
                    "422" => "422",
                    _ => "420",
                };
                format!("yuv{chroma}p{}", if p.bit10() { "10le" } else { "" })
            };
            c.args(["-pix_fmt", &pix]);
        }
    }
    Ok(())
}

fn audio_name(codec: &str, p: &Plan) -> String {
    let o = p.o;
    let bits = p.depth();
    let endian = if o.format == "aiff" { "be" } else { "le" };
    match codec {
        "float" => format!("pcm_f32{endian}"),
        "pcm" => format!("pcm_s{bits}{endian}"),
        "mp3" => "libmp3lame".into(),
        "opus" => "libopus".into(),
        "vorbis" => "libvorbis".into(),
        _ => codec.to_owned(),
    }
}

// Listing encoders cannot tell whether the installed GPU and driver can
// open this codec at the requested size and precision. Probe one blank frame
// before creating any output, including when exporting a saved project.
pub(super) fn select_hardware(p: &mut Plan, job: &super::Job) -> Result<(), String> {
    if !p.hardware {
        return Ok(());
    }
    let mut c = super::process::command()?;
    c.args([
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!(
            "color=size={}x{}:rate=30",
            p.width.next_multiple_of(2),
            p.height.next_multiple_of(2)
        ),
        "-frames:v",
        "1",
    ]);
    video(&mut c, p, p.video.unwrap())?;
    c.args(["-f", "null", "-"]);
    if let Err(err) = super::process::run(&mut c, job, super::Mode::Capture(1)) {
        if job.cancelled() {
            return Err(err);
        }
        p.hardware = false;
    }
    Ok(())
}

pub(super) fn check(p: &Plan, job: &super::Job) -> Result<(), String> {
    let video = p.video.filter(|v| *v != "copy").map(|v| video_name(v, p));
    let audio = p.audio.filter(|a| *a != "copy").map(|a| audio_name(a, p));
    if video.is_none() && audio.is_none() {
        return Ok(());
    }
    let mut c = super::process::command()?;
    c.arg("-encoders");
    let list = super::process::run(&mut c, job, super::Mode::Capture(256 * 1024))?;
    let list = String::from_utf8_lossy(&list);
    for needed in [video, audio.as_deref()].into_iter().flatten() {
        if !list
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some(needed))
        {
            return Err(format!(
                "This FFmpeg build lacks {needed}. Choose another codec or install an editing runtime with that encoder."
            ));
        }
    }
    Ok(())
}

pub(super) fn audio(c: &mut Command, p: &Plan, codec: &str) {
    let o = p.o;
    let bits = p.depth();
    c.args(["-c:a", &audio_name(codec, p)]);
    if codec == "copy" {
        return;
    }
    if o.sample_rate != 0 {
        c.args(["-ar", &o.sample_rate.to_string()]);
    }
    if o.channels != 0 {
        c.args(["-ac", &o.channels.to_string()]);
    }
    if o.dither {
        c.args(["-dither_method", "triangular"]);
    }
    let rate = p.audio_rate();
    let vbr = o.vbr && p.video.is_none();
    match codec {
        "pcm" | "float" => {}
        "alac" | "flac" => {
            let fmt = match (codec, bits) {
                ("alac", 16) => "s16p",
                ("alac", _) => "s32p",
                (_, 16) => "s16",
                _ => "s32",
            };
            c.args(["-sample_fmt:a", fmt]);
            if codec == "flac" {
                c.args(["-compression_level:a", &o.compression.to_string()]);
            }
        }
        "mp3" if vbr => {
            let q = match rate {
                0..=96 => 9,
                97..=128 => 5,
                129..=160 => 4,
                161..=192 => 2,
                193..=240 => 1,
                _ => 0,
            };
            c.args(["-q:a", &q.to_string()]);
        }
        _ => {
            if codec == "opus" {
                c.args(["-vbr", if vbr { "on" } else { "off" }]);
            }
            if codec == "vorbis" && vbr {
                c.args([
                    "-q:a",
                    &format!("{:.2}", (rate as f64 / 32.).clamp(0., 10.)),
                ]);
            } else {
                c.args(["-b:a", &format!("{rate}k")]);
            }
        }
    }
}
