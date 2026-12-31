//! The system owns menu tracking, keyboard navigation, cancellation and
//! accessibility. Customize only the rows, leaving their native strings intact.
use crate::{
    settings::paint::{Canvas, Mark, Smoothing, bgr, round_window, shortcut_columns},
    ui::Palette,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT, SIZE},
    Graphics::Gdi::*,
    UI::{
        Controls::{
            DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_CHECKED, ODS_DISABLED, ODS_GRAYED, ODS_NOACCEL,
            ODS_SELECTED, ODT_MENU,
        },
        HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

struct Row {
    parent: HMENU,
    index: u32,
    label: Vec<u16>,
    hint: Vec<u16>,
    hint_width: i32,
    submenu: bool,
    width: u32,
    height: u32,
}

struct Popup {
    colors: Palette,
    _drawing: Smoothing,
    dpi: u32,
    font: HFONT,
    background: HBRUSH,
    rows: Vec<Row>,
}

impl Popup {
    fn new(hwnd: HWND, dark: bool) -> Option<Self> {
        // SAFETY: obtain the menu font including Windows text and monitor scaling.
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            let mut metrics = NONCLIENTMETRICSW {
                cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
                ..Default::default()
            };
            if SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (&raw mut metrics).cast(),
                0,
                dpi,
            ) == 0
            {
                return None;
            }
            let colors = Palette::new(dark);
            let popup = Self {
                colors,
                _drawing: Smoothing::start(),
                dpi,
                // Keep the system font smoothing preference.
                font: CreateFontIndirectW(&metrics.lfMenuFont),
                background: CreateSolidBrush(bgr(colors.panel)),
                rows: Vec::new(),
            };
            (!popup.font.is_null() && !popup.background.is_null()).then_some(popup)
        }
    }

    fn px(&self, n: i32) -> i32 {
        (n * self.dpi as i32 + 48) / 96
    }

    fn style(&mut self, menu: HMENU, dc: HDC) {
        // SAFETY: all menus here are our own freshly built tree. Store an index
        // rather than a pointer so nested menus can grow the same table safely.
        unsafe {
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND,
                hbrBack: self.background,
                ..Default::default()
            };
            SetMenuInfo(menu, &info);
            for index in 0..GetMenuItemCount(menu).max(0) as u32 {
                let mut text = [0u16; 256];
                let mut item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_STRING | MIIM_SUBMENU,
                    dwTypeData: text.as_mut_ptr(),
                    cch: text.len() as u32,
                    ..Default::default()
                };
                if GetMenuItemInfoW(menu, index, 1, &mut item) == 0 {
                    continue;
                }
                if !item.hSubMenu.is_null() {
                    self.style(item.hSubMenu, dc);
                }
                let text = &text[..item.cch as usize];
                let mut parts = text.splitn(2, |c| *c == b'\t' as u16);
                let label = parts.next().unwrap_or_default();
                let hint = parts.next().unwrap_or_default();
                let mut size = SIZE::default();
                // Measure the two columns with the selected system menu font.
                // A literal tab has no reliable width in GetTextExtentPoint32.
                GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32, &mut size);
                let mut key = SIZE::default();
                if !hint.is_empty() {
                    GetTextExtentPoint32W(dc, hint.as_ptr(), hint.len() as i32, &mut key);
                }
                let width = size.cx
                    + self.px(34 + if item.hSubMenu.is_null() { 18 } else { 34 })
                    + if hint.is_empty() {
                        0
                    } else {
                        self.px(22) + key.cx
                    };
                let height = if item.fType & MFT_SEPARATOR != 0 {
                    self.px(9)
                } else {
                    self.px(32).max(size.cy.max(key.cy) + self.px(10))
                };
                item.fMask = MIIM_FTYPE | MIIM_DATA;
                item.fType |= MFT_OWNERDRAW;
                item.dwItemData = self.rows.len() + 1;
                if SetMenuItemInfoW(menu, index, 1, &item) != 0 {
                    self.rows.push(Row {
                        parent: menu,
                        index,
                        label: label.to_vec(),
                        hint: hint.to_vec(),
                        submenu: !item.hSubMenu.is_null(),
                        hint_width: key.cx,
                        width: width as u32,
                        height: height as u32,
                    });
                }
            }
        }
    }

    fn draw(&self, hwnd: HWND, row: &Row, item: &DRAWITEMSTRUCT) {
        let mut rect = item.rcItem;
        let p = self.colors;
        let c = Canvas::new(hwnd, item.hDC);
        let disabled = item.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
        let active = item.itemState & ODS_SELECTED != 0 && !disabled;
        // SAFETY: Canvas restores the borrowed DC before dropping the menu font.
        unsafe {
            FillRect(item.hDC, &rect, self.background);
            SelectObject(item.hDC, self.font);
        }
        let y = (rect.top + rect.bottom) / 2;
        if row.label.is_empty() {
            let line = RECT {
                left: rect.left + c.px(14),
                top: y,
                right: rect.right - c.px(14),
                bottom: y + c.px(1),
            };
            c.panel(line, 0, p.edge, p.edge);
            return;
        }
        if active {
            c.highlight(rect, p);
        }
        let ink = |color| if disabled { p.disabled } else { color };
        if item.itemState & ODS_CHECKED != 0 {
            c.mark(rect.left + c.px(18), y, ink(p.accent), Mark::Check);
        }
        if row.submenu {
            c.mark(rect.right - c.px(16), y, ink(p.text), Mark::Right);
        }
        rect.left += c.px(34);
        rect.right -= c.px(if row.submenu { 34 } else { 18 });
        let hide = if item.itemState & ODS_NOACCEL != 0 {
            DT_HIDEPREFIX
        } else {
            0
        };
        if !row.hint.is_empty() {
            let color = if active { p.accent } else { p.muted };
            let keys = shortcut_columns(&mut rect, row.hint_width, c.px(22));
            c.text(
                &row.hint,
                keys,
                ink(color),
                DT_RIGHT | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
        c.text(&row.label, rect, ink(p.text), hide | DT_END_ELLIPSIS);
    }

    fn mnemonic(&self, menu: HMENU, key: u16) -> Option<isize> {
        let key = char::from_u32(key.into())?;
        let mut matches = self
            .rows
            .iter()
            .filter(|r| {
                r.parent == menu
                    && r.label.windows(2).any(|p| {
                        p[0] == b'&' as u16
                            && char::from_u32(p[1].into())
                                .is_some_and(|c| c.eq_ignore_ascii_case(&key))
                    })
            })
            .filter(|r| {
                // SAFETY: synchronous query of our tracked native menu.
                unsafe {
                    GetMenuState(menu, r.index, MF_BYPOSITION) & (MF_DISABLED | MF_GRAYED) == 0
                }
            });
        let first = matches.next()?.index;
        let (action, index) = if let Some(second) = matches.next() {
            // The two F accelerators cycle between Folder and File actions.
            let selected = unsafe { GetMenuState(menu, first, MF_BYPOSITION) & MF_HILITE != 0 };
            (MNC_SELECT, if selected { second.index } else { first })
        } else {
            (MNC_EXECUTE, first)
        };
        Some(((action << 16) | index) as isize)
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: the popup and all submenus are destroyed before this point.
        unsafe {
            DeleteObject(self.font);
            DeleteObject(self.background);
        }
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    // SAFETY: installed only around the synchronous TrackPopupMenu call.
    // Windows provides the corresponding item struct for each message.
    unsafe {
        if !matches!(msg, WM_MENUCHAR | WM_MEASUREITEM | WM_DRAWITEM) {
            return DefSubclassProc(hwnd, msg, w, l);
        }
        let popup = &*(id as *const Popup);
        match msg {
            WM_MEASUREITEM if w == 0 && l != 0 => {
                let item = &mut *(l as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU
                    && let Some(row) = popup.rows.get(item.itemData.wrapping_sub(1))
                {
                    item.itemWidth = row.width;
                    item.itemHeight = row.height;
                    return 1;
                }
            }
            WM_DRAWITEM if w == 0 && l != 0 => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU
                    && let Some(row) = popup.rows.get(item.itemData.wrapping_sub(1))
                    && row.parent == item.hwndItem
                {
                    popup.draw(hwnd, row, item);
                    if row.index == 0 {
                        let window = WindowFromDC(item.hDC);
                        if !window.is_null() {
                            round_window(window);
                        }
                    }
                    if row.submenu {
                        // USER32 draws its triangle after WM_DRAWITEM on the
                        // same DC. Reserve only the trailing glyph area.
                        let r = item.rcItem;
                        ExcludeClipRect(item.hDC, r.right - popup.px(28), r.top, r.right, r.bottom);
                    }
                    return 1;
                }
            }
            WM_MENUCHAR => {
                if let Some(action) = popup.mnemonic(l as HMENU, w as u16) {
                    return action;
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

// SAFETY: caller transfers ownership of a valid menu tree.
pub(super) unsafe fn track(hwnd: HWND, menu: HMENU, x: i32, y: i32, dark: Option<bool>) -> i32 {
    unsafe {
        let mut installed = None;
        if let Some(popup) = dark.and_then(|dark| Popup::new(hwnd, dark)) {
            let dc = GetDC(hwnd);
            if !dc.is_null() {
                // Keep the subclass data at a stable address throughout tracking.
                let ptr = Box::into_raw(Box::new(popup));
                if SetWindowSubclass(hwnd, Some(callback), ptr as usize, 0) != 0 {
                    installed = Some(ptr);
                    let old = SelectObject(dc, (*ptr).font);
                    (*ptr).style(menu, dc);
                    SelectObject(dc, old);
                } else {
                    drop(Box::from_raw(ptr));
                }
                ReleaseDC(hwnd, dc);
            }
        }
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            x,
            y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        if let Some(ptr) = installed
            && (RemoveWindowSubclass(hwnd, Some(callback), ptr as usize) != 0
                || IsWindow(hwnd) == 0)
        {
            drop(Box::from_raw(ptr));
        }
        chosen
    }
}

#[test]
fn themed_rows_preserve_native_labels_checks_and_menu_keys() {
    use windows_sys::w;
    // SAFETY: a private, unshown menu tree. Draw on a memory bitmap only.
    unsafe {
        let owner = GetDesktopWindow();
        let mut popup = Popup::new(owner, true).unwrap();
        let menu = CreatePopupMenu();
        let sub = super::group(menu, "&File actions");
        AppendMenuW(menu, MF_GRAYED, 3, w!("&Copy"));
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(sub, MF_CHECKED, 4, w!("&Open\tCtrl+O"));

        let screen = GetDC(owner);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 600, 100);
        ReleaseDC(owner, screen);
        let previous = SelectObject(dc, bitmap);
        let font = SelectObject(dc, popup.font);
        popup.style(menu, dc);
        SelectObject(dc, font);
        assert_eq!(popup.rows.len(), 4);
        assert_eq!(GetSubMenu(menu, 0), sub);
        assert_eq!(GetMenuItemID(sub, 0), 4);
        assert_ne!(GetMenuState(sub, 0, MF_BYPOSITION) & MF_CHECKED, 0);
        let mut text = [0u16; 32];
        let n = GetMenuStringW(sub, 0, text.as_mut_ptr(), 32, MF_BYPOSITION);
        assert_eq!(
            String::from_utf16_lossy(&text[..n as usize]),
            "&Open\tCtrl+O"
        );
        let execute = Some((MNC_EXECUTE << 16) as isize);
        assert_eq!(popup.mnemonic(sub, b'o' as u16), execute);
        assert_eq!(popup.mnemonic(menu, b'F' as u16), execute);
        assert_eq!(popup.mnemonic(menu, b'c' as u16), None);
        assert_eq!(popup.mnemonic(menu, b'o' as u16), None);
        let row = &popup.rows[0];
        assert_eq!(String::from_utf16_lossy(&row.hint), "Ctrl+O");
        assert!(row.height > popup.rows.last().unwrap().height);
        assert!(row.hint_width > 0);
        assert!(row.width as i32 >= row.hint_width + popup.px(74));
        let draw = DRAWITEMSTRUCT {
            hDC: dc,
            itemState: ODS_SELECTED | ODS_CHECKED,
            rcItem: RECT {
                right: 600,
                bottom: row.height as i32,
                ..Default::default()
            },
            ..Default::default()
        };
        popup.draw(owner, row, &draw);
        assert_eq!(GetPixel(dc, 0, 0), bgr(popup.colors.panel));
        assert_eq!(GetPixel(dc, 260, 12), bgr(popup.colors.hover));
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        DestroyMenu(menu);
    }
}

#[test]
fn popup_respects_windows_menu_font_smoothing() {
    // SAFETY: both system queries fill fixed-size stack buffers at the same DPI.
    unsafe {
        let popup = Popup::new(GetDesktopWindow(), true).unwrap();
        let mut expected = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        assert_ne!(
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                expected.cbSize,
                (&raw mut expected).cast(),
                0,
                popup.dpi
            ),
            0
        );
        let mut actual = LOGFONTW::default();
        assert_ne!(
            GetObjectW(
                popup.font,
                size_of::<LOGFONTW>() as i32,
                (&raw mut actual).cast()
            ),
            0
        );
        assert_eq!(actual.lfQuality, expected.lfMenuFont.lfQuality);
    }
}
