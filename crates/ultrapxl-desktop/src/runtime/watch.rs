//! One nonrecursive change subscription per active local gallery. Wait on
//! Windows handles while idle and merge bursts from editors before rescanning.
use super::{Event, Order, Revision, files, files::local_revision};
use std::{
    fs,
    os::windows::{
        ffi::OsStrExt,
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    },
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

pub(super) struct Watch(OwnedHandle);
impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the worker retains an independent duplicate until it exits.
        unsafe {
            SetEvent(self.0.as_raw_handle());
        }
    }
}

struct Notification(HANDLE);
impl Drop for Notification {
    fn drop(&mut self) {
        // SAFETY: each subscription is released once, with its own API.
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

// The wait and reset calls run on one worker after ownership transfers.
unsafe impl Send for Notification {}

impl Watch {
    pub(super) fn start(
        path: &Path,
        session: u64,
        notify: impl Fn(Event) + Send + 'static,
    ) -> Option<Self> {
        let dir = path.parent()?;
        if !files::fixed_drive(dir) {
            return None;
        }
        let name: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the directory name is terminated. Both constructors return
        // independently owned handles and have distinct failure sentinels.
        let (source, stop) = unsafe {
            let raw = FindFirstChangeNotificationW(
                name.as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
            );
            if raw == INVALID_HANDLE_VALUE || raw.is_null() {
                return None;
            }
            let source = Notification(raw);
            let event = CreateEventW(ptr::null(), 1, 0, ptr::null());
            if event.is_null() {
                return None;
            }
            (source, OwnedHandle::from_raw_handle(event))
        };
        let signal = stop.try_clone().ok()?;
        thread::Builder::new()
            .name("changes".into())
            .spawn(move || {
                source.wait(signal, || notify(Event::Dirty(session)));
            })
            .ok()?;
        Some(Self(stop))
    }
}

impl Notification {
    fn wait(self, stop: OwnedHandle, notify: impl Fn()) {
        let handles = [stop.as_raw_handle(), self.0];
        let mut since: Option<Instant> = None;
        loop {
            let timeout = if since.is_some() { 175 } else { INFINITE };
            // SAFETY: both handles are owned for this wait and the subscription
            // is rearmed only after Windows signals a change.
            let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
            if result == WAIT_OBJECT_0 + 1 {
                if unsafe { FindNextChangeNotification(self.0) } == 0 {
                    break;
                }
                if since.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(1) {
                    continue;
                }
            } else if result != WAIT_TIMEOUT {
                break;
            }
            since = None;
            notify();
        }
    }
}

pub struct Snapshot {
    pub generation: u64,
    pub files: Vec<PathBuf>,
    pub renamed: Option<PathBuf>,
    pub reload: bool,
    pub unavailable: std::collections::HashSet<PathBuf>,
}

pub(super) fn snapshot(
    generation: u64,
    path: &Path,
    expected: Option<Revision>,
    order: Order,
) -> Option<Snapshot> {
    // Keep the old gallery on disconnect, access failure or a partial listing.
    let mut renamed = None;
    let mut unavailable = std::collections::HashSet::new();
    let missing = match fs::symlink_metadata(path) {
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => return None,
    };
    let files = order.list(path, true, |file, entry| {
        let Ok(m) = entry.metadata() else {
            unavailable.insert(file.to_owned());
            return;
        };
        if !files::available(m.file_attributes()) {
            unavailable.insert(file.to_owned());
        } else if missing
            && renamed.is_none()
            && let Some(old) = expected
            && m.creation_time() == old.created
            && local_revision(file).is_some_and(|new| old.same_file(new))
        {
            renamed = Some(file.to_owned());
        }
    })?;
    // Never follow a newly substituted cloud placeholder automatically.
    let reload = !missing && local_revision(path).is_some_and(|r| Some(r) != expected);
    Some(Snapshot {
        generation,
        files,
        renamed,
        reload,
        unavailable,
    })
}
