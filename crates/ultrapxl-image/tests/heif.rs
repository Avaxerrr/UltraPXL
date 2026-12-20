//! Small synthetic ISO BMFF containers. Build real item associations so tests
//! exercise payload selection and bounds through the public decoder.
use flate2::{
    Compression,
    write::{DeflateEncoder, ZlibEncoder},
};
use std::{
    fs,
    io::Write,
    sync::atomic::{AtomicUsize, Ordering},
};
use ultrapxl_image::{Decoder, Image};

fn atom(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = ((data.len() + 8) as u32).to_be_bytes().to_vec();
    bytes.extend(kind);
    bytes.extend(data);
    bytes
}

fn package(profile: Option<&[u8; 4]>, mut props: Vec<Vec<u8>>, data: &[u8]) -> Vec<u8> {
    let mut bytes = atom(
        b"ftyp",
        if profile.is_some() {
            b"mif1\0\0\0\0mif1"
        } else {
            b"jpeg\0\0\0\0mif1"
        },
    );
    // Put mdat first, including an unrelated item, to catch decoder guesses
    // based on the first JPEG signature or the location of the metadata.
    bytes.extend(atom(b"mdat", b"\xff\xd8\xffthumbnail"));
    let offset = (bytes.len() + 8) as u32;
    bytes.extend(atom(b"mdat", data));
    let mut meta = vec![0; 4];
    meta.extend(atom(
        b"hdlr",
        b"\0\0\0\0\0\0\0\0pict\0\0\0\0\0\0\0\0\0\0\0\0\0",
    ));
    meta.extend(atom(b"pitm", b"\0\0\0\0\0\x01"));
    let mut location = b"\0\0\0\0\x44\0\0\x01\0\x01\0\0\0\x01".to_vec();
    location.extend(offset.to_be_bytes());
    location.extend((data.len() as u32).to_be_bytes());
    meta.extend(atom(b"iloc", &location));
    let mut info = b"\0\0\0\0\0\x01".to_vec();
    let mut entry = b"\x02\0\0\0\0\x01\0\0".to_vec();
    entry.extend(if profile.is_some() { b"unci" } else { b"jpeg" });
    entry.push(0);
    info.extend(atom(b"infe", &entry));
    meta.extend(atom(b"iinf", &info));
    if let Some(code) = profile
        && code != b"gene"
    {
        let mut config = vec![1, 0, 0, 0];
        config.extend(code);
        props.push(atom(b"uncC", &config));
    }
    props.push(atom(b"ispe", b"\0\0\0\0\0\0\0\x03\0\0\0\x02"));
    let mut assoc = b"\0\0\0\0\0\0\0\x01\0\x01".to_vec();
    assoc.push(props.len() as u8);
    assoc.extend((1..=props.len() as u8).map(|i| 0x80 | i));
    let mut properties = atom(b"ipco", &props.concat());
    properties.extend(atom(b"ipma", &assoc));
    meta.extend(atom(b"iprp", &properties));
    bytes.extend(atom(b"meta", &meta));
    bytes
}

fn decode(bytes: &[u8], limit: usize) -> Result<Image, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "ultrapxl-heif-{}-{}.heif",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, bytes).unwrap();
    let result = Decoder::default().decode_bounded(&path, limit);
    fs::remove_file(path).unwrap();
    result
}

