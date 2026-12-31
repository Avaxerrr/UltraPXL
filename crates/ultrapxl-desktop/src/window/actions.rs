use super::*;

pub(super) fn slides(hwnd: HWND, start: bool) {
    with(|a| {
        a.viewer.playing = start;
        a.slide_errors = 0;
    });
    unsafe {
        if start {
            SetTimer(hwnd, SLIDES, with(|a| a.prefs.slide_ms), None);
        } else {
            KillTimer(hwnd, SLIDES);
        }
    }
    repaint(hwnd);
}
pub(super) fn slide_tick(hwnd: HWND) {
    enum Advance {
        Stop,
        Next,
        Restart,
    }
    let action = with(|a| {
        let v = &a.viewer;
        if !v.playing || v.loading {
            return None;
        }
        if let Some(s) = v.video()
            && v.error.is_none()
            && !s.ended
        {
            return None;
        }
        a.slide_errors = if v.can_interact() || (v.video().is_some() && v.error.is_none()) {
            0
        } else {
            a.slide_errors + 1
        };
        if v.gallery.len() < 2 || a.slide_errors >= v.gallery.len() {
            Some(Advance::Stop)
        } else if v.gallery.neighbor(1).is_some() {
            Some(Advance::Next)
        } else if a.prefs.loop_slides {
            Some(Advance::Restart)
        } else {
            Some(Advance::Stop)
        }
    });
    match action {
        Some(Advance::Next) => dispatch(hwnd, Click(Next)),
        Some(Advance::Restart) => dispatch(hwnd, Home),
        Some(Advance::Stop) => slides(hwnd, false),
        None => {}
    }
}

/// Return false for an unbound key so Windows can handle it.
pub(super) fn key_down(hwnd: HWND, key: u16, repeat: bool) -> bool {
    if adjust::key(hwnd, key) || access::key(hwnd, key, repeat) {
        return true;
    }
    let Some(cmd) = with(|a| {
        let v = &a.viewer;
        if let Some(s) = v.video()
            && let Some(cmd) = commands::shortcuts::video_key(
                key,
                s.speed,
                s.skip,
                &a.prefs.shortcuts,
                &a.prefs.video_keys,
            )
        {
            return Some(cmd);
        }
        commands::key(
            key,
            &a.prefs.shortcuts,
            v.view.can_pan() && v.can_interact(),
            a.prefs.keep_zoom || v.comparing(),
        )
    }) else {
        return false;
    };
    access::clear(hwnd);
    if let Click(b @ (Next | Previous)) = cmd {
        hold::keydown(hwnd, key, b, repeat);
    } else if !repeat
        || matches!(
            cmd,
            Click(ZoomIn | ZoomOut)
                | Pan(..)
                | Video(
                    commands::Transport::Volume(_)
                        | commands::Transport::Skip(_)
                        | commands::Transport::Frame(_)
                )
        )
    {
        dispatch(hwnd, cmd);
    }

    true
}

