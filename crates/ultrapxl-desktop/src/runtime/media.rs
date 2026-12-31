//! Shared process accounting, private IPC and launch policy for local media.
pub(super) mod ipc;
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    sync::Mutex,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
        PIPE_ACCESS_INBOUND,
    },
    System::{
        Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PeekNamedPipe},
        Threading::CREATE_NO_WINDOW,
    },
};

// Duplicate the handle, not the PID lookup. The UI can sample without
// locking the playback session or competing with pipe I/O and child waits.
static PLAYERS: Mutex<Vec<(u32, OwnedHandle)>> = Mutex::new(Vec::new());

static CLOSING: Mutex<bool> = Mutex::new(false);

pub(crate) fn shutdown_players() {
    *CLOSING.lock().unwrap() = true;
    for (_, handle) in PLAYERS.lock().unwrap().iter() {
        // SAFETY: each handle is a duplicate of one of our own children.
        // Holding PLAYERS keeps it valid even as the worker exits.
        unsafe {
            windows_sys::Win32::System::Threading::TerminateProcess(handle.as_raw_handle(), 0);
        }
    }
}
pub(crate) struct TrackedChild(Child);
impl TrackedChild {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        // Hold the launch guard until the child is registered. Shutdown runs
        // after the message loop, so normal UI work never waits on launch.
        let closing = CLOSING.lock().unwrap();
        if *closing {
            return Err(io::Error::other("Closing viewer"));
        }
        let mut child = command.spawn()?;
        let handle = child.as_handle().try_clone_to_owned().inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        PLAYERS.lock().unwrap().push((child.id(), handle));
        Ok(Self(child))
    }
}
impl std::ops::Deref for TrackedChild {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}
impl std::ops::DerefMut for TrackedChild {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}
impl Drop for TrackedChild {
    fn drop(&mut self) {
        PLAYERS.lock().unwrap().retain(|(id, _)| *id != self.0.id());
    }
}

pub(super) fn include_players(
    total: &mut windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2,
) {
    for (_, handle) in PLAYERS.lock().unwrap().iter() {
        if let Some(c) = super::process_memory(handle.as_raw_handle()) {
            total.WorkingSetSize += c.WorkingSetSize;
            if total.PrivateWorkingSetSize != 0 && c.PrivateWorkingSetSize != 0 {
                total.PrivateWorkingSetSize += c.PrivateWorkingSetSize;
            } else {
                total.PrivateWorkingSetSize = 0;
            }
        }
    }
}

// Pass the already-connected client as stdin. There is no listening
// command server. mpv needs overlapped I/O on its end of the pipe.
pub(super) fn pipe() -> io::Result<(File, File)> {
    connected_pipe(0)
}

