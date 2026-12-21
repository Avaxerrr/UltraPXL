//! After Fit settles, keep the exact screen-sized photo layer. The CPU
//! photo remains the only source for zoom, resize, rotation and export.
use super::*;

#[derive(PartialEq)]
pub(super) struct Key {
    id: u64,
    size: (f32, f32),
    dpi: f32,
    canvas: (f32, f32, f32, f32),
    center: (f32, f32),
    scale: f32,
    turns: u8,
    dark: bool,
    contrast: Option<ui::Contrast>,
    grid: bool,
}
impl Key {
    pub(super) fn new(id: u64, m: &ui::Model<'_>, v: &Viewport, dpi: f32) -> Self {
        Self {
            id,
            size: (m.w, m.h),
            dpi,
            canvas: m.active_canvas(),
            center: v.center(),
            scale: v.scale(),
            turns: v.turns(),
            dark: m.dark,
            contrast: m.contrast,
            grid: m.checkerboard,
        }
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Empty,
    New,
    Waiting,
    Capture,
    Ready(ID2D1Bitmap),
    Unavailable,
}

#[derive(Default)]
pub(super) struct Cache {
    key: Option<Key>,
    stage: Stage,
}

impl Cache {
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        matches!(self.stage, Stage::Ready(_))
    }
    pub(super) fn prepare(&mut self, key: Option<Key>) -> bool {
        if self.key != key {
            self.stage = if key.is_some() {
                Stage::New
            } else {
                Stage::Empty
            };
            self.key = key;
        }
        matches!(self.stage, Stage::Ready(_))
    }
    pub(super) fn arm(&mut self) -> bool {
        if !matches!(self.stage, Stage::New) {
            return false;
        }
        self.stage = Stage::Waiting;
        true
    }
    pub(super) fn settle(&mut self) -> bool {
        if !matches!(self.stage, Stage::Waiting) {
            return false;
        }
        self.stage = Stage::Capture;
        true
    }
    pub(super) fn capture(&mut self, rt: &ID2D1RenderTarget) -> bool {
        if !matches!(self.stage, Stage::Capture) {
            return false;
        }
        self.stage = Stage::Unavailable;
        // SAFETY: same device, format and physical dimensions. This copy
        // flushes photo commands before UI drawing and flip discard.
        unsafe {
            let size = rt.GetPixelSize();
            if u64::from(size.width) * u64::from(size.height) > 32 * 1024 * 1024 {
                return false;
            }
            let dpi = self.key.as_ref().unwrap().dpi;
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: rt.GetPixelFormat(),
                dpiX: dpi,
                dpiY: dpi,
            };
            let Ok(bitmap) = rt.CreateBitmap(size, None, 0, &props) else {
                return false;
            };
            if bitmap.CopyFromRenderTarget(None, rt, None).is_err() {
                return false;
            }
            self.stage = Stage::Ready(bitmap);
        }
        true
    }
    pub(super) fn draw(&self, rt: &ID2D1RenderTarget) {
        if let Stage::Ready(bitmap) = &self.stage {
            // SAFETY: cache hits require an identical surface, transform,
            // canvas and background. Draw at 1:1 with the identity transform.
            unsafe {
                rt.DrawBitmap(
                    bitmap,
                    None,
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
        }
    }
}