pub(super) fn open(hwnd: HWND, path: PathBuf) {
    hold::cancel(hwnd);
    slides(hwnd, false);
    if crate::editor::is_project(&path) {
        quick_edit(hwnd, Some(path));
        return;
    }
    with(|a| a.viewer.open(path));
    refresh(hwnd);
}
pub(super) fn menu(hwnd: HWND) {
    if with(|a| a.viewer.audio.is_some()) {
        return audio::menu(hwnd);
    }
    popup(hwnd, false)
}
fn popup(hwnd: HWND, transport: bool) {
    hold::cancel(hwnd);
    let Some(options) = with(|a| Some(commands::Options::from(&a.viewer, &a.prefs))) else {
        return;
    };
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
        KillTimer(hwnd, SLIDES);
    }
    let cmd = options.popup(hwnd, p.x, p.y, transport);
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
        SaveFrame | Copy if with(|a| a.viewer.video().is_some()) => {
            slides(hwnd, false);
            with(|a| a.viewer.capture_frame(cmd == SaveFrame));
        }
        Aspect(_) | Fit | Actual | Click(ZoomIn | ZoomOut | Left | Right)
            if with(|a| a.viewer.video().is_some()) =>
        {
            with(|a| a.viewer.video_picture(cmd));
        }
        Video(action) => {
            slides(hwnd, false);
            with(|a| a.viewer.transport(action));
            adjust::redraw();
        }
        HdrProcessing(mode) => with(|a| {
            let old = a.prefs.playback;
            if old.hdr != mode {
                a.prefs.playback.hdr = mode;
                a.viewer.apply_playback(old, a.prefs.playback);
                video::update_hdr(a);
            }
        }),
        VideoEnd(mode) => with(|a| {
            if a.viewer.video().is_some_and(|s| s.looping) {
                a.viewer.transport(commands::Transport::Loop);
            }
            a.prefs.playback.after = mode;
        }),
        RememberPositions => with(|a| {
            a.prefs.playback.remember = !a.prefs.playback.remember;
            a.viewer.remember_positions(a.prefs.playback.remember);
        }),
        Click(Transport) => dispatch(hwnd, Video(commands::Transport::Toggle)),
        Click(Mute) => dispatch(hwnd, Video(commands::Transport::Mute)),
        Click(Loop) => dispatch(hwnd, Video(commands::Transport::Loop)),
        Click(Clock) | SetSkip(_) => with(|a| {
            let p = &mut a.prefs.playback;
            if let SetSkip(seconds) = cmd {
                p.skip = seconds.clamp(1, 999);
            } else {
                p.precise = !p.precise;
            }
            a.viewer.configure_time(p.skip, p.precise);
        }),
        Click(Rewind | Forward) => {
            let seconds = i32::from(with(|a| a.prefs.playback.skip));
            dispatch(
                hwnd,
                Video(commands::Transport::Skip(if cmd == Click(Rewind) {
                    -seconds
                } else {
                    seconds
                })),
            );
        }
        Click(Captions) => dispatch(hwnd, Video(commands::Transport::Cycle(true))),
        Click(Rate) => adjust::toggle(hwnd, ui::adjustment::Kind::Speed),
        SkipOptions => adjust::toggle(hwnd, ui::adjustment::Kind::Skip),
        Click(Tracks) => popup(hwnd, true),
        LoadSub => {
            if let Some(path) = shell::open(hwnd, true) {
                with(|a| a.viewer.subtitles(&path));
            }
        }
        Click(Edit) => quick_edit(hwnd, None),
        Click(Open) => {
            slides(hwnd, false);
            let separate = commands::down(VK_SHIFT);
            if let Some(path) = shell::open(hwnd, false) {
                if separate {
                    if let Err(e) = std::env::current_exe().and_then(|exe| {
                        std::process::Command::new(exe)
                            .arg("--new-window")
                            .arg(&path)
                            .spawn()
                    }) {
                        shell::warn(hwnd, &e.to_string());
                    }
                } else {
                    open(hwnd, path);
                }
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
        MiniPlayer => frame::mini(hwnd),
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
        Page(delta) => {
            slides(hwnd, false);
            with(|a| a.viewer.change_page(delta));
            refresh(hwnd);
        }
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
        Print | Copy | CopyAlpha | OpenWith | Wallpaper | CopyPath | Reveal | Properties
        | Click(Delete) => {
            slides(hwnd, false);
            if let Some(path) = with(|a| {
                if a.viewer.video().is_some() || a.viewer.audio.is_some() {
                    a.viewer.gallery.current().map(PathBuf::from)
                } else {
                    None
                }
            }) {
                match cmd {
                    OpenWith => shell::open_with(hwnd, &path),
                    CopyPath => shell::copy(hwnd, &path, None),
                    Reveal | Properties => shell::reveal(hwnd, &path, matches!(cmd, Properties)),
                    _ => {}
                }
            } else if let Some((path, photo, turns)) = with(|a| a.viewer.file()) {
                match cmd {
                    CopyAlpha => shell::copy_alpha(hwnd, &photo, turns),
                    OpenWith => shell::open_with(hwnd, &path),
                    Wallpaper => shell::wallpaper(hwnd, &path, photo.revision),
                    Print => shell::print(hwnd, &photo.image, turns),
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
        About => {
            slides(hwnd, false);
            commands::show_about(hwnd, with(|a| a.viewer.dark));
        }
        Help => {
            if let Some((bindings, dark)) = with(|a| {
                let mut prefs = a.prefs;
                prefs.listening = a.viewer.listening;
                prefs.opening = crate::prefs::Opening::load();
                Some((prefs, a.viewer.dark))
            }) {
                commands::show_help(hwnd, &bindings, dark);
            }
        }
        HighPrecision => {
            slides(hwnd, false);
            if with(|a| a.viewer.precision.active()) {
                with(|a| a.viewer.precision.clear());
            } else if !with(|a| a.renderer.hdr_output()) {
                shell::warn(
                    hwnd,
                    "High precision requires an HDR display with Windows HDR enabled. The current view stays in SDR.",
                );
            } else {
                if !with(|a| a.viewer.fullscreen) {
                    fullscreen(hwnd);
                }
                with(|a| {
                    let v = &mut a.viewer;
                    if let Some((path, photo, _)) = v.file() {
                        v.inspect();
                        v.precision.start(hwnd, path, &photo);
                    }
                });
            }
        }
        Compare => {
            with(|a| a.viewer.precision.clear());
            slides(hwnd, false);
            with(|a| a.viewer.toggle_compare());
            dimensions(hwnd);
        }
        Histogram => {
            with(|a| {
                a.viewer.precision.clear();
                a.viewer.toggle_histogram()
            });
            animate(hwnd);
        }
        Pixel => with(|a| {
            a.viewer.precision.clear();
            a.viewer.toggle_readout()
        }),
        Info | Click(Details) => {
            with(|a| a.viewer.toggle_info());
            dimensions(hwnd);
        }
        FrameStep => {
            slides(hwnd, false);
            with(|a| a.viewer.next_animation_frame());
            animate(hwnd);
        }
        Animation => {
            with(|a| a.viewer.toggle_animation());
            animate(hwnd);
        }
        Preferences => {
            slides(hwnd, false);
            if let Some((prefs, page)) = with(|a| {
                let mut prefs = a.prefs;
                a.viewer.save_playback(&mut prefs.playback);
                prefs.listening = a.viewer.listening;
                let page = if a.viewer.audio.is_some() {
                    crate::settings::AUDIO
                } else if a.viewer.video().is_some() {
                    crate::settings::VIDEO
                } else {
                    crate::settings::GENERAL
                };
                Some((prefs, page))
            }) && let Some(new) = crate::settings::show(hwnd, prefs, page)
            {
                with(|a| {
                    let v = &mut a.viewer;
                    if prefs.playback != new.playback {
                        v.apply_playback(prefs.playback, new.playback);
                    }
                    if let Some(p) = &mut v.audio {
                        p.apply_preferences(new.listening);
                    } else if prefs.listening.remember && !new.listening.remember {
                        crate::prefs::Positions::clear_audio();
                    }
                    v.listening = new.listening;
                    v.audio_events();
                });
                apply(hwnd, new);
                if prefs.opening != new.opening {
                    instances::policy_changed(hwnd);
                }
                audio::sync(hwnd);
            }
        }
        Theme | SystemTheme | LoopSlides | Wheel | Speed(_) | Topmost | Checkerboard
        | Thumbnails | Click(Strip) | KeepZoom | Memory => {
            if let Some(mut prefs) = with(|a| Some(a.prefs)) {
                match cmd {
                    LoopSlides => prefs.loop_slides = !prefs.loop_slides,
                    SystemTheme => {
                        prefs.follow_theme = !prefs.follow_theme;
                        if prefs.follow_theme {
                            prefs.dark = crate::prefs::system_dark();
                        }
                    }
                    Theme => {
                        prefs.dark = !prefs.dark;
                        prefs.follow_theme = false;
                    }
                    Wheel => prefs.wheel = !prefs.wheel,
                    Speed(speed) => prefs.speed = speed,
                    Topmost => prefs.topmost = !prefs.topmost,
                    Checkerboard => prefs.checkerboard = !prefs.checkerboard,
                    Memory => prefs.show_memory = !prefs.show_memory,
                    KeepZoom => prefs.keep_zoom = !prefs.keep_zoom,
                    Thumbnails | Click(Strip) => prefs.thumbnails = !prefs.thumbnails,
                    _ => unreachable!(),
                }
                apply(hwnd, prefs);
            }
        }
        _ => with(|a| {
            let v = &mut a.viewer;
            if !v.can_interact() {
                return;
            }
            match cmd {
                Pan(x, y) => {
                    let step = 48. * v.scale;
                    v.view.pan(f32::from(x) * step, f32::from(y) * step);
                }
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

pub(super) fn pin(hwnd: HWND, enabled: bool) {
    // SAFETY: changing only this window's z-order, without an App borrow.
    unsafe {
        SetWindowPos(
            hwnd,
            if enabled {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
fn apply(hwnd: HWND, prefs: Settings) {
    let (repin, resize, reopen) = with(|a| {
        let old = a.prefs;
        a.prefs = prefs;
        video::update_hdr(a);
        let reopen = a.viewer.configure(&prefs);
        (
            old.topmost != prefs.topmost,
            old.thumbnails != prefs.thumbnails,
            reopen,
        )
    });
    memory_timer(hwnd);
    if repin && !with(|a| a.viewer.mini) {
        pin(hwnd, prefs.topmost)
    }
    if resize {
        dimensions(hwnd)
    }
    if let Some(path) = reopen {
        open(hwnd, path);
    }
}

fn quick_edit(hwnd: HWND, project: Option<PathBuf>) {
    use crate::editor::{self, Kind, Selection};
    hold::cancel(hwnd);
    slides(hwnd, false);
    let selection = with(|a| {
        let v = &mut a.viewer;
        let mut s = Selection::default();
        if let Some(p) = &mut v.audio {
            if p.ready && !p.paused && !p.ended {
                p.act(commands::audio::Action::Toggle)
            }
            if let Some(track) = p.queue.current() {
                s.kind = Kind::Audio;
                s.path = track.path.clone();
                s.duration = p.source.duration;
                s.at = p.source.time;
                s.peaks = p.source.samples.clone();
                s.edits.start = track.start + p.segment_start.unwrap_or_default();
                s.edits.end = p
                    .segment_end
                    .map(|v| v + track.start)
                    .or(track.end)
                    .unwrap_or_default();
            }
        } else if let Some(m) = v.video() {
            s.kind = Kind::Video;
            s.path = v.gallery.current()?.into();
            s.duration = m.duration;
            s.at = m.time;
            s.edits.start = m.segment_start.unwrap_or_default();
            s.edits.end = m.segment_end.unwrap_or_default();
            if m.ready && !m.paused && !m.ended {
                v.transport(commands::Transport::Toggle)
            }
        } else if let Some((path, p, turns)) = v.file() {
            s.path = path;
            s.dim = (p.image.width, p.image.height);
            s.edits.turns = turns;
            s.edits.page = v.page().map_or(0, |p| p.index);
        }
        Some(s)
    })
    .unwrap_or_default();
    if project.is_some() || !selection.path.as_os_str().is_empty() {
        editor::show(hwnd, selection, project, with(|a| a.viewer.dark));
    }
    refresh(hwnd);
}
