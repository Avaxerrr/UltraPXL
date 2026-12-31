//! Standard Win32 dialog template. Dialog units follow the native font and DPI.
use super::*;
use windows_sys::Win32::System::SystemServices::SS_CENTER;
pub(crate) const BUTTON: u16 = 0x80;
pub(crate) const EDIT: u16 = 0x81;
pub(crate) const STATIC: u16 = 0x82;
pub(crate) const COMBO: u16 = 0x85;

pub(crate) struct Template(Vec<u16>);

impl Template {
    pub(crate) fn new(title: &str, width: u16, height: u16, ex_style: u32) -> Self {
        let style = WS_POPUP | WS_CLIPCHILDREN | (DS_CENTER | DS_SETFONT) as u32;
        let mut t = Self(vec![
            style as u16,
            (style >> 16) as u16,
            ex_style as u16,
            (ex_style >> 16) as u16,
            0,
            0,
            0,
            width,
            height,
            0,
            0,
        ]);
        t.0.extend(wide(title));
        t.0.push(9);
        t.0.extend(wide("Segoe UI"));
        t
    }

    pub(crate) fn point_size(&mut self, points: u16) {
        // DS_SETFONT point size follows the title and its terminator.
        if let Some(size) = self.0[13..].iter().position(|&v| v == 0) {
            self.0[14 + size] = points;
        }
    }

    pub(crate) fn item(&mut self, id: i32, class: u16, flags: u32, area: [u16; 4], label: &str) {
        self.control(id, &[0xffff, class], flags, area, label);
    }

    // A template class is either a predefined ordinal pair or a terminated class name.
    pub(super) fn control(
        &mut self,
        id: i32,
        class: &[u16],
        flags: u32,
        area: [u16; 4],
        label: &str,
    ) {
        if self.0.len() % 2 == 1 {
            self.0.push(0);
        }
        let style = WS_VISIBLE | WS_CHILD | flags;
        self.0.extend([style as u16, (style >> 16) as u16, 0, 0]);
        self.0.extend(area);
        self.0.push(id as u16);
        self.0.extend(class);
        self.0.extend(wide(label));
        self.0.push(0);
        self.0[4] += 1;
    }

    fn button(&mut self, id: i32, area: [u16; 4], text: &str) {
        self.item(id, BUTTON, WS_TABSTOP, area, text);
    }
    pub(crate) fn finish(mut self) -> Vec<u32> {
        // Both the DLGTEMPLATE and each control must start on a DWORD boundary.
        self.0.push(0);
        self.0
            .as_chunks::<2>()
            .0
            .iter()
            .map(|word| u32::from(word[0]) | (u32::from(word[1]) << 16))
            .collect()
    }
}

pub(super) const WIDTH: u16 = 452;
pub(crate) const HEADER: u16 = 26;
pub(super) const RESET_LEFT: u16 = 281;
pub(super) const BOTTOM: u16 = 254;

trait Fields {
    fn create(&mut self, id: i32, class: &[u16], flags: u32, area: [u16; 4], text: &str);
    fn item(&mut self, id: i32, class: u16, flags: u32, area: [u16; 4], text: &str);
    fn label(&mut self, page: i32, area: [u16; 4], text: &str) {
        self.item(1000 + page, STATIC, 0, area, text);
    }
    fn edit(&mut self, id: i32, x: u16, y: u16, w: u16) {
        self.item(
            id,
            EDIT,
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            [x + 4, y + 2, w - 8, 11],
            "",
        );
    }

    fn check(&mut self, id: i32, area: [u16; 4], text: &str) {
        self.item(id, BUTTON, BS_AUTOCHECKBOX as u32 | WS_TABSTOP, area, text);
    }

    fn list(&mut self, id: i32, x: u16, y: u16, width: u16) {
        self.item(
            id,
            COMBO,
            (CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32
                | WS_TABSTOP
                | WS_VSCROLL,
            [x, y, width, 110],
            "",
        );
    }
}

impl Fields for Template {
    fn create(&mut self, id: i32, class: &[u16], flags: u32, area: [u16; 4], text: &str) {
        self.control(id, class, flags, area, text);
    }
    fn item(&mut self, id: i32, class: u16, flags: u32, area: [u16; 4], text: &str) {
        self.item(id, class, flags, area, text);
    }
}

// Playback sections have many native controls, most of which are never
// needed in a photo session. Create them once, in the dialog's tab order.
struct Playback {
    dialog: HWND,
    after: HWND,
    font: isize,
    created: Vec<HWND>,
    failed: bool,
}

impl Fields for Playback {
    fn item(&mut self, id: i32, class: u16, flags: u32, bounds: [u16; 4], text: &str) {
        self.create(
            id,
            &wide(match class {
                BUTTON => "BUTTON",
                EDIT => "EDIT",
                STATIC => "STATIC",
                COMBO => "COMBOBOX",
                _ => unreachable!(),
            }),
            flags,
            bounds,
            text,
        );
    }

