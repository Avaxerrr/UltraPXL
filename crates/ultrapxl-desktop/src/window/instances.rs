//! One native viewer per process. A short, profile-scoped startup lock
//! serializes discovery, including simultaneous Explorer launches.
use super::*;
use crate::prefs::{Opening, Reuse};
use std::{
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::{DataExchange::COPYDATASTRUCT, SystemInformation::GetTickCount64, Threading::*},
};

const PROFILE: *const u16 = w!("UltraPXL.Profile.1");
const ROLE: *const u16 = w!("UltraPXL.Media");
const RECENT: *const u16 = w!("UltraPXL.Activated");
const PLAYING: *const u16 = w!("UltraPXL.Video");
const BATCH: *const u16 = w!("UltraPXL.Selection");
const MUSIC: u32 = WM_APP + 80;
const PRESENT: u32 = WM_APP + 81;
const POLICY: u32 = WM_APP + 82;
const MAX_WORDS: usize = 32768;
const OPEN: usize = 0x555001;
const PLAY: usize = OPEN + 1;
const ADD: usize = OPEN + 2;
const BATCH_MS: u64 = 1000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Photo = 1,
    Video,
    Audio,
    Project,
    Empty,
}
fn kind(path: &Path) -> Kind {
    if runtime::audio::supported(path) {
        Kind::Audio
    } else if runtime::video::supported(path) {
        Kind::Video
    } else if crate::editor::is_project(path) {
        Kind::Project
    } else {
        Kind::Photo
    }
}

fn scope() -> usize {
    static ID: OnceLock<usize> = OnceLock::new();
    *ID.get_or_init(|| {
        let mut hash = DefaultHasher::new();
        std::env::current_exe().ok().hash(&mut hash);
        crate::prefs::data_dir().hash(&mut hash);
        hash.finish() as usize | 1
    })
}
fn get(h: HWND, key: *const u16) -> usize {
    // SAFETY: all keys in this module are static, terminated property names.
    unsafe { GetPropW(h, key) as usize }
}
fn mark(h: HWND, key: *const u16, n: usize) {
    unsafe {
        if n == 0 {
            RemovePropW(h, key);
        } else {
            SetPropW(h, key, std::ptr::without_provenance_mut(n));
        }
    }
}
fn clock() -> u64 {
    unsafe { GetTickCount64() }
}
fn peers() -> Vec<HWND> {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> i32 {
        if get(h, PROFILE) == scope() {
            // SAFETY: EnumWindows synchronously calls us with the vector below.
            unsafe { (*(data as *mut Vec<HWND>)).push(h) };
        }
        1
    }
    let mut windows = Vec::new();
    unsafe {
        EnumWindows(Some(collect), (&raw mut windows) as isize);
    }
    windows
}
fn peer_pid(h: HWND) -> Option<u32> {
    // Do not forward paths to a window just because it has our class name.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut bytes = vec![0u16; 32768];
        let mut size = bytes.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, bytes.as_mut_ptr(), &mut size);
        CloseHandle(process);
        (ok != 0 && OsString::from_wide(&bytes[..size as usize]) == std::env::current_exe().ok()?)
            .then_some(pid)
    }
}
pub(super) struct Launch {
    lock: HANDLE,
    pub(super) selection: bool,
    pub(super) play: bool,
}
impl Drop for Launch {
    fn drop(&mut self) {
        if !self.lock.is_null() {
            unsafe {
                ReleaseMutex(self.lock);
                CloseHandle(self.lock);
            }
        }
    }
}
fn mode(kind: Kind, policy: Opening) -> Reuse {
    match kind {
        Kind::Photo => policy.photos,
        Kind::Video => policy.videos,
        Kind::Audio => policy.audio,
        _ => Reuse::New,
    }
}
pub(super) fn launch(paths: &mut Vec<PathBuf>, policy: Opening) -> Option<Launch> {
    let mut action = OPEN;
    let mut force = unsafe { GetAsyncKeyState(VK_SHIFT as i32) < 0 };
    match paths.first().and_then(|p| p.to_str()) {
        Some("--new-window") => {
            force = true;
            paths.remove(0);
        }
        Some("--play") => {
            action = PLAY;
            paths.remove(0);
        }
        Some("--enqueue") => {
            action = ADD;
            paths.remove(0);
        }
        Some("--") => {
            paths.remove(0);
        }
        _ => {}
    }
    for p in paths.iter_mut() {
        if let Ok(abs) = std::path::absolute(&*p) {
            *p = abs;
        }
    }
    if action != OPEN && !paths.iter().all(|p| runtime::audio::song(p)) {
        return None;
    }
    let mut launch = Launch {
        lock: null_mut(),
        selection: action != OPEN,
        play: action == PLAY,
    };
    let Some(first) = paths.first() else {
        return Some(launch);
    };
    let media = kind(first);
    let reuse = if action == ADD {
        Reuse::Same
    } else {
        mode(media, policy)
    };
    if force || media == Kind::Project || (reuse == Reuse::New && action != PLAY) {
        return Some(launch);
    }
    // SAFETY: lock owned by this thread only until the new window is
    // discoverable or an existing one has accepted a complete request.
    unsafe {
        let lock = CreateMutexW(
            null(),
            0,
            wide(format!("Local\\UltraPXL.Start.{:x}", scope())).as_ptr(),
        );
        if lock.is_null() {
            return Some(launch);
        }
        if !matches!(
            WaitForSingleObject(lock, 5000),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        ) {
            CloseHandle(lock);
            return Some(launch);
        }
        launch.lock = lock;
        let mut targets = peers();
        targets.sort_by_key(|&h| std::cmp::Reverse(get(h, RECENT)));
        let content: Vec<u16> = paths
            .iter()
            .flat_map(|path| path.as_os_str().encode_wide().chain([0]))
            .collect();
        if content.len() > MAX_WORDS {
            return Some(launch);
        }
        for h in targets {
            let same = get(h, ROLE) == media as usize;
            let batch = action == PLAY && same && in_batch(h);
            if !(batch || reuse == Reuse::Recent || (reuse == Reuse::Same && same))
                || IsWindowEnabled(h) == 0
            {
                continue;
            }
            let Some(pid) = peer_pid(h) else { continue };
            let sender = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if sender.is_null() {
                break;
            }
            mark(sender, PROFILE, scope());
            let data = COPYDATASTRUCT {
                dwData: action,
                cbData: (content.len() * 2) as u32,
                lpData: content.as_ptr().cast_mut().cast(),
            };
            let mut accepted = 0;
            if policy.focus {
                AllowSetForegroundWindow(pid);
            }
            // Changing the active player and taskbar group can take longer
            // than a second on a busy desktop. Keep the wait bounded and
            // shorter than the discovery lock for concurrent launches.
            let sent = SendMessageTimeoutW(
                h,
                WM_COPYDATA,
                sender as usize,
                (&raw const data) as isize,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                4000,
                &mut accepted,
            );
            DestroyWindow(sender);
            if sent != 0 && accepted == 1 {
                return None;
            }
        }
    }
    Some(launch)
}

