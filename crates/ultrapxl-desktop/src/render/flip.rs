//! Opaque, fully redrawn window. Keep the photo and brush independent
//! of the two display buffers so resizing does not repeat the upload.
use super::{Backend, Target};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};

pub(super) struct Chain {
    pub(super) context: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    pub(super) linear: bool,
}

/// Tests only. Read the completed output before Present discards its contents.
#[cfg(test)]
pub(super) fn read_back(context: &ID2D1DeviceContext, bytes: &mut Vec<u8>) -> Result<()> {
    // SAFETY: copy into a matching CPU-readable bitmap after EndDraw. Map
    // remains live while reading each row, excluding any pitch padding.
    unsafe {
        let output: ID2D1Bitmap1 = context.GetTarget()?.cast()?;
        let size = output.GetPixelSize();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: output.GetPixelFormat(),
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let staging = context.CreateBitmap(size, None, 0, &props)?;
        staging.CopyFromBitmap(None, &output, None)?;
        let stride = if props.pixelFormat.format == DXGI_FORMAT_R16G16B16A16_FLOAT {
            8
        } else {
            4
        };
        let mapped = staging.Map(D2D1_MAP_OPTIONS_READ)?;
        for y in 0..size.height as usize {
            let row = mapped.bits.add(y * mapped.pitch as usize);
            bytes.extend_from_slice(std::slice::from_raw_parts(
                row,
                size.width as usize * stride,
            ));
        }
        staging.Unmap()
    }
}

impl Chain {
    pub(super) fn create(
        hwnd: HWND,
        size: D2D_SIZE_U,
        dpi: f32,
        color: D2D1_COLOR_F,
    ) -> Result<Target> {
        // SAFETY: one UI thread owns the live HWND, device and all resources.
        // The swap chain and the D2D context share the same DXGI device.
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.unwrap();
            let dxgi: IDXGIDevice1 = device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let context = D2D1CreateDevice(&dxgi, None)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.width,
                Height: size.height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let chain = Self {
                context,
                swap,
                linear: false,
            };
            chain.attach(dpi)?;
            Ok(Target {
                brush: chain.context.CreateSolidColorBrush(&color, None)?,
                rt: chain.context.cast()?,
                backend: Backend::Flip(chain),
            })
        }
    }

    fn attach(&self, dpi: f32) -> Result<()> {
        // SAFETY: buffer zero is an opaque BGRA render target. Only the
        // context retains this view after the call.
        unsafe {
            let surface: IDXGISurface = self.swap.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: if self.linear {
                        DXGI_FORMAT_R16G16B16A16_FLOAT
                    } else {
                        DXGI_FORMAT_B8G8R8A8_UNORM
                    },
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let output = self
                .context
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.context.SetTarget(&output);
            Ok(())
        }
    }

    fn output_color_space(&self) -> Option<DXGI_COLOR_SPACE_TYPE> {
        // SAFETY: the output is tied to this window's live swap chain.
        unsafe {
            self.swap
                .GetContainingOutput()
                .and_then(|o| o.cast::<IDXGIOutput6>())
                .and_then(|o| o.GetDesc1())
                .ok()
                .map(|desc| desc.ColorSpace)
        }
    }

    pub(super) fn sdr_output(&self) -> bool {
        self.output_color_space() == Some(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)
    }

    pub(super) fn hdr_output(&self) -> bool {
        self.output_color_space() == Some(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
    }

    pub(super) fn resize(&mut self, size: D2D_SIZE_U, dpi: f32, linear: bool) -> Result<()> {
        // SAFETY: between draw passes, release the last buffer view before resizing.
        unsafe {
            self.context.SetTarget(None);
            self.swap.ResizeBuffers(
                0,
                size.width,
                size.height,
                if linear {
                    DXGI_FORMAT_R16G16B16A16_FLOAT
                } else {
                    DXGI_FORMAT_B8G8R8A8_UNORM
                },
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            if self.linear != linear {
                let swap: IDXGISwapChain3 = self.swap.cast()?;
                swap.SetColorSpace1(if linear {
                    DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
                } else {
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
                })?;
                self.linear = linear;
            }
        }
        self.attach(dpi)
    }

    pub(super) fn present(&self) -> Result<()> {
        // SAFETY: EndDraw completed. Keep display synchronization enabled.
        unsafe { self.swap.Present(1, DXGI_PRESENT(0)).ok() }
    }
}
