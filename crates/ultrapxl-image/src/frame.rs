//! Full-resolution pixels retained by the viewer. Opaque frames can stay
//! packed until a tile, thumbnail or export needs their BGRA representation.

use crate::Image;

impl Image {
    /// Read one uncompressed 32-bit BMP from the video preview pipe.
    /// The encoder writes bottom-up rows with a 40-byte BITMAPINFOHEADER.
    pub fn read_video_preview(
        max_side: u32,
        mut read_exact: impl FnMut(&mut [u8]) -> Option<()>,
    ) -> Option<Self> {
        let mut header = [0; 54];
        read_exact(&mut header)?;
        let field = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let (width, height) = (field(18), field(22));
        if &header[..2] != b"BM"
            || field(10) != 54
            || field(14) != 40
            || header[26..30] != [1, 0, 32, 0]
            || field(30) != 0
            || width.max(height) > max_side
            || field(2) as usize != header.len() + Self::byte_len(width, height).ok()?
        {
            return None;
        }
        let mut image = Self::blank(width, height).ok()?;
        read_exact(&mut image.pixels)?;
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        crate::orientation::apply(image, 4).ok()
    }
}

#[derive(Debug, Clone, Copy)]
enum Layout {
    Bgra,
    Gray,
    Bgr,
    Rgb,
}

impl Layout {
    fn channels(self) -> usize {
        match self {
            Self::Bgra => 4,
            Self::Gray => 1,
            Self::Bgr | Self::Rgb => 3,
        }
    }
}

/// Zero-based position within a page-addressable container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub index: u32,
    pub count: u32,
    pub icon: bool,
}

/// Top-down, oriented pixels. Only the premultiplied BGRA layout carries alpha.
#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    layout: Layout,
    pub(crate) page: Option<Page>,
    pixels: Vec<u8>,
}

impl From<Image> for Frame {
    fn from(image: Image) -> Self {
        Self {
            width: image.width,
            height: image.height,
            layout: Layout::Bgra,
            page: None,
            pixels: image.pixels,
        }
    }
}

impl Frame {
    fn packed(width: u32, height: u32, pixels: Vec<u8>, layout: Layout) -> Result<Self, String> {
        if pixels.len() != Image::byte_len(width, height)? / 4 * layout.channels() {
            return Err("Invalid packed frame length.".into());
        }
        Ok(Self {
            width,
            height,
            layout,
            page: None,
            pixels,
        })
    }

    pub fn page(&self) -> Option<Page> {
        self.page
    }

    pub fn from_gray(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        Self::packed(width, height, pixels, Layout::Gray)
    }

    pub fn from_bgr(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        Self::packed(width, height, pixels, Layout::Bgr)
    }

    pub fn from_rgb(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        Self::packed(width, height, pixels, Layout::Rgb)
    }

    /// Bytes required by a full BGRA export, independent of storage layout.
    pub fn bgra_len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    pub fn storage_len(&self) -> usize {
        self.pixels.len()
    }

    pub fn as_bgra(&self) -> Option<&[u8]> {
        matches!(self.layout, Layout::Bgra).then_some(&self.pixels)
    }

    pub(crate) fn into_image(self) -> Result<Image, String> {
        if !matches!(self.layout, Layout::Bgra) {
            return Err("Expected a contiguous BGRA frame.".into());
        }
        Ok(Image {
            width: self.width,
            height: self.height,
            pixels: self.pixels,
        })
    }

