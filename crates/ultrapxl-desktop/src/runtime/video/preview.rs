//! Silent frame extraction for opening movies, the strip and the timeline.
//! A strip pass reuses one headless player across misses. Hovering owns a
//! separate, short-lived player so seeking never disturbs actual playback.
use super::*;
use crate::runtime::{budget, local_revision};
use ultrapxl_image::{Cancellation, Decoder, Frame};

mod opening;
pub(crate) use opening::Openings;

pub const UPDATED: u32 = WM_APP + 23;
const HOVER_SIDE: usize = 192;
const STRIP_SIDE: usize = 128;
pub(crate) fn artwork(path: &Path, cancel: &Cancellation) -> Option<(Frame, Vec<u8>)> {
    Player::start(512)?.extract(path, Some(0.), cancel)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpeningColor {
    Sdr,
    Hdr,
    Withhold,
}

impl OpeningColor {
    fn from_transfer(transfer: &Value, allow_hdr: bool) -> Option<Self> {
        transfer.as_str()?;
        Some(match (hdr_format(transfer), allow_hdr) {
            (None, _) => Self::Sdr,
            (Some(_), true) => Self::Hdr,
            (Some(_), false) => Self::Withhold,
        })
    }

    fn check_track(self, track: &Value) -> Option<Self> {
        track.as_object()?;
        Some(if dolby_profile(track) == Some(5) {
            Self::Withhold
        } else {
            self
        })
    }
}

struct Player {
    side: usize,
    // None for thumbnails. Opening pictures also need the source transfer.
    opening_allows_hdr: Option<bool>,
    opening_color: OpeningColor,
    mapped_size: Option<(u32, u32)>,
    mapped: bool,
    child: TrackedChild,
    ipc: File,
    path: PathBuf,
}
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Player {
    fn start(side: usize) -> Option<Self> {
        Self::spawn(side, None)
    }

    fn spawn(side: usize, surface: Option<usize>) -> Option<Self> {
        let (ipc, client) = pipe().ok()?;
        let mut command = player_command().ok()?;
        if let Some(hwnd) = surface {
            if let Some(option) = crate::prefs::data_dir().as_deref().and_then(shader_cache) {
                command.arg(option);
            }
            // Match mpv's SDR D3D11 window target. A "video" screenshot
            // bypasses that mapping. WARP avoids starting a second hardware
            // device, and the private scaled filter never affects playback.
            command.arg(format!("--wid={hwnd}")).args([
                "--vo=gpu-next",
                "--gpu-context=d3d11",
                "--gpu-sw=yes",
                "--vf=lavfi=[scale=w='min(960,iw)':h='min(960,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1]",
                "--d3d11-sync-interval=0",
                "--d3d11-warp=yes",
                "--hwdec=no",
                "--target-peak=80",
                "--target-trc=gamma2.2",
                "--screenshot-high-bit-depth=no",
                "--screenshot-png-compression=0",
            ]);
        } else {
            command.args(["--vo=null", "--screenshot-png-compression=1"]).arg(format!(
                "--vf=lavfi=[scale={side}:{side}:force_original_aspect_ratio=decrease:reset_sar=1,format=bgra]"
            ));
        }
        let child = TrackedChild::spawn(
            command
                .stdin(Stdio::from(client))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .args([
                    "--input-ipc-client=fd://0",
                    "--idle=yes",
                    "--pause",
                    "--no-audio",
                    "--no-sub",
                    "--no-autoload-files",
                    "--keep-open=yes",
                    "--vd-lavc-threads=2",
                    "--demuxer-max-bytes=4MiB",
                    "--demuxer-max-back-bytes=0",
                    "--screenshot-format=png",
                ]),
        )
        .ok()?;
        Some(Self {
            side,
            opening_allows_hdr: None,
            opening_color: OpeningColor::Sdr,
            mapped_size: None,
            mapped: surface.is_some(),
            child,
            ipc,
            path: PathBuf::new(),
        })
    }

    fn extract(
        &mut self,
        path: &Path,
        seconds: Option<f64>,
        cancel: &Cancellation,
    ) -> Option<(Frame, Vec<u8>)> {
        let side = self.side;
        if let Some(t) = seconds {
            if self.path == path {
                send(&mut self.ipc, json!(["seek", t, "absolute+exact"])).ok()?;
            } else {
                self.load(path, &t.to_string())?;
            }
        } else {
            self.load(path, "15%")?;
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        // The one-shot pipe holds a complete frame, including PNG overhead.
        let capacity = (side * side * 5).max(256 << 10);
        let mut snapshot = None;
        let mut pending = Vec::new();
        while cancel.current() && Instant::now() < deadline {
            if self.mapped {
                opening::pump();
            }
            let n = available(&self.ipc).ok()?;
            if n == 0 {
                std::thread::sleep(Duration::from_millis(if self.mapped { 1 } else { 3 }));
                continue;
            }
            let offset = pending.len();
            if offset + n > 64 << 10 {
                return None;
            }
            pending.resize(offset + n, 0);
            self.ipc.read_exact(&mut pending[offset..]).ok()?;
            let mut used = 0;
            for line in pending.split_inclusive(|&b| b == b'\n') {
                if !line.ends_with(b"\n") {
                    break;
                }
                used += line.len();
                let v: Value = serde_json::from_slice(line).ok()?;
                match v["event"].as_str() {
                    Some("end-file") if v["reason"] != "stop" => return None,
                    Some("playback-restart") if snapshot.is_none() => {
                        // A scaled BGRA preview has no HDR display mapping. Check
                        // the source transfer before accepting it. Queue both IPC
                        // requests together so an SDR opening needs no extra poll.
                        if self.opening_allows_hdr.is_some() {
                            writeln!(
                                self.ipc,
                                "{}",
                                json!({"command":["get_property","video-params"],"request_id":1})
                            )
                            .ok()?;
                        }
                        if self.opening_allows_hdr == Some(true) {
                            // The software scaler cannot reconstruct Profile 5
                            // colors. Never cache it as a normal Off opening.
                            writeln!(
                                self.ipc,
                                "{}",
                                json!({"command":["get_property","current-tracks/video"],"request_id":2})
                            )
                            .ok()?;
                        }
                        let (name, file) = output_pipe(capacity as u32, "png").ok()?;
                        let kind = if self.mapped { "window" } else { "video" };
                        send(&mut self.ipc, json!(["screenshot-to-file", name, kind])).ok()?;
                        snapshot = Some(file);
                    }
                    None if v["error"] != "success" => return None,
                    None if v["request_id"] == 1 => {
                        self.opening_color = OpeningColor::from_transfer(
                            &v["data"]["gamma"],
                            self.opening_allows_hdr?,
                        )?;
                        if self.opening_color == OpeningColor::Withhold {
                            self.mapped_size = opening::mapped_size(&v["data"]);
                            return None;
                        }
                    }
                    None if v["request_id"] == 2 => {
                        self.opening_color = self.opening_color.check_track(&v["data"])?;
                        if self.opening_color == OpeningColor::Withhold {
                            return None;
                        }
                    }
                    None if snapshot.is_some() => {
                        let mut file = snapshot.take()?;
                        let n = available(&file).ok()?;
                        if !(1..=capacity).contains(&n) {
                            return None;
                        }
                        let mut bytes = vec![0; n];
                        file.read_exact(&mut bytes).ok()?;
                        let image = Decoder::video_frame(&bytes, side * side * 4, cancel)?;
                        return (image.width.max(image.height) <= side as u32)
                            .then_some((image, bytes));
                    }
                    _ => {}
                }
            }
            pending.drain(..used);
        }
        None
    }

    fn load(&mut self, path: &Path, start: &str) -> Option<()> {
        self.path = path.to_owned();
        send(
            &mut self.ipc,
            json!(["loadfile", path.to_str()?, "replace", -1, {"start": start}]),
        )
        .ok()
    }
}

#[derive(Default)]
pub(crate) struct Strip(Option<Player>);
impl Strip {
    pub fn thumbnail(&mut self, path: &Path, cancel: &Cancellation) -> Option<Frame> {
        shell_thumbnail(path)
            .map(Into::into)
            .or_else(|| self.decode(path, cancel))
    }

    pub(super) fn decode(&mut self, path: &Path, cancel: &Cancellation) -> Option<Frame> {
        if !cancel.current() || budget().bytes == 0 {
            return None;
        }
        let mut player = self.0.take().or_else(|| Player::start(STRIP_SIDE))?;
        let (image, _) = player.extract(path, None, cancel)?;
        self.0 = Some(player);
        Some(image)
    }
}

type Sample = (u64, Arc<Frame>);

// One active extraction plus a single replaceable target. Hovering does
// not seek or pause the playback engine. Drop cancels the current operation.
pub struct Timeline {
    requested: Option<u64>,
    target: Arc<Mutex<Option<u64>>>,
    result: Arc<Mutex<Option<Sample>>>,
    wake: mpsc::SyncSender<()>,
    cancel: Cancellation,
}

impl Drop for Timeline {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Timeline {
    pub fn start(window: usize, path: PathBuf) -> Option<Self> {
        let (wake, jobs) = mpsc::sync_channel(1);
        let cancel = Cancellation::default();
        let token = cancel.clone();
        let target = Arc::new(Mutex::new(None));
        let result = Arc::new(Mutex::new(None));
        let pending = target.clone();
        let ready = result.clone();
        std::thread::Builder::new()
            .name("timeline".into())
            .spawn(move || {
                // Don't launch a decoder when the cursor just crosses the bar.
                std::thread::sleep(Duration::from_millis(90));
                if !token.current() {
                    return;
                }
                let Some(rev) = local_revision(&path) else {
                    return;
                };
                let mut player = None;
                let mut cache = std::collections::VecDeque::<(u64, Arc<Frame>)>::new();
                while token.current() {
                    match jobs.recv_timeout(Duration::from_millis(900)) {
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            player = None;
                            if jobs.recv().is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                        Ok(()) => {}
                    }
                    let Some(ms) = pending.lock().unwrap().take() else {
                        continue;
                    };
                    if !token.current() || budget().bytes == 0 || local_revision(&path) != Some(rev)
                    {
                        break;
                    }
                    let image = if let Some((_, image)) = cache.iter().find(|(t, _)| *t == ms) {
                        image.clone()
                    } else {
                        let Some(mut decoder) = player.take().or_else(|| Player::start(HOVER_SIDE))
                        else {
                            break;
                        };
                        let Some((frame, _)) =
                            decoder.extract(&path, Some(ms as f64 / 1000.), &token)
                        else {
                            continue;
                        };
                        if !token.current() || revision(&path) != Some(rev) {
                            break;
                        }
                        player = Some(decoder);
                        let image = Arc::new(frame);
                        if cache.len() == 12 {
                            cache.pop_front();
                        }
                        cache.push_back((ms, image.clone()));
                        image
                    };
                    *ready.lock().unwrap() = Some((ms, image));
                    if window != 0 {
                        // SAFETY: no pointers cross threads. Each hover owns its result slot.
                        unsafe {
                            PostMessageW(window as HWND, UPDATED, 0, 0);
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            requested: None,
            target,
            result,
            wake,
            cancel,
        })
    }

    pub fn update(&mut self, fraction: f64, duration: f64) -> Option<Sample> {
        let ms = target_ms(fraction, duration);
        if self.requested != Some(ms) {
            self.requested = Some(ms);
            *self.target.lock().unwrap() = Some(ms);
            let _ = self.wake.try_send(());
        }
        self.result.lock().unwrap().take()
    }
}

fn target_ms(fraction: f64, duration: f64) -> u64 {
    // Share adjacent positions on short clips. Seeking beyond the last
    // decodable frame can leave the preview black at the right endpoint.
    let step = (duration * 1000. / 900.).clamp(40., 250.) as u64;
    let target = (fraction.clamp(0., 1.) * duration * 1000.) as u64;
    (target / step * step).min(((duration * 1000.) as u64).saturating_sub(1))
}

#[test]
fn opening_colors_require_compatible_display_processing_and_base_layer() {
    use OpeningColor::*;
    assert_eq!(
        OpeningColor::from_transfer(&json!("bt.1886"), false),
        Some(Sdr)
    );
    assert_eq!(
        OpeningColor::from_transfer(&json!("hlg"), false),
        Some(Withhold)
    );
    assert_eq!(OpeningColor::from_transfer(&Value::Null, true), None);
    let pq = OpeningColor::from_transfer(&json!("pq"), true).unwrap();
    assert_eq!(
        pq.check_track(&json!({"dolby-vision-profile":5})),
        Some(Withhold)
    );
    assert_eq!(
        pq.check_track(&json!({"dolby-vision-profile":8})),
        Some(Hdr)
    );
    assert_eq!(pq.check_track(&json!({})), Some(Hdr));
    assert_eq!(pq.check_track(&Value::Null), None);
}

#[test]
fn hover_buckets_bound_repeated_seeks_and_stay_inside_the_clip() {
    assert_eq!(target_ms(-0.5, 10.), 0);
    assert_eq!(target_ms(0.5, 10.), target_ms(0.501, 10.));
    assert_eq!(target_ms(1., 12.), 11_999);
    assert_eq!(target_ms(1., 0.0001), 0);
    assert!(target_ms(0.629, 3_600.).abs_diff(2_264_400) < 250);
}
