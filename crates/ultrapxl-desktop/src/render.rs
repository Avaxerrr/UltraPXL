//! Direct2D resources never leave the window thread.
mod display;
mod tiles;
pub use display::UPDATED as DISPLAY_UPDATED;
mod flip;
use crate::{runtime::Photo, ui};
use std::{sync::Arc, time::Instant};
use ultrapxl_core::Viewport;
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{Interface, Result},
};
use windows_numerics::Matrix3x2;

/// CPU time between Direct2D calls. Only the hidden benchmark supplies a
/// profile. A measured upload or EndDraw can include waiting on the driver.
pub struct PaintProfile {
    last: Instant,
    pub immediate: bool,
    pub target_us: u128,
    pub upload: &'static str,
    pub upload_us: u128,
    pub record_us: u128,
    pub end_draw_us: u128,
    pub backend: &'static str,
    pub present_us: u128,
    #[cfg(test)]
    pub capture: Option<Vec<u8>>,
}

impl PaintProfile {
    pub fn start(now: Instant, immediate: bool) -> Self {
        Self {
            last: now,
            immediate,
            target_us: 0,
            upload: "none",
            upload_us: 0,
            record_us: 0,
            end_draw_us: 0,
            backend: "hwnd",
            present_us: 0,
            #[cfg(test)]
            capture: None,
        }
    }

    fn lap(&mut self) -> u128 {
        let now = Instant::now();
        let duration = now.duration_since(self.last);
        self.last = now;
        duration.as_micros()
    }
}

pub struct Renderer {
    target: Option<Target>,
    pub display: display::Display,
    tiles: tiles::Tiles,
    #[cfg(test)]
    pub force_tiles: bool,
    bitmap: Option<(u64, ID2D1Bitmap)>,
    ui: ui::Ui,
    legacy: bool,
}

// Keep target-dependent resources together so a device reset drops all
// references. Reusing a brush avoids a graphics allocation on every pan.
struct Target {
    rt: ID2D1RenderTarget,
    backend: Backend,
    brush: ID2D1SolidColorBrush,
}

enum Backend {
    Window(Option<ID2D1DeviceContext>),
    Flip(flip::Chain),
}

