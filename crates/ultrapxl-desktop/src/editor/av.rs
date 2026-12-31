//! Background-only audio/video editing. The editor owns the original,
//! the staged output name and the final atomic publish.
use super::{Edits, Job, Kind, Output, Preview, Recipe, ffmpeg};
use plan::Plan;
pub(super) use plan::check_bounds;
use process::Mode;
use source::Source;
use std::{path::Path, process::Command};

mod encode;
mod filters;
mod plan;
mod process;
mod source;

pub fn info(src: &Path, job: &Job) -> Result<(u32, u32, f64, f64, bool), String> {
    let s = Source::read(src, job)?;
    Ok((
        s.width,
        s.height,
        s.seconds,
        s.fps,
        s.color.transfer().is_some(),
    ))
}

pub fn describe(src: &Path, kind: Kind, recipe: &Recipe, job: &Job) -> Result<String, String> {
    let s = Source::read(src, job)?;
    let mut p = Plan::new(kind, recipe, &s, None)?;
    encode::select_hardware(&mut p, job)?;
    encode::check(&p, job)?;
    let mut lines = Vec::new();
    let o = p.o;
    if let Some(v) = p.video {
        let result = match v {
            "copy" => "original stream".to_string(),
            "ffv1" => "FFV1 lossless encoding".into(),
            "png" => "PNG still at selection start".into(),
            "gif" => "animated GIF, 256 colors".into(),
            "webp" if o.mode == "lossless" => "lossless WebP frames".into(),
            _ => format!(
                "{} re-encode{}",
                v.to_uppercase(),
                if p.hardware { " (NVIDIA)" } else { "" }
            ),
        };
        let padded = matches!(v, "h264" | "hevc" | "av1" | "vp9" | "prores");
        let adjust = |dim: u32| if padded { dim.next_multiple_of(2) } else { dim };
        lines.push(format!(
            "{} {}×{} → {result} {}×{}",
            s.video.to_uppercase(),
            s.width,
            s.height,
            adjust(p.width),
            adjust(p.height)
        ));
        if v == "copy" && s.dolby && !matches!(o.format.as_str(), "mp4" | "mkv") {
            lines.push(
                "This container may lose Dolby Vision signaling. Use MP4 or MKV for stream copy."
                    .into(),
            );
        }
        if v != "copy" {
            if o.hardware && !p.hardware {
                lines.push("NVENC unavailable for these settings. Using software encoding.".into());
            }
            if let Some(transfer) = s.color.transfer() {
                let name = if transfer == "smpte2084" { "PQ" } else { "HLG" };
                lines.push(if o.tone_map {
                    format!("{name} HDR will be tone-mapped to SDR (BT.709).")
                } else {
                    format!("Keeps {name} HDR (BT.2020). Dynamic HDR metadata is removed.")
                });
                if s.dolby {
                    lines.push("Dolby Vision will be lost. Only the base picture is used.".into());
                }
            }
        }
        if v != "copy" && v != "ffv1" {
            let bits = match v {
                "webp" | "gif" => 8,
                "png" if p.bit10() => 16,
                "prores" => 10,
                _ if p.bit10() => 10,
                _ => 8,
            };
            if s.video_bits > bits {
                lines.push(format!(
                    "Reduces video precision from {} to {bits} bits.",
                    s.video_bits
                ))
            }
            if s.full && !matches!(v, "png" | "prores") && o.chroma != "444" {
                lines.push("Chroma detail may be reduced.".into())
            }
        }
        if p.subs.len() < s.subs.len() {
            lines.push("Some subtitle tracks will be omitted.".into())
        }
    }
    if let Some(a) = p.audio {
        let result = match a {
            "copy" => "original stream".to_string(),
            "pcm" | "flac" | "alac" => {
                format!("{} {}-bit lossless encoding", a.to_uppercase(), p.depth())
            }
            "float" => "32-bit float".into(),
            _ => format!(
                "{} lossy encode, ~{} kbps",
                a.to_uppercase(),
                p.audio_rate()
            ),
        };
        lines.push(format!(
            "{} {} Hz → {result}",
            s.audio[0].to_uppercase(),
            s.rate
        ));
        if !p.all_audio && s.audio.len() > 1 {
            lines.push("Only the first audio track will be included.".into())
        } else if s.audio.len() > 1 {
            lines.push(format!("Includes all {} audio tracks.", s.audio.len()))
        }
        if p.e.gain > 0. && !o.limiter {
            lines.push(
                "Positive gain can clip peaks. Enable the peak limiter to reduce clipping.".into(),
            )
        }
        if s.cover.is_some() && !p.cover {
            lines.push("Embedded artwork will be omitted.".into())
        }
        if a != "copy"
            && (o.sample_rate != 0 && o.sample_rate != s.rate
                || o.channels > 0 && o.channels != s.channels
                || a == "opus" && s.rate != 48000
                || (s.rate > 48000 || s.channels > 2) && matches!(a, "mp3" | "aac"))
        {
            lines.push("Sample rate or channel layout may change.".into())
        }
        if matches!(a, "pcm" | "flac" | "alac") && p.depth() < s.bits {
            lines.push("Audio bit depth will be reduced.".into())
        }
    } else if !s.audio.is_empty() {
        lines.push("No audio will be included.".into())
    }
    if p.timed && o.mode == "copy" {
        lines.push("Keyframe and packet boundaries can include material outside the selection. Use Automatic for precise cuts.".into())
    }
    if o.format == "aac"
        && (!p.e.title.is_empty() || !p.e.artist.is_empty() || !p.e.album.is_empty())
    {
        lines.push("Raw AAC cannot retain these tags. Use M4A for tags.".into());
    }
    if !o.metadata {
        lines.push("Source tags will be removed.".into())
    }
    let kbps = if p.video.is_some() && p.video_rate() == 0
        || matches!(p.audio, Some("copy" | "flac" | "alac"))
    {
        0
    } else if p.video.is_some() {
        p.video_rate().saturating_add(if p.audio.is_some() {
            p.audio_total_rate()
        } else {
            0
        })
    } else if matches!(p.audio, Some("pcm" | "float")) {
        let rate = if o.sample_rate == 0 {
            s.rate
        } else {
            o.sample_rate
        };
        let channels = if o.channels == 0 {
            s.channels
        } else {
            o.channels
        };
        let depth = if p.audio == Some("float") {
            32
        } else {
            p.depth()
        };
        (u64::from(rate) * u64::from(channels) * u64::from(depth) / 1000) as u32
    } else {
        p.audio_rate()
    };
    if kbps != 0 && p.seconds > 0. {
        lines.push(format!(
            "Estimated size {:.1} MB",
            p.seconds * f64::from(kbps) / 8000.
        ))
    }
    Ok(lines.join("\n"))
}