    /// Sample one in-bounds pixel, e.g. when producing a sparse thumbnail.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(x < self.width && y < self.height);
        let index = (y * self.width + x) as usize;
        match self.layout {
            Layout::Bgra => self.pixels.as_chunks::<4>().0[index],
            Layout::Gray => {
                let v = self.pixels[index];
                [v, v, v, 255]
            }
            Layout::Bgr => {
                let [b, g, r] = self.pixels.as_chunks::<3>().0[index];
                [b, g, r, 255]
            }
            Layout::Rgb => {
                let [r, g, b] = self.pixels.as_chunks::<3>().0[index];
                [b, g, r, 255]
            }
        }
    }

    /// Reconstruct straight RGBA for inspection in working space. The
    /// original RGB of a fully transparent pixel is no longer available.
    pub fn rgba(&self, x: u32, y: u32) -> [u8; 4] {
        let [b, g, r, a] = self.pixel(x, y);
        if a == 255 {
            return [r, g, b, 255];
        }
        if a == 0 {
            return [0; 4];
        }
        let alpha = u16::from(a);
        let straight = |c: u8| ((u16::from(c) * 255 + alpha / 2) / alpha).min(255) as u8;
        [straight(r), straight(g), straight(b), a]
    }

    /// Copy a rectangle into tightly packed BGRA rows without allocating.
    /// The caller must supply whole rows and keep the rectangle in bounds.
    pub fn copy_region(&self, x: u32, y: u32, width: u32, dest: &mut [u8]) {
        assert!(width > 0 && x < self.width && width <= self.width - x);
        let pitch = width as usize * 4;
        assert!(dest.len().is_multiple_of(pitch));
        assert!(y <= self.height && dest.len() / pitch <= (self.height - y) as usize);
        if dest.is_empty() {
            return;
        }
        let channels = self.layout.channels();
        let stride = self.width as usize * channels;
        let start = y as usize * stride + x as usize * channels;
        for (row, out) in self.pixels[start..]
            .chunks(stride)
            .zip(dest.chunks_exact_mut(pitch))
        {
            let src = &row[..width as usize * channels];
            match self.layout {
                Layout::Bgra => out.copy_from_slice(src),
                Layout::Gray => {
                    // A single packed store lets LLVM vectorize this loop.
                    for (to, &v) in out.as_chunks_mut::<4>().0.iter_mut().zip(src) {
                        *to = (0xff00_0000 | (u32::from(v) * 0x0001_0101)).to_le_bytes();
                    }
                }
                Layout::Bgr => expand_triplets::<false>(src, out),
                Layout::Rgb => expand_triplets::<true>(src, out),
            }
        }
    }
}

