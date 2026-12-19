use super::*;

pub(super) fn slides(hwnd: HWND, start: bool) {
    with(|a| a.viewer.playing = start);
    unsafe {
        if start {
            SetTimer(hwnd, SLIDES, 3500, None);
        } else {
            KillTimer(hwnd, SLIDES);
        }
    }
    repaint(hwnd);
}
pub(super) fn open(hwnd: HWND, path: PathBuf) {
    hold::cancel(hwnd);
    slides(hwnd, false);
    with(|a| a.viewer.open(path));
    refresh(hwnd);
}
pub(super) fn menu(hwnd: HWND) {
    hold::cancel(hwnd);
    let Some(options) = with(|a| Some(commands::Options::from(&a.viewer, a.wheel))) else {
        return;
    };
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
        KillTimer(hwnd, SLIDES);
    }
    let cmd = options.popup(hwnd, p.x, p.y);
    if with(|a| a.viewer.playing) {
        slides(hwnd, true);
    }
    if let Some(cmd) = cmd {
        dispatch(hwnd, cmd);
    }
}

pub(super) fn dispatch(hwnd: HWND, cmd: Command) {
    hold::cancel(hwnd);
    match cmd {
        Click(Open) => {
            slides(hwnd, false);
            if let Some(path) = shell::open(hwnd) {
                open(hwnd, path);
            }
        }
        Click(Retry) => {
            if let Some(path) = with(|a| a.viewer.gallery.current().map(PathBuf::from)) {
                open(hwnd, path);
            }
        }
        Click(Menu) => menu(hwnd),
        Click(Close) => unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        },
        Click(Minimize) => unsafe {
            ShowWindow(hwnd, SW_MINIMIZE);
        },
        Click(Maximize) => unsafe {
            ShowWindow(
                hwnd,
                if IsZoomed(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
        },
        Click(Fullscreen) => fullscreen(hwnd),
        Escape => {
            if with(|a| a.viewer.playing) {
                slides(hwnd, false);
            } else if with(|a| a.viewer.fullscreen) {
                fullscreen(hwnd);
            }
        }
        Click(Play) => {
            let start = with(|a| {
                let v = &mut a.viewer;
                if v.playing || v.gallery.len() < 2 || !v.can_interact() {
                    return false;
                }
                if v.gallery.neighbor(1).is_none() {
                    v.navigate(isize::MIN);
                }
                true
            });
            slides(hwnd, start);
            refresh(hwnd);
        }
        Click(b @ (Previous | Next)) => step(hwnd, b),
        Home | End => {
            with(|a| {
                a.viewer.navigate(if matches!(cmd, Home) {
                    isize::MIN
                } else {
                    isize::MAX
                })
            });
            refresh(hwnd);
        }
        Copy | CopyPath | Reveal | Properties | Click(Delete) => {
            slides(hwnd, false);
            if let Some((path, photo, turns)) = with(|a| a.viewer.file()) {
                match cmd {
                    Copy => shell::copy(hwnd, &path, Some((&photo, turns))),
                    CopyPath => shell::copy(hwnd, &path, None),
                    Reveal | Properties => shell::reveal(hwnd, &path, matches!(cmd, Properties)),
                    _ => {
                        if shell::recycle(hwnd, &path, photo.revision) {
                            with(|a| {
                                if a.viewer.gallery.current() == Some(&path) {
                                    a.viewer.removed()
                                }
                            });
                            refresh(hwnd);
                        }
                    }
                }
            }
        }
        Help => unsafe {
            MessageBoxW(
                hwnd,
                wide(commands::HELP).as_ptr(),
                w!("UltraPXL shortcuts"),
                MB_OK,
            );
        },
        Theme => with(|a| a.viewer.dark = !a.viewer.dark),
        Wheel => with(|a| a.wheel = !a.wheel),
        Speed(speed) => with(|a| a.viewer.speed = speed),
        _ => with(|a| {
            let v = &mut a.viewer;
            if !v.can_interact() {
                return;
            }
            match cmd {
                Click(ZoomIn) => return v.zoom(1.25, None),
                Click(ZoomOut) => return v.zoom(0.8, None),
                Click(Zoom) if v.view.is_fit() => {
                    v.inspect();
                    v.view.actual();
                }
                Click(Zoom) | Fit => v.view.fit(),
                Actual => {
                    v.inspect();
                    v.view.actual();
                }
                Click(Right) => v.view.rotate(true),
                Click(Left) => v.view.rotate(false),
                _ => {}
            }
            v.update_labels();
        }),
    }
    repaint(hwnd);
}

pub(super) fn step(hwnd: HWND, button: ui::Button) {
    let delta = if button == Previous { -1 } else { 1 };
    if with(|a| a.viewer.step(delta, false, Instant::now())) {
        refresh(hwnd);
    }
}
