use image_webp::{ColorType, WebPEncoder};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};
use ultrapxl_image::{Cancellation, Decoder, Image, decode, supported};

// Synthetic 3x2 fixtures with a semi-transparent red pixel in the upper left
// of the PNG. Use the same JPEG as a baseline to account for lossy decoding.
fn grid(extension: &str) -> Image {
    let path = Path::new("tests/fixtures").join(format!("grid.{extension}"));
    assert!(supported(&path));
    decode(&path).unwrap()
}

fn from_bytes(data: &[u8]) -> Result<Image, String> {
    with_bytes(data, decode)
}

fn with_bytes<T>(data: &[u8], f: impl FnOnce(&Path) -> T) -> T {
    static ID: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "UltraPXL-圖-{}-{}.bin",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed),
    ));
    File::create_new(&path).unwrap().write_all(data).unwrap();
    let result = f(&path);
    assert_eq!(fs::read(&path).unwrap(), data);
    fs::remove_file(path).unwrap();
    result
}

#[test]
fn common_wic_formats_return_contiguous_pixels() {
    for ext in ["jpeg", "png", "tiff", "bmp", "gif"] {
        let image = grid(ext);
        assert_eq!((image.width, image.height, image.pixels.len()), (3, 2, 24));
    }
    assert_eq!(&grid("png").pixels[..4], &[25, 50, 127, 128]);
    assert!(supported(Path::new("カメラ.JpEg")));
    assert!(!supported(Path::new("clip.mp4")));
}

#[test]
fn selects_the_largest_icon_entry() {
    // Two square, opaque 32-bit DIBs including the required AND mask.
    let mut header = b"\0\0\x01\0\x02\0".to_vec();
    let mut body = vec![];
    for side in [1u32, 2] {
        let bytes = 4 * side * (side + 1);
        header.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        header.extend((40 + bytes).to_le_bytes());
        header.extend((38 + body.len() as u32).to_le_bytes());

        body.extend(40u32.to_le_bytes());
        body.extend(side.to_le_bytes());
        body.extend((side * 2).to_le_bytes());
        body.extend([1, 0, 32, 0]);
        body.extend([0; 24]);
        for _ in 0..side * side {
            body.extend([0, 0, 255, 255]);
        }
        body.extend(vec![0; side as usize * 4]);
    }
    header.extend(body);
    with_bytes(&header, |path| {
        let mut d = Decoder::default();
        let cancel = Cancellation::default();
        let default = d.decode_for_display(path, |_| true, &cancel).unwrap();
        let page = default.page().unwrap();
        assert!(page.icon);
        // WIC may present the largest entry first regardless of file order.
        assert_eq!((default.width, default.height, page.count), (2, 2, 2));
        let other = 1 - page.index;
        let small = d.decode_page(path, other, |n| n == 4, &cancel).unwrap();
        assert_eq!((small.width, small.height), (1, 1));
        assert_eq!(small.page().unwrap().index, other);
        assert!(d.decode_page(path, 2, |_| true, &cancel).is_err());
        assert!(
            d.decode_page(path, page.index, |n| n <= 4, &cancel)
                .is_err()
        );
    });
    let result = from_bytes(&header).unwrap();
    assert_eq!((result.width, result.height), (2, 2));
    assert_eq!(&result.pixels[..4], &[0, 0, 255, 255]);
}

fn exif(tag: u8) -> [u8; 26] {
    let mut tiff = *b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\0\0\0\0\0\0\0\0";
    tiff[18] = tag;
    tiff
}

#[test]
fn jpeg_orientation_handles_all_eight_transforms() {
    let original = grid("jpeg");
    let jpeg = include_bytes!("fixtures/grid.jpeg");
    for (tag, order) in [
        (1, [0, 1, 2, 3, 4, 5]),
        (2, [2, 1, 0, 5, 4, 3]),
        (3, [5, 4, 3, 2, 1, 0]),
        (4, [3, 4, 5, 0, 1, 2]),
        (5, [0, 3, 1, 4, 2, 5]),
        (6, [3, 0, 4, 1, 5, 2]),
        (7, [5, 2, 4, 1, 3, 0]),
        (8, [2, 5, 1, 4, 0, 3]),
    ] {
        let mut data = b"\xff\xd8\xff\xe1\0\x22Exif\0\0".to_vec();
        data.extend(exif(tag));
        data.extend(&jpeg[2..]);
        let result = from_bytes(&data).unwrap();
        assert_eq!(
            (result.width, result.height),
            if tag > 4 { (2, 3) } else { (3, 2) }
        );
        let src = original.pixels.as_chunks::<4>().0;
        assert_eq!(result.pixels.as_chunks::<4>().0, order.map(|i| src[i]));
    }
}

