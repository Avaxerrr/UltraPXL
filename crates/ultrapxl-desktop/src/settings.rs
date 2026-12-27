//! Modal settings editor. All changes stay in a temporary copy until Save.
pub(crate) mod layout;
mod media;
pub(crate) mod paint;
use crate::{
    commands::audio::keys::BINDINGS,
    commands::shortcuts::VIDEO as VIDEO_KEYS,
    commands::shortcuts::{ACTIONS, Chord, Shortcuts, key_label, keys},
    prefs::{BrowseSpeed, Opening, RawMode, Reuse, SLIDE_RANGE, Settings, SortBy},
    shell::{warn, wide},
};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::EM_SETLIMITTEXT, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*,
    },
};

pub(crate) const DARK: i32 = 101;
const TOP: i32 = 102;
const GRID: i32 = 103;
const STRIP: i32 = 104;
const WHEEL: i32 = 105;
const SORT: i32 = 106;
const DESC: i32 = 107;
const SPEED: i32 = 108;
const INTERVAL: i32 = 109;
const ACTION: i32 = 110;
const KEY: i32 = 111;
const CTRL: i32 = 112;
const SHIFT: i32 = 113;
const NOTE: i32 = 114;
const RESET: i32 = 115;
const RAW_PREVIEW: i32 = 116;
const RAW_CACHE: i32 = 124;
const RAW_GPU: i32 = 125;
const RAW_MODE: i32 = 123;
const RAW_MODES: [RawMode; 3] = [RawMode::Efficient, RawMode::Balanced, RawMode::Performance];
const KEEP: i32 = 117;
const LOOP: i32 = 118;
const ZOOM: i32 = 119;
const SYSTEM: i32 = 120;
const MEMORY: i32 = 121;
pub(crate) const CLOSE: i32 = 122;

pub(crate) const GENERAL: i32 = 200;
const PHOTOS: i32 = 201;
pub(crate) const VIDEO: i32 = 202;
pub(crate) const AUDIO: i32 = 203;
const WINDOWS: i32 = 204;
const SHORTCUTS: i32 = 205;
const FILES: i32 = 206;
const ABOUT: i32 = 207;
const OPEN_PHOTO: i32 = 140;
const OPEN_VIDEO: i32 = 141;
const OPEN_AUDIO: i32 = 142;
const PAUSE_MUSIC: i32 = 143;
const RESUME_MUSIC: i32 = 144;
const FRONT: i32 = 145;
const PAGES: [&str; 8] = [
    "General",
    "Photos",
    "Video",
    "Audio",
    "Window behavior",
    "Keyboard shortcuts",
    "File associations",
    "About",
];
const STARTUP: i32 = 130;
const MIXED: i32 = 131;
const STORAGE: i32 = 138;
use crate::editor::project::{self, Storage};
const MODES: [Storage; 3] = [Storage::Manual, Storage::Sidecar, Storage::Library];
const SCOPE: i32 = 132;
const DEFAULTS: i32 = 133;
const UPDATES: i32 = 134;
const LICENSE: i32 = 135;
const FORMAT: i32 = 136;
const TYPES: i32 = 137;
const V_RATE: i32 = 300;
const V_SKIP: i32 = 301;
const V_VOLUME: i32 = 302;
const V_MUTE: i32 = 303;
const DECODER: i32 = 304;
const CAPTION: i32 = 305;
const SIZE: i32 = 306;
const AFTER: i32 = 307;
const MILLI: i32 = 308;
const RESUME: i32 = 309;
const AUTOPLAY: i32 = 310;
const A_RATE: i32 = 400;
const A_SKIP: i32 = 401;
const A_VOLUME: i32 = 402;
const A_MUTE: i32 = 403;
const FADE: i32 = 404;
const REPEAT: i32 = 405;
const GAIN: i32 = 406;
const EQ: i32 = 407;
const SCRUB: i32 = 408;
const AUDIBLE: i32 = 409;
const SPECTRUM: i32 = 410;
const REMEMBER: i32 = 411;
const BAND: i32 = 420;
const LAST_BAND: i32 = 429;
const LISTS: &[i32] = &[
    SORT, SPEED, RAW_MODE, ZOOM, ACTION, KEY, SCOPE, STARTUP, DECODER, CAPTION, AFTER, FADE,
    REPEAT, GAIN, EQ, SCRUB, FORMAT, STORAGE, OPEN_PHOTO, OPEN_VIDEO, OPEN_AUDIO,
];
fn is_edit(id: i32) -> bool {
    matches!(
        id,
        INTERVAL | V_RATE | V_SKIP | V_VOLUME | A_RATE | A_SKIP | A_VOLUME | SIZE | BAND
            ..=LAST_BAND
    )
}
fn section(id: i32) -> Option<i32> {
    Some(match id {
        DARK | TOP | SYSTEM | STARTUP | MIXED | MEMORY | STORAGE => GENERAL,
        GRID | STRIP | WHEEL | SORT | DESC | SPEED | INTERVAL | RAW_PREVIEW | RAW_CACHE
        | RAW_GPU | RAW_MODE | KEEP | LOOP | ZOOM => PHOTOS,
        V_RATE..=AUTOPLAY => VIDEO,
        A_RATE..=LAST_BAND => AUDIO,
        SCOPE | KEY | ACTION | CTRL | SHIFT => SHORTCUTS,
        DEFAULTS | FORMAT | TYPES => FILES,
        UPDATES | LICENSE => ABOUT,
        OPEN_PHOTO..=FRONT => WINDOWS,
        1200..=1207 => id - 1000, // Page labels
        _ => return None,
    })
}

