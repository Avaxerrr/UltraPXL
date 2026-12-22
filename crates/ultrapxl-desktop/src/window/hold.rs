//! Let Windows decide when a press becomes a hold. Once repeating, issue at
//! most one step per painted frame, independent of the keyboard repeat rate.
use super::*;

pub(super) struct HeldKey {
    pub key: u16,
    delta: isize,
    phase: Phase,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Pressed,
    AwaitingFrame,
    Armed,
}

impl HeldKey {
    pub fn repeating(&self) -> bool {
        self.phase != Phase::Pressed
    }
    fn begin_repeat(&mut self, key: u16) -> bool {
        if key != self.key || self.phase != Phase::Pressed {
            return false;
        }
        self.phase = Phase::AwaitingFrame;
        true
    }

    fn take_timer(&mut self) -> bool {
        if self.phase != Phase::Armed {
            return false;
        }
        self.phase = Phase::AwaitingFrame;
        true
    }

    pub fn schedule(&mut self, hwnd: HWND, viewer: &Viewer, now: Instant) {
        if self.phase != Phase::AwaitingFrame {
            return;
        }
        if let Some(wait) = viewer.repeat_wait(self.delta, now) {
            let ms = wait.as_nanos().div_ceil(1_000_000).max(1) as u32;
            // SAFETY: window-local ID, no callback. A failed timer still
            // lets subsequent native repeats attempt the next step.
            self.phase = if unsafe { SetTimer(hwnd, REPEAT, ms, None) } != 0 {
                Phase::Armed
            } else {
                Phase::Pressed
            };
        }
    }

    fn advance(&mut self, hwnd: HWND, viewer: &mut Viewer) -> bool {
        let now = Instant::now();
        if viewer.step(self.delta, true, now) {
            return true;
        }
        // Recheck after an early or stale timer. No wakeup is scheduled
        // during loading, at the folder edge or while taps have priority.
        self.schedule(hwnd, viewer, now);
        false
    }
}

pub(super) fn cancel(hwnd: HWND) {
    if with(|a| a.held.take().is_some_and(|h| h.phase == Phase::Armed)) {
        // SAFETY: only disarm our own window timer.
        unsafe { KillTimer(hwnd, REPEAT) };
    }
}

pub(super) fn keydown(hwnd: HWND, key: u16, button: ui::Button, repeat: bool) {
    if !repeat {
        cancel(hwnd);
        with(|a| {
            a.held = Some(HeldKey {
                key,
                delta: if button == Previous { -1 } else { 1 },
                phase: Phase::Pressed,
            })
        });
        actions::step(hwnd, button);
    } else if with(|a| {
        a.held
            .as_mut()
            .is_some_and(|h| h.begin_repeat(key) && h.advance(hwnd, &mut a.viewer))
    }) {
        refresh(hwnd);
    }
}

pub(super) fn tick(hwnd: HWND) {
    // SAFETY: treat the periodic window timer as a one-shot. KillTimer
    // cannot remove an already queued WM_TIMER, so verify ownership too.
    unsafe { KillTimer(hwnd, REPEAT) };
    if with(|a| {
        a.held
            .as_mut()
            .is_some_and(|h| h.take_timer() && h.advance(hwnd, &mut a.viewer))
    }) {
        refresh(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_repeat_stream_can_own_a_press() {
        let mut held = HeldKey {
            key: VK_RIGHT,
            delta: 1,
            phase: Phase::Pressed,
        };
        assert!(!held.take_timer(), "stale timer from an earlier hold");
        assert!(!held.begin_repeat(VK_NEXT), "different key, same direction");
        assert!(held.begin_repeat(VK_RIGHT));
        assert!(!held.begin_repeat(VK_RIGHT), "still loading");
        assert!(!held.take_timer());
        held.phase = Phase::Armed;
        assert!(!held.begin_repeat(VK_RIGHT), "already scheduled");
        assert!(held.take_timer());
        assert!(!held.take_timer(), "duplicate timer");
    }
}