fn connected_pipe(server_flags: u32) -> io::Result<(File, File)> {
    let name = format!(
        r"\\.\pipe\UltraPXL-{}-{}",
        std::process::id(),
        windows::core::GUID::new()
            .map_err(io::Error::other)?
            .to_u128()
    );
    let wide = crate::shell::wide(&name);
    // SAFETY: terminated name, one local instance, unique ownership on success.
    let server = unsafe {
        let h = CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | server_flags,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            std::ptr::null(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_handle(h)
    };
    let client = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .open(name)?;
    Ok((server, client))
}

// A live volume command can race mpv rebuilding the equalizer or changing
// formats. Keep the fast path during drags. Only if the latest update failed,
// replace the named filter once, preserving the other filters and their order.
#[derive(Default)]
pub(super) struct GainUpdates {
    pending: usize,
    latest: Option<String>,
}
const GAIN_REPLY: u64 = 4;

pub(crate) fn boost_filter(gain: &str) -> String {
    format!("@boost:lavfi=[volume={gain},alimiter=limit=0.98:level=0:latency=1]")
}

impl GainUpdates {
    pub fn send(&mut self, pipe: &mut impl Write, cmd: Value, mut id: u64) -> io::Result<()> {
        match cmd[0].as_str() {
            Some("af-command") if cmd[1] == "boost" => {
                id = GAIN_REPLY;
                self.pending += 1;
                self.latest = cmd[3].as_str().map(str::to_owned);
            }
            Some("af") => self.latest = None,
            Some("set_property") if cmd[1] == "af" => self.latest = None,
            Some("loadfile") if cmd[2] != "append" => self.latest = None,
            _ => {}
        }
        writeln!(pipe, "{}", json!({"command":cmd,"request_id":id}))
    }

    // Synchronous IPC replies arrive in command order. A superseded error
    // must never re-enable gain after the user has returned to 100%.
    pub fn handled(&mut self, reply: &Value, pipe: &mut impl Write) -> io::Result<bool> {
        if reply["request_id"] != GAIN_REPLY {
            return Ok(false);
        }
        self.pending = self.pending.saturating_sub(1);
        if self.pending == 0
            && let Some(gain) = self.latest.take()
            && reply["error"] != "success"
        {
            send(pipe, json!(["af", "add", boost_filter(&gain)]))?;
        }
        Ok(true)
    }
}

pub(super) fn send(pipe: &mut impl Write, cmd: Value) -> io::Result<()> {
    writeln!(pipe, "{}", json!({"command":cmd,"request_id":0}))
}

/// A short-lived mpv preview uses the same private pipe as normal playback.
/// Only one small subscription is written, before the child is launched.
pub(crate) struct PreviewClock {
    pipe: File,
    pending: Vec<u8>,
}

impl PreviewClock {
    pub(crate) fn attach(command: &mut Command) -> io::Result<Self> {
        let (mut server, client) = pipe()?;
        send(&mut server, json!(["observe_property", 1, "time-pos"]))?;
        command.arg("--input-ipc-client=fd://0").stdin(client);
        Ok(Self {
            pipe: server,
            pending: Vec::new(),
        })
    }

    /// Only consume bytes already queued for this reader. The editor must
    /// never wait for mpv to decode a frame or finish a partial JSON line.
    pub(crate) fn poll(&mut self) -> Option<f64> {
        let n = available(&self.pipe).ok()?.min(65536);
        if n == 0 {
            return None;
        }
        let start = self.pending.len();
        self.pending.resize(start + n, 0);
        if self.pipe.read_exact(&mut self.pending[start..]).is_err() {
            self.pending.clear();
            return None;
        }
        let mut latest = None;
        let mut consumed = 0;
        for line in self.pending.split_inclusive(|&b| b == b'\n') {
            if !line.ends_with(b"\n") {
                break;
            }
            consumed += line.len();
            if let Ok(v) = serde_json::from_slice::<Value>(line)
                && v["event"] == "property-change"
                && v["name"] == "time-pos"
                && let Some(t) = v["data"].as_f64()
                && t.is_finite()
                && t >= 0.
            {
                latest = Some(t);
            }
        }
        self.pending.drain(..consumed);
        if self.pending.len() > 65536 {
            self.pending.clear();
        }
        latest
    }
}

pub(crate) fn player_command() -> io::Result<Command> {
    let mut command = Command::new(
        std::env::current_exe()?
            .with_file_name("video")
            .join("mpv.exe"),
    );
    command.creation_flags(CREATE_NO_WINDOW).args([
        "--no-config",
        "--no-load-scripts",
        "--no-ytdl",
        "--no-osc",
        "--no-terminal",
        "--no-media-controls",
        "--no-input-default-bindings",
        "--no-input-vo-keyboard",
        "--drag-and-drop=no",
        "--access-references=no",
        "--directory-mode=ignore",
        "--cover-art-auto=no",
    ]);
    Ok(command)
}

pub(super) fn available(pipe: &impl AsRawHandle) -> io::Result<usize> {
    let mut bytes = 0;
    // SAFETY: the worker is the sole reader and borrows a live pipe.
    if unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut bytes,
            std::ptr::null_mut(),
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(bytes as usize)
    }
}

pub(super) fn output_pipe(capacity: u32, suffix: &str) -> io::Result<(String, File)> {
    let name = format!(
        r"\\.\pipe\UltraPXL-{:032x}.{suffix}",
        windows::core::GUID::new()
            .map_err(io::Error::other)?
            .to_u128()
    );
    // SAFETY: this one-shot, local-only pipe transfers to File on success.
    let pipe = unsafe {
        let h = CreateNamedPipeW(
            crate::shell::wide(&name).as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            capacity,
            0,
            std::ptr::null(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_handle(h)
    };
    Ok((name, pipe))
}

#[test]
fn only_the_latest_rejected_gain_replaces_the_labeled_filter() {
    let mut updates = GainUpdates::default();
    let mut pipe = Vec::new();
    let adjust = |gain: &str| json!(["af-command", "boost", "volume", gain, "volume"]);
    let failed = json!({"request_id":GAIN_REPLY,"error":"error running command"});
    updates.send(&mut pipe, adjust("1.3"), 0).unwrap();
    updates.send(&mut pipe, adjust("1.8"), 0).unwrap();
    pipe.clear();
    assert!(updates.handled(&failed, &mut pipe).unwrap());
    assert!(pipe.is_empty());
    assert!(updates.handled(&failed, &mut pipe).unwrap());
    let retry: Value = serde_json::from_slice(&pipe).unwrap();
    assert_eq!(retry["command"], json!(["af", "add", boost_filter("1.8")]));
    assert_eq!(retry["request_id"], 0);
    assert!(
        !updates
            .handled(&json!({"request_id":0,"error":"failed"}), &mut pipe)
            .unwrap()
    );
    for reset in [
        json!(["af", "remove", "@boost"]),
        json!(["set_property", "af", ""]),
        json!(["loadfile", "next", "replace"]),
    ] {
        updates.send(&mut pipe, adjust("2"), 0).unwrap();
        updates.send(&mut pipe, reset, 0).unwrap();
        pipe.clear();
        assert!(updates.handled(&failed, &mut pipe).unwrap());
        assert!(pipe.is_empty());
    }
    updates.send(&mut pipe, adjust("1.5"), 0).unwrap();
    pipe.clear();
    assert!(
        updates
            .handled(
                &json!({"request_id":GAIN_REPLY,"error":"success"}),
                &mut pipe
            )
            .unwrap()
    );
    assert!(pipe.is_empty());
}
