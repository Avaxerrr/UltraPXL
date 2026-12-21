//! Optional inspection state. Pinned photos are immutable snapshots and
//! never participate in file commands or gallery selection.
use super::*;

#[derive(Default)]
pub(super) struct Inspection {
    pub(super) reference: Option<ui::Reference>,
    pub(super) keep_zoom: bool,
    pub(super) remembered: Option<Viewport>,
    pub(super) histogram: bool,
    readout: bool,
    cursor: Option<(f32, f32)>,
}

impl Viewer {
    pub fn comparing(&self) -> bool {
        self.inspection.reference.is_some()
    }

    pub fn toggle_compare(&mut self) {
        if let Some(left) = self.inspection.reference.take() {
            self.workers.release(left.photo);
            if !self.inspection.keep_zoom {
                self.inspection.remembered = None;
            }
            self.prepare();
        } else if self.can_interact()
            && let Some((id, photo)) = self.displayed()
        {
            self.inspection.reference = Some(ui::Reference {
                id,
                photo: photo.clone(),
                title: self.title.clone(),
            });
            self.inspect();
            self.prepare();
        }
    }

    pub fn readout(&self) -> bool {
        self.inspection.readout
    }

    pub fn toggle_readout(&mut self) {
        self.inspection.readout = !self.inspection.readout;
    }

    pub fn track_pixel(&mut self, point: Option<(f32, f32)>) -> bool {
        let changed = self.inspection.cursor != point;
        self.inspection.cursor = point;
        changed && self.inspection.readout
    }

    pub(super) fn probe(&self) -> Option<ui::Probe<'_>> {
        if !self.inspection.readout || !self.can_interact() {
            return None;
        }
        Some(ui::Probe {
            view: &self.view,
            current: &self.displayed()?.1.image,
            cursor: self.inspection.cursor,
            ratio: self.scale,
        })
    }

    pub fn histogram_enabled(&self) -> bool {
        self.inspection.histogram
    }

    pub fn toggle_histogram(&mut self) {
        self.inspection.histogram = !self.inspection.histogram;
        if self.inspection.histogram && self.animated {
            // A graph describes one specific frame. Resuming playback hides it.
            self.paused = true;
        }
        self.refresh_extras();
    }

    pub(super) fn remember_view(&mut self) {
        if !self.comparing() && !self.inspection.keep_zoom {
            self.inspection.remembered = None;
        } else if !self.loading && self.photo.is_some() {
            self.inspection.remembered = Some(self.view.clone());
        }
    }

    pub(super) fn restore_view(&mut self, width: u32, height: u32) {
        if let Some(mut old) = self.inspection.remembered.take() {
            if !self.comparing() {
                // Rotation belongs to the file. Undo it before mapping the
                // point of interest to the next oriented image.
                while old.turns() != 0 {
                    old.rotate(false);
                }
            }
            self.view = old.linked(width, height);
        } else {
            self.view.set_image(width, height);
        }
    }
}
