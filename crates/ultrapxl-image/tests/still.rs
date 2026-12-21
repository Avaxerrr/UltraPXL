//! Two synthetic 8×8 squares encoded independently with Pillow, libheif,
//! libavif and libjxl. Keep separate from the tiny WIC regression grids.

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use ultrapxl_image::{Cancellation, Decoder, Image, decode, supported};

fn fixture(format: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/still")
        .join(format!("colors.{format}"))
}

#[test]
fn raw_rejects_generic_tiff_and_damaged_data() {
    for ext in ultrapxl_image::RAW_EXTENSIONS {
        assert!(ultrapxl_image::camera_raw(&fixture(&ext.to_uppercase())));
        assert!(supported(&fixture(ext)));
    }
    assert!(!ultrapxl_image::camera_raw(&fixture("tif")));
    for data in [include_bytes!("fixtures/grid.tiff").as_slice(), b"broken"] {
        let err = decode_bytes(data, "NEF").unwrap_err();
        assert!(err.contains("Raw Image Extension"), "{err}");
    }
}

fn psd(compression: u16, resources: &[u8]) -> Vec<u8> {
    let mut bytes = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
    bytes.extend(1u32.to_be_bytes());
    bytes.extend(3u32.to_be_bytes());
    bytes.extend([0, 8, 0, 3]);
    bytes.extend([0; 4]);
    bytes.extend((resources.len() as u32).to_be_bytes());
    bytes.extend(resources);
    bytes.extend([0; 4]);
    bytes.extend(compression.to_be_bytes());
    bytes
}

#[test]
fn psd_preview_decodes_uncompressed_and_packbits_planes() {
    assert!(supported(&fixture("PSD")));
    let mut plain = psd(0, &[]);
    plain.extend([10, 20, 30, 4, 4, 4, 22, 21, 20]);
    let mut rle = psd(1, b"8BIM\x04\x21\0\0\0\0\0\x05\0\0\0\x01\x01\0");
    rle.extend([0, 4, 0, 2, 0, 5, 2, 10, 20, 30, 254, 4, 128, 2, 22, 21, 20]);
    for bytes in [plain, rle] {
        let frame = decode_bytes(&bytes, "psd").unwrap();
        assert_eq!(
            frame.pixels,
            [22, 4, 10, 255, 21, 4, 20, 255, 20, 4, 30, 255]
        );
        assert!(decode_bytes(&bytes[..bytes.len() - 1], "psd").is_err());
    }
}

#[test]
fn psd_transparency_uses_the_signed_layer_count_and_removes_white_matte() {
    let mut image = psd(0, &[]);
    image[13] = 4;
    // Six-byte layer section. A negative count marks merged transparency.
    let layer_len = image.len() - 6;
    image[layer_len + 3] = 6;
    image.splice(layer_len + 4..layer_len + 4, [0, 0, 0, 2, 255, 255]);
    image.extend([255, 255, 10, 255, 127, 20, 255, 128, 30, 0, 128, 255]);
    let rgba = decode_bytes(&image, "psd").unwrap();
    assert_eq!(rgba.pixels, [0, 0, 0, 0, 1, 0, 128, 128, 30, 20, 10, 255]);

    // A positive layer count leaves an extra selection channel invisible.
    image[layer_len + 8..layer_len + 10].copy_from_slice(&[0, 1]);
    let opaque = decode_bytes(&image, "psd").unwrap();
    assert_eq!(
        opaque.pixels,
        [255, 255, 255, 255, 128, 127, 255, 255, 30, 20, 10, 255]
    );
}

#[test]
fn psd_unprofiled_cmyk_inverts_ink_and_preserves_transparency() {
    let mut image = psd(0, &[]);
    image[13] = 5;
    image[25] = 4;
    let layer_len = image.len() - 6;
    image[layer_len + 3] = 6;
    image.splice(layer_len + 4..layer_len + 4, [0, 0, 0, 2, 255, 255]);
    image.extend([
        255, 127, 255, 0, 255, 255, 0, 255, 255, 255, 255, 255, 255, 128, 0,
    ]);
    let result = decode_bytes(&image, "psd").unwrap();
    assert_eq!(
        result.pixels,
        [0, 0, 255, 255, 128, 128, 0, 128, 0, 0, 0, 0]
    );
}

