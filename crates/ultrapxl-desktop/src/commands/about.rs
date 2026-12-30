//! Version and update controls. The dialog owns the manual result receiver, so
//! closing it while offline never waits for network I/O or leaves an HWND
//! with the worker.
use crate::{
    runtime::updates::{self, Status},
    settings::{
        CLOSE, REPORT,
        layout::{BUTTON, STATIC, Template},
        paint::{self, Canvas, Mark, area, bgr},
    },
    shell::{self, wide},
};
use std::{
    cell::RefCell,
    ptr::null,
    sync::mpsc::{Receiver, TryRecvError},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        SystemServices::{SS_CENTERIMAGE, SS_NOPREFIX, SS_OWNERDRAW, SS_RIGHT},
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED},
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::*,
    },
};

const TITLE: &str = "About UltraPXL";
const VERSION: &str = concat!("Version ", env!("CARGO_PKG_VERSION"), "   ·   Windows x64");
const WIDTH: u16 = 246;
const NAME: i32 = 201;
const BUILD: i32 = 202;
const STATUS: i32 = 203;
const DETAIL: i32 = 204;
const RELEASES: i32 = 205;
const PROFILE: i32 = 206;
const AUTO: i32 = 207;
const PREVIEWS: i32 = 209;
const AUTHOR: &str = "GitHub @Avaxerrr  ↗";
const TIMER: usize = 1;

struct About {
    dark: bool,
    available: RefCell<Option<String>>,
    pending: RefCell<Option<Receiver<Status>>>,
}

fn template() -> Vec<u32> {
    let extra = if updates::automatic().is_some() {
        50
    } else {
        25
    };
    let mut t = Template::new(TITLE, WIDTH, 171 + extra, WS_EX_COMPOSITED);
    t.item(CLOSE, BUTTON, 0, [WIDTH - 27, 5, 18, 16], "Close");
    t.item(NAME, STATIC, SS_OWNERDRAW, [54, 10, 155, 17], "UltraPXL");
    t.item(BUILD, STATIC, SS_NOPREFIX, [55, 29, 176, 12], VERSION);
    t.item(
        STATUS,
        STATIC,
        SS_OWNERDRAW,
        [33, 57, 185, 13],
        "Software updates",
    );
    t.item(
        DETAIL,
        STATIC,
        SS_NOPREFIX,
        [23, 73, 200, 12],
        if extra > 25 {
            "Install verified updates after closing UltraPXL."
        } else {
            "UltraPXL checks GitHub only when you ask."
        },
    );
    if extra > 25 {
        t.item(AUTO, BUTTON, WS_TABSTOP, [12, 94, 222, 19], auto_label());
    }
    t.item(
        PREVIEWS,
        BUTTON,
        WS_TABSTOP,
        [12, 72 + extra, 222, 19],
        preview_label(),
    );
    t.item(
        IDOK,
        BUTTON,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [12, 100 + extra, 108, 19],
        "Check for &updates",
    );
    t.item(
        RELEASES,
        BUTTON,
        WS_TABSTOP,
        [126, 100 + extra, 108, 19],
        "&GitHub releases  ↗",
    );
    t.item(
        REPORT,
        BUTTON,
        WS_TABSTOP,
        [12, 125 + extra, 222, 19],
        "Report a &bug on GitHub  ↗",
    );
    t.item(
        -1,
        STATIC,
        SS_CENTERIMAGE | SS_NOPREFIX,
        [13, 149 + extra, 27, 16],
        "© 2026",
    );
    t.item(
        PROFILE,
        BUTTON,
        WS_TABSTOP | BS_OWNERDRAW as u32,
        [40, 149 + extra, 105, 16],
        AUTHOR,
    );
    t.item(
        -1,
        STATIC,
        SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX,
        [148, 149 + extra, 85, 16],
        "MIT License",
    );
    t.finish()
}

fn preview_label() -> &'static str {
    if updates::prereleases() {
        "Include beta and release candidate updates · On"
    } else {
        "Include beta and release candidate updates · Off"
    }
}

fn auto_label() -> &'static str {
    if updates::automatic() == Some(true) {
        "Automatic updates on exit · On"
    } else {
        "Automatic updates on exit · Off"
    }
}

