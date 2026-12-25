//! Worker-side image loading. No file or platform handles escape the decoder.

pub mod animation;
pub mod color;
pub mod edit;
mod engine;
mod precision;
pub use precision::Linear;
mod frame;
pub use frame::{Frame, Page};
mod ico;
mod jpeg;
mod orientation;
mod png;
mod raw;
pub use raw::{MAX_PREVIEW_BYTES, raw_preview};
mod still;
mod webp;
mod wic;

pub use engine::{Cancellation, Decoder};
use std::path::Path;
pub use still::{RAW_EXTENSIONS, camera_raw};

/// A tightly packed, top-down, EXIF-oriented, premultiplied BGRA8 frame.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Above the ordinary ceiling, decode only with room for codec scratch,
/// orientation, the previous photo and the visible GPU tiles.
pub const NORMAL_FRAME_BYTES: usize = 384 << 20;
// Keep complex codecs on the existing working-set budget. Only raster
// paths that can write rows directly to the output use the larger limit.
pub(crate) const MAX_BYTES: u64 = 512 << 20;
const MAX_RASTER_BYTES: u64 = 1 << 30;

fn ample_memory(bytes: u64, available: u64, commit: u64, load: u32) -> bool {
    load < 75 && available.min(commit) / 8 >= bytes
}

fn can_open_large(bytes: u64) -> bool {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the size and lifetime match the Win32 output structure.
    unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok()
        && ample_memory(bytes, m.ullAvailPhys, m.ullAvailPageFile, m.dwMemoryLoad)
}

#[test]
fn large_images_require_headroom_for_decode_and_display() {
    assert_eq!(Image::byte_len(32768, 8192), Ok(1 << 30));
    assert!(!ample_memory(1 << 30, (8 << 30) - 1, 8 << 30, 50));
    assert!(ample_memory(1 << 30, 8 << 30, 8 << 30, 50));
    let len = 10_916 * 9_985 * 4;
    assert!(ample_memory(len, 8 << 30, 8 << 30, 50));
    assert!(!ample_memory(len, 3 << 30, 8 << 30, 50));
    assert!(!ample_memory(len, 8 << 30, 2 << 30, 50));
    assert!(!ample_memory(len, 8 << 30, 8 << 30, 75));
}

pub const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "bmp", "gif", "webp", "tif", "tiff", "ico", "apng",
    "heic", "heif", "avif", "avis", "jxl", "qoi", "tga", "pbm", "pgm", "ppm", "pam", "pnm", "svg",
    "psd", "hdr", "exr", "ff", "farbfeld",
];

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .chain(RAW_EXTENSIONS)
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

pub(crate) fn premultiply_rgba(bytes: &mut [u8]) {
    for rgba in bytes.as_chunks_mut::<4>().0 {
        let premultiply = |v: u8| ((u16::from(v) * u16::from(rgba[3]) + 127) / 255) as u8;
        let color = [
            premultiply(rgba[2]),
            premultiply(rgba[1]),
            premultiply(rgba[0]),
            rgba[3],
        ];
        *rgba = color;
    }
}

impl Image {
    // Validate the output before allocating or
    // calling the decoder, including the stride and WIC's 32-bit byte count.
    fn blank(width: u32, height: u32) -> Result<Self, String> {
        let len = Self::byte_len(width, height)?;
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

    fn byte_len(width: u32, height: u32) -> Result<usize, String> {
        const MAX_SIDE: u32 = 32_768;
        if !(1..=MAX_SIDE).contains(&width)
            || !(1..=MAX_SIDE).contains(&height)
            || u64::from(width) * u64::from(height) * 4 > MAX_RASTER_BYTES
        {
            return Err(format!(
                "Unsupported image dimensions ({width} × {height})."
            ));
        }
        Ok(width as usize * height as usize * 4)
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
    for (w, h) in [(0, 1), (1, 32_769), (16_384, 16_385), (u32::MAX, u32::MAX)] {
        assert!(Image::blank(w, h).is_err());
    }
}