#[test]
fn psd_preview_rejects_missing_composite_unsupported_and_overlong_runs() {
    let mut missing = psd(0, b"8BIM\x04\x21\0\0\0\0\0\x05\0\0\0\x01\0\0");
    missing.extend([0; 9]);
    assert!(
        decode_bytes(&missing, "psd")
            .unwrap_err()
            .contains("Maximize Compatibility")
    );
    let mut huge = psd(0, &[]);
    huge[18..22].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut alpha = psd(0, &[]);
    alpha[13] = 4;
    let mut bad = psd(1, &[]);
    bad.extend([0, 2, 0, 2, 0, 2, 253, 4, 254, 4, 254, 4]);
    for bytes in [huge, alpha, bad, psd(2, &[])] {
        assert!(decode_bytes(&bytes, "psd").is_err());
    }
}

fn decode_bytes(bytes: &[u8], ext: &str) -> Result<Image, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = std::env::temp_dir().join(format!(
        "ultrapxl-still-{}-{}.{ext}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    File::create_new(&temp).unwrap().write_all(bytes).unwrap();
    let result = decode(&temp);
    fs::remove_file(temp).unwrap();
    result
}

const FORMATS: [&str; 5] = ["heic", "avif", "jxl", "qoi", "tga"];

#[test]
fn svg_rasterizes_paths_at_intrinsic_size_with_single_premultiplication() {
    let xml = br##"<?xml version="1.0"?>
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 3 2">
           <path fill="#c80064" fill-opacity="0.5" d="M0 0H2V2H0Z"/>
        </svg>"##;
    let frame = decode_bytes(xml, "SVG").unwrap();
    assert_eq!((frame.width, frame.height), (3, 2));
    for row in frame.pixels.as_chunks::<12>().0 {
        assert_eq!(row, &[50, 0, 100, 128, 50, 0, 100, 128, 0, 0, 0, 0]);
    }
}

#[test]
fn svg_rejects_external_images_scripts_text_and_excessive_canvases() {
    for content in [
        "<image href='local.png'/>",
        "<script/>",
        "<foreignObject/>",
        "<text>unsupported</text>",
        "<filter/>",
        "<mask/>",
        "<animate/>",
        "<pattern/>",
    ] {
        let xml =
            format!("<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'>{content}</svg>");
        assert!(decode_bytes(xml.as_bytes(), "svg").is_err(), "{content}");
    }
    for xml in [
        "<svg xmlns='http://www.w3.org/2000/svg' width='6400' height='6400'/>",
        "<svg xmlns='http://www.w3.org/2000/svg' width='20000' height='1'/>",
        "<!DOCTYPE svg [<!ENTITY name 'test'>]><svg xmlns='http://www.w3.org/2000/svg'/>",
        "<svg><broken>",
    ] {
        assert!(decode_bytes(xml.as_bytes(), "svg").is_err(), "{xml}");
    }
    assert!(decode_bytes(&vec![b' '; 4 * 1024 * 1024 + 1], "svg").is_err());
}

#[test]
fn still_codecs_preserve_color_alpha_and_full_size() {
    let mut decoder = Decoder::default();
    for format in FORMATS {
        let path = fixture(format);
        assert!(supported(&path));
        let mut calls = 0;
        let image = decoder
            .decode_if(&path, |bytes| {
                calls += 1;
                bytes == 16 * 8 * 4
            })
            .unwrap_or_else(|e| panic!("{format}: {e}"));
        assert_eq!(calls, 1);
        assert_eq!(decoder.last_backend(), format);
        assert_eq!((image.width, image.height), (16, 8));
        for (i, pixel) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
            let expected = if i % 16 < 8 {
                [30, 60, 240, 255]
            } else {
                [112, 60, 12, 128]
            };
            // HEIC and AVIF round RGB through YCbCr. Other fixtures are lossless.
            let tolerance = if matches!(format, "heic" | "avif") {
                3
            } else {
                0
            };
            assert_eq!(pixel[3], expected[3], "{format}");
            assert!(
                pixel
                    .iter()
                    .zip(expected)
                    .all(|(x, y)| x.abs_diff(y) <= tolerance),
                "{format} pixel {i}: {pixel:?}"
            );
        }
    }
}

