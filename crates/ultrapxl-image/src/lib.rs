//! Worker-side image loading. No file or platform handles escape the decoder.

mod orientation;
mod webp;
mod wic;

use std::{
    fs::File,
    io::{BufRead, BufReader, Seek},
    path::Path,
};

/// A tightly packed, top-down, EXIF-oriented, premultiplied BGRA8 frame.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "bmp", "gif", "webp", "tif", "tiff", "ico",
];

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

impl Image {
    // A single texture must fit the renderer. Check this before allocating or
    // calling the decoder, including the stride and WIC's 32-bit byte count.
    fn blank(width: u32, height: u32) -> Result<Self, String> {
        Self::admitted(width, height, |_| true)
    }

    fn admitted(
        width: u32,
        height: u32,
        admit: impl FnOnce(usize) -> bool,
    ) -> Result<Self, String> {
        const MAX_SIDE: u32 = 16_384;
        const MAX_BYTES: u64 = 384 * 1024 * 1024;
        if !(1..=MAX_SIDE).contains(&width)
            || !(1..=MAX_SIDE).contains(&height)
            || u64::from(width) * u64::from(height) * 4 > MAX_BYTES
        {
            return Err(format!(
                "Unsupported image dimensions ({width} × {height})."
            ));
        }
        let len = width as usize * height as usize * 4;
        if !admit(len) {
            return Err("Image exceeds the requested decode budget.".into());
        }
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(len)
            .map_err(|_| "Insufficient memory to open this image.")?;
        pixels.resize(len, 0);
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}

/// Decode a single static image, first GIF/WebP frame, first TIFF page or
/// largest ICO entry. Dispatch by contents so renamed images still open.
pub fn decode(path: &Path) -> Result<Image, String> {
    decode_bounded(path, usize::MAX)
}

/// Cap the output frame before allocating pixels. This never resizes the photo.
pub fn decode_bounded(path: &Path, limit: usize) -> Result<Image, String> {
    Decoder::default().decode_bounded(path, limit)
}

/// One per photo worker. Retains the thread's WIC factory, never file handles,
/// codec instances, or pixel buffers. WebP alone needs no COM initialization.
#[derive(Default)]
pub struct Decoder {
    wic: Option<wic::Context>,
}

impl Decoder {
    /// Decode at full resolution within the requested output byte limit.
    pub fn decode_bounded(&mut self, path: &Path, limit: usize) -> Result<Image, String> {
        self.decode_if(path, |bytes| bytes <= limit)
    }

    /// Ask the caller to reserve the exact BGRA output size once, after
    /// validating dimensions but before allocating the full frame.
    pub fn decode_if(
        &mut self,
        path: &Path,
        admit: impl FnOnce(usize) -> bool,
    ) -> Result<Image, String> {
        let file = File::open(path).map_err(|e| format!("Could not open this file. {e}"))?;
        let mut reader = BufReader::new(file);
        let head = reader.fill_buf().map_err(|e| e.to_string())?;
        if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            let (image, tag) = webp::decode(reader, admit)?;
            return orientation::apply(image, tag);
        }
        let tag = orientation::read(&mut reader).unwrap_or(1);
        let mut file = reader.into_inner();
        file.rewind().map_err(|e| e.to_string())?;
        let context = match &self.wic {
            Some(context) => context,
            None => self.wic.insert(wic::Context::new()?),
        };
        context.decode(&file, tag, admit)
    }
}

#[test]
fn speculative_limit_does_not_change_full_decode() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grid.png");
    assert!(decode_bounded(&path, 23).is_err());
    assert_eq!(
        decode_bounded(&path, 24).unwrap().pixels,
        decode(&path).unwrap().pixels
    );
}

#[test]
fn rejects_impossible_sizes_before_allocation() {
    for (w, h) in [(0, 1), (1, 16_385), (12_000, 12_000), (u32::MAX, u32::MAX)] {
        assert!(Image::blank(w, h).is_err());
    }
}