pub fn show_about(owner: HWND, dark: bool) {
    let _drawing = paint::Smoothing::start();
    let about = About {
        dark,
        available: RefCell::new(None),
        pending: RefCell::new(None),
    };
    // SAFETY: the template and state outlive the synchronous modal call.
    unsafe {
        if DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template().as_ptr().cast(),
            owner,
            Some(callback),
            (&raw const about) as isize,
        ) == -1
        {
            shell::warn(
                owner,
                &format!("UltraPXL {VERSION}\nCould not open the About window."),
            );
        }
    }
}

fn message(hwnd: HWND, title: &str, detail: &str) {
    // SAFETY: the two static controls copy their text synchronously.
    unsafe {
        SetDlgItemTextW(hwnd, STATUS, wide(title).as_ptr());
        SetDlgItemTextW(hwnd, DETAIL, wide(detail).as_ptr());
    }
}

fn finish(hwnd: HWND, status: Status) {
    let can_download = matches!(status, Status::Available(_));
    match status {
        Status::Ready(v) => message(
            hwnd,
            "Update ready",
            &format!("Close all UltraPXL windows to install {v}."),
        ),
        Status::Busy => message(hwnd, "Update in progress", "Try again in a moment."),
        Status::DownloadFailed => message(
            hwnd,
            "Update could not be verified",
            "Download failed or the signature was invalid.",
        ),
        Status::Available(v) => message(
            hwnd,
            "Update available",
            &format!("UltraPXL {v} is available on GitHub."),
        ),
        Status::Current => message(
            hwnd,
            "You're up to date",
            "No newer update in your selected channel.",
        ),
        Status::Ahead(v) => message(
            hwnd,
            "Newer local build",
            &format!("Latest in this channel is {v}."),
        ),
        Status::Unpublished => message(
            hwnd,
            "No published release found",
            "GitHub has no public release to compare yet.",
        ),
        Status::RateLimited => message(
            hwnd,
            "GitHub declined the request",
            "Try again later or open GitHub releases.",
        ),
        Status::Failed => message(
            hwnd,
            "Couldn't check for updates",
            "Check your connection or try again later.",
        ),
    }
    // SAFETY: the dialog owns the timer and button.
    unsafe {
        KillTimer(hwnd, TIMER);
        SetDlgItemTextW(
            hwnd,
            IDOK,
            wide(if !can_download {
                "Check &again"
            } else if updates::automatic().is_some() {
                "&Download update"
            } else if crate::prefs::portable() {
                "&Download ZIP  ↗"
            } else {
                "Get &installer  ↗"
            })
            .as_ptr(),
        );
        EnableWindow(GetDlgItem(hwnd, IDOK), 1);
    }
}

impl About {
    fn check(&self, hwnd: HWND) {
        if self.pending.borrow().is_some() {
            return;
        }
        let available = self
            .available
            .take()
            .filter(|v| !v.contains('-') || updates::prereleases());
        if let Some(v) = &available
            && updates::automatic().is_none()
        {
            if !shell::download_release(hwnd, v) {
                message(
                    hwnd,
                    "Couldn't open the browser",
                    "Try GitHub releases instead.",
                );
            }
            self.available.replace(available);
            return;
        }
        // SAFETY: poll only during an explicit check. Win32 cleans up a
        // window's timers on destruction, including early Cancel or Esc.
        unsafe {
            if SetTimer(hwnd, TIMER, 100, None) == 0 {
                return finish(hwnd, Status::Failed);
            }
            let download = available.is_some();
            let Some(rx) = available.map_or_else(updates::start, updates::download) else {
                return finish(hwnd, Status::Failed);
            };
            self.pending.replace(Some(rx));
            EnableWindow(GetDlgItem(hwnd, IDOK), 0);
            if download {
                SetDlgItemTextW(hwnd, IDOK, wide("Downloading…").as_ptr());
                message(
                    hwnd,
                    "Downloading update…",
                    "Keep UltraPXL open until the download finishes.",
                );
            } else {
                SetDlgItemTextW(hwnd, IDOK, wide("Checking…").as_ptr());
                message(hwnd, "Checking for updates…", "Contacting GitHub releases.");
            }
        }
    }

    fn poll(&self, hwnd: HWND) {
        let result = self.pending.borrow().as_ref().map(Receiver::try_recv);
        let status = match result {
            Some(Ok(status)) => status,
            Some(Err(TryRecvError::Disconnected)) => Status::Failed,
            _ => return,
        };
        self.pending.take();
        if let Status::Available(v) = &status {
            self.available.replace(Some(v.clone()));
        }
        finish(hwnd, status);
    }
}