#[test]
fn new_codecs_obey_budget_and_recover_on_same_worker() {
    let mut decoder = Decoder::default();
    for format in FORMATS {
        let path = fixture(format);
        assert!(decoder.decode_bounded(&path, 511).is_err());
        let token = Cancellation::default();
        assert!(
            decoder
                .decode_while(
                    &path,
                    |_| {
                        token.cancel();
                        true
                    },
                    &token
                )
                .is_err()
        );
        assert_eq!(
            decoder.decode_bounded(&path, 512).unwrap().pixels.len(),
            512
        );
        let data = fs::read(path).unwrap();
        assert!(
            decode_bytes(&data[..data.len() / 2], format).is_err(),
            "{format}"
        );
    }
}

#[test]
fn content_overrides_extension_except_for_signatureless_tga() {
    for format in ["heic", "avif", "jxl", "qoi"] {
        let data = fs::read(fixture(format)).unwrap();
        assert_eq!(
            decode_bytes(&data, "jpg").unwrap().pixels,
            decode(&fixture(format)).unwrap().pixels
        );
    }
    assert_eq!(
        decode_bytes(&fs::read(fixture("heic")).unwrap(), "HEIF")
            .unwrap()
            .width,
        16
    );
    assert_eq!(
        decode_bytes(include_bytes!("fixtures/grid.jpeg"), "tga")
            .unwrap()
            .width,
        3
    );
}

#[test]
fn netpbm_rgb_grayscale_bitmap_and_alpha() {
    for ext in ["pBm", "pGm", "pPm", "pAm", "pNm"] {
        assert!(supported(&fixture(ext)));
    }
    for (bytes, expected) in [
        (b"P1\n1 1\n0\n".as_slice(), [255,255,255,255]),
        (b"P2\n1 1\n255\n128\n", [128,128,128,255]),
        (b"P3\n1 1\n255\n10 20 30\n", [30,20,10,255]),
        (b"P4\n1 1\n\x80", [0,0,0,255]),
        (b"P5\n1 1\n65535\n\x80\x80", [128,128,128,255]),
        (b"P6\n1 1\n255\n\x01\x02\x03", [3,2,1,255]),
        (b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x18\x78\xe0\x80",[112,60,12,128]),
    ] {
        assert_eq!(decode_bytes(bytes,"pnm").unwrap().pixels,expected);
    }
    assert!(decode_bytes(b"P6\n20000 1\n255\n", "pnm").is_err());
}

fn encode_png(
    w: u32,
    h: u32,
    kind: png::ColorType,
    depth: png::BitDepth,
    pixels: &[u8],
) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, w, h);
    encoder.set_color(kind);
    encoder.set_depth(depth);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
    data
}

#[test]
fn png16_rounds_using_low_bits_and_premultiplies_once() {
    for kind in [
        png::ColorType::Grayscale,
        png::ColorType::GrayscaleAlpha,
        png::ColorType::Rgb,
        png::ColorType::Rgba,
    ] {
        let mut data = Vec::new();
        let mut expected = Vec::new();
        for v in 0..=u16::MAX {
            let (r, g, b) = if kind.samples() >= 3 {
                (v, v.rotate_left(8), !v)
            } else {
                (v, v, v)
            };
            let a = if kind.samples().is_multiple_of(2) {
                v.wrapping_mul(37)
            } else {
                u16::MAX
            };
            data.extend(r.to_be_bytes());
            if kind.samples() >= 3 {
                data.extend(g.to_be_bytes());
                data.extend(b.to_be_bytes());
            }
            if kind.samples().is_multiple_of(2) {
                data.extend(a.to_be_bytes());
            }
            expected.extend(
                [b, g, r, u16::MAX]
                    .map(|c| (f64::from(c) * f64::from(a) / 65535. / 257.).round() as u8),
            );
        }
        let image = decode_bytes(
            &encode_png(256, 256, kind, png::BitDepth::Sixteen, &data),
            "png",
        )
        .unwrap();
        let count = image
            .pixels
            .iter()
            .zip(&expected)
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(count, 0, "{kind:?}");
    }
}