fn decode(action: usize, words: &[u16]) -> Option<Vec<PathBuf>> {
    if !matches!(action, OPEN | PLAY | ADD) || words.last() != Some(&0) || words.len() > MAX_WORDS {
        return None;
    }
    let mut paths = Vec::new();
    for word in words[..words.len() - 1].split(|c| *c == 0) {
        let path = PathBuf::from(OsString::from_wide(word));
        if !path.is_absolute()
            || !(runtime::audio::song(&path)
                || action == OPEN
                    && (runtime::audio::supported(&path)
                        || runtime::video::supported(&path)
                        || ultrapxl_image::supported(&path)))
        {
            return None;
        }
        paths.push(path);
    }
    Some(paths)
}
fn in_batch(h: HWND) -> bool {
    let tick = get(h, BATCH) as u64;
    tick != 0 && clock().saturating_sub(tick) < BATCH_MS
}
fn receive(h: HWND, sender: HWND, lp: LPARAM) -> bool {
    // SAFETY: WM_COPYDATA marshals the input buffer until the callback
    // returns. Decode into owned paths and never retain a borrowed pointer.
    let paths;
    let action;
    unsafe {
        if lp == 0
            || IsWindowEnabled(h) == 0
            || get(sender, PROFILE) != scope()
            || peer_pid(sender).is_none()
        {
            return false;
        }
        let data = &*(lp as *const COPYDATASTRUCT);
        action = data.dwData;
        if data.lpData.is_null()
            || data.cbData == 0
            || data.cbData as usize > 2 * MAX_WORDS
            || !data.cbData.is_multiple_of(2)
        {
            return false;
        }
        let words = std::slice::from_raw_parts(data.lpData.cast::<u16>(), data.cbData as usize / 2);
        let Some(files) = decode(action, words) else {
            return false;
        };
        paths = files;
    }
    let append = action == ADD || (action == PLAY && in_batch(h));
    if !with(|a| !append || a.viewer.audio.is_some()) {
        return false;
    }
    let duplicate = action == OPEN
        && paths.len() == 1
        && with(|a| {
            let v = &a.viewer;
            v.error.is_none()
                && v.gallery.current() == Some(paths[0].as_path())
                && (v.video().is_some_and(|s| !s.ended)
                    || v.audio
                        .as_ref()
                        .is_some_and(|p| p.error.is_none() && !p.ended))
        });
    if !duplicate {
        if !append {
            hold::cancel(h);
            slides(h, false);
        }
        if !with(|a| {
            if append {
                let Some(p) = a.viewer.audio.as_mut() else {
                    return false;
                };
                p.enqueue(paths);
            } else if action == PLAY {
                a.viewer.play_selection(paths);
            } else {
                a.viewer.open_queue(paths);
            }
            true
        }) {
            return false;
        }
    }
    update_role(h);
    // A change of media clears the previous selection. Start the new
    // Explorer batch after that reset, just as on a fresh launch.
    mark(h, BATCH, if action == PLAY { clock() as usize } else { 0 });
    unsafe {
        PostMessageW(h, PRESENT, 0, 0);
    }
    true
}

