//! Expand and upload just the visible part of very large
//! images. Cover the downsampling footprint across internal edges.
use super::*;
use ultrapxl_image::{Cancellation, Frame, color::Transform};

fn tile_size(img: &Frame) -> u32 {
    if img.as_bgra().is_some() { 2048 } else { 1024 }
}
// A fixed two-texel border becomes a fraction of a screen pixel at
// strong reductions. Multisampling then blends an internal edge with
// transparent black. Cover one output pixel, with a bounded worst case.
fn gutter(zoom: f32) -> u32 {
    (zoom.recip().ceil() as u32).clamp(2, 128)
}

struct Tile {
    x: u32,
    y: u32,
    bitmap: ID2D1Bitmap,
}
#[derive(Default)]
pub(super) struct Tiles {
    key: Option<u64>,
    tiles: Vec<Tile>,
    gutter: u32,
}

fn visible(view: &Viewport, m: &ui::Model<'_>, ratio: f32, img: &Frame) -> D2D_RECT_F {
    let (_, _, w, h) = m.active_canvas();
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
        self.gutter = 0;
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
        let step = tile_size(img);
        let required = gutter(view.scale());
        if self.key != Some(key) || self.gutter < required {
            self.clear();
            self.key = Some(key);
            self.gutter = required;
        }
        let pad = self.gutter;
        let rect = visible(view, model, ratio, img);
        let needed = |x: u32, y: u32| {
            (x as f32) < rect.right
                && (y as f32) < rect.bottom
                && ((x + step) as f32) > rect.left
                && ((y + step) as f32) > rect.top
        };
        self.tiles.retain(|t| needed(t.x, t.y));
        let mut uploaded = false;
        let mut scratch = Vec::new();
        for y in (0..img.height).step_by(step as usize) {
            for x in (0..img.width).step_by(step as usize) {
                if !needed(x, y) || self.tiles.iter().any(|t| t.x == x && t.y == y) {
                    continue;
                }
                let left = x.saturating_sub(pad);
                let top = y.saturating_sub(pad);
                let width = (x + step + pad).min(img.width) - left;
                let height = (y + step + pad).min(img.height) - top;
                let (ptr, stride) = if let Some(bytes) = img.as_bgra()
                    && transform.is_none()
                {
                    let start = ((top * img.width + left) * 4) as usize;
                    (bytes[start..].as_ptr(), img.width * 4)
                } else {
                    // A single bounded upload buffer covers both native packed
                    // samples and optional monitor conversion.
                    if scratch.is_empty() {
                        let size = (img.width.min(step + 2 * pad)
                            * img.height.min(step + 2 * pad)
                            * 4) as usize;
                        scratch.try_reserve_exact(size).map_err(|_| {
                            windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY)
                        })?;
                        scratch.resize(size, 0);
                    }
                    let tile = &mut scratch[..(width * height * 4) as usize];
                    img.copy_region(left, top, width, tile);
                    if let Some(t) = transform {
                        t.apply(tile, &Cancellation::default()).map_err(|_| {
                            windows::core::Error::from(windows::Win32::Foundation::E_FAIL)
                        })?;
                    }
                    (scratch.as_ptr(), width * 4)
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

    pub(super) fn draw(&self, target: &Target, img: &Frame, zoom: f32, ratio: f32) {
        let step = tile_size(img);
        let pad = self.gutter;
        let scale = zoom / ratio;
        let rt = &target.rt;
        for Tile { x, y, bitmap } in &self.tiles {
            let rect = |l: u32, t: u32, r: u32, b: u32| D2D_RECT_F {
                left: l as f32 * scale,
                top: t as f32 * scale,
                right: r.min(img.width) as f32 * scale,
                bottom: b.min(img.height) as f32 * scale,
            };
            let inner = rect(*x, *y, x + step, y + step);
            let dest = rect(
                x.saturating_sub(pad),
                y.saturating_sub(pad),
                x + step + pad,
                y + step + pad,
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