    fn create(&mut self, id: i32, class: &[u16], flags: u32, [x, y, w, h]: [u16; 4], text: &str) {
        if self.failed {
            return;
        }
        let pos = paint::area(self.dialog, x, y, w, h);
        // SAFETY: the parent owns the new control and its font. The class
        // and label are terminated strings live for the entire call.
        unsafe {
            let child = CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                class.as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | flags,
                pos.left,
                pos.top,
                pos.right,
                pos.bottom,
                self.dialog,
                id as usize as _,
                GetModuleHandleW(null()),
                std::ptr::null(),
            );
            if child.is_null() {
                self.failed = true;
                return;
            }
            self.created.push(child);
            SendMessageW(child, WM_SETFONT, self.font as usize, 0);
            if SetWindowPos(
                child,
                self.after,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            ) == 0
            {
                self.failed = true;
            }
            self.after = child;
        }
    }
}

pub(super) fn playback(dialog: HWND, section: i32) -> bool {
    // SAFETY: borrow the live dialog font and insert after its Help button.
    let mut t = unsafe {
        Playback {
            dialog,
            after: GetDlgItem(dialog, HELP),
            font: SendMessageW(dialog, WM_GETFONT, 0, 0),
            created: Vec::new(),
            failed: false,
        }
    };
    playback_fields(&mut t, section);
    if t.failed {
        // SAFETY: roll back only the controls created in this attempt.
        for child in t.created {
            unsafe {
                DestroyWindow(child);
            }
        }
    }
    !t.failed
}

fn playback_fields(t: &mut impl Fields, section: i32) {
    if section == VIDEO {
        transport(t, VIDEO, [V_RATE, V_SKIP, V_VOLUME]);
        t.label(VIDEO, [134, 101, 99, 12], "Video decoding");
        t.list(DECODER, 239, 98, 188);
        t.label(VIDEO, [134, 123, 99, 12], "HDR processing");
        t.list(VIDEO_HDR, 239, 120, 188);
        t.label(VIDEO, [134, 145, 99, 12], "When a video ends");
        t.list(AFTER, 239, 142, 188);
        t.check(AUTOPLAY, [130, 163, 98, 16], "Play on open");
        t.check(MILLI, [230, 163, 101, 16], "Milliseconds");
        t.check(RESUME, [333, 163, 96, 16], "Resume");
        t.label(VIDEO, [134, 187, 99, 12], "Subtitle style");
        t.list(CAPTION, 239, 184, 188);
        t.label(VIDEO, [134, 209, 99, 12], "Subtitle size (%)");
        t.edit(SIZE, 239, 207, 82);
        t.label(VIDEO, [332, 209, 92, 12], "50 to 200%");
        t.label(
            VIDEO,
            [134, 228, 292, 18],
            "Turning off Resume and saving clears all saved video positions.",
        );
    } else {
        transport(t, AUDIO, [A_RATE, A_SKIP, A_VOLUME]);
        for (id, x, label) in [
            (FADE, 134, "Track transitions"),
            (REPEAT, 235, "Repeat"),
            (GAIN, 336, "ReplayGain"),
        ] {
            t.label(AUDIO, [x, 86, 91, 11], label);
            t.list(id, x, 98, 91);
        }
        t.label(AUDIO, [134, 123, 100, 11], "Equalizer (±12 dB)");
        t.list(EQ, 239, 120, 188);
        let trackbar = equalizer::class();
        for (i, hz) in crate::commands::audio::FREQ.into_iter().enumerate() {
            let x = 132 + i as u16 * 30;
            let label = if hz >= 1000 {
                format!("{}k", hz / 1000)
            } else {
                hz.to_string()
            };
            t.item(1000 + AUDIO, STATIC, SS_CENTER, [x, 140, 27, 11], &label);
            t.create(
                BAND + i as i32,
                &trackbar,
                equalizer::STYLE,
                [x, 152, 27, 55],
                &format!("{hz} Hz gain (dB)"),
            );
        }
        t.label(AUDIO, [134, 215, 57, 12], "Scrubbing");
        t.list(SCRUB, 195, 212, 102);
        t.check(AUDIBLE, [302, 212, 132, 16], "Audible previews");
        t.check(SPECTRUM, [130, 232, 125, 16], "Show spectrum");
        t.check(
            REMEMBER,
            [258, 232, 176, 16],
            "Remember listening positions",
        );
    }
}

