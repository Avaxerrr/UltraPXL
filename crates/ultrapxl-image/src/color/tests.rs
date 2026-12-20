use super::*;
use std::io::{Cursor, Read, Write};

#[test]
fn rgb_profiles_match_independent_reference_patches() {
    // LittleCMS relative colorimetric reference RGB 69,131,182. The
    // partially transparent second patch was tested as 181,155,110.
    for (profile, expected) in [
        (
            ColorProfile::new_display_p3(),
            [187, 133, 41, 255, 52, 77, 93, 128],
        ),
        (
            ColorProfile::new_adobe_rgb(),
            [185, 132, 0, 255, 54, 78, 96, 128],
        ),
    ] {
        let data = profile.encode().unwrap();
        let t = Transform::source(&data).unwrap().unwrap();
        let mut pixels = [182, 131, 69, 255, 55, 78, 91, 128];
        t.apply(&mut pixels, &Cancellation::default()).unwrap();
        for (i, (actual, reference)) in pixels.iter().zip(expected).enumerate() {
            assert!(actual.abs_diff(reference) <= u8::from(i % 4 != 3));
        }
    }
}

#[test]
fn identity_alpha_monitor_round_trip_and_cancellation() {
    let identity = ColorProfile::new_srgb().encode().unwrap();
    assert!(Transform::source(&identity).unwrap().is_none());
    assert!(Transform::monitor(&identity).unwrap().is_none());
    assert!(Transform::source(b"not an ICC profile").is_err());
    let profile = ColorProfile::new_display_p3().encode().unwrap();
    let monitor = Transform::monitor(&profile).unwrap().unwrap();
    let source = Transform::source(&profile).unwrap().unwrap();
    let cancel = Cancellation::default();
    let original = [182, 131, 69, 255, 0, 0, 0, 0].repeat(BLOCK + 1);
    let mut copy = original.clone();
    monitor.apply(&mut copy, &cancel).unwrap();
    assert_ne!(copy, original);
    source.apply(&mut copy, &cancel).unwrap();
    for (i, (&v, w)) in copy.iter().zip(original).enumerate() {
        assert!(v.abs_diff(w) <= u8::from(i % 8 < 3) * 2);
    }
    cancel.cancel();
    assert!(source.apply(&mut copy, &cancel).is_err());
    assert!(source.apply(&mut [0; 3], &Cancellation::default()).is_err());
}

fn segment(n: u8, count: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0xff, 0xe2];
    out.extend((payload.len() as u16 + 16).to_be_bytes());
    out.extend(b"ICC_PROFILE\0");
    out.extend([n, count]);
    out.extend(payload);
    out
}

fn extract(input: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    let mut reader = BufReader::with_capacity(31, Cursor::new(input));
    let result = embedded::read(&mut reader);
    let mut tail = vec![];
    reader.read_to_end(&mut tail).unwrap();
    assert_eq!(&tail, input);
    result
}

#[test]
fn jpeg_split_reverse_duplicate_and_missing_icc_segments() {
    let input = |a, b| {
        [
            vec![0xff, 0xd8],
            segment(a, 2, b"last"),
            segment(b, 2, b"first"),
            vec![0xff, 0xda],
        ]
        .concat()
    };
    assert_eq!(extract(&input(2, 1)).unwrap().unwrap(), b"firstlast");
    assert!(extract(&input(1, 1)).is_err());
    assert!(extract(&input(3, 1)).is_err());
    assert!(extract(&input(0, 2)).is_err());
    assert_eq!(extract(b"\xff\xd8\xff\xda").unwrap(), None);
}

fn png(profile: &[u8]) -> Vec<u8> {
    let mut compressed =
        flate2::write::ZlibEncoder::new(b"tag\0\0".to_vec(), flate2::Compression::fast());
    compressed.write_all(profile).unwrap();
    let data = compressed.finish().unwrap();
    let mut crc = flate2::Crc::new();
    crc.update(b"iCCP");
    crc.update(&data);
    [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        (data.len() as u32).to_be_bytes().to_vec(),
        b"iCCP".to_vec(),
        data,
        crc.sum().to_be_bytes().to_vec(),
    ]
    .concat()
}

#[test]
fn png_compressed_metadata_is_bounded_and_crc_checked() {
    let mut input = png(&[42; 512]);
    assert_eq!(extract(&input).unwrap().unwrap(), vec![42; 512]);
    *input.last_mut().unwrap() ^= 1;
    assert!(extract(&input).is_err());
    assert!(extract(&png(&vec![0; MAX_PROFILE + 1])).is_err());
}

#[test]
fn webp_padding_and_size_bounds() {
    let input = b"RIFF\x1a\0\0\0WEBPTEST\x01\0\0\0x\0ICCP\x04\0\0\0abcd";
    assert_eq!(extract(input).unwrap().unwrap(), b"abcd");
    assert!(extract(b"RIFF\x0c\0\0\0WEBPICCP\xff\xff\xff\xff").is_err());
}

#[test]
fn playback_and_poster_share_color_without_converting_the_canvas_twice() {
    let path = std::env::temp_dir().join(format!("ultrapxl-icc-{}.apng", std::process::id()));
    let mut info = ::png::Info::with_size(2, 1);
    info.color_type = ::png::ColorType::Rgba;
    info.icc_profile = Some(ColorProfile::new_display_p3().encode().unwrap().into());
    {
        let file = File::create_new(&path).unwrap();
        let mut encoder = ::png::Encoder::with_info(file, info).unwrap();
        encoder.set_animated(2, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[69, 131, 182, 255].repeat(2))
            .unwrap();
        writer.set_frame_dimension(1, 1).unwrap();
        writer.write_image_data(&[0, 0, 0, 0]).unwrap();
        writer.finish().unwrap();
    }
    let poster = crate::decode(&path).unwrap();
    let mut animation = crate::animation::Animation::open(&path).unwrap().unwrap();
    let first = animation.next_frame().unwrap().unwrap();
    let second = animation.next_frame().unwrap().unwrap();
    drop(animation);
    std::fs::remove_file(path).unwrap();
    assert_eq!(poster.pixels, first.image.pixels);
    assert_eq!(first.image.pixels, [187, 133, 41, 255].repeat(2));
    assert_eq!(second.image.pixels, [0, 0, 0, 0, 187, 133, 41, 255]);
}
