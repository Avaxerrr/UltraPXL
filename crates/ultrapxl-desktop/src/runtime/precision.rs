//! One opt-in high-precision decode for the current selection.
use super::*;
use ultrapxl_image::Linear;

pub const UPDATED: u32 = WM_APP + 12;
struct Job {
    window: usize,
    source: PathBuf,
    rev: Revision,
    codec: &'static str,
    size: (u32, u32),
    cancel: Cancellation,
    tx: SyncSender<Result<Linear, String>>,
}
impl Job {
    fn decode(&self) -> Result<Linear, String> {
        let current = || self.cancel.current() && revision(&self.source) == Some(self.rev);
        if !current() {
            return Err("Reload the changed file.".into());
        }
        let frame = Linear::decode(&self.source, self.codec, self.size, &self.cancel)?;
        if !current() {
            return Err("Reload the changed file.".into());
        }
        Ok(frame)
    }
}
#[derive(Default)]
pub struct Inspection {
    worker: Option<Mailbox<Job>>,
    pending: Option<mpsc::Receiver<Result<Linear, String>>>,
    cancel: Cancellation,
    pub frame: Option<Linear>,
}
impl Inspection {
    pub fn supports(p: &Photo) -> bool {
        matches!(p.codec, "avif-pq" | "avif-hlg" | "hdr" | "exr" | "png16")
    }
    pub fn active(&self) -> bool {
        self.pending.is_some() || self.frame.is_some()
    }
    pub fn clear(&mut self) {
        self.cancel.cancel();
        self.pending = None;
        self.frame = None;
    }
    pub fn start(&mut self, window: HWND, source: PathBuf, p: &Photo) {
        self.clear();
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending = Some(rx);
        self.cancel = Cancellation::default();
        self.worker
            .get_or_insert_with(|| {
                Mailbox::spawn("high precision", |job: Job| {
                    if job.tx.send(job.decode()).is_ok() {
                        // SAFETY: pointer-free notification. A new request replaces the receiver.
                        unsafe {
                            PostMessageW(job.window as HWND, UPDATED, 0, 0);
                        }
                    }
                })
            })
            .send(Job {
                window: window as usize,
                source,
                rev: p.revision,
                codec: p.codec,
                size: (p.image.width, p.image.height),
                cancel: self.cancel.clone(),
                tx,
            });
    }
    pub fn receive(&mut self) -> Result<(), String> {
        let Some(rx) = self.pending.as_ref() else {
            return Ok(());
        };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => Err("High precision decode stopped.".into()),
        };
        self.pending = None;
        self.frame = Some(result?);
        Ok(())
    }
}
