//! Optional EXIF and thumbnail work. No background activity until enabled.
use super::*;
use exif::{In, Tag};
use std::io::{Cursor, Read};

pub const UPDATED: u32 = WM_APP + 7;
pub type Rows = Vec<(&'static str, String)>;
pub struct Tile {
    pub delta: isize,
    pub image: Option<Arc<Image>>,
    pub pending: bool,
    pub video: bool,
    pub audio: bool,
}
/// Exact 8-bit working-space counts. Fully transparent samples have
/// no recoverable color. The last channel is Rec. 709 luma.
pub type Histogram = [[u32; 256]; 4];
fn histogram(src: &ultrapxl_image::Frame, cancel: &Cancellation) -> Option<Box<Histogram>> {
    let mut bins = Box::new([[0; 256]; 4]);
    for y in 0..src.height {
        if !cancel.current() {
            return None;
        }
        for x in 0..src.width {
            let [r, g, b, a] = src.rgba(x, y);
            if a == 0 {
                continue;
            }
            let luma =
                (2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b) + 5000) / 10000;
            bins[0][r as usize] += 1;
            bins[1][g as usize] += 1;
            bins[2][b as usize] += 1;
            bins[3][luma as usize] += 1;
        }
    }
    Some(bins)
}

enum Reply {
    Histogram(Box<Histogram>),
    Info(Rows),
    Thumbnail(isize, Arc<Image>),
    StripFinished,
}
struct Job {
    window: usize,
    reply: SyncSender<Reply>,
    cancel: Cancellation,
    path: PathBuf,
    rev: Revision,
    info: bool,
    histogram: bool,
    tiles: Vec<(isize, PathBuf)>,
    photo: Option<Arc<Photo>>,
}
fn metadata(path: &Path) -> Rows {
    let mut rows = Vec::new();
    let mut bytes = Vec::new();
    if let Ok(file) = fs::File::open(path)
        && file.take(2 << 20).read_to_end(&mut bytes).is_ok()
        && let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(bytes))
    {
        for (label, tag) in [
            ("Taken", Tag::DateTimeOriginal),
            ("UTC offset", Tag::OffsetTimeOriginal),
            ("Make", Tag::Make),
            ("Camera", Tag::Model),
            ("Lens make", Tag::LensMake),
            ("Lens", Tag::LensModel),
            ("Exposure", Tag::ExposureTime),
            ("Aperture", Tag::FNumber),
            ("ISO", Tag::PhotographicSensitivity),
            ("Focal length", Tag::FocalLength),
            ("35mm equiv.", Tag::FocalLengthIn35mmFilm),
            ("Exposure bias", Tag::ExposureBiasValue),
            ("Metering", Tag::MeteringMode),
            ("Program", Tag::ExposureProgram),
            ("Mode", Tag::ExposureMode),
            ("White balance", Tag::WhiteBalance),
            ("Flash", Tag::Flash),
            ("Focus distance", Tag::SubjectDistance),
            ("Scene", Tag::SceneCaptureType),
            ("Orientation", Tag::Orientation),
            ("Color space", Tag::ColorSpace),
            ("Software", Tag::Software),
            ("Artist", Tag::Artist),
            ("Copyright", Tag::Copyright),
        ] {
            if let Some(field) = exif.get_field(tag, In::PRIMARY) {
                let value = field.display_value().with_unit(&exif).to_string();
                rows.push((
                    label,
                    value
                        .trim_matches('"')
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(100)
                        .collect(),
                ));
            }
        }
    }
    if rows.is_empty() {
        rows.push(("EXIF", "No readable tags".into()));
    }
    if let Ok(file) = fs::File::open(path) {
        let status = ultrapxl_image::color::profile_status(&mut std::io::BufReader::new(file));
        rows.push(("ICC profile", status.into()));
    }
    rows
}

