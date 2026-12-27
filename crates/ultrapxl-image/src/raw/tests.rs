use super::*;
use crate::Decoder;
use std::path::PathBuf;

#[test]
fn speculative_sensor_cost_reserves_foreground_space() {
    let available = 2 << 30;
    let fits = |pixels| crate::ample_memory(prediction_budget(pixels), 12 << 30, available, 50);
    assert!(fits(10_000_000));
    assert!(!fits(28_000_000));
    assert!(!crate::ample_memory(
        prediction_budget(1),
        available,
        8 << 30,
        75
    ));
    assert!(prediction_budget(MAX_SENSOR_PIXELS) * 8 > 3 << 30);
}

#[test]
fn camera_rgb_and_monochrome_are_opaque_bgra() {
    let token = Cancellation::default();
    assert_eq!(
        bgra(&[7, 8, 9, 42, 66, 77], 3, 2, &token).unwrap(),
        [9, 8, 7, 255, 77, 66, 42, 255]
    );
    assert_eq!(
        bgra(&[7, 8], 1, 2, &token).unwrap(),
        [7, 7, 7, 255, 8, 8, 8, 255]
    );
    assert!(bgra(&[1; 5], 3, 2, &token).is_err());
    assert!(bgra(&[1; 8], 4, 2, &token).is_err());
    token.cancel();
    assert!(bgra(&[0; 6], 3, 2, &token).is_err());
}

#[test]
fn raw_conversion_preserves_the_partial_final_chunk() {
    let token = Cancellation::default();
    let count = 8193;
    let mut rgb = vec![0; count * 3];
    rgb[8192 * 3..].copy_from_slice(&[11, 12, 13]);
    let result = bgra(&rgb, 3, count, &token).unwrap();
    assert_eq!(result.len(), count * 4);
    assert_eq!(&result[8191 * 4..], &[0, 0, 0, 255, 13, 12, 11, 255]);
    let mono = bgra(&rgb[..count], 1, count, &token).unwrap();
    assert_eq!(mono.len(), count * 4);
    assert_eq!(&mono[8192 * 4..], &[0, 0, 0, 255]);
}

#[test]
fn preview_uses_the_camera_flip_and_rejects_truncated_input() {
    let bytes = include_bytes!("../../tests/fixtures/grid.jpeg");
    let token = Cancellation::default();
    let unrotated = preview_jpeg(bytes, 0, &token).unwrap();
    let rotated = preview_jpeg(bytes, 5, &token).unwrap();
    assert_eq!(
        (rotated.width, rotated.height),
        (unrotated.height, unrotated.width)
    );
    assert_eq!(
        rotated.pixels,
        orientation::apply(unrotated, 8).unwrap().pixels
    );
    assert!(preview_jpeg(&bytes[..8], 0, &token).is_none());
}

#[test]
fn no_preview_for_other_formats_or_cancelled_requests() {
    let token = Cancellation::default();
    let grid = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grid.tiff");
    assert!(raw_preview(&grid, &token).is_none());
    token.cancel();
    assert!(raw_preview(Path::new("cancelled.nef"), &token).is_none());
}

#[test]
#[ignore = "requires the LibRaw runtime and ULTRAPXL_RAW_CORPUS directory"]
fn camera_corpus() {
    let dir = PathBuf::from(std::env::var_os("ULTRAPXL_RAW_CORPUS").unwrap());
    let compare_stock = std::env::var("ULTRAPXL_RAW_PARITY").as_deref() == Ok("1");
    let mut decoder = Decoder::default();
    let gpu = std::env::var_os("ULTRAPXL_RAW_GPU").is_some();
    decoder.set_raw_gpu(gpu);
    let (mut count, mut previews, mut accelerated) = (0, 0, 0);
    for entry in std::fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().path();
        if !file.is_file() || !camera_raw(&file) {
            continue;
        }
        let cancel = Cancellation::default();
        let pt = std::time::Instant::now();
        let preview = raw_preview(&file, &cancel).map(|p| (p.width, p.height));
        let preview_time = pt.elapsed();
        previews += usize::from(preview.is_some());
        let mut reservation = None;
        let t = std::time::Instant::now();
        let image = decoder
            .decode_while(&file, |size| reservation.replace(size).is_none(), &cancel)
            .unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        println!(
            "{} => {}x{} in {:?}, camera preview {preview:?} in {preview_time:?}",
            file.display(),
            image.width,
            image.height,
            t.elapsed(),
        );
        if gpu && decoder.last_backend() == "libraw-gpu" {
            accelerated += 1;
        } else {
            assert_eq!(decoder.last_backend(), "libraw");
        }
        assert_eq!(reservation, Some(image.pixels.len()));
        let pixels = image.pixels.as_chunks::<4>().0;
        assert!(pixels.iter().all(|pixel| pixel[3] == 255));
        assert!(pixels.iter().any(|pixel| pixel[0] > 0));
        if compare_stock {
            check_stock_pixels(&file, &image, &cancel);
            // Re-run the row workers. A shared histogram or output offset can
            // produce intermittent pixel differences even on the same file.
            let again = decoder.decode_while(&file, |_| true, &cancel).unwrap();
            assert_eq!((again.width, again.height), (image.width, image.height));
            assert!(
                again.pixels == image.pixels,
                "unstable RAW output for {file:?}"
            );
        }
        drop(image);
        assert!(
            decoder
                .decode_bounded(&file, 1)
                .unwrap_err()
                .contains("budget")
        );
        count += 1;
    }
    assert!(count > 0);
    if gpu {
        println!("Accelerated {accelerated} files with Direct3D 11");
        assert!(
            accelerated > 0,
            "expected at least one supported GPU development"
        );
    }
    println!("Developed {count} RAW files with {previews} embedded JPEG previews");
    if compare_stock {
        println!("Verified every pixel against stock LibRaw on {count} files");
    }
}

// Decode through the stock DLL even when the optional OpenMP build is present.
// Compare native bytes directly so a bug in the BGRA conversion cannot mask itself.
fn check_stock_pixels(path: &Path, image: &Image, cancel: &Cancellation) {
    let original = open(path, cancel, false)
        .unwrap()
        .and_then(|ctx| ctx.develop(false).ok().map(|(buffer, _)| buffer))
        .unwrap_or_else(|| panic!("Stock LibRaw could not develop {}", path.display()));
    let (width, height, channels) = original.bitmap().unwrap();
    assert_eq!((image.width, image.height), (width, height), "{path:?}");
    let source = original.bytes();
    assert_eq!(source.len(), width as usize * height as usize * channels);
    let pixels = image.pixels.as_chunks::<4>().0;
    for (i, (src, dst)) in source.chunks_exact(channels).zip(pixels).enumerate() {
        let expected = match *src {
            [r, g, b] => [b, g, r, 255],
            [value] => [value, value, value, 255],
            _ => unreachable!(),
        };
        assert_eq!(*dst, expected, "{path:?} at pixel {i}");
    }
}
