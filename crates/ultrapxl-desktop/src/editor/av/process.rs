//! FFmpeg is a one-job child under the same shutdown guard as playback.
//! Only explicit file demuxers are allowed. No playlist, script, device,
//! network or sidecar input, and no shell expansion of filenames or tags.
use super::{Job, ffmpeg};
use crate::runtime::media::TrackedChild;
use std::{
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const MEDIA: &str = concat!(
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,mpeg,mpegts,mpegvideo,flv,ogg,",
    "mxf,rm,dv,mjpeg,yuv4mpegpipe,ivf,wtv,h264,hevc,h263,m4v,av1,obu,vvc,",
    "mp3,aac,flac,wav,w64,aiff,ape,wv,au,caf,dsf,dsdiff,ac3,eac3,dts,dtshd,",
    "amr,amrnb,amrwb,mpc,mpc8,tta,tak"
);
pub(super) fn command() -> Result<Command, String> {
    let mut c = Command::new(ffmpeg()?);
    c.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args([
            "-hide_banner",
            "-nostdin",
            "-nostats",
            "-n",
            "-filter_threads",
            "4",
            "-filter_complex_threads",
            "4",
        ]);
    Ok(c)
}
pub(super) fn input(c: &mut Command, path: &Path, cover: bool) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err("The selected file is no longer available.".into());
    }
    if cover {
        let format = match path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => "png_pipe",
            "jpg" | "jpeg" => "jpeg_pipe",
            _ => return Err("Use a PNG or JPEG cover.".into()),
        };
        c.args(["-f", format]);
    }
    c.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        if cover { "png_pipe,jpeg_pipe" } else { MEDIA },
        "-threads",
        "4",
        "-i",
    ])
    .arg(path);
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Inspect,
    Capture(usize),
    Tile(usize),
    Export(f64),
}

fn read_progress(reader: impl Read, job: &Job, seconds: f64) {
    for line in BufReader::new(reader).lines().map_while(Result::ok) {
        if let Some(micros) = line
            .strip_prefix("out_time_us=")
            .and_then(|s| s.parse::<f64>().ok())
            && seconds > 0.
        {
            job.progress((micros / 10_000. / seconds).clamp(1., 99.) as u8);
        }
    }
}

// Drain stderr even after the bound to keep verbose inputs from blocking
// the child on a full pipe. Never accumulate duration-dependent log data.
fn diagnostics(mut reader: impl Read) -> Vec<u8> {
    let mut log = Vec::new();
    let mut buf = [0; 4096];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        if log.len() < 128 * 1024 {
            log.extend_from_slice(&buf[..n]);
        }
    }
    log
}

pub(super) fn run(c: &mut Command, job: &Job, mode: Mode) -> Result<Vec<u8>, String> {
    if job.cancelled() {
        return Err("Cancelled.".into());
    }
    let mut child = TrackedChild::spawn(c).map_err(|e| format!("Cannot start FFmpeg. {e}"))?;
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let started = Instant::now();
    let deadline = match mode {
        Mode::Inspect => Some(15),
        Mode::Capture(_) => Some(20),
        Mode::Tile(_) => Some(3),
        Mode::Export(_) => None,
    };
    thread::scope(|scope| {
        let err = scope.spawn(move || diagnostics(stderr));
        let out = scope.spawn(move || {
            let mut buf = vec![];
            match mode {
                Mode::Inspect => {}
                Mode::Capture(limit) | Mode::Tile(limit) => {
                    let _ = stdout.take(limit as u64).read_to_end(&mut buf);
                }
                Mode::Export(seconds) => read_progress(stdout, job, seconds),
            }
            buf
        });
        let result = loop {
            match child.try_wait() {
                Ok(Some(exit)) => break Ok(exit),
                Err(e) => break Err(e.to_string()),
                _ if job.cancelled() => break Err("Cancelled.".into()),
                _ if deadline.is_some_and(|s| started.elapsed().as_secs() >= s) => {
                    break Err("Reading this media took too long.".into());
                }
                _ => thread::sleep(Duration::from_millis(12)),
            }
        };
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let exit = result?;
        let log = err.join().map_err(|_| "Cannot read FFmpeg diagnostics.")?;
        let bytes = out.join().map_err(|_| "Cannot read FFmpeg output.")?;
        // Input inspection intentionally has no destination.
        if matches!(mode, Mode::Inspect) {
            return Ok(log);
        }
        if !exit.success() {
            let text = String::from_utf8_lossy(&log);
            let detail = text
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Unsupported encoder or source.");
            return Err(format!(
                "FFmpeg could not finish. {}",
                detail.chars().take(260).collect::<String>()
            ));
        }
        Ok(bytes)
    })
}