fn thumbnail(src: &ultrapxl_image::Frame) -> Arc<Image> {
    let scale = (128. / src.width as f64)
        .min(96. / src.height as f64)
        .min(1.);
    let width = (src.width as f64 * scale).round().max(1.) as u32;
    let height = (src.height as f64 * scale).round().max(1.) as u32;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let sy = (2 * y + 1) * src.height / (2 * height);
            let sx = (2 * x + 1) * src.width / (2 * width);
            pixels.extend_from_slice(&src.pixel(sx, sy));
        }
    }
    Arc::new(Image {
        width,
        height,
        pixels,
    })
}
// Decode one neighbor at a time. Leave most headroom for navigation
// when the scheduler reduces its budget. A visible strip can still use
// small local files and the separately bounded native JPEG reduction.
fn thumbnail_limit(policy: CachePolicy) -> usize {
    if policy.bytes <= 64 << 20 {
        (policy.bytes / 4).max(1 << 20)
    } else {
        (policy.bytes / 2).min(64 << 20)
    }
}

#[derive(Default)]
struct TileCache(std::collections::VecDeque<(PathBuf, Revision, Arc<Image>)>);

impl TileCache {
    fn trim(&mut self, bytes: usize) -> usize {
        // At most 3 MiB (64 × 128 × 96 × 4) for reversals in mixed folders.
        // Fall back to one visible strip as memory pressure rises.
        let capacity = (bytes / (2 << 20)).clamp(9, 64);
        while self.0.len() > capacity {
            self.0.pop_front();
        }
        capacity
    }

    fn get(&mut self, path: &Path, rev: Revision) -> Option<Arc<Image>> {
        let index = self.0.iter().position(|(p, _, _)| p == path)?;
        let item = self.0.remove(index)?;
        if item.1 != rev {
            return None;
        }
        let image = item.2.clone();
        self.0.push_back(item);
        Some(image)
    }
    fn insert(&mut self, path: PathBuf, rev: Revision, image: Arc<Image>, bytes: usize) {
        let capacity = self.trim(bytes);
        if self.0.len() == capacity {
            self.0.pop_front();
        }
        self.0.push_back((path, rev, image));
    }
}

