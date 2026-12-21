//! Windows Imaging Component adapter. Its COM objects stay on the calling thread.

use super::{Image, engine::Request, orientation};
use std::{fs::File, marker::PhantomData, os::windows::io::AsRawHandle, ptr, rc::Rc};
use windows::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    Graphics::Imaging::*,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
        CoInitializeEx, CoUninitialize,
    },
};

// Field order matters. Release the factory before balancing CoInitializeEx.
pub(super) struct Context {
    factory: IWICImagingFactory,
    _com: ComGuard,
}

struct ComGuard(PhantomData<Rc<()>>);

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: The guard cannot cross threads. It balances one successful
        // CoInitializeEx after all the decoder's COM objects have dropped.
        unsafe { CoUninitialize() }
    }
}

fn size(source: &IWICBitmapFrameDecode) -> Result<(u32, u32), String> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: Both outputs point to writable, live u32s.
    unsafe { source.GetSize(&mut width, &mut height) }
        .map_err(|_| "Could not read image dimensions.")?;
    Ok((width, height))
}

fn frame(decoder: &IWICBitmapDecoder) -> windows::core::Result<IWICBitmapFrameDecode> {
    // SAFETY: Live decoder and frame interfaces on their creating thread.
    unsafe {
        let mut selected = decoder.GetFrame(0)?;
        if decoder.GetContainerFormat()? == GUID_ContainerFormatIco {
            let area = |frame: &IWICBitmapFrameDecode| {
                size(frame).map_or(0, |(w, h)| u64::from(w) * u64::from(h))
            };
            let mut largest = area(&selected);
            for i in 1..decoder.GetFrameCount()?.min(256) {
                if let Ok(candidate) = decoder.GetFrame(i) {
                    let pixels = area(&candidate);
                    if pixels > largest {
                        largest = pixels;
                        selected = candidate;
                    }
                }
            }
        }
        Ok(selected)
    }
}

impl Context {
    pub(super) fn new() -> Result<Self, String> {
        // SAFETY: Join the existing apartment if the caller already uses STA.
        // Keep our own initialization count for the lifetime of this factory.
        unsafe {
            let mut status = CoInitializeEx(None, COINIT_MULTITHREADED);
            if status == RPC_E_CHANGED_MODE {
                status = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            status.ok().map_err(|e| e.to_string())?;
            let guard = ComGuard(PhantomData);
            let factory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "Windows Imaging Component is unavailable.")?;
            Ok(Self {
                factory,
                _com: guard,
            })
        }
    }

    #[cfg(test)]
    pub(super) fn decode(
        &self,
        file: &File,
        tag: u16,
        request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    ) -> Result<Image, String> {
        self.decode_path(file, tag, request, std::path::Path::new(""))
    }

    pub(super) fn decode_path(
        &self,
        file: &File,
        tag: u16,
        request: &mut Request<'_, impl FnOnce(usize) -> bool>,
        path: &std::path::Path,
    ) -> Result<Image, String> {
        let raw = super::camera_raw(path);
        const RAW_HINT: &str = "Windows could not decode this camera RAW file. Check Raw Image Extension and camera support.";
        // SAFETY: The underlying read handle outlives the decoder and all frames.
        // No concurrent reads occur on this handle. Null arguments select the
        // default vendor and the whole source rectangle. CopyPixels writes to a
        // validated contiguous BGRA slice and cannot retain it.
        unsafe {
            let decoder = self
                .factory
                .CreateDecoderFromFileHandle(
                    file.as_raw_handle() as usize,
                    ptr::null(),
                    WICDecodeMetadataCacheOnDemand,
                )
                .map_err(|_| {
                    if raw {
                        RAW_HINT
                    } else {
                        "This image is unsupported or damaged."
                    }
                })?;
            // Some RAW files also look like TIFFs. Reject generic decoders that
            // could expose a thumbnail or Bayer data as a full-color photo.
            if raw {
                let kind = decoder.GetContainerFormat().map_err(|_| RAW_HINT)?;
                if kind != GUID_ContainerFormatRaw && kind != GUID_ContainerFormatAdng {
                    return Err(RAW_HINT.into());
                }
            }
            let frame = frame(&decoder).map_err(|_| "Could not read the image frame.")?;
            let (width, height) = size(&frame)?;
            // Authorize the larger budget only for known raster containers,
            // never from a filename suffix or an arbitrary installed codec.
            let large = Image::byte_len(width, height)? as u64 > super::MAX_BYTES;
            let mut image = if (large || width.max(height) > 16_384)
                && decoder.GetContainerFormat().is_ok_and(|kind| {
                    [
                        GUID_ContainerFormatPng,
                        GUID_ContainerFormatJpeg,
                        GUID_ContainerFormatTiff,
                        GUID_ContainerFormatBmp,
                    ]
                    .contains(&kind)
                }) {
                request.allocate_raster(width, height)?
            } else {
                request.allocate(width, height)?
            };
            let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)
                .map_err(|_| "Unsupported pixel format.")?;
            if matches!(tag, 5..=8) {
                std::mem::swap(&mut image.width, &mut image.height);
                orientation::read_transposed(&mut image, tag, |y, rows, pixels| {
                    request.check()?;
                    let rect = WICRect {
                        X: 0,
                        Y: y as i32,
                        Width: width as i32,
                        Height: rows as i32,
                    };
                    source
                        .CopyPixels(&rect, width * 4, pixels)
                        .map_err(|_| "The image data could not be decoded.".to_owned())
                })?;
                return Ok(image);
            }
            if large {
                // Sequential bands let superseded selections stop without
                // reading the rest of a very large file.
                let pitch = width as usize * 4;
                let rows = (4 << 20) / pitch;
                for (i, band) in image.pixels.chunks_mut(rows * pitch).enumerate() {
                    request.check()?;
                    let rect = WICRect {
                        X: 0,
                        Y: (i * rows) as i32,
                        Width: width as i32,
                        Height: (band.len() / pitch) as i32,
                    };
                    source
                        .CopyPixels(&rect, width * 4, band)
                        .map_err(|_| "The image data could not be decoded.")?;
                }
            } else {
                source
                    .CopyPixels(ptr::null(), width * 4, &mut image.pixels)
                    .map_err(|_| "The image data could not be decoded.")?;
            }
            request.check()?;
            orientation::apply(image, tag)
        }
    }
}
