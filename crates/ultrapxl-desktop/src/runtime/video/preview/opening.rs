//! Keep just the opening pictures around the current movie. The playback
//! worker supplies the file revision before the UI can use a prediction.
use super::{Cancellation, Frame, OpeningColor, Player, budget, local_revision};
use crate::runtime::{Revision, video::UPDATED};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use windows_sys::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::w,
};

const SIDE: usize = 960;
const MAPPED_SIDE: usize = 640;

// Bound the extra software decode by source pixels. Size the embedded
// output from display dimensions, including rotation and pixel aspect.
pub(super) fn mapped_size(params: &serde_json::Value) -> Option<(u32, u32)> {
    let dim = |key: &str| params[key].as_u64().filter(|d| (1..=4096).contains(d));
    if dim("w")? * dim("h")? > 1920 * 1080 {
        return None;
    }
    let (w, h) = (dim("dw")?, dim("dh")?);
    let scale = w.max(h).max(MAPPED_SIDE as u64);
    let fit = |d| ((d * MAPPED_SIDE as u64 + scale / 2) / scale) as u32;
    let (w, h) = (fit(w), fit(h));
    if w.min(h) < 32 {
        return None;
    }
    match params["rotate"].as_i64()? {
        0 | 180 => Some((w, h)),
        90 | 270 => Some((h, w)),
        _ => None,
    }
}

struct Surface(HWND);
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the player is gone and the worker owns this window.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
pub(super) fn pump() {
    // SAFETY: only this dedicated worker's hidden window receives messages.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
    }
}
fn mapped_frame(path: &Path, (w, h): (u32, u32), token: &Cancellation) -> Option<Frame> {
    if !token.current() || !Openings::can_map() {
        return None;
    }
    // SAFETY: hidden, disabled host, never shown or given input. The worker
    // pumps embedding messages and drops the child before destroying it.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            w as i32,
            h as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    let surface = Surface(hwnd);
    let mut decoder = Player::spawn(MAPPED_SIDE, Some(surface.0 as usize))?;
    let (frame, _) = decoder.extract(path, Some(0.), token)?;
    ((frame.width, frame.height) == (w, h)).then_some(frame)
}

type Job = (Vec<PathBuf>, bool, Cancellation);

#[derive(Default)]
struct Frames(Vec<Opening>);

struct Opening {
    path: PathBuf,
    rev: Revision,
    frame: Arc<Frame>,
    hdr: bool,
}

impl Frames {
    fn insert(&mut self, path: PathBuf, rev: Revision, frame: Frame, hdr: bool) {
        self.0.retain(|entry| entry.path != path);
        if self.0.len() == 3 {
            self.0.remove(0);
        }
        self.0.push(Opening {
            path,
            rev,
            frame: Arc::new(frame),
            hdr,
        });
    }

    fn get(&mut self, path: &Path, rev: Revision) -> Option<Arc<Frame>> {
        let index = self
            .0
            .iter()
            .position(|entry| entry.path == path && entry.rev == rev)?;
        let entry = self.0.remove(index);
        let frame = entry.frame.clone();
        self.0.push(entry);
        Some(frame)
    }
}

pub(crate) struct Openings {
    jobs: mpsc::Sender<Job>,
    frames: Arc<Mutex<Frames>>,
    cancel: Cancellation,
    allow_hdr: bool,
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
    // Leave room for the foreground player. This extra software renderer
    // has a much larger transient working set than the cached picture.
    pub(in crate::runtime::video) fn can_map() -> bool {
        budget().bytes >= 128 << 20
            && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 8)
    }
    pub fn start(window: usize, allow_hdr: bool) -> Option<Self> {
        if window == 0 {
            return None;
        }
        let (jobs, requests) = mpsc::channel();
        let frames = Arc::new(Mutex::new(Frames::default()));
        let cache = frames.clone();
        std::thread::Builder::new()
            .name("video-openings".into())
            .spawn(move || run(window, requests, cache, allow_hdr))
            .ok()?;
        Some(Self {
            jobs,
            frames,
            cancel: Cancellation::default(),
            allow_hdr,
        })
    }

    pub fn prepare(&mut self, paths: Vec<PathBuf>, map_hdr: bool) {
        self.cancel.cancel();
        self.cancel = Cancellation::default();
        let _ = self.jobs.send((paths, map_hdr, self.cancel.clone()));
    }

    pub fn hdr_revision(&self, path: &Path) -> Option<Revision> {
        if !self.allow_hdr {
            return None;
        }
        self.frames
            .lock()
            .unwrap()
            .0
            .iter()
            .find(|entry| entry.path == path && entry.hdr)
            .map(|entry| entry.rev)
    }

    pub fn visible(&self, path: &Path, rev: Revision, sdr: bool) -> Option<Arc<Frame>> {
        let mut frames = self.frames.lock().unwrap();
        if !self.allow_hdr && !sdr && frames.0.iter().any(|e| e.path == path && e.hdr) {
            return None;
        }
        frames.get(path, rev)
    }
}

