//! Native editor session. The owning viewer stays alive behind the dialog.
//! All decoder work and encoder launches run off the window thread.
use super::{
    fields::{Field, Form, Page, Row},
    worker::{Done, Task, Worker},
    *,
};
use crate::{
    runtime,
    shell::{self, wide},
    ui::dialog::{
        self as paint, BUTTON, CLOSE, COMBO, Canvas, EDIT, Face, STATIC, Template, Theme, area,
    },
};
use std::{
    cell::RefCell,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{Dialogs::*, EM_SETLIMITTEXT, EM_SETSEL},
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
mod buttons;
mod crop;
mod operations;
mod pointer;
mod view;
use operations::Player;
use pointer::Drag;

const UNDO: i32 = 601;
const REDO: i32 = 602;
const RESET: i32 = 603;
const COMPARE: i32 = 604;
const SAMPLE: i32 = 605;
const SAVE: i32 = 606;
const SAVE_AS: i32 = 607;
const EXTRA: i32 = 608;
const EXTRA2: i32 = 609;
const APPLY_CROP: i32 = 610;
const TAB: i32 = 620;
const INPUT: i32 = 640;
const CHOICE: i32 = 660;
const SCREEN: i32 = 690;
const SWATCH: i32 = 691;
const ROWS: usize = 10;
const SWITCH: i32 = 680;
const W: u16 = 664;
const H: u16 = 332;
const RAIL: u16 = 48;
const PANEL: u16 = 474;
const TOP: u16 = 28;
const BOTTOM: u16 = 308;
const VALUE: u16 = 570;
const RIGHT: u16 = W - 12;
const SLIDER_START: u16 = PANEL + 13;
const SLIDER_END: u16 = RIGHT - 45;
const BAR: u16 = 279;
const VIDEO_BOTTOM: u16 = 220;
const CANVAS: [u16; 4] = [RAIL + 9, TOP + 9, PANEL - RAIL - 18, VIDEO_BOTTOM - TOP - 9];
fn input_x(field: &Row) -> u16 {
    if field.slider.is_some() {
        RIGHT - 37
    } else {
        VALUE
    }
}
fn row_y(i: usize) -> u16 {
    57 + 22 * i as u16
}
fn rail_y(kind: Kind, i: usize) -> u16 {
    let first = Page::pages(kind).len() - 3;
    if i < first {
        36 + i as u16 * 36
    } else {
        195 + (i - first) as u16 * 36
    }
}
// Dialog units scale with the chosen native font. Reserve space for the
// taskbar on the monitor that owns the viewer.
fn font_points(width: i32, height: i32) -> u16 {
    if width < 1010 || height < 605 {
        7
    } else if width < 1170 || height < 685 {
        8
    } else {
        9
    }
}
fn template(kind: Kind, points: u16) -> Vec<u32> {
    let mut t = Template::new("UltraPXL Quick Edit", W, H, WS_EX_COMPOSITED);
    t.point_size(points);
    let button = WS_TABSTOP | BS_OWNERDRAW as u32;
    for (i, page) in Page::pages(kind).iter().enumerate() {
        t.item(
            TAB + i as i32,
            BUTTON,
            button,
            [4, rail_y(kind, i), RAIL - 8, 32],
            page.title(),
        );
    }
    for (id, rect, text) in [
        (UNDO, [245, 6, 43, 16], "Undo"),
        (REDO, [289, 6, 43, 16], "Redo"),
        (RESET, [336, 6, 47, 16], "Reset"),
        (SAVE, [443, 6, 62, 16], "Save edits"),
        (SAVE_AS, [507, 6, 52, 16], "Save as…"),
        (IDOK, [565, 5, 64, 18], "Export…"),
        (IDCANCEL, [W - 27, 5, 22, 18], "Close"),
        (APPLY_CROP, [PANEL - 262, 285, 78, 17], "Apply crop"),
        (COMPARE, [PANEL - 180, 285, 76, 17], "Original"),
        (
            SAMPLE,
            [PANEL - 99, 285, 89, 17],
            if kind == Kind::Photo {
                "Test compression"
            } else {
                "Play preview"
            },
        ),
        (EXTRA, [PANEL + 9, 285, 88, 17], ""),
        (EXTRA2, [PANEL + 100, 285, 81, 17], ""),
    ] {
        t.item(id, BUTTON, button, rect, text);
    }
    t.item(
        SWATCH,
        BUTTON,
        button,
        [VALUE - 23, 57, 19, 15],
        "Choose color",
    );
    for i in 0..ROWS {
        let y = row_y(i);
        t.item(
            INPUT + i as i32,
            EDIT,
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            [VALUE + 5, y + 2, RIGHT - VALUE - 10, 11],
            "",
        );
        t.item(
            CHOICE + i as i32,
            COMBO,
            WS_TABSTOP
                | WS_VSCROLL
                | (CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32,
            [VALUE, y, RIGHT - VALUE, 115],
            "",
        );
        t.item(
            SWITCH + i as i32,
            BUTTON,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            [RIGHT - 28, y, 28, 15],
            "",
        );
    }
    t.item(SCREEN, STATIC, 0, CANVAS, "");
    t.finish()
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Opening,
    Idle,
    Preview,
    Sample,
    Compression,
    Saving,
    Review,
    Export,
}
struct Session {
    h: HWND,
    dark: bool,
    s: Selection,
    form: Form,
    page: Page,
    framing: bool,
    rows: Vec<Row>,
    revision: Option<runtime::Revision>,
    project: Option<PathBuf>,
    saved: Recipe,
    history: Vec<Recipe>,
    future: Vec<Recipe>,
    typing: Option<(usize, Recipe)>,
    invalid: Option<usize>,
    surface: Option<view::Surface>,
    image: Option<Preview>,
    encoded: Option<(Recipe, u64)>,
    strip: Option<Preview>,
    thumbnails: Option<worker::Filmstrip>,
    bins: [u32; 128],
    histogram: bool,
    compare: bool,
    note: String,
    warning: bool,
    drag: Option<Drag>,
    worker: Worker,
    state: State,
    refresh_at: Option<Instant>,
    done: bool,
    after_save: bool,
    player: Option<Player>,
    wave: Option<runtime::audio::analysis::Job>,
    timer_on: bool,
    last_percent: u8,
}

fn confirm(h: HWND, msg: &str) -> bool {
    // SAFETY: modal call copies both strings for display.
    unsafe {
        MessageBoxW(
            h,
            wide(msg).as_ptr(),
            wide("UltraPXL Quick Edit").as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}
fn set(h: HWND, id: i32, s: &str) {
    // SAFETY: native controls copy the supplied text.
    unsafe {
        SetDlgItemTextW(h, id, wide(s).as_ptr());
    }
}
fn text(h: HWND, id: i32) -> String {
    let mut buf = [0u16; 1025];
    // SAFETY: GetDlgItemTextW bounds writes by the supplied capacity.
    let n = unsafe { GetDlgItemTextW(h, id, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n as usize])
}
fn visible(h: HWND, id: i32, on: bool) {
    // SAFETY: controls belong to this editor.
    unsafe {
        ShowWindow(GetDlgItem(h, id), if on { SW_SHOWNA } else { SW_HIDE });
    }
}

// Owner-draw notifications can re-enter during an edit. The kind and theme
// stay fixed for the lifetime of this dialog and require no session borrow.
struct Dialog {
    kind: Kind,
    dark: bool,
    session: RefCell<Session>,
}
impl Dialog {
    fn new(session: Session) -> Self {
        Self {
            kind: session.s.kind,
            dark: session.dark,
            session: RefCell::new(session),
        }
    }
}

pub(crate) fn show(owner: HWND, mut s: Selection, mut path: Option<PathBuf>, dark: bool) {
    if let Some(p) = &mut path {
        *p = std::path::absolute(&*p).unwrap_or_else(|_| p.clone());
        let doc = match project::load(p) {
            Ok(v) => v,
            Err(e) => {
                shell::warn(owner, &e);
                return;
            }
        };
        if p.parent() != doc.source.parent()
            && !confirm(
                owner,
                &format!(
                    "Open the source referenced by this project?\n\n{}",
                    doc.source.display()
                ),
            )
        {
            return;
        }
        s = Selection {
            path: doc.source,
            kind: doc.kind,
            ..Default::default()
        };
    }
    s.path = std::path::absolute(&s.path).unwrap_or(s.path);
    let k = s.kind;
    let state = match Session::new(s, path, dark) {
        Ok(session) => Dialog::new(session),
        Err(e) => {
            shell::warn(owner, &e);
            return;
        }
    };
    let _drawing = paint::Smoothing::start();
    // SAFETY: state and template live through the private modal loop. Native
    // notifications can re-enter the callback but never alias a mutable borrow.
    unsafe {
        let dpi = if owner.is_null() {
            windows_sys::Win32::UI::HiDpi::GetDpiForSystem()
        } else {
            windows_sys::Win32::UI::HiDpi::GetDpiForWindow(owner)
        }
        .max(96) as i32;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let points = if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) != 0
        {
            let r = monitor.rcWork;
            font_points((r.right - r.left) * 96 / dpi, (r.bottom - r.top) * 96 / dpi)
        } else {
            9
        };
        let template = template(k, points);
        let h = CreateDialogIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            template.as_ptr().cast(),
            owner,
            Some(callback),
            (&raw const state) as isize,
        );
        if h.is_null() {
            shell::warn(owner, "Could not create Quick Edit.");
            return;
        }
        crate::window::instances::set_icon(h, 4);
        if owner.is_null() {
            crate::window::instances::editor_group(h, true);
        } else {
            EnableWindow(owner, 0);
        }
        ShowWindow(h, SW_SHOW);
        let mut msg = MSG::default();
        while IsWindow(h) != 0 && !state.session.borrow().done {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            if (msg.hwnd == h || IsChild(h, msg.hwnd) != 0)
                && matches!(msg.message, WM_KEYDOWN | WM_KEYUP)
            {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let key = msg.wParam as u16;
                if matches!(key, VK_OEM_COMMA | VK_OEM_PERIOD)
                    && !(INPUT..INPUT + ROWS as i32).contains(&GetDlgCtrlID(msg.hwnd))
                {
                    if msg.message == WM_KEYDOWN {
                        state.session.borrow_mut().step(key == VK_OEM_PERIOD)
                    }
                    continue;
                }
                if key == VK_ESCAPE && matches!(state.session.borrow().drag, Some(Drag::Crop(_))) {
                    if msg.message == WM_KEYDOWN {
                        state.session.borrow_mut().pointer(WM_CAPTURECHANGED, 0, 0);
                    }
                    continue;
                }
                let action = match key {
                    VK_RETURN
                        if !ctrl
                            && state.session.borrow().framing
                            && (msg.hwnd == h
                                || (INPUT..INPUT + ROWS as i32)
                                    .contains(&GetDlgCtrlID(msg.hwnd))) =>
                    {
                        APPLY_CROP
                    }
                    VK_Z if ctrl && !shift => UNDO,
                    VK_Y | VK_Z if ctrl => REDO,
                    VK_S if ctrl && shift => SAVE_AS,
                    VK_S if ctrl => SAVE,
                    VK_E if ctrl && shift => IDOK,
                    VK_RETURN if ctrl => IDOK,
                    _ => 0,
                };
                if action != 0 {
                    if msg.message == WM_KEYDOWN && msg.lParam & (1 << 30) == 0 {
                        SendMessageW(h, WM_COMMAND, action as usize, 0);
                    }
                    continue;
                }
                if key == VK_SPACE
                    && !(INPUT..=SWATCH).contains(&GetDlgCtrlID(msg.hwnd))
                    && state.kind != Kind::Audio
                    && !ctrl
                    && !shift
                {
                    if msg.lParam & (1 << 30) == 0 || msg.message == WM_KEYUP {
                        state
                            .session
                            .borrow_mut()
                            .compare(msg.message == WM_KEYDOWN)
                    }
                    continue;
                }
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        state.session.borrow_mut().stop_sample();
        if owner.is_null() {
            crate::window::instances::editor_group(h, false);
        } else {
            EnableWindow(owner, 1);
        }
        DestroyWindow(h);
        if !owner.is_null() {
            SetActiveWindow(owner);
        }
    }
}

unsafe extern "system" fn callback(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: the pointer is installed at creation and removed before the
    // stack owner goes away. Paint is deferred during synchronous edits.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        }
        let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
        let Some(dialog) = ptr.as_ref() else { return 0 };
        let cell = &dialog.session;
        // Native controls can synchronously request an erase while a slider
        // or timeline update holds the session. Never let DefDlgProc clear
        // the last frame. Only WM_PAINT presents a new one.
        if msg == WM_ERASEBKGND {
            SetWindowLongPtrW(h, DWLP_MSGRESULT as i32, 1);
            return 1;
        }
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            if !dc.is_null()
                && let Ok(mut d) = cell.try_borrow_mut()
            {
                d.present(dc, ps.rcPaint);
            }
            EndPaint(h, &ps);
            return 1;
        }
        if msg == WM_PRINTCLIENT && wp != 0 {
            if let Ok(d) = cell.try_borrow() {
                d.paint(wp as HDC);
            }
            return 1;
        }
        if msg == WM_DRAWITEM && lp != 0 {
            let item = &*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            return if buttons::draw(h, dialog.kind, dialog.dark, item) {
                1
            } else {
                paint::draw_item(item, dialog.dark, None)
            };
        }
        if msg == WM_NCHITTEST {
            let mut pt = windows_sys::Win32::Foundation::POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut pt);
            if pt.y >= 0
                && pt.y < area(h, 0, 0, 0, TOP).bottom
                && ChildWindowFromPointEx(h, pt, CWP_SKIPINVISIBLE) == h
            {
                SetWindowLongPtrW(h, DWLP_MSGRESULT as i32, HTCAPTION as isize);
                return 1;
            }
            return 0;
        }
        if matches!(
            msg,
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC
        ) {
            let p = paint::colors(dialog.dark);
            return paint::control_colors(
                wp as HDC,
                p.text,
                if msg == WM_CTLCOLOREDIT {
                    p.title
                } else {
                    p.panel
                },
            );
        }
        let Ok(mut d) = cell.try_borrow_mut() else {
            return 0;
        };
        let result = match msg {
            WM_INITDIALOG => {
                d.h = h;
                paint::round_window(h);
                for id in [
                    UNDO, REDO, RESET, COMPARE, SAMPLE, SAVE, SAVE_AS, EXTRA, EXTRA2, IDOK,
                    IDCANCEL, SWATCH, APPLY_CROP,
                ]
                .into_iter()
                .chain(TAB..TAB + Page::pages(d.s.kind).len() as i32)
                {
                    buttons::init(h, id)
                }
                for i in 0..ROWS as i32 {
                    SendDlgItemMessageW(h, INPUT + i, EM_SETLIMITTEXT, 256, 0);
                    let combo = GetDlgItem(h, CHOICE + i);
                    paint::dropdown::init(combo, d.dark);
                    paint::dropdown::size(combo, area(h, 0, 0, 0, 14).bottom);
                    paint::attach(combo, &Face::Choice, Theme::Fixed(d.dark));
                    paint::attach(
                        GetDlgItem(h, SWITCH + i),
                        &Face::Switch,
                        Theme::Fixed(d.dark),
                    );
                }
                visible(h, SCREEN, false);
                visible(h, COMPARE, d.s.kind != Kind::Audio);
                d.rebuild();
                let init = Task::Init(d.project.clone());
                d.run(init, State::Opening);
                1
            }
            WM_SETCURSOR if wp == h as usize && lp as u16 == HTCLIENT as u16 && d.cursor() => {
                SetWindowLongPtrW(h, DWLP_MSGRESULT as i32, 1);
                1
            }
            WM_CLOSE => {
                d.close();
                1
            }
            WM_COMMAND => {
                d.command(wp as u16 as i32, (wp >> 16) as u32);
                1
            }
            WM_TIMER if wp == 1 => {
                d.tick();
                1
            }
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_CAPTURECHANGED => {
                d.pointer(msg, lp as i16 as i32, (lp >> 16) as i16 as i32);
                1
            }
            WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 && d.compare => {
                d.compare(false);
                0
            }
            _ => 0,
        };
        // Synchronous control messages can arrive while GetMessage waits.
        if d.done {
            PostMessageW(h, WM_NULL, 0, 0);
        }
        result
    }
}
impl Session {
    fn new(s: Selection, path: Option<PathBuf>, dark: bool) -> Result<Self, String> {
        let k = s.kind;
        let r = Recipe {
            edits: s.edits.clone(),
            output: recommended(k, &s.path),
        };
        Ok(Self {
            h: null_mut(),
            dark,
            form: Form::new(r.clone(), s.at),
            page: Page::pages(k)[0],
            framing: false,
            s,
            rows: vec![],
            saved: r,
            project: path,
            revision: None,
            history: vec![],
            future: vec![],
            typing: None,
            invalid: None,
            surface: None,
            image: None,
            encoded: None,
            strip: None,
            thumbnails: None,
            bins: [0; 128],
            histogram: false,
            compare: false,
            drag: None,
            note: "Reading original…".into(),
            warning: false,
            worker: Worker::new()?,
            state: State::Opening,
            refresh_at: None,
            done: false,
            after_save: false,
            player: None,
            wave: None,
            timer_on: false,
            last_percent: 0,
        })
    }
    fn invalidate(&self) {
        // SAFETY: invalidation schedules a paint after the message handler.
        unsafe {
            let edited = self
                .typing
                .as_ref()
                .is_some_and(|(_, original)| *original != self.form.r);
            for (id, available) in [
                (
                    UNDO,
                    edited || self.invalid.is_some() || !self.history.is_empty(),
                ),
                (REDO, !edited && !self.future.is_empty()),
            ] {
                let button = GetDlgItem(self.h, id);
                let enabled = !self.busy() && available;
                if (IsWindowEnabled(button) != 0) != enabled {
                    EnableWindow(button, enabled as i32);
                }
            }
            InvalidateRect(self.h, std::ptr::null(), 0);
        }
    }
    fn status(&mut self, note: impl Into<String>, warning: bool) {
        self.warning = warning;
        self.note = note.into();
        self.invalidate();
    }
    fn remember(&mut self, old: Recipe) {
        if self.form.r != old {
            if self.history.len() == 50 {
                self.history.remove(0);
            }
            self.history.push(old);
            self.future.clear();
        }
    }
    fn commit(&mut self) {
        if let Some((_, before)) = self.typing.take() {
            self.remember(before)
        }
    }
    fn sync_switch(&self, index: usize, field: &Row) {
        // SAFETY: the child is a native checkbox owned by this dialog.
        unsafe {
            SendDlgItemMessageW(
                self.h,
                SWITCH + index as i32,
                BM_SETCHECK,
                usize::from(field.value == "Yes"),
                0,
            );
        }
    }
    fn rebuild(&mut self) {
        self.invalid = None;
        self.rows = self
            .form
            .rows(self.s.kind, self.page, None)
            .unwrap_or_default();
        let h = self.h;
        for (i, &page) in Page::pages(self.s.kind).iter().enumerate() {
            buttons::select(h, TAB + i as i32, self.page == page);
        }
        for i in 0..ROWS as i32 {
            let row = self.rows.get(i as usize);
            let combo = row.is_some_and(|r| !r.options.is_empty());
            visible(h, INPUT + i, row.is_some() && !combo);
            let switch = row.is_some_and(Row::is_switch);
            visible(h, CHOICE + i, combo && !switch);
            visible(h, SWITCH + i, switch);
            if let Some(field) = row {
                if switch {
                    set(h, SWITCH + i, field.label);
                    self.sync_switch(i as usize, field);
                } else if combo {
                    // SAFETY: the native list synchronously copies each option.
                    unsafe {
                        SendDlgItemMessageW(h, CHOICE + i, CB_RESETCONTENT, 0, 0);
                        for s in &field.options {
                            let display = if s.is_empty() {
                                "Choose preset".into()
                            } else {
                                field.display(s)
                            };
                            SendDlgItemMessageW(
                                h,
                                CHOICE + i,
                                CB_ADDSTRING,
                                0,
                                wide(display).as_ptr() as isize,
                            );
                        }
                        let index = field
                            .options
                            .iter()
                            .position(|s| s == &field.value)
                            .unwrap_or_default();
                        SendDlgItemMessageW(h, CHOICE + i, CB_SETCURSEL, index, 0);
                    }
                } else {
                    let y = row_y(i as usize);
                    let left = input_x(field);
                    let r = area(h, left + 5, y + 2, RIGHT - 5, y + 13);
                    // SAFETY: reflow numeric entries without moving keyboard focus.
                    unsafe {
                        SetWindowPos(
                            GetDlgItem(h, INPUT + i),
                            null_mut(),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        );
                    }
                    set(h, INPUT + i, &field.value);
                }
            }
        }
        if let Some((i, color)) = self
            .rows
            .iter()
            .enumerate()
            .find_map(|(i, r)| r.color().map(|c| (i, c)))
        {
            let y = row_y(i);
            let r = area(h, VALUE - 23, y, VALUE - 4, y + 15);
            // SAFETY: swatch belongs to this editor. The color is a packed RGB value.
            unsafe {
                let swatch = GetDlgItem(h, SWATCH);
                SetWindowLongPtrW(swatch, GWLP_USERDATA, color as isize);
                SetWindowPos(
                    swatch,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                );
                InvalidateRect(swatch, std::ptr::null(), 0);
            }
        } else {
            visible(h, SWATCH, false);
        }
        visible(h, APPLY_CROP, self.page == Page::Transform);
        buttons::Toggle::Crop.set(h, self.framing);
        let (first, second) = match self.page {
            Page::Adjust => (
                "Reset adjustments",
                if self.histogram {
                    "Hide histogram"
                } else {
                    "Histogram"
                },
            ),
            Page::Transform => (
                "Clear crop",
                if self.form.precise {
                    "Back to size"
                } else {
                    "Exact crop…"
                },
            ),
            Page::Markup => ("Remove last", "Clear markup"),
            Page::Trim => ("Set start here", "Set end here"),
            Page::Tags => ("Choose cover…", "Clear cover"),
            Page::Export => ("Recommended", "Advanced…"),
            Page::Advanced => ("Recommended", "Back to export"),
            Page::Presets => ("Save preset", "Use defaults"),
        };
        set(h, EXTRA, first);
        set(h, EXTRA2, second);
        visible(h, EXTRA2, !second.is_empty());
        self.invalidate()
    }
    /// Preserve the caret and any partial text in the field being edited.
    fn sync_dependents(&self, edited: usize, previous: &[Row]) {
        for (index, row) in self.rows.iter().enumerate() {
            if index == edited
                || previous
                    .get(index)
                    .is_some_and(|old| old.value == row.value)
            {
                continue;
            }
            if row.is_switch() {
                self.sync_switch(index, row);
            } else if row.options.is_empty() {
                set(self.h, INPUT + index as i32, &row.value);
            } else if let Some(choice) = row.options.iter().position(|v| v == &row.value) {
                // SAFETY: only the selected value changed in this existing native list.
                unsafe {
                    SendDlgItemMessageW(self.h, CHOICE + index as i32, CB_SETCURSEL, choice, 0);
                }
            }
        }
    }
    fn change(&mut self, i: usize, v: &str, combo: bool) {
        let field = self.rows.get(i).map(|row| row.field);
        if field == Some(Field::Playhead) {
            self.stop_sample();
        }
        if let Some(other) = self.invalid.filter(|x| *x != i)
            && let Some(row) = self.rows.get(other)
        {
            set(self.h, INPUT + other as i32, &row.value);
        }
        let mut next = self.form.clone();
        let rows = match next.rows(self.s.kind, self.page, Some((i, v))) {
            Err(e) => {
                self.invalid = Some(i);
                self.status(e, true);
                return;
            }
            Ok(rows) => rows,
        };
        self.invalid = None;
        self.note.clear();
        self.warning = false;
        if self.typing.as_ref().is_none_or(|(n, _)| *n != i) {
            self.commit();
            self.typing = Some((i, self.form.r.clone()))
        }
        if self.page == Page::Transform {
            let ratio_changed = next.ratio != self.form.ratio;
            let orientation_changed = next.r.edits.turns != self.form.r.edits.turns;
            if ratio_changed || orientation_changed && next.ratio != "free" {
                if next.ratio != "free" {
                    let frame = crop::Frame::new(&next.r.edits, self.s.dim);
                    next.r.edits.crop = frame.preset(&next.r.edits, &next.ratio);
                }
                self.set_frame(true);
            } else if self.form.precise {
                next.ratio = "free".into();
                self.set_frame(true);
            } else if next.r.edits.straighten != self.form.r.edits.straighten {
                self.set_frame(false);
            }
        }
        let changed = next.r.edits != self.form.r.edits
            || next.at != self.form.at
            || (self.s.kind == Kind::Photo && next.r.output != self.form.r.output);
        self.form = next;
        let previous = std::mem::replace(&mut self.rows, rows);
        if let Some(color) = self.rows.get(i).and_then(Row::color) {
            // SAFETY: refresh only the swatch during text entry.
            unsafe {
                let swatch = GetDlgItem(self.h, SWATCH);
                SetWindowLongPtrW(swatch, GWLP_USERDATA, color as isize);
                InvalidateRect(swatch, std::ptr::null(), 0);
            }
        }
        if combo {
            self.commit();
            self.rebuild()
        } else if matches!(self.page, Page::Transform | Page::Export) {
            self.sync_dependents(i, &previous);
        }
        if changed && !(self.framing && (self.form.precise || field == Some(Field::CropRatio))) {
            if self.compare {
                self.compare(false)
            }
            self.preview(130)
        }
        self.invalidate();
    }
    fn command(&mut self, id: i32, event: u32) {
        if self.drag.is_some() {
            return;
        }
        if matches!(id, IDCANCEL | CLOSE) {
            self.close();
            return;
        }
        if self.busy() {
            return;
        }
        if (INPUT..INPUT + ROWS as i32).contains(&id) {
            let i = (id - INPUT) as usize;
            if event == EN_CHANGE {
                self.change(i, &text(self.h, id), false)
            }
            if event == EN_KILLFOCUS {
                self.commit();
                self.invalidate()
            }
            if event == EN_SETFOCUS {
                // SAFETY: selects the contents of this edit control.
                unsafe {
                    PostMessageW(GetDlgItem(self.h, id), EM_SETSEL, 0, -1);
                }
                self.invalidate();
            }
            return;
        }
        if id == SWATCH && event == 0 {
            if let Some((i, color)) = self
                .rows
                .iter()
                .enumerate()
                .find_map(|(i, r)| r.color().map(|c| (i, c)))
            {
                let mut custom = [0xffffffu32; 16];
                let mut dialog = CHOOSECOLORW {
                    lStructSize: size_of::<CHOOSECOLORW>() as u32,
                    hwndOwner: self.h,
                    rgbResult: paint::bgr(color),
                    lpCustColors: custom.as_mut_ptr(),
                    Flags: CC_RGBINIT | CC_FULLOPEN,
                    ..Default::default()
                };
                // SAFETY: the custom colors live for the synchronous native picker.
                if unsafe { ChooseColorW(&mut dialog) } != 0 {
                    self.commit();
                    self.change(i, &format!("#{:06X}", paint::bgr(dialog.rgbResult)), true);
                }
            }
            return;
        }
        if (SWITCH..SWITCH + ROWS as i32).contains(&id) && event == 0 {
            let i = (id - SWITCH) as usize;
            if self.rows.get(i).is_some_and(Row::is_switch) {
                // SAFETY: BS_AUTOCHECKBOX has applied the click before notification.
                let checked = unsafe { SendDlgItemMessageW(self.h, id, BM_GETCHECK, 0, 0) != 0 };
                self.change(i, if checked { "Yes" } else { "No" }, true);
            }
            return;
        }
        if (CHOICE..CHOICE + ROWS as i32).contains(&id) && event == CBN_SELCHANGE {
            let i = (id - CHOICE) as usize;
            // SAFETY: the native selection is checked against the current rows.
            let idx = unsafe { SendDlgItemMessageW(self.h, id, CB_GETCURSEL, 0, 0) } as usize;
            if let Some(v) = self.rows.get(i).and_then(|r| r.options.get(idx)).cloned() {
                self.change(i, &v, true)
            }
            return;
        }
        if event != 0 {
            return;
        }
        self.commit();
        if self.invalid.is_some() && !matches!(id, UNDO | RESET) {
            self.status("Correct the highlighted field or use Reset.", true);
            return;
        }
        if let Some(&page) = Page::pages(self.s.kind).get(id.wrapping_sub(TAB) as usize) {
            self.show_page(page);
            return;
        }
        let r = self.form.r.clone();
        match id {
            SAVE | SAVE_AS => self.save(id == SAVE_AS, false),
            IDOK => {
                if !matches!(self.page, Page::Export | Page::Advanced) {
                    self.show_page(Page::Export)
                } else {
                    let tested = self
                        .encoded
                        .as_ref()
                        .filter(|(r, _)| *r == self.form.r)
                        .map(|(_, bytes)| *bytes);
                    self.run(Task::Describe(tested), State::Review)
                }
            }
            APPLY_CROP if self.page == Page::Transform => {
                self.set_frame(!self.framing);
                self.note.clear();
                self.rebuild();
            }
            COMPARE => self.compare(!self.compare),
            SAMPLE => self.sample(),
            RESET => {
                self.form.ratio = "free".into();
                if self.page == Page::Transform {
                    self.set_frame(true);
                }
                self.form.r.edits = Edits {
                    page: self.saved.edits.page,
                    frame: self.saved.edits.frame,
                    ..Default::default()
                };
                self.remember(r);
                self.rebuild();
                self.preview(0)
            }
            UNDO | REDO => {
                let (from, to) = if id == UNDO {
                    (&mut self.history, &mut self.future)
                } else {
                    (&mut self.future, &mut self.history)
                };
                if let Some(entry) = from.pop() {
                    to.push(r);
                    if entry.edits.crop != self.form.r.edits.crop
                        || entry.edits.turns != self.form.r.edits.turns
                    {
                        self.form.ratio = "free".into();
                    }
                    self.form.r = entry
                }
                self.rebuild();
                self.preview(0)
            }
            EXTRA | EXTRA2 => {
                if self.page == Page::Transform {
                    self.set_frame(true);
                    if id == EXTRA {
                        self.form.ratio = "free".into();
                    }
                }
                self.extra(id == EXTRA2);
                let changed = self.form.r != r;
                self.remember(r);
                self.rebuild();
                if changed {
                    self.preview(0)
                }
            }
            _ => {}
        }
    }
}

#[test]
fn editor_keeps_its_surface_during_native_control_updates() {
    let _drawing = paint::Smoothing::start();
    let template = template(Kind::Photo, 9);
    let state = Dialog::new(Session::new(Selection::default(), None, true).unwrap());
    // SAFETY: a hidden dialog with a private DC, no message pump or user input.
    // Nested background erases are synchronous while controls update.
    unsafe {
        let h = CreateDialogIndirectParamW(
            GetModuleHandleW(null_mut()),
            template.as_ptr().cast(),
            null_mut(),
            Some(callback),
            (&raw const state) as isize,
        );
        assert!(!h.is_null());
        let screen = GetDC(h);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 32, 32);
        let old = SelectObject(dc, bitmap);
        ReleaseDC(h, screen);
        let ink = 0x00813042;
        SetPixel(dc, 15, 15, ink);
        {
            let _updating = state.session.borrow_mut();
            SendMessageW(h, WM_ERASEBKGND, dc as usize, 0);
        }
        let during = GetPixel(dc, 15, 15);
        // A partial update should publish only the requested area.
        SetPixel(dc, 30, 30, ink);
        let dirty = RECT {
            left: 0,
            top: 0,
            right: 25,
            bottom: 25,
        };
        state.session.borrow_mut().present(dc, dirty);
        let buffered = state.session.borrow().surface.is_some();
        let after = GetPixel(dc, 15, 15);
        let outside = GetPixel(dc, 30, 30);
        SendMessageW(h, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        let printed = GetPixel(dc, 30, 30);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        DestroyWindow(h);
        assert_eq!(during, ink, "a nested erase replaced the editor");
        assert!(buffered);
        assert_eq!(after, paint::bgr(paint::colors(true).title));
        assert_eq!(outside, ink, "repaint exceeded the update rectangle");
        assert_eq!(printed, after);
    }
}

#[test]
fn native_editor_layout_keeps_actions_and_controls_reachable() {
    let _drawing = paint::Smoothing::start();
    for points in [
        font_points(1000, 575),
        font_points(1130, 650),
        font_points(1536, 800),
    ] {
        for kind in [Kind::Photo, Kind::Video, Kind::Audio] {
            let template = template(kind, points);
            let mut session = Session::new(
                Selection {
                    kind,
                    duration: 20.,
                    ..Default::default()
                },
                None,
                true,
            )
            .unwrap();
            session.s.dim = (1200, 800);
            let state = Dialog::new(session);
            // SAFETY: all messages are synchronous. No user input or message
            // pump is needed to measure a native child or drive the editor.
            unsafe {
                let h = CreateDialogIndirectParamW(
                    GetModuleHandleW(null_mut()),
                    template.as_ptr().cast(),
                    null_mut(),
                    Some(callback),
                    (&raw const state) as isize,
                );
                assert!(!h.is_null());
                state.session.borrow_mut().state = State::Idle;
                let mut window = RECT::default();
                GetWindowRect(h, &mut window);
                let hit = |x: u16, y: u16| {
                    let pt = area(h, x, y, x, y);
                    let pos = (((window.top + pt.top) as u16 as isize) << 16)
                        | ((window.left + pt.left) as u16 as isize);
                    SendMessageW(h, WM_NCHITTEST, 0, pos)
                };
                assert_eq!(hit(150, 14), HTCAPTION as isize);
                assert_ne!(hit(590, 14), HTCAPTION as isize);
                for (i, &page) in Page::pages(kind).iter().enumerate() {
                    SendMessageW(h, WM_COMMAND, (TAB + i as i32) as usize, 0);
                    assert_eq!(state.session.borrow().page, page);
                    let mut boxes: Vec<(i32, RECT)> = vec![];
                    let mut child = GetWindow(h, GW_CHILD);
                    while !child.is_null() {
                        let id = GetDlgCtrlID(child);
                        if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                            let mut r = RECT::default();
                            GetWindowRect(child, &mut r);
                            assert!(
                                r.left >= window.left
                                    && r.top >= window.top
                                    && r.right <= window.right
                                    && r.bottom <= window.bottom,
                                "{points}pt {page:?} control {id} outside editor"
                            );
                            for (other, b) in &boxes {
                                assert!(
                                    r.left >= b.right
                                        || r.right <= b.left
                                        || r.top >= b.bottom
                                        || r.bottom <= b.top,
                                    "{points}pt {page:?} overlap between {other} and {id}"
                                );
                            }
                            boxes.push((id, r));
                        }
                        child = GetWindow(child, GW_HWNDNEXT);
                    }
                    if page == Page::Trim {
                        let bar = state.session.borrow().timeline();
                        let x = (bar.left + bar.right) / 2;
                        let y = (bar.top + bar.bottom) / 2;
                        let mut d = state.session.borrow_mut();
                        d.pointer(WM_LBUTTONDOWN, x, y);
                        d.pointer(WM_LBUTTONUP, x, y);
                        assert!((d.form.at - 10.).abs() < 0.1);
                        let before = d.form.r.clone();
                        d.sample_position(12.3451);
                        assert_eq!(text(h, INPUT), "12.345");
                        assert_eq!(d.rows[0].value, "12.345");
                        assert_eq!(d.form.r, before);
                    }
                }
                DestroyWindow(h);
            }
        }
    }
}

