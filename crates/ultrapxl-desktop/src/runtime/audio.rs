//! Audio-only process. No video output, player window or video polling.
use super::media::*;
use serde_json::{Value, json};
use std::{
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
    tx: mpsc::Sender<Value>,
    rx: mpsc::Receiver<Value>,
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
                    let _ = events.send(
                        json!({"event":"failed","missing":e.kind()==io::ErrorKind::NotFound}),
                    );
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
            child,
            interval,
        })
    }
    pub fn cadence(&self, millis: u64) {
        self.interval.store(millis, Ordering::Relaxed)
    }
    pub fn send(&self, cmd: Value) {
        let _ = self.tx.send(cmd);
    }
    pub fn set(&self, name: &str, value: impl Into<Value>) {
        self.send(json!(["set_property", name, value.into()]));
    }
    pub fn next(&self) -> Option<Value> {
        self.rx.try_recv().ok()
    }
    pub fn load(&self, t: &Track, append: bool) {
        let mut args = json!({});
        if t.start > 0. {
            args["start"] = json!(t.start.to_string())
        }
        if let Some(end) = t.end {
            args["end"] = json!(end.to_string())
        }
        self.send(json!([
            "loadfile",
            t.path.to_string_lossy(),
            if append { "append" } else { "replace" },
            -1,
            args
        ]));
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
fn run(
    window: usize,
    commands: &mpsc::Receiver<Value>,
    events: &mpsc::Sender<Value>,
    process: &Arc<Mutex<Option<TrackedChild>>>,
    interval: &AtomicU64,
) -> io::Result<()> {
    if Arc::strong_count(process) == 1 {
        return Ok(());
    }
    let (mut ipc, client) = pipe()?;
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
                "--volume-max=200",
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
    let mut pending = Vec::new();
    let mut paused = false;
    let mut active = Instant::now();
    loop {
        // Commands wake immediately. Poll frequently only during interaction
        // or an active fade. Drain slowly while paused or minimized.
        let delay = if active.elapsed() < Duration::from_millis(400) {
            32
        } else if paused {
            250
        } else {
            interval.load(Ordering::Relaxed)
        };
        match commands.recv_timeout(Duration::from_millis(delay)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(first) => {
                active = Instant::now();
                for cmd in std::iter::once(first).chain(commands.try_iter().take(32)) {
                    send(&mut ipc, cmd)?;
                }
            }
            _ => {}
        }
        let n = available(&ipc)?;
        if n == 0 {
            continue;
        }
        let len = pending.len();
        if len + n > 2 << 20 {
            return Err(io::Error::other("oversized player response"));
        }
        pending.resize(len + n, 0);
        ipc.read_exact(&mut pending[len..])?;
        let mut used = 0;
        let mut changed = false;
        for line in pending.split_inclusive(|&b| b == b'\n') {
            if !line.ends_with(b"\n") {
                break;
            }
            used += line.len();
            let mut v: Value = serde_json::from_slice(line)?;
            if v["event"] == "file-loaded" {
                for (i, name) in SNAPSHOT.iter().enumerate() {
                    writeln!(
                        ipc,
                        "{}",
                        json!({"command":["get_property",name],"request_id":100+i})
                    )?;
                }
            }
            if let Some(id) = v["request_id"].as_u64().and_then(|n| n.checked_sub(100))
                && let Some(name) = SNAPSHOT.get(id as usize)
            {
                v["event"] = json!("property-change");
                v["name"] = json!(name);
            }
            if v["name"] == "pause" {
                paused = v["data"] == true
            }
            if v["event"].is_string() || v["error"] != "success" {
                if events.send(v).is_err() {
                    return Ok(());
                }
                changed = true;
            }
        }
        pending.drain(..used);
        if changed {
            wake(window)
        }
    }
}

#[cfg(test)]
mod tests;
