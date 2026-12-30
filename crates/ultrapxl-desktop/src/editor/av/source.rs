use super::{
    Job, Path,
    process::{self, Mode},
};

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Color {
    #[default]
    Sdr,
    Pq,
    Hlg,
    UnknownHdr,
}

impl Color {
    pub fn transfer(self) -> Option<&'static str> {
        match self {
            Self::Hlg => Some("arib-std-b67"),
            Self::Pq => Some("smpte2084"),
            _ => None,
        }
    }
    fn detect(v: &str, mastering: bool, dolby: Option<&str>) -> Self {
        // Require the complete signal description. A Dolby Vision profile
        // alone does not imply a usable BT.2020 base layer.
        let sig = if v.contains("bt2020nc/bt2020/arib-std-b67") {
            Self::Hlg
        } else if v.contains("bt2020nc/bt2020/smpte2084") {
            Self::Pq
        } else if mastering
            || dolby.is_some()
            || ["smpte2084", "arib-std-b67", "bt2020"]
                .iter()
                .any(|k| v.contains(k))
        {
            Self::UnknownHdr
        } else {
            Self::Sdr
        };
        if let Some(record) = dolby {
            let has = |field| record.split(',').any(|part| part.trim() == field);
            let compatible = match sig {
                Self::Hlg => has("profile: 8") && has("compatibility id: 4"),
                Self::Pq => {
                    (has("profile: 8") && has("compatibility id: 1"))
                        || (has("profile: 7") && has("compatibility id: 6"))
                }
                _ => false,
            };
            if !has("bl flag: 1") || !compatible {
                return Self::UnknownHdr;
            }
        }
        sig
    }
}

#[derive(Default)]
struct Track<'a> {
    stream: &'a str,
    rotated: bool,
    mastering: bool,
    dolby: Option<&'a str>,
}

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
    pub color: Color,
    pub dolby: bool,
    pub full_range: bool,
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
        // FFmpeg can nest a track in several groups and print those groups
        // before lower-numbered streams. Keep one entry per input index so
        // track selection matches -map 0:V:0 and -map 0:a:0.
        let mut streams: std::collections::BTreeMap<u32, Track> = std::collections::BTreeMap::new();
        let mut current = None;
        for line in log.lines() {
            if let Some(track) = current.and_then(|i| streams.get_mut(&i)) {
                if let Some(value) = line.trim_start().strip_prefix("DOVI configuration record:") {
                    track.dolby = Some(value);
                }
                track.mastering |= line.contains("Mastering display metadata");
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
            if let Some(index) = current
                && let Some((_, angle)) = line.split_once("rotation of ")
                && let Some(n) = angle
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                && n.abs().round() as u32 % 180 == 90
                && let Some(track) = streams.get_mut(&index)
            {
                track.rotated = true;
            }
            let Some(stream) = line.trim_start().strip_prefix("Stream #0:") else {
                continue;
            };
            let Some(index) = stream
                .split(|ch: char| !ch.is_ascii_digit())
                .next()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            current = Some(index);
            streams.entry(index).or_insert(Track {
                stream,
                ..Default::default()
            });
        }
        for (
            index,
            Track {
                stream,
                rotated,
                mastering,
                dolby,
            },
        ) in streams
        {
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
                s.video = codec(v);
                s.fps = v
                    .split(", ")
                    .find_map(|p| p.strip_suffix(" fps")?.parse::<f64>().ok())
                    .filter(|n| n.is_finite() && *n > 0.)
                    .unwrap_or_default();
                s.color = Color::detect(v, mastering, dolby);
                s.dolby = dolby.is_some();
                s.full_range = v.contains("(pc,");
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
                    (s.width, s.height) = if rotated { (h, w) } else { (w, h) };
                }
            } else if let Some((_, sub)) = stream.split_once(": Subtitle: ") {
                s.subs.push((index, codec(sub)))
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, Source};

    #[test]
    fn dolby_requires_a_matching_base_layer() {
        let log = " Stream #0:0: Video: hevc, yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 1920x1080\n   DOVI configuration record: profile: 8, bl flag: 1, compatibility id: 4";
        let src = Source::parse(log);
        assert!(src.dolby);
        assert_eq!(src.color, Color::Hlg);
        assert_eq!(
            Source::parse(&log.replace("profile: 8", "profile: 5")).color,
            Color::UnknownHdr
        );
        assert_eq!(
            Source::parse(&log.replace("arib-std-b67", "smpte2084")).color,
            Color::UnknownHdr
        );
        assert_eq!(
            Source::parse(
                &log.replace("arib-std-b67", "smpte2084")
                    .replace("id: 4", "id: 1")
            )
            .color,
            Color::Pq
        );
    }
    #[test]
    fn grouped_mov_keeps_portrait_dimensions_and_hdr() {
        let log = concat!(
            "  Duration: 00:00:12.34, start: 0.0\n",
            "  Stream group #0:0[0x1]: Track Reference:\n",
            "    Stream #0:0[0x1](und): Video: hevc (Main 10), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 1920x1080, 29.65 fps\n",
            "        Display Matrix: rotation of -90.00 degrees\n",
            "    Stream #0:2[0x3](und): Data: none\n",
            "  Stream group #0:1[0x1]: Track Reference:\n",
            "    Stream #0:0[0x1](und): Video: hevc (Main 10), yuv420p10le, 1920x1080, 29.65 fps\n",
            "        Display Matrix: rotation of -90.00 degrees\n",
            "  Stream #0:1(und): Audio: aac (LC), 44100 Hz, mono, fltp\n",
        );
        let s = Source::parse(log);
        assert_eq!((s.width, s.height), (1080, 1920));
        assert_eq!(s.video, "hevc");
        assert_eq!(s.video_bits, 10);
        assert_eq!(s.color, Color::Hlg);
        assert_eq!(s.fps, 29.65);
        assert_eq!(s.seconds, 12.34);
        assert_eq!(s.audio, ["aac"]);
    }

    #[test]
    fn grouped_tracks_follow_ffmpeg_mapping_order_without_duplicates() {
        let s = Source::parse(concat!(
            "  Stream group #0:0: Track Reference:\n",
            "    Stream #0:5: Video: vp9, yuv420p, 1280x720\n",
            "      displaymatrix: rotation of 90.00 degrees\n",
            "    Stream #0:4: Audio: opus, 48000 Hz, stereo, fltp\n",
            "    Stream #0:6: Subtitle: subrip\n",
            "  Stream #0:0: Video: mjpeg, yuvj420p, 300x300 (attached pic)\n",
            "  Stream #0:1: Video: h264, yuv420p, 640x360 [SAR 1:1 DAR 16:9], 24 fps\n",
            "  Stream #0:2: Audio: aac, 44100 Hz, mono, fltp\n",
            "  Stream #0:4: Audio: opus, 48000 Hz, stereo, fltp\n",
            "  Stream #0:6: Subtitle: subrip\n",
        ));
        assert_eq!(s.cover, Some(0));
        assert_eq!(s.video, "h264");
        assert_eq!((s.width, s.height), (640, 360));
        assert_eq!(s.color, Color::Sdr);
        assert_eq!(s.audio, ["aac", "opus"]);
        assert_eq!((s.rate, s.channels), (44100, 1));
        assert_eq!(s.subs, [(6, "subrip".into())]);
    }
}
