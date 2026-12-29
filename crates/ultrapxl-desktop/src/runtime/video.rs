//! One private duplex pipe and one mpv process per consecutive run of movies.
//! Only the child touches the stream, audio endpoint and video swap chain.
use super::{Revision, media::*, revision};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const UPDATED: u32 = WM_APP + 21;

// Removing Dolby Vision restores the base layer's original transfer and
// primaries. Retag in a second filter, after that restoration. This private
// player has no user filters, so we can replace the pair atomically.
pub(crate) const HDR_OFF: &str =
    "format=dolbyvision=no:hdr10plus=no,format=gamma=bt.1886:primaries=bt.709";

// Profile 5 has no standalone YCbCr base layer. Its Dolby Vision reshaping
// and color matrix are required even when display tone mapping is off.
pub(crate) const PROFILE_5_OFF: &str = "format=gamma=bt.1886:primaries=bt.709";
pub(crate) fn dolby_profile(track: &Value) -> Option<u64> {
    track["dolby-vision-profile"].as_u64().filter(|&p| p > 0)
}

// The decoder reports the original transfer even when a display filter
// changes the output tags. Use the same test for playback and opening frames.
pub(crate) const TRANSFER: &str = "video-params/gamma";
pub(crate) fn hdr_format(transfer: &Value) -> Option<&'static str> {
    match transfer.as_str()? {
        "pq" => Some("PQ"),
        "hlg" => Some("HLG"),
        _ => None,
    }
}
pub mod capture;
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
    Opened { rev: Revision, hdr_off: bool },
    Message(Value),
    Error(&'static str),
}
pub struct Session {
    tx: mpsc::Sender<(Value, Option<Revision>)>,
    rx: mpsc::Receiver<(u64, Event)>,
    selection: u64,
    child: Arc<Mutex<Option<TrackedChild>>>,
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
    pub fn start(window: usize, surface: usize, path: PathBuf, software: bool) -> io::Result<Self> {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let process = child.clone();
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                let selection = std::cell::Cell::new(0);
                let notify = |e| {
                    if events.send((selection.get(), e)).is_ok() {
                        // SAFETY: no pointers or object ownership in the wakeup.
                        unsafe {
                            PostMessageW(window as HWND, UPDATED, 0, 0);
                        }
                    }
                };
                if let Err(msg) = run(
                    &path, surface, software, &commands, &process, &selection, &notify,
                ) {
                    notify(Event::Error(msg));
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
            selection: 0,
        })
    }
    pub fn park(&self) -> bool {
        self.send(json!(["set_property", "mute", true]));
        self.send(json!(["set_property", "pause", true]));
        // A large decode can leave full-size surfaces and codec pools behind.
        // Retire them at a file boundary, never in the middle of playback.
        if super::budget().bytes == 0 {
            return false;
        }
        self.child.lock().unwrap().as_ref().is_some_and(|player| {
            super::process_memory(player.as_raw_handle())
                .is_some_and(|c| c.PrivateWorkingSetSize < 320 << 20 && c.PrivateUsage < 640 << 20)
        })
    }
    pub fn replace(&mut self, path: &Path, hdr_off: Option<Revision>) -> bool {
        let Some(path) = path.to_str() else {
            return false;
        };
        self.selection += 1;
        self.tx
            .send((json!(["loadfile", path, "replace"]), hdr_off))
            .is_ok()
    }
    pub fn send(&self, command: Value) {
        let _ = self.tx.send((command, None));
    }
    pub fn next(&self) -> Option<Event> {
        loop {
            match self.rx.try_recv() {
                Ok((id, event)) if id == self.selection => return Some(event),
                Ok((_, Event::Error(_))) => return Some(Event::Error(FAILED)),
                Ok(_) => continue,
                Err(_) => return None,
            }
        }
    }
}

// The private player runs without user configuration, so give its GPU
// shader cache an explicit profile directory. Playback also works without it.
fn shader_cache(profile: &Path) -> Option<std::ffi::OsString> {
    if !profile.is_absolute() {
        return None;
    }
    let dir = profile.join("VideoShaders");
    std::fs::create_dir_all(&dir).ok()?;
    let mut option = std::ffi::OsString::from("--gpu-shader-cache-dir=");
    option.push(dir);
    Some(option)
}

