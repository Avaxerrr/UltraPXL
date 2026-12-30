//! Modal settings editor. All changes stay in a temporary copy until Save.
mod equalizer;
mod help;
pub(crate) mod layout;
mod media;
pub(crate) mod paint;
use crate::{
    commands::audio::keys::BINDINGS,
    commands::shortcuts::VIDEO as VIDEO_KEYS,
    commands::shortcuts::{ACTIONS, Chord, Shortcuts, keys},
    prefs::{BrowseSpeed, Opening, RawMode, Reuse, SLIDE_RANGE, Settings, SortBy},
    shell::{warn, wide},
};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::EM_SETLIMITTEXT,
        Input::KeyboardAndMouse::EnableWindow,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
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
const CLEAR_KEY: i32 = 112;
const NOTE: i32 = 114;
const RESET: i32 = 115;
const RAW_PREVIEW: i32 = 116;
const RAW_CACHE: i32 = 124;
const RAW_GPU: i32 = 125;
const RAW_MODE: i32 = 123;
const MODE_NAMES: [&str; 3] = ["Efficient", "Balanced", "Performance"];
const RAW_MODES: [RawMode; 3] = [RawMode::Efficient, RawMode::Balanced, RawMode::Performance];
const KEEP: i32 = 117;
const LOOP: i32 = 118;
const ZOOM: i32 = 119;
const SYSTEM: i32 = 120;
const MEMORY: i32 = 121;
pub(crate) const CLOSE: i32 = 122;

pub(crate) const GENERAL: i32 = 200;
const PHOTOS: i32 = 201;
const PERFORMANCE: i32 = 202;
pub(crate) const VIDEO: i32 = 203;
pub(crate) const AUDIO: i32 = 204;
const WINDOWS: i32 = 205;
const SHORTCUTS: i32 = 206;
const FILES: i32 = 207;
const ABOUT: i32 = 208;
const OPEN_PHOTO: i32 = 140;
const OPEN_VIDEO: i32 = 141;
const OPEN_AUDIO: i32 = 142;
const PAUSE_MUSIC: i32 = 143;
const RESUME_MUSIC: i32 = 144;
const FRONT: i32 = 145;
const HELP: i32 = 146;
const PROFILE: i32 = 147;
pub(crate) const REPORT: i32 = 148;
const PAGES: [&str; 9] = [
    "General",
    "Photos",
    "Performance",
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
const DECODER: i32 = 304;
const CAPTION: i32 = 305;
const SIZE: i32 = 306;
const AFTER: i32 = 307;
const MILLI: i32 = 308;
const RESUME: i32 = 309;
const AUTOPLAY: i32 = 310;
const VIDEO_HDR: i32 = 311;
const A_RATE: i32 = 400;
const A_SKIP: i32 = 401;
const A_VOLUME: i32 = 402;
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
    SORT, SPEED, RAW_MODE, ZOOM, SCOPE, STARTUP, DECODER, VIDEO_HDR, CAPTION, AFTER, FADE, REPEAT,
    GAIN, EQ, SCRUB, FORMAT, STORAGE, OPEN_PHOTO, OPEN_VIDEO, OPEN_AUDIO,
];
fn is_edit(id: i32) -> bool {
    matches!(
        id,
        KEY | INTERVAL | V_RATE | V_SKIP | V_VOLUME | A_RATE | A_SKIP | A_VOLUME | SIZE
    )
}
fn section(id: i32) -> Option<i32> {
    Some(match id {
        DARK | TOP | SYSTEM | STARTUP | MIXED | MEMORY | STORAGE => GENERAL,
        GRID | STRIP | WHEEL | SORT | DESC | SPEED | INTERVAL | KEEP | LOOP | ZOOM => PHOTOS,
        RAW_PREVIEW | RAW_CACHE | RAW_GPU | RAW_MODE => PERFORMANCE,
        V_RATE..=VIDEO_HDR => VIDEO,
        A_RATE..=LAST_BAND => AUDIO,
        SCOPE | KEY | ACTION | CLEAR_KEY => SHORTCUTS,
        DEFAULTS | FORMAT | TYPES => FILES,
        UPDATES | PROFILE | LICENSE => ABOUT,
        OPEN_PHOTO..=FRONT => WINDOWS,
        1200..=1208 => id - 1000, // Page labels
        _ => return None,
    })
}

