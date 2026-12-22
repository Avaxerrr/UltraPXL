/// Coordinates are physical pixels relative to the top-left of the photo
/// canvas. The host handles DPI and window chrome before dispatching input.
#[derive(Debug, Clone)]
pub struct Viewport {
    canvas: (f32, f32),
    // Image dimensions after applying the user's quarter-turns.
    image: (f32, f32),
    turns: u8,
    // None is fit mode, including when the current fit happens to be 100%.
    manual_scale: Option<f32>,
    // Moving the canvas center (e.g. resize) preserves the point of interest.
    offset: (f32, f32),
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            canvas: (1.0, 1.0),
            image: (1.0, 1.0),
            turns: 0,
            manual_scale: None,
            offset: (0.0, 0.0),
        }
    }
}

impl Viewport {
    pub fn set_image(&mut self, width: u32, height: u32) {
        self.image = (width.max(1) as f32, height.max(1) as f32);
        self.turns = 0;
        self.fit();
    }

    /// Keep the same physical zoom and relative center in another image.
    /// Fit remains independent per pane. As with resizing, clamp to the
    /// destination edges so a smaller image cannot pan into blank space.
    pub fn linked(&self, width: u32, height: u32) -> Self {
        let size = (width.max(1) as f32, height.max(1) as f32);
        let image = if self.turns % 2 == 1 {
            (size.1, size.0)
        } else {
            size
        };
        let mut next = Self {
            image,
            offset: (
                self.offset.0 * (image.0 / self.image.0),
                self.offset.1 * (image.1 / self.image.1),
            ),
            ..self.clone()
        };
        next.constrain();
        next
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.canvas = (width.max(1.0), height.max(1.0));
        self.constrain();
    }

    pub fn rotate(&mut self, clockwise: bool) {
        self.turns = (self.turns + if clockwise { 1 } else { 3 }) % 4;
        self.image = (self.image.1, self.image.0);
        let (dx, dy) = self.offset;
        self.offset = if clockwise { (-dy, dx) } else { (dy, -dx) };
        self.constrain();
    }

    pub fn turns(&self) -> u8 {
        self.turns
    }

    pub fn fit(&mut self) {
        self.manual_scale = None;
        self.offset = (0.0, 0.0);
    }

    pub fn is_fit(&self) -> bool {
        self.manual_scale.is_none()
    }

    fn fit_scale(&self) -> f32 {
        let (w, h) = self.canvas;
        (w / self.image.0).min(h / self.image.1).min(1.0)
    }

    pub fn scale(&self) -> f32 {
        self.manual_scale.unwrap_or_else(|| self.fit_scale())
    }

    pub fn center(&self) -> (f32, f32) {
        let (w, h) = self.canvas;
        (0.5 * w + self.offset.0, 0.5 * h + self.offset.1)
    }

    pub fn actual(&mut self) {
        let (w, h) = self.canvas;
        self.scale_to(1.0, 0.5 * w, 0.5 * h);
    }

    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        if !factor.is_finite() || factor <= 0.0 || factor == 1.0 || !x.is_finite() || !y.is_finite()
        {
            return;
        }
        let scale = (self.scale() * factor).min(64.0);
        // Reciprocal wheel steps can land a few rounding errors above Fit.
        // Restore Fit mode itself so future resizes follow the canvas.
        if factor < 1.0 && scale <= self.fit_scale() * (1.0 + 8.0 * f32::EPSILON) {
            self.fit();
        } else {
            self.scale_to(scale, x, y);
        }
    }

    fn scale_to(&mut self, scale: f32, x: f32, y: f32) {
        // The signed distance from anchor to image center changes by exactly
        // the scale ratio. Apply the difference before enforcing pan limits.
        let (cx, cy) = self.center();
        let change = scale / self.scale() - 1.0;
        self.offset.0 += (cx - x) * change;
        self.offset.1 += (cy - y) * change;
        self.manual_scale = Some(scale);
        self.constrain();
    }

    pub fn can_pan(&self) -> bool {
        let scale = self.scale();
        !self.is_fit()
            && (self.image.0 * scale > self.canvas.0 || self.image.1 * scale > self.canvas.1)
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !self.is_fit() && dx.is_finite() && dy.is_finite() {
            self.offset.0 += dx;
            self.offset.1 += dy;
            self.constrain();
        }
    }

    fn constrain(&mut self) {
        let Some(scale) = self.manual_scale else {
            return;
        };
        // A resize or quarter-turn can raise the floor. Keep explicit 100%
        // mode even when the new canvas happens to fit the entire image.
        if scale < self.fit_scale() {
            self.fit();
            return;
        }
        let x_limit = (self.image.0 * scale - self.canvas.0).max(0.0) * 0.5;
        let y_limit = (self.image.1 * scale - self.canvas.1).max(0.0) * 0.5;
        self.offset.0 = self.offset.0.clamp(-x_limit, x_limit);
        self.offset.1 = self.offset.1.clamp(-y_limit, y_limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_recenters_a_rotated_pan_and_restores_browsing() {
        let mut v = Viewport::default();
        v.resize(800., 600.);
        v.set_image(320, 240);
        v.actual();
        assert!(!v.can_pan());
        v.set_image(1920, 1080);
        v.rotate(true);
        v.actual();
        assert!(v.can_pan());
        v.pan(-80., 60.);
        assert_eq!(v.center(), (320., 360.));
        v.fit();
        assert!(v.is_fit() && !v.can_pan());
        assert_eq!(v.turns(), 1);
        assert_eq!(v.center(), (400., 300.));
    }

    #[test]
    fn linked_views_follow_relative_center_and_physical_zoom() {
        let mut v = Viewport::default();
        v.resize(400., 300.);
        v.set_image(800, 600);
        assert_eq!(v.linked(1600, 1200).scale(), 0.25);
        v.actual();
        v.pan(-100., 60.);
        let twin = v.linked(1600, 1200);
        assert_eq!(twin.scale(), 1.);
        assert_eq!(twin.center(), (0., 270.));
        v.rotate(true);
        let twin = v.linked(1600, 1200);
        assert_eq!(twin.turns(), 1);
        assert_eq!(twin.center(), (80., -50.));
        assert_eq!(v.linked(16, 24).center(), (200., 150.));
    }
}