#[test]
fn rotated_tiff_copies_every_row_including_the_short_final_band() {
    // An uncompressed, grayscale TIFF with one strip and an odd stride.
    let (w, h) = (39u32, 67u32);
    for tag in 5..=8 {
        let mut bytes = b"II\x2a\0\x08\0\0\0\x0a\0".to_vec();
        for (field, kind, value) in [
            (256u16, 4u16, w),
            (257, 4, h),
            (258, 3, 8),
            (259, 3, 1),
            (262, 3, 1),
            (273, 4, 134),
            (274, 3, tag),
            (277, 3, 1),
            (278, 4, h),
            (279, 4, w * h),
        ] {
            bytes.extend(field.to_le_bytes());
            bytes.extend(kind.to_le_bytes());
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(0u32.to_le_bytes());
        bytes.extend((0..w * h).map(|i| i as u8));
        let result = from_bytes(&bytes).unwrap();
        assert_eq!((result.width, result.height), (h, w));
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = match tag {
                    5 => (y, x),
                    6 => (h - 1 - y, x),
                    7 => (h - 1 - y, w - 1 - x),
                    8 => (y, w - 1 - x),
                    _ => unreachable!(),
                };
                let pixel = (y * w + x) as u8;
                let pos = (dy * h + dx) as usize * 4;
                assert_eq!(result.pixels[pos..pos + 4], [pixel, pixel, pixel, 255]);
            }
        }
    }
}

#[test]
fn worker_keeps_decoding_after_a_rejected_frame() {
    let mut decoder = Decoder::default();
    let jpeg = Path::new("tests/fixtures/grid.jpeg");
    let png = Path::new("tests/fixtures/grid.png");
    let first = decoder.decode_bounded(jpeg, 24).unwrap();
    assert!(decoder.decode_bounded(png, 23).is_err());
    let next = decoder.decode_bounded(png, 24).unwrap();
    assert_eq!(next.pixels, grid("png").pixels);
    assert_eq!(first.pixels, grid("jpeg").pixels);
}

#[test]
fn cancellation_stops_admission_and_keeps_the_worker_usable() {
    let mut decoder = Decoder::default();
    let jpeg = Path::new("tests/fixtures/grid.jpeg");
    let token = Cancellation::default();
    let result = decoder.decode_while(
        jpeg,
        |len| {
            assert_eq!(len, 24);
            token.cancel();
            true
        },
        &token,
    );
    assert!(result.is_err());
    assert!(decoder.last_backend().is_empty());
    assert!(
        decoder
            .decode_while(jpeg, |_| panic!("canceled request"), &token)
            .is_err()
    );
    let image = decoder.decode_bounded(jpeg, 24).unwrap();
    assert_eq!(decoder.last_backend(), "jpeg");
    assert_eq!(image.pixels, grid("jpeg").pixels);
    decoder
        .decode_bounded(Path::new("tests/fixtures/grid.png"), 24)
        .unwrap();
    assert_eq!(decoder.last_backend(), "wic");
}

#[test]
fn dense_png_is_admitted_once_and_converts_every_alpha_value() {
    let mut bytes = Vec::new();
    let src: Vec<u8> = (0..1_048_576u32)
        .flat_map(|n| [205, 11, 78, n as u8])
        .collect();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1024, 1024);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::NoCompression);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&src)
            .unwrap();
    }
    // Dispatch must follow content, even if a file was renamed.
    let path = std::env::temp_dir().join(format!("ultrapxl-dense-{}.jpg", std::process::id()));
    File::create_new(&path).unwrap().write_all(&bytes).unwrap();
    let mut decoder = Decoder::default();
    let mut calls = 0;
    let denied = decoder.decode_if(&path, |size| {
        calls += 1;
        assert_eq!(size, src.len());
        false
    });
    assert!(denied.is_err());
    assert_eq!(calls, 1);
    let image = decoder.decode_bounded(&path, src.len()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_file(path).unwrap();
    assert_eq!(decoder.last_backend(), "png");
    assert_eq!(
        (image.width, image.height, image.pixels.len()),
        (1024, 1024, src.len())
    );
    for (n, px) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
        let alpha = n as u8;
        let multiply = |channel: u32| ((channel * u32::from(alpha) + 127) / 255) as u8;
        assert_eq!(*px, [multiply(78), multiply(11), multiply(205), alpha]);
    }
}

