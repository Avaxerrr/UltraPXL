//! Standard Win32 dialog template. Dialog units follow the native font and DPI.
use crate::shell::wide;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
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
    pub(crate) fn control(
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

    pub(crate) fn button(&mut self, id: i32, area: [u16; 4], text: &str) {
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