fn metadata(c: &mut Command, p: &Plan) {
    if !p.o.metadata {
        c.args(["-map_metadata", "-1", "-map_metadata:s", "-1"]);
    } else if !p.o.gps {
        for tag in [
            "location",
            "location-eng",
            "com.apple.quicktime.location.ISO6709",
        ] {
            c.args(["-metadata", &format!("{tag}=")]);
        }
    }
    if !p.o.metadata || p.timed || p.speed != 1. {
        c.args(["-map_chapters", "-1"]);
    }
    for (key, value) in [
        ("title", &p.e.title),
        ("artist", &p.e.artist),
        ("album", &p.e.album),
    ] {
        if !value.is_empty() {
            c.args(["-metadata", &format!("{key}={value}")]);
        }
    }
}

fn render(src: &Path, p: &Plan, dest: &Path, job: &Job) -> Result<(), String> {
    if dest.exists()
        || !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(&p.o.format))
    {
        return Err("Choose a new output file with the selected extension.".into());
    }
    let mut c = process::command()?;
    c.args([
        "-loglevel",
        "error",
        "-xerror",
        "-abort_on",
        "empty_output",
        "-stats_period",
        "0.15",
        "-progress",
        "pipe:1",
    ]);
    for span in &p.spans {
        if span.begin > 0. {
            c.args(["-ss", &format!("{:.6}", span.begin)]);
        }
        if span.end > 0. {
            c.args(["-t", &format!("{:.6}", span.end - span.begin)]);
        }
        process::input(&mut c, src, false)?;
    }
    if p.cover
        && let Some(art) = &p.e.artwork
    {
        process::input(&mut c, art, true)?
    }
    filters::map(&mut c, p);
    if let Some(codec) = p.video {
        encode::video(&mut c, p, codec)?
    }
    if let Some(codec) = p.audio {
        encode::audio(&mut c, p, codec)
    }
    metadata(&mut c, p);
    c.arg(std::path::absolute(dest).map_err(|e| e.to_string())?);
    process::run(&mut c, job, Mode::Export(p.seconds))?;
    if !dest.metadata().is_ok_and(|m| m.len() > 0) {
        return Err("FFmpeg produced no media.".into());
    }
    Ok(())
}
pub fn export(
    src: &Path,
    kind: Kind,
    recipe: &Recipe,
    dest: &Path,
    job: &Job,
) -> Result<(), String> {
    let s = Source::read(src, job)?;
    let mut p = Plan::new(kind, recipe, &s, None)?;
    encode::select_hardware(&mut p, job)?;
    render(src, &p, dest, job)?;
    if s.dolby
        && p.video == Some("copy")
        && matches!(p.o.format.as_str(), "mp4" | "mkv")
        && !Source::read(dest, job)?.dolby
    {
        return Err("Could not verify Dolby Vision in the copy. Try a different container.".into());
    }
    if s.color.transfer().is_some()
        && matches!(
            p.video,
            Some("hevc" | "av1" | "h264" | "ffv1" | "vp9" | "prores")
        )
    {
        // Some FFmpeg builds substitute a lower-precision pixel format.
        // Check the private staged movie before the worker publishes it.
        let out = Source::read(dest, job)?;
        let valid = if p.o.tone_map {
            out.color == source::Color::Sdr
        } else {
            out.color == s.color && out.video_bits >= 10 && out.full_range == s.full_range
        };
        if out.video.is_empty() || out.dolby || !valid {
            return Err(
                "Could not verify the exported color format. Try another codec or Stream copy."
                    .into(),
            );
        }
    }
    Ok(())
}