#[test]
fn linked_resize_keeps_native_fields_and_recipe_in_sync() {
    let template = template(Kind::Photo, 9);
    let mut session = Session::new(Selection::default(), None, true).unwrap();
    session.s.dim = (1200, 800);
    session.form.dim = session.s.dim;
    let state = Dialog::new(session);
    // SAFETY: synchronous notifications on a hidden dialog. No message pump
    // or export is needed to inspect the actual native edits.
    unsafe {
        let h = CreateDialogIndirectParamW(
            GetModuleHandleW(null_mut()),
            template.as_ptr().cast(),
            null_mut(),
            Some(callback),
            (&raw const state) as isize,
        );
        assert!(!h.is_null());
        state.session.borrow_mut().state = State::Idle;
        SendMessageW(h, WM_COMMAND, (TAB + 1) as usize, 0);
        let index = |field| {
            state
                .session
                .borrow()
                .rows
                .iter()
                .position(|r| r.field == field)
                .unwrap() as i32
        };
        let width = INPUT + index(Field::Width);
        let height = INPUT + index(Field::Height);
        let resize = INPUT + index(Field::Resize);
        let lock = SWITCH + index(Field::Lock);
        let check = |w: u32, ht: u32, pct: &str| {
            let s = state.session.borrow();
            assert_eq!((s.form.r.edits.width, s.form.r.edits.height), (w, ht));
            assert_eq!(text(h, width), w.to_string());
            assert_eq!(text(h, height), ht.to_string());
            assert_eq!(text(h, resize), pct);
            assert!(s.form.linked);
            assert_ne!(SendDlgItemMessageW(h, lock, BM_GETCHECK, 0, 0), 0);
        };
        set(h, resize, "50");
        check(600, 0, "50");
        set(h, width, "300");
        check(300, 0, "25");
        set(h, height, "400");
        check(0, 400, "50");
        set(h, width, "600");
        check(600, 0, "50");
        // Simulate the native auto-checkbox notification while the dialog is hidden.
        SendDlgItemMessageW(h, lock, BM_SETCHECK, 0, 0);
        SendMessageW(h, WM_COMMAND, lock as usize, GetDlgItem(h, lock) as isize);
        assert!(!state.session.borrow().form.linked);
        set(h, height, "250");
        assert_eq!(text(h, width), "600");
        assert_eq!(text(h, height), "250");
        set(h, resize, "100");
        check(0, 0, "100");
        DestroyWindow(h);
    }
}