impl Backend {
    fn context(&self) -> Option<&ID2D1DeviceContext> {
        match self {
            Self::Window(ctx) => ctx.as_ref(),
            Self::Flip(chain) => Some(&chain.context),
        }
    }
    fn reuse(&self, bytes: usize) -> bool {
        // Large CopyFromMemory transfers on the flip path can leave
        // a full staging allocation resident even after changing sizes.
        matches!(self, Self::Window(_)) || bytes < 16 * 1024 * 1024
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            target: None,
            display: Default::default(),
            tiles: Default::default(),
            #[cfg(test)]
            force_tiles: false,
            bitmap: None,
            ui: ui::Ui::new()?,
            legacy: false,
        })
    }
    pub fn reset(&mut self) {
        // A failed device must not trap the retry on the same backend.
        self.legacy = true;
        self.invalidate_pixels();
        self.target = None;
    }
    pub fn invalidate_pixels(&mut self) {
        self.tiles.clear();
        self.ui.reset_resources();
        self.bitmap = None;
    }
    #[cfg(test)]
    pub fn current_bitmap(&self) -> Option<(u64, ID2D1Bitmap)> {
        self.bitmap.clone()
    }
    pub fn paint(
        &mut self,
        hwnd: HWND,
        dpi: f32,
        m: &ui::Model<'_>,
        view: &Viewport,
        photo: Option<(u64, &Arc<Photo>)>,
    ) -> Result<()> {
        self.paint_profiled(hwnd, dpi, m, view, photo, None)
    }

    /// Can overlap device initialization with decoding the first frame.
    /// A device reset or failed warmup leaves normal painting free to retry.
    pub fn prepare_target(
        &mut self,
        hwnd: HWND,
        dpi: f32,
        m: &ui::Model<'_>,
        immediate: bool,
    ) -> Result<()> {
        let ratio = dpi / 96.;
        let size = D2D_SIZE_U {
            width: (m.w * ratio).round().max(1.) as u32,
            height: (m.h * ratio).round().max(1.) as u32,
        };
        // SAFETY: hwnd is live and belongs to this thread. The device
        // context and brush stay with the render target that created them.
        unsafe {
            if self.target.is_none() && !immediate && !self.legacy {
                match flip::Chain::create(hwnd, size, dpi, ui::background(m.dark)) {
                    Ok(target) => self.target = Some(target),
                    Err(_) => self.legacy = true,
                }
            }
            if self.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    dpiX: dpi,
                    dpiY: dpi,
                    ..Default::default()
                };
                let factory: ID2D1Factory =
                    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
                let rt = factory.CreateHwndRenderTarget(
                    &props,
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd,
                        pixelSize: size,
                        // The visible viewer always uses normal presentation.
                        presentOptions: if immediate {
                            D2D1_PRESENT_OPTIONS_IMMEDIATELY
                        } else {
                            D2D1_PRESENT_OPTIONS_NONE
                        },
                    },
                )?;
                self.target = Some(Target {
                    backend: Backend::Window(rt.cast().ok()),
                    brush: rt.CreateSolidColorBrush(&ui::background(m.dark), None)?,
                    rt: rt.into(),
                });
            }
            let target = self.target.as_ref().unwrap();
            let rt = &target.rt;
            rt.SetDpi(dpi, dpi);
            if rt.GetPixelSize() != size {
                if let Backend::Flip(chain) = &target.backend {
                    chain.resize(size, dpi)?;
                } else {
                    rt.cast::<ID2D1HwndRenderTarget>()?.Resize(&size)?;
                }
            }
        }
        Ok(())
    }

    pub fn paint_profiled(
        &mut self,
        hwnd: HWND,
        dpi: f32,
        m: &ui::Model<'_>,
        view: &Viewport,
        photo: Option<(u64, &Arc<Photo>)>,
        mut profile: Option<&mut PaintProfile>,
    ) -> Result<()> {
        self.prepare_target(hwnd, dpi, m, profile.as_ref().is_some_and(|p| p.immediate))?;
        let ratio = dpi / 96.;
        let target = self.target.as_ref().unwrap();
        let rt = &target.rt;
        // SAFETY: D2D copies source pixels before CreateBitmap returns.
        // Clip and draw calls pair and the target lives through EndDraw.
        unsafe {
            if let Some(p) = &mut profile {
                p.target_us = p.lap();
            }
            let tiled = photo.is_some_and(|(_, p)| {
                p.image.as_bgra().is_none()
                    || p.image.bgra_len() > ultrapxl_image::NORMAL_FRAME_BYTES
                    || self.display.transform.is_some()
                    || p.image.width.max(p.image.height) > rt.GetMaximumBitmapSize()
            });
            #[cfg(test)]
            let tiled = tiled || (self.force_tiles && photo.is_some());
            if !tiled {
                self.tiles.clear();
            }
            match photo {
                Some(item) if tiled => {
                    self.bitmap = None;
                    let uploaded = self.tiles.prepare(
                        rt,
                        item,
                        (view, m, ratio),
                        self.display.transform.as_ref(),
                    )?;
                    if uploaded && let Some(p) = &mut profile {
                        p.upload = "tiles";
                    }
                }
                Some((id, p)) if self.bitmap.as_ref().map(|b| b.0) != Some(id) => {
                    let img = &p.image;
                    let data = img.as_bgra().expect("packed frames are always tiled");
                    let pixels = D2D_SIZE_U {
                        width: img.width,
                        height: img.height,
                    };
                    let pitch = img.width * 4;
                    assert_eq!(data.len(), pitch as usize * img.height as usize);
                    // The previous draw has finished. Replace every pixel on
                    // a compatible bitmap before binding it to a new photo.
                    if let Some((old_id, b)) = &mut self.bitmap
                        && b.GetPixelSize() == pixels
                        && target.backend.reuse(data.len())
                    {
                        b.CopyFromMemory(None, data.as_ptr().cast(), pitch)?;
                        *old_id = id;
                        if let Some(p) = &mut profile {
                            p.upload = "reuse";
                        }
                    } else {
                        self.bitmap = None;
                        let b = rt.CreateBitmap(
                            pixels,
                            Some(data.as_ptr().cast()),
                            pitch,
                            &D2D1_BITMAP_PROPERTIES {
                                pixelFormat: D2D1_PIXEL_FORMAT {
                                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                                },
                                dpiX: 96.,
                                dpiY: 96.,
                            },
                        )?;
                        self.bitmap = Some((id, b));
                        if let Some(p) = &mut profile {
                            p.upload = "create";
                        }
                    }
                }
                None => self.bitmap = None,
                _ => {}
            }
            if let Some(p) = &mut profile {
                p.upload_us = p.lap();
            }
            rt.BeginDraw();
            rt.Clear(Some(&ui::background(m.dark)));
            if let Some((_, p)) = photo {
                let (x, y, w, h) = m.canvas();
                rt.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                let (cx, cy) = view.center();
                let (a, s) = match view.turns() % 4 {
                    1 => (0., 1.),
                    2 => (-1., 0.),
                    3 => (0., -1.),
                    _ => (1., 0.),
                };
                let width = p.image.width as f32 * view.scale();
                let height = p.image.height as f32 * view.scale();
                let dx = x * ratio + cx - (a * width - s * height) * 0.5;
                let dy = y * ratio + cy - (s * width + a * height) * 0.5;
                let actual = view.scale() == 1.;
                let snap = |v: f32| if actual { v.round() / ratio } else { v / ratio };
                if m.checkerboard {
                    let left = snap(dx.min(dx + a * width - s * height)).max(x);
                    let top = snap(dy.min(dy + s * width + a * height)).max(y);
                    let right = snap(dx.max(dx + a * width - s * height)).min(x + w);
                    let bottom = snap(dy.max(dy + s * width + a * height)).min(y + h);
                    self.ui.checker(
                        rt,
                        D2D_RECT_F {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        m.dark,
                    );
                }
                rt.SetTransform(&Matrix3x2 {
                    M11: a,
                    M12: s,
                    M21: -s,
                    M22: a,
                    M31: snap(dx),
                    M32: snap(dy),
                });
                let dest = D2D_RECT_F {
                    left: 0.,
                    top: 0.,
                    right: width / ratio,
                    bottom: height / ratio,
                };
                // When supported, sample multiple texels when reducing big photos.
                // Keep exact-pixel inspection and the basic D2D fallback available.
                if tiled {
                    self.tiles.draw(target, &p.image, view.scale(), ratio);
                } else if let Some((_, b)) = &self.bitmap {
                    if view.scale() < 0.75
                        && let Some(context) = target.backend.context()
                    {
                        context.DrawBitmap(
                            b,
                            Some(&dest),
                            1.,
                            D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
                            None,
                            None,
                        );
                    } else {
                        rt.DrawBitmap(
                            b,
                            Some(&dest),
                            1.,
                            if actual {
                                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                            } else {
                                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                            },
                            None,
                        );
                    }
                }
                rt.SetTransform(&Matrix3x2 {
                    M11: 1.,
                    M22: 1.,
                    ..Default::default()
                });
                rt.PopAxisAlignedClip();
            }
            let drawn = self
                .ui
                .draw(rt, &target.brush, m, self.display.transform.as_ref());
            if let Some(p) = &mut profile {
                p.record_us = p.lap();
            }
            rt.EndDraw(None, None)?;
            if let Some(p) = &mut profile {
                p.end_draw_us = p.lap();
            }
            drawn?;
            if let Backend::Flip(chain) = &target.backend {
                #[cfg(test)]
                if let Some(bytes) = profile.as_mut().and_then(|p| p.capture.as_mut()) {
                    flip::read_back(&chain.context, bytes)?;
                }
                chain.present()?;
                if let Some(p) = profile {
                    p.backend = "flip";
                    p.present_us = p.lap();
                }
            }
            Ok(())
        }
    }
}
