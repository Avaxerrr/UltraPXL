//! Windows Imaging Component adapter. Its COM objects stay on the calling thread.

use super::{Frame, Image, Page, engine::Request, orientation};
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

fn frame(
    decoder: &IWICBitmapDecoder,
    index: Option<u32>,
) -> Result<(IWICBitmapFrameDecode, Option<Page>), String> {
    // SAFETY: Live decoder and frame interfaces on their creating thread.
    unsafe {
        let kind = decoder
            .GetContainerFormat()
            .map_err(|_| "Unknown image container.")?;
        let icon = kind == GUID_ContainerFormatIco;
        let tiff = kind == GUID_ContainerFormatTiff;
        let count = if icon || tiff {
            decoder
                .GetFrameCount()
                .map_err(|_| "Could not read the page count.")?
        } else {
            1
        };
        let mut selected = index.unwrap_or(0);
        if selected >= count || (index.is_some() && !(icon || tiff)) {
            return Err("This page is unavailable. Reload the file.".into());
        }
        if icon && index.is_none() {
            let mut largest = 0;
            for i in 0..count.min(256) {
                if let Ok(candidate) = decoder.GetFrame(i)
                    && let Ok((w, h)) = size(&candidate)
                {
                    let pixels = u64::from(w) * u64::from(h);
                    if pixels > largest {
                        largest = pixels;
                        selected = i;
                    }
                }
            }
        }
        let decoded = decoder
            .GetFrame(selected)
            .map_err(|_| "Could not read the image frame.")?;
        Ok((
            decoded,
            (count > 1).then_some(Page {
                icon,
                index: selected,
                count,
            }),
        ))
    }
}