struct Draft {
    settings: Settings,
    initial: i32,
}
pub fn show(owner: HWND, settings: Settings, initial: i32) -> Option<Settings> {
    let mut edit = Draft { settings, initial };
    let _drawing = paint::Smoothing::start();
    let template = layout::dialog();
    // SAFETY: the DWORD-aligned template and the editable copy outlive this
    // synchronous native dialog. Only this thread uses the pointer.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template.as_ptr().cast(),
            owner,
            Some(callback),
            (&raw mut edit) as isize,
        )
    };
    if result == -1 {
        warn(owner, "Couldn't open the settings window.");
    }
    (result == IDOK as isize).then_some(edit.settings)
}

fn check(hwnd: HWND, id: i32, value: bool) {
    // SAFETY: synchronous checkbox message with no pointer arguments.
    unsafe {
        SendDlgItemMessageW(hwnd, id, BM_SETCHECK, usize::from(value), 0);
    }
}
fn checked(hwnd: HWND, id: i32) -> bool {
    // SAFETY: queries a checkbox in this dialog on the UI thread.
    unsafe { SendDlgItemMessageW(hwnd, id, BM_GETCHECK, 0, 0) == 1 }
}
fn choose(hwnd: HWND, id: i32, index: usize) {
    // SAFETY: native combo box validates the index.
    unsafe {
        SendDlgItemMessageW(hwnd, id, CB_SETCURSEL, index, 0);
    }
}
fn index(hwnd: HWND, id: i32) -> usize {
    // SAFETY: query only. A missing selection wraps to usize::MAX, which
    // is rejected by get() before any indexing.
    unsafe { SendDlgItemMessageW(hwnd, id, CB_GETCURSEL, 0, 0) as usize }
}
fn add(hwnd: HWND, id: i32, text: &str) {
    // SAFETY: the combo box copies the terminated text during the call.
    unsafe {
        SendDlgItemMessageW(hwnd, id, CB_ADDSTRING, 0, wide(text).as_ptr() as isize);
    }
}