fn spawn() -> Mailbox<Job> {
    let mut cache = TileCache::default();
    Mailbox::spawn("details", move |job: Job| {
        let send = |result| {
            if job.reply.try_send(result).is_ok() && job.window != 0 {
                // SAFETY: no pointers cross threads.
                unsafe {
                    PostMessageW(job.window as HWND, UPDATED, 0, 0);
                }
            }
        };
        if !job.tiles.is_empty()
            && job.cancel.current()
            && let Some(photo) = &job.photo
        {
            send(Reply::Thumbnail(0, thumbnail(&photo.image)));
        }
        let mut decoder = Decoder::default();
        if job.info && job.cancel.current() && revision(&job.path) == Some(job.rev) {
            let rows = metadata(&job.path);
            if revision(&job.path) == Some(job.rev) {
                send(Reply::Info(rows));
            }
        }
        if job.histogram
            && let Some(photo) = &job.photo
            && let Some(bins) = histogram(&photo.image, &job.cancel)
        {
            send(Reply::Histogram(bins));
        }
        // A slow neighboring codec must not pin a full-size previous selection.
        drop(job.photo);
        // Repopulate overlapping tiles before waiting on an uncached video.
        cache.trim(budget().bytes);
        let mut misses = Vec::new();
        for (delta, path) in &job.tiles {
            if !job.cancel.current() {
                break;
            }
            if *delta == 0 && !video::supported(path) {
                continue;
            }
            let Some(rev) = speculative_revision(path) else {
                continue;
            };
            if let Some(cached) = cache.get(path, rev) {
                send(Reply::Thumbnail(*delta, cached));
            } else {
                misses.push((*delta, path, rev));
            }
        }
        let mut strip = video::preview::Strip::default();
        for (delta, path, rev) in misses {
            if !job.cancel.current() {
                break;
            }
            let policy = budget();
            let limit = thumbnail_limit(policy);
            if super::audio::song(path) {
                continue;
            }
            let image = if video::supported(path) {
                strip.thumbnail(path, &job.cancel)
            } else if ultrapxl_image::camera_raw(path) {
                // The camera preview decoder can allocate up to 32 MiB.
                if limit < ultrapxl_image::MAX_PREVIEW_BYTES || rev.bytes > limit as u64 {
                    continue;
                }
                ultrapxl_image::raw_preview(path, &job.cancel).map(Into::into)
            } else {
                decoder.decode_for_thumbnail(path, rev.bytes, limit, &job.cancel)
            };
            let Some(image) = image else {
                continue;
            };
            if !job.cancel.current() || revision(path) != Some(rev) {
                continue;
            }
            let tile = thumbnail(&image);
            cache.insert(path.clone(), rev, tile.clone(), policy.bytes);
            send(Reply::Thumbnail(delta, tile));
        }
        if !job.tiles.is_empty() && job.cancel.current() {
            send(Reply::StripFinished);
        }
    })
}
#[derive(Default)]
pub struct Extras {
    worker: Option<Mailbox<Job>>,
    rx: Option<mpsc::Receiver<Reply>>,
    cancel: Cancellation,
    pub rows: Rows,
    pub histogram: Option<Box<Histogram>>,
    pub tiles: Vec<Tile>,
}
impl Extras {
    pub fn clear(&mut self) {
        self.cancel.cancel();
        self.rx = None;
        self.histogram = None;
        self.rows.clear();
        self.tiles.clear();
    }
    pub fn request(
        &mut self,
        window: usize,
        gallery: &ultrapxl_core::Gallery,
        photo: Option<&Arc<Photo>>,
        info: bool,
        capacity: usize,
        histogram: bool,
    ) {
        self.clear();
        if !info && capacity == 0 && !histogram {
            return;
        }
        let Some(path) = gallery.current() else {
            return;
        };
        // One reply per tile plus metadata, histogram and completion, even when the UI
        // thread has not consumed any of the completed work yet.
        let (reply, rx) = mpsc::sync_channel(capacity + 3);
        self.rx = Some(rx);
        self.cancel = Cancellation::default();
        let mut tiles = Vec::new();
        if capacity > 0
            && let Some(i) = gallery.index()
        {
            let first = i
                .saturating_sub(capacity / 2)
                .min(gallery.len().saturating_sub(capacity));
            for index in first..(first + capacity).min(gallery.len()) {
                let delta = index as isize - i as isize;
                if let Some(item) = gallery.neighbor(delta) {
                    tiles.push((delta, item.to_owned()));
                    self.tiles.push(Tile {
                        delta,
                        image: None,
                        pending: true,
                        video: video::supported(item),
                        audio: super::audio::song(item),
                    });
                }
            }
            tiles.sort_by_key(|(d, _)| d.unsigned_abs());
        }
        if info && let Some(photo) = photo {
            self.rows = vec![
                (
                    "Dimensions",
                    format!("{} × {}", photo.image.width, photo.image.height),
                ),
                (
                    "File size",
                    format!("{:.1} KiB", photo.revision.bytes as f64 / 1024.),
                ),
                (
                    "Megapixels",
                    format!(
                        "{:.2} MP",
                        f64::from(photo.image.width) * f64::from(photo.image.height) / 1_000_000.
                    ),
                ),
                ("Decoder", photo.codec.to_uppercase()),
            ];
        }
        self.worker.get_or_insert_with(spawn).send(Job {
            window,
            path: path.to_owned(),
            rev: photo.map(|p| p.revision).unwrap_or_default(),
            reply,
            cancel: self.cancel.clone(),
            info,
            histogram,
            tiles,
            photo: photo.cloned(),
        });
    }
    pub fn drain(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        while let Ok(reply) = rx.try_recv() {
            changed = true;
            match reply {
                Reply::Histogram(bins) => self.histogram = Some(bins),
                Reply::Info(rows) => self.rows.extend(rows),
                Reply::StripFinished => {
                    for tile in &mut self.tiles {
                        tile.pending = false;
                    }
                }
                Reply::Thumbnail(delta, image) => {
                    if let Some(tile) = self.tiles.iter_mut().find(|t| t.delta == delta) {
                        tile.image = Some(image);
                        tile.pending = false;
                    }
                }
            }
        }
        changed
    }
}