#[test]
fn wide_png_keeps_every_pixel_across_tile_boundaries() {
    let w = 32768;
    let raw: Vec<u8> = (0..w)
        .flat_map(|x: u32| [x as u8, (x / 256) as u8, 42])
        .collect();
    for (width, height) in [(w, 1), (1, w)] {
        let image = decode_bytes(
            &encode_png(
                width,
                height,
                png::ColorType::Rgb,
                png::BitDepth::Eight,
                &raw,
            ),
            "png",
        )
        .unwrap();
        assert_eq!((image.width, image.height), (width, height));
        for (i, pixel) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*pixel, [42, (i / 256) as u8, i as u8, 255]);
        }
    }
}

// Both 9 x 17 grayscale fixtures store sample i * 257 + 129 with EXIF 6.
// The last partial transpose band and Adam7 passes must agree.
#[test]
fn png16_orientation_and_interlacing_keep_low_bits() {
    for name in ["gray16.png", "gray16-adam7.png"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/still")
            .join(name);
        let mut decoder = Decoder::default();
        let image = decoder.decode_bounded(&path, 9 * 17 * 4).unwrap();
        assert_eq!(decoder.last_backend(), "png16");
        assert_eq!((image.width, image.height), (17, 9));
        for (i, p) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
            let v = (1 + i / 17 + 9 * (16 - i % 17)) as u8;
            assert_eq!(*p, [v, v, v, 255], "{name} pixel {i}");
        }
    }
}

#[test]
fn float_stills_encode_linear_light_and_keep_alpha_linear() {
    use image::ImageEncoder;
    use std::io::Cursor;
    let mut hdr = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n".to_vec();
    hdr.extend([128, 64, 32, 129, 128, 0, 0, 130]);
    assert!(supported(&fixture("HDR")));
    assert_eq!(
        decode_bytes(&hdr, "hdr").unwrap().pixels,
        [137, 188, 255, 255, 0, 0, 255, 255]
    );
    assert!(decode_bytes(&hdr[..hdr.len() - 1], "hdr").is_err());
    let mut exr = Cursor::new(Vec::new());
    let linear = [
        0.5f32,
        0.25,
        0.,
        0.5,
        0.,
        1.,
        0.,
        0.,
        1.5,
        -0.2,
        f32::NAN,
        1.,
    ];
    let pixels = linear
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect::<Vec<_>>();
    image::codecs::openexr::OpenExrEncoder::new(&mut exr)
        .write_image(&pixels, 3, 1, image::ExtendedColorType::Rgba32F)
        .unwrap();
    assert!(supported(&fixture("ExR")));
    assert_eq!(
        decode_bytes(exr.get_ref(), "exr").unwrap().pixels,
        [0, 94, 128, 128, 0, 0, 0, 0, 0, 0, 255, 255]
    );
    assert!(decode_bytes(&exr.get_ref()[..18], "exr").is_err());
}

#[test]
fn farbfeld_decodes_be_rgba16_and_respects_alpha() {
    let mut bytes = b"farbfeld".to_vec();
    bytes.extend(1u32.to_be_bytes().repeat(2));
    bytes.extend(
        [0xffffu16, 0, 0x8080, 0x8080]
            .into_iter()
            .flat_map(u16::to_be_bytes),
    );
    assert!(supported(&fixture("ff")));
    assert!(supported(&fixture("farbfeld")));
    assert_eq!(
        decode_bytes(&bytes, "ff").unwrap().pixels,
        [64, 0, 128, 128]
    );
    bytes.pop();
    assert!(decode_bytes(&bytes, "ff").is_err());
}
