//! One worker-local engine. Native and Rust codecs share a single output
//! reservation, including when the native decoder takes over after a failure.
use super::{Frame, Image, jpeg, orientation, png, webp, wic};
use std::{
    fs::File,
    io::{BufRead, BufReader, Seek},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn current(&self) -> bool {
        !self.0.load(Ordering::Relaxed)
    }
}

pub(super) struct Request<'a, A> {
    pub cancel: &'a Cancellation,
    admit: Option<A>,
    reserved: Option<(u32, u32)>,
}

impl<A: FnOnce(usize) -> bool> Request<'_, A> {
    pub fn check(&self) -> Result<(), String> {
        if self.cancel.current() {
            Ok(())
        } else {
            Err("Decode superseded.".into())
        }
    }

    pub fn reserve(&mut self, w: u32, h: u32) -> Result<(), String> {
        if w.max(h) > 16_384 {
            return Err(format!("Unsupported image dimensions ({w} × {h})."));
        }
        self.reserve_with_limit(w, h, super::MAX_BYTES)
    }

    fn reserve_with_limit(&mut self, w: u32, h: u32, limit: u64) -> Result<(), String> {
        self.check()?;
        let len = Image::byte_len(w, h)?;
        if len as u64 > limit {
            return Err(format!(
                "This decoder supports up to {} MiB per frame.",
                limit >> 20
            ));
        }
        if let Some(admit) = self.admit.take() {
            if !admit(len) {
                return Err("Image exceeds the requested decode budget.".into());
            }
            if len > super::NORMAL_FRAME_BYTES && !super::can_open_large(len as u64) {
                return Err("Insufficient memory headroom for full-resolution viewing. Free memory and retry.".into());
            }
            self.reserved = Some((w, h));
        }
        if self.reserved != Some((w, h)) {
            return Err("The image dimensions changed during decoding.".into());
        }
        self.check()
    }

    // Only for verified scanline decoders. The same admission callback and
    // physical/commit headroom checks apply even during fallback.
    pub fn reserve_raster(&mut self, w: u32, h: u32) -> Result<(), String> {
        self.reserve_with_limit(w, h, super::MAX_RASTER_BYTES)
    }

    pub fn allocate_raster(&mut self, w: u32, h: u32) -> Result<Image, String> {
        self.reserve_raster(w, h)?;
        Image::blank(w, h)
    }

    pub fn allocate(&mut self, w: u32, h: u32) -> Result<Image, String> {
        self.reserve(w, h)?;
        Image::blank(w, h)
    }
}

#[derive(Default)]
pub struct Decoder {
    prediction: bool,
    raw_gpu: bool,
    heif_limit: usize,
    wic: Option<wic::Context>,
    backend: &'static str,
    animation_candidate: bool,
}

impl Decoder {
    /// Prediction workers must leave space for another foreground RAW.
    pub fn for_prediction() -> Self {
        Self {
            prediction: true,
            ..Self::default()
        }
    }

    /// Limit parallel tile decoding of HEIC, HEIF and AVIF stills.
    /// Unconfigured decoders keep the original two-thread limit.
    pub fn set_heif_thread_limit(&mut self, limit: usize) {
        self.heif_limit = limit;
    }

    /// Allow the optional parallel LibRaw extension to run Bayer AHD on D3D11.
    pub fn set_raw_gpu(&mut self, enabled: bool) {
        self.raw_gpu = enabled;
    }

    /// Decode an in-memory PNG from the video capture pipe using the same
    /// row conversion and allocation checks as a local still image.
    pub fn video_frame(data: &[u8], limit: usize, cancel: &Cancellation) -> Option<Frame> {
        let mut request = Request {
            cancel,
            admit: Some(|bytes| bytes <= limit),
            reserved: None,
        };
        png::decode_stream(std::io::Cursor::new(data), &mut request, 1, false)
            .ok()
            .flatten()
    }