unsafe extern "system" fn callback(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: the dialog holds a shared reference to the stack state in
    // show_about. No RefCell borrow spans a reentrant Windows call.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let Some(about) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const About).as_ref() else {
            return 0;
        };
        match msg {
            WM_INITDIALOG => {
                paint::frame_init(hwnd, about.dark);
                for id in [IDOK, RELEASES, REPORT, PREVIEWS] {
                    paint::frame_button(hwnd, id, about.dark);
                }
                if !GetDlgItem(hwnd, AUTO).is_null() {
                    paint::frame_button(hwnd, AUTO, about.dark);
                    if let Some(version) = updates::queued() {
                        finish(hwnd, Status::Ready(version));
                    } else if updates::downloading() {
                        finish(hwnd, Status::Busy);
                    }
                }
            }
            WM_ERASEBKGND => {
                let p = paint::colors(about.dark);
                let dc = wp as HDC;
                let c = Canvas::new(hwnd, dc);
                let bounds = c.background(hwnd, p);
                let icon = LoadImageW(
                    GetModuleHandleW(null()),
                    std::ptr::without_provenance(1),
                    IMAGE_ICON,
                    64,
                    64,
                    LR_SHARED,
                );
                let size = c.px(48);
                let logo = area(hwnd, 12, 10, 48, 41);
                DrawIconEx(
                    dc,
                    (logo.left + logo.right - size) / 2,
                    (logo.top + logo.bottom - size) / 2,
                    icon,
                    size,
                    size,
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                );
                c.inset_sheet(area(hwnd, 12, 49, WIDTH - 12, 92), bounds, p);
                let mark = area(hwnd, 22, 57, 30, 70);
                let x = (mark.left + mark.right) / 2;
                let y = (mark.top + mark.bottom) / 2;
                c.mark(x, y, p.accent, Mark::Download);
            }
            WM_SETCURSOR if wp as HWND == GetDlgItem(hwnd, PROFILE) => {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                return 1;
            }
            WM_DRAWITEM if wp as i32 == PROFILE && lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                let p = paint::colors(about.dark);
                let c = Canvas::new(item.hwndItem, item.hDC);
                let focused = item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS;
                let down = item.itemState & ODS_SELECTED != 0;
                c.panel(item.rcItem, 0, p.title, p.title);
                if down || focused {
                    c.panel(item.rcItem, 5, p.title, p.accent);
                }
                let label = wide(AUTHOR);
                c.text(
                    &label[..label.len() - 1],
                    item.rcItem,
                    if down { p.text } else { p.accent },
                    DT_CENTER | DT_NOPREFIX,
                );
            }
            WM_DRAWITEM if matches!(wp as i32, NAME | STATUS) && lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                let p = paint::colors(about.dark);
                let c = Canvas::new(item.hwndItem, item.hDC);
                let (bg, size) = if wp as i32 == NAME {
                    (p.title, 23)
                } else {
                    (p.panel, 14)
                };
                c.panel(item.rcItem, 0, bg, bg);
                let mut text = [0; 128];
                let n = GetWindowTextW(item.hwndItem, text.as_mut_ptr(), text.len() as i32);
                c.heading(
                    &String::from_utf16_lossy(&text[..n as usize]),
                    item.rcItem,
                    p.text,
                    size,
                );
            }
            WM_CTLCOLORSTATIC => {
                let p = paint::colors(about.dark);
                let dc = wp as HDC;
                let bg = if GetDlgCtrlID(lp as HWND) == DETAIL {
                    p.panel
                } else {
                    p.title
                };
                SetTextColor(dc, bgr(p.muted));
                SetBkColor(dc, bgr(bg));
                SetDCBrushColor(dc, bgr(bg));
                return GetStockObject(DC_BRUSH) as isize;
            }
            WM_COMMAND => match wp as u16 as i32 {
                IDOK => about.check(hwnd),
                PREVIEWS => {
                    let enabled = !updates::prereleases();
                    if updates::set_prereleases(enabled).is_some() {
                        about.available.take();
                        about.pending.take();
                        KillTimer(hwnd, TIMER);
                        SetDlgItemTextW(hwnd, PREVIEWS, wide(preview_label()).as_ptr());
                        SetDlgItemTextW(hwnd, IDOK, wide("Check for &updates").as_ptr());
                        EnableWindow(GetDlgItem(hwnd, IDOK), 1);
                        if enabled {
                            message(
                                hwnd,
                                "Stable and preview updates",
                                "Test builds may be less reliable.",
                            );
                        } else {
                            message(
                                hwnd,
                                "Stable updates only",
                                "Your current version stays installed.",
                            );
                        }
                    } else {
                        message(
                            hwnd,
                            "Couldn't save update settings",
                            "Check permissions on your settings folder.",
                        );
                    }
                }
                AUTO => {
                    if let Some(current) = updates::automatic() {
                        if updates::set_automatic(!current).is_some() {
                            SetDlgItemTextW(hwnd, AUTO, wide(auto_label()).as_ptr());
                            message(
                                hwnd,
                                "Software updates",
                                if current {
                                    "Check manually whenever you like."
                                } else {
                                    "Daily GitHub check and install on exit."
                                },
                            );
                        } else {
                            message(
                                hwnd,
                                "Couldn't save update settings",
                                "Check the permissions on your settings folder.",
                            );
                        }
                    }
                }
                REPORT => shell::report_bug(hwnd),
                id @ (RELEASES | PROFILE) => {
                    let page = if id == PROFILE {
                        shell::GitHubPage::Author
                    } else {
                        shell::GitHubPage::Releases
                    };
                    if !page.open(hwnd) {
                        message(hwnd, "Couldn't open the browser", page.url());
                    }
                }
                IDCANCEL | CLOSE => {
                    EndDialog(hwnd, IDCANCEL as isize);
                }
                _ => return 0,
            },
            WM_TIMER if wp == TIMER => about.poll(hwnd),
            _ => return paint::frame(hwnd, msg, wp, lp, TITLE, about.dark),
        }
        1
    }
}