fn run(
    path: &Path,
    surface: usize,
    software: bool,
    commands: &mpsc::Receiver<(Value, Option<Revision>)>,
    child: &Arc<Mutex<Option<TrackedChild>>>,
    selection: &std::cell::Cell<u64>,
    notify: &impl Fn(Event),
) -> Result<(), &'static str> {
    let rev = revision(path).ok_or("File unavailable.")?;
    notify(Event::Opened {
        rev,
        hdr_off: false,
    });
    if Arc::strong_count(child) == 1 {
        return Ok(());
    }
    let (mut server, client) = ipc::Connection::open().map_err(|_| FAILED)?;
    let mut command = player_command().map_err(|_| MISSING)?;
    if let Some(option) = crate::prefs::data_dir().as_deref().and_then(shader_cache) {
        command.arg(option);
    }
    // Hosted Windows workers may have neither a speaker nor a physical GPU.
    // Keep a real video surface, decoder and audio clock for the IPC tests.
    #[cfg(test)]
    if std::env::var_os("ULTRAPXL_TEST_WARP").is_some() {
        command.args([
            "--ao=null",
            "--vo=gpu",
            "--gpu-context=d3d11",
            "--d3d11-warp=yes",
        ]);
    }
    let player = TrackedChild::spawn(command
        .stdin(Stdio::from(client))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "--sub-auto=exact",
            "--input-ipc-client=fd://0",
            "--pause",
            "--mute=yes",
            "--idle=yes",
            "--screenshot-png-compression=1",
            "--reset-on-next-file=vf,target-colorspace-hint-mode,video-zoom,video-pan-x,video-pan-y,video-rotate,video-aspect-override,loop-file,aid,sid,speed,af,audio-delay,sub-delay,ab-loop-a,ab-loop-b",
            "--osd-font-size=26",
            "--keep-open=yes",
            if software {"--hwdec=no"}else{"--hwdec=auto-safe"},
            "--audio-pitch-correction=yes",
            "--demuxer-readahead-secs=0.5",
            "--osd-level=1",
            "--demuxer-max-bytes=12MiB",
            "--demuxer-max-back-bytes=4MiB",
            "--hwdec-extra-frames=3",
            "--vd-lavc-threads=6",
        ])
        .arg(format!("--wid={surface}"))
        .arg("--")
        .arg(path))
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                MISSING
            } else {
                FAILED
            }
        })?;
    *child.lock().unwrap() = Some(player);
    #[cfg(test)]
    for (i, k) in [
        "avsync",
        "current-ao",
        "audio-delay",
        "sub-delay",
        "ab-loop-a",
        "ab-loop-b",
        "sub-scale",
    ]
    .into_iter()
    .enumerate()
    {
        send(&mut server, json!(["observe_property", 99 + i, k])).map_err(|_| FAILED)?;
    }
    const PROPERTIES: &[&str] = &[
        "time-pos",
        "duration",
        "pause",
        "eof-reached",
        "track-list",
        "chapter-list",
        "video-format",
        "audio-codec-name",
        "dwidth",
        "dheight",
        "container-fps",
        "hwdec-current",
        "audio-params",
        "video-out-params/rotate",
        "video-bitrate",
        "audio-bitrate",
        #[cfg(test)]
        "video-out-params/gamma",
        // Keep last so a cold opening can request only this property.
        TRANSFER,
    ];
    for (id, name) in PROPERTIES.iter().enumerate() {
        send(&mut server, json!(["observe_property", id, name])).map_err(|_| FAILED)?;
    }
    let mut start = Instant::now();
    let mut replacing = false;
    let mut loaded = false;
    let mut transfer_known = false;
    let mut paused = false;
    let mut gain = GainUpdates::default();
    let mut pending = Vec::new();
    let mut buf = [0u8; 16384];
    let mut interaction = start;
    let mut seeking = false;
    let mut keyframe = false;
    loop {
        // While paused a seek completion can unlock the next drag preview.
        // Return to idle polling if a damaged stream never restarts.
        let delay = if !loaded {
            // Wait on the player reply below instead of sleeping between
            // the first picture and the metadata refresh.
            0
        } else if seeking && interaction.elapsed() < Duration::from_secs(1) {
            3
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
                for (mut cmd, prediction) in
                    std::iter::once(command).chain(commands.try_iter().take(32))
                {
                    if cmd[0] == "loadfile" {
                        selection.set(selection.get() + 1);
                        let path = Path::new(cmd[1].as_str().ok_or(FAILED)?);
                        let rev = revision(path).ok_or("File unavailable.")?;
                        // Apply a known HDR opening as a file-local option before
                        // decoding. A replaced file must go through normal detection.
                        let hdr_off = prediction == Some(rev);
                        if hdr_off {
                            cmd = json!(["loadfile", cmd[1], "replace", -1, {"vf": HDR_OFF}]);
                        }
                        notify(Event::Opened { rev, hdr_off });
                        replacing = true;
                        loaded = false;
                        paused = true;
                        seeking = false;
                        keyframe = false;
                        start = Instant::now();
                        send(&mut server, json!(["show-text", "", 1])).map_err(|_| FAILED)?;
                    }
                    if cmd[0] == "seek" {
                        seeking = true;
                        keyframe = cmd[2] == "absolute+keyframes";
                    }
                    let id = match cmd[0].as_str() {
                        Some("vf") => {
                            // Off re-renders the paused first frame before the
                            // viewer reveals it. Use the same bounded wait as
                            // first load, including on a damaged stream.
                            if paused {
                                loaded = false;
                                start = Instant::now();
                            }
                            4
                        }
                        Some("screenshot-to-file") => 543,
                        Some("loadfile") => 2,
                        _ => 0,
                    };
                    gain.send(&mut server, cmd, id).map_err(|_| FAILED)?;
                }
            }
            _ => {}
        }
        let mut time = None;
        let mut wait = !loaded;
        while let Some(n) = server.receive(&mut buf, wait).map_err(|_| FAILED)? {
            wait = false;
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
                if gain.handled(&v, &mut server).map_err(|_| FAILED)? {
                    continue;
                }
                // loadfile first ends the old entry. Suppress its queued
                // position, EOF, track changes and restart until start-file.
                if replacing {
                    if v["request_id"] == 2 && v["error"] != "success" {
                        return Err(FAILED);
                    }
                    if v["event"] == "start-file" {
                        replacing = false;
                    }
                    continue;
                }
                match v["event"].as_str() {
                    None if v["request_id"] == 543 => {}
                    None if v["request_id"] == 4 && v["error"] != "success" => {
                        return Err(
                            "Cannot change HDR processing. Try Automatic in Video settings.",
                        );
                    }
                    None if v["request_id"] == 3 => {
                        seeking = false;
                        notify(Event::Message(
                            json!({"event":"playback-restart","preview-time":v["data"]}),
                        ));
                        continue;
                    }
                    None if let Some(index) =
                        v["request_id"].as_u64().and_then(|id| id.checked_sub(1000))
                        && let Some(name) = PROPERTIES.get(index as usize) =>
                    {
                        notify(Event::Message(
                            json!({"event":"property-change","name":name,"data":v["data"]}),
                        ));
                        if index as usize + 1 == PROPERTIES.len() {
                            loaded = true;
                            notify(Event::Message(json!({"event":"playback-restart"})));
                        }
                        continue;
                    }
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
                        if loaded && std::mem::take(&mut keyframe) {
                            // Query the frame that actually appeared. The time observer
                            // can report an intermediate seek target or omit a repeat.
                            writeln!(
                                server,
                                "{}",
                                json!({"command":["get_property","time-pos"],"request_id":3})
                            )
                            .map_err(|_| FAILED)?;
                            continue;
                        }
                        seeking = false;
                        if !loaded && (selection.get() > 0 || !transfer_known) {
                            // Observers can omit identical values across files.
                            // Refresh all metadata before revealing the new frame.
                            // A cold start normally has its transfer already. If the
                            // observer is late, request just that final property.
                            let first = if selection.get() == 0 {
                                PROPERTIES.len() - 1
                            } else {
                                0
                            };
                            for (index, name) in PROPERTIES.iter().enumerate().skip(first) {
                                writeln!(
                                    server,
                                    "{}",
                                    json!({"command":["get_property",name],"request_id":1000+index})
                                )
                                .map_err(|_| FAILED)?;
                            }
                            continue;
                        }
                        loaded = true;
                    }
                    Some("end-file") => return Err("No playable video. Check the format or file."),
                    Some("property-change") if v["name"] == "time-pos" => {
                        time = Some(v);
                        continue;
                    }
                    Some("property-change") if v["name"] == "pause" => paused = v["data"] == true,
                    Some("property-change") if v["name"] == TRANSFER => {
                        transfer_known = v["data"].is_string();
                    }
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

pub mod preview;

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