pub(crate) fn set_icon(hwnd: HWND, id: usize) {
    // LR_SHARED owns each resource for the lifetime of the module.
    unsafe {
        for (slot, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let side = GetSystemMetricsForDpi(metric, GetDpiForWindow(hwnd).max(96));
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                std::ptr::without_provenance(id),
                IMAGE_ICON,
                side,
                side,
                LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, slot as usize, icon as isize);
            }
        }
    }
}

pub(crate) fn editor_group(hwnd: HWND, active: bool) {
    taskbar(hwnd, if active { Kind::Project } else { Kind::Empty });
}

// WM_SETICON covers individual windows. Explorer also needs an identity
// and icon for each group when several kinds of media are open together.
fn taskbar(hwnd: HWND, media: Kind) {
    use windows::Win32::{
        Foundation::HWND as Window,
        Storage::EnhancedStorage::{
            PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
            PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
        },
        System::{
            Com::StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
            Variant::VT_LPWSTR,
        },
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    };
    // SAFETY: Called on the STA that owns the live viewer, outside any
    // borrow of App. The property store copies each string before returning.
    unsafe {
        let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(Window(hwnd)) else {
            return;
        };
        let keys = [
            PKEY_AppUserModel_RelaunchCommand,
            PKEY_AppUserModel_RelaunchDisplayNameResource,
            PKEY_AppUserModel_RelaunchIconResource,
            // Set the ID last. Changing it causes the shell to regroup now.
            PKEY_AppUserModel_ID,
        ];
        let group = match media {
            Kind::Audio => Some("Audio"),
            Kind::Video => Some("Video"),
            Kind::Project => Some("Editor"),
            _ => None,
        };
        if let (Some(group), Ok(exe)) = (group, std::env::current_exe()) {
            let values = [
                format!("\"{}\"", exe.display()),
                format!("UltraPXL {group}"),
                format!("{},-{}", exe.display(), media as usize),
                format!("Avaxerrr.UltraPXL.{group}.{:x}", scope()),
            ];
            let applied = keys.iter().zip(values).all(|(key, text)| {
                let mut value = PROPVARIANT::default();
                PropVariantChangeType(
                    &mut value,
                    &PROPVARIANT::from(text.as_str()),
                    PVCHF_DEFAULT,
                    VT_LPWSTR,
                )
                .is_ok()
                    && store.SetValue(key, &value).is_ok()
            });
            if applied {
                return;
            }
        }
        // Restore the default app group on photos and release all window
        // properties on destruction, including any partial update.
        for key in keys {
            let _ = store.SetValue(&key, &PROPVARIANT::default());
        }
    }
}

