use super::*;
use image::{GenericImageView, Rgba};
use std::io::Cursor;

fn source() -> Picture {
    let pixels = Raster::from_fn(60, 32, |x, y| {
        Rgba([
            (x * 1087) as u16,
            (y * 2011) as u16,
            1,
            (x * 500 + y) as u16,
        ])
    });
    Picture {
        pixels,
        info: Info {
            width: 60,
            height: 32,
            depth: 16,
            alpha: true,
            profile: false,
            exif: false,
            display_fallback: false,
            jpeg: None,
            dpi: 0,
        },
        icc: None,
        exif: None,
    }
}
fn opts(format: &str) -> Options<'_> {
    Options {
        format,
        quality: 97,
        depth: 16,
        compression: 4,
        dpi: 300,
        chroma: "444",
        progressive: true,
        metadata: true,
        gps: false,
    }
}
fn encoded(pic: Picture, fmt: &str) -> Vec<u8> {
    let mut dest = Cursor::new(vec![]);
    pic.encode(&mut dest, &opts(fmt), &|| false).unwrap();
    dest.into_inner()
}

#[test]
fn lossless_formats_preserve_processed_samples_and_straight_alpha() {
    let mut pic = source();
    pic.transform(Some([1, 1, 45, 29]), 1, true, false, 0.)
        .unwrap();
    let opaque = source().pixels[(11, 5)];
    assert_eq!(pic.pixels[(4, 10)], opaque);
    for fmt in ["png", "tif", "webp"] {
        let bytes = encoded(pic.clone(), fmt);
        let decoded = image::load_from_memory(&bytes).unwrap();
        if fmt == "webp" {
            assert_eq!(
                decoded.to_rgba8(),
                DynamicImage::ImageRgba16(pic.pixels.clone()).to_rgba8()
            );
        } else {
            assert_eq!(decoded.into_rgba16(), pic.pixels);
        }
    }
}

#[test]
fn malformed_crop_and_cancel_do_not_encode() {
    let mut pic = source();
    for crop in [[0, 0, 0, 1], [60, 0, 3, 4], [3, 2, u32::MAX, 2]] {
        assert!(pic.transform(Some(crop), 0, false, false, 0.).is_err());
    }
    assert!(pic.resize(32768, 32768, "linear").is_err());
    assert!(
        pic.encode(&mut Cursor::new(vec![]), &opts("png"), &|| true)
            .is_err()
    );
}

#[test]
fn transforms_and_adjustments_apply_to_full_depth_source() {
    let mut image = source();
    let before = image.pixels.clone();
    image.transform(None, 1, true, true, 0.).unwrap();
    image.transform(None, 3, true, true, 0.).unwrap();
    assert_eq!(image.pixels, before);
    image
        .adjust(
            &Adjust {
                exposure: 1.,
                brightness: -10,
                temperature: 10,
                contrast: 5,
                shadows: 20,
                highlights: -5,
                saturation: -10,
                sharpen: 20,
                denoise: 10,
            },
            &|| false,
        )
        .unwrap();
    assert_ne!(image.pixels, before);
    for (p, b) in image.pixels.pixels().zip(before.pixels()) {
        assert_eq!(p[3], b[3]);
    }
    image.transform(None, 0, false, false, -5.).unwrap();
    image.resize(60, 60, "cubic").unwrap();
    for tool in ["arrow", "pen", "text", "rectangle", "blur", "pixelate"] {
        let mut pic = image.clone();
        pic.mark(
            Mark {
                tool,
                points: &[[0.1, 0.1], [0.8, 0.6]],
                color: [0, 50, 210],
                size: 10.,
                text: "Hi",
            },
            &|| false,
        )
        .unwrap();
        assert_ne!(pic.pixels, image.pixels, "{tool}");
    }
    image.flatten([255; 3]);
    for fmt in ["jpg", "bmp"] {
        let data = encoded(image.clone(), fmt);
        assert_eq!(
            image::load_from_memory(&data).unwrap().dimensions(),
            (60, 60)
        );
    }
}

#[test]
fn exif_does_not_leak_original_thumbnail_gps_or_orientation() {
    use exif::{Field, In, Tag, Value, experimental::Writer};
    let values = [
        Field {
            tag: Tag::Orientation,
            ifd_num: In::PRIMARY,
            value: Value::Short(vec![6]),
        },
        Field {
            tag: Tag::Model,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"Camera".to_vec()]),
        },
        Field {
            tag: Tag::GPSLatitudeRef,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"N".to_vec()]),
        },
    ];
    let mut out = Cursor::new(vec![]);
    let mut writer = Writer::new();
    for field in &values {
        writer.push_field(field)
    }
    writer.set_jpeg(b"original thumbnail", In::THUMBNAIL);
    writer.write(&mut out, false).unwrap();
    let mut pic = source();
    pic.exif = Some(out.into_inner());
    let icc = moxcms::ColorProfile::new_display_p3().encode().unwrap();
    pic.icc = Some(icc.clone());
    for fmt in ["png", "jpg", "webp"] {
        let bytes = encoded(pic.clone(), fmt);
        let mut decoder = ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .unwrap()
            .into_decoder()
            .unwrap();
        assert_eq!(decoder.icc_profile().unwrap().unwrap(), icc);
        let data = decoder.exif_metadata().unwrap().unwrap();
        assert!(!data.windows(18).any(|w| w == b"original thumbnail"));
        let tags = exif::Reader::new().read_raw(data).unwrap();
        assert!(tags.get_field(Tag::Model, In::PRIMARY).is_some());
        assert!(tags.get_field(Tag::Orientation, In::PRIMARY).is_none());
        assert!(tags.get_field(Tag::GPSLatitudeRef, In::PRIMARY).is_none());
    }
    let before = pic.pixels.clone();
    pic.to_srgb().unwrap();
    assert_ne!(pic.pixels, before);
    assert!(pic.icc.is_none());
}

#[test]
fn exact_jpeg_transforms_preserve_the_retained_blocks() {
    let mut pic = source();
    pic.flatten([0, 0, 0]);
    pic.transform(Some([0, 0, 48, 32]), 0, false, false, 0.)
        .unwrap();
    let jpeg = encoded(pic, "jpg");
    let path = std::env::temp_dir().join(format!("ultrapxl-dct-{}.jpg", std::process::id()));
    std::fs::File::create_new(&path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &jpeg))
        .unwrap();
    let original = Picture::open(&path, 0, 0, &|| false).unwrap();
    assert_eq!(original.info.dpi, 300);
    assert!(
        original
            .info
            .jpeg_transform(Some([1, 0, 16, 16]), 0, false, false)
            .is_none()
    );
    let mut samples = vec![];
    for turns in 0..4 {
        for flip in [false, true] {
            let crop = Some([8, 0, 16, 24]);
            let transform = original
                .info
                .jpeg_transform(crop, turns, flip, false)
                .unwrap();
            let bytes = transform
                .apply(&path, original.clone(), &opts("jpg"))
                .unwrap();
            samples.push((crop, turns, flip, bytes));
        }
    }
    std::fs::remove_file(path).unwrap();
    for (crop, turns, flip, bytes) in samples {
        let mut expected = original.clone();
        expected.transform(crop, turns, flip, false, 0.).unwrap();
        let result = image::load_from_memory(&bytes).unwrap().into_rgba16();
        assert_eq!(expected.size(), result.dimensions());
        // Quarter turns can differ by integer IDCT rounding at decode.
        let max = expected
            .pixels
            .as_raw()
            .iter()
            .zip(result.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(
            max <= 3 * 257,
            "turns {turns}, flip {flip}, max sample delta {max}"
        );
    }
}