// A complete SIMD block contains 16 opaque pixels. Finish partial edges
// with the same portable conversion used on CPUs without byte shuffles.
fn expand_triplets<const RGB: bool>(src: &[u8], out: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    let (src, out) = if src.len() >= 48 && std::is_x86_feature_detected!("ssse3") {
        // SAFETY: runtime feature check above. The function handles only
        // whole blocks and never reads beyond the requested row.
        unsafe {
            expand_ssse3::<RGB>(src, out);
        }
        let done = src.len() / 48;
        (&src[done * 48..], &mut out[done * 64..])
    } else {
        (src, out)
    };
    let bgra = |[a, b, c]: [u8; 3]| if RGB { [c, b, a, 255] } else { [a, b, c, 255] };
    let (groups, tail) = src.as_chunks::<3>().0.as_chunks::<4>();
    let (blocks, rest) = out.as_chunks_mut::<4>().0.as_chunks_mut::<4>();
    for (block, group) in blocks.iter_mut().zip(groups) {
        *block = group.map(&bgra);
    }
    for (to, &from) in rest.iter_mut().zip(tail) {
        *to = bgra(from);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
fn expand_ssse3<const RGB: bool>(src: &[u8], out: &mut [u8]) {
    use std::arch::x86_64::*;
    let mask = if RGB {
        _mm_setr_epi8(2, 1, 0, -1, 5, 4, 3, -1, 8, 7, 6, -1, 11, 10, 9, -1)
    } else {
        _mm_setr_epi8(0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1)
    };
    let alpha = _mm_set1_epi32(0xff00_0000u32 as i32);
    for (s, d) in src
        .as_chunks::<48>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<64>().0)
    {
        // SAFETY: read exactly 3 x 16 bytes and write exactly 4 x 16
        // bytes in distinct complete blocks. Unaligned accesses are allowed.
        unsafe {
            let p = s.as_ptr().cast::<__m128i>();
            let a = _mm_loadu_si128(p);
            let b = _mm_loadu_si128(p.add(1));
            let c = _mm_loadu_si128(p.add(2));
            let quads = [
                a,
                _mm_alignr_epi8::<12>(b, a),
                _mm_alignr_epi8::<8>(c, b),
                _mm_srli_si128::<4>(c),
            ];
            for (dst, q) in d.as_chunks_mut::<16>().0.iter_mut().zip(quads) {
                _mm_storeu_si128(
                    dst.as_mut_ptr().cast(),
                    _mm_or_si128(_mm_shuffle_epi8(q, mask), alpha),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_preview_uses_encoded_rows_and_rejects_invalid_output() {
        use std::io::Read;
        let read =
            |mut bytes: &[u8]| Image::read_video_preview(128, |dst| bytes.read_exact(dst).ok());
        let mut bmp = [0u8; 66];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2] = 66;
        bmp[10] = 54;
        bmp[14] = 40;
        bmp[18] = 1;
        bmp[22] = 3;
        bmp[26] = 1;
        bmp[28] = 32;
        bmp[54..].copy_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0]);
        let preview = read(&bmp).unwrap();
        assert_eq!((preview.width, preview.height), (1, 3));
        assert_eq!(preview.pixels, [7, 8, 9, 255, 4, 5, 6, 255, 1, 2, 3, 255]);
        assert!(read(&bmp[..65]).is_none());
        for (offset, invalid) in [
            (0, 0),
            (2, 65),
            (10, 53),
            (18, 0),
            (22, 129),
            (28, 24),
            (30, 1),
        ] {
            let mut broken = bmp;
            broken[offset] = invalid;
            assert!(read(&broken).is_none());
        }
    }

    #[test]
    fn packed_regions_preserve_rows_corners_and_odd_tails() {
        let gray: Vec<u8> = (0..=255).collect();
        let bgr: Vec<u8> = gray.iter().flat_map(|&v| [v, 21, !v]).collect();
        let rgb: Vec<u8> = gray.iter().flat_map(|&v| [!v, 21, v]).collect();
        for (frame, channels) in [
            (Frame::from_gray(16, 16, gray).unwrap(), 1),
            (Frame::from_bgr(16, 16, bgr).unwrap(), 3),
            (Frame::from_rgb(16, 16, rgb).unwrap(), 3),
        ] {
            assert_eq!(frame.storage_len(), 256 * channels);
            assert_eq!(frame.bgra_len(), 1024);
            assert!(frame.as_bgra().is_none());
            for x in 0..16 {
                let w = 16 - x;
                let mut region = vec![0; (w * (16 - x) * 4) as usize];
                frame.copy_region(x, x, w, &mut region);
                for (i, &pixel) in region.as_chunks::<4>().0.iter().enumerate() {
                    let sx = x + i as u32 % w;
                    let sy = x + i as u32 / w;
                    let v = (sy * 16 + sx) as u8;
                    let expected = if channels == 1 {
                        [v, v, v, 255]
                    } else {
                        [v, 21, !v, 255]
                    };
                    assert_eq!(pixel, expected);
                    assert_eq!(frame.pixel(sx, sy), expected);
                }
            }
            assert!(frame.into_image().is_err());
        }
    }

    #[test]
    fn ordinary_frame_retains_premultiplication_and_allocation() {
        let image = Image {
            width: 2,
            height: 1,
            pixels: vec![0, 0, 0, 0, 40, 60, 80, 96],
        };
        let ptr = image.pixels.as_ptr();
        let frame = Frame::from(image);
        assert_eq!(frame.as_bgra().unwrap().as_ptr(), ptr);
        let mut pixel = [0; 4];
        frame.copy_region(1, 0, 1, &mut pixel);
        assert_eq!(pixel, [40, 60, 80, 96]);
        assert_eq!(frame.pixel(1, 0), pixel);
        assert_eq!(frame.rgba(0, 0), [0; 4]);
        assert_eq!(frame.rgba(1, 0), [213, 159, 106, 96]);
        assert_eq!(frame.into_image().unwrap().pixels.as_ptr(), ptr);
    }

    #[test]
    fn compact_frames_validate_layout_and_logical_limits() {
        assert!(Frame::from_gray(0, 1, vec![]).is_err());
        assert!(Frame::from_gray(32_769, 1, vec![0; 32_769]).is_err());
        assert!(Frame::from_bgr(2, 1, vec![0; 5]).is_err());
        assert!(Frame::from_rgb(2, 1, vec![0; 7]).is_err());
    }
}