    /// Codec that produced the most recent result, empty on failure.
    pub fn last_backend(&self) -> &'static str {
        self.backend
    }

    pub fn animation_candidate(&self) -> bool {
        self.animation_candidate
    }

    pub fn decode_bounded(&mut self, path: &Path, limit: usize) -> Result<Image, String> {
        self.decode_if(path, |bytes| bytes <= limit)
    }

    pub fn decode_if(
        &mut self,
        path: &Path,
        admit: impl FnOnce(usize) -> bool,
    ) -> Result<Image, String> {
        self.decode_while(path, admit, &Cancellation::default())
    }

    /// Poll for cancellation at codec boundaries and inside supported codecs.
    /// No stale or partially filled output is returned to the viewer.
    pub fn decode_while(
        &mut self,
        path: &Path,
        admit: impl FnOnce(usize) -> bool,
        cancel: &Cancellation,
    ) -> Result<Image, String> {
        self.run(path, admit, cancel, false, None)?.into_image()
    }

    /// Only for the visible strip. Keep reduced pixels out of the selection
    /// and prediction caches, even if the file fits their regular budgets.
    pub fn decode_for_thumbnail(
        &mut self,
        path: &Path,
        encoded_len: u64,
        fallback_limit: usize,
        cancel: &Cancellation,
    ) -> Option<Frame> {
        if !cancel.current() {
            return None;
        }
        if encoded_len <= 64 << 20
            && path.extension().is_some_and(|ext| {
                ["jpg", "jpeg", "jpe", "jfif"]
                    .iter()
                    .any(|s| ext.eq_ignore_ascii_case(s))
            })
            && let Some(frame) = self.reduced_jpeg(path, cancel)
        {
            return Some(frame);
        }
        if encoded_len > fallback_limit as u64 {
            return None;
        }
        self.decode_while(path, |size| size <= fallback_limit, cancel)
            .ok()
            .map(Frame::from)
    }

    fn reduced_jpeg(&mut self, path: &Path, cancel: &Cancellation) -> Option<Frame> {
        let mut reader = BufReader::with_capacity(64 * 1024, File::open(path).ok()?);
        if !reader.fill_buf().ok()?.starts_with(b"\xff\xd8") {
            return None;
        }
        let color = super::color::embedded(&mut reader);
        let tag = orientation::read(&mut reader).unwrap_or(1);
        let mut file = reader.into_inner();
        file.rewind().ok()?;
        if !cancel.current() {
            return None;
        }
        let context = self.context().ok()?;
        let frame = context.reduced_jpeg(&file)?;
        if !cancel.current() {
            return None;
        }
        if tag == 1 && color.is_none() {
            return Some(frame);
        }
        let mut image = Image::blank(frame.width, frame.height).ok()?;
        frame.copy_region(0, 0, frame.width, &mut image.pixels);
        drop(frame);
        let mut image = orientation::apply(image, tag).ok()?;
        if let Some(transform) = color {
            transform.apply(&mut image.pixels, cancel).ok()?;
        }
        Some(image.into())
    }

    fn context(&mut self) -> Result<&wic::Context, String> {
        Ok(match &mut self.wic {
            Some(context) => context,
            slot @ None => slot.insert(wic::Context::new()?),
        })
    }

    /// Keep large opaque stills in their native layout where possible.
    /// Admission always uses the expanded BGRA size, including for predictions.
    pub fn decode_for_display(
        &mut self,
        path: &Path,
        admit: impl FnOnce(usize) -> bool,
        cancel: &Cancellation,
    ) -> Result<Frame, String> {
        self.run(path, admit, cancel, true, None)
    }

    /// Select a TIFF page or ICO entry by its zero-based decoder index.
    pub fn decode_page(
        &mut self,
        path: &Path,
        page: u32,
        admit: impl FnOnce(usize) -> bool,
        cancel: &Cancellation,
    ) -> Result<Frame, String> {
        self.run(path, admit, cancel, true, Some(page))
    }

    fn run(
        &mut self,
        path: &Path,
        admit: impl FnOnce(usize) -> bool,
        cancel: &Cancellation,
        for_display: bool,
        page: Option<u32>,
    ) -> Result<Frame, String> {
        self.backend = "";
        let mut request = Request {
            cancel,
            admit: Some(admit),
            reserved: None,
        };
        request.check()?;
        let file = File::open(path).map_err(|e| format!("Could not open this file. {e}"))?;
        let mut reader = BufReader::with_capacity(64 * 1024, file);
        let head = reader.fill_buf().map_err(|e| e.to_string())?;
        self.animation_candidate = super::animation::candidate(head);
        if page.is_some()
            && !matches!(
                head,
                [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] | [0, 0, 1, 0, ..]
            )
        {
            return Err("This file has no selectable pages.".into());
        }
        let is_jpeg = head.starts_with(b"\xff\xd8");
        let is_png = head.starts_with(b"\x89PNG");
        let png16 = is_png && head.get(24) == Some(&16);
        let is_ico = head.starts_with(b"\0\0\x01\0");
        let is_webp = head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP");
        let format = super::still::identify(head, path);
        let color = if is_jpeg || is_png || is_webp {
            super::color::embedded(&mut reader)
        } else {
            None
        };
        request.check()?;
        let (mut frame, backend) = if !is_jpeg
            && !is_png
            && !is_webp
            && super::camera_raw(path)
            && let Some((image, backend)) =
                super::raw::try_decode(path, &mut request, self.prediction, self.raw_gpu)?
        {
            (Frame::from(image), backend)
        } else if let Some(format) = format {
            let (image, name) =
                super::still::decode(reader, format, &mut request, self.heif_limit)?;
            (Frame::from(image), name)
        } else if is_webp {
            let (image, tag) = webp::decode(reader, &mut request)?;
            (Frame::from(orientation::apply(image, tag)?), "webp")
        } else {
            let tag = orientation::read(&mut reader).unwrap_or(1);
            request.check()?;
            // Preserve 16-bit PNG samples through alpha conversion even when
            // EXIF requests a transpose. Other transposes go through WIC.
            let compact = for_display && tag == 1 && color.is_none() && !self.animation_candidate;
            let transpose = matches!(tag, 5..=8);
            let candidate = if is_jpeg && !transpose {
                reader.rewind().map_err(|e| e.to_string())?;
                jpeg::decode(&mut reader, &mut request)?
                    .map(|image| orientation::apply(image, tag))
                    .transpose()?
                    .map(|img| (Frame::from(img), "jpeg"))
            } else if is_png && (png16 || !transpose) {
                reader.rewind().map_err(|e| e.to_string())?;
                png::decode(&mut reader, &mut request, tag, compact)?
                    .map(|img| (img, if png16 { "png16" } else { "png" }))
            } else {
                None
            };
            if let Some(frame) = candidate {
                frame
            } else {
                request.check()?;
                let mut file = reader.into_inner();
                file.rewind().map_err(|e| e.to_string())?;
                let context = self.context()?;
                match context.decode_path(&file, tag, &mut request, path, compact, page) {
                    Ok(decoded) => (decoded, "wic"),
                    // Some encoders put RGB-only PNGs into an icon. WIC
                    // rejects the whole container before offering a frame.
                    Err(_) if is_ico && request.admit.is_some() => {
                        (super::ico::png_entry(file, page, &mut request)?, "ico-png")
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        request.check()?;
        if let Some(transform) = color {
            let mut image = frame.into_image()?;
            transform.apply(&mut image.pixels, cancel)?;
            frame = image.into();
        }
        request.check()?;
        self.backend = backend;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests;