fn transport(t: &mut impl Fields, page: i32, ids: [i32; 3]) {
    for (i, label) in ["Speed (×)", "Seek step (s)", "Volume (%)"]
        .iter()
        .enumerate()
    {
        let x = 134 + i as u16 * 101;
        t.label(page, [x, 53, 91, 11], label);
        t.edit(ids[i], x, 65, 91);
    }
}

pub(super) fn dialog(initial: i32) -> Vec<u32> {
    let mut t = Template::new("UltraPXL settings", WIDTH, 288, WS_EX_COMPOSITED);
    t.item(CLOSE, BUTTON, 0, [WIDTH - 28, 5, 18, 16], "Close");
    for (i, title) in PAGES.iter().enumerate() {
        t.item(
            GENERAL + i as i32,
            BUTTON,
            WS_TABSTOP | BS_RADIOBUTTON as u32,
            [8, 29 + 22 * i as u16, 104, 20],
            title,
        );
    }
    t.button(RESET, [RESET_LEFT, 30, 79, 17], "&Reset section");
    t.button(HELP, [367, 30, 60, 17], "?  &Help");
    for (id, y, label) in [
        (OPEN_PHOTO, 55, "Opening photos"),
        (OPEN_VIDEO, 81, "Opening videos"),
        (OPEN_AUDIO, 107, "Opening audio"),
    ] {
        t.label(WINDOWS, [134, y + 3, 98, 12], label);
        t.list(id, 239, y, 188);
    }
    t.check(
        FRONT,
        [130, 138, 298, 16],
        "Bring reused windows to the front",
    );
    t.check(
        PAUSE_MUSIC,
        [130, 161, 298, 16],
        "Pause music when video playback starts",
    );
    t.check(
        RESUME_MUSIC,
        [143, 182, 284, 16],
        "Resume music when the video ends or closes",
    );
    t.label(
        WINDOWS,
        [134, 211, 290, 34],
        "In Explorer, hold Shift while opening a file to use a new window just this once.",
    );
    t.check(SYSTEM, [130, 55, 153, 16], "Follow Windows theme");
    t.check(DARK, [286, 55, 142, 16], "&Dark theme");
    t.check(TOP, [130, 78, 153, 16], "Always on &top");
    t.check(MEMORY, [286, 78, 142, 16], "Show RA&M usage");
    t.label(GENERAL, [134, 111, 96, 12], "At startup");
    t.list(STARTUP, 239, 108, 188);
    t.check(
        MIXED,
        [130, 148, 295, 16],
        "Include audio in photo and video folders",
    );
    t.label(
        GENERAL,
        [134, 169, 291, 34],
        "This takes effect the next time you open a folder. Your current queue stays the same.",
    );
    t.label(GENERAL, [134, 207, 98, 12], "Quick Edit projects");
    t.list(STORAGE, 239, 204, 188);
    t.label(
        GENERAL,
        [134, 225, 292, 22],
        "Both Auto options save your edits when you close Quick Edit.",
    );
    t.label(PHOTOS, [134, 57, 100, 12], "S&ort by");
    t.list(SORT, 239, 54, 82);
    t.check(DESC, [327, 54, 105, 16], "D&escending");
    t.label(PHOTOS, [134, 80, 100, 12], "&Held arrow keys");
    t.list(SPEED, 239, 77, 120);
    t.check(STRIP, [130, 103, 151, 16], "Thumbnail stri&p");
    t.check(GRID, [282, 103, 147, 16], "Transparency &grid");
    t.check(WHEEL, [130, 132, 151, 16], "&Wheel changes images");
    t.check(KEEP, [282, 132, 147, 16], "Keep zoom and pan");
    t.label(PHOTOS, [134, 157, 100, 12], "Wheel zoom step");
    t.list(ZOOM, 239, 154, 82);
    t.label(PHOTOS, [134, 193, 100, 12], "Slide duration (ms)");
    t.edit(INTERVAL, 239, 191, 82);
    t.check(LOOP, [327, 191, 106, 16], "Loop slideshow");
    t.label(
        PHOTOS,
        [134, 214, 295, 22],
        "Enter 250 to 600,000 ms (¼ second to 10 minutes).",
    );

    t.label(PERFORMANCE, [134, 57, 137, 12], "RAW, HEIC, HEIF and AVIF");
    t.list(RAW_MODE, 276, 54, 151);
    t.label(PERFORMANCE, [134, 75, 293, 26], "Faster browsing can use more CPU and memory. This mode only affects still photos in the formats above.");
    t.check(RAW_PREVIEW, [130, 105, 298, 16], "RAW camera previews");
    t.label(
        PERFORMANCE,
        [134, 123, 293, 24],
        "Show the camera’s JPEG while UltraPXL processes the RAW file.",
    );
    t.check(RAW_CACHE, [130, 149, 298, 16], "RAW disk cache (2 GiB)");
    t.label(
        PERFORMANCE,
        [134, 167, 293, 28],
        "Keep unencrypted, full-resolution copies on this device so RAW photos reopen faster.",
    );
    t.check(RAW_GPU, [130, 199, 298, 16], "GPU RAW (beta)");
    t.label(
        PERFORMANCE,
        [134, 217, 293, 28],
        "Use the graphics card to process compatible RAW files. UltraPXL uses the CPU when needed.",
    );

    if matches!(initial, VIDEO | AUDIO) {
        playback_fields(&mut t, initial);
    }
    t.label(SHORTCUTS, [134, 56, 74, 12], "Controls for");
    t.list(SCOPE, 215, 53, 212);
    t.label(SHORTCUTS, [134, 76, 166, 11], "&Action");
    t.label(SHORTCUTS, [380, 76, 46, 11], "Shortcut");
    t.item(
        ACTION,
        0x83, // LISTBOX
        WS_CLIPSIBLINGS
            | WS_TABSTOP
            | WS_VSCROLL
            | (LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
        [134, 89, 293, 126],
        "",
    );
    t.label(SHORTCUTS, [134, 227, 76, 12], "Short&cut");
    t.item(
        KEY,
        EDIT,
        WS_TABSTOP | ES_READONLY as u32,
        [219, 226, 136, 11],
        "",
    );
    t.button(CLEAR_KEY, [368, 224, 59, 16], "C&lear");

    t.label(FILES,[134,54,291,34],"Choose which file types open in UltraPXL by default. Windows lets you set each type separately.");
    t.button(DEFAULTS, [134, 90, 160, 19], "Open Windows Default apps");
    t.label(FILES, [134, 129, 110, 12], "Supported extensions");
    t.list(FORMAT, 248, 126, 179);
    t.item(TYPES, STATIC, 0, [134, 151, 291, 93], "");
    t.label(
        ABOUT,
        [134, 56, 290, 16],
        concat!(
            "UltraPXL   ·   Version ",
            env!("CARGO_PKG_VERSION"),
            "   ·   Windows x64"
        ),
    );
    t.label(
        ABOUT,
        [134, 83, 290, 26],
        "Open Version and updates to check for updates or include beta builds.",
    );
    t.button(UPDATES, [134, 112, 126, 19], "Version and updates…");
    t.button(PROFILE, [273, 112, 152, 19], "GitHub @Avaxerrr  ↗");
    let runtime = std::env::current_exe()
        .ok()
        .is_some_and(|p| p.with_file_name("video").join("mpv.exe").is_file());
    t.label(
        ABOUT,
        [134, 150, 291, 20],
        if runtime {
            "Audio and video engine    ·    mpv installed"
        } else {
            "Audio and video engine    ·    mpv not installed"
        },
    );
    t.label(
        ABOUT,
        [134, 177, 291, 30],
        "UltraPXL uses the MIT License. Optional components have their own licenses.",
    );
    t.button(LICENSE, [134, 212, 126, 19], "View licenses…");

    t.button(REPORT, [10, 234, 102, 17], "Report a bug  ↗");
    t.item(NOTE, STATIC, 0, [122, 260, 190, 26], "");
    t.item(
        IDOK,
        BUTTON,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [322, 263, 56, 17],
        "&Save",
    );
    t.button(IDCANCEL, [385, 263, 56, 17], "Cancel");
    t.finish()
}
