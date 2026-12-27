//! Standard Win32 dialog template. Dialog units follow the native font and DPI.
use super::*;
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
        if self.0.len() % 2 == 1 {
            self.0.push(0);
        }
        let style = WS_VISIBLE | WS_CHILD | flags;
        self.0.extend([style as u16, (style >> 16) as u16, 0, 0]);
        self.0.extend(area);
        self.0.extend([id as u16, 0xffff, class]);
        self.0.extend(wide(label));
        self.0.push(0);
        self.0[4] += 1;
    }

    fn label(&mut self, page: i32, area: [u16; 4], text: &str) {
        self.item(1000 + page, STATIC, 0, area, text);
    }
    fn button(&mut self, id: i32, area: [u16; 4], text: &str) {
        self.item(id, BUTTON, WS_TABSTOP, area, text);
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
pub(super) const BOTTOM: u16 = 254;

fn transport(t: &mut Template, page: i32, ids: [i32; 4]) {
    let [rate, skip, volume, mute] = ids;
    t.label(page, [134, 56, 78, 12], "Speed (×)");
    t.edit(rate, 214, 54, 59);
    t.label(page, [286, 56, 82, 12], "Seek step (s)");
    t.edit(skip, 370, 54, 57);
    t.label(page, [134, 78, 80, 12], "Volume (%)");
    t.edit(volume, 214, 76, 59);
    t.check(mute, [282, 76, 145, 15], "Mute");
}

pub(super) fn dialog() -> Vec<u32> {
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
        "These choices apply to files opened from Explorer. Hold Shift to open a separate window.",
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
        "Applies the next time you open a folder. Your current play queue stays in place.",
    );
    t.label(GENERAL, [134, 207, 98, 12], "Quick Edit projects");
    t.list(STORAGE, 239, 204, 188);
    t.label(
        GENERAL,
        [134, 225, 292, 22],
        "Auto saves on close. Exports always create a separate file.",
    );
    t.check(GRID, [130, 53, 151, 16], "Transparency &grid");
    t.check(STRIP, [282, 53, 147, 16], "Thumbnail stri&p");
    t.check(RAW_PREVIEW, [130, 74, 151, 16], "RAW camera previews");
    t.check(KEEP, [282, 74, 147, 16], "Keep zoom and pan");
    t.check(WHEEL, [130, 95, 151, 16], "&Wheel changes images");
    t.check(RAW_CACHE, [282, 95, 151, 16], "RAW disk cache (2 GiB)");
    t.label(PHOTOS, [134, 123, 100, 12], "Wheel zoom step");
    t.list(ZOOM, 239, 120, 82);
    t.check(RAW_GPU, [327, 120, 106, 16], "GPU RAW (beta)");
    t.label(PHOTOS, [134, 146, 100, 12], "S&ort by");
    t.list(SORT, 239, 143, 82);
    t.check(DESC, [327, 143, 105, 16], "D&escending");
    t.label(PHOTOS, [134, 169, 100, 12], "&Held arrow keys");
    t.list(SPEED, 239, 166, 120);
    t.label(PHOTOS, [134, 192, 137, 12], "Image browsing performance");
    t.list(RAW_MODE, 276, 189, 151);
    t.label(PHOTOS, [134, 215, 100, 12], "Slide duration (ms)");
    t.edit(INTERVAL, 239, 213, 82);
    t.check(LOOP, [327, 213, 106, 16], "Loop slideshow");
    t.label(
        PHOTOS,
        [134, 234, 295, 12],
        "Slideshow duration can range from 250 to 600,000 ms.",
    );

    transport(&mut t, VIDEO, [V_RATE, V_SKIP, V_VOLUME, V_MUTE]);
    t.label(VIDEO, [134, 105, 99, 12], "Video decoding");
    t.list(DECODER, 239, 102, 188);
    t.label(VIDEO, [134, 128, 99, 12], "When a video ends");
    t.list(AFTER, 239, 125, 188);
    t.check(AUTOPLAY, [130, 148, 98, 16], "Play on open");
    t.check(MILLI, [230, 148, 101, 16], "Milliseconds");
    t.check(RESUME, [333, 148, 96, 16], "Resume");
    t.label(VIDEO, [134, 179, 99, 12], "Subtitle style");
    t.list(CAPTION, 239, 176, 188);
    t.label(VIDEO, [134, 202, 99, 12], "Subtitle size (%)");
    t.edit(SIZE, 239, 200, 82);
    t.label(VIDEO, [332, 202, 92, 12], "50 to 200%");
    t.label(
        VIDEO,
        [134, 226, 292, 18],
        "Turning off resume clears saved video positions.",
    );

    transport(&mut t, AUDIO, [A_RATE, A_SKIP, A_VOLUME, A_MUTE]);
    for (id, x, y, label, w) in [
        (FADE, 134, 96, "Track transitions", 139),
        (REPEAT, 286, 96, "Repeat", 141),
        (GAIN, 134, 129, "ReplayGain", 139),
        (EQ, 286, 129, "Equalizer (±12 dB)", 141),
    ] {
        t.label(AUDIO, [x, y, w, 11], label);
        t.list(id, x, y + 12, w);
    }
    for (i, freq) in [
        "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
    ]
    .iter()
    .enumerate()
    {
        let x = 134 + i as u16 * 30;
        t.label(AUDIO, [x + 4, 161, 24, 11], freq);
        t.edit(BAND + i as i32, x, 173, 24);
    }
    t.label(AUDIO, [134, 200, 57, 12], "Scrubbing");
    t.list(SCRUB, 195, 197, 102);
    t.check(AUDIBLE, [302, 197, 132, 16], "Audible previews");
    t.check(SPECTRUM, [130, 220, 125, 16], "Show spectrum");
    t.check(
        REMEMBER,
        [258, 220, 176, 16],
        "Remember listening positions",
    );

    t.label(SHORTCUTS, [134, 56, 74, 12], "Controls for");
    t.list(SCOPE, 215, 53, 212);
    t.label(SHORTCUTS, [134, 86, 75, 12], "&Action");
    t.list(ACTION, 215, 83, 212);
    t.label(SHORTCUTS, [134, 116, 76, 12], "&Key");
    t.list(KEY, 215, 113, 85);
    t.check(CTRL, [309, 113, 55, 16], "Ctr&l");
    t.check(SHIFT, [372, 113, 55, 16], "Shi&ft");
    t.label(SHORTCUTS,[134,151,286,43],"Choose None to remove a binding. Ctrl and Shift can be combined with a letter, number, punctuation key or function key.");
    t.label(
        SHORTCUTS,
        [134, 205, 286, 32],
        "Reset restores the selected set of shortcuts. Save applies changes across all sections.",
    );

    t.label(FILES,[134,54,291,34],"Choose UltraPXL for individual extensions in Windows Default apps. If UltraPXL is not listed, use Open with in File Explorer.");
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
        "Open local photos, videos and audio files. Update checks run only when you request them.",
    );
    t.button(UPDATES, [134, 112, 126, 19], "Version and updates…");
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

    t.button(RESET, [10, 263, 102, 17], "&Reset section");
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