/// Map the rendered clip's playback clock back to the source timeline.
/// A preview can cross the join left by a removed section.
pub(super) struct SampleTimeline {
    spans: Vec<plan::Span>,
    speed: f64,
}

impl SampleTimeline {
    pub fn position(&self, elapsed: f64) -> f64 {
        let mut remaining = elapsed * self.speed;
        for span in &self.spans {
            let length = span.end - span.begin;
            if remaining < length {
                return (span.begin + remaining).min(span.end);
            }
            remaining -= length;
        }
        self.end()
    }
    pub fn end(&self) -> f64 {
        self.spans.last().unwrap().end
    }
}

pub fn sample(
    src: &Path,
    kind: Kind,
    recipe: &Recipe,
    time: f64,
    dest: &Path,
    job: &Job,
) -> Result<SampleTimeline, String> {
    let s = Source::read(src, job)?;
    let mut r = recipe.clone();
    r.output = Output {
        format: if kind == Kind::Audio { "m4a" } else { "mp4" }.into(),
        codec: if kind == Kind::Audio { "aac" } else { "h264" }.into(),
        preset: "fast".into(),
        mode: "balanced".into(),
        artwork: false,
        tracks: false,
        metadata: false,
        sample_rate: r.output.sample_rate,
        channels: r.output.channels,
        limiter: r.output.limiter,
        fps: r.output.fps,
        resize: r.output.resize,
        depth: 8,
        tone_map: true,
        ..Output::default()
    };
    let p = Plan::new(kind, &r, &s, Some(time))?;
    render(src, &p, dest, job)?;
    Ok(SampleTimeline {
        spans: p.spans,
        speed: p.speed,
    })
}