#[test]
fn tile_cache_prioritizes_recent_reversals_and_validates_revisions() {
    let mut cache = TileCache::default();
    let image = Arc::new(Image {
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 255],
    });
    let rev = Revision::default();
    for i in 0..64 {
        cache.insert(i.to_string().into(), rev, image.clone(), 224 << 20);
    }
    assert!(cache.get(Path::new("0"), rev).is_some());
    cache.insert("64".into(), rev, image, 224 << 20);
    assert!(cache.get(Path::new("1"), rev).is_none());
    cache.trim(0);
    assert_eq!(cache.0.len(), 9);
    assert!(cache.get(Path::new("0"), rev).is_some());
    let mut replaced = rev;
    replaced.bytes += 1;
    assert!(cache.get(Path::new("0"), replaced).is_none());
    assert!(cache.get(Path::new("0"), rev).is_none());
}

#[test]
fn exif_selects_known_tags_and_handles_missing_metadata() {
    // Little-endian TIFF with inline make and software fields.
    let tiff = b"II\x2a\0\x08\0\0\0\x02\0\x0f\x01\x02\0\x04\0\0\0Cam\0\x31\x01\x02\0\x04\0\0\0App\0\0\0\0\0";
    let path = std::env::temp_dir().join(format!("ultrapxl-exif-{}.tif", std::process::id()));
    use std::io::Write;
    fs::File::create_new(&path)
        .unwrap()
        .write_all(tiff)
        .unwrap();
    let rows = metadata(&path);
    fs::remove_file(&path).unwrap();
    assert_eq!(
        rows,
        [
            ("Make", "Cam".to_owned()),
            ("Software", "App".to_owned()),
            ("ICC profile", "No supported profile".to_owned())
        ]
    );
    assert_eq!(metadata(&path)[0].0, "EXIF");
}

#[test]
fn packed_thumbnails_match_bgra() {
    let (width, height) = (377, 191);
    let samples: Vec<_> = (0..width * height).map(|i| i as u8).collect();
    let pixels = samples.iter().flat_map(|&v| [v, v, v, 255]).collect();
    let expected = thumbnail(
        &Image {
            width,
            height,
            pixels,
        }
        .into(),
    );
    let rgb = samples.iter().flat_map(|&v| [v; 3]).collect();
    for src in [
        ultrapxl_image::Frame::from_gray(width, height, samples).unwrap(),
        ultrapxl_image::Frame::from_rgb(width, height, rgb).unwrap(),
    ] {
        let thumb = thumbnail(&src);
        assert_eq!(
            (thumb.width, thumb.height),
            (expected.width, expected.height)
        );
        assert_eq!(thumb.pixels, expected.pixels);
    }
}

#[test]
fn histogram_counts_opaque_and_unpremultiplied_samples_and_honors_cancel() {
    let img = Image {
        width: 4,
        height: 1,
        pixels: vec![0, 0, 255, 255, 0, 128, 0, 128, 255, 0, 0, 255, 0, 0, 0, 0],
    }
    .into();
    let cancel = Cancellation::default();
    let h = histogram(&img, &cancel).unwrap();
    for band in h.iter() {
        assert_eq!(band.iter().sum::<u32>(), 3);
    }
    assert_eq!((h[0][255], h[1][255], h[2][255]), (1, 1, 1));
    assert_eq!((h[3][54], h[3][182], h[3][18]), (1, 1, 1));
    cancel.cancel();
    assert!(histogram(&img, &cancel).is_none());
}

#[test]
fn thumbnail_workspace_scales_down_with_preload_headroom() {
    for (mib, allowed) in [(224, 64), (128, 64), (64, 16), (8, 2), (0, 1)] {
        assert_eq!(
            thumbnail_limit(CachePolicy { bytes: mib << 20 }),
            allowed << 20
        );
    }
}