#[test]
fn jpeg_item_uses_primary_extent_and_validates_dimensions() {
    let jpeg = include_bytes!("fixtures/grid.jpeg");
    let mut data = package(None, vec![], jpeg);
    let frame = decode(&data, 24).unwrap();
    assert_eq!((frame.width, frame.height), (3, 2));
    assert!(frame.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    assert!(decode(&data, 23).unwrap_err().contains("budget"));
    let size = data.windows(4).position(|s| s == b"ispe").unwrap();
    data[size + 11] = 4;
    assert!(decode(&data, 32).is_err());
}

#[test]
fn short_profiles_are_premultiplied_mirrored_and_rotated() {
    let bytes = [200, 100, 50, 128].repeat(6);
    let abgr = [128, 50, 100, 200].repeat(6);
    for (code, raw) in [(b"rgba", bytes), (b"abgr", abgr)] {
        let out = decode(&package(Some(code), vec![], &raw), 24).unwrap();
        assert_eq!(out.pixels, [25, 50, 100, 128].repeat(6));
    }
    let rgb: Vec<u8> = (1..=6).flat_map(|i| [i, 0, 0]).collect();
    let props = vec![atom(b"irot", &[1]), atom(b"imir", &[1])];
    let out = decode(&package(Some(b"rgb3"), props, &rgb), 24).unwrap();
    assert_eq!((out.width, out.height), (2, 3));
    assert_eq!(
        out.pixels
            .iter()
            .skip(2)
            .step_by(4)
            .copied()
            .collect::<Vec<_>>(),
        [6, 3, 5, 2, 4, 1]
    );
}

#[test]
fn compressed_payload_requires_exact_length_and_valid_end_of_stream() {
    let pack = |pixels: &[u8]| {
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
        zlib.write_all(pixels).unwrap();
        zlib.finish().unwrap()
    };
    let wrap = |body: &[u8]| {
        package(
            Some(b"rgba"),
            vec![atom(b"cmpC", b"\0\0\0\0zlib\x02")],
            body,
        )
    };
    let raw = [7, 8, 9, 255].repeat(6);
    let zlib = pack(&raw);
    let valid = wrap(&zlib);
    assert_eq!(decode(&valid, 24).unwrap().pixels, [9, 8, 7, 255].repeat(6));
    assert!(decode(&valid, 23).unwrap_err().contains("budget"));
    assert!(decode(&wrap(&pack(&raw[..23])), 24).is_err());
    assert!(decode(&wrap(&pack(&[0; 25])), 24).is_err());
    assert!(decode(&wrap(&zlib[..zlib.len() - 1]), 24).is_err());
    let mut extra = zlib;
    extra.push(0);
    assert!(decode(&wrap(&extra), 24).is_err());

    let mut deflate = DeflateEncoder::new(Vec::new(), Compression::fast());
    deflate.write_all(&raw).unwrap();
    let wrapped = package(
        Some(b"rgba"),
        vec![atom(b"cmpC", b"\0\0\0\0defl\0")],
        &deflate.finish().unwrap(),
    );
    assert_eq!(
        decode(&wrapped, 24).unwrap().pixels,
        [9, 8, 7, 255].repeat(6)
    );
}

#[test]
fn unsupported_and_incomplete_layouts_are_refused() {
    for input in [
        package(Some(b"rgba"), vec![], &[0; 23]),
        package(Some(b"rgba"), vec![], &[0; 25]),
        package(Some(b"xxxx"), vec![], &[0; 24]),
        package(Some(b"rgba"), vec![atom(b"junk", &[])], &[0; 24]),
        package(
            Some(b"rgba"),
            vec![atom(b"cmpC", b"\0\0\0\0junk\0")],
            &[0; 24],
        ),
    ] {
        assert!(decode(&input, 24).is_err());
    }
}

#[test]
fn planar_tile_and_row_streams_preserve_channels_and_check_the_index() {
    for mode in [2, 3] {
        // A 3x2 RGB image. In tile mode each 3x1 tile has three planes.
        // In row mode two streams divide the full set of three planes.
        let mut config = b"\0\0\0\0gene\0\0\0\x03".to_vec();
        for i in 0..3 {
            config.extend([0, i, 7, 0, 0]);
        }
        config.extend([0; 24]);
        if mode == 2 {
            *config.last_mut().unwrap() = 1;
        }
        let data = if mode == 2 {
            [1, 2, 3, 10, 20, 30, 0, 0, 0, 4, 5, 6, 40, 50, 60, 0, 0, 0]
        } else {
            [1, 2, 3, 4, 5, 6, 10, 20, 30, 40, 50, 60, 0, 0, 0, 0, 0, 0]
        };
        let mut payload = Vec::new();
        let mut sizes = vec![0, 0, 0, 0, 0, 0, 0, 0, 2];
        for raw in data.as_chunks::<9>().0 {
            let mut stream = ZlibEncoder::new(Vec::new(), Compression::fast());
            stream.write_all(raw).unwrap();
            let encoded = stream.finish().unwrap();
            sizes.push(encoded.len() as u8);
            payload.extend(encoded);
        }
        let build = |index: &[u8]| {
            let mut compression = b"\0\0\0\0zlib".to_vec();
            compression.push(mode);
            package(
                Some(b"gene"),
                vec![
                    atom(b"cmpd", b"\0\0\0\x03\0\x04\0\x05\0\x06"),
                    atom(b"uncC", &config),
                    atom(b"cmpC", &compression),
                    atom(b"icef", index),
                ],
                &payload,
            )
        };
        let frame = decode(&build(&sizes), 24).unwrap();
        let expected: Vec<u8> = (1..=6).flat_map(|i| [0, 10 * i, i, 255]).collect();
        assert_eq!(frame.pixels, expected);
        sizes[9] -= 1;
        assert!(decode(&build(&sizes), 24).is_err());
    }
}