fn run(window: usize, requests: mpsc::Receiver<Job>, cache: Arc<Mutex<Frames>>, allow_hdr: bool) {
    let mut player = None;
    // Remember only deliberate color exclusions, never decode errors. Moving
    // back and forth should not start a new decoder for the same unusable frame.
    let mut withheld = std::collections::VecDeque::new();
    loop {
        let (paths, map_hdr, token) = match requests.recv_timeout(Duration::from_millis(600)) {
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
            if withheld.iter().any(|(p, r)| p == &path && *r == rev)
                || cache.lock().unwrap().get(&path, rev).is_some()
            {
                continue;
            }
            let Some(mut decoder) = player.take().or_else(|| Player::start(SIDE)) else {
                break;
            };
            // Even an identical path can now refer to a different file.
            decoder.path.clear();
            decoder.opening_allows_hdr = Some(allow_hdr);
            let (frame, hdr) = match decoder.extract(&path, Some(0.), &token) {
                Some((frame, _)) => {
                    let hdr = decoder.opening_color == OpeningColor::Hdr;
                    player = Some(decoder);
                    (frame, hdr)
                }
                None if decoder.opening_color == OpeningColor::Withhold => {
                    let size = decoder.mapped_size;
                    drop(decoder);
                    let Some(size) = size else {
                        if token.current() && local_revision(&path) == Some(rev) {
                            if withheld.len() == 3 {
                                withheld.pop_front();
                            }
                            withheld.push_back((path, rev));
                        }
                        continue;
                    };
                    if !map_hdr {
                        continue;
                    }
                    let Some(frame) = mapped_frame(&path, size, &token) else {
                        continue;
                    };
                    (frame, true)
                }
                None => continue,
            };
            if !token.current() || local_revision(&path) != Some(rev) {
                continue;
            }
            cache.lock().unwrap().insert(path, rev, frame, hdr);
            // SAFETY: the window rechecks its own active session.
            unsafe { PostMessageW(window as HWND, UPDATED, 0, 0) };
        }
    }
}

#[test]
fn mapped_previews_follow_display_dimensions_and_bound_work() {
    let mut params = serde_json::json!({"w":1920,"h":1080,"dw":1920,"dh":1080,"rotate":0});
    assert_eq!(mapped_size(&params), Some((640, 360)));
    params["rotate"] = 270.into();
    assert_eq!(mapped_size(&params), Some((360, 640)));
    params["rotate"] = 45.into();
    assert_eq!(mapped_size(&params), None);
    params["rotate"] = 0.into();
    params["w"] = 3840.into();
    assert_eq!(mapped_size(&params), None);
    assert_eq!(mapped_size(&serde_json::json!({})), None);
}

#[test]
fn openings_keep_a_reversal_but_never_reuse_a_replaced_file() {
    let mut frames = Frames::default();
    let image = || Frame::from_rgb(1, 1, vec![255, 0, 0]).unwrap();
    let rev = Revision::default();
    let mut changed = rev;
    changed.bytes += 1;
    for name in ["a.mp4", "b.mp4", "c.mp4"] {
        frames.insert(name.into(), rev, image(), true);
    }
    let a = Path::new("a.mp4");
    let first = frames.get(a, rev).unwrap();
    frames.insert("d.mp4".into(), rev, image(), false);
    assert!(frames.get(Path::new("b.mp4"), rev).is_none());
    assert!(Arc::ptr_eq(&first, &frames.get(a, rev).unwrap()));
    assert!(frames.get(a, changed).is_none());
    frames.insert(a.into(), changed, image(), false);
    assert!(frames.get(a, rev).is_none());
    assert!(!Arc::ptr_eq(&first, &frames.get(a, changed).unwrap()));
}
