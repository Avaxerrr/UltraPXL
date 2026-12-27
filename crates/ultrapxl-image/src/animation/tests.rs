use super::*;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

// Two synthetic pixels, red for 80 ms and blue for 120 ms. Encoded with
// gif, png and the lossless image-webp encoder. APNG has a green poster.
fn slide(ext: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/animation/fixtures")
        .join(format!("slide.{ext}"))
}

fn with_stream(data: &[u8], check: impl FnOnce(Result<Option<Animation>, String>)) {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let file = std::env::temp_dir().join(format!(
        "UltraPXL-animation-{}-{}.bin",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    File::create_new(&file).unwrap().write_all(data).unwrap();
    check(Animation::open(&file));
    fs::remove_file(file).unwrap();
}

#[test]
fn cycle_decodes_pixels_delays_and_loop_counts_and_reopens_cleanly() {
    for (ext, plays) in [("gif", 2), ("apng", 2), ("webp", 0)] {
        let file = slide(ext);
        let original = fs::read(&file).unwrap();
        assert!(candidate(&original));
        let poster = crate::decode(&file).unwrap();
        let color = if ext == "apng" {
            [0, 255, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        assert_eq!(poster.pixels, color.repeat(2));
        for _ in 0..2 {
            let mut anim = Animation::open(&file).unwrap().unwrap();
            assert_eq!(anim.plays(), plays);
            for (ms, pixel) in [(80, [0, 0, 255, 255]), (120, [255, 0, 0, 255])] {
                let frame = anim.next_frame().unwrap().unwrap();
                assert_eq!(frame.delay, Duration::from_millis(ms));
                assert_eq!((frame.image.width, frame.image.height), (2, 1));
                assert_eq!(frame.image.pixels, pixel.repeat(2));
            }
            assert!(anim.next_frame().unwrap().is_none());
        }
        assert_eq!(fs::read(file).unwrap(), original);
    }
}

#[test]
fn static_inputs_and_partial_metadata() {
    for ext in ["png", "jpeg", "bmp", "gif"] {
        let file = Path::new("tests/fixtures").join(format!("grid.{ext}"));
        assert_eq!(candidate(&fs::read(&file).unwrap()), ext == "gif");
        assert!(Animation::open(&file).unwrap().is_none());
    }
    assert!(!candidate(b"RIFF\0\0\0\0WEBPVP8X\n\0\0\0\x10"));
    assert!(candidate(b"\x89PNG\r\n\x1a\n\0\x08\0\0iCCP"));
}

#[test]
fn gif_without_netscape_extension_plays_once() {
    let mut bytes = fs::read(slide("gif")).unwrap();
    let marker = b"\x21\xff\x0bNETSCAPE2.0";
    let start = bytes
        .windows(marker.len())
        .position(|b| b == marker)
        .unwrap();
    bytes.drain(start..start + 19);
    with_stream(&bytes, |anim| assert_eq!(anim.unwrap().unwrap().plays(), 1));
}

#[test]
fn gif_transparency_preserves_prior_pixels_across_an_odd_width_row() {
    let mut canvas = Canvas::new(37, 1, 1).unwrap();
    let mut expected = Vec::new();
    for i in 0..37u8 {
        let prior = [i, 20, 30, 255];
        let a = if i % 3 == 0 { 0 } else { 255 };
        let start = i as usize * 4;
        canvas.background.pixels[start..start + 4].copy_from_slice(&prior);
        canvas.raw[start..start + 4].copy_from_slice(&[10, i, 40, a]);
        expected.extend(if a == 0 { prior } else { [40, i, 10, 255] });
    }
    let fc = FrameControl {
        width: 37,
        height: 1,
        blend_op: BlendOp::Over,
        dispose_op: DisposeOp::None,
        ..Default::default()
    };
    let frame = canvas.compose(fc, Source::Gif).unwrap();
    assert_eq!(frame.image.pixels, expected);
    assert_eq!(canvas.background.pixels, expected);
}

#[test]
fn gif_subrectangles_and_disposal_stay_correct_across_many_frames() {
    use gif::{DisposalMethod::*, Frame};
    let mut data = vec![];
    {
        let mut enc = gif::Encoder::new(&mut data, 2, 1, &[255, 0, 0, 0, 0, 255]).unwrap();
        enc.set_repeat(gif::Repeat::Infinite).unwrap();
        for _ in 0..256 {
            for (left, indices, transparent, dispose) in [
                (0, vec![0, 0], None, Keep),
                (1, vec![1], None, Previous),
                (0, vec![1], None, Background),
                (0, vec![0, 1], Some(0), Keep),
            ] {
                enc.write_frame(&Frame {
                    width: indices.len() as u16,
                    height: 1,
                    left,
                    transparent,
                    dispose,
                    buffer: indices.into(),
                    ..Default::default()
                })
                .unwrap();
            }
        }
    }
    with_stream(&data, |anim| {
        let mut anim = anim.unwrap().unwrap();
        assert_eq!(anim.plays(), 0);
        for _ in 0..256 {
            for pixels in [
                [0, 0, 255, 255, 0, 0, 255, 255],
                [0, 0, 255, 255, 255, 0, 0, 255],
                [255, 0, 0, 255, 0, 0, 255, 255],
                [0, 0, 0, 0, 255, 0, 0, 255],
            ] {
                let frame = anim.next_frame().unwrap().unwrap();
                assert_eq!(frame.delay, Duration::ZERO);
                assert_eq!(frame.image.pixels, pixels);
            }
        }
        assert!(anim.next_frame().unwrap().is_none());
    });
}

const ROTATE: &[u8] = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";

#[test]
fn grayscale_16_bit_apng_applies_orientation_and_fractional_delay() {
    let mut data = vec![];
    {
        let mut info = png::Info::with_size(2, 1);
        info.exif_metadata = Some(ROTATE.into());
        info.bit_depth = png::BitDepth::Sixteen;
        info.color_type = ColorType::Grayscale;
        let mut encoder = png::Encoder::with_info(&mut data, info).unwrap();
        encoder.set_animated(2, 1).unwrap();
        encoder.set_frame_delay(1, 60).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 255, 0, 0]).unwrap();
        writer.write_image_data(&[0, 0, 255, 255]).unwrap();
        writer.finish().unwrap();
    }
    with_stream(&data, |anim| {
        let mut anim = anim.unwrap().unwrap();
        for (a, b) in [(255, 0), (0, 255)] {
            let frame = anim.next_frame().unwrap().unwrap();
            assert_eq!(frame.delay, Duration::from_nanos(16_666_666));
            assert_eq!((frame.image.width, frame.image.height), (1, 2));
            assert_eq!(frame.image.pixels, [a, a, a, 255, b, b, b, 255]);
        }
    });
}

#[test]
fn opaque_webp_expands_channels_and_honors_loop_count_and_orientation() {
    let mut data = fs::read(slide("webp")).unwrap();
    data[20] = 0x0a; // VP8X flags for animation and EXIF, without alpha.
    data[42..44].copy_from_slice(&3u16.to_le_bytes());
    data.extend(b"EXIF");
    data.extend((ROTATE.len() as u32).to_le_bytes());
    data.extend(ROTATE);
    let len = (data.len() - 8) as u32;
    data[4..8].copy_from_slice(&len.to_le_bytes());
    with_stream(&data, |anim| {
        let mut anim = anim.unwrap().unwrap();
        assert_eq!(anim.plays(), 3);
        for pixel in [[0, 0, 255, 255], [255, 0, 0, 255]] {
            let frame = anim.next_frame().unwrap().unwrap();
            assert_eq!((frame.image.width, frame.image.height), (1, 2));
            assert_eq!(frame.image.pixels, pixel.repeat(2));
        }
    });
}

#[test]
fn rejects_oversized_canvas_and_propagates_late_codec_errors() {
    assert!(check_size(4096, 3072).is_ok());
    assert!(check_size(4096, 3073).is_err());
    let mut bytes = fs::read(slide("gif")).unwrap();
    bytes[6..10].copy_from_slice(&[0, 16, 0, 16]);
    with_stream(&bytes, |anim| assert!(anim.is_err()));
    let bytes = fs::read(slide("apng")).unwrap();
    let end = bytes.windows(4).rposition(|b| b == b"fdAT").unwrap();
    with_stream(&bytes[..end + 8], |anim| {
        let mut anim = anim.unwrap().unwrap();
        assert!(anim.next_frame().unwrap().is_some());
        assert!(anim.next_frame().is_err());
    });
}

#[test]
fn apng_rgb_rows_replace_only_the_middle_band() {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 37, 4);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(2, 1).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[1, 2, 3].repeat(37 * 4)).unwrap();
        writer.set_frame_dimension(37, 2).unwrap();
        writer.set_frame_position(0, 1).unwrap();
        let rows = [[4, 5, 6].repeat(37), [7, 8, 9].repeat(37)].concat();
        writer.write_image_data(&rows).unwrap();
        writer.finish().unwrap();
    }
    with_stream(&bytes, |anim| {
        let mut anim = anim.unwrap().unwrap();
        let first = anim.next_frame().unwrap().unwrap();
        let next = anim.next_frame().unwrap().unwrap();
        assert_eq!(first.image.pixels, [3, 2, 1, 255].repeat(37 * 4));
        let expected = [
            [3, 2, 1, 255],
            [6, 5, 4, 255],
            [9, 8, 7, 255],
            [3, 2, 1, 255],
        ];
        assert_eq!(
            next.image.pixels,
            expected.map(|row| row.repeat(37)).concat()
        );
        assert!(anim.next_frame().unwrap().is_none());
    });
}