pub(super) fn update_role(h: HWND) {
    let Some(media) = with(|a| {
        Some(if a.viewer.audio.is_some() {
            Kind::Audio
        } else if a.viewer.video().is_some() {
            Kind::Video
        } else if a.viewer.gallery.is_empty() {
            Kind::Empty
        } else {
            Kind::Photo
        })
    }) else {
        return;
    };
    let previous = get(h, ROLE);
    if previous != media as usize {
        mark(h, ROLE, media as usize);
        mark(h, BATCH, 0);
        set_icon(
            h,
            if media == Kind::Empty {
                1
            } else {
                media as usize
            },
        );
        if matches!(media, Kind::Video | Kind::Audio) || player_group(previous) {
            taskbar(h, media);
        }
    }
    video_changed(h);
}
fn player_group(role: usize) -> bool {
    role == Kind::Audio as usize || role == Kind::Video as usize
}
fn notify(skip: HWND, msg: u32) {
    for h in peers() {
        if h != skip {
            unsafe {
                PostMessageW(h, msg, 0, 0);
            }
        }
    }
}
pub(super) fn policy_changed(h: HWND) {
    notify(h, POLICY);
    music(h);
}
fn music(h: HWND) {
    if !with(|a| a.viewer.audio.is_some()) {
        return;
    }
    let video = peers()
        .into_iter()
        .any(|other| other != h && get(other, PLAYING) != 0);
    with(|a| {
        if let Some(p) = a.viewer.audio.as_mut() {
            p.video_focus(video, a.prefs.opening);
        }
    });
    audio::sync(h);
    repaint(h);
}
pub(super) fn video_changed(h: HWND) {
    let Some((active, done)) = with(|a| {
        let v = &a.viewer;
        Some((
            v.video().is_some_and(|s| s.ready && !s.paused && !s.ended),
            v.error.is_some() || v.video().is_none_or(|s| s.ended),
        ))
    }) else {
        return;
    };
    let was = get(h, PLAYING) != 0;
    let now = !done && (active || was);
    if now != was {
        mark(h, PLAYING, now as usize);
        notify(h, MUSIC);
    }
}
pub(super) fn register(h: HWND, launch: Launch) {
    mark(h, PROFILE, scope());
    mark(h, RECENT, clock() as usize);
    update_role(h);
    if launch.play {
        mark(h, BATCH, clock() as usize);
    }
}
pub(super) fn handle(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_COPYDATA => return Some(receive(h, wp as HWND, lp) as isize),
        PRESENT => {
            refresh(h);
            unsafe {
                let focus = with(|a| a.prefs.opening.focus);
                if IsIconic(h) != 0 {
                    ShowWindow(h, if focus { SW_RESTORE } else { SW_SHOWNOACTIVATE });
                }
                if focus {
                    SetForegroundWindow(h);
                }
            }
        }
        MUSIC => music(h),
        POLICY => {
            let prefs = Opening::load();
            with(|a| a.prefs.opening = prefs);
            music(h);
        }
        WM_ACTIVATE if wp as u16 != WA_INACTIVE as u16 => {
            mark(h, RECENT, clock() as usize);
            return None;
        }
        WM_DESTROY => {
            if player_group(get(h, ROLE)) {
                taskbar(h, Kind::Empty);
            }
            let playing = get(h, PLAYING) != 0;
            for name in [PROFILE, ROLE, RECENT, PLAYING, BATCH] {
                mark(h, name, 0);
            }
            if playing {
                notify(h, MUSIC);
            }
            return None;
        }
        _ => return None,
    }
    Some(0)
}
#[test]
fn taskbar_groups_follow_the_live_window_and_clear_on_return_to_photos() {
    use windows::Win32::{
        Foundation::HWND as Window,
        Storage::EnhancedStorage::{
            PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
            PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    };
    // SAFETY: use a hidden window owned solely by this test's STA.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let h = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_OVERLAPPED,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!h.is_null());
        let store: IPropertyStore = SHGetPropertyStoreForWindow(Window(h)).unwrap();
        let exe = std::env::current_exe().unwrap();
        let get = |key| store.GetValue(&key).unwrap();
        for (kind, name, id) in [(Kind::Audio, "Audio", 3), (Kind::Video, "Video", 2)] {
            taskbar(h, kind);
            assert!(
                get(PKEY_AppUserModel_ID)
                    .to_string()
                    .contains(&format!(".{name}."))
            );
            assert_eq!(
                get(PKEY_AppUserModel_RelaunchIconResource).to_string(),
                format!("{},-{id}", exe.display())
            );
            assert_eq!(
                get(PKEY_AppUserModel_RelaunchDisplayNameResource).to_string(),
                format!("UltraPXL {name}")
            );
            assert_eq!(
                get(PKEY_AppUserModel_RelaunchCommand).to_string(),
                format!("\"{}\"", exe.display())
            );
        }
        taskbar(h, Kind::Photo);
        for key in [
            PKEY_AppUserModel_ID,
            PKEY_AppUserModel_RelaunchIconResource,
            PKEY_AppUserModel_RelaunchDisplayNameResource,
            PKEY_AppUserModel_RelaunchCommand,
        ] {
            assert!(get(key).is_empty());
        }
        drop(store);
        DestroyWindow(h);
        CoUninitialize();
    }
}
#[test]
fn opens_are_scoped_and_validate_every_path() {
    let defaults = Opening::default();
    assert_eq!(mode(Kind::Audio, defaults), Reuse::Same);
    assert_eq!(mode(Kind::Video, defaults), Reuse::Same);
    assert_eq!(mode(Kind::Photo, defaults), Reuse::New);
    assert_eq!(mode(Kind::Project, defaults), Reuse::New);
    let list = wide("C:\\a b\\🎵.flac\0D:\\two.mp3");
    assert_eq!(decode(ADD, &list).unwrap().len(), 2);
    assert!(decode(ADD, &wide("C:\\a.mp3\0relative.mp3")).is_none());
    assert!(decode(ADD, &wide("C:\\a.mp4")).is_none());
    assert!(decode(OPEN, &wide("C:\\a.upxl")).is_none());
    assert!(decode(OPEN, &list[..list.len() - 1]).is_none());
    assert!(decode(OPEN, &[]).is_none());
}
