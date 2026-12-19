//! Windows Imaging Component adapter. Its COM objects stay on the calling thread.

use super::Image;
use std::{fs::File, os::windows::io::AsRawHandle, ptr};
use windows::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    Graphics::Imaging::*,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
};

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: This guard is local to decode and balances one successful
        // CoInitializeEx after all the thread-local COM objects have dropped.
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

pub(super) fn decode(file: &File, limit: usize) -> Result<Image, String> {
    // SAFETY: COM is initialized and torn down on this thread. If the caller
    // already uses a different apartment, keep it and do not uninitialize it.
    let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _guard = if status == RPC_E_CHANGED_MODE {
        None
    } else {
        status.ok().map_err(|e| e.to_string())?;
        Some(ComGuard)
    };

    // SAFETY: The underlying read handle outlives the decoder and all frames.
    // No concurrent reads occur on this handle. Null arguments select the
    // default vendor and the whole source rectangle. CopyPixels writes to a
    // validated contiguous width * height * 4 byte slice and cannot retain it.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "Windows Imaging Component is unavailable.")?;
        let decoder = factory
            .CreateDecoderFromFileHandle(
                file.as_raw_handle() as usize,
                ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|_| "This image is unsupported or damaged.")?;
        let frame = frame(&decoder).map_err(|_| "Could not read the image frame.")?;
        let (width, height) = size(&frame)?;
        let mut image = Image::bounded(width, height, limit)?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)
            .map_err(|_| "Unsupported pixel format.")?;
        source
            .CopyPixels(ptr::null(), width * 4, &mut image.pixels)
            .map_err(|_| "The image data could not be decoded.")?;
        Ok(image)
    }
}
