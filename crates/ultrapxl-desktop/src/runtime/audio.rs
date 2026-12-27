//! Audio-only process. No video output, player window or video polling.
use super::media::*;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};
pub mod analysis;
pub mod list;
pub use list::Track;
pub const UPDATED: u32 = WM_APP + 36;
pub const EXTENSIONS: &[&str] = &[
    "mp3", "aac", "m4a", "m4b", "wav", "wma", "flac", "alac", "aif", "aiff", "aifc", "ape", "wv",
    "ogg", "oga", "opus", "dsf", "dff", "bwf", "caf", "au", "snd", "ac3", "eac3", "dts", "amr",
    "mka", "mpc", "mp2", "tta", "tak", "spx", "weba", "m3u", "m3u8", "cue",
];
pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}
pub fn song(path: &Path) -> bool {
    supported(path)
        && !["m3u", "m3u8", "cue"]
            .iter()
            .any(|e| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(e)))
}
pub fn wake(window: usize) {
    if window == 0 {
        return;
    }
    // SAFETY: a stale wakeup carries no pointers or ownership.
    unsafe {
        PostMessageW(window as HWND, UPDATED, 0, 0);
    }
}
pub struct Deck {
    tx: mpsc::Sender<(u64, Value)>,
    rx: mpsc::Receiver<(u64, Value)>,
    current: Cell<u64>,
    queued: Cell<Option<u64>>,
    sequence: Cell<u64>,
    pending_seeks: Cell<usize>,
    child: Arc<Mutex<Option<TrackedChild>>>,
    interval: Arc<AtomicU64>,
}
impl Drop for Deck {
    fn drop(&mut self) {
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}
impl Deck {
    pub fn start(window: usize) -> io::Result<Self> {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let process = child.clone();
        let interval = Arc::new(AtomicU64::new(100));
        let delay = interval.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                if let Err(e) = run(window, &commands, &events, &process, &delay) {
                    let _ = events.send((
                        0,
                        json!({"event":"failed","missing":e.kind()==io::ErrorKind::NotFound}),
                    ));
                    wake(window);
                }
                let child = process.lock().unwrap().take();
                if let Some(mut child) = child {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            })?;
        Ok(Self {
            tx,
            rx,
            current: Cell::default(),
            queued: Cell::default(),
            sequence: Cell::default(),
            pending_seeks: Cell::default(),
            child,
            interval,
        })
    }
    pub fn cadence(&self, millis: u64) {
        self.interval.store(millis, Ordering::Relaxed)
    }
    pub fn send(&self, cmd: Value) {
        if cmd[0] == "playlist-clear" {
            self.queued.set(None);
        }
        if cmd[0] == "seek" {
            self.pending_seeks.set(self.pending_seeks.get() + 1);
        }
        let _ = self.tx.send((0, cmd));
    }
    pub fn set(&self, name: &str, value: impl Into<Value>) {
        self.send(json!(["set_property", name, value.into()]));
    }
    pub fn next(&self) -> Option<Value> {
        while let Ok((token, event)) = self.rx.try_recv() {
            // IPC replies are ordered. Ignore stale clock, pause and end
            // notifications until mpv accepts the most recent seek.
            if event["request_id"] == SEEK_REPLY {
                self.pending_seeks
                    .set(self.pending_seeks.get().saturating_sub(1));
                if event["error"] == "success" {
                    continue;
                }
            } else if self.pending_seeks.get() != 0
                && matches!(
                    event["name"].as_str(),
                    Some("time-pos" | "pause" | "eof-reached")
                )
            {
                continue;
            }
            if Some(token) == self.queued.get() && event["event"] == "start-file" {
                self.current.set(token);
                self.queued.set(None);
            }
            if token == 0 || token == self.current.get() {
                return Some(event);
            }
        }
        None
    }
    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap().as_ref().unwrap().id()
    }
    pub fn load(&self, t: &Track, append: bool) {
        let mut args = json!({});
        if t.start > 0. {
            args["start"] = json!(t.start.to_string())
        }
        if let Some(end) = t.end {
            args["end"] = json!(end.to_string())
        }
        // Invalidate already-buffered events immediately on manual selection.
        let token = self.sequence.get() + 1;
        self.sequence.set(token);
        if append {
            self.queued.set(Some(token));
        } else {
            self.current.set(token);
            self.queued.set(None);
        }
        let _ = self.tx.send((
            token,
            json!([
                "loadfile",
                t.path.to_string_lossy(),
                if append { "append" } else { "replace" },
                -1,
                args
            ]),
        ));
    }
}
const SNAPSHOT: [&str; 6] = [
    "metadata",
    "duration",
    "audio-params",
    "audio-codec-name",
    "audio-bitrate",
    "track-list",
];
// An mpv loadfile reply precedes start-file and identifies the playlist
// entry it created. Rapid replacements may never produce start-file for
// intermediate selections. Match IDs, never count transitions.
#[derive(Default)]
struct Entries {
    current: u64,
    opening: Option<u64>,
    loading: Option<(u64, u64)>,
    appended: Option<(u64, u64)>,
}
const SEEK_REPLY: u64 = 1;
const REQUEST_STRIDE: u64 = 16; // loadfile, followed by the snapshot slots
impl Entries {
    fn request(&mut self, token: u64, cmd: &Value) {
        if cmd[0] == "playlist-clear" {
            self.appended = None;
        } else if token > 0 {
            if cmd[2] == "append" {
                self.appended = Some((token, 0));
            } else {
                self.opening = Some(token);
                self.loading = Some((token, 0));
                self.appended = None;
            }
        }
    }
    fn route(&mut self, v: &mut Value) -> Option<u64> {
        let id = v["request_id"].as_u64().unwrap_or(0);
        if id == SEEK_REPLY {
            return Some(0);
        }
        if id >= REQUEST_STRIDE {
            let token = id / REQUEST_STRIDE;
            let slot = id % REQUEST_STRIDE;
            if slot == 0 {
                let entry = [&mut self.loading, &mut self.appended]
                    .into_iter()
                    .flatten()
                    .find(|e| e.0 == token)?;
                if let Some(n) = v["data"]["playlist_entry_id"].as_u64() {
                    entry.1 = n;
                    return None;
                }
                *v = json!({"event":"end-file", "reason":"error"});
            } else {
                let name = SNAPSHOT.get(slot as usize - 1)?;
                v["event"] = json!("property-change");
                v["name"] = json!(name);
            }
            // Only the matching load failure or the final snapshot reply
            // ends the short wait. A prequeued track has its own token.
            if self.opening == Some(token) && (slot == 0 || slot == SNAPSHOT.len() as u64) {
                self.opening = None;
            }
            return Some(token);
        }
        if v["event"] == "end-file" && self.opening == Some(self.current) {
            self.opening = None;
        }
        if v["event"] == "start-file" {
            let id = v["playlist_entry_id"].as_u64()?;
            self.current = [&mut self.loading, &mut self.appended]
                .into_iter()
                .find_map(|entry| entry.take_if(|e| e.1 == id))
                .map_or(0, |e| e.0);
        }
        if v["name"] == "audio-device-list" || v["name"] == "current-ao" {
            return Some(0);
        }
        (self.current != 0 && (v["event"].is_string() || v["error"] != "success"))
            .then_some(self.current)
    }
}
fn run(
    window: usize,
    commands: &mpsc::Receiver<(u64, Value)>,
    events: &mpsc::Sender<(u64, Value)>,
    process: &Arc<Mutex<Option<TrackedChild>>>,
    interval: &AtomicU64,
) -> io::Result<()> {
    if Arc::strong_count(process) == 1 {
        return Ok(());
    }
    let (mut ipc, client) = ipc::Connection::open()?;
    let mut cmd = player_command()?;
    #[cfg(test)]
    cmd.arg("--ao=null");
    let player = TrackedChild::spawn(
        cmd.stdin(Stdio::from(client))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .args([
                "--player-operation-mode=cplayer",
                "--force-window=no",
                "--input-ipc-client=fd://0",
                "--no-video",
                "--audio-display=no",
                "--no-sub",
                "--no-autoload-files",
                "--gapless-audio=yes",
                "--prefetch-playlist=yes",
                "--idle=yes",
                "--keep-open=yes",
                "--pause",
                "--mute=yes",
                "--volume-max=100",
                "--audio-pitch-correction=yes",
                "--demuxer-max-bytes=4MiB",
                "--demuxer-max-back-bytes=1MiB",
            ]),
    )?;
    *process.lock().unwrap() = Some(player);
    if Arc::strong_count(process) == 1 {
        return Ok(());
    }
    for (id, key) in [
        "time-pos",
        "duration",
        "pause",
        "eof-reached",
        "audio-params",
        "audio-codec-name",
        "audio-bitrate",
        "metadata",
        "audio-device-list",
        "track-list",
        "current-ao",
        "audio-device",
    ]
    .iter()
    .enumerate()
    {
        send(&mut ipc, json!(["observe_property", id, key]))?;
    }
    let mut gain = GainUpdates::default();
    let mut entries = Entries::default();
    let mut pending = Vec::new();
    let mut buf = [0u8; 16384];
    let mut paused = false;
    let mut active = Instant::now();
    loop {
        // During a manual load, wait on the player through the metadata
        // snapshot. Keep the existing polling cadence for ordinary playback.
        let interacting = active.elapsed() < Duration::from_millis(240);
        if !interacting {
            entries.opening = None;
        }
        let delay = if entries.opening.is_some() {
            0
        } else if interacting {
            interval.load(Ordering::Relaxed).min(20)
        } else if paused {
            250
        } else {
            interval.load(Ordering::Relaxed)
        };
        match commands.recv_timeout(Duration::from_millis(delay)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(first) => {
                active = Instant::now();
                for (token, cmd) in std::iter::once(first).chain(commands.try_iter().take(32)) {
                    entries.request(token, &cmd);
                    let request_id = if cmd[0] == "seek" {
                        SEEK_REPLY
                    } else {
                        token * REQUEST_STRIDE
                    };
                    gain.send(&mut ipc, cmd, request_id)?;
                }
            }
            _ => {}
        }
        let mut wait = entries.opening.is_some();
        while let Some(n) = ipc.receive(&mut buf, wait)? {
            if pending.len() + n > 2 << 20 {
                return Err(io::Error::other("oversized player response"));
            }
            pending.extend_from_slice(&buf[..n]);
            wait = false;
        }
        let mut used = 0;
        let mut changed = false;
        for line in pending.split_inclusive(|&b| b == b'\n') {
            if !line.ends_with(b"\n") {
                break;
            }
            used += line.len();
            let mut v: Value = serde_json::from_slice(line)?;
            if gain.handled(&v, &mut ipc)? {
                continue;
            }
            if v["name"] == "pause" {
                paused = v["data"] == true
            }
            let Some(token) = entries.route(&mut v) else {
                continue;
            };
            if v["event"] == "file-loaded" {
                for (i, name) in SNAPSHOT.iter().enumerate() {
                    writeln!(
                        ipc,
                        "{}",
                        json!({"command":["get_property",name],"request_id":token * REQUEST_STRIDE + 1 + i as u64})
                    )?;
                }
            }
            if events.send((token, v)).is_err() {
                return Ok(());
            }
            changed = true;
        }
        pending.drain(..used);
        if changed {
            wake(window)
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn entry_ids_follow_load_replies_even_when_mpv_skips_intermediate_starts() {
    let mut entries = Entries::default();
    let replace = json!(["loadfile", "a.mp3", "replace"]);
    let append = json!(["loadfile", "b.flac", "append"]);
    let reply =
        |token, id| json!({"request_id":token * REQUEST_STRIDE, "data":{"playlist_entry_id":id}});
    let start = |id| json!({"event":"start-file", "playlist_entry_id":id});
    entries.request(1, &replace);
    entries.request(2, &replace);
    entries.route(&mut reply(1u64, 12));
    entries.route(&mut reply(2u64, 13));
    assert_eq!(entries.route(&mut start(12)), None);
    assert_eq!(entries.route(&mut start(13)), Some(2));
    entries.request(3, &append);
    entries.route(&mut reply(3u64, 15));
    entries.request(0, &json!(["playlist-clear"]));
    entries.request(4, &append);
    entries.route(&mut reply(4u64, 16));
    assert_eq!(entries.route(&mut start(16)), Some(4));
    let mut stale = json!({"request_id":2 * REQUEST_STRIDE + 1, "data":{}});
    assert_eq!(entries.route(&mut stale), Some(2));
    assert_eq!(stale["name"], "metadata");
    assert_eq!(entries.route(&mut json!({"event":"file-loaded"})), Some(4));
}