#[test]
fn dialog_is_manual_and_only_consumes_its_own_result() {
    use std::sync::mpsc;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

    let about = About {
        dark: true,
        available: RefCell::new(None),
        pending: RefCell::new(None),
    };
    // SAFETY: the hidden window is destroyed before its borrowed state.
    // The synthetic worker never contacts GitHub.
    unsafe {
        let hwnd = CreateDialogIndirectParamW(
            GetModuleHandleW(null()),
            template().as_ptr().cast(),
            std::ptr::null_mut(),
            Some(callback),
            (&raw const about) as isize,
        );
        assert!(!hwnd.is_null());
        let text = |id| {
            let mut buf = [0; 128];
            let n = GetDlgItemTextW(hwnd, id, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n as usize])
        };
        assert_eq!(text(BUILD), VERSION);
        assert_eq!(text(PREVIEWS), preview_label());
        assert_eq!(text(PROFILE), AUTHOR);
        assert_eq!(text(REPORT), "Report a &bug on GitHub  ↗");
        for (from, to) in [(RELEASES, REPORT), (REPORT, PROFILE)] {
            assert_eq!(
                GetNextDlgTabItem(hwnd, GetDlgItem(hwnd, from), 0),
                GetDlgItem(hwnd, to)
            );
        }
        assert_eq!(
            shell::GitHubPage::BugReport.url(),
            "https://github.com/Avaxerrr/UltraPXL/issues/new?template=bug_report.md"
        );
        assert_eq!(
            shell::GitHubPage::Author.url(),
            "https://github.com/Avaxerrr"
        );
        assert!(about.pending.borrow().is_none());
        let (tx, rx) = mpsc::channel();
        about.pending.replace(Some(rx));
        about.check(hwnd); // A second click must not replace the pending request.
        tx.send(Status::Available("2.0.0".into())).unwrap();
        SendMessageW(hwnd, WM_TIMER, TIMER, 0);
        assert_eq!(text(STATUS), "Update available");
        assert!(text(DETAIL).contains("2.0.0"));
        assert_eq!(about.available.borrow().as_deref(), Some("2.0.0"));
        assert_ne!(IsWindowEnabled(GetDlgItem(hwnd, IDOK)), 0);
        assert!(about.pending.borrow().is_none());
        let (tx, rx) = mpsc::channel();
        about.pending.replace(Some(rx));
        drop(tx);
        about.poll(hwnd);
        assert_eq!(text(STATUS), "Couldn't check for updates");
        DestroyWindow(hwnd);
    }
}
