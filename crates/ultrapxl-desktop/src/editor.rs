//! Quick Edit. Recipes contain only source-relative edits and encoder preferences.
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};
mod av;
mod photo;
pub(crate) mod project;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Photo,
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub edits: Edits,
    pub output: Output,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Edits {
    pub frame: u32,
    pub page: u32,              // zero based
    pub crop: Option<[u32; 4]>, // source pixels x,y,width,height
    pub turns: u8,              // clockwise quarters
    pub flip_x: bool,
    pub flip_y: bool,
    pub straighten: f64, // degrees
    pub width: u32,
    pub height: u32,   // 0 auto
    pub exposure: f64, // EV
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub temperature: i32,
    pub highlights: i32,
    pub shadows: i32, // signed -100..100
    pub sharpen: u8,
    pub denoise: u8,      // 0..100
    pub marks: Vec<Mark>, // after transforms, before resize. Coordinates normalized 0..1
    pub start: f64,
    pub end: f64,   // seconds; end=0 effective EOF
    pub cut: bool,  // remove selected range instead
    pub speed: u16, // percent; 0 means default 100
    pub mute: bool,
    pub gain: f64, // dB
    pub fade_in: f64,
    pub fade_out: f64, // seconds
    pub normalize: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: Option<PathBuf>,
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub tool: String, // pen, arrow, rectangle, blur, pixelate, text
    pub points: Vec<[f32; 2]>,
    pub color: [u8; 3],
    pub size: u32, // source pixels
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    pub format: String,  // lowercase extension
    pub mode: String,    // auto, lossless, high, balanced, small, custom, copy (packet-aligned)
    pub quality: u8,     // 1..100
    pub depth: u8,       // 0 auto, 8/16/24/32
    pub compression: u8, // 0..9
    pub metadata: bool,
    pub gps: bool,
    pub icc: bool,
    pub alpha: bool,
    pub background: [u8; 3],
    pub dpi: u16,       // 0 original
    pub chroma: String, // auto, 444,422,420
    pub progressive: bool,
    pub resize: String, // lanczos, cubic, linear, nearest
    pub codec: String,  // auto, h264, hevc, av1, vp9, ffv1, prores, alac, aac, pcm, float
    pub crf: u8,        // 0 auto
    pub bitrate: u32,   // kbps, 0 auto (video for movies)
    pub target_mb: u32, // 0 off
    pub fps: f64,       // 0 auto
    pub keyframe: u32,  // 0 auto
    pub preset: String, // fast,medium,slow
    pub hardware: bool,
    pub tone_map: bool,
    pub tracks: bool, // preserve compatible tracks
    pub sample_rate: u32,
    pub channels: u8, // 0 auto
    pub vbr: bool,
    pub dither: bool,
    pub limiter: bool,
    pub artwork: bool,
}
impl Default for Output {
    fn default() -> Self {
        Self {
            format: "png".into(),
            mode: "auto".into(),
            quality: 95,
            depth: 0,
            compression: 5,
            metadata: true,
            gps: true,
            icc: true,
            alpha: true,
            background: [255; 3],
            dpi: 0,
            chroma: "auto".into(),
            progressive: false,
            resize: "lanczos".into(),
            codec: "auto".into(),
            crf: 0,
            bitrate: 0,
            target_mb: 0,
            fps: 0.,
            keyframe: 0,
            preset: "medium".into(),
            hardware: false,
            tone_map: false,
            tracks: true,
            sample_rate: 0,
            channels: 0,
            vbr: true,
            dither: false,
            limiter: false,
            artwork: true,
        }
    }
}

#[derive(Default, Clone)]
pub struct Job {
    stop: Arc<AtomicBool>,
    percent: Arc<AtomicU8>,
}
impl Job {
    pub fn progress(&self, value: u8) {
        self.percent.store(value.min(100), Ordering::Relaxed)
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
pub fn ffmpeg() -> Result<PathBuf, String> {
    if let Ok(exe) = std::env::current_exe() {
        let path = exe.with_file_name("video").join("ffmpeg.exe");
        if path.is_file() {
            return Ok(path);
        }
    }
    #[cfg(test)]
    {
        let test =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/video-tools/ffmpeg.exe");
        if test.is_file() {
            return Ok(test);
        }
    }
    Err("Install the editing runtime in video\\ffmpeg.exe beside UltraPXL.".into())
}

mod dialog;
mod fields;
mod worker;
pub(crate) use dialog::show;

#[derive(Default)]
pub(crate) struct Selection {
    pub kind: Kind,
    pub path: PathBuf,
    pub edits: Edits,
    pub at: f64,
    pub duration: f64,
    pub fps: f64,
    pub dim: (u32, u32),
    pub peaks: Option<Arc<crate::runtime::audio::analysis::Samples>>,
}

impl Selection {
    /// Direct Explorer edits use the same source probe as saved projects.
    /// Never open a player, enumerate the folder or resolve a playlist.
    pub(crate) fn direct(files: &[PathBuf]) -> Option<Self> {
        let [path] = files else { return None };
        let kind = if crate::runtime::audio::song(path) {
            Kind::Audio
        } else if crate::runtime::video::supported(path) {
            Kind::Video
        } else if ultrapxl_image::supported(path) {
            Kind::Photo
        } else {
            return None;
        };
        Some(Self {
            kind,
            path: path.clone(),
            ..Default::default()
        })
    }
}

#[test]
fn direct_edits_accept_one_source_file() {
    for (name, kind) in [
        ("My photo.JpG", Kind::Photo),
        ("photo.dng", Kind::Photo),
        ("clip.MKV", Kind::Video),
        ("曲.flac", Kind::Audio),
    ] {
        let s = Selection::direct(&[name.into()]).unwrap();
        assert_eq!((s.kind, s.path), (kind, PathBuf::from(name)));
    }
    for name in ["album.m3u", "tracks.cue", "song.upxl", "other.txt"] {
        assert!(Selection::direct(&[name.into()]).is_none());
    }
    assert!(Selection::direct(&[]).is_none());
    assert!(Selection::direct(&["a.png".into(), "b.jpg".into()]).is_none());
}

pub(crate) fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("upxl"))
}

