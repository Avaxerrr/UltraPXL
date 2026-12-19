use image_webp::{ColorType, WebPEncoder};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};
use ultrapxl_image::{Image, decode, supported};

// Synthetic 3x2 fixtures with a semi-transparent red pixel in the upper left
// of the PNG. Use the same JPEG as a baseline to account for lossy decoding.
fn grid(extension: &str) -> Image {
    let path = Path::new("tests/fixtures").join(format!("grid.{extension}"));
    assert!(supported(&path));
    decode(&path).unwrap()
}

fn from_bytes(data: &[u8]) -> Result<Image, String> {
    static ID: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "UltraPXL-圖-{}-{}.bin",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed),
    ));
    File::create_new(&path).unwrap().write_all(data).unwrap();
    let result = decode(&path);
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
