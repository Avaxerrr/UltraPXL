use super::{
    Job, Path,
    process::{self, Mode},
};

#[derive(Default, Debug)]
pub(super) struct Source {
    pub seconds: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub video: String,
    pub audio: Vec<String>,
    pub subs: Vec<(u32, String)>,
    pub cover: Option<u32>,
    pub rate: u32,
    pub channels: u8,
    pub bits: u8,
    pub hdr: bool,
    pub video_bits: u8,
    pub full: bool,
}

impl Source {
    pub fn read(src: &Path, job: &Job) -> Result<Self, String> {
        let mut c = process::command()?;
        process::input(&mut c, src, false)?;
        let log = process::run(&mut c, job, Mode::Inspect)?;
        let s = Self::parse(&String::from_utf8_lossy(&log));
        if s.video.is_empty() && s.audio.is_empty() {
            return Err("Cannot read a supported audio or video track in this file.".into());
        }
        Ok(s)
    }
    // Use the bundled FFmpeg alone. Only numeric fields, flags and codec
    // comparisons are derived from diagnostics. Never interpolate a reported
    // name or metadata string as a command or filter expression.
    fn parse(log: &str) -> Self {
        let mut s = Self::default();
        let mut rotation = false;
        for line in log.lines() {
            if line.contains("DOVI configuration record")
                || line.contains("Mastering display metadata")
            {
                s.hdr = true;
            }
            if let Some(value) = line
                .strip_prefix("  Duration: ")
                .and_then(|t| t.split_once(','))
                .map(|t| t.0)
            {
                let mut parts = value.split(':');
                if let (Some(h), Some(m), Some(sec)) = (parts.next(), parts.next(), parts.next())
                    && let (Ok(h), Ok(m), Ok(sec)) =
                        (h.parse::<u32>(), m.parse::<u8>(), sec.parse::<f64>())
                    && sec.is_finite()
                {
                    s.seconds = h as f64 * 3600. + m as f64 * 60. + sec;
                }
            }
            if rotation
                && let Some((_, angle)) = line.split_once("rotation of ")
                && let Some(n) = angle
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                && n.abs().round() as u32 % 180 == 90
            {
                std::mem::swap(&mut s.width, &mut s.height);
                rotation = false;
            }
            let Some(stream) = line.strip_prefix("  Stream #0:") else {
                continue;
            };
            let Some(index) = stream
                .split(|ch: char| !ch.is_ascii_digit())
                .next()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            rotation = false;
            let codec = |x: &str| x.split([' ', ',']).next().unwrap_or("").to_owned();
            if let Some((_, a)) = stream.split_once(": Audio: ") {
                if s.audio.is_empty() {
                    let fields: Vec<_> = a.split(", ").collect();
                    s.rate = fields
                        .iter()
                        .find_map(|p| p.strip_suffix(" Hz")?.parse().ok())
                        .unwrap_or_default();
                    s.channels = match fields.get(2).copied().unwrap_or_default() {
                        "mono" => 1,
                        "stereo" => 2,
                        v if v.starts_with("5.1") => 6,
                        v if v.starts_with("7.1") => 8,
                        v => v
                            .split_once(' ')
                            .and_then(|(n, _)| n.parse().ok())
                            .unwrap_or_default(),
                    };
                    s.bits = if a.contains("24 bit") || a.contains("s24") {
                        24
                    } else if a.contains("s32") || a.contains("pcm_f32") {
                        32
                    } else if a.contains("s16") {
                        16
                    } else {
                        0
                    };
                }
                s.audio.push(codec(a))
            } else if let Some((_, v)) = stream.split_once(": Video: ") {
                if v.contains("(attached pic)") {
                    s.cover = Some(index);
                    continue;
                }
                if !s.video.is_empty() {
                    continue;
                }
                rotation = true;
                s.video = codec(v);
                s.fps = v
                    .split(", ")
                    .find_map(|p| p.strip_suffix(" fps")?.parse::<f64>().ok())
                    .filter(|n| n.is_finite() && *n > 0.)
                    .unwrap_or_default();
                s.hdr |=
                    v.contains("smpte2084") || v.contains("arib-std-b67") || v.contains("bt2020");
                s.video_bits = if ["p16", "48le", "64le", "48be", "64be", "gray16"]
                    .iter()
                    .any(|k| v.contains(k))
                {
                    16
                } else if v.contains("p14") {
                    14
                } else if v.contains("p12") {
                    12
                } else if ["p10", "p010", "p210"].iter().any(|k| v.contains(k)) {
                    10
                } else {
                    8
                };
                s.full = v.contains("444")
                    || v.contains("422")
                    || v.contains("rgb")
                    || v.contains("gbr");
                if let Some((w, h)) = v.split(", ").find_map(|part| {
                    let (w, h) = part.split_whitespace().next()?.split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                }) {
                    s.width = w;
                    s.height = h
                }
            } else if let Some((_, sub)) = stream.split_once(": Subtitle: ") {
                s.subs.push((index, codec(sub)))
            }
        }
        s
    }
}