fn guidance(page: i32) -> &'static str {
    match page {
        GENERAL => concat!(
            "Window and theme\n",
            "Turn on Follow Windows theme to match your system’s light or dark colors. ",
            "Use the Dark theme switch to choose a fixed theme instead. At startup, restore the last window size and position, center the window or maximize it.\n\n",
            "Working with other apps\n",
            "Use Always on top to keep a reference photo visible. Show RAM usage adds the viewer’s memory use to the bottom bar when there’s room.\n\n",
            "Quick Edit projects\n",
            "Choose Beside original if you move projects with your photos. ",
            "Local library keeps your folders tidy. With Manual save, use Save edits before closing to keep your work.",
        ),
        PHOTOS => concat!(
            "Find the photos you want\n",
            "To see recently changed files first, sort by Date modified and turn on Descending. ",
            "If you often pass the photo you want, choose a slower speed for Held arrow keys.\n\n",
            "Compare details\n",
            "Keep zoom and pan lets you check the same area across similar photos. ",
            "The transparency grid makes see-through areas easier to spot.\n\n",
            "Use the wheel\n",
            "Hold Ctrl to zoom or Shift to browse, whichever wheel setting you choose. ",
            "A smaller zoom step gives you finer control.\n\n",
            "Run a slideshow\n",
            "Enter 3000 for three seconds per photo. Loop returns to the first photo after the last one.",
        ),
        PERFORMANCE => concat!(
            "Which mode should I use?\n",
            "• Efficient saves memory. It processes each RAW when you open it.\n",
            "• Balanced prepares the next local RAW while you view the current photo.\n",
            "• Performance prepares up to four RAWs ahead. It also keeps recent photos ready if you go back.\n\n",
            "For HEIC, HEIF and AVIF, higher modes use more of the processor to open a photo faster (up to 2, 4 or 8 CPU threads). ",
            "UltraPXL reduces background work when memory runs low.\n\n",
            "Why does the picture change after it opens?\n",
            "Your camera’s JPEG can have different colors or cropping. Turn off RAW camera previews to wait for the full RAW image.\n\n",
            "What helps most?\n",
            "Try GPU RAW if new photos open slowly. It works with supported Bayer cameras. Use the disk cache if you often reopen the same files. ",
            "Turning the cache off leaves existing copies on disk.",
        ),
        VIDEO => concat!(
            "Review a clip\n",
            "Use 0.5× speed for slow motion. Set Seek step to 5 for five-second jumps. ",
            "Turn on Milliseconds to see fractions of a second on the clock. Use the player’s speaker button to mute or unmute video.\n\n",
            "Choose when playback starts\n",
            "Turn off Play on open to browse videos without starting each one. ",
            "Resume picks up where you stopped. Press 0 to restart a video.\n\n",
            "Fix playback problems\n",
            "Automatic uses hardware decoding when possible. Try Software only if you see glitches. ",
            "Software decoding can use more CPU.\n\n",
            "HDR processing\n",
            "Automatic fits highlights to your screen. Off shows the original HDR levels as SDR, which can look flat. ",
            "HDR passthrough sends HDR to Windows when HDR is active on this display. Otherwise it uses Automatic.\n\n",
            "Adjust subtitles\n",
            "A size of 125% makes text a quarter larger. Subtitles stored as pictures may ignore size and style changes.",
        ),
        AUDIO => concat!(
            "Listen to music\n",
            "Choose Gapless for a live album or Crossfade to blend the end of one song into the next. ",
            "If your files have ReplayGain tags, use Track for a mixed playlist or Album to preserve differences between songs.\n\n",
            "Adjust the sound\n",
            "Drag a slider up to boost a frequency or down to reduce it. Bass is on the left and treble on the right. ",
            "Use the arrow keys for 1 dB steps. Choose Flat to reset all ten sliders to 0 dB. ",
            "Use the player’s speaker button to mute or unmute music. ",
            "Show spectrum displays those frequencies as the music plays.\n\n",
            "Find a passage\n",
            "Scrubbing controls how often playback jumps as you drag. Choose On release to wait until you let go. ",
            "Audible previews stay silent while paused.\n\n",
            "Resume later\n",
            "Listening positions work for recordings at least ten minutes long, M4B files and tracks tagged as podcasts, audiobooks or spoken word.",
        ),
        WINDOWS => concat!(
            "Keep photos and music separate\n",
            "Choose Reuse same media type to open the next photo in a photo window while your music keeps its own player.\n\n",
            "Use one viewer\n",
            "Reuse most recent window can replace a photo with a video in the same window. ",
            "Turn off Bring reused windows to the front if you want to keep working in another app.\n\n",
            "Pause music for videos\n",
            "Music resumes after the last video closes or ends, and only if UltraPXL paused it. ",
            "Music you paused yourself stays paused.",
        ),
        SHORTCUTS => concat!(
            "Assign a shortcut\n",
            "Select a group and an action. Click the Shortcut field or press Tab from the list, then press the keys together. ",
            "Use a letter, number, F2–F9, F11, F12, comma or square bracket, with optional Ctrl and Shift. ",
            "Press Esc to stop recording. Clear removes the selected shortcut.\n\n",
            "If a key is already in use\n",
            "Choose a different key or first remove the shortcut from the other action. ",
            "Audio can use the same key as the photo viewer.\n\n",
            "Check your changes\n",
            "Reset shortcuts restores only the selected group. After saving, press F1 in the viewer to see your current shortcuts.",
        ),
        FILES => concat!(
            "What is a file extension?\n",
            "It’s the ending of a file name, such as .jpg or .mp4. The list here shows what UltraPXL can open. ",
            "Selecting a group leaves your defaults unchanged.\n\n",
            "Make UltraPXL the default for one type\n",
            "Open Windows Default apps, search for the extension and select UltraPXL. ",
            "For example, choosing .jpg leaves your .png and video files alone.\n\n",
            "If UltraPXL is missing\n",
            "Right-click a file in Explorer, choose Open with and browse to UltraPXL.exe.",
        ),
        ABOUT => concat!(
            "Check your version\n",
            "A version ending in beta.1 is the first test build for that version. ",
            "Open Version and updates to check for a new build. Turn on beta and release candidate updates to try features early. These builds may have bugs. Turning the option off keeps your current version until a newer stable release is available.\n\n",
            "If photos open but video or music won’t play\n",
            "Check the engine status here. UltraPXL uses mpv for playback. ",
            "For a portable copy, keep the video folder beside UltraPXL.exe.\n\n",
            "Report a bug\n",
            "The form opens on GitHub. Include the app version and steps to reproduce the problem. ",
            "Reports are public, so check screenshots for personal details before submitting.\n\n",
            "Find the project\n",
            "The GitHub button opens the developer’s profile. For downloads, choose GitHub releases in Version and updates.",
        ),
        _ => unreachable!(),
    }
}