#[test]
fn apng_subrectangles_blend_dispose_and_keep_default_denominator() {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(4, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.set_frame_delay(3, 0).unwrap();
        writer
            .write_image_data(&[255, 0, 0, 255].repeat(2))
            .unwrap();
        writer.set_frame_dimension(1, 1).unwrap();
        writer.set_frame_position(1, 0).unwrap();
        writer.set_blend_op(BlendOp::Over).unwrap();
        writer.set_dispose_op(DisposeOp::Previous).unwrap();
        writer.write_image_data(&[0, 0, 255, 128]).unwrap();
        writer.set_frame_position(0, 0).unwrap();
        writer.set_dispose_op(DisposeOp::Background).unwrap();
        writer.write_image_data(&[0, 255, 0, 255]).unwrap();
        writer.set_frame_position(1, 0).unwrap();
        writer.set_blend_op(BlendOp::Source).unwrap();
        writer.write_image_data(&[0, 0, 255, 128]).unwrap();
        writer.finish().unwrap();
    }
    with_stream(&bytes, |anim| {
        let mut anim = anim.unwrap().unwrap();
        assert_eq!(anim.plays(), 0);
        for pixels in [
            [0, 0, 255, 255, 0, 0, 255, 255],
            [0, 0, 255, 255, 128, 0, 127, 255],
            [0, 255, 0, 255, 0, 0, 255, 255],
            [0, 0, 0, 0, 128, 0, 0, 128],
        ] {
            let frame = anim.next_frame().unwrap().unwrap();
            assert_eq!(frame.delay, Duration::from_millis(30));
            assert_eq!(frame.image.pixels, pixels);
        }
        assert!(anim.next_frame().unwrap().is_none());
    });
}

