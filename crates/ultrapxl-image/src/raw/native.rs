//! Narrow dynamic binding to the LibRaw 0.22.3 Win64 C API. One private
//! decoder per call, with optional bounded OpenMP development. See tools/Install-LibRaw.ps1.
use super::Cancellation;
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr::NonNull, sync::OnceLock};
use windows::{
    Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    },
    core::{PCSTR, PCWSTR, s, w},
};

// Only this prefix of libraw_data_t is needed. The C API exposes unrotated
// iwidth and iheight, but no getter for the camera orientation. Do not accept
// a different ABI without checking libraw/libraw_types.h.
#[repr(C)]
struct Data {
    image: *mut c_void,
    raw_height: u16,
    raw_width: u16,
    height: u16,
    width: u16,
    top: u16,
    left: u16,
    iheight: u16,
    iwidth: u16,
    pitch: u32,
    pixel_aspect: f64,
    flip: i32,
}

// libraw_processed_image_t, followed by 'size' bytes in the same allocation.
#[repr(C)]
struct Header {
    kind: u32,
    height: u16,
    width: u16,
    channels: u16,
    bits: u16,
    size: u32,
}

type Raw = *mut Data;
type Step = unsafe extern "C" fn(Raw) -> i32;
type Export = unsafe extern "C" fn(Raw, *mut i32) -> *mut Header;
type Progress = unsafe extern "C" fn(*const Cancellation, i32, i32, i32) -> i32;

// Optional versioned exports in the GPU-enabled OpenMP DLL only. The
// regular LibRaw API must work without either of these symbols.
struct Gpu {
    warm: unsafe extern "C" fn(),
    process: Step,
}

impl Gpu {
    fn start(&self) {
        static START: std::sync::Once = std::sync::Once::new();
        START.call_once(|| {
            let warm = self.warm;
            // The DLL stays loaded. This thread owns no image or viewer data.
            // If spawning fails the first AHD call can initialize synchronously.
            let _ = std::thread::Builder::new()
                .name("RAW GPU".into())
                .spawn(move || {
                    // SAFETY: versioned, argument-free export from the pinned DLL.
                    unsafe { warm() };
                });
        });
    }
}

pub(super) enum Failure {
    Decode,
    RetryCpu,
}

macro_rules! bindings {
    ($($field:ident : $signature:ty),+ $(,)?) => {
        #[allow(non_snake_case)]
        struct Api { gpu: Option<Gpu>, $($field: $signature),+ }
        impl Api {
            fn load(name: &str) -> Option<Self> {
                let path = library_path(name)?;
                let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: absolute UTF-16 path with a trailing NUL. Dependencies
                // resolve only from our raw directory and System32.
                // Keep each module loaded for the lifetime of the process.
                unsafe {
                    let dll = LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                    let gpu = GetProcAddress(dll, s!("ultrapxl_gpu_warm_v1"))
                        .zip(GetProcAddress(dll, s!("ultrapxl_gpu_process_v1")))
                        .map(|(warm, process)| Gpu {
                            warm: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn()>(warm),
                            process: std::mem::transmute::<unsafe extern "system" fn() -> isize, Step>(process),
                        });
                    let api = Api {
                        gpu,
                        $($field: std::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(
                            GetProcAddress(dll, PCSTR(concat!("libraw_", stringify!($field), "\0").as_ptr()))?
                        )),+
                    };
                    ((api.versionNumber)() == 0x1603).then_some(api)
                }
            }
        }
    }
}

bindings! {
    versionNumber: unsafe extern "C" fn() -> i32,
    init: unsafe extern "C" fn(u32) -> Raw,
    close: unsafe extern "C" fn(Raw),
    open_wfile: unsafe extern "C" fn(Raw, *const u16) -> i32,
    set_progress_handler: unsafe extern "C" fn(Raw, Progress, *const Cancellation),
    get_cam_mul: unsafe extern "C" fn(Raw, i32) -> f32,
    set_user_mul: unsafe extern "C" fn(Raw, i32, f32),
    set_gamma: unsafe extern "C" fn(Raw, i32, f32),
    unpack: Step,
    unpack_thumb: Step,
    dcraw_process: Step,
    dcraw_make_mem_image: Export,
    dcraw_make_mem_thumb: Export,
    dcraw_clear_mem: unsafe extern "C" fn(*mut Header),
}

fn library_path(name: &str) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // Cargo can run unit tests from build/ultrapxl-image/<hash>/out.
    // Never traverse above the executable directory in the actual viewer.
    #[cfg(test)]
    let dir = if dir.ends_with("out") && dir.ancestors().nth(2)?.ends_with("build/ultrapxl-image") {
        dir.ancestors().nth(4)?
    } else {
        dir
    };
    Some(dir.join("raw").join(name))
}

// The optional build links MSVC OpenMP. Limit the team on the calling
// worker only and restore its previous setting on cancellation or failure.
struct Parallel {
    api: Api,
    get: unsafe extern "C" fn() -> i32,
    set: unsafe extern "C" fn(i32),
}

