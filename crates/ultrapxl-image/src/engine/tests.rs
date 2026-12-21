use super::*;
use std::path::PathBuf;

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
