//! Shared process accounting, private IPC and launch policy for local media.
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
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
pub(super) struct TrackedChild(Child);
impl TrackedChild {
    pub(super) fn spawn(command: &mut Command) -> io::Result<Self> {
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
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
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

pub(super) fn send(pipe: &mut File, cmd: Value) -> io::Result<()> {
    let id = match cmd[0].as_str() {
        Some("screenshot-to-file") => 543,
        Some("loadfile") => 2,
        _ => 0,
    };
    writeln!(pipe, "{}", json!({"command":cmd,"request_id":id}))
}

pub(super) fn player_command() -> io::Result<Command> {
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
