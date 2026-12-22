//! One private duplex pipe and one disposable mpv process per selected movie.
//! Only the child touches the stream, audio endpoint and video swap chain.
use super::{Revision, revision};
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PeekNamedPipe},
        Threading::CREATE_NO_WINDOW,
    },
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const UPDATED: u32 = WM_APP + 21;
pub const EXTENSIONS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "wmv", "asf", "mpeg", "mpg", "mpe", "ts", "mts",
    "m2ts", "m2v", "vob", "ogv", "ogm", "flv", "f4v", "3gp", "3g2", "divx", "mxf", "rm", "rmvb",
    "dv", "mjpeg", "mjpg", "y4m", "ivf", "h264", "h265", "hevc", "av1", "wtv", "dvr-ms",
];
pub fn subtitle(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|e| {
        ["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}
pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|x| ext.eq_ignore_ascii_case(x)))
}

const FAILED: &str = "Playback failed. Check the file and video runtime.";
const MISSING: &str = "Install video\\mpv.exe beside UltraPXL.";
pub enum Event {
    Opened(Revision),
    Message(Value),
    Error(&'static str),
}
pub struct Session {
    tx: mpsc::Sender<Value>,
    rx: mpsc::Receiver<Event>,
    child: Arc<Mutex<Option<Child>>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        // No wait on the message thread. A late launch always starts paused
        // and the worker also terminates it if its receiver has gone away.
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}
impl Session {
    pub fn start(window: usize, surface: usize, path: PathBuf) -> io::Result<Self> {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let process = child.clone();
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                let notify = |e| {
                    if events.send(e).is_ok() {
                        // SAFETY: no pointers or object ownership in the wakeup.
                        unsafe {
                            PostMessageW(window as HWND, UPDATED, 0, 0);
                        }
                    }
                };
                if let Err(msg) = run(&path, surface, &commands, &process, &notify) {
                    notify(Event::Error(msg));
                }
                let child = process.lock().unwrap().take();
                if let Some(mut child) = child {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            })?;
        Ok(Self { tx, rx, child })
    }
    pub fn send(&self, command: Value) {
        let _ = self.tx.send(command);
    }
    pub fn next(&self) -> Option<Event> {
        self.rx.try_recv().ok()
    }
}

// Pass the already-connected client as stdin. There is no listening
// command server. mpv needs overlapped I/O on its end of the pipe.
fn pipe() -> io::Result<(File, File)> {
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

fn send(pipe: &mut File, cmd: Value) -> io::Result<()> {
    writeln!(pipe, "{}", json!({"command":cmd}))
}

fn player_command() -> io::Result<Command> {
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

fn available(pipe: &impl AsRawHandle) -> io::Result<usize> {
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

fn run(
    path: &Path,
    surface: usize,
    commands: &mpsc::Receiver<Value>,
    child: &Arc<Mutex<Option<Child>>>,
    notify: &impl Fn(Event),
) -> Result<(), &'static str> {
    let rev = revision(path).ok_or("File unavailable.")?;
    notify(Event::Opened(rev));
    if Arc::strong_count(child) == 1 {
        return Ok(());
    }
    let (mut server, client) = pipe().map_err(|_| FAILED)?;
    let player = player_command()
        .map_err(|_| MISSING)?
        .stdin(Stdio::from(client))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "--sub-auto=exact",
            "--input-ipc-client=fd://0",
            "--pause",
            "--mute=yes",
            "--osd-font-size=26",
            "--keep-open=yes",
            "--hwdec=auto-safe",
            "--osd-level=1",
            "--demuxer-max-bytes=32MiB",
            "--demuxer-max-back-bytes=8MiB",
        ])
        .arg(format!("--wid={surface}"))
        .arg("--")
        .arg(path)
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                MISSING
            } else {
                FAILED
            }
        })?;
    *child.lock().unwrap() = Some(player);
    #[cfg(test)]
    for (i, k) in ["avsync", "current-ao"].into_iter().enumerate() {
        send(&mut server, json!(["observe_property", 99 + i, k])).map_err(|_| FAILED)?;
    }
    for (id, name) in [
        "time-pos",
        "duration",
        "pause",
        "eof-reached",
        "track-list",
        "video-format",
        "audio-codec-name",
        "dwidth",
        "dheight",
        "container-fps",
        "hwdec-current",
        "audio-params",
    ]
    .into_iter()
    .enumerate()
    {
        send(&mut server, json!(["observe_property", id, name])).map_err(|_| FAILED)?;
    }
    let start = Instant::now();
    let mut loaded = false;
    let mut paused = false;
    let mut pending = Vec::new();
    let mut buf = [0u8; 16384];
    let mut interaction = start;
    let mut seeking = false;
    loop {
        // While paused a seek completion can unlock the next drag preview.
        // Return to idle polling if a damaged stream never restarts.
        let delay = if seeking && interaction.elapsed() < Duration::from_secs(1) {
            8
        } else if !loaded {
            12
        } else if interaction.elapsed() < Duration::from_millis(180) {
            20
        } else if paused {
            300
        } else {
            80
        };
        match commands.recv_timeout(Duration::from_millis(delay)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(command) => {
                interaction = Instant::now();
                for cmd in std::iter::once(command).chain(commands.try_iter().take(32)) {
                    seeking |= cmd[0] == "seek";
                    send(&mut server, cmd).map_err(|_| FAILED)?;
                }
            }
            _ => {}
        }
        let mut time = None;
        loop {
            if available(&server).map_err(|_| FAILED)? == 0 {
                break;
            }
            let n = server.read(&mut buf).map_err(|_| FAILED)?;
            if n == 0 {
                return Err(FAILED);
            }
            pending.extend_from_slice(&buf[..n]);
            if pending.len() > 2 << 20 {
                return Err(FAILED);
            }
            let mut used = 0;
            for line in pending.split_inclusive(|b| *b == b'\n') {
                if !line.ends_with(b"\n") {
                    break;
                }
                used += line.len();
                let Ok(v) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                match v["event"].as_str() {
                    // A track change can invalidate audio-params without a
                    // second property notification once the decoder settles.
                    Some("audio-reconfig") => {
                        writeln!(
                            server,
                            "{}",
                            json!({"command":["get_property","audio-params"],"request_id":1})
                        )
                        .map_err(|_| FAILED)?;
                        continue;
                    }
                    None if v["request_id"] == 1 && v["error"] == "success" => {
                        notify(Event::Message(
                            json!({"event":"property-change","name":"audio-params","data":v["data"]}),
                        ));
                        continue;
                    }
                    Some("playback-restart") => {
                        loaded = true;
                        seeking = false;
                    }
                    Some("end-file") => return Err("No playable video. Check the format or file."),
                    Some("property-change") if v["name"] == "time-pos" => {
                        time = Some(v);
                        continue;
                    }
                    Some("property-change") if v["name"] == "pause" => paused = v["data"] == true,
                    Some("property-change") => {}
                    _ => continue,
                }
                notify(Event::Message(v));
            }
            pending.drain(..used);
        }
        if let Some(v) = time {
            notify(Event::Message(v));
        }
        if !loaded && start.elapsed() > Duration::from_secs(20) {
            return Err("Video took too long to open.");
        }
    }
}

