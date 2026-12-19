pub(crate) mod shortcuts;
use crate::{
    prefs::{BrowseSpeed, Settings},
    shell::wide,
    ui::Button::{self, *},
    viewer::Viewer,
};
pub use shortcuts::{Shortcuts, help, key};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Click(Button),
    Fit,
    Actual,
    Home,
    End,
    Escape,
    Copy,
    CopyPath,
    Reveal,
    Properties,
    Theme,
    Wheel,
    Speed(BrowseSpeed),
    Help,
    Info,
    Print,
    Preferences,
    Animation,
    Topmost,
    Checkerboard,
    Thumbnails,
}

pub fn down(key: u16) -> bool {
    // SAFETY: querying the keyboard state in the message loop.
    unsafe { GetKeyState(key.into()) < 0 }
}

pub struct Options {
    ready: bool,
    can_play: bool,
    playing: bool,
    dark: bool,
    prefs: Settings,
    animated: bool,
    paused: bool,
    info: bool,
    speed: BrowseSpeed,
    fullscreen: bool,
    selected: bool,
}

// Submenus share the parent's command IDs in TrackPopupMenu.
fn speed_menu(current: BrowseSpeed, commands: &mut Vec<Command>) -> HMENU {
    // SAFETY: the caller owns the returned menu. AppendMenuW copies its label.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        for speed in BrowseSpeed::ALL {
            let name = match speed {
                BrowseSpeed::Fast => "Fast",
                BrowseSpeed::Medium => "Medium",
                BrowseSpeed::Slow => "Slow",
            };
            let label = wide(format!("{name}\t{} ms", speed.interval().as_millis()));
            commands.push(Command::Speed(speed));
            AppendMenuW(menu, MF_STRING, commands.len(), label.as_ptr());
            if speed == current {
                let id = commands.len() as u32;
                CheckMenuRadioItem(menu, id, id, id, MF_BYCOMMAND);
            }
        }
        menu
    }
}

impl Options {
    pub fn from(v: &Viewer, prefs: &Settings) -> Self {
        Self {
            ready: v.can_interact(),
            can_play: v.can_interact() && v.gallery.len() > 1,
            playing: v.playing,
            dark: v.dark,
            prefs: *prefs,
            animated: v.animation_state().0,
            paused: v.animation_state().1,
            info: v.model().info,
            speed: v.speed,
            fullscreen: v.fullscreen,
            selected: v.gallery.current().is_some(),
        }
    }
    pub fn popup(&self, hwnd: HWND, x: i32, y: i32) -> Option<Command> {
        use Command::*;
        // SAFETY: the menu is owned locally until TrackPopupMenu returns.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let mut cmds = Vec::new();
            let speeds = speed_menu(self.speed, &mut cmds);
            let mut item = |label: &str, cmd, enabled: bool, checked: bool| {
                cmds.push(cmd);
                let flags = MF_STRING
                    | if enabled { 0 } else { MF_GRAYED }
                    | if checked { MF_CHECKED } else { 0 };
                AppendMenuW(
                    menu,
                    flags,
                    cmds.len(),
                    wide(self.prefs.shortcuts.menu_label(cmd, label)).as_ptr(),
                );
            };
            let sep = || {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            };
            item("&Open image…", Click(Open), true, false);
            item("Reload file", Click(Retry), self.selected, false);
            item("Show in &folder", Reveal, self.ready, false);
            item("Properties\tAlt+Enter", Properties, self.ready, false);
            item(
                "Image information",
                Info,
                self.ready || self.info,
                self.info,
            );
            item("Print…", Print, self.ready, false);
            sep();
            item("Copy image", Copy, self.ready, false);
            item("Copy file path", CopyPath, self.ready, false);
            item(
                "Move to Recycle Bin…\tDel",
                Click(Delete),
                self.ready,
                false,
            );
            sep();
            item("Fit to window", Fit, self.ready, false);
            item("Actual pixels", Actual, self.ready, false);
            item("Rotate left", Click(Left), self.ready, false);
            item("Rotate right", Click(Right), self.ready, false);
            item(
                if self.playing {
                    "Stop slideshow"
                } else {
                    "Slideshow"
                },
                Click(Play),
                self.can_play || self.playing,
                false,
            );
            item(
                if self.paused {
                    "Resume animation"
                } else {
                    "Pause animation"
                },
                Animation,
                self.ready && self.animated,
                false,
            );
            item("Fullscreen", Click(Fullscreen), true, self.fullscreen);
            sep();
            item("Always on top", Topmost, true, self.prefs.topmost);
            item("Thumbnail strip", Thumbnails, true, self.prefs.thumbnails);
            item(
                "Transparency grid",
                Checkerboard,
                true,
                self.prefs.checkerboard,
            );
            item("Dark theme", Theme, true, self.dark);
            item("Wheel changes images", Wheel, true, self.prefs.wheel);
            if !speeds.is_null()
                && AppendMenuW(
                    menu,
                    MF_POPUP,
                    speeds as usize,
                    wide("Speed when holding arrow keys").as_ptr(),
                ) == 0
            {
                // A successfully attached submenu is destroyed with its parent.
                DestroyMenu(speeds);
            }
            item("Settings…", Preferences, true, false);
            item("Keyboard shortcuts\tF1", Help, true, false);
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
            cmds.get((chosen as usize).wrapping_sub(1)).copied()
        }
    }
}

#[test]
fn speed_menu_dispatches_each_interval_and_marks_only_the_current_speed() {
    let mut commands = vec![Command::Wheel];
    let menu = speed_menu(BrowseSpeed::Medium, &mut commands);
    assert!(!menu.is_null());
    // SAFETY: inspect our own unshown popup, then release it.
    unsafe {
        assert_eq!(GetMenuItemCount(menu), 3);
        for (position, speed) in BrowseSpeed::ALL.into_iter().enumerate() {
            let id = GetMenuItemID(menu, position as i32);
            assert!(matches!(commands[id as usize - 1], Command::Speed(s) if s == speed));
            let checked = GetMenuState(menu, id, MF_BYCOMMAND) & MF_CHECKED != 0;
            assert_eq!(checked, speed == BrowseSpeed::Medium);
        }
        DestroyMenu(menu);
    }
}
