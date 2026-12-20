use super::*;
use crate::Decoder;
use std::path::PathBuf;

#[test]
fn camera_rgb_and_monochrome_are_opaque_bgra() {
    let token = Cancellation::default();
    let mut result = Image::blank(2, 1).unwrap();
    write_bgra(&mut result, &[7, 8, 9, 42, 66, 77], 3, &token).unwrap();
    assert_eq!(result.pixels, [9, 8, 7, 255, 77, 66, 42, 255]);
    write_bgra(&mut result, &[7, 8], 1, &token).unwrap();
    assert_eq!(result.pixels, [7, 7, 7, 255, 8, 8, 8, 255]);
    assert!(write_bgra(&mut result, &[1; 5], 3, &token).is_err());
    assert!(write_bgra(&mut result, &[1; 8], 4, &token).is_err());
    token.cancel();
    assert!(write_bgra(&mut result, &[0; 6], 3, &token).is_err());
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
    let mut decoder = Decoder::default();
    let (mut count, mut previews) = (0, 0);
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
        assert_eq!(decoder.last_backend(), "libraw");
        assert_eq!(reservation, Some(image.pixels.len()));
        let pixels = image.pixels.as_chunks::<4>().0;
        assert!(pixels.iter().all(|pixel| pixel[3] == 255));
        assert!(pixels.iter().any(|pixel| pixel[0] > 0));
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
    println!("Developed {count} RAW files with {previews} embedded JPEG previews");
}
