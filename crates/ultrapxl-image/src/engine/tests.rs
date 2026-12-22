use super::*;
use std::path::PathBuf;

#[test]
fn thumbnail_fallback_respects_cancellation_budget_and_small_image_dimensions() {
    let mut decoder = Decoder::default();
    let cancel = Cancellation::default();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grid.jpeg");
    let len = path.metadata().unwrap().len();
    assert!(
        decoder
            .decode_for_thumbnail(&path, len, 1, &cancel)
            .is_none()
    );
    let frame = decoder
        .decode_for_thumbnail(&path, len, 1024, &cancel)
        .unwrap();
    assert_eq!((frame.width, frame.height), (3, 2));
    cancel.cancel();
    assert!(
        decoder
            .decode_for_thumbnail(&path, len, 1024, &cancel)
            .is_none()
    );
}

#[test]
fn fallback_shares_one_reservation_and_cannot_change_shape() {
    let mut calls = 0;
    let cancel = Cancellation::default();
    let mut r = Request {
        cancel: &cancel,
        admit: Some(|n| {
            calls += 1;
            n == 24
        }),
        reserved: None,
    };
    r.reserve(3, 2).unwrap();
    assert!(r.allocate(3, 2).is_ok());
    assert!(r.allocate(2, 3).is_err());
    assert!(r.allocate(4, 2).is_err());
    cancel.cancel();
    assert!(r.allocate(3, 2).is_err());
    assert_eq!(calls, 1);
}

#[test]
fn extended_rasters_still_obey_preload_and_codec_limits() {
    let cancel = Cancellation::default();
    let mut seen = None;
    let mut r = Request {
        cancel: &cancel,
        admit: Some(|n| {
            seen = Some(n);
            false
        }),
        reserved: None,
    };
    assert!(r.reserve(12288, 12288).unwrap_err().contains("512 MiB"));
    assert!(
        r.allocate_raster(12288, 12288)
            .unwrap_err()
            .contains("budget")
    );
    assert_eq!(seen, Some(576 << 20));
}

fn reference(path: &Path, wic: &wic::Context) -> Result<Image, String> {
    let mut reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    // Compare both decoders in the viewer's working space. The independent
    // patch references in color/tests.rs check the actual color conversion.
    let color = crate::color::embedded(&mut reader);
    let tag = orientation::read(&mut reader).unwrap_or(1);
    let mut file = reader.into_inner();
    file.rewind().map_err(|e| e.to_string())?;
    let mut image = wic.decode(
        &file,
        tag,
        &mut Request {
            cancel: &Cancellation::default(),
            admit: Some(|_| true),
            reserved: None,
        },
    )?;
    if let Some(transform) = color {
        transform.apply(&mut image.pixels, &Cancellation::default())?;
    }
    Ok(image)
}

fn compare_with_wic(dir: PathBuf) {
    let mut engine = Decoder::default();
    let wic = wic::Context::new().unwrap();
    let mut counts = std::collections::BTreeMap::new();
    for file in std::fs::read_dir(dir).unwrap() {
        let file = file.unwrap();
        let path = file.path();
        if !file.file_type().unwrap().is_file()
            || !crate::supported(&path)
            || !matches!(
                path.extension().unwrap().to_ascii_lowercase().to_str(),
                Some(
                    "jpg"
                        | "jpeg"
                        | "jpe"
                        | "jfif"
                        | "png"
                        | "tif"
                        | "tiff"
                        | "ico"
                        | "gif"
                        | "bmp"
                        | "apng"
                )
            )
        {
            continue;
        }
        let original = reference(&path, &wic).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let mut calls = 0;
        let result = engine
            .decode_if(&path, |size| {
                calls += 1;
                size == original.pixels.len()
            })
            .unwrap_or_else(|e| panic!("{path:?}: {e}"));
        assert_eq!(calls, 1);
        assert_eq!(
            (result.width, result.height),
            (original.width, original.height),
            "{path:?}"
        );
        assert!(
            result.pixels == original.pixels,
            "Decoded pixels differ for {path:?}"
        );
        *counts.entry(engine.last_backend()).or_insert(0usize) += 1;
    }
    assert!(!counts.is_empty(), "No comparable images");
    eprintln!("Verified {counts:?}");
}

#[test]
fn fixture_pixels_match_wic() {
    compare_with_wic(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"));
}

/// Opt in with a folder of known-good local photos. This deliberately
/// holds two full frames during each comparison.
#[test]
#[ignore = "requires ULTRAPXL_PARITY_DIR with a local image corpus"]
fn corpus_pixels_match_wic() {
    compare_with_wic(std::env::var_os("ULTRAPXL_PARITY_DIR").unwrap().into());
}

#[test]
fn ordinary_display_uses_the_original_bgra_layout() {
    let mut decoder = Decoder::default();
    for file in
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")).unwrap()
    {
        let path = file.unwrap().path();
        if !crate::supported(&path) {
            continue;
        }
        let full = crate::decode(&path).unwrap();
        let frame = decoder
            .decode_for_display(&path, |n| n == full.pixels.len(), &Cancellation::default())
            .unwrap();
        assert_eq!(frame.as_bgra().unwrap(), full.pixels);
        assert_eq!(frame.storage_len(), frame.bgra_len());
    }
}

/// Compare display storage to the established BGRA decoder without allocating
/// another full-size expanded copy of the compact frame.
#[test]
#[ignore = "requires ULTRAPXL_LARGE_DIR containing large, opaque raster images"]
fn large_display_pixels_match_full_decode() {
    let mut decoder = Decoder::default();
    let mut packed = 0;
    let dir = std::env::var_os("ULTRAPXL_LARGE_DIR").unwrap();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !crate::supported(&path) {
            continue;
        }
        let cancel = Cancellation::default();
        let mut charge = None;
        let frame = decoder
            .decode_for_display(&path, |n| charge.replace(n).is_none(), &cancel)
            .unwrap();
        assert_eq!(charge, Some(frame.bgra_len()));
        let full = decoder.decode_bounded(&path, frame.bgra_len()).unwrap();
        assert_eq!((frame.width, frame.height), (full.width, full.height));
        let pitch = frame.width as usize * 4;
        let mut band = vec![0; pitch * 32];
        for (i, src) in full.pixels.chunks(band.len()).enumerate() {
            let dest = &mut band[..src.len()];
            frame.copy_region(0, (i * 32) as u32, frame.width, dest);
            assert!(src == dest, "{path:?} differs at band {i}");
        }
        eprintln!(
            "{path:?}: {} / {} bytes",
            frame.storage_len(),
            frame.bgra_len()
        );
        if frame.storage_len() < frame.bgra_len() {
            packed += 1;
            assert!(
                decoder
                    .decode_for_display(&path, |n| n <= frame.storage_len(), &cancel)
                    .unwrap_err()
                    .contains("budget")
            );
        }
    }
    assert!(packed > 0, "no compact images found");
}
