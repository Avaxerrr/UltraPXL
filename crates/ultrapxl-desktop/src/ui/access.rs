//! Keyboard traversal and system colors for the owner-drawn controls.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Contrast(pub(crate) Palette);

pub fn high_contrast() -> Option<Contrast> {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

    let mut state = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: the output is a writable HIGHCONTRASTW for this synchronous
    // query. No scheme name or pointer escapes the call.
    unsafe {
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            state.cbSize,
            (&raw mut state).cast(),
            0,
        ) == 0
            || !state.dwFlags.contains(HCF_HIGHCONTRASTON)
        {
            return None;
        }
        let color = |index| {
            let [r, g, b, _] = GetSysColor(index).to_le_bytes();
            u32::from_be_bytes([0, r, g, b])
        };
        let ink = color(COLOR_WINDOWTEXT);
        let paper = color(COLOR_WINDOW);
        let accent = color(COLOR_HIGHLIGHT);
        Some(Contrast(Palette {
            text: ink,
            muted: ink,
            disabled: color(COLOR_GRAYTEXT),
            title: paper,
            panel: paper,
            edge: ink,
            hover: accent,
            pressed: accent,
            accent,
            on_accent: color(COLOR_HIGHLIGHTTEXT),
            warning: ink,
            boost: ink,
        }))
    }
}

impl Model<'_> {
    pub fn control_label(&self, id: Button) -> &'static str {
        use Button::*;
        match id {
            Open => "Open file",
            Transport if self.video.is_some_and(|s| s.ended) => "Replay",
            Transport if self.video.is_some_and(|s| s.paused) => "Play",
            Transport => "Pause",
            Seek => "Seek",
            Clock => "Toggle milliseconds",
            Mute if self.video.is_some_and(|s| s.sound.muted) => "Unmute",
            Mute => "Mute",
            Rate => "Playback speed",
            Loop => "Loop video",
            Rewind => "Skip backward",
            Forward => "Skip forward",
            Captions => "Subtitles",
            Tracks => "Playback options",
            Details if self.video.is_some() => "Video information",
            Retry => "Try again",
            Minimize => "Minimize",
            Maximize if self.maximized => "Restore",
            Maximize => "Maximize",
            Close => "Close",
            ZoomOut => "Zoom out",
            ZoomIn => "Zoom in",
            Zoom => "Fit / actual size",
            Strip if self.strip => "Hide thumbnails",
            Strip => "Show thumbnails",
            Details if self.info => "Hide image information",
            Details => "Show image information",
            Previous => "Previous file",
            Next => "Next file",
            Play if self.playing => "Stop slideshow",
            Play => "Start slideshow",
            Left => "Rotate left",
            Right => "Rotate right",
            Fullscreen if self.fullscreen => "Exit fullscreen",
            Fullscreen => "Fullscreen",
            Edit => "Quick Edit",
            Delete => "Move to Recycle Bin",
            Menu => "More options",
        }
    }

    // Start with the image controls. The caption cluster is appended in
    // visual order. Use exactly the same visibility and enablement as clicks.
    pub fn tab_target(&self, reverse: bool) -> Option<Button> {
        let mut controls = Layout::new(self).controls;
        controls.retain(|b| b.enabled);
        if controls.is_empty() {
            return None;
        }
        controls.sort_by(|a, b| {
            let caption = |c: &Control| !self.fullscreen && c.bounds.top < TITLE_HEIGHT;
            caption(a).cmp(&caption(b)).then_with(|| {
                if caption(a) {
                    a.bounds.left.total_cmp(&b.bounds.left)
                } else {
                    a.bounds
                        .top
                        .total_cmp(&b.bounds.top)
                        .then_with(|| a.bounds.left.total_cmp(&b.bounds.left))
                }
            })
        });
        let n = controls.len();
        let index = controls.iter().position(|b| Some(b.id) == self.focus);
        let i = if reverse {
            (index.unwrap_or(0) + n - 1) % n
        } else {
            index.map_or(0, |i| (i + 1) % n)
        };
        Some(controls[i].id)
    }

    pub fn enabled_focus(&self) -> Option<Button> {
        let id = self.focus?;
        Layout::new(self)
            .controls
            .iter()
            .any(|b| b.id == id && b.enabled)
            .then_some(id)
    }
}

pub(super) fn outline(p: &Paint<'_>, control: &Control, c: &Palette) {
    let b = control.bounds;
    let inset = |d: f32| {
        rect(
            b.left + d,
            b.top + d,
            b.right - b.left - 2. * d,
            b.bottom - b.top - 2. * d,
        )
    };
    // Two contrasting strokes keep the focus visible on a selected button.
    p.border(inset(3.), 6., c.panel, 4.);
    p.border(inset(3.), 6., c.text, 2.);
}
