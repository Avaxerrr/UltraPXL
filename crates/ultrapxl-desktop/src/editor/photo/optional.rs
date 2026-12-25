//! Optional image codecs. FFmpeg receives only the flattened, edited still via
//! stdin. No user-provided switches, source path or original metadata are passed.
use super::{Job, Options, Picture, Plan};
use crate::{editor::ffmpeg, runtime::media::TrackedChild};
use std::{
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub(super) fn encode(mut image: Picture, p: &Plan, dest: &Path, job: &Job) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg()?);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-n",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-threads",
            "4",
        ]);
    let o = &p.opts;
    let tags = if o.format == "webp" {
        Some(image.webp_tags(o)?)
    } else {
        None
    };
    match o.format {
        "jxl" => {
            let distance = if p.lossless {
                0.
            } else {
                0.1 + f64::from(100 - o.quality) * 0.09
            };
            cmd.args([
                "-c:v",
                "libjxl",
                "-distance",
                &distance.to_string(),
                "-effort",
                &o.compression.clamp(1, 9).to_string(),
                "-f",
                "image2",
                "-update",
                "1",
            ]);
        }
        "avif" => {
            let crf = 10 + u16::from(100 - o.quality) * 50 / 100;
            let format = match (o.chroma, o.depth) {
                ("420", 10) => "yuv420p10le",
                ("420", _) => "yuv420p",
                ("422", 10) => "yuv422p10le",
                ("422", _) => "yuv422p",
                (_, 10) => "yuv444p10le",
                _ => "yuv444p",
            };
            cmd.args([
                "-c:v",
                "libaom-av1",
                "-still-picture",
                "1",
                "-pix_fmt",
                format,
                "-crf",
                &crf.to_string(),
                "-cpu-used",
                &(8 - o.compression.min(8)).to_string(),
                "-f",
                "avif",
            ]);
        }
        "webp" => {
            cmd.args([
                "-c:v",
                "libwebp",
                "-quality",
                &o.quality.to_string(),
                "-compression_level",
                &o.compression.min(6).to_string(),
                "-f",
                "webp",
            ]);
        }
        _ => return Err("Unsupported optional photo format.".into()),
    }
    if dest.try_exists().map_err(|e| e.to_string())? {
        return Err("Destination already exists.".into());
    }
    cmd.arg(dest);
    let mut child = TrackedChild::spawn(&mut cmd).map_err(|e| e.to_string())?;
    let pipe = child.stdin.take().ok_or("Cannot send image to FFmpeg.")?;
    let bridge = Options {
        metadata: false,
        compression: 0,
        depth: if o.depth > 8 { 16 } else { 8 },
        ..*o
    };
    let write = image.png(pipe, &bridge, &|| job.cancelled());
    job.progress(85);
    loop {
        if job.cancelled() || write.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            write?;
            return Err("Cancelled.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return tags.map_or(Ok(()), |t| t.attach(dest)),
            Ok(Some(_)) => {
                return Err(format!(
                    "FFmpeg could not encode {}. Try PNG or check the installed encoder.",
                    o.format.to_uppercase()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
}
