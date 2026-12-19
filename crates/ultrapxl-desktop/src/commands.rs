use crate::{
    prefs::BrowseSpeed,
    shell::wide,
    ui::Button::{self, *},
    viewer::Viewer,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy)]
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
}

pub fn down(key: u16) -> bool {
    // SAFETY: querying the keyboard state in the message loop.
    unsafe { GetKeyState(key.into()) < 0 }
}

pub fn key(key: u16) -> Option<Command> {
    use Command::*;
    let ctrl = down(VK_CONTROL);
    Some(match key {
        VK_O if ctrl => Click(Open),
        VK_C if ctrl && down(VK_SHIFT) => CopyPath,
        VK_C if ctrl => Copy,
        VK_0 | VK_NUMPAD0 if ctrl => Fit,
        VK_1 | VK_NUMPAD1 if ctrl => Actual,
        VK_R if ctrl && down(VK_SHIFT) => Click(Left),
        VK_R if ctrl => Click(Right),
        VK_ADD | VK_OEM_PLUS => Click(ZoomIn),
        VK_SUBTRACT | VK_OEM_MINUS => Click(ZoomOut),
        VK_LEFT | VK_PRIOR => Click(Previous),
        VK_RIGHT | VK_NEXT => Click(Next),
        VK_HOME => Home,
        VK_END => End,
        VK_ESCAPE => Escape,
        VK_DELETE => Click(Delete),
        VK_F11 => Click(Fullscreen),
        VK_F5 | VK_SPACE => Click(Play),
        VK_F1 => Help,
        VK_APPS => Click(Menu),
        VK_F10 if down(VK_SHIFT) => Click(Menu),
        _ => return None,
    })
}

pub struct Options {
    ready: bool,
    can_play: bool,
    playing: bool,
    dark: bool,
    wheel: bool,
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
    pub fn from(v: &Viewer, wheel: bool) -> Self {
        Self {
            ready: v.can_interact(),
            can_play: v.can_interact() && v.gallery.len() > 1,
            playing: v.playing,
            dark: v.dark,
            wheel,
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
                AppendMenuW(menu, flags, cmds.len(), wide(label).as_ptr());
            };
            let sep = || {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            };
            item("&Open image…\tCtrl+O", Click(Open), true, false);
            item("Reload file", Click(Retry), self.selected, false);
            item("Show in &folder", Reveal, self.ready, false);
            item("Properties\tAlt+Enter", Properties, self.ready, false);
            sep();
            item("Copy image\tCtrl+C", Copy, self.ready, false);
            item("Copy file path\tCtrl+Shift+C", CopyPath, self.ready, false);
            item(
                "Move to Recycle Bin…\tDel",
                Click(Delete),
                self.ready,
                false,
            );
            sep();
            item("Fit to window\tCtrl+0", Fit, self.ready, false);
            item("Actual pixels\tCtrl+1", Actual, self.ready, false);
            item("Rotate left\tCtrl+Shift+R", Click(Left), self.ready, false);
            item("Rotate right\tCtrl+R", Click(Right), self.ready, false);
            item(
                if self.playing {
                    "Stop slideshow\tF5"
                } else {
                    "Slideshow\tF5"
                },
                Click(Play),
                self.can_play || self.playing,
                false,
            );
            item("Fullscreen\tF11", Click(Fullscreen), true, self.fullscreen);
            sep();
            item("Dark theme", Theme, true, self.dark);
            item("Wheel changes images", Wheel, true, self.wheel);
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

pub const HELP: &str = "Open a photo\tCtrl+O or drop a file\nPrevious / next\tLeft / Right\nFirst / last\tHome / End\nZoom\tWheel or + / −\nSwap wheel action\tHold Ctrl\nPan\tDrag the image\nFit / actual size\tCtrl+0 / Ctrl+1\nRotate right / left\tCtrl+R / Ctrl+Shift+R\nSlideshow\tF5 or Space\nFullscreen\tF11 or double-click\nStop / exit fullscreen\tEsc\nCopy / copy path\tCtrl+C / Ctrl+Shift+C\nProperties\tAlt+Enter\nMore options\tRight-click or Shift+F10";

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