// Reuse Windows previews where available. Only the serial details worker
// may request a one-frame decode, and only for an eligible visible tile.
pub(super) fn thumbnail(
    path: &Path,
    cancel: &ultrapxl_image::Cancellation,
) -> Option<ultrapxl_image::Image> {
    shell_thumbnail(path).or_else(|| {
        if super::budget().bytes == 0 {
            return None;
        }
        decode_thumbnail(path, cancel)
    })
}

fn decode_thumbnail(
    path: &Path,
    cancel: &ultrapxl_image::Cancellation,
) -> Option<ultrapxl_image::Image> {
    if !cancel.current() {
        return None;
    }
    // mpv can apply display rotation after scaling. Request a self-describing
    // frame so a quarter turn cannot change the row pitch behind our back.
    const SIDE: u32 = 128;
    let filter = format!(
        "--vf=lavfi=[scale={SIDE}:{SIDE}:force_original_aspect_ratio=decrease:reset_sar=1,format=bgra]"
    );
    let mut child = player_command()
        .ok()?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args([
            "--no-audio",
            "--no-sub",
            "--no-autoload-files",
            "--frames=1",
            "--start=15%",
            "--vd-lavc-threads=2",
            "--demuxer-max-bytes=4MiB",
            "--demuxer-max-back-bytes=0",
            &filter,
            "--o=pipe:1",
            "--of=image2pipe",
            "--ovc=bmp",
            "--",
        ])
        .arg(path)
        .spawn()
        .ok()?;
    // Drain stdout while decoding: a frame is larger than the pipe buffer.
    // Never wait indefinitely on malformed media or write beside the original.
    let deadline = Instant::now() + Duration::from_secs(3);
    let image = ultrapxl_image::Image::read_video_preview(SIDE, |mut remaining| {
        let pipe = child.stdout.as_mut()?;
        while !remaining.is_empty() {
            if !cancel.current() || Instant::now() >= deadline {
                return None;
            }
            let count = available(pipe).ok()?.min(remaining.len());
            if count == 0 {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let (ready, rest) = remaining.split_at_mut(count);
            pipe.read_exact(ready).ok()?;
            remaining = rest;
        }
        Some(())
    });
    let _ = child.kill();
    let _ = child.wait();
    image
}

fn shell_thumbnail(path: &Path) -> Option<ultrapxl_image::Image> {
    use windows::{
        Win32::{
            Foundation::SIZE,
            System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::{
                IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY,
            },
        },
        core::PCWSTR,
    };
    use windows_sys::Win32::Graphics::Gdi::*;
    let name = crate::shell::wide(path);
    // SAFETY: release COM interfaces before uninitialization and always
    // delete the returned bitmap. Request a bounded top-down BGRA copy.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let bmp = (|| {
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
            item.GetImage(SIZE { cx: 128, cy: 96 }, SIIGBF_THUMBNAILONLY)
                .ok()
        })();
        if init {
            CoUninitialize();
        }
        let bmp = bmp?.0;
        let img = (|| {
            let mut info = BITMAP::default();
            if GetObjectW(
                bmp,
                size_of::<BITMAP>() as i32,
                (&mut info as *mut BITMAP).cast(),
            ) == 0
            {
                return None;
            }
            let (w, h) = (info.bmWidth, info.bmHeight);
            if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
                return None;
            }
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(std::ptr::null_mut());
            let lines = GetDIBits(
                dc,
                bmp,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(std::ptr::null_mut(), dc);
            for p in pixels.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
            (lines == h).then_some(ultrapxl_image::Image {
                width: w as u32,
                height: h as u32,
                pixels,
            })
        })();
        DeleteObject(bmp);
        img
    }
}
#[cfg(test)]
mod tests;