#[test]
fn avif_streams_timed_color_and_alpha_without_probing_an_ordinary_still() {
    // Two 8x8 constant RGBA frames encoded by Pillow/libavif, quality 100.
    let path = slide("avif");
    assert!(candidate(&fs::read(&path).unwrap()));
    assert!(!candidate(include_bytes!("../../tests/still/colors.avif")));
    let mut reader = crate::Decoder::default();
    let poster = reader.decode_bounded(&path, 256).unwrap();
    assert_eq!(reader.last_backend(), "avif");
    assert_eq!((poster.width, poster.height), (8, 8));
    let mut stream = Animation::open(&path).unwrap().unwrap();
    for (ms, expected) in [(80u64, [0u8, 0, 255, 255]), (120, [128, 0, 0, 128])] {
        let frame = stream.next_frame().unwrap().unwrap();
        assert_eq!(frame.delay, Duration::from_millis(ms));
        assert_eq!((frame.image.width, frame.image.height), (8, 8));
        for pixel in frame.image.pixels.as_chunks::<4>().0 {
            assert!(
                pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 2),
                "{pixel:?}"
            );
        }
    }
    assert!(stream.next_frame().unwrap().is_none());
}

#[test]
fn tagged_wide_gamut_avif_does_not_switch_to_uncorrected_frames() {
    let mut bytes = fs::read(slide("avif")).unwrap();
    let color = bytes.windows(4).position(|b| b == b"nclx").unwrap();
    bytes[color + 4..color + 6].copy_from_slice(&9u16.to_be_bytes()); // BT.2020
    with_stream(&bytes, |animation| {
        assert!(matches!(animation, Err(e) if e.contains("still")));
    });
}
