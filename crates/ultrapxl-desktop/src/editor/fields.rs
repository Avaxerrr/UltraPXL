//! Format-dependent native controls. Values and validation share the same row definitions.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Adjust,
    Transform,
    Markup,
    Trim,
    Tags,
    Export,
    Advanced,
    Presets,
}
use Page::*;
impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Adjust => "Adjust",
            Transform => "Crop & size",
            Markup => "Markup",
            Trim => "Trim & sound",
            Tags => "Tags & art",
            Export => "Export",
            Advanced => "Advanced",
            Presets => "Presets",
        }
    }
    pub fn pages(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Photo => &[Adjust, Transform, Markup, Export, Advanced, Presets],
            Kind::Video => &[Trim, Transform, Adjust, Export, Advanced, Presets],
            Kind::Audio => &[Trim, Tags, Export, Advanced, Presets],
        }
    }
}
pub(super) fn codecs(fmt: &str) -> &'static [&'static str] {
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

#[derive(Clone)]
pub(super) struct Row {
    pub label: &'static str,
    pub value: String,
    pub options: Vec<String>,
    pub slider: Option<(f64, f64)>,
}
impl Row {
    pub fn color(&self) -> Option<u32> {
        if matches!(self.label, "Color" | "Background") {
            u32::from_str_radix(self.value.trim_start_matches('#'), 16).ok()
        } else {
            None
        }
    }
    pub fn is_switch(&self) -> bool {
        self.label != "Selection" && self.options == ["No", "Yes"]
    }
    pub fn display(&self, value: &str) -> String {
        match (self.label, value) {
            ("Format", _) => value.to_uppercase(),
            ("Finish", "auto") => "Automatic".into(),
            ("Finish", "copy") => "Stream copy".into(),
            ("Finish", "small") => "Small file".into(),
            ("Finish", "high") => "High quality".into(),
            ("Codec", "hevc") => "H.265 / HEVC".into(),
            ("Codec", "h264") => "H.264".into(),
            ("Codec", "auto") => "Automatic".into(),
            ("Codec", _) => value.to_uppercase(),
            ("Depth (bits)" | "Channels" | "Sample rate (Hz)", "0") => "Original / auto".into(),
            ("Rotation", _) => format!("{}°", value.parse::<u32>().unwrap_or(0) * 90),
            ("Selection", "Yes") => "Remove range".into(),
            ("Selection", "No") => "Keep range".into(),
            (_, s) => {
                let mut it = s.chars();
                it.next()
                    .map(|c| c.to_uppercase().to_string() + it.as_str())
                    .unwrap_or_default()
            }
        }
    }
}
#[derive(Clone)]
pub(super) struct Form {
    pub r: Recipe,
    pub brush: Mark,
    pub ratio: String,
    pub preset: String,
    pub at: f64,
    pub presets: Vec<(String, Output)>,
    pub selected: String,
    pub linked: bool,
    pub precise: bool,
    pub hdr: bool,
    pub dim: (u32, u32),
    pub ext: String,
}
impl Form {
    pub fn new(r: Recipe, at: f64) -> Self {
        Self {
            r,
            at,
            brush: Mark {
                tool: "arrow".into(),
                size: 10,
                color: [255, 75, 58],
                ..Default::default()
            },
            ratio: "free".into(),
            preset: String::new(),
            presets: vec![],
            selected: String::new(),
            linked: true,
            precise: false,
            hdr: false,
            dim: (0, 0),
            ext: String::new(),
        }
    }
    // A change is applied to a temporary form. The caller commits the result
    // only if the complete value is valid, leaving incomplete typing alone.
    pub fn rows(
        &mut self,
        k: Kind,
        page: Page,
        change: Option<(usize, &str)>,
    ) -> Result<Vec<Row>, String> {
        let mut rows = Vec::<Row>::new();
        let e = &mut self.r.edits;
        let o = &mut self.r.output;
        macro_rules! input {
            () => {
                change.filter(|(i, _)| *i == rows.len()).map(|(_, v)| v)
            };
        }
        macro_rules! num {
            ($label:expr,$target:expr,$min:expr,$max:expr,$slider:expr) => {{
                if let Some(v) = input!() {
                    let err = || format!("{} must be between {} and {}.", $label, $min, $max);
                    let s = v.trim().replace(',', ".");
                    let x: f64 = s.parse().map_err(|_| err())?;
                    if !(($min as f64)..=($max as f64)).contains(&x) {
                        return Err(err());
                    }
                    $target = s.parse().map_err(|_| err())?;
                }
                rows.push(Row {
                    label: $label,
                    value: $target.to_string(),
                    options: vec![],
                    slider: if $slider {
                        Some(($min as f64, $max as f64))
                    } else {
                        None
                    },
                });
            }};
            ($label:expr,$target:expr,$min:expr,$max:expr) => {
                num!($label, $target, $min, $max, false)
            };
        }
        macro_rules! text {
            ($label:expr,$target:expr) => {{
                if let Some(v) = input!() {
                    $target = v.into()
                }
                rows.push(Row {
                    label: $label,
                    value: $target.clone(),
                    options: vec![],
                    slider: None,
                });
            }};
        }
        macro_rules! pick {
            ($label:expr,$target:expr,$list:expr) => {{
                let options: Vec<String> = $list.iter().map(|x| x.to_string()).collect();
                if let Some(v) = input!() {
                    if !options.iter().any(|s| s == v) {
                        return Err("Select a valid option.".into());
                    }
                    $target = v.parse().map_err(|_| "Invalid selection.")?;
                }
                rows.push(Row {
                    label: $label,
                    value: $target.to_string(),
                    options,
                    slider: None,
                });
            }};
        }
        macro_rules! flag {
            ($label:expr,$target:expr) => {{
                if let Some(v) = input!() {
                    $target = v == "Yes"
                }
                rows.push(Row {
                    label: $label,
                    value: if $target { "Yes" } else { "No" }.into(),
                    options: vec!["No".into(), "Yes".into()],
                    slider: None,
                });
            }};
        }
        macro_rules! color {
            ($label:expr,$target:expr) => {{
                let mut hex = format!("#{:02X}{:02X}{:02X}", $target[0], $target[1], $target[2]);
                text!($label, hex);
                let v = hex.trim_start_matches('#');
                let rgb = u32::from_str_radix(v, 16)
                    .ok()
                    .filter(|_| v.len() == 6)
                    .ok_or("Enter a color such as #1076CC.")?;
                $target = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
            }};
        }
        let photo = k == Kind::Photo;
        match page {
            Adjust => {
                if photo {
                    num!("Exposure (EV)", e.exposure, -5, 5, true);
                }
                num!("Brightness", e.brightness, -100, 100, true);
                num!("Contrast", e.contrast, -100, 100, true);
                num!("Saturation", e.saturation, -100, 100, true);
                if photo {
                    num!("Temperature", e.temperature, -100, 100, true);
                    num!("Highlights", e.highlights, -100, 100, true);
                    num!("Shadows", e.shadows, -100, 100, true);
                    num!("Sharpness", e.sharpen, 0, 100, true);
                    num!("Denoise", e.denoise, 0, 100, true);
                }
            }
            Transform if self.precise => {
                let (w, h) = self.dim;
                let mut crop = e.crop.unwrap_or([0, 0, w, h]);
                num!("Left (px)", crop[0], 0, w.saturating_sub(1));
                num!("Top (px)", crop[1], 0, h.saturating_sub(1));
                // Moving a numeric origin to the edge can reduce the available
                // space. Keep the other fields and guide within the same bounds.
                let max_w = w.saturating_sub(crop[0]);
                let max_h = h.saturating_sub(crop[1]);
                crop[2] = crop[2].min(max_w);
                crop[3] = crop[3].min(max_h);
                num!("Crop width (px)", crop[2], 1, max_w);
                num!("Crop height (px)", crop[3], 1, max_h);
                if change.is_some() {
                    e.crop = (crop != [0, 0, w, h]).then_some(crop);
                }
            }
            Transform => {
                pick!(
                    "Crop ratio",
                    self.ratio,
                    [
                        "free", "original", "1:1", "4:3", "3:2", "16:9", "9:16", "4:5", "2:3",
                        "21:9"
                    ]
                );
                pick!("Rotation", e.turns, [0, 1, 2, 3]);
                flag!("Flip horizontally", e.flip_x);
                flag!("Flip vertically", e.flip_y);
                if photo {
                    num!("Straighten (°)", e.straighten, -45, 45, true);
                }
                flag!("Lock proportions", self.linked);
                let width = input!().is_some();
                num!("Width (px)", e.width, 0, 65535);
                let height = input!().is_some();
                num!("Height (px)", e.height, 0, 65535);
                if self.linked && width {
                    e.height = 0
                }
                if self.linked && height {
                    e.width = 0
                }
                if self.linked && e.width > 0 && e.height > 0 && change.is_some() {
                    e.height = 0
                }
                let [_, _, mut w, mut h] = e.crop.unwrap_or([0, 0, self.dim.0, self.dim.1]);
                if e.turns % 2 == 1 {
                    std::mem::swap(&mut w, &mut h);
                }
                let mut ratio = if e.width > 0 {
                    100. * f64::from(e.width) / f64::from(w.max(1))
                } else if e.height > 0 {
                    100. * f64::from(e.height) / f64::from(h.max(1))
                } else {
                    100.
                };
                ratio = (ratio * 100.).round() / 100.;
                let percent = input!().is_some();
                num!("Resize (%)", ratio, 0.01, 1000.);
                if percent {
                    e.width = if ratio == 100. {
                        0
                    } else {
                        (w as f64 * ratio / 100.).round().max(1.) as u32
                    };
                    e.height = 0;
                    self.linked = true;
                }
                if photo {
                    match self.ext.as_str() {
                        "tif" | "tiff" | "ico" => num!("Page index", e.page, 0, 100000),
                        "gif" | "apng" | "png" | "webp" | "avis" | "avif" => {
                            num!("Frame index", e.frame, 0, 100000)
                        }
                        _ => (),
                    }
                }
            }
            Markup => {
                pick!(
                    "Tool",
                    self.brush.tool,
                    ["pen", "arrow", "rectangle", "text", "blur", "pixelate"]
                );
                color!("Color", self.brush.color);
                num!("Size (px)", self.brush.size, 1, 512);
                text!("Label", self.brush.text);
            }
            Trim => {
                num!("Playhead (s)", self.at, 0, 864000);
                num!("Start (s)", e.start, 0, 864000);
                num!("End (s)", e.end, 0, 864000);
                flag!("Selection", e.cut);
                let mut speed = e.speed.max(1);
                if e.speed == 0 {
                    speed = 100
                }
                num!("Speed (%)", speed, 25, 400, true);
                e.speed = if speed == 100 { 0 } else { speed };
                if k == Kind::Video {
                    flag!("Mute", e.mute);
                }
                num!("Gain (dB)", e.gain, -60, 24, true);
                num!("Fade in (s)", e.fade_in, 0, 3600);
                num!("Fade out (s)", e.fade_out, 0, 3600);
                flag!("Normalize", e.normalize);
            }
            Tags => {
                text!("Title", e.title);
                text!("Artist", e.artist);
                text!("Album", e.album);
                flag!("Keep tags", o.metadata);
                flag!("Keep cover", o.artwork);
            }
            Export => {
                let previous = o.format.clone();
                pick!("Format", o.format, formats(k).collect::<Vec<_>>());
                if previous != o.format {
                    *o = project::last(k, &o.format).unwrap_or_else(|| Output {
                        format: o.format.clone(),
                        ..Default::default()
                    });
                    self.selected.clear();
                }
                let modes = if photo { &MODES[..6] } else { MODES };
                let before = o.mode.clone();
                pick!("Finish", o.mode, modes);
                if before != o.mode && o.mode != "custom" {
                    o.quality = match o.mode.as_str() {
                        "small" => 68,
                        "balanced" => 85,
                        _ => 95,
                    };
                    o.bitrate = 0;
                    o.crf = 0;
                    o.target_mb = 0;
                    o.codec = "auto".into();
                    o.depth = 0;
                    o.hardware = false;
                    if o.mode == "copy" {
                        o.tone_map = false;
                    }
                }
                let fmt = o.format.as_str();
                if codecs(fmt).len() > 1 && o.mode != "copy" {
                    pick!("Codec", o.codec, codecs(fmt));
                }
                if photo {
                    if matches!(fmt, "jpg" | "avif")
                        || (matches!(fmt, "webp" | "jxl")
                            && !matches!(o.mode.as_str(), "auto" | "lossless"))
                    {
                        if input!().is_some() && o.format == "jpg" && o.mode == "auto" {
                            o.mode = "custom".into();
                        }
                        num!("Quality", o.quality, 1, 100, true);
                    }
                    if matches!(fmt, "tif" | "png") {
                        pick!("Depth (bits)", o.depth, [0, 8, 16]);
                    }
                    if matches!(fmt, "png" | "webp" | "jxl" | "tif") {
                        flag!("Transparency", o.alpha);
                    }
                    if matches!(fmt, "jpg" | "webp" | "png") {
                        flag!("Keep metadata", o.metadata);
                        if o.metadata {
                            flag!("Keep location", o.gps);
                        }
                    }
                    if matches!(fmt, "jpg" | "webp" | "png" | "tif") {
                        flag!("Keep ICC profile", o.icc);
                    }
                } else {
                    if o.mode != "copy" {
                        if self.hdr && !AUDIO.contains(&fmt) {
                            let mut choice = String::from(if o.tone_map {
                                "Convert to SDR"
                            } else {
                                "Preserve HDR"
                            });
                            pick!("HDR output", choice, ["Preserve HDR", "Convert to SDR"]);
                            o.tone_map = choice == "Convert to SDR";
                        }
                        if AUDIO.contains(&fmt) {
                            if matches!(fmt, "flac" | "wav" | "aiff") || o.codec == "alac" {
                                if matches!(fmt, "wav" | "aiff") {
                                    pick!("Depth (bits)", o.depth, [0, 16, 24, 32]);
                                } else {
                                    pick!("Depth (bits)", o.depth, [0, 16, 24]);
                                }
                            } else {
                                num!("Bitrate (kbps)", o.bitrate, 0, 512);
                            }
                            pick!(
                                "Sample rate (Hz)",
                                o.sample_rate,
                                [
                                    0, 8000, 16000, 22050, 32000, 44100, 48000, 88200, 96000,
                                    176400, 192000
                                ]
                            );
                            pick!("Channels", o.channels, [0, 1, 2, 6, 8]);
                            flag!("Keep cover", o.artwork);
                        } else if fmt != "png" {
                            num!("Frame rate", o.fps, 0, 240);
                            if !matches!(fmt, "gif" | "webp") {
                                pick!("Depth (bits)", o.depth, [0, 8, 10]);
                                flag!("Keep extra tracks", o.tracks);
                            }
                        }
                    }
                    flag!("Keep metadata", o.metadata);
                }
            }
            Advanced => {
                let f = o.format.as_str();
                if photo {
                    pick!(
                        "Resampling",
                        o.resize,
                        ["lanczos", "cubic", "linear", "nearest"]
                    );
                    if f == "jpg" {
                        flag!("Progressive", o.progressive);
                        pick!("Chroma", o.chroma, ["auto", "444", "422", "420"]);
                    }
                    if matches!(f, "jpg" | "png") {
                        num!("DPI", o.dpi, 0, 65535);
                    }
                    if matches!(f, "png" | "jxl" | "avif")
                        || (f == "webp" && !matches!(o.mode.as_str(), "auto" | "lossless"))
                    {
                        num!("Compression", o.compression, 0, 9, true);
                    }
                    color!("Background", o.background);
                } else if AUDIO.contains(&f) {
                    if f == "flac" {
                        num!("Compression", o.compression, 0, 9, true);
                    }
                    if matches!(f, "mp3" | "ogg" | "opus") {
                        flag!("Variable bitrate", o.vbr);
                    }
                    flag!("Peak limiter", o.limiter);
                    flag!("Dither", o.dither);
                } else if f == "png" {
                    num!("Compression", o.compression, 0, 9, true);
                } else if f == "webp" {
                    num!("Quality", o.quality, 1, 100, true);
                } else if f != "gif" {
                    num!("CRF", o.crf, 0, 51);
                    num!("Bitrate (kbps)", o.bitrate, 0, 1000000);
                    num!("Target size (MB)", o.target_mb, 0, 1000000);
                    num!("Keyframe interval", o.keyframe, 0, 10000);
                    pick!("Encoder speed", o.preset, ["fast", "medium", "slow"]);
                    flag!("NVIDIA NVENC", o.hardware);
                    flag!("Peak limiter", o.limiter);
                }
            }
            Presets => {
                let mut names = vec![String::new()];
                names.extend(self.presets.iter().map(|p| p.0.clone()));
                let picking = input!().is_some();
                pick!("Saved presets", self.selected, names);
                if picking
                    && let Some((name, out)) =
                        self.presets.iter().find(|(s, _)| s == &self.selected)
                {
                    *o = out.clone();
                    self.preset = name.clone();
                }
                text!("Preset name", self.preset);
            }
        }
        Ok(rows)
    }
}

#[test]
fn all_panels_and_encoders_fit_the_editor() {
    for k in [Kind::Photo, Kind::Video, Kind::Audio] {
        for fmt in formats(k) {
            for &p in Page::pages(k) {
                let mut form = Form::new(Recipe::default(), 0.);
                form.r.output.format = fmt.into();
                form.hdr = k == Kind::Video;
                let rows = form.rows(k, p, None).unwrap();
                assert!(rows.len() <= 10);
                for (i, row) in rows.iter().enumerate() {
                    form.rows(k, p, Some((i, &row.value))).unwrap();
                }
                form.r.validate(k).unwrap();
            }
        }
    }
}

#[test]
fn hdr_output_is_clip_specific_and_cannot_override_stream_copy() {
    let mut f = Form::new(Recipe::default(), 0.);
    f.r.output.format = "mp4".into();
    let rows = |f: &mut Form| f.rows(Kind::Video, Export, None).unwrap();
    assert!(!rows(&mut f).iter().any(|row| row.label == "HDR output"));
    f.hdr = true;
    let fields = rows(&mut f);
    let i = fields
        .iter()
        .position(|row| row.label == "HDR output")
        .unwrap();
    assert_eq!(fields[i].value, "Preserve HDR");
    f.rows(Kind::Video, Export, Some((i, "Convert to SDR")))
        .unwrap();
    assert!(f.r.output.tone_map);
    f.rows(Kind::Video, Export, Some((1, "copy"))).unwrap();
    assert!(!f.r.output.tone_map);
    assert!(!rows(&mut f).iter().any(|row| row.label == "HDR output"));
}