struct Draft {
    settings: Settings,
    initial: i32,
}
pub fn show(owner: HWND, settings: Settings, initial: i32) -> Option<Settings> {
    let mut edit = Draft { settings, initial };
    let _drawing = paint::Smoothing::start();
    let template = layout::dialog(initial);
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
        if matches!(selected, VIDEO | AUDIO) && !media::ready(h, selected) {
            let draft = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Draft;
            if draft.is_null() || !layout::playback(h, selected) {
                warn(h, "Couldn't create the playback controls.");
                return;
            }
            let settings = (*draft).settings;
            media::init(h, &settings, selected);
            paint::init_section(h, Some(selected));
        }
        // BM_SETCHECK also establishes which radio button is a tab stop.
        // Initialize even the unchecked ones before Windows assigns focus.
        let initializing = IsWindowVisible(h) == 0;
        for id in GENERAL..=ABOUT {
            if initializing || checked(h, id) != (id == selected) {
                check(h, id, id == selected);
            }
        }
        let mut child = GetWindow(h, GW_CHILD);
        while !child.is_null() {
            let id = GetDlgCtrlID(child);
            if let Some(owner) = section(id)
                && (GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0)
                    != (owner == selected)
            {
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
    paint::page_changed(h);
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
    for label in ["Photos and viewer", "Video", "Audio"] {
        add(hwnd, SCOPE, label)
    }
    choose(hwnd, SCOPE, 0);
    actions(hwnd, &s);
    photos(hwnd, s);
    performance(hwnd, s);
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
fn performance(hwnd: HWND, s: Settings) {
    // SAFETY: the dialog owns the list and copies the new choices.
    unsafe {
        SendDlgItemMessageW(hwnd, RAW_MODE, CB_RESETCONTENT, 0, 0);
    }
    check(hwnd, RAW_PREVIEW, s.raw_preview);
    check(hwnd, RAW_CACHE, s.raw_cache);
    check(hwnd, RAW_GPU, s.raw_gpu);
    for (i, label) in MODE_NAMES.into_iter().enumerate() {
        add(hwnd, RAW_MODE, label);
        if s.raw_mode == RAW_MODES[i] {
            choose(hwnd, RAW_MODE, i);
        }
    }
}
fn photos(hwnd: HWND, s: Settings) {
    for id in [ZOOM, SORT, SPEED] {
        // SAFETY: the native list owns its copied strings.
        unsafe {
            SendDlgItemMessageW(hwnd, id, CB_RESETCONTENT, 0, 0);
        }
    }
    check(hwnd, GRID, s.checkerboard);
    check(hwnd, STRIP, s.thumbnails);
    check(hwnd, WHEEL, s.wheel);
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

fn shortcut_row(scope: usize, i: usize, chord: Chord) -> Vec<u16> {
    let name = match scope {
        1 => VIDEO_KEYS[i].1,
        2 => BINDINGS[i].name.trim_start_matches("Audio "),
        _ => ACTIONS[i].name,
    };
    wide(format!("{name}\t{}", chord.label()))
}

fn actions(h: HWND, s: &Settings) {
    let scope = index(h, SCOPE);
    let chords: &[Chord] = match scope {
        1 => &s.video_keys.0,
        2 => &s.listening.keys.0,
        _ => &s.shortcuts.0,
    };
    // SAFETY: the native list copies each row including the current binding.
    unsafe {
        let list = GetDlgItem(h, ACTION);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (i, &chord) in chords.iter().enumerate() {
            let row = shortcut_row(scope, i, chord);
            SendMessageW(list, LB_ADDSTRING, 0, row.as_ptr() as isize);
        }
        SendMessageW(list, LB_SETCURSEL, 0, 0);
    }
    show_chord(h, s);
}

fn selected_action(h: HWND) -> usize {
    // SAFETY: a missing selection becomes an out-of-range index.
    unsafe { SendDlgItemMessageW(h, ACTION, LB_GETCURSEL, 0, 0) as usize }
}

fn binding(h: HWND, s: &mut Settings) -> Option<&mut Chord> {
    let set: &mut [Chord] = match index(h, SCOPE) {
        1 => &mut s.video_keys.0,
        2 => &mut s.listening.keys.0,
        _ => &mut s.shortcuts.0,
    };
    set.get_mut(selected_action(h))
}
fn show_chord(hwnd: HWND, s: &Settings) {
    let mut copy = *s;
    if let Some(c) = binding(hwnd, &mut copy) {
        // SAFETY: the read-only field copies the text synchronously.
        unsafe { SetDlgItemTextW(hwnd, KEY, wide(c.label()).as_ptr()) };
    }
}

unsafe extern "system" fn recorder(
    field: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    use crate::commands::down;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    // SAFETY: this read-only field belongs to the Settings dialog. Let the
    // dialog manager handle Tab and system shortcuts, including Alt+F4.
    unsafe {
        let key = wp as u16;
        match msg {
            WM_GETDLGCODE => {
                let flags = DefSubclassProc(field, msg, wp, lp) & !(DLGC_HASSETSEL as isize);
                if lp != 0 && key != VK_TAB && !down(VK_MENU) {
                    return flags | DLGC_WANTMESSAGE as isize;
                }
                return flags;
            }
            WM_CHAR | WM_CONTEXTMENU => return 0,
            WM_KEYDOWN if key != VK_TAB => {
                if lp & (1 << 30) != 0 || matches!(key, VK_CONTROL | VK_SHIFT) {
                    return 0;
                }
                let h = GetParent(field);
                if !matches!(key, VK_ESCAPE | VK_RETURN) {
                    if key == 0
                        || !keys().any(|k| k == key)
                        || down(VK_MENU)
                        || down(VK_LWIN)
                        || down(VK_RWIN)
                    {
                        note(
                            h,
                            Some("Use a letter, digit, F2–F9, F11, F12, comma or bracket."),
                        );
                        return 0;
                    }
                    update_chord(
                        h,
                        Chord {
                            key,
                            ctrl: down(VK_CONTROL),
                            shift: down(VK_SHIFT),
                        },
                    );
                }
                SendMessageW(h, WM_NEXTDLGCTL, GetDlgItem(h, ACTION) as usize, 1);
                return 0;
            }
            _ => (),
        }
        DefSubclassProc(field, msg, wp, lp)
    }
}

fn update_chord(hwnd: HWND, chord: Chord) {
    // SAFETY: the dialog owns the draft until it closes. Work on a copy
    // so nested Win32 notifications cannot alias the mutable binding.
    let edit = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Draft };
    if edit.is_null() {
        return;
    }
    let mut s = unsafe { (*edit).settings };
    let Some(slot) = binding(hwnd, &mut s) else {
        return;
    };
    *slot = chord;
    // Refresh the native row and keep the selection in the same place.
    // SAFETY: all messages are synchronous on the dialog thread.
    unsafe {
        (*edit).settings = s;
        let list = GetDlgItem(hwnd, ACTION);
        let i = selected_action(hwnd);
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0);
        let row = shortcut_row(index(hwnd, SCOPE), i, chord);
        SendMessageW(list, LB_DELETESTRING, i, 0);
        SendMessageW(list, LB_INSERTSTRING, i, row.as_ptr() as isize);
        SendMessageW(list, LB_SETCURSEL, i, 0);
        SendMessageW(list, LB_SETTOPINDEX, top as usize, 0);
    }
    show_chord(hwnd, &s);
    status(hwnd, &s);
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
        AUDIO => "Turning off position saving clears saved audio progress.",
        SHORTCUTS => "Choose an action, click Shortcut and press the keys together.",
        FILES => "Changes in Windows take effect separately.",
        ABOUT => "",
        _ => "Save applies changes across all sections.",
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
        raw_mode: *RAW_MODES.get(index(hwnd, RAW_MODE)).ok_or_else(|| {
            (
                RAW_MODE,
                "Choose a mode for RAW, HEIC, HEIF and AVIF.".into(),
            )
        })?,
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
            if matches!(draft.initial, VIDEO | AUDIO) {
                media::init(hwnd, &draft.settings, draft.initial);
            }
            paint::init(hwnd);
            SetWindowSubclass(GetDlgItem(hwnd, KEY), Some(recorder), 0, 0);
            page(hwnd, draft.initial);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            return 1;
        }
        if msg == WM_HELP || (msg == WM_COMMAND && wp == HELP as usize) {
            help::show(hwnd, current(hwnd));
            return 1;
        }
        if msg != WM_COMMAND && msg != WM_VSCROLL {
            return paint::dialog(hwnd, msg, wp, lp);
        }
        let edit = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Draft;
        if edit.is_null() {
            return 0;
        }
        let mut s = (*edit).settings;
        if msg == WM_VSCROLL {
            if lp == 0 || !(BAND..=LAST_BAND).contains(&GetDlgCtrlID(lp as HWND)) {
                return 0;
            }
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(lp as HWND, null(), 0);
            media::match_preset(hwnd, &s.listening);
            return 1;
        }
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
            (REPORT, 0) => crate::shell::report_bug(hwnd),
            (PROFILE, 0) => {
                let profile = crate::shell::GitHubPage::Author;
                if !profile.open(hwnd) {
                    warn(hwnd, profile.url());
                }
            }
            (LICENSE, 0) => help::licenses(hwnd),
            (FORMAT, CBN_SELCHANGE) => formats(hwnd),
            (EQ, CBN_SELCHANGE) => media::select_preset(hwnd, &s.listening),
            (SCRUB, CBN_SELCHANGE) => media::enable_preview(hwnd),
            (SCOPE, CBN_SELCHANGE) => {
                actions(hwnd, &s);
                status(hwnd, &s);
            }
            (KEY, EN_SETFOCUS) => {
                SetDlgItemTextW(hwnd, KEY, wide("Press keys…  Esc to cancel").as_ptr());
                paint::redraw_edit(hwnd, KEY);
            }
            (KEY, EN_KILLFOCUS) => {
                show_chord(hwnd, &s);
                status(hwnd, &s);
                paint::redraw_edit(hwnd, KEY);
            }
            (_, EN_SETFOCUS | EN_KILLFOCUS) if is_edit(id) => paint::redraw_edit(hwnd, id),
            (_, EN_CHANGE) if id != KEY && is_edit(id) => status(hwnd, &s),
            (_, CBN_CLOSEUP) if LISTS.contains(&id) => {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
            }
            (ACTION, LBN_SELCHANGE) => show_chord(hwnd, &s),
            (CLEAR_KEY, 0) => update_chord(hwnd, Chord::default()),
            (PAUSE_MUSIC, 0) => {
                EnableWindow(
                    GetDlgItem(hwnd, RESUME_MUSIC),
                    checked(hwnd, PAUSE_MUSIC) as i32,
                );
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
                    PERFORMANCE => performance(hwnd, defaults),
                    VIDEO => media::video(hwnd, defaults.playback),
                    AUDIO => media::audio(hwnd, &s.listening, defaults.listening),
                    SHORTCUTS => {
                        match index(hwnd, SCOPE) {
                            1 => s.video_keys = Default::default(),
                            2 => s.listening.keys = Default::default(),
                            _ => s.shortcuts = Shortcuts::default(),
                        }
                        (*edit).settings = s;
                        actions(hwnd, &s);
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
        let template = layout::dialog(GENERAL);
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
    fn playback_pages_preserve_unvisited_settings_and_reuse_edited_controls() {
        for initial in [GENERAL, VIDEO, AUDIO] {
            let mut edit = Draft {
                settings: Settings::parse("", true),
                initial,
            };
            edit.settings.playback.rate = 125;
            edit.settings.playback.volume = 68;
            edit.settings.playback.hdr = crate::prefs::VideoHdr::Passthrough;
            edit.settings.listening.bands[0] = -4;
            edit.settings.listening.rate = 75;
            edit.settings.listening.mixed = false;
            let template = layout::dialog(initial);
            // SAFETY: this hidden dialog is destroyed before its draft goes out of scope.
            unsafe {
                let h = CreateDialogIndirectParamW(
                    GetModuleHandleW(null()),
                    template.as_ptr().cast(),
                    std::ptr::null_mut(),
                    Some(callback),
                    (&raw mut edit) as isize,
                );
                assert!(!h.is_null());
                assert_eq!(current(h), initial);
                for id in [VIDEO, AUDIO] {
                    assert_eq!(media::ready(h, id), initial == id);
                }
                let saved = collect(h, edit.settings).unwrap();
                assert_eq!(saved.playback, edit.settings.playback);
                assert_eq!(saved.listening, edit.settings.listening);
                page(h, GENERAL);
                check(h, MIXED, true);
                assert!(collect(h, edit.settings).unwrap().listening.mixed);
                page(h, VIDEO);
                let rate = GetDlgItem(h, V_RATE);
                assert_eq!(GetNextDlgTabItem(h, rate, 0), GetDlgItem(h, V_SKIP));
                SetDlgItemTextW(h, V_RATE, wide("1.50").as_ptr());
                page(h, AUDIO);
                let audio = GetDlgItem(h, A_RATE);
                equalizer::set(h, [3; 10]);
                page(h, VIDEO);
                assert_eq!(GetDlgItem(h, V_RATE), rate);
                page(h, AUDIO);
                assert_eq!(GetDlgItem(h, A_RATE), audio);
                let saved = collect(h, edit.settings).unwrap();
                assert_eq!(saved.playback.rate, 150);
                assert_eq!(saved.listening.bands, [3; 10]);
                assert!(saved.listening.mixed);
                DestroyWindow(h);
            }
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
        let template = layout::dialog(edit.initial);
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
                let help = guidance(selected);
                assert!(!help.is_empty());
                for id in [HELP, REPORT] {
                    let style = GetWindowLongW(GetDlgItem(h, id), GWL_STYLE) as u32;
                    assert_eq!(style & (WS_VISIBLE | WS_TABSTOP), WS_VISIBLE | WS_TABSTOP);
                }
                let reset = GetDlgItem(h, RESET);
                let visible = GetWindowLongW(reset, GWL_STYLE) as u32 & WS_VISIBLE != 0;
                assert_eq!(visible, selected <= SHORTCUTS);
                if visible {
                    let mut button = RECT::default();
                    let mut help_button = RECT::default();
                    GetWindowRect(reset, &mut button);
                    GetWindowRect(GetDlgItem(h, HELP), &mut help_button);
                    assert_eq!(button.top, help_button.top);
                    assert_eq!(button.bottom, help_button.bottom);
                    assert!(button.right < help_button.left);
                    assert_eq!(GetNextDlgTabItem(h, reset, 0), GetDlgItem(h, HELP));
                }
                if selected == PERFORMANCE {
                    assert!(MODE_NAMES.iter().all(|name| help.contains(name)));
                }
                let mut seen: Vec<(i32, RECT)> = vec![];
                let mut child = GetWindow(h, GW_CHILD);
                while !child.is_null() {
                    let id = GetDlgCtrlID(child);
                    if let Some(owner) = section(id) {
                        let visible = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0;
                        assert_eq!(visible, selected == owner, "page {selected} control {id}");
                        if visible {
                            if id == 1000 + selected {
                                let mut label = [0u16; 256];
                                let n =
                                    GetWindowTextW(child, label.as_mut_ptr(), label.len() as i32);
                                let note = String::from_utf16_lossy(&label[..n as usize]);
                                if note.ends_with('.') {
                                    assert!(
                                        !help.contains(&note),
                                        "Repeated note on page {selected}"
                                    );
                                }
                            }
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
            assert_eq!(index(h, VIDEO_HDR), 0);
            choose(h, VIDEO_HDR, 2);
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
            page(h, AUDIO);
            let slider = GetDlgItem(h, BAND);
            assert_eq!(equalizer::read(h)[0], 4);
            let preset = index(h, EQ);
            let select = |i| {
                choose(h, EQ, i);
                SendMessageW(
                    h,
                    WM_COMMAND,
                    EQ as usize | ((CBN_SELCHANGE as usize) << 16),
                    0,
                );
            };
            select(1);
            assert_eq!(equalizer::read(h), crate::commands::audio::PRESETS[1].1);
            select(0);
            assert_eq!(equalizer::read(h), [0; 10]);
            select(preset);
            assert_eq!(equalizer::read(h), edit.settings.listening.bands);
            let key = |vk: u16| {
                SendMessageW(slider, WM_KEYDOWN, vk.into(), 0);
                SendMessageW(slider, WM_KEYUP, vk.into(), 0);
            };
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_UP};
            key(VK_UP);
            assert_eq!(equalizer::read(h)[0], 5);
            assert_ne!(index(h, EQ), preset);
            key(VK_DOWN);
            assert_eq!(index(h, EQ), preset);
            SendMessageW(slider, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(equalizer::read(h)[0], 5);
            SendMessageW(slider, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
            assert_eq!(index(h, EQ), preset);
            SendMessageW(slider, WM_LBUTTONDOWN, 1, 0);
            assert_eq!(equalizer::read(h)[0], 12);
            assert_ne!(index(h, EQ), preset);
            SendMessageW(slider, WM_MOUSEMOVE, 1, 500 << 16);
            assert_eq!(equalizer::read(h)[0], -12);
            SendMessageW(slider, WM_LBUTTONUP, 0, 500 << 16);
            for _ in 0..5 {
                key(VK_UP);
            }
            let s = collect(h, edit.settings).unwrap();
            assert_eq!(
                (s.playback.rate, s.playback.skip, s.playback.autoplay),
                (125, 14, false)
            );
            assert_eq!(
                (s.listening.bands[0], s.listening.fade, s.listening.scrub_ms),
                (-7, 6, 0)
            );
            SendMessageW(h, WM_COMMAND, RESET as usize, 0);
            let reset = collect(h, edit.settings).unwrap();
            assert_eq!(s.playback, reset.playback);
            assert_eq!(s.playback.hdr, crate::prefs::VideoHdr::Passthrough);
            page(h, VIDEO);
            SendMessageW(h, WM_COMMAND, RESET as usize, 0);
            assert_eq!(
                collect(h, edit.settings).unwrap().playback.hdr,
                crate::prefs::VideoHdr::Automatic
            );
            assert_eq!(reset.listening.scrub_ms, 90);
            assert_eq!(reset.listening.bands, [0; 10]);
            assert_eq!(reset.playback.muted, edit.settings.playback.muted);
            assert_eq!(reset.listening.muted, edit.settings.listening.muted);
            let mut muted = edit.settings;
            muted.listening.muted = true;
            muted.playback.muted = false;
            let kept = collect(h, muted).unwrap();
            assert!(kept.listening.muted);
            assert!(!kept.playback.muted);
            SetDlgItemInt(h, A_VOLUME, 0, 0);
            assert!(collect(h, edit.settings).unwrap().listening.muted);
            SetDlgItemInt(h, V_VOLUME, 0, 0);
            assert!(collect(h, muted).unwrap().playback.muted);
            assert!(reset.listening.mixed);
            assert_eq!(reset.listening.presets().flatten().next().unwrap().1[0], 4);
            assert_ne!(IsWindowEnabled(GetDlgItem(h, AUDIBLE)), 0);
            assert_eq!(reset.video_keys, edit.settings.video_keys);
            DestroyWindow(h);
        }
    }

    #[test]
    fn hidden_dialog_round_trips_controls_and_rejects_invalid_input() {
        let template = layout::dialog(GENERAL);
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
                RESET, HELP, SYSTEM, DARK, TOP, MEMORY, STARTUP, MIXED, STORAGE, REPORT, IDOK,
                IDCANCEL, GENERAL,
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
            page(hwnd, PERFORMANCE);
            assert!(checked(hwnd, RAW_PREVIEW));
            assert!(!checked(hwnd, RAW_CACHE));
            check(hwnd, RAW_CACHE, true);
            assert!(!checked(hwnd, RAW_GPU));
            check(hwnd, RAW_GPU, true);
            check(hwnd, RAW_PREVIEW, false);
            assert_eq!(index(hwnd, RAW_MODE), 2);
            choose(hwnd, RAW_MODE, 1);
            SendMessageW(hwnd, WM_COMMAND, RESET as usize, 0);
            assert_eq!(index(hwnd, RAW_MODE), 2);
            assert!(checked(hwnd, GRID) && checked(hwnd, STRIP));
            assert!(
                checked(hwnd, RAW_PREVIEW) && !checked(hwnd, RAW_CACHE) && !checked(hwnd, RAW_GPU)
            );
            check(hwnd, RAW_PREVIEW, false);
            check(hwnd, RAW_CACHE, true);
            check(hwnd, RAW_GPU, true);
            choose(hwnd, RAW_MODE, 1);
            page(hwnd, PHOTOS);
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
            let list = GetDlgItem(hwnd, ACTION);
            assert_eq!(
                SendMessageW(list, LB_GETCOUNT, 0, 0) as usize,
                ACTIONS.len()
            );
            let row = |i| {
                let len = SendMessageW(list, LB_GETTEXTLEN, i, 0);
                assert!(len > 0);
                let mut buf = vec![0u16; len as usize + 1];
                SendMessageW(list, LB_GETTEXT, i, buf.as_mut_ptr() as isize);
                String::from_utf16_lossy(&buf[..len as usize])
            };
            assert_eq!(row(0), "Open file\tCtrl+O");
            let field = GetDlgItem(hwnd, KEY);
            let clear = GetDlgItem(hwnd, CLEAR_KEY);
            assert_eq!(GetNextDlgTabItem(hwnd, list, 0), field);
            assert_eq!(GetNextDlgTabItem(hwnd, field, 0), clear);
            assert_ne!(GetWindowLongW(field, GWL_STYLE) & ES_READONLY, 0);
            let label = || {
                let mut buf = [0; 48];
                let len = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..len as usize])
            };
            assert_eq!(label(), "Ctrl+O");
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            let wants = |key: u16| {
                let msg = MSG {
                    hwnd: field,
                    message: WM_KEYDOWN,
                    wParam: key as usize,
                    ..Default::default()
                };
                SendMessageW(field, WM_GETDLGCODE, msg.wParam, (&raw const msg) as isize)
                    & DLGC_WANTMESSAGE as isize
                    != 0
            };
            assert!(wants(VK_ESCAPE) && wants(VK_R) && !wants(VK_TAB));
            SendMessageW(field, WM_KEYDOWN, VK_F1 as usize, 0);
            assert!(invalid());
            SendMessageW(field, WM_KEYDOWN, VK_SHIFT as usize, 0);
            SendMessageW(field, WM_KEYDOWN, VK_R as usize, 1 << 30);
            SendMessageW(field, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            assert_eq!(row(0), "Open file\tCtrl+O");
            assert_ne!(IsWindow(hwnd), 0);
            let select = |text| {
                let chord = Chord::parse(text).unwrap();
                // Set only this test thread's key state. Send the key to the
                // hidden field directly, without injecting desktop input.
                let mut original = [0u8; 256];
                assert_ne!(GetKeyboardState(original.as_mut_ptr()), 0);
                let mut state = [0u8; 256];
                state[VK_CONTROL as usize] = (chord.ctrl as u8) << 7;
                state[VK_SHIFT as usize] = (chord.shift as u8) << 7;
                assert_ne!(SetKeyboardState(state.as_ptr()), 0);
                SendMessageW(field, WM_KEYDOWN, chord.key as usize, 0);
                assert_ne!(SetKeyboardState(original.as_ptr()), 0);
            };
            select("Ctrl+Shift+Z");
            assert_eq!(label(), "Ctrl+Shift+Z");
            select("Ctrl+C"); // Ctrl+C already copies.
            assert!(matches!(collect(hwnd, edit.settings), Err((KEY, _))));
            assert!(invalid());
            select("Ctrl+Z");
            assert_eq!(row(0), "Open file\tCtrl+Z");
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
            choose(hwnd, SCOPE, 1);
            actions(hwnd, &edit.settings);
            assert_eq!(
                SendMessageW(list, LB_GETCOUNT, 0, 0) as usize,
                VIDEO_KEYS.len()
            );
            let last = VIDEO_KEYS.len() - 1;
            SendMessageW(list, LB_SETCURSEL, last, 0);
            show_chord(hwnd, &edit.settings);
            let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0);
            SendMessageW(clear, BM_CLICK, 0, 0);
            assert!(row(last).ends_with("\tNone"));
            assert_eq!(label(), "None");
            assert_eq!(selected_action(hwnd), last);
            assert_eq!(SendMessageW(list, LB_GETTOPINDEX, 0, 0), top);
            choose(hwnd, SCOPE, 2);
            actions(hwnd, &edit.settings);
            assert_eq!(
                SendMessageW(list, LB_GETCOUNT, 0, 0) as usize,
                BINDINGS.len()
            );
            SendDlgItemMessageW(hwnd, ACTION, LB_SETCURSEL, 0, 0); // Audio play / pause
            SendMessageW(
                hwnd,
                WM_COMMAND,
                ACTION as usize | ((LBN_SELCHANGE as usize) << 16),
                0,
            );
            assert_eq!(label(), "K");
            select("N");
            assert!(matches!(collect(hwnd, edit.settings), Err((KEY, _))));
            select("C"); // Photo binding has its own context.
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