#[test]
fn webp_premultiplies_rgba_and_expands_rgb() {
    for (color, data, expected) in [
        (
            ColorType::Rgb8,
            vec![1, 2, 3, 4, 5, 6],
            [3, 2, 1, 255, 6, 5, 4, 255],
        ),
        (
            ColorType::Rgba8,
            vec![240, 120, 60, 128, 4, 5, 6, 0],
            [30, 60, 120, 128, 0, 0, 0, 0],
        ),
    ] {
        let mut bytes = vec![];
        let mut encoder = WebPEncoder::new(&mut bytes);
        encoder.set_exif_metadata(exif(6).to_vec());
        encoder.encode(&data, 2, 1, color).unwrap();
        let result = from_bytes(&bytes).unwrap();
        assert_eq!((result.width, result.height), (1, 2));
        assert_eq!(result.pixels, expected);
    }
}

#[test]
fn invalid_inputs_fail_without_throwing() {
    for bytes in [
        &b""[..],
        b"not an image",
        b"\xff\xd8\xff\xe1\0\x22Exif\0\0",
        b"RIFF\x1a\0\0\0WEBP",
    ] {
        assert!(from_bytes(bytes).is_err());
    }
}

#[test]
fn speculative_admission_uses_full_bgra_size_across_codecs() {
    let mut decoder = Decoder::default();
    let mut webp = vec![];
    WebPEncoder::new(&mut webp)
        .encode(&[127; 18], 3, 2, ColorType::Rgb8)
        .unwrap();
    let path = std::env::temp_dir().join(format!("ultrapxl-reserve-{}.webp", std::process::id()));
    File::create_new(&path).unwrap().write_all(&webp).unwrap();
    let fixtures = ["jpeg", "png", "tiff", "bmp", "gif"]
        .map(|ext| Path::new("tests/fixtures").join(format!("grid.{ext}")));
    for input in fixtures.iter().chain([&path]) {
        let mut requested = None;
        assert!(
            decoder
                .decode_if(input, |bytes| {
                    requested = Some(bytes);
                    false
                })
                .is_err()
        );
        assert_eq!(requested, Some(24));
        let admitted = decoder.decode_if(input, |bytes| bytes == 24).unwrap();
        assert_eq!(admitted.pixels, decode(input).unwrap().pixels);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn each_tiff_page_uses_its_own_orientation_and_budget() {
    // Two 3x2 gray pages [0..5] and [10..15] with orientation 1 and 6.
    let path = Path::new("tests/still/pages.tiff");
    let mut d = Decoder::default();
    let cancel = Cancellation::default();
    let first = d.decode_for_display(path, |_| true, &cancel).unwrap();
    assert_eq!((first.width, first.height), (3, 2));
    let page = first.page().unwrap();
    assert!(!page.icon);
    assert_eq!((page.index, page.count), (0, 2));
    assert!(d.decode_page(path, 1, |n| n < 24, &cancel).is_err());
    let second = d.decode_page(path, 1, |n| n == 24, &cancel).unwrap();
    assert_eq!((second.width, second.height), (2, 3));
    assert_eq!(second.pixel(0, 0), [13, 13, 13, 255]);
    assert_eq!(second.pixel(1, 2), [12, 12, 12, 255]);
    assert!(d.decode_page(path, 2, |_| true, &cancel).is_err());
    let ordinary = Path::new("tests/fixtures/grid.png");
    assert!(d.decode_page(ordinary, 0, |_| true, &cancel).is_err());
    assert!(
        d.decode_for_display(ordinary, |_| true, &cancel)
            .unwrap()
            .page()
            .is_none()
    );
}

#[test]
fn icon_with_rgb_png_entries_and_no_alpha_opens_instead_of_failing_wic() {
    let mut header = b"\0\0\x01\0\x02\0".to_vec();
    let mut body = Vec::new();
    for side in [16u32, 32] {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, side, side);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0].repeat((side * side) as usize))
            .unwrap();
        header.extend([side as u8, side as u8, 0, 0, 0, 0, 32, 0]);
        header.extend((bytes.len() as u32).to_le_bytes());
        header.extend((38 + body.len() as u32).to_le_bytes());
        body.extend(bytes);
    }
    header.extend(body);
    with_bytes(&header, |path| {
        let mut d = Decoder::default();
        let cancel = Cancellation::default();
        let first = d.decode_for_display(path, |_| true, &cancel).unwrap();
        assert_eq!(first.pixel(31, 31), [0, 0, 255, 255]);
        let other = 1 - first.page().unwrap().index;
        assert!(d.decode_page(path, other, |_| false, &cancel).is_err());
        assert_eq!(
            d.decode_page(path, other, |_| true, &cancel).unwrap().width,
            16
        );
    });
}
