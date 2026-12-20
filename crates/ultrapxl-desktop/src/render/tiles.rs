//! Keep the full CPU image. Upload just the visible part of very large
//! images. A two-pixel gutter lets the sampler read across internal edges.
use super::*;
use ultrapxl_image::{Cancellation, Image, color::Transform};

const STEP: u32 = 2048;
const PAD: u32 = 2;

struct Tile {
    x: u32,
    y: u32,
    bitmap: ID2D1Bitmap,
}
#[derive(Default)]
pub(super) struct Tiles {
    key: Option<u64>,
    tiles: Vec<Tile>,
}

fn visible(view: &Viewport, m: &ui::Model<'_>, ratio: f32, img: &Image) -> D2D_RECT_F {
    let (_, _, w, h) = m.canvas();
    let (cx, cy) = view.center();
    let (u, v) = (w * ratio - cx, h * ratio - cy);
    let (l, r, t, b) = match view.turns() % 4 {
        0 => (cx, u, cy, v),
        1 => (cy, v, u, cx),
        2 => (u, cx, v, cy),
        _ => (v, cy, cx, u),
    };
    let (x, y) = (img.width as f32 * 0.5, img.height as f32 * 0.5);
    let s = view.scale();
    D2D_RECT_F {
        left: x - (l + 1.) / s,
        right: x + (r + 1.) / s,
        top: y - (t + 1.) / s,
        bottom: y + (b + 1.) / s,
    }
}

impl Tiles {
    pub(super) fn clear(&mut self) {
        self.key = None;
        self.tiles.clear();
    }

    pub(super) fn prepare(
        &mut self,
        rt: &ID2D1RenderTarget,
        photo: (u64, &Arc<Photo>),
        canvas: (&Viewport, &ui::Model<'_>, f32),
        transform: Option<&Transform>,
    ) -> Result<bool> {
        let (view, model, ratio) = canvas;
        let (key, p) = photo;
        let img = &p.image;
        if self.key != Some(key) {
            self.clear();
            self.key = Some(key);
        }
        let rect = visible(view, model, ratio, img);
        let needed = |x: u32, y: u32| {
            (x as f32) < rect.right
                && (y as f32) < rect.bottom
                && ((x + STEP) as f32) > rect.left
                && ((y + STEP) as f32) > rect.top
        };
        self.tiles.retain(|t| needed(t.x, t.y));
        let mut uploaded = false;
        let mut scratch = Vec::new();
        for y in (0..img.height).step_by(STEP as usize) {
            for x in (0..img.width).step_by(STEP as usize) {
                if !needed(x, y) || self.tiles.iter().any(|t| t.x == x && t.y == y) {
                    continue;
                }
                let left = x.saturating_sub(PAD);
                let top = y.saturating_sub(PAD);
                let width = (x + STEP + PAD).min(img.width) - left;
                let height = (y + STEP + PAD).min(img.height) - top;
                let pitch = img.width * 4;
                let start = (top * pitch + left * 4) as usize;
                let source = &img.pixels[start..];
                let (ptr, stride) = if let Some(t) = transform {
                    scratch.clear();
                    for row in 0..height {
                        let i = (row * pitch) as usize;
                        scratch.extend_from_slice(&source[i..i + width as usize * 4]);
                    }
                    t.apply(&mut scratch, &Cancellation::default())
                        .map_err(|_| {
                            windows::core::Error::from(windows::Win32::Foundation::E_FAIL)
                        })?;
                    (scratch.as_ptr(), width * 4)
                } else {
                    (source.as_ptr(), pitch)
                };
                // SAFETY: extents including padding are clamped to the image.
                // The source lasts through the synchronous copy.
                let bitmap = unsafe {
                    rt.CreateBitmap(
                        D2D_SIZE_U { width, height },
                        Some(ptr.cast()),
                        stride,
                        &D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.,
                            dpiY: 96.,
                        },
                    )?
                };
                self.tiles.push(Tile { x, y, bitmap });
                uploaded = true;
            }
        }
        Ok(uploaded)
    }

    pub(super) fn draw(&self, target: &Target, img: &Image, zoom: f32, ratio: f32) {
        let scale = zoom / ratio;
        let rt = &target.rt;
        for Tile { x, y, bitmap } in &self.tiles {
            let rect = |l: u32, t: u32, r: u32, b: u32| D2D_RECT_F {
                left: l as f32 * scale,
                top: t as f32 * scale,
                right: r.min(img.width) as f32 * scale,
                bottom: b.min(img.height) as f32 * scale,
            };
            let inner = rect(*x, *y, x + STEP, y + STEP);
            let dest = rect(
                x.saturating_sub(PAD),
                y.saturating_sub(PAD),
                x + STEP + PAD,
                y + STEP + PAD,
            );
            // SAFETY: the transform is a multiple of 90 degrees. Aliased
            // clips divide the shared pixels between adjacent tiles exactly once.
            unsafe {
                rt.PushAxisAlignedClip(&inner, D2D1_ANTIALIAS_MODE_ALIASED);
                if zoom < 0.75
                    && let Some(ctx) = target.backend.context()
                {
                    ctx.DrawBitmap(
                        bitmap,
                        Some(&dest),
                        1.,
                        D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
                        None,
                        None,
                    );
                } else {
                    let mode = if zoom == 1. {
                        D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                    } else {
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                    };
                    rt.DrawBitmap(bitmap, Some(&dest), 1., mode, None);
                }
                rt.PopAxisAlignedClip();
            }
        }
    }
}
