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
        if factor.is_finite() && factor > 0.0 && x.is_finite() && y.is_finite() {
            let min_zoom = self.fit_scale().min(0.01);
            let scale = (self.scale() * factor).clamp(min_zoom, 64.0);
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

    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !self.is_fit() && dx.is_finite() && dy.is_finite() {
            self.offset.0 += dx;
            self.offset.1 += dy;
            self.constrain();
        }
    }

    fn constrain(&mut self) {
        let scale = self.scale();
        let x_limit = (self.image.0 * scale - self.canvas.0).max(0.0) * 0.5;
        let y_limit = (self.image.1 * scale - self.canvas.1).max(0.0) * 0.5;
        self.offset.0 = self.offset.0.clamp(-x_limit, x_limit);
        self.offset.1 = self.offset.1.clamp(-y_limit, y_limit);
    }
}