fn current(h: HWND) -> i32 {
    (GENERAL..=ABOUT)
        .find(|&id| checked(h, id))
        .unwrap_or(GENERAL)
}
fn page(h: HWND, selected: i32) {
    // SAFETY: all controls are direct children. Show/hide only changes
    // visibility, keeping edits and tab order intact across navigation.
    unsafe {
        for id in GENERAL..=ABOUT {
            check(h, id, id == selected)
        }
        let mut child = GetWindow(h, GW_CHILD);
        while !child.is_null() {
            let id = GetDlgCtrlID(child);
            if let Some(owner) = section(id) {
                ShowWindow(
                    child,
                    if owner == selected {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        ShowWindow(
            GetDlgItem(h, RESET),
            if selected <= SHORTCUTS {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        SetDlgItemTextW(
            h,
            RESET,
            wide(if selected == SHORTCUTS {
                "&Reset shortcuts"
            } else {
                "&Reset section"
            })
            .as_ptr(),
        );
    }
    note(h, None);
    paint::refresh(h);
}
fn formats(h: HWND) {
    let types = match index(h, FORMAT) {
        0 => ultrapxl_image::EXTENSIONS,
        1 => ultrapxl_image::RAW_EXTENSIONS,
        2 => crate::runtime::video::EXTENSIONS,
        _ => crate::runtime::audio::EXTENSIONS,
    };
    let text = types
        .iter()
        .map(|ext| format!(".{ext}"))
        .collect::<Vec<_>>()
        .join("   ");
    // SAFETY: the static label copies the text synchronously.
    unsafe {
        SetDlgItemTextW(h, TYPES, wide(text).as_ptr());
    }
}
fn load(hwnd: HWND, s: Settings) {
    general(hwnd, s);
    for id in OPEN_PHOTO..=OPEN_AUDIO {
        for label in [
            "New window",
            "Reuse same media type",
            "Reuse most recent window",
        ] {
            add(hwnd, id, label);
        }
    }
    opening(hwnd, s.opening);
    for label in ["Restore last window", "Centered window", "Maximized"] {
        add(hwnd, STARTUP, label)
    }
    choose(hwnd, STARTUP, s.startup as usize);
    for label in [
        "Manual save",
        "Auto · Beside original",
        "Auto · Local library",
    ] {
        add(hwnd, STORAGE, label)
    }
    choose(hwnd, STORAGE, project::storage() as usize);
    for label in ["Photos", "Camera RAW", "Video", "Audio and playlists"] {
        add(hwnd, FORMAT, label)
    }
    choose(hwnd, FORMAT, 0);
    formats(hwnd);
    media::init(hwnd, &s);
    for label in ["Photos and viewer", "Video", "Audio"] {
        add(hwnd, SCOPE, label)
    }
    choose(hwnd, SCOPE, 0);
    for code in keys() {
        add(hwnd, KEY, &key_label(code))
    }
    actions(hwnd, &s);
    photos(hwnd, s);
}
fn opening(h: HWND, s: Opening) {
    choose(h, OPEN_PHOTO, s.photos as usize);
    choose(h, OPEN_VIDEO, s.videos as usize);
    choose(h, OPEN_AUDIO, s.audio as usize);
    check(h, PAUSE_MUSIC, s.pause);
    check(h, RESUME_MUSIC, s.resume);
    check(h, FRONT, s.focus);
    unsafe {
        EnableWindow(GetDlgItem(h, RESUME_MUSIC), s.pause as i32);
    }
}
fn general(h: HWND, s: Settings) {
    check(h, DARK, s.dark);
    check(h, TOP, s.topmost);
    check(h, SYSTEM, s.follow_theme);
    check(h, MEMORY, s.show_memory);
    check(h, MIXED, s.listening.mixed);
    choose(h, STARTUP, s.startup as usize);
}
fn photos(hwnd: HWND, s: Settings) {
    for id in [ZOOM, SORT, SPEED, RAW_MODE] {
        // SAFETY: the native list owns its copied strings.
        unsafe {
            SendDlgItemMessageW(hwnd, id, CB_RESETCONTENT, 0, 0);
        }
    }
    check(hwnd, GRID, s.checkerboard);
    check(hwnd, STRIP, s.thumbnails);
    check(hwnd, WHEEL, s.wheel);
    check(hwnd, RAW_PREVIEW, s.raw_preview);
    check(hwnd, RAW_CACHE, s.raw_cache);
    check(hwnd, RAW_GPU, s.raw_gpu);
    for (i, label) in [
        "Efficient (on demand)",
        "Balanced (1 ahead)",
        "Performance (up to 4 ahead)",
    ]
    .into_iter()
    .enumerate()
    {
        add(hwnd, RAW_MODE, label);
        if s.raw_mode == RAW_MODES[i] {
            choose(hwnd, RAW_MODE, i);
        }
    }
    check(hwnd, DESC, s.descending);
    check(hwnd, KEEP, s.keep_zoom);
    check(hwnd, LOOP, s.loop_slides);
    for (i, value) in [10, 20, 40].into_iter().enumerate() {
        add(hwnd, ZOOM, &format!("{value}%"));
        if value == s.zoom_percent {
            choose(hwnd, ZOOM, i);
        }
    }
    for (i, mode) in SortBy::ALL.into_iter().enumerate() {
        add(hwnd, SORT, mode.label());
        if mode == s.sort {
            choose(hwnd, SORT, i);
        }
    }
    for (i, (speed, name)) in BrowseSpeed::ALL
        .into_iter()
        .zip(["Fast", "Medium", "Slow"])
        .enumerate()
    {
        add(
            hwnd,
            SPEED,
            &format!("{name} ({} ms)", speed.interval().as_millis()),
        );
        if speed == s.speed {
            choose(hwnd, SPEED, i);
        }
    }
    // SAFETY: numeric input, no pointers cross the message boundary.
    unsafe {
        SendDlgItemMessageW(hwnd, INTERVAL, EM_SETLIMITTEXT, 6, 0);
        SetDlgItemInt(hwnd, INTERVAL, s.slide_ms, 0);
    }
}

fn actions(h: HWND, s: &Settings) {
    // SAFETY: no owner data is retained by the dropdown.
    unsafe {
        SendDlgItemMessageW(h, ACTION, CB_RESETCONTENT, 0, 0);
    }
    match index(h, SCOPE) {
        1 => {
            for (_, name, _) in VIDEO_KEYS {
                add(h, ACTION, name)
            }
        }
        2 => {
            for a in BINDINGS {
                add(h, ACTION, a.name.trim_start_matches("Audio "))
            }
        }
        _ => {
            for a in ACTIONS {
                add(h, ACTION, a.name)
            }
        }
    }
    choose(h, ACTION, 0);
    show_chord(h, s);
}
fn binding(h: HWND, s: &mut Settings) -> Option<&mut Chord> {
    let set: &mut [Chord] = match index(h, SCOPE) {
        1 => &mut s.video_keys.0,
        2 => &mut s.listening.keys.0,
        _ => &mut s.shortcuts.0,
    };
    set.get_mut(index(h, ACTION))
}
fn show_chord(hwnd: HWND, s: &Settings) {
    let mut copy = *s;
    if let Some(c) = binding(hwnd, &mut copy) {
        choose(hwnd, KEY, keys().position(|k| k == c.key).unwrap_or(0));
        check(hwnd, CTRL, c.ctrl);
        check(hwnd, SHIFT, c.shift);
    }
}

fn update_chord(hwnd: HWND, s: &mut Settings) {
    let Some(slot) = binding(hwnd, s) else {
        return;
    };
    let key = keys().nth(index(hwnd, KEY)).unwrap_or(0);
    *slot = Chord {
        key,
        ctrl: key != 0 && checked(hwnd, CTRL),
        shift: key != 0 && checked(hwnd, SHIFT),
    };
    if key == 0 {
        check(hwnd, CTRL, false);
        check(hwnd, SHIFT, false);
    }
}

fn conflict(s: &Settings) -> Option<String> {
    s.shortcuts
        .conflict()
        .or_else(|| s.video_keys.conflict(&s.shortcuts))
        .or_else(|| s.listening.keys.conflict())
}

fn status(hwnd: HWND, s: &Settings) {
    note(hwnd, conflict(s).as_deref());
}

fn note(hwnd: HWND, error: Option<&str>) {
    let text = error.unwrap_or(match current(hwnd) {
        AUDIO => "Disabling resume clears saved audio positions.",
        SHORTCUTS => "Choose None to clear a shortcut.",
        FILES => "Windows manages default applications.",
        ABOUT => "",
        _ => "Save applies changes to all sections.",
    });
    // SAFETY: the static label stores only a flag for its warning color.
    // SetDlgItemTextW copies the UTF-16 text synchronously.
    unsafe {
        SetWindowLongPtrW(
            GetDlgItem(hwnd, NOTE),
            GWLP_USERDATA,
            error.is_some() as isize,
        );
        SetDlgItemTextW(hwnd, NOTE, wide(text).as_ptr());
    }
}

fn collect(hwnd: HWND, mut s: Settings) -> Result<Settings, (i32, String)> {
    if let Some(conflict) = conflict(&s) {
        return Err((KEY, conflict));
    }
    let mut text = [0; 16];
    // SAFETY: the buffer has space for the edit's six digits and terminator.
    let len = unsafe { GetDlgItemTextW(hwnd, INTERVAL, text.as_mut_ptr(), text.len() as i32) };
    let slide_ms = String::from_utf16_lossy(&text[..len as usize])
        .parse::<u32>()
        .ok()
        .filter(|n| SLIDE_RANGE.contains(n))
        .ok_or_else(|| {
            (
                INTERVAL,
                "Enter a slideshow interval between 250 and 600000 milliseconds.".into(),
            )
        })?;
    media::collect(hwnd, &mut s)?;
    let mode = |id| match index(hwnd, id) {
        1 => Reuse::Same,
        2 => Reuse::Recent,
        _ => Reuse::New,
    };
    s.opening = Opening {
        photos: mode(OPEN_PHOTO),
        videos: mode(OPEN_VIDEO),
        audio: mode(OPEN_AUDIO),
        pause: checked(hwnd, PAUSE_MUSIC),
        resume: checked(hwnd, RESUME_MUSIC),
        focus: checked(hwnd, FRONT),
    };
    Ok(Settings {
        startup: match index(hwnd, STARTUP) {
            1 => crate::prefs::Startup::Center,
            2 => crate::prefs::Startup::Maximized,
            _ => Default::default(),
        },
        dark: if checked(hwnd, SYSTEM) {
            crate::prefs::system_dark()
        } else {
            checked(hwnd, DARK)
        },
        follow_theme: checked(hwnd, SYSTEM),
        keep_zoom: checked(hwnd, KEEP),
        loop_slides: checked(hwnd, LOOP),
        zoom_percent: [10, 20, 40].get(index(hwnd, ZOOM)).copied().unwrap_or(20),
        topmost: checked(hwnd, TOP),
        checkerboard: checked(hwnd, GRID),
        thumbnails: checked(hwnd, STRIP),
        show_memory: checked(hwnd, MEMORY),
        wheel: checked(hwnd, WHEEL),
        raw_preview: checked(hwnd, RAW_PREVIEW),
        raw_cache: checked(hwnd, RAW_CACHE),
        raw_gpu: checked(hwnd, RAW_GPU),
        raw_mode: *RAW_MODES
            .get(index(hwnd, RAW_MODE))
            .ok_or_else(|| (RAW_MODE, "Choose a RAW browsing mode.".into()))?,
        descending: checked(hwnd, DESC),
        sort: *SortBy::ALL
            .get(index(hwnd, SORT))
            .ok_or_else(|| (SORT, "Choose a sorting mode.".into()))?,
        speed: *BrowseSpeed::ALL
            .get(index(hwnd, SPEED))
            .ok_or_else(|| (SPEED, "Choose a browsing speed.".into()))?,
        slide_ms,
        ..s
    })
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: WM_INITDIALOG supplies the pointer from show(). Only copy the
    // value across Win32 calls, so reentrant notifications cannot alias &mut.
    unsafe {
        if msg == WM_INITDIALOG {
            let draft = &*(lp as *const Draft);
            load(hwnd, draft.settings);
            paint::init(hwnd);
            page(hwnd, draft.initial);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            return 1;
        }
        if msg != WM_COMMAND {
            return paint::dialog(hwnd, msg, wp, lp);
        }
        let edit = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Draft;
        if edit.is_null() {
            return 0;
        }
        let mut s = (*edit).settings;
        let id = wp as u16 as i32;
        match (id, (wp >> 16) as u32) {
            (IDOK, 0) => match collect(hwnd, s) {
                Ok(new) => {
                    let mode = MODES.get(index(hwnd, STORAGE)).copied().unwrap_or_default();
                    if mode != project::storage()
                        && let Err(e) = project::set_storage(mode)
                    {
                        page(hwnd, GENERAL);
                        note(hwnd, Some(&e));
                        return 1;
                    }
                    if new.opening != s.opening && new.opening.save().is_err() {
                        page(hwnd, WINDOWS);
                        note(hwnd, Some("Could not save window behavior."));
                        return 1;
                    }
                    (*edit).settings = new;
                    EndDialog(hwnd, IDOK as isize);
                }
                Err((field, error)) => {
                    if let Some(target) = section(field) {
                        page(hwnd, target);
                    }
                    if field == KEY {
                        let scope = if s.shortcuts.conflict().is_some() {
                            0
                        } else if s.video_keys.conflict(&s.shortcuts).is_some() {
                            1
                        } else {
                            2
                        };
                        if scope != index(hwnd, SCOPE) {
                            choose(hwnd, SCOPE, scope);
                            actions(hwnd, &s);
                        }
                    }
                    note(hwnd, Some(&error));
                    SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, field) as usize, 1);
                }
            },
            (IDCANCEL | CLOSE, 0) => {
                EndDialog(hwnd, IDCANCEL as isize);
            }
            (DARK, 0) => {
                check(hwnd, SYSTEM, false);
                paint::refresh(hwnd);
            }
            (SYSTEM, 0) => {
                // Leaving system mode keeps the current palette. The switch
                // repaints itself even when the rest of the dialog stays put.
                if checked(hwnd, SYSTEM) {
                    let dark = crate::prefs::system_dark();
                    if checked(hwnd, DARK) != dark {
                        check(hwnd, DARK, dark);
                        paint::refresh(hwnd);
                    }
                }
            }
            (GENERAL..=ABOUT, 0) => page(hwnd, id),
            (DEFAULTS, 0) => crate::shell::default_apps(hwnd),
            (UPDATES, 0) => crate::commands::show_about(hwnd, checked(hwnd, DARK)),
            (LICENSE, 0) => {
                let text = concat!(
                    include_str!("../../../LICENSE"),
                    "\nOptional runtimes\nSee the video folder for mpv notices and the raw folder for LibRaw notices. Packaged dependency notices are in THIRD-PARTY.txt."
                );
                MessageBoxW(
                    hwnd,
                    wide(text).as_ptr(),
                    wide("UltraPXL licenses").as_ptr(),
                    MB_OK,
                );
            }
            (FORMAT, CBN_SELCHANGE) => formats(hwnd),
            (EQ, CBN_SELCHANGE) => media::select_preset(hwnd, &s.listening),
            (SCRUB, CBN_SELCHANGE) => media::enable_preview(hwnd),
            (SCOPE, CBN_SELCHANGE) => {
                actions(hwnd, &s);
                status(hwnd, &s);
            }
            (_, EN_SETFOCUS | EN_KILLFOCUS) if is_edit(id) => paint::redraw_edit(hwnd, id),
            (_, EN_CHANGE) if is_edit(id) => {
                if (BAND..=LAST_BAND).contains(&id) {
                    media::match_preset(hwnd, &s.listening)
                }
                status(hwnd, &s)
            }
            (_, CBN_CLOSEUP) if LISTS.contains(&id) => {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
            }
            (ACTION, CBN_SELCHANGE) => show_chord(hwnd, &s),
            (KEY, CBN_SELCHANGE) | (CTRL | SHIFT, 0) => {
                update_chord(hwnd, &mut s);
                (*edit).settings = s;
                status(hwnd, &s);
            }
            (PAUSE_MUSIC, 0) => {
                EnableWindow(
                    GetDlgItem(hwnd, RESUME_MUSIC),
                    checked(hwnd, PAUSE_MUSIC) as i32,
                );
                paint::refresh(hwnd);
            }
            (RESET, 0) => {
                let defaults = Settings::parse("", crate::prefs::system_dark());
                match current(hwnd) {
                    GENERAL => {
                        general(hwnd, defaults);
                        choose(hwnd, STORAGE, 0);
                        paint::refresh(hwnd);
                    }
                    WINDOWS => opening(hwnd, defaults.opening),
                    PHOTOS => photos(hwnd, defaults),
                    VIDEO => media::video(hwnd, defaults.playback),
                    AUDIO => media::audio(hwnd, &s.listening, defaults.listening),
                    SHORTCUTS => {
                        match index(hwnd, SCOPE) {
                            1 => s.video_keys = Default::default(),
                            2 => s.listening.keys = Default::default(),
                            _ => s.shortcuts = Shortcuts::default(),
                        }
                        (*edit).settings = s;
                        show_chord(hwnd, &s);
                    }
                    _ => {}
                }
                status(hwnd, &s);
            }
            _ => return 0,
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows Settings briefly to read pixels between native messages"]
    fn switches_defer_native_drawing_until_custom_paint() {
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
        let _drawing = paint::Smoothing::start();
        let template = layout::dialog();
        let mut edit = Draft {
            settings: Settings::parse("", crate::prefs::system_dark()),
            initial: GENERAL,
        };
        edit.settings.follow_theme = false;
        // SAFETY: the test owns this modeless dialog and all messages are
        // synchronous. Read the live surface before the next WM_PAINT.
        unsafe {
            let hwnd = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                template.as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw mut edit) as isize,
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            paint::refresh(hwnd);
            let switch = GetDlgItem(hwnd, SYSTEM);
            let sample = || {
                let mut r = RECT::default();
                GetClientRect(switch, &mut r);
                let dc = GetWindowDC(switch);
                let pixel = GetPixel(dc, 3, r.bottom / 2);
                ReleaseDC(switch, dc);
                pixel
            };
            let before = sample();
            assert_ne!(before, u32::MAX);
            SendMessageW(switch, WM_LBUTTONDOWN, 1, 0x000a000a);
            assert_eq!(sample(), before, "pressed checkbox painted over the switch");
            SendMessageW(switch, WM_LBUTTONUP, 0, 0x000a000a);
            assert!(checked(hwnd, SYSTEM));
            assert_eq!(sample(), before, "checkmark painted before WM_PAINT");
            assert_ne!(IsWindowVisible(switch), 0);
            assert_eq!(
                GetUpdateRect(GetDlgItem(hwnd, KEY), std::ptr::null_mut(), 0),
                0
            );
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn playback_pages_validate_together_and_reset_independently() {
        use windows_sys::Win32::{Foundation::RECT, UI::Input::KeyboardAndMouse::IsWindowEnabled};
        let mut edit = Draft {
            settings: Settings::parse("startup=center\nvideo_key.play=Y", true),
            initial: AUDIO,
        };
        edit.settings.listening.bands[0] = 4;
        assert!(edit.settings.listening.save_preset(0, Some("My preset")));
        let template = layout::dialog();
        // SAFETY: the hidden dialog and its controls live only for the test.
        unsafe {
            let h = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                template.as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw mut edit) as isize,
            );
            assert!(!h.is_null());
            assert_eq!(current(h), AUDIO);
            for selected in GENERAL..=ABOUT {
                page(h, selected);
                let mut seen: Vec<(i32, RECT)> = vec![];
                let mut child = GetWindow(h, GW_CHILD);
                while !child.is_null() {
                    let id = GetDlgCtrlID(child);
                    if let Some(owner) = section(id) {
                        let visible = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0;
                        assert_eq!(visible, selected == owner, "page {selected} control {id}");
                        if visible {
                            let mut r = RECT::default();
                            GetWindowRect(child, &mut r);
                            for (other, b) in &seen {
                                assert!(
                                    r.left >= b.right
                                        || r.right <= b.left
                                        || r.top >= b.bottom
                                        || r.bottom <= b.top,
                                    "controls {id} and {other} overlap on page {selected}"
                                );
                            }
                            seen.push((id, r));
                        }
                    }
                    child = GetWindow(child, GW_HWNDNEXT);
                }
                assert!(!seen.is_empty());
            }
            assert_eq!(index(h, STARTUP), 1);
            assert_eq!(index(h, OPEN_PHOTO), 0);
            assert_eq!(index(h, OPEN_VIDEO), 1);
            assert_eq!(index(h, OPEN_AUDIO), 1);
            choose(h, OPEN_AUDIO, 2);
            check(h, FRONT, false);
            let policy = collect(h, edit.settings).unwrap().opening;
            assert_eq!(policy.audio, Reuse::Recent);
            assert!(!policy.focus);
            check(h, MIXED, true);
            check(h, AUTOPLAY, false);
            SetDlgItemTextW(h, V_RATE, wide("1,25").as_ptr());
            SetDlgItemInt(h, V_SKIP, 1000, 0);
            SendMessageW(h, WM_COMMAND, IDOK as usize, 0);
            assert_eq!(current(h), VIDEO);
            SetDlgItemInt(h, V_SKIP, 14, 0);
            choose(h, FADE, 6);
            choose(h, SCRUB, 3);
            media::enable_preview(h);
            assert_eq!(IsWindowEnabled(GetDlgItem(h, AUDIBLE)), 0);
            SetDlgItemInt(h, BAND, 13, 0);
            assert!(matches!(collect(h, edit.settings), Err((BAND, _))));
            SetDlgItemTextW(h, BAND, wide("-7").as_ptr());
            let s = collect(h, edit.settings).unwrap();
            assert_eq!(
                (s.playback.rate, s.playback.skip, s.playback.autoplay),
                (125, 14, false)
            );
            assert_eq!(
                (s.listening.bands[0], s.listening.fade, s.listening.scrub_ms),
                (-7, 6, 0)
            );
            page(h, AUDIO);
            SendMessageW(h, WM_COMMAND, RESET as usize, 0);
            let reset = collect(h, edit.settings).unwrap();
            assert_eq!(s.playback, reset.playback);
            assert_eq!(reset.listening.scrub_ms, 90);
            assert_eq!(reset.listening.bands, [0; 10]);
            assert!(reset.listening.mixed);
            assert_eq!(reset.listening.presets().flatten().next().unwrap().1[0], 4);
            assert_ne!(IsWindowEnabled(GetDlgItem(h, AUDIBLE)), 0);
            assert_eq!(reset.video_keys, edit.settings.video_keys);
            DestroyWindow(h);
        }
    }

    #[test]
    fn hidden_dialog_round_trips_controls_and_rejects_invalid_input() {
        let template = layout::dialog();
        let mut edit = Draft {
            settings: Settings::parse("", true),
            initial: GENERAL,
        };
        // SAFETY: create the same template as the modal editor without
        // showing it, then destroy it before the stack copy goes away.
        unsafe {
            let hwnd = CreateDialogIndirectParamW(
                GetModuleHandleW(null()),
                template.as_ptr().cast(),
                std::ptr::null_mut(),
                Some(callback),
                (&raw mut edit) as isize,
            );
            assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
            assert_eq!(IsWindowVisible(hwnd), 0);
            let dialog_font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
            for control in [DARK, SORT, INTERVAL, IDOK] {
                assert_eq!(
                    SendDlgItemMessageW(hwnd, control, WM_GETFONT, 0, 0),
                    dialog_font
                );
            }
            let tab_order = [
                SYSTEM, DARK, TOP, MEMORY, STARTUP, MIXED, STORAGE, RESET, IDOK, IDCANCEL, GENERAL,
            ];
            for pair in tab_order.windows(2) {
                let start = GetDlgItem(hwnd, pair[0]);
                let end = GetDlgItem(hwnd, pair[1]);
                assert!(!start.is_null() && !end.is_null());
                assert_eq!(GetNextDlgTabItem(hwnd, start, 0), end);
                assert_eq!(GetNextDlgTabItem(hwnd, end, 1), start);
            }
            assert!(checked(hwnd, DARK));
            let mut origin = windows_sys::Win32::Foundation::POINT { x: 10, y: 10 };
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut origin);
            let hit = SendMessageW(
                hwnd,
                WM_NCHITTEST,
                0,
                ((origin.y as isize) << 16) | origin.x as u16 as isize,
            );
            assert_eq!(hit, HTCAPTION as isize);
            assert!(!GetDlgItem(hwnd, CLOSE).is_null());
            check(hwnd, DARK, false);
            SendMessageW(hwnd, WM_COMMAND, DARK as usize, 0);
            assert!(!checked(hwnd, SYSTEM));
            assert!(!collect(hwnd, edit.settings).unwrap().dark);
            assert!(edit.settings.dark); // A preview never applies settings before Save.
            assert_ne!(
                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_COMPOSITED,
                0
            );
            let system = crate::prefs::system_dark();
            check(hwnd, DARK, !system);
            for follow in [true, false] {
                check(hwnd, SYSTEM, follow);
                SendMessageW(hwnd, WM_COMMAND, SYSTEM as usize, 0);
                assert_eq!(checked(hwnd, DARK), system);
                let pending = collect(hwnd, edit.settings).unwrap();
                assert_eq!(pending.follow_theme, follow);
                assert_eq!(pending.dark, system);
            }
            check(hwnd, DARK, true);
            SendMessageW(hwnd, WM_COMMAND, DARK as usize, 0);
            assert_eq!(index(hwnd, SPEED), 0);
            page(hwnd, PHOTOS);
            check(hwnd, GRID, true);
            check(hwnd, STRIP, true);
            check(hwnd, MEMORY, true);
            assert!(checked(hwnd, RAW_PREVIEW));
            assert!(!checked(hwnd, RAW_CACHE));
            check(hwnd, RAW_CACHE, true);
            assert!(!checked(hwnd, RAW_GPU));
            check(hwnd, RAW_GPU, true);
            check(hwnd, RAW_PREVIEW, false);
            assert_eq!(index(hwnd, RAW_MODE), 2);
            choose(hwnd, RAW_MODE, 1);
            check(hwnd, DESC, true);
            choose(hwnd, SORT, 3);
            choose(hwnd, SPEED, 2);
            choose(hwnd, ZOOM, 2);
            check(hwnd, KEEP, true);
            check(hwnd, LOOP, true);
            SetDlgItemInt(hwnd, INTERVAL, 2, 0);
            assert!(matches!(collect(hwnd, edit.settings), Err((INTERVAL, _))));
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            let invalid = || GetWindowLongPtrW(GetDlgItem(hwnd, NOTE), GWLP_USERDATA) != 0;
            assert!(invalid());
            SetDlgItemInt(hwnd, INTERVAL, 750, 0);
            assert!(!invalid());
            page(hwnd, SHORTCUTS);
            let select = |key| {
                choose(hwnd, KEY, keys().position(|k| k == key).unwrap());
                SendMessageW(
                    hwnd,
                    WM_COMMAND,
                    KEY as usize | ((CBN_SELCHANGE as usize) << 16),
                    0,
                );
            };
            select(b'C' as u16); // Ctrl+C already copies.
            assert!(matches!(collect(hwnd, edit.settings), Err((KEY, _))));
            assert!(invalid());
            select(b'Z' as u16);
            assert!(!invalid());
            let s = collect(hwnd, edit.settings).unwrap();
            assert_eq!(s.slide_ms, 750);
            assert_eq!(s.zoom_percent, 40);
            assert!(s.keep_zoom && s.loop_slides);
            assert_eq!(s.speed, BrowseSpeed::Slow);
            assert_eq!(s.raw_mode, RawMode::Balanced);
            assert!(s.raw_cache && s.raw_gpu);
            assert_eq!(s.sort, SortBy::Type);
            assert!(s.show_memory);
            assert!(s.descending && s.thumbnails && s.checkerboard && !s.raw_preview);
            assert_ne!(s.shortcuts, Shortcuts::default());
            choose(hwnd, SCOPE, 2);
            actions(hwnd, &edit.settings);
            choose(hwnd, ACTION, 0); // Audio play / pause
            SendMessageW(
                hwnd,
                WM_COMMAND,
                ACTION as usize | ((CBN_SELCHANGE as usize) << 16),
                0,
            );
            assert_eq!(keys().nth(index(hwnd, KEY)), Some(b'K' as u16));
            select(b'N' as u16);
            assert!(matches!(collect(hwnd, edit.settings), Err((KEY, _))));
            select(b'C' as u16); // Photo binding has its own context.
            assert_eq!(
                collect(hwnd, edit.settings).unwrap().listening.keys.lookup(
                    b'C' as u16,
                    false,
                    false
                ),
                Some(crate::commands::audio::Action::Toggle)
            );
            SendMessageW(hwnd, WM_COMMAND, RESET as usize, 0);
            assert_ne!(edit.settings.shortcuts, Shortcuts::default());
            choose(hwnd, SCOPE, 0);
            actions(hwnd, &edit.settings);
            SendMessageW(hwnd, WM_COMMAND, RESET as usize, 0);
            assert_eq!(edit.settings.shortcuts, Shortcuts::default());
            assert_eq!(edit.settings.listening.keys, Default::default());
            DestroyWindow(hwnd);
        }
    }
}
