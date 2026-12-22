//! Stream a bounded mono analysis pass to memory. No decoded audio on disk.
use super::*;
use crate::runtime::{Revision, budget, local_revision, video};
use ultrapxl_image::{Cancellation, Frame};

#[derive(Default)]
pub struct Samples {
    pub peaks: Vec<u16>,
    pub(super) spectrum: Vec<[u8; 12]>,
    stride: usize,
}
impl Samples {
    pub fn bands(&self, time: f64) -> Option<&[u8; 12]> {
        self.spectrum
            .get((time * 20.) as usize / self.stride.max(1))
    }
}
pub enum Result {
    Cover(Arc<Frame>, Arc<Vec<u8>>),
    Depth(u64),
    Identity(u64),
    Lines(Vec<(Option<f64>, String)>),
    Wave(Arc<Samples>),
}
pub struct Job {
    pub spectrum: bool,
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
type Covers = std::collections::VecDeque<(PathBuf, Revision, Arc<Frame>, Arc<Vec<u8>>)>;
static COVERS: Mutex<Covers> = Mutex::new(Covers::new());

pub(crate) fn clear_cache() {
    CACHE.lock().unwrap().clear();
    COVERS.lock().unwrap().clear();
}

fn cover(candidate: &Path, token: &Cancellation) -> Option<Result> {
    let rev = local_revision(candidate)?;
    let mut cache = COVERS.lock().unwrap();
    if let Some(i) = cache
        .iter()
        .position(|(p, r, _, _)| p == candidate && *r == rev)
    {
        let entry = cache.remove(i)?;
        let result = Result::Cover(entry.2.clone(), entry.3.clone());
        cache.push_front(entry);
        return Some(result);
    }
    drop(cache);
    let (image, png) = video::preview::artwork(candidate, token)?;
    if !token.current() || local_revision(candidate) != Some(rev) {
        return None;
    }
    let (image, png) = (Arc::new(image), Arc::new(png));
    let mut cache = COVERS.lock().unwrap();
    cache.push_front((candidate.into(), rev, image.clone(), png.clone()));
    cache.truncate(3);
    Some(Result::Cover(image, png))
}

impl Job {
    pub fn start(
        window: usize,
        path: PathBuf,
        duration: f64,
        embedded: bool,
        spectrum: bool,
    ) -> Option<Self> {
        // Limit outstanding snapshots if the window stops draining events.
        let (tx, rx) = mpsc::sync_channel(6);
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
                if let Some(id) = rev.position_key() {
                    publish(Result::Identity(id))
                }
                if let Some(depth) = flac_depth(&path) {
                    publish(Result::Depth(depth))
                }
                if let Some(text) = list::text(&path.with_extension("lrc")) {
                    publish(Result::Lines(list::lyrics(&text)))
                }
                if budget().bytes == 0 {
                    clear_cache();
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
                    if let Some(art) = cover(&candidate, &token) {
                        publish(art);
                        break;
                    }
                }
                if !(0.1..=86400.).contains(&duration) || !token.current() {
                    return;
                }
                let mut cache = CACHE.lock().unwrap();
                let mut cached_peaks = None;
                if let Some(i) = cache.iter().position(|(p, r, _)| *p == path && *r == rev)
                    && let Some(entry) = cache.remove(i)
                {
                    cached_peaks = Some(entry.2.peaks.clone());
                    let complete = !spectrum || !entry.2.spectrum.is_empty();
                    publish(Result::Wave(entry.2.clone()));
                    cache.push_front(entry);
                    if complete {
                        return;
                    }
                }
                drop(cache);
                let progress = |samples: &Samples| {
                    // Keep the full waveform visible while adding the spectrum.
                    let peaks = cached_peaks.as_ref().unwrap_or(&samples.peaks).clone();
                    let snapshot = Samples {
                        peaks,
                        spectrum: samples.spectrum.clone(),
                        stride: samples.stride,
                    };
                    if tx.try_send(Result::Wave(Arc::new(snapshot))).is_ok() {
                        wake(window)
                    }
                };
                if let Some(samples) = decode(&path, duration, &token, spectrum, progress)
                    && token.current()
                    && local_revision(&path) == Some(rev)
                {
                    let data = Arc::new(samples);
                    let mut cache = CACHE.lock().unwrap();
                    cache.retain(|(p, _, _)| *p != path);
                    cache.push_front((path, rev, data.clone()));
                    cache.truncate(8);
                    while cache
                        .iter()
                        .map(|(_, _, s)| s.spectrum.capacity() * 12)
                        .sum::<usize>()
                        > 4 << 20
                    {
                        cache.pop_back();
                    }
                    drop(cache);
                    publish(Result::Wave(data));
                }
            })
            .ok()?;
        Some(Self {
            cancel,
            rx,
            spectrum,
        })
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
    fn new(duration: f64, spectrum: bool) -> Self {
        let expected = (duration * RATE as f64) as usize;
        // At most two hours of 20 Hz frames. Sample alternate blocks
        // on very long recordings, keeping the entire timeline addressable.
        let stride = if spectrum {
            (duration / 7200.).ceil() as usize
        } else {
            0
        };
        Self {
            expected,
            count: 0,
            block: [0.; BLOCK],
            samples: Samples {
                peaks: vec![0; 1600],
                spectrum: Vec::with_capacity(if spectrum {
                    (expected / BLOCK).div_ceil(stride)
                } else {
                    0
                }),
                stride,
            },
            coefficients: [
                60., 100., 160., 240., 360., 520., 760., 1020., 1460., 2000., 2700., 3600.,
            ]
            .map(|f| 2. * (std::f32::consts::TAU * f / RATE as f32).cos()),
        }
    }
    fn push(&mut self, mut input: &[[u8; 2]]) {
        // Reduce an entire peak bin at once. No spectral work for the
        // default view, including when decoding a full-length audiobook.
        let stride = self.samples.stride;
        while !input.is_empty() {
            let bin = (self.count * 1600 / self.expected).min(1599);
            let end = ((bin + 1) * self.expected).div_ceil(1600);
            let mut n = if bin == 1599 {
                input.len()
            } else {
                input.len().min(end - self.count)
            };
            let analyze = stride > 0 && (self.count / BLOCK).is_multiple_of(stride);
            let offset = self.count % BLOCK;
            if stride > 0 {
                n = n.min(BLOCK - offset)
            }
            let (chunk, rest) = input.split_at(n);
            input = rest;
            let mut peak = self.samples.peaks[bin];
            for &pair in chunk {
                peak = peak.max(i16::from_le_bytes(pair).unsigned_abs())
            }
            self.samples.peaks[bin] = peak;
            if analyze {
                for (out, &pair) in self.block[offset..].iter_mut().zip(chunk) {
                    *out = i16::from_le_bytes(pair) as f32 / 32768.;
                }
                if offset + n == BLOCK {
                    self.analyze()
                }
            }
            self.count += n;
        }
    }
    fn analyze(&mut self) {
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
fn decode(
    path: &Path,
    duration: f64,
    cancel: &Cancellation,
    spectrum: bool,
    progress: impl Fn(&Samples),
) -> Option<Samples> {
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
    let mut data = Analyzer::new(duration, spectrum);
    let start = Instant::now();
    let mut last = start;
    let mut interval = Duration::from_millis(350);
    let mut activity = start;
    let mut bytes = vec![0; 128 << 10];
    while cancel.current()
        && start.elapsed() < Duration::from_secs_f64(25. + duration / 100.)
        && activity.elapsed() < Duration::from_secs(5)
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
        data.push(bytes[..n].as_chunks::<2>().0);
        activity = Instant::now();
        if last.elapsed() >= interval {
            if budget().bytes == 0 {
                break;
            }
            progress(&data.samples);
            // Larger spectrum snapshots become less frequent to bound
            // copying even over many hours of audio.
            if spectrum {
                interval = (interval * 2).min(Duration::from_secs(15));
            }
            last = activity;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    (data.count > 0 && data.count >= data.expected * 95 / 100).then_some(data.samples)
}
#[test]
fn source_peaks_and_spectrum_follow_real_samples() {
    let mut data = Analyzer::new(1., true);
    for i in 0..RATE {
        data.push(&[(if i < RATE / 2 {
            0
        } else {
            (30000. * (std::f32::consts::TAU * 520. * i as f32 / RATE as f32).sin()) as i16
        })
        .to_le_bytes()]);
    }
    assert!(data.samples.peaks[..800].iter().all(|&x| x == 0));
    assert_eq!(data.samples.spectrum[2], [0; 12]);
    assert_eq!(data.samples.spectrum[12][5], 255);
    assert!(data.samples.spectrum[12][1] < 5);
}

#[test]
fn bins_are_identical_with_or_without_spectrum_and_partial_buffers() {
    let mut a = Analyzer::new(2.124, true);
    let mut b = Analyzer::new(2.124, false);
    let pcm: Vec<_> = (0..18000)
        .map(|i| ((i * 32771) as i16).to_le_bytes())
        .collect();
    a.push(&pcm);
    for chunk in pcm.chunks(317) {
        b.push(chunk)
    }
    assert_eq!(a.samples.peaks, b.samples.peaks);
    assert_eq!(a.samples.spectrum.len(), 45);
    assert_eq!(b.samples.spectrum.capacity(), 0);
    let mut long = Analyzer::new(86400., true);
    long.push(&pcm);
    assert_eq!(long.samples.spectrum.len(), 4);
    assert_eq!(long.samples.bands(1.2), long.samples.spectrum.get(2));
}
