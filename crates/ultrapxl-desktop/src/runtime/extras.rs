//! Optional EXIF and thumbnail work. No background activity until enabled.
use super::*;
use exif::{In, Tag};
use std::io::{Cursor, Read};

pub const UPDATED: u32 = WM_APP + 7;
pub type Rows = Vec<(&'static str, String)>;
pub struct Tile {
    pub delta: isize,
    pub image: Option<Arc<Image>>,
}
enum Reply {
    Info(Rows),
    Thumbnail(isize, Arc<Image>),
}
struct Job {
    window: usize,
    reply: SyncSender<Reply>,
    cancel: Cancellation,
    path: PathBuf,
    rev: Revision,
    info: bool,
    tiles: Vec<(isize, PathBuf)>,
    photo: Arc<Photo>,
}
impl Job {
    fn send(&self, result: Reply) {
        if self.reply.try_send(result).is_ok() && self.window != 0 {
            // SAFETY: no pointers cross threads.
            unsafe {
                PostMessageW(self.window as HWND, UPDATED, 0, 0);
            }
        }
    }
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
            ("Make", Tag::Make),
            ("Camera", Tag::Model),
            ("Lens", Tag::LensModel),
            ("Exposure", Tag::ExposureTime),
            ("Aperture", Tag::FNumber),
            ("ISO", Tag::PhotographicSensitivity),
            ("Focal length", Tag::FocalLength),
            ("Orientation", Tag::Orientation),
            ("Color space", Tag::ColorSpace),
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
fn spawn() -> Mailbox<Job> {
    let mut cache = std::collections::VecDeque::<(PathBuf, Revision, Arc<Image>)>::new();
    Mailbox::spawn("details", move |job: Job| {
        let mut decoder = Decoder::default();
        if job.info && job.cancel.current() && revision(&job.path) == Some(job.rev) {
            let rows = metadata(&job.path);
            if revision(&job.path) == Some(job.rev) {
                job.send(Reply::Info(rows));
            }
        }
        for (delta, path) in &job.tiles {
            if !job.cancel.current() {
                break;
            }
            if *delta == 0 {
                job.send(Reply::Thumbnail(0, thumbnail(&job.photo.image)));
                continue;
            }
            if path.as_os_str().as_encoded_bytes().starts_with(br"\\") {
                continue;
            }
            let Ok(m) = fs::symlink_metadata(path) else {
                continue;
            };
            if !m.is_file() || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
                continue;
            }
            let rev = Revision(m.creation_time(), m.last_write_time(), m.file_size());
            let tile = if let Some((_, _, cached)) =
                cache.iter().find(|(p, r, _)| p == path && *r == rev)
            {
                cached.clone()
            } else {
                let limit = budget().bytes.min(64 << 20);
                if m.len() > limit as u64 {
                    continue;
                }
                let image = if ultrapxl_image::camera_raw(path) {
                    ultrapxl_image::raw_preview(path, &job.cancel)
                } else {
                    decoder
                        .decode_while(path, |size| size <= limit, &job.cancel)
                        .ok()
                };
                let Some(image) = image else {
                    continue;
                };
                if revision(path) != Some(rev) {
                    continue;
                }
                let tile = thumbnail(&image.into());
                if cache.len() == 12 {
                    cache.pop_front();
                }
                cache.push_back((path.clone(), rev, tile.clone()));
                tile
            };
            job.send(Reply::Thumbnail(*delta, tile));
        }
    })
}
#[derive(Default)]
pub struct Extras {
    worker: Option<Mailbox<Job>>,
    rx: Option<mpsc::Receiver<Reply>>,
    cancel: Cancellation,
    pub rows: Rows,
    pub tiles: Vec<Tile>,
}
impl Extras {
    pub fn clear(&mut self) {
        self.cancel.cancel();
        self.rx = None;
        self.rows.clear();
        self.tiles.clear();
    }
    pub fn request(
        &mut self,
        window: usize,
        gallery: &ultrapxl_core::Gallery,
        photo: &Arc<Photo>,
        info: bool,
        strip: bool,
    ) {
        self.clear();
        if !info && !strip {
            return;
        }
        let Some(path) = gallery.current() else {
            return;
        };
        let (reply, rx) = mpsc::sync_channel(6);
        self.rx = Some(rx);
        self.cancel = Cancellation::default();
        let mut tiles = Vec::new();
        if strip && let Some(i) = gallery.index() {
            let first = i.saturating_sub(2).min(gallery.len().saturating_sub(5));
            for index in first..(first + 5).min(gallery.len()) {
                let delta = index as isize - i as isize;
                if let Some(item) = gallery.neighbor(delta) {
                    tiles.push((delta, item.to_owned()));
                    self.tiles.push(Tile { delta, image: None });
                }
            }
            tiles.sort_by_key(|(d, _)| d.unsigned_abs());
        }
        if info {
            self.rows = vec![
                (
                    "Dimensions",
                    format!("{} × {}", photo.image.width, photo.image.height),
                ),
                (
                    "File size",
                    format!("{:.1} KiB", photo.revision.2 as f64 / 1024.),
                ),
                ("Decoder", photo.codec.to_uppercase()),
            ];
        }
        self.worker.get_or_insert_with(spawn).send(Job {
            window,
            path: path.to_owned(),
            rev: photo.revision,
            reply,
            cancel: self.cancel.clone(),
            info,
            tiles,
            photo: photo.clone(),
        });
    }
    pub fn drain(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        while let Ok(reply) = rx.try_recv() {
            changed = true;
            match reply {
                Reply::Info(rows) => self.rows.extend(rows),
                Reply::Thumbnail(delta, image) => {
                    if let Some(tile) = self.tiles.iter_mut().find(|t| t.delta == delta) {
                        tile.image = Some(image)
                    }
                }
            }
        }
        changed
    }
}

#[test]
fn exif_selects_known_tags_and_handles_missing_metadata() {
    // Little-endian TIFF, one inline camera make.
    let tiff = b"II\x2a\0\x08\0\0\0\x01\0\x0f\x01\x02\0\x04\0\0\0Cam\0\0\0\0\0";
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
