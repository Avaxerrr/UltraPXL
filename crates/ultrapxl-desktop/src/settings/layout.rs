//! Standard Win32 dialog template. Dialog units follow the native font and DPI.
use super::*;
const BUTTON: u16 = 0x80;
const EDIT: u16 = 0x81;
const STATIC: u16 = 0x82;
const COMBO: u16 = 0x85;

struct Template(Vec<u16>);

impl Template {
    fn item(&mut self, id: i32, class: u16, flags: u32, area: [u16; 4], label: &str) {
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

    fn group(&mut self, area: [u16; 4], label: &str) {
        self.item(-1, BUTTON, BS_GROUPBOX as u32, area, label);
    }

    fn label(&mut self, x: u16, y: u16, width: u16, text: &str) {
        self.item(-1, STATIC, 0, [x, y, width, 12], text);
    }

    fn check(&mut self, id: i32, area: [u16; 4], text: &str) {
        self.item(id, BUTTON, BS_AUTOCHECKBOX as u32 | WS_TABSTOP, area, text);
    }

    fn list(&mut self, id: i32, x: u16, y: u16, width: u16) {
        self.item(
            id,
            COMBO,
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
            [x, y, width, 110],
            "",
        );
    }

    fn finish(mut self) -> Vec<u32> {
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

pub(super) fn dialog() -> Vec<u32> {
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_CENTER | DS_SETFONT | DS_MODALFRAME) as u32;
    let mut t = Template(vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        288,
        294,
        0,
        0,
    ]);
    t.0.extend(wide("UltraPXL settings"));
    t.0.push(9);
    t.0.extend(wide("Segoe UI"));

    t.group([8, 6, 272, 77], "Viewing");
    t.check(DARK, [18, 18, 108, 12], "&Dark theme");
    t.check(TOP, [148, 18, 116, 12], "Always on &top");
    t.check(GRID, [18, 34, 116, 12], "Transparency &grid");
    t.check(STRIP, [148, 34, 116, 12], "Thumbnail stri&p");
    t.check(WHEEL, [18, 50, 127, 12], "&Wheel changes images");
    t.check(RAW_PREVIEW, [148, 50, 116, 12], "RAW camera previews");

    t.check(SYSTEM, [18, 66, 128, 12], "Follow Windows theme");
    t.check(KEEP, [148, 66, 122, 12], "Keep zoom and pan");
    t.group([8, 88, 272, 91], "Browsing");
    t.label(18, 102, 78, "S&ort by");
    t.list(SORT, 100, 100, 93);
    t.check(DESC, [203, 101, 74, 12], "D&escending");
    t.label(18, 121, 78, "&Held arrow keys");
    t.list(SPEED, 100, 119, 93);
    t.label(18, 140, 78, "Slideshow &interval");
    t.item(
        INTERVAL,
        EDIT,
        WS_BORDER | WS_TABSTOP | ES_NUMBER as u32,
        [100, 138, 54, 14],
        "",
    );
    t.label(160, 140, 113, "ms (250 to 600000)");

    t.label(18, 159, 80, "Wheel zoom step");
    t.list(ZOOM, 100, 157, 72);
    t.check(LOOP, [180, 158, 98, 12], "Loop slideshow");
    t.group([8, 184, 272, 77], "Keyboard shortcuts");
    t.label(18, 198, 76, "&Action");
    t.list(ACTION, 18, 211, 122);
    t.label(148, 198, 55, "&Key");
    t.list(KEY, 148, 211, 48);
    t.check(CTRL, [202, 212, 32, 12], "Ctr&l");
    t.check(SHIFT, [236, 212, 38, 12], "Shi&ft");
    t.item(NOTE, STATIC, 0, [18, 232, 172, 26], "");
    t.item(
        RESET,
        BUTTON,
        WS_TABSTOP,
        [195, 234, 76, 16],
        "&Reset shortcuts",
    );

    t.item(
        IDOK,
        BUTTON,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [163, 269, 56, 17],
        "&Save",
    );
    t.item(IDCANCEL, BUTTON, WS_TABSTOP, [224, 269, 56, 17], "Cancel");
    t.finish()
}
