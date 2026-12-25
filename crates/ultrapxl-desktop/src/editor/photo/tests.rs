use super::*;
use crate::editor::{Mark as Annotation, worker::Scratch};
use std::fs;
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ultrapxl-image/tests/fixtures/grid.png")
}
#[test]
fn edit_is_source_based_and_protects_existing_media() {
    let src = fixture();
    let before = fs::read(&src).unwrap();
    let job = Job::default();
    let mut r = Recipe::default();
    assert_eq!(info(&src, &r).unwrap(), (3, 2));
    assert!(export(&src, &r, &src, &job).is_err());
    r.edits.crop = Some([0, 0, 2, 2]);
    r.edits.width = 80;
    r.edits.brightness = 10;
    r.edits.marks.push(Annotation {
        tool: "arrow".into(),
        points: vec![[0., 0.], [1., 1.]],
        color: [0, 30, 255],
        size: 1,
        ..Default::default()
    });
    assert!(describe(&src, &r, None).unwrap().contains("80 × 80"));
    assert!(
        describe(&src, &r, Some(1536))
            .unwrap()
            .ends_with("1.5 KiB in test export")
    );
    let sample = preview(&src, &r, 40, &job).unwrap();
    assert_eq!((sample.width, sample.height), (40, 40));
    for format in ["jpg", "png", "webp", "bmp", "tif"] {
        r.output.format = format.into();
        let tmp = Scratch::new(&std::env::temp_dir(), format).unwrap();
        export(&src, &r, &tmp.path, &job).unwrap();
        let image = ultrapxl_image::decode(&tmp.path).unwrap();
        assert_eq!((image.width, image.height), (80, 80));
    }
    assert_eq!(fs::read(src).unwrap(), before);
}

#[test]
fn lossless_and_cancel_refuse_unsupported_output() {
    let src = fixture();
    let job = Job::default();
    let mut r = Recipe::default();
    r.output.mode = "lossless".into();
    for fmt in ["jpg", "avif"] {
        r.output.format = fmt.into();
        assert!(describe(&src, &r, None).is_err());
    }
    job.cancel();
    let tmp = Scratch::new(&std::env::temp_dir(), "png").unwrap();
    assert!(export(&src, &Recipe::default(), &tmp.path, &job).is_err());
    assert!(!tmp.path.exists());
}

#[test]
#[ignore = "requires optional FFmpeg editing runtime"]
fn optional_photo_encoders_round_trip() {
    let src = fixture();
    let mut r = Recipe::default();
    let job = Job::default();
    r.edits.width = 128;
    r.edits.height = 96;
    r.output.alpha = false;
    r.output.mode = "high".into();
    for fmt in ["avif", "jxl", "webp"] {
        r.output.format = fmt.into();
        let tmp = Scratch::new(&std::env::temp_dir(), fmt).unwrap();
        export(&src, &r, &tmp.path, &job).unwrap();
        let image = ultrapxl_image::decode(&tmp.path).unwrap();
        assert_eq!((image.width, image.height), (128, 96));
        let preview = preview(&tmp.path, &Recipe::default(), 1440, &job).unwrap();
        assert_eq!((preview.width, preview.height), (128, 96));
    }
}

#[test]
fn aligned_jpeg_crop_uses_coefficients_but_quality_changes_reencode() {
    let job = Job::default();
    let mut r = Recipe::default();
    r.edits.width = 96;
    r.edits.height = 80;
    r.output.format = "jpg".into();
    r.output.progressive = true;
    r.output.chroma = "420".into();
    let source = Scratch::new(&std::env::temp_dir(), "jpg").unwrap();
    export(&fixture(), &r, &source.path, &job).unwrap();
    let mut crop = Recipe::default();
    crop.output.format = "jpg".into();
    crop.edits.crop = Some([16, 16, 48, 32]);
    crop.edits.turns = 1;
    assert!(
        describe(&source.path, &crop, None)
            .unwrap()
            .contains("coefficients")
    );
    let dest = Scratch::new(&std::env::temp_dir(), "jpg").unwrap();
    export(&source.path, &crop, &dest.path, &job).unwrap();
    let result = ultrapxl_image::decode(&dest.path).unwrap();
    assert_eq!((result.width, result.height), (32, 48));
    crop.output.quality = 75;
    assert!(
        describe(&source.path, &crop, None)
            .unwrap()
            .contains("Lossy")
    );
    crop.edits.crop = Some([1, 16, 48, 32]);
    crop.output.mode = "lossless".into();
    assert!(describe(&source.path, &crop, None).is_err());
}
