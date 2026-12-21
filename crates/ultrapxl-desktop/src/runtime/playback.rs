//! Lazy worker. Each clip owns a private reply channel. Dropping it cancels
//! the old stream, even if a decoder returns after the selection changed.
use super::*;
use std::time::{Duration, Instant};
use ultrapxl_image::animation::{Animation, Frame};

pub const FRAME: u32 = WM_APP + 6;

struct Job {
    path: PathBuf,
    rev: Revision,
    frames: SyncSender<Result<Option<Frame>, String>>,
    advance: mpsc::Receiver<()>,
    window: usize,
}
impl Job {
    fn send(&self, frame: Result<Option<Frame>, String>) -> bool {
        if self.frames.send(frame).is_err() {
            return false;
        }
        if self.window != 0 {
            // SAFETY: the notification carries no data or pointers.
            unsafe {
                PostMessageW(self.window as HWND, FRAME, 0, 0);
            }
        }
        true
    }
    fn play(&self) -> Result<(), String> {
        let mut cycle = 0u64;
        loop {
            if revision(&self.path) != Some(self.rev) {
                return Err("File changed during playback".into());
            }
            let Some(mut stream) = Animation::open(&self.path)? else {
                break;
            };
            let mut any = false;
            while let Some(frame) = stream.next_frame()? {
                any = true;
                if !self.send(Ok(Some(frame))) || self.advance.recv().is_err() {
                    return Ok(());
                }
            }
            cycle += 1;
            if !any || (stream.plays() != 0 && cycle >= stream.plays() as u64) {
                break;
            }
        }
        self.send(Ok(None));
        Ok(())
    }
}

struct Stream {
    frames: mpsc::Receiver<Result<Option<Frame>, String>>,
    advance: SyncSender<()>,
    due: Instant,
}
#[derive(Default)]
pub struct Player {
    worker: Option<Mailbox<Job>>,
    stream: Option<Stream>,
    frame: Option<Arc<Photo>>,
    serial: u64,
    pub note: Option<String>,
}
impl Player {
    pub fn stop(&mut self) {
        self.stream = None;
        self.frame = None;
        self.note = None;
    }
    pub fn start(&mut self, window: usize, path: PathBuf, rev: Revision) {
        self.stop();
        let (tx, frames) = mpsc::sync_channel(1);
        let (advance, rx) = mpsc::sync_channel(1);
        self.stream = Some(Stream {
            frames,
            advance,
            due: Instant::now(),
        });
        self.worker
            .get_or_insert_with(|| {
                Mailbox::spawn("animation", |job: Job| {
                    if let Err(e) = job.play() {
                        job.send(Err(e));
                    }
                })
            })
            .send(Job {
                path,
                rev,
                frames: tx,
                advance: rx,
                window,
            });
    }
    pub fn active(&self) -> bool {
        self.stream.is_some()
    }
    pub fn displayed(&self) -> Option<(u64, &Arc<Photo>)> {
        self.frame.as_ref().map(|p| (self.serial, p))
    }
    pub fn advance_now(&mut self) {
        if let Some(stream) = &mut self.stream {
            stream.due = Instant::now();
        }
    }
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.stream
            .as_ref()?
            .due
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())
    }
    // A frame is requested only once its predecessor has been consumed.
    pub fn tick(&mut self, source: &Photo, now: Instant) -> bool {
        let Some(stream) = &mut self.stream else {
            return false;
        };
        if now < stream.due {
            return false;
        }
        let result = match stream.frames.try_recv() {
            Ok(frame) => frame,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Animation stopped".into()),
        };
        match result {
            Ok(Some(Frame { image, delay })) => {
                self.serial = self.serial.wrapping_sub(1);
                self.frame = Some(Arc::new(Photo {
                    image: image.into(),
                    revision: source.revision,
                    candidate: false,
                    decode_us: 0,
                    codec: source.codec,
                }));
                stream.due =
                    now + delay.clamp(Duration::from_millis(10), Duration::from_secs(65535));
                let _ = stream.advance.try_send(());
            }
            end => {
                self.note = end.err();
                self.stream = None;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(ext: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../ultrapxl-image/src/animation/fixtures/slide.{ext}"
        ))
    }
    #[test]
    fn follows_delays_repeats_and_ignores_previous_session() {
        let mut player = Player::default();
        let path = path("gif");
        let rev = revision(&path).unwrap();
        let photo = Photo {
            image: ultrapxl_image::decode(&path).unwrap().into(),
            revision: rev,
            candidate: true,
            decode_us: 0,
            codec: "test",
        };
        let other = super::tests::path("webp");
        player.start(0, other.clone(), revision(&other).unwrap());
        player.start(0, path, rev);
        let mut now = Instant::now();
        let limit = now + Duration::from_secs(5);
        for n in 0..=4 {
            while !player.tick(&photo, now) {
                assert!(Instant::now() < limit);
                thread::yield_now();
            }
            if n == 4 {
                break;
            }
            let (serial, p) = player.displayed().unwrap();
            assert_eq!(serial, u64::MAX - n);
            let (color, ms) = if n % 2 == 0 {
                ([0, 0, 255, 255], 80)
            } else {
                ([255, 0, 0, 255], 120)
            };
            assert_eq!(&p.image.pixel(0, 0), &color);
            assert_eq!(player.remaining(now), Some(Duration::from_millis(ms)));
            assert!(!player.tick(&photo, now));
            now += Duration::from_millis(ms);
        }
        assert!(!player.active());
        assert!(player.note.is_none());
        player.stop();
        assert!(player.displayed().is_none());
    }
}
