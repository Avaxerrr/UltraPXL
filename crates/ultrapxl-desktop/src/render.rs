//! Direct2D resources never leave the window thread.
use crate::{runtime::Photo, ui};
use std::sync::Arc;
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

pub struct Renderer {
    factory: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    bitmap: Option<(u64, ID2D1Bitmap)>,
    ui: ui::Ui,
}
impl Renderer {
    pub fn new() -> Result<Self> {
        // SAFETY: all factory objects are created and used on this thread.
        let factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        Ok(Self {
            factory,
            target: None,
            bitmap: None,
            ui: ui::Ui::new()?,
        })
    }
    pub fn reset(&mut self) {
        self.bitmap = None;
        self.target = None;
    }
    pub fn paint(
        &mut self,
        hwnd: HWND,
        dpi: f32,
        m: &ui::Model<'_>,
        view: &Viewport,
        photo: Option<(u64, &Arc<Photo>)>,
    ) -> Result<()> {
        let ratio = dpi / 96.;
        let size = D2D_SIZE_U {
            width: (m.w * ratio).round().max(1.) as u32,
            height: (m.h * ratio).round().max(1.) as u32,
        };
        // SAFETY: hwnd is live for the duration of WM_PAINT. D2D copies
        // source pixels before CreateBitmap returns. Clip and draw calls pair.
        unsafe {
            if self.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    dpiX: dpi,
                    dpiY: dpi,
                    ..Default::default()
                };
                self.target = Some(self.factory.CreateHwndRenderTarget(
                    &props,
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd,
                        pixelSize: size,
                        ..Default::default()
                    },
                )?);
            }
            let rt = self.target.as_ref().unwrap();
            rt.SetDpi(dpi, dpi);
            if rt.GetPixelSize() != size {
                rt.Resize(&size)?;
            }
            match photo {
                Some((id, p)) if self.bitmap.as_ref().map(|b| b.0) != Some(id) => {
                    self.bitmap = None;
                    let img = &p.image;
                    let pitch = img.width * 4;
                    assert_eq!(img.pixels.len(), pitch as usize * img.height as usize);
                    let b = rt.CreateBitmap(
                        D2D_SIZE_U {
                            width: img.width,
                            height: img.height,
                        },
                        Some(img.pixels.as_ptr().cast()),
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
                }
                None => self.bitmap = None,
                _ => {}
            }
            rt.BeginDraw();
            rt.Clear(Some(&ui::background(m.dark)));
            if let (Some((_, b)), Some((_, p))) = (&self.bitmap, photo) {
                let (x, y, w, h) = ui::canvas(m.w, m.h, m.fullscreen);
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
                if view.scale() < 0.75
                    && let Ok(context) = rt.cast::<ID2D1DeviceContext>()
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
                rt.SetTransform(&Matrix3x2 {
                    M11: 1.,
                    M22: 1.,
                    ..Default::default()
                });
                rt.PopAxisAlignedClip();
            }
            let drawn = self.ui.draw(rt, m);
            rt.EndDraw(None, None)?;
            drawn
        }
    }
}
