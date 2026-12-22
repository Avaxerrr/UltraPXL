//! Transfer one original-size frame through a private pipe. No screenshots
//! are written to disk unless the user accepts the Save As dialog.
use super::*;
use ultrapxl_image::{Cancellation, Decoder, Frame};
use windows_sys::Win32::{
    Foundation::{ERROR_BAD_PIPE, ERROR_BROKEN_PIPE, ERROR_PIPE_LISTENING},
    Storage::FileSystem::PIPE_ACCESS_INBOUND,
};

const LIMIT: usize = 160 << 20;
pub enum Output {
    Copy(Frame),
    Save(Vec<u8>),
    Saved,
    Failed,
}

pub struct Capture {
    cancel: Cancellation,
    result: mpsc::Receiver<Output>,
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
impl Capture {
    fn spawn(
        window: usize,
        job: impl FnOnce(&Cancellation) -> Output + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, result) = mpsc::channel();
        let cancel = Cancellation::default();
        let token = cancel.clone();
        std::thread::Builder::new()
            .name("video-frame".into())
            .spawn(move || {
                let output = job(&token);
                if token.current() && tx.send(output).is_ok() && window != 0 {
                    // SAFETY: only the UI thread consumes results. No pointers cross threads.
                    unsafe {
                        PostMessageW(window as HWND, UPDATED, 0, 0);
                    }
                }
            })?;
        Ok(Self { cancel, result })
    }

    pub fn start(window: usize, save: bool) -> io::Result<(Self, Value)> {
        let (name, pipe) = png_pipe()?;
        let task = Self::spawn(window, move |token| {
            let Some(png) = read_png(pipe, token) else {
                return Output::Failed;
            };
            if save {
                Output::Save(png)
            } else {
                Decoder::video_frame(&png, LIMIT, token).map_or(Output::Failed, Output::Copy)
            }
        })?;
        Ok((task, json!(["screenshot-to-file", name, "video"])))
    }

    pub fn save(window: usize, path: PathBuf, png: Vec<u8>) -> io::Result<Self> {
        Self::spawn(window, move |_| {
            if save_png(&path, &png).is_ok() {
                Output::Saved
            } else {
                Output::Failed
            }
        })
    }

    pub fn fail(&self) {
        self.cancel.cancel();
    }

    pub fn poll(&self) -> Option<Output> {
        if !self.cancel.current() {
            return Some(Output::Failed);
        }
        self.result.try_recv().ok()
    }
}

pub(crate) fn png_pipe() -> io::Result<(String, File)> {
    let name = format!(
        r"\\.\pipe\UltraPXL-{:032x}.png",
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
            256 << 10,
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

fn read_png(mut pipe: File, token: &Cancellation) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(12);
    while token.current() && Instant::now() < deadline {
        // The writer can connect immediately at creation. Poll for readable
        // bytes so a closed viewer or rejected screenshot never blocks us.
        let bytes = match available(&pipe) {
            Ok(n) => n,
            Err(e)
                if png.is_empty()
                    && matches!(
                        e.raw_os_error().map(|n| n as u32),
                        Some(ERROR_BAD_PIPE | ERROR_PIPE_LISTENING)
                    ) =>
            {
                0
            }
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => {
                return (png.starts_with(b"\x89PNG\r\n\x1a\n")
                    && png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82"))
                .then_some(png);
            }
            Err(_) => return None,
        };
        if bytes == 0 {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let n = png.len();
        if n + bytes > LIMIT {
            return None;
        }
        png.try_reserve(bytes).ok()?;
        png.resize(n + bytes, 0);
        pipe.read_exact(&mut png[n..]).ok()?;
    }
    None
}

fn save_png(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Complete the file on the destination volume before replacing a PNG
    // for which the native dialog obtained overwrite confirmation.
    let id = windows::core::GUID::new()
        .map_err(io::Error::other)?
        .to_u128();
    let pending = path.with_file_name(format!("UltraPXL-{id:032x}.tmp"));
    let mut file = File::create_new(&pending)?;
    let result = file.write_all(bytes).and_then(|_| file.flush());
    drop(file);
    let result = result.and_then(|_| std::fs::rename(&pending, path));
    if result.is_err() {
        let _ = std::fs::remove_file(pending);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_pipe_delivers_complete_png_and_rejects_partial_writes() {
        let bytes = include_bytes!("../../../../ultrapxl-image/tests/fixtures/grid.png");
        for save in [true, false] {
            for partial in [false, true] {
                let (task, cmd) = Capture::start(0, save).unwrap();
                assert_eq!(cmd[0], "screenshot-to-file");
                assert_eq!(cmd[2], "video");
                std::thread::sleep(Duration::from_millis(20));
                let name = cmd[1].as_str().unwrap();
                let mut writer = OpenOptions::new().write(true).open(name).unwrap();
                writer
                    .write_all(&bytes[..bytes.len() - usize::from(partial)])
                    .unwrap();
                drop(writer);
                match task.result.recv_timeout(Duration::from_secs(3)).unwrap() {
                    Output::Failed if partial => {}
                    Output::Copy(image) if !partial && !save => {
                        assert_eq!((image.width, image.height), (3, 2))
                    }
                    Output::Save(png) if !partial && save => {
                        assert_eq!(png, bytes);
                        let dir = std::env::temp_dir()
                            .join(format!("UltraPXL-frame-{}", std::process::id()));
                        std::fs::create_dir(&dir).unwrap();
                        let path = dir.join("frame.png");
                        save_png(&path, &png).unwrap();
                        assert_eq!(std::fs::read(&path).unwrap(), bytes);
                        std::fs::remove_file(path).unwrap();
                        std::fs::remove_dir(dir).unwrap();
                    }
                    _ => panic!("unexpected frame output"),
                }
            }
        }
    }
}
