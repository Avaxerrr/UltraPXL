//! Stream a bounded mono analysis pass to memory. No decoded audio on disk.
use super::*;
use crate::runtime::{Revision, budget, local_revision, video};
use ultrapxl_image::{Cancellation, Frame};

#[derive(Default)]
pub struct Samples {
    pub peaks: Vec<u16>,
    pub spectrum: Vec<[u8; 12]>,
}
pub enum Result {
    Cover(Frame),
    Depth(u64),
    Lines(Vec<(Option<f64>, String)>),
    Wave(Arc<Samples>),
}
pub struct Job {
    cancel: Cancellation,
    pub rx: mpsc::Receiver<Result>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
type Cache = std::collections::VecDeque<(PathBuf, Revision, Arc<Samples>)>;
static CACHE: Mutex<Cache> = Mutex::new(Cache::new());
impl Job {
    pub fn start(window: usize, path: PathBuf, duration: f64, embedded: bool) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let cancel = Cancellation::default();
        let token = cancel.clone();
        std::thread::Builder::new()
            .name("audio analysis".into())
            .spawn(move || {
                let publish = |r| {
                    if tx.send(r).is_ok() {
                        wake(window)
                    }
                };
                let Some(rev) = local_revision(&path) else {
                    return;
                };
                if let Some(depth) = flac_depth(&path) {
                    publish(Result::Depth(depth))
                }
                if let Some(text) = list::text(&path.with_extension("lrc")) {
                    publish(Result::Lines(list::lyrics(&text)))
                }
                if budget().bytes == 0 {
                    CACHE.lock().unwrap().clear();
                    return;
                }
                // Skip decoder launches when navigation overtakes this selection.
                std::thread::sleep(Duration::from_millis(140));
                if !token.current() {
                    return;
                }
                for candidate in embedded.then(|| path.clone()).into_iter().chain(
                    ["cover.jpg", "folder.jpg", "cover.png", "folder.png"]
                        .map(|s| path.with_file_name(s)),
                ) {
                    if !token.current() {
                        return;
                    }
                    if local_revision(&candidate).is_some()
                        && let Some(frame) = video::preview::artwork(&candidate, &token)
                    {
                        publish(Result::Cover(frame));
                        break;
                    }
                }
                if !(0.1..=1800.).contains(&duration) || !token.current() {
                    return;
                }
                let cached = CACHE
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(p, r, _)| *p == path && *r == rev)
                    .map(|(_, _, s)| s.clone());
                if let Some(data) = cached {
                    publish(Result::Wave(data));
                    return;
                }
                if let Some(samples) = decode(&path, duration, &token)
                    && token.current()
                    && local_revision(&path) == Some(rev)
                {
                    let data = Arc::new(samples);
                    let mut cache = CACHE.lock().unwrap();
                    cache.push_front((path, rev, data.clone()));
                    cache.truncate(8);
                    publish(Result::Wave(data));
                }
            })
            .ok()?;
        Some(Self { cancel, rx })
    }
}
// The decoder's sample format can be s32 for both 24 and 32 bit files.
fn flac_depth(path: &Path) -> Option<u64> {
    if !path.extension()?.eq_ignore_ascii_case("flac") {
        return None;
    }
    let mut header = [0; 26];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if &header[..4] != b"fLaC" || header[4] & 127 != 0 || header[5..8] != [0, 0, 34] {
        return None;
    }
    let bits = ((header[20] & 1) << 4) + (header[21] >> 4) + 1;
    (4..=32).contains(&bits).then_some(bits as u64)
}
const RATE: usize = 8000;
const BLOCK: usize = 400;
struct Analyzer {
    samples: Samples,
    expected: usize,
    count: usize,
    block: [f32; BLOCK],
    coefficients: [f32; 12],
}
impl Analyzer {
    fn new(duration: f64) -> Self {
        let expected = (duration * RATE as f64) as usize;
        Self {
            expected,
            count: 0,
            block: [0.; BLOCK],
            samples: Samples {
                peaks: vec![0; 1600],
                spectrum: Vec::new(),
            },
            coefficients: [
                60., 100., 160., 240., 360., 520., 760., 1020., 1460., 2000., 2700., 3600.,
            ]
            .map(|f| 2. * (std::f32::consts::TAU * f / RATE as f32).cos()),
        }
    }
    fn push(&mut self, s: i16) {
        let bin = (self.count * 1600 / self.expected.max(1)).min(1599);
        self.samples.peaks[bin] = self.samples.peaks[bin].max(s.unsigned_abs());
        self.block[self.count % BLOCK] = s as f32 / 32768.;
        self.count += 1;
        // Goertzel bins for each 50 ms of the source, prior to user EQ.
        if self.count.is_multiple_of(BLOCK) {
            self.samples.spectrum.push(self.coefficients.map(|k| {
                let (mut a, mut b) = (0., 0.);
                for &x in &self.block {
                    (a, b) = (x + k * a - b, a)
                }
                let power = (a * a + b * b - k * a * b).max(0.);
                (32. * (1. + power * 4.).ln()).min(255.) as u8
            }));
        }
    }
}
fn decode(path: &Path, duration: f64, cancel: &Cancellation) -> Option<Samples> {
    let (name, mut pcm) = output_pipe(256 << 10, "pcm").ok()?;
    let mut child = TrackedChild::spawn(
        player_command()
            .ok()?
            .args([
                "--player-operation-mode=cplayer",
                "--force-window=no",
                "--idle=no",
                "--keep-open=no",
                "--no-video",
                "--no-sub",
                "--no-autoload-files",
                "--ao=pcm",
                "--ao-pcm-waveheader=no",
                "--audio-format=s16",
                "--audio-channels=mono",
                "--audio-samplerate=8000",
                "--demuxer-max-bytes=2MiB",
                "--demuxer-max-back-bytes=0",
                "--priority=belownormal",
            ])
            .arg(format!("--ao-pcm-file={name}"))
            .arg("--")
            .arg(path),
    )
    .ok()?;
    let mut data = Analyzer::new(duration);
    let start = Instant::now();
    let mut bytes = vec![0; 128 << 10];
    while cancel.current()
        && start.elapsed() < Duration::from_secs(25)
        && data.count < data.expected + RATE * 2
    {
        let n = available(&pcm).unwrap_or(0).min(bytes.len()) & !1;
        if n == 0 {
            if child.try_wait().ok().flatten().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        if pcm.read_exact(&mut bytes[..n]).is_err() {
            break;
        }
        for pair in bytes[..n].as_chunks::<2>().0 {
            data.push(i16::from_le_bytes([pair[0], pair[1]]))
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    (data.count > 0 && data.count >= data.expected * 95 / 100).then_some(data.samples)
}
#[test]
fn source_peaks_and_spectrum_follow_real_samples() {
    let mut data = Analyzer::new(1.);
    for i in 0..RATE {
        data.push(if i < RATE / 2 {
            0
        } else {
            (30000. * (std::f32::consts::TAU * 520. * i as f32 / RATE as f32).sin()) as i16
        })
    }
    assert!(data.samples.peaks[..800].iter().all(|&x| x == 0));
    assert_eq!(data.samples.spectrum[2], [0; 12]);
    assert_eq!(data.samples.spectrum[12][5], 255);
    assert!(data.samples.spectrum[12][1] < 5);
}
