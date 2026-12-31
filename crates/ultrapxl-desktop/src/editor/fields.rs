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
/// Only fields with distinct behavior need an identity. Plain labels are presentation only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Plain,
    Switch,
    Color,
    Selection,
    Format,
    Finish,
    Codec,
    AutoNumber,
    Rotation,
    Width,
    Height,
    Resize,
    Lock,
    Playhead,
    CropRatio,
}

#[derive(Clone, Copy)]
pub(super) struct Slider {
    pub min: f64,
    pub max: f64,
    scale: f64,
}
impl Slider {
    pub fn value(self, fraction: f64) -> f64 {
        let value = self.min + (self.max - self.min) * fraction;
        (value * self.scale).round() / self.scale
    }
}

#[derive(Clone)]
pub(super) struct Row {
    pub field: Field,
    pub label: &'static str,
    pub value: String,
    pub options: Vec<String>,
    pub slider: Option<Slider>,
}
impl Row {
    pub fn color(&self) -> Option<u32> {
        if self.field == Field::Color {
            u32::from_str_radix(self.value.trim_start_matches('#'), 16).ok()
        } else {
            None
        }
    }
    pub fn is_switch(&self) -> bool {
        matches!(self.field, Field::Switch | Field::Lock)
    }
    pub fn display(&self, value: &str) -> String {
        match (self.field, value) {
            (Field::Format, _) => value.to_uppercase(),
            (Field::Finish, "auto") => "Automatic".into(),
            (Field::Finish, "copy") => "Stream copy".into(),
            (Field::Finish, "small") => "Small file".into(),
            (Field::Finish, "high") => "High quality".into(),
            (Field::Codec, "hevc") => "H.265 / HEVC".into(),
            (Field::Codec, "h264") => "H.264".into(),
            (Field::Codec, "auto") => "Automatic".into(),
            (Field::Codec, _) => value.to_uppercase(),
            (Field::AutoNumber, "0") => "Original / auto".into(),
            (Field::Rotation, _) => format!("{}°", value.parse::<u32>().unwrap_or(0) * 90),
            (Field::Selection, "Yes") => "Remove range".into(),
            (Field::Selection, "No") => "Keep range".into(),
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
    fn crop_size(&self) -> (u32, u32) {
        let e = &self.r.edits;
        let [_, _, w, h] = e.crop.unwrap_or([0, 0, self.dim.0, self.dim.1]);
        if e.turns % 2 == 1 { (h, w) } else { (w, h) }
    }

    fn resize_percent(&self) -> f64 {
        let (w, h) = self.crop_size();
        let e = &self.r.edits;
        let ratio = if e.width > 0 {
            f64::from(e.width) / f64::from(w.max(1))
        } else if e.height > 0 {
            f64::from(e.height) / f64::from(h.max(1))
        } else {
            1.
        };
        (ratio * 10000.).round() / 100.
    }

    // A zero dimension requests automatic sizing. The last edited side wins.
    fn apply_resize(&mut self, rows: &mut [Row], index: usize, percent: f64) {
        let Some(field) = rows.get(index).map(|row| row.field) else {
            return;
        };
        let w = self.crop_size().0;
        let e = &mut self.r.edits;
        match field {
            Field::Resize => {
                e.width = if percent == 100. {
                    0
                } else {
                    (f64::from(w) * percent / 100.).round().max(1.) as u32
                };
                e.height = 0;
                self.linked = true;
            }
            Field::Height if self.linked => e.width = 0,
            Field::Width if self.linked => e.height = 0,
            Field::Lock if self.linked && e.width > 0 => e.height = 0,
            _ => return,
        }
        // Rows are in display order, which can put a dependent field first.
        for row in rows {
            row.value = match row.field {
                Field::Width => self.r.edits.width.to_string(),
                Field::Height => self.r.edits.height.to_string(),
                Field::Resize => self.resize_percent().to_string(),
                Field::Lock => if self.linked { "Yes" } else { "No" }.into(),
                _ => continue,
            };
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
            ($label:expr,$target:expr,$min:expr,$max:expr) => {
                num!($label, $target, $min, $max, Field::Plain, None)
            };
            ($label:expr,$target:expr,$min:expr,$max:expr,$field:expr) => {
                num!($label, $target, $min, $max, $field, None)
            };
            ($label:expr,$target:expr,$min:expr,$max:expr,$field:expr,$slider:expr) => {{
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
                    field: $field,
                    label: $label,
                    value: $target.to_string(),
                    options: vec![],
                    slider: $slider,
                });
            }};
        }
        macro_rules! slider {
            ($label:expr,$target:expr,$min:expr,$max:expr,$scale:expr) => {
                num!(
                    $label,
                    $target,
                    $min,
                    $max,
                    Field::Plain,
                    Some(Slider {
                        min: $min as f64,
                        max: $max as f64,
                        scale: $scale,
                    })
                )
            };
        }
        macro_rules! text {
            ($label:expr,$target:expr) => {
                text!($label, $target, Field::Plain)
            };
            ($label:expr,$target:expr,$field:expr) => {{
                if let Some(v) = input!() {
                    $target = v.into()
                }
                rows.push(Row {
                    field: $field,
                    label: $label,
                    value: $target.clone(),
                    options: vec![],
                    slider: None,
                });
            }};
        }
        macro_rules! pick {
            ($label:expr,$target:expr,$list:expr) => {
                pick!($label, $target, $list, Field::Plain)
            };
            ($label:expr,$target:expr,$list:expr,$field:expr) => {{
                let options: Vec<String> = $list.iter().map(|x| x.to_string()).collect();
                if let Some(v) = input!() {
                    if !options.iter().any(|s| s == v) {
                        return Err("Select a valid option.".into());
                    }
                    $target = v.parse().map_err(|_| "Invalid selection.")?;
                }
                rows.push(Row {
                    field: $field,
                    label: $label,
                    value: $target.to_string(),
                    options,
                    slider: None,
                });
            }};
        }
        macro_rules! flag {
            ($label:expr,$target:expr) => {
                flag!($label, $target, Field::Switch)
            };
            ($label:expr,$target:expr,$field:expr) => {{
                if let Some(v) = input!() {
                    $target = v == "Yes"
                }
                rows.push(Row {
                    field: $field,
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
                text!($label, hex, Field::Color);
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
                    slider!("Exposure (EV)", e.exposure, -5, 5, 100.);
                }
                slider!("Brightness", e.brightness, -100, 100, 1.);
                slider!("Contrast", e.contrast, -100, 100, 1.);
                slider!("Saturation", e.saturation, -100, 100, 1.);
                if photo {
                    slider!("Temperature", e.temperature, -100, 100, 1.);
                    slider!("Highlights", e.highlights, -100, 100, 1.);
                    slider!("Shadows", e.shadows, -100, 100, 1.);
                    slider!("Sharpness", e.sharpen, 0, 100, 1.);
                    slider!("Denoise", e.denoise, 0, 100, 1.);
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
                    ],
                    Field::CropRatio
                );
                pick!("Rotation", e.turns, [0, 1, 2, 3], Field::Rotation);
                flag!("Flip horizontally", e.flip_x);
                flag!("Flip vertically", e.flip_y);
                if photo {
                    slider!("Straighten (°)", e.straighten, -45, 45, 10.);
                }
                flag!("Lock proportions", self.linked, Field::Lock);
                num!("Width (px)", e.width, 0, 65535, Field::Width);
                num!("Height (px)", e.height, 0, 65535, Field::Height);
                let mut ratio = self.resize_percent();
                num!("Resize (%)", ratio, 0.01, 1000., Field::Resize);
                if let Some((index, _)) = change {
                    self.apply_resize(&mut rows, index, ratio);
                }
                let e = &mut self.r.edits;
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
                num!("Playhead (s)", self.at, 0, 864000, Field::Playhead);
                num!("Start (s)", e.start, 0, 864000);
                num!("End (s)", e.end, 0, 864000);
                flag!("Selection", e.cut, Field::Selection);
                let mut speed = e.speed.max(1);
                if e.speed == 0 {
                    speed = 100
                }
                slider!("Speed (%)", speed, 25, 400, 1.);
                e.speed = if speed == 100 { 0 } else { speed };
                if k == Kind::Video {
                    flag!("Mute", e.mute);
                }
                slider!("Gain (dB)", e.gain, -60, 24, 10.);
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
                pick!(
                    "Format",
                    o.format,
                    formats(k).collect::<Vec<_>>(),
                    Field::Format
                );
                if previous != o.format {
                    *o = project::last(k, &o.format).unwrap_or_else(|| Output {
                        format: o.format.clone(),
                        ..Default::default()
                    });
                    self.selected.clear();
                }
                let modes = if photo { &MODES[..6] } else { MODES };
                let before = o.mode.clone();
                pick!("Finish", o.mode, modes, Field::Finish);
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
                    pick!("Codec", o.codec, codecs(fmt), Field::Codec);
                }
                if photo {
                    if matches!(fmt, "jpg" | "avif")
                        || (matches!(fmt, "webp" | "jxl")
                            && !matches!(o.mode.as_str(), "auto" | "lossless"))
                    {
                        if input!().is_some() && o.format == "jpg" && o.mode == "auto" {
                            o.mode = "custom".into();
                            if let Some(finish) = rows.iter_mut().find(|r| r.field == Field::Finish)
                            {
                                finish.value.clone_from(&o.mode);
                            }
                        }
                        slider!("Quality", o.quality, 1, 100, 1.);
                    }
                    if matches!(fmt, "tif" | "png") {
                        pick!("Depth (bits)", o.depth, [0, 8, 16], Field::AutoNumber);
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
                                    pick!(
                                        "Depth (bits)",
                                        o.depth,
                                        [0, 16, 24, 32],
                                        Field::AutoNumber
                                    );
                                } else {
                                    pick!("Depth (bits)", o.depth, [0, 16, 24], Field::AutoNumber);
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
                                ],
                                Field::AutoNumber
                            );
                            pick!("Channels", o.channels, [0, 1, 2, 6, 8], Field::AutoNumber);
                            flag!("Keep cover", o.artwork);
                        } else if fmt != "png" {
                            num!("Frame rate", o.fps, 0, 240);
                            if !matches!(fmt, "gif" | "webp") {
                                pick!("Depth (bits)", o.depth, [0, 8, 10], Field::AutoNumber);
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
                        slider!("Compression", o.compression, 0, 9, 1.);
                    }
                    color!("Background", o.background);
                } else if AUDIO.contains(&f) {
                    if f == "flac" {
                        slider!("Compression", o.compression, 0, 9, 1.);
                    }
                    if matches!(f, "mp3" | "ogg" | "opus") {
                        flag!("Variable bitrate", o.vbr);
                    }
                    flag!("Peak limiter", o.limiter);
                    flag!("Dither", o.dither);
                } else if f == "png" {
                    slider!("Compression", o.compression, 0, 9, 1.);
                } else if f == "webp" {
                    slider!("Quality", o.quality, 1, 100, 1.);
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

#[test]
fn behavior_is_independent_of_field_labels() {
    let mut form = Form::new(Recipe::default(), 0.);
    let mut rows = form.rows(Kind::Photo, Adjust, None).unwrap();
    rows[0].label = "Light";
    assert_eq!(rows[0].slider.unwrap().value(0.6234), 1.23);
    let mut rows = form.rows(Kind::Video, Trim, None).unwrap();
    let selection = rows
        .iter_mut()
        .find(|r| r.field == Field::Selection)
        .unwrap();
    selection.label = "Range";
    assert!(!selection.is_switch());
    assert_eq!(selection.display("Yes"), "Remove range");
    let mut rows = form.rows(Kind::Photo, Markup, None).unwrap();
    let color = rows.iter_mut().find(|r| r.field == Field::Color).unwrap();
    color.label = "Ink";
    assert!(color.color().is_some());
}

#[test]
fn resize_uses_the_rotated_crop_for_photos_and_movies() {
    for kind in [Kind::Photo, Kind::Video] {
        let mut form = Form::new(Recipe::default(), 0.);
        form.dim = (1200, 800);
        form.r.edits.crop = Some([10, 10, 600, 400]);
        form.r.edits.turns = 1;
        let fields = form.rows(kind, Transform, None).unwrap();
        let index = |field| fields.iter().position(|r| r.field == field).unwrap();
        for (field, input, width, height, percent) in [
            (Field::Resize, "50", 200, 0, "50"),
            (Field::Height, "450", 0, 450, "75"),
            (Field::Width, "100", 100, 0, "25"),
            (Field::Resize, "100", 0, 0, "100"),
        ] {
            let rows = form
                .rows(kind, Transform, Some((index(field), input)))
                .unwrap();
            assert_eq!((form.r.edits.width, form.r.edits.height), (width, height));
            assert_eq!(rows[index(Field::Width)].value, width.to_string());
            assert_eq!(rows[index(Field::Height)].value, height.to_string());
            assert_eq!(rows[index(Field::Resize)].value, percent);
        }
    }
}