// Leave logical CPUs for rendering and I/O. The larger team also needs
// extra scratch space during demosaic, particularly on X-Trans cameras.
fn team_size(
    cpus: usize,
    previous: i32,
    pixels: u64,
    headroom: impl Fn(u64) -> bool,
) -> Option<i32> {
    // The headroom check multiplies by eight. Scale the scratch allowance
    // with the identified sensor, keeping a floor even for tiny outputs.
    let small = (160 << 20).max((64 << 20) + pixels * 4);
    let large = (256 << 20).max((128 << 20) + pixels * 5);
    let available = previous.min(cpus.min(8) as i32);
    if available < 2 || !headroom(small) {
        return None;
    }
    let wide = cpus >= 12 && available == 8 && headroom(large);
    Some(if wide { 8 } else { available.min(4) })
}

impl Parallel {
    fn load() -> Option<Self> {
        let api = Api::load("libraw-parallel.dll")?;
        // SAFETY: the pinned /openmp build keeps its runtime loaded. Bind
        // the documented omp.h signatures only if both exports exist.
        unsafe {
            let omp = GetModuleHandleW(w!("vcomp140.dll")).ok()?;
            Some(Self {
                api,
                get: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "C" fn() -> i32,
                >(GetProcAddress(omp, s!("omp_get_max_threads"))?),
                set: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "C" fn(i32),
                >(GetProcAddress(omp, s!("omp_set_num_threads"))?),
            })
        }
    }

    fn enter(&'static self, pixels: u64) -> Option<Team> {
        let cpus = std::thread::available_parallelism().ok()?.get();
        // SAFETY: bound above. No process-wide environment overrides.
        let previous = unsafe { (self.get)() };
        let workers = team_size(cpus, previous, pixels, crate::can_open_large)?;
        // SAFETY: positive team size, restored on this thread by Team.
        unsafe { (self.set)(workers) };
        Some(Team {
            runtime: self,
            previous,
        })
    }
}

struct Team {
    runtime: &'static Parallel,
    previous: i32,
}

impl Drop for Team {
    fn drop(&mut self) {
        // SAFETY: the owning context is thread-bound and outlives LibRaw calls.
        unsafe { (self.runtime.set)(self.previous) };
    }
}

unsafe extern "C" fn progress(token: *const Cancellation, _: i32, _: i32, _: i32) -> i32 {
    // SAFETY: the context holds this shared borrow until libraw_close.
    i32::from(!unsafe { &*token }.current())
}

pub(super) struct Context<'a> {
    api: &'static Api,
    data: NonNull<Data>,
    cancel: &'a Cancellation,
    _team: Option<Team>,
}

impl<'a> Context<'a> {
    pub fn open(path: &Path, cancel: &'a Cancellation, develop: bool) -> Option<Self> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        static PARALLEL: OnceLock<Option<Parallel>> = OnceLock::new();
        let parallel = if develop && crate::can_open_large(160 << 20) {
            PARALLEL.get_or_init(Parallel::load).as_ref()
        } else {
            None
        };
        let api = match parallel {
            Some(runtime) => &runtime.api,
            None => API.get_or_init(|| Api::load("libraw.dll")).as_ref()?,
        };
        let path = path.canonicalize().ok()?;
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the unique context owns its handle until close, including on
        // a failed open. Flag 2 disables stderr data-error reports.
        unsafe {
            let data = NonNull::new((api.init)(2))?;
            let mut ctx = Self {
                api,
                data,
                cancel,
                _team: None,
            };
            (api.set_progress_handler)(data.as_ptr(), progress, cancel);
            if (api.open_wfile)(data.as_ptr(), wide.as_ptr()) != 0 || !cancel.current() {
                return None;
            }
            // Identification supplies the sensor dimensions before unpacking.
            // Fall back once to stock LibRaw if this team would be too large.
            if let Some(runtime) = parallel {
                let Some(team) = runtime.enter(ctx.pixels()) else {
                    drop(ctx);
                    return Self::open(&path, cancel, false);
                };
                ctx._team = Some(team);
            }
            Some(ctx)
        }
    }

    pub fn dimensions(&self) -> (u32, u32, i32) {
        // SAFETY: successful identify populated these fields, no active call.
        let d = unsafe { self.data.as_ref() };
        (d.width.into(), d.height.into(), d.flip)
    }

    pub fn pixels(&self) -> u64 {
        // SAFETY: same as dimensions.
        let d = unsafe { self.data.as_ref() };
        (u64::from(d.raw_width) * u64::from(d.raw_height))
            .max(u64::from(d.width) * u64::from(d.height))
    }

    pub fn preview(self) -> Option<Buffer> {
        // SAFETY: this context has been opened and is consumed once.
        if unsafe { (self.api.unpack_thumb)(self.data.as_ptr()) } != 0 {
            return None;
        }
        self.export(self.api.dcraw_make_mem_thumb)
    }

