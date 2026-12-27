//! Keep just the opening pictures around the current movie. The playback
//! worker supplies the file revision before the UI can use a prediction.
use super::{Cancellation, Frame, Player, budget, local_revision};
use crate::runtime::{Revision, video::UPDATED};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

const SIDE: usize = 960;
type Job = (Vec<PathBuf>, Cancellation);

#[derive(Default)]
struct Frames(Vec<(PathBuf, Revision, Arc<Frame>)>);

impl Frames {
    fn insert(&mut self, path: PathBuf, rev: Revision, frame: Frame) {
        self.0.retain(|(p, _, _)| *p != path);
        if self.0.len() == 3 {
            self.0.remove(0);
        }
        self.0.push((path, rev, Arc::new(frame)));
    }

    fn get(&mut self, path: &Path, rev: Revision) -> Option<Arc<Frame>> {
        let index = self.0.iter().position(|(p, r, _)| p == path && *r == rev)?;
        let entry = self.0.remove(index);
        let frame = entry.2.clone();
        self.0.push(entry);
        Some(frame)
    }
}

pub(crate) struct Openings {
    jobs: mpsc::Sender<Job>,
    frames: Arc<Mutex<Frames>>,
    cancel: Cancellation,
}

impl Drop for Openings {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Openings {
    pub fn available() -> bool {
        budget().bytes > 64 << 20
    }
    pub fn start(window: usize) -> Option<Self> {
        if window == 0 {
            return None;
        }
        let (jobs, requests) = mpsc::channel();
        let frames = Arc::new(Mutex::new(Frames::default()));
        let cache = frames.clone();
        std::thread::Builder::new()
            .name("video-openings".into())
            .spawn(move || run(window, requests, cache))
            .ok()?;
        Some(Self {
            jobs,
            frames,
            cancel: Cancellation::default(),
        })
    }

    pub fn prepare(&mut self, paths: Vec<PathBuf>) {
        self.cancel.cancel();
        self.cancel = Cancellation::default();
        let _ = self.jobs.send((paths, self.cancel.clone()));
    }

    pub fn get(&self, path: &Path, rev: Revision) -> Option<Arc<Frame>> {
        self.frames.lock().unwrap().get(path, rev)
    }
}

fn run(window: usize, requests: mpsc::Receiver<Job>, cache: Arc<Mutex<Frames>>) {
    let mut player = None;
    loop {
        let (paths, token) = match requests.recv_timeout(Duration::from_millis(600)) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                player = None;
                let Ok(job) = requests.recv() else { break };
                job
            }
            Err(_) => break,
        };
        for path in paths {
            if !token.current() || !Openings::available() {
                break;
            }
            let Some(rev) = local_revision(&path) else {
                continue;
            };
            if cache.lock().unwrap().get(&path, rev).is_some() {
                continue;
            }
            let Some(mut decoder) = player.take().or_else(|| Player::start(SIDE)) else {
                break;
            };
            // Even an identical path can now refer to a different file.
            decoder.path.clear();
            let Some((frame, _)) = decoder.extract(&path, Some(0.), &token) else {
                continue;
            };
            player = Some(decoder);
            if !token.current() || local_revision(&path) != Some(rev) {
                continue;
            }
            cache.lock().unwrap().insert(path, rev, frame);
            // SAFETY: the window rechecks its own active session.
            unsafe { PostMessageW(window as HWND, UPDATED, 0, 0) };
        }
    }
}

#[test]
fn openings_keep_a_reversal_but_never_reuse_a_replaced_file() {
    let mut frames = Frames::default();
    let image = || Frame::from_rgb(1, 1, vec![255, 0, 0]).unwrap();
    let rev = Revision::default();
    let mut changed = rev;
    changed.bytes += 1;
    for name in ["a.mp4", "b.mp4", "c.mp4"] {
        frames.insert(name.into(), rev, image());
    }
    let a = Path::new("a.mp4");
    let first = frames.get(a, rev).unwrap();
    frames.insert("d.mp4".into(), rev, image());
    assert!(frames.get(Path::new("b.mp4"), rev).is_none());
    assert!(Arc::ptr_eq(&first, &frames.get(a, rev).unwrap()));
    assert!(frames.get(a, changed).is_none());
    frames.insert(a.into(), changed, image());
    assert!(frames.get(a, rev).is_none());
    assert!(!Arc::ptr_eq(&first, &frames.get(a, changed).unwrap()));
}