pub fn preview(
    src: &Path,
    recipe: &Recipe,
    time: f64,
    max: u32,
    hdr: bool,
    job: &Job,
) -> Result<Preview, String> {
    let mut c = process::command()?;
    c.args(["-loglevel", "error", "-ss", &format!("{:.6}", time.max(0.))]);
    process::input(&mut c, src, false)?;
    let side = max.clamp(1, 4096);
    let mut vf = filters::spatial(&recipe.edits, &recipe.output, Some(side));
    vf.push(format!("scale=w='min(iw,{side})':h='min(ih,{side})':force_original_aspect_ratio=decrease:flags=bilinear"));
    if hdr {
        vf.push(filters::TO_SDR.into());
    }
    c.args([
        "-map",
        "0:V:0",
        "-frames:v",
        "1",
        "-vf",
        &vf.join(","),
        "-pix_fmt",
        "bgra",
        "-c:v",
        "bmp",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    let bytes = process::run(
        &mut c,
        job,
        Mode::Capture(54 + side as usize * side as usize * 4),
    )?;
    // FFmpeg emits bottom-up, uncompressed 32-bit BMP scanlines.
    let invalid = "Cannot preview a frame at this time.";
    if !bytes.starts_with(b"BM") || bytes.len() < 54 || bytes[28] != 32 {
        return Err(invalid.into());
    }
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let (offset, width, height) = (u32_at(10) as usize, u32_at(18), u32_at(22));
    if width == 0
        || height == 0
        || width > side
        || height > side
        || offset + width as usize * height as usize * 4 != bytes.len()
    {
        return Err(invalid.into());
    }
    let mut pixels = Vec::with_capacity(bytes.len() - offset);
    for row in bytes[offset..].rchunks_exact(width as usize * 4) {
        pixels.extend_from_slice(row)
    }
    Ok(Preview {
        width,
        height,
        pixels,
    })
}

/// Source timeline. A short clip needs just one decode pass. For long
/// recordings use sequential, bounded keyframe seeks to avoid both a full
/// scan and allocating ten decoder contexts at once.
pub fn strip(src: &Path, duration: f64, hdr: bool, job: &Job) -> Result<Preview, String> {
    const TILES: usize = 10;
    const HEIGHT: usize = 54;
    const ROW: usize = 96 * 4;
    const SIZE: usize = HEIGHT * ROW;
    let tone = if hdr {
        format!("{},", filters::TO_SDR)
    } else {
        String::new()
    };
    let fit = format!(
        "scale=96:54:force_original_aspect_ratio=decrease:flags=bilinear,{tone}format=bgra,pad=96:54:(ow-iw)/2:(oh-ih)/2"
    );
    if !duration.is_finite() || duration <= 0. {
        return Err("No known video duration.".into());
    }
    let batch = duration <= 10.;
    let mut pixels = vec![0u8; SIZE * TILES];
    let start = std::time::Instant::now();
    for tile in 0..TILES {
        if start.elapsed().as_secs() >= 8 {
            return Err("Timeline preview timed out.".into());
        }
        let mut c = process::command()?;
        c.args(["-loglevel", "error"]);
        let (vf, count) = if batch {
            (
                format!(
                    "fps={:.9}:start_time=0:round=up,{fit},tile=10x1",
                    10. / duration.max(0.01)
                ),
                TILES,
            )
        } else {
            let at = duration * (tile as f64 + 0.5) / TILES as f64;
            c.args([
                "-ss",
                &format!("{at:.6}"),
                "-noaccurate_seek",
                "-skip_frame",
                "nokey",
            ]);
            (fit.clone(), 1)
        };
        process::input(&mut c, src, false)?;
        c.args([
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            &vf,
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let data = process::run(&mut c, job, Mode::Tile(SIZE * count))?;
        if data.len() != SIZE * count {
            return Err("No timeline thumbnail available.".into());
        }
        if batch {
            pixels = data;
            break;
        }
        for (dst, row) in pixels
            .as_chunks_mut::<{ ROW * TILES }>()
            .0
            .iter_mut()
            .zip(data.as_chunks::<ROW>().0)
        {
            dst[tile * ROW..(tile + 1) * ROW].copy_from_slice(row)
        }
    }
    Ok(Preview {
        width: 960,
        height: 54,
        pixels,
    })
}

#[cfg(test)]
mod tests;