    pub fn develop(self, allow_gpu: bool) -> Result<(Buffer, &'static str), Failure> {
        let api = self.api;
        // Leave 256 MiB additional headroom for the driver and band buffers.
        let gpu = api.gpu.as_ref().filter(|_| {
            allow_gpu
                && self._team.is_some()
                && crate::can_open_large((192 << 20) + self.pixels() * 4)
        });
        if let Some(gpu) = gpu {
            gpu.start();
        }
        let mut backend = "libraw";
        let p = self.data.as_ptr();
        // SAFETY: successful open; process only after unpack and use only
        // documented indices. Match the viewer's sRGB transfer curve.
        unsafe {
            if (api.unpack)(p) != 0 || !self.cancel.current() {
                return Err(Failure::Decode);
            }
            (api.set_gamma)(p, 0, 1.0 / 2.4);
            (api.set_gamma)(p, 1, 12.92);
            let mut wb: [f32; 4] = std::array::from_fn(|i| (api.get_cam_mul)(p, i as i32));
            let valid = |v: &f32| v.is_finite() && *v > 0.;
            if wb[..3].iter().all(valid) {
                if !valid(&wb[3]) {
                    wb[3] = wb[1];
                }
                for (i, v) in wb.into_iter().enumerate() {
                    (api.set_user_mul)(p, i as i32, v);
                }
            }
            if let Some(gpu) = gpu {
                match (gpu.process)(p) {
                    0 => (),
                    1 => backend = "libraw-gpu",
                    2 => return Err(Failure::RetryCpu),
                    _ => return Err(Failure::Decode),
                }
            } else if (api.dcraw_process)(p) != 0 {
                return Err(Failure::Decode);
            }
        }
        self.export(api.dcraw_make_mem_image)
            .map(|b| (b, backend))
            .ok_or(Failure::Decode)
    }

    fn export(&self, make: Export) -> Option<Buffer> {
        if !self.cancel.current() {
            return None;
        }
        let mut status = 0;
        // SAFETY: only called with the matching export after unpack/process.
        let data = NonNull::new(unsafe { make(self.data.as_ptr(), &mut status) })?;
        (status == 0).then_some(Buffer {
            api: self.api,
            data,
        })
    }
}

impl Drop for Context<'_> {
    fn drop(&mut self) {
        // SAFETY: uniquely owned libraw_init allocation.
        unsafe { (self.api.close)(self.data.as_ptr()) }
    }
}

pub(super) struct Buffer {
    api: &'static Api,
    data: NonNull<Header>,
}

impl Buffer {
    fn header(&self) -> &Header {
        // SAFETY: export owns an independent libraw_processed_image_t.
        unsafe { self.data.as_ref() }
    }

    pub fn is_jpeg(&self) -> bool {
        self.header().kind == 1
    }

    pub fn bitmap(&self) -> Option<(u32, u32, usize)> {
        let h = self.header();
        (h.kind == 2 && h.bits == 8 && matches!(h.channels, 1 | 3)).then_some((
            h.width.into(),
            h.height.into(),
            h.channels.into(),
        ))
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the contiguous payload immediately follows the 16-byte
        // header. LibRaw owns the allocation until dcraw_clear_mem.
        unsafe {
            std::slice::from_raw_parts(
                self.data.as_ptr().add(1).cast(),
                self.header().size as usize,
            )
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: only this owner releases the exported image.
        unsafe { (self.api.dcraw_clear_mem)(self.data.as_ptr()) }
    }
}

#[cfg(test)]
#[test]
fn parallel_team_is_bounded_and_restored_if_installed() {
    static RUNTIME: OnceLock<Option<Parallel>> = OnceLock::new();
    let Some(runtime) = RUNTIME.get_or_init(Parallel::load) else {
        return;
    };
    // SAFETY: same loaded runtime and thread throughout this check.
    let size = || unsafe { (runtime.get)() };
    let before = size();
    if let Some(_team) = runtime.enter(10_000_000) {
        let cpus = std::thread::available_parallelism().unwrap().get();
        let ceiling = team_size(cpus, before, 10_000_000, |_| true).unwrap();
        assert!((2..=ceiling).contains(&size()));
    }
    assert_eq!(size(), before);
}

#[test]
fn raw_team_requires_processor_and_memory_headroom() {
    let fits = |available| move |bytes| bytes * 8 <= available;
    assert_eq!(team_size(16, 16, 10_000_000, fits(2 << 30)), Some(8));
    assert_eq!(team_size(16, 16, 30_000_000, fits(2 << 30)), Some(4));
    assert_eq!(team_size(16, 16, 60_000_000, fits(2 << 30)), None);
    assert_eq!(team_size(16, 16, 1, fits((1280 << 20) - 1)), None);
    assert_eq!(team_size(8, 8, 1, |_| true), Some(4));
    assert_eq!(team_size(16, 3, 1, |_| true), Some(3));
    assert_eq!(team_size(16, 16, 1, |_| false), None);
    assert_eq!(team_size(1, 16, 1, |_| true), None);
}