// Later TIFF pages own separate orientation tags. Never reuse the first
// directory's orientation for an untagged subsequent page.
fn page_orientation(frame: &IWICBitmapFrameDecode) -> Option<u16> {
    use windows::Win32::System::Com::StructuredStorage::{
        PROPVARIANT, PropVariantClear, PropVariantToUInt16,
    };
    // SAFETY: query a live frame on its COM thread. Clear the variant once,
    // including when a malformed tag can't be converted to a short.
    unsafe {
        let reader = frame.GetMetadataQueryReader().ok()?;
        let mut value = PROPVARIANT::default();
        let tag = reader
            .GetMetadataByName(windows::core::w!("/ifd/{ushort=274}"), &mut value)
            .and_then(|()| PropVariantToUInt16(&value))
            .ok();
        let _ = PropVariantClear(&mut value);
        tag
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

    /// Ask the JPEG codec for native reduction. A generic scaler could
    /// materialize the entire source before scaling it down.
    pub(super) fn reduced_jpeg(&self, file: &File) -> Option<Frame> {
        use windows::core::Interface;
        // SAFETY: the handle lives through CopyPixels on this COM thread.
        // The negotiated dimensions and pixel layout bound the output slice.
        unsafe {
            let decoder = self
                .factory
                .CreateDecoderFromFileHandle(
                    file.as_raw_handle() as usize,
                    ptr::null(),
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            if decoder.GetContainerFormat().ok()? != GUID_ContainerFormatJpeg {
                return None;
            }
            let source = decoder.GetFrame(0).ok()?;
            let (w, h) = size(&source).ok()?;
            Image::byte_len(w, h).ok()?;
            let transform = source.cast::<IWICBitmapSourceTransform>().ok()?;
            // Keep enough samples for the strip even on smaller photos.
            let divisor = [8, 4, 2].into_iter().find(|d| w.max(h) / d >= 128)?;
            let (mut width, mut height) = (w.div_ceil(divisor), h.div_ceil(divisor));
            transform.GetClosestSize(&mut width, &mut height).ok()?;
            if Image::byte_len(width, height).ok()? > 4 << 20 || (width, height) == (w, h) {
                return None;
            }
            let mut format = GUID_WICPixelFormat24bppBGR;
            transform.GetClosestPixelFormat(&mut format).ok()?;
            let channels = if format == GUID_WICPixelFormat24bppBGR {
                3
            } else if format == GUID_WICPixelFormat8bppGray {
                1
            } else {
                return None;
            };
            let stride = width * channels;
            let len = (stride * height) as usize;
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(len).ok()?;
            pixels.resize(len, 0);
            transform
                .CopyPixels(
                    ptr::null(),
                    width,
                    height,
                    &format,
                    WICBitmapTransformRotate0,
                    stride,
                    &mut pixels,
                )
                .ok()?;
            if channels == 3 {
                Frame::from_bgr(width, height, pixels).ok()
            } else {
                Frame::from_gray(width, height, pixels).ok()
            }
        }
    }

    #[cfg(test)]
    pub(super) fn decode(
        &self,
        file: &File,
        tag: u16,
        request: &mut Request<'_, impl FnOnce(usize) -> bool>,
    ) -> Result<Image, String> {
        self.decode_path(file, tag, request, std::path::Path::new(""), false, None)?
            .into_image()
    }

    pub(super) fn decode_path(
        &self,
        file: &File,
        tag: u16,
        request: &mut Request<'_, impl FnOnce(usize) -> bool>,
        path: &std::path::Path,
        compact: bool,
        index: Option<u32>,
    ) -> Result<Frame, String> {
        let raw = super::camera_raw(path);
        const RAW_HINT: &str = "Windows could not decode this camera RAW file. Check Raw Image Extension and camera support.";
        // SAFETY: The underlying read handle outlives the decoder and all frames.
        // No concurrent reads occur on this handle. Null arguments select the
        // default vendor and the whole source rectangle. CopyPixels writes to a
        // validated contiguous pixel slice and cannot retain it.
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
            let (frame, page) = frame(&decoder, index)?;
            let tag = if page.is_some_and(|p| !p.icon && p.index != 0) {
                page_orientation(&frame).unwrap_or(1)
            } else {
                tag
            };
            let compact = compact && tag == 1;
            let attach = |mut decoded: Frame| {
                decoded.page = page;
                decoded
            };
            let (width, height) = size(&frame)?;
            // Authorize the larger budget only for known raster containers,
            // never from a filename suffix or an arbitrary installed codec.
            let bytes = Image::byte_len(width, height)?;
            let large = bytes as u64 > super::MAX_BYTES;
            let pack = compact && bytes > super::NORMAL_FRAME_BYTES;
            let raster = (pack || large || width.max(height) > 16_384)
                && decoder.GetContainerFormat().is_ok_and(|kind| {
                    [
                        GUID_ContainerFormatPng,
                        GUID_ContainerFormatJpeg,
                        GUID_ContainerFormatTiff,
                        GUID_ContainerFormatBmp,
                    ]
                    .contains(&kind)
                });
            // Native gray/BGR bands have exactly the same sample values as
            // WIC's opaque BGRA conversion. Never discard an alpha channel.
            if raster
                && pack
                && let Ok(format) = frame.GetPixelFormat()
                && (format == GUID_WICPixelFormat8bppGray || format == GUID_WICPixelFormat24bppBGR)
            {
                request.reserve_raster(width, height)?;
                let gray = format == GUID_WICPixelFormat8bppGray;
                let stride = width as usize * if gray { 1 } else { 3 };
                let len = stride * height as usize;
                let mut data = Vec::new();
                data.try_reserve_exact(len)
                    .map_err(|_| "Insufficient memory to open this image.")?;
                data.resize(len, 0);
                read_bands(&frame, width, stride, &mut data, request)?;
                return if gray {
                    Frame::from_gray(width, height, data)
                } else {
                    Frame::from_bgr(width, height, data)
                }
                .map(attach);
            }
            let mut image = if raster {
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
                return Ok(attach(image.into()));
            }
            if large {
                read_bands(
                    &source,
                    width,
                    width as usize * 4,
                    &mut image.pixels,
                    request,
                )?;
            } else {
                source
                    .CopyPixels(ptr::null(), width * 4, &mut image.pixels)
                    .map_err(|_| "The image data could not be decoded.")?;
            }
            request.check()?;
            orientation::apply(image, tag).map(Frame::from).map(attach)
        }
    }
}

// Sequential bands let superseded selections stop without random seeks or
// retaining a platform decoder and open file handle during inspection.
fn read_bands(
    source: &IWICBitmapSource,
    width: u32,
    pitch: usize,
    pixels: &mut [u8],
    request: &Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<(), String> {
    let rows = (4 << 20) / pitch;
    for (i, band) in pixels.chunks_mut(rows * pitch).enumerate() {
        request.check()?;
        let rect = WICRect {
            X: 0,
            Y: (i * rows) as i32,
            Width: width as i32,
            Height: (band.len() / pitch) as i32,
        };
        // SAFETY: whole rows in the source's pixel format, bounded by the
        // verified dimensions. CopyPixels completes before this slice drops.
        unsafe { source.CopyPixels(&rect, pitch as u32, band) }
            .map_err(|_| "The image data could not be decoded.")?;
    }
    request.check()
}
