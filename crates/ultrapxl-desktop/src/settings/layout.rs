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

pub(super) const WIDTH: u16 = 352;
pub(crate) const HEADER: u16 = 26;
pub(super) const SECTIONS: [(u16, u16, &str); 3] = [
    (HEADER, 110, "Viewing"),
    (116, 208, "Browsing"),
    (214, 283, "Keyboard shortcuts"),
];

pub(super) fn dialog() -> Vec<u32> {
    // Present the dialog and its child windows together on a palette change.
    let mut t = Template::new("UltraPXL settings", WIDTH, 310, WS_EX_COMPOSITED);
    t.item(CLOSE, BUTTON, 0, [WIDTH - 28, 5, 18, 16], "Close");
    t.check(DARK, [18, 42, 151, 15], "&Dark theme");
    t.check(TOP, [182, 42, 151, 15], "Always on &top");
    t.check(GRID, [18, 58, 151, 15], "Transparency &grid");
    t.check(STRIP, [182, 58, 151, 15], "Thumbnail stri&p");
    t.check(WHEEL, [18, 74, 151, 15], "&Wheel changes images");
    t.check(RAW_PREVIEW, [182, 74, 151, 15], "RAW camera previews");
    t.check(SYSTEM, [18, 90, 151, 15], "Follow Windows theme");
    t.check(KEEP, [182, 90, 151, 15], "Keep zoom and pan");

    t.label(22, 136, 88, "S&ort by");
    t.list(SORT, 120, 133, 100);
    t.check(DESC, [232, 132, 101, 15], "D&escending");
    t.label(22, 154, 88, "&Held arrow keys");
    t.list(SPEED, 120, 151, 100);
    t.label(22, 172, 88, "Slideshow &interval");
    t.item(
        INTERVAL,
        EDIT,
        WS_TABSTOP | ES_NUMBER as u32,
        [126, 172, 88, 10],
        "",
    );
    t.label(236, 172, 96, "ms (250 to 600000)");
    t.label(22, 190, 88, "Wheel zoom step");
    t.list(ZOOM, 120, 187, 100);
    t.check(LOOP, [232, 186, 101, 15], "Loop slideshow");

    // Labels must end before the controls when children paint in reverse order.
    t.label(22, 230, 100, "&Action");
    t.list(ACTION, 22, 242, 132);
    t.label(164, 230, 65, "&Key");
    t.list(KEY, 164, 242, 65);
    t.check(CTRL, [239, 242, 43, 14], "Ctr&l");
    t.check(SHIFT, [288, 242, 43, 14], "Shi&ft");
    t.item(NOTE, STATIC, 0, [22, 261, 213, 20], "");
    t.item(
        RESET,
        BUTTON,
        WS_TABSTOP,
        [239, 260, 92, 16],
        "&Reset shortcuts",
    );

    t.check(MEMORY, [12, 288, 145, 16], "Show RA&M usage");
    t.item(
        IDOK,
        BUTTON,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [222, 288, 56, 16],
        "&Save",
    );
    t.item(IDCANCEL, BUTTON, WS_TABSTOP, [284, 288, 56, 16], "Cancel");
    t.finish()
}