const PHOTOS: &[&str] = &["png", "jpg", "webp", "tif", "bmp", "avif", "jxl"];
const AUDIO: &[&str] = &["flac", "wav", "mp3", "m4a", "aac", "opus", "ogg", "aiff"];
const VIDEO: &[&str] = &["mp4", "mkv", "mov", "webm"];
const FRAME_FORMATS: &[&str] = &["gif", "webp", "png"];

// "auto" is the editor default. Remaining entries are explicit encoders,
// independent of the wider set of codecs a container can copy unchanged.
fn codecs(fmt: &str) -> &'static [&'static str] {
    match fmt {
        "mp4" => &["auto", "h264", "hevc", "av1"],
        "mkv" => &["auto", "h264", "hevc", "av1", "vp9", "ffv1"],
        "mov" => &["auto", "h264", "hevc", "prores"],
        "webm" => &["auto", "vp9", "av1"],
        "m4a" => &["auto", "aac", "alac"],
        "wav" | "aiff" => &["auto", "pcm", "float"],
        _ => &["auto"],
    }
}
const MODES: &[&str] = &[
    "auto", "lossless", "high", "balanced", "small", "custom", "copy",
];
fn formats(kind: Kind) -> impl Iterator<Item = &'static str> {
    let groups: &[&[&str]] = match kind {
        Kind::Photo => &[PHOTOS],
        Kind::Video => &[VIDEO, FRAME_FORMATS, AUDIO],
        Kind::Audio => &[AUDIO],
    };
    groups.iter().flat_map(|group| group.iter().copied())
}
fn recommended(kind: Kind, src: &Path) -> Output {
    let input = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let fmt = match kind {
        Kind::Photo => match input.as_str() {
            "tiff" | "tif" => "tif",
            "webp" => "webp",
            _ => "png",
        },
        Kind::Video => match input.as_str() {
            "mkv" => "mkv",
            "mov" => "mov",
            "webm" => "webm",
            _ => "mp4",
        },
        Kind::Audio => "flac",
    };
    Output {
        format: fmt.into(),
        ..Default::default()
    }
}

impl Recipe {
    fn validate(&self, kind: Kind) -> Result<(), String> {
        let e = &self.edits;
        let o = &self.output;
        if !formats(kind).any(|v| v == o.format)
            || !MODES.contains(&o.mode.as_str())
            || !codecs(&o.format).contains(&o.codec.as_str())
            || !["fast", "medium", "slow"].contains(&o.preset.as_str())
            || !["auto", "444", "422", "420"].contains(&o.chroma.as_str())
            || !["lanczos", "linear", "cubic", "nearest"].contains(&o.resize.as_str())
            || !matches!(o.depth, 0 | 8 | 10 | 16 | 24 | 32)
            || !(1..=100).contains(&o.quality)
            || o.compression > 9
            || o.channels > 8
            || o.crf > 63
            || o.bitrate > 1000000
            || o.sample_rate > 384000
            || o.target_mb > 1000000
            || !(0.0..=240.).contains(&o.fps)
        {
            return Err("Check the export format and encoding settings.".into());
        }
        if e.turns > 3
            || !(0.0..=864000.).contains(&e.start)
            || !(0.0..=864000.).contains(&e.end)
            || (e.end > 0. && e.end <= e.start)
            || (e.cut && e.start == 0. && e.end == 0.)
        {
            return Err("Choose a valid range. Set End to 0 for the end of the file.".into());
        }
        if e.width > 65535
            || e.height > 65535
            || u64::from(e.width) * u64::from(e.height) > 120_000_000
            || e.crop.is_some_and(|[x, y, w, h]| {
                w == 0 || h == 0 || x.checked_add(w).is_none() || y.checked_add(h).is_none()
            })
            || !(-45.0..=45.).contains(&e.straighten)
            || !(-5.0..=5.).contains(&e.exposure)
            || [
                e.brightness,
                e.contrast,
                e.saturation,
                e.temperature,
                e.shadows,
                e.highlights,
            ]
            .iter()
            .any(|x| !(-100..=100).contains(x))
            || e.sharpen > 100
            || e.denoise > 100
            || !matches!(e.speed, 0 | 25..=400)
            || !(-60.0..=24.).contains(&e.gain)
            || ![e.fade_in, e.fade_out]
                .iter()
                .all(|v| (0.0..=3600.).contains(v))
            || e.frame > 100000
            || e.page > 100000
            || e.marks.len() > 256
            || e.marks.iter().map(|m| m.points.len()).sum::<usize>() > 32000
            || e.marks.iter().any(|m| {
                !matches!(
                    m.tool.as_str(),
                    "arrow" | "pen" | "rectangle" | "blur" | "pixelate" | "text"
                ) || m.points.len() < 2
                    || m.points.iter().flatten().any(|v| !(0.0..=1.).contains(v))
                    || m.size == 0
                    || m.size > 512
                    || m.text.len() > 1024
            })
            || [&e.title, &e.album, &e.artist]
                .iter()
                .any(|s| s.len() > 1024 || s.contains('\0'))
        {
            return Err("One or more settings exceed the supported editing limits.".into());
        }
        Ok(())
    }
}
