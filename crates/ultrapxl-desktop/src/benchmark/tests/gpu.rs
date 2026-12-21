//! Read the completed flip buffer while it still belongs to the renderer.
use super::*;

fn capture(surface: &Surface, renderer: &mut Renderer, v: &Viewer) -> Result<PaintProfile> {
    let mut p = PaintProfile::start(Instant::now(), false);
    p.capture = Some(Vec::new());
    renderer.paint_profiled(
        windows::Win32::Foundation::HWND(surface.hwnd),
        v.scale * 96.,
        &v.model(),
        &v.view,
        v.displayed(),
        Some(&mut p),
    )?;
    Ok(p)
}

#[test]
fn flip_actual_pixels_survive_rotation_resize_and_dpi_changes() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.open(fixtures().join("grid.bmp"));
    wait_for_frame(&mut v)?;
    v.view.actual();
    for (i, dpi) in [96, 120, 144, 192].into_iter().enumerate() {
        for turn in 0..4 {
            let (w, h) = (240 + 12 * i + 2 * turn, 180 + 12 * i + 4 * turn);
            v.resize(w as i32, h as i32, dpi, false);
            let p = capture(&surface, &mut renderer, &v)?;
            let (_, photo) = v.photo.as_ref().unwrap();
            if p.backend != "flip" {
                assert_eq!((i, turn), (0, 0));
                eprintln!("No hardware flip chain available. Skipping GPU readback.");
                return Ok(());
            }
            assert_eq!(p.upload, if i + turn == 0 { "create" } else { "none" });
            let pixels = p.capture.unwrap();
            assert_eq!(pixels.len(), w * h * 4);
            for (n, src) in photo
                .image
                .as_bgra()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
            {
                let (x, y) = (n % 3, n / 3);
                let (x, y) = match turn {
                    0 => (x, y),
                    1 => (1 - y, x),
                    2 => (2 - x, 1 - y),
                    _ => (y, 2 - x),
                };
                let offset = ((h / 2 - 1 + y) * w + w / 2 - 1 + x) * 4;
                assert_eq!(
                    &pixels[offset..offset + 3],
                    &src[..3],
                    "DPI {dpi} turn {turn} pixel {n}"
                );
            }
            v.view.rotate(true);
        }
    }
    // An identical-size replacement must update the texture, including
    // premultiplied alpha. The PNG starts with BGRA (25, 50, 127, 128).
    v.open(fixtures().join("grid.png"));
    wait_for_frame(&mut v)?;
    v.resize(240, 180, 96, false);
    let p = capture(&surface, &mut renderer, &v)?;
    assert_eq!(p.upload, "reuse");
    let bytes = p.capture.unwrap();
    let start = (89 * 240 + 119) * 4;
    // Dark background BGRA (25, 23, 22, 255). Allow one unit of blend rounding.
    for (value, expected) in bytes[start..start + 3].iter().zip([37, 61, 138]) {
        assert!(value.abs_diff(expected) <= 1);
    }
    Ok(())
}

#[test]
fn large_textures_replace_cleanly_and_pan_to_the_last_pixel() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(256, 256, 96, false);
    for color in [[20, 40, 90, 255], [90, 128, 10, 255]] {
        v.open(fixtures().join("grid.bmp"));
        wait_for_frame(&mut v)?;
        // Synthesize two 16 MiB images in memory, leaving the fixture untouched.
        let image = &mut std::sync::Arc::get_mut(&mut v.photo.as_mut().unwrap().1)
            .unwrap()
            .image;
        let mut pixels = color.repeat(2048 * 2048);
        let corner = [0, color[0], 200, 255];
        pixels
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&corner);
        *image = ultrapxl_image::Image {
            width: 2048,
            height: 2048,
            pixels,
        }
        .into();
        v.view.set_image(2048, 2048);
        let fit = capture(&surface, &mut renderer, &v)?;
        if fit.backend != "flip" {
            eprintln!("No hardware flip chain available. Skipping large texture readback.");
            return Ok(());
        }
        assert_eq!(fit.upload, "create");
        let center = (128 * 256 + 128) * 4;
        assert_eq!(&fit.capture.unwrap()[center..center + 3], &color[..3]);
        v.view.actual();
        v.view.pan(-4096., -4096.);
        let p = capture(&surface, &mut renderer, &v)?;
        assert_eq!(p.upload, "none");
        assert_eq!(
            &p.capture.unwrap().last_chunk::<4>().unwrap()[..3],
            &corner[..3]
        );
    }
    Ok(())
}

#[test]
fn animated_frames_upload_and_keep_the_current_view() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(240, 180, 96, false);
    for ext in ["apng", "gif", "webp"] {
        v.open(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../ultrapxl-image/src/animation/fixtures/slide.{ext}"
        )));
        wait_for_frame(&mut v)?;
        v.view.actual();
        let mut now = Instant::now();
        let limit = now + Duration::from_secs(4);
        for expected in [[0u8, 0, 255], [255, 0, 0]] {
            while !v.tick(now).0 {
                assert!(Instant::now() < limit);
                std::thread::yield_now();
            }
            let mut frame = capture(&surface, &mut renderer, &v)?;
            if frame.backend != "flip" {
                return Ok(());
            }
            let bytes = frame.capture.take().unwrap();
            let i = (90 * 240 + 119) * 4;
            assert_eq!(bytes[i..i + 3], expected, "{ext}");
            assert!(!v.view.is_fit());
            now += Duration::from_secs(1);
        }
    }
    Ok(())
}

#[test]
fn checkerboard_stays_inside_the_image_and_does_not_reupload() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(240, 180, 96, false);
    v.open(fixtures().join("grid.png"));
    wait_for_frame(&mut v)?;
    let before = capture(&surface, &mut renderer, &v)?;
    if before.backend != "flip" {
        return Ok(());
    }
    let a = before.capture.unwrap();
    v.set_grid(true);
    let after = capture(&surface, &mut renderer, &v)?;
    assert_eq!(after.upload, "none");
    let b = after.capture.unwrap();
    let i = (89 * 240 + 119) * 4;
    assert_ne!(&a[i..i + 3], &b[i..i + 3]);
    assert_eq!(&a[..i], &b[..i]);
    assert_eq!(&a[i - 4..i], &b[i - 4..i]);
    Ok(())
}

#[test]
fn tiled_and_single_texture_match_at_seams_and_rotated_corners() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(318, 216, 120, false);
    v.open(fixtures().join("grid.bmp"));
    wait_for_frame(&mut v)?;
    let image = &mut std::sync::Arc::get_mut(&mut v.photo.as_mut().unwrap().1)
        .unwrap()
        .image;
    let mut pixels = [30u8, 50, 100, 128].repeat(4100 * 2090);
    for y in 0..2090 {
        for x in [0, 1, 2047, 2048, 2049, 4095, 4096, 4099] {
            let start = (y * 4100 + x) * 4;
            pixels[start..start + 4].copy_from_slice(&[y as u8, x as u8, 80, 255]);
        }
    }
    *image = ultrapxl_image::Image {
        width: 4100,
        height: 2090,
        pixels,
    }
    .into();
    v.view.set_image(4100, 2090);
    v.view.actual();
    for _ in 0..4 {
        for &(x, y) in &[(0., 0.), (6000., 6000.), (-6000., -6000.)] {
            v.view.pan(x, y);
            renderer.force_tiles = false;
            let p = capture(&surface, &mut renderer, &v)?;
            if p.backend != "flip" {
                return Ok(());
            }
            renderer.force_tiles = true;
            let tiled = capture(&surface, &mut renderer, &v)?;
            assert_eq!(tiled.upload, "tiles");
            let a = p.capture.unwrap();
            let b = tiled.capture.unwrap();
            assert_eq!(
                a.iter().zip(&b).position(|(x, y)| x != y),
                None,
                "turn {}, pan {x},{y}",
                v.view.turns()
            );
        }
        v.view.rotate(true);
    }
    Ok(())
}

#[test]
fn panorama_keeps_both_ends_and_center_seam_at_actual_size() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(256, 192, 120, false);
    v.open(fixtures().join("grid.bmp"));
    wait_for_frame(&mut v)?;
    let image = &mut std::sync::Arc::get_mut(&mut v.photo.as_mut().unwrap().1)
        .unwrap()
        .image;
    let row: Vec<u8> = (0..32768u32)
        .flat_map(|x| [x as u8, (x >> 8) as u8, 90, 255])
        .collect();
    *image = ultrapxl_image::Image {
        width: 32768,
        height: 192,
        pixels: row.repeat(192),
    }
    .into();
    v.view.set_image(32768, 192);
    v.view.actual();
    for (dx, first) in [(0., 16256), (40000., 0), (-40000., 32512)] {
        v.view.pan(dx, 0.);
        let p = capture(&surface, &mut renderer, &v)?;
        if p.backend != "flip" {
            return Ok(());
        }
        assert_eq!(p.upload, "tiles");
        let pixels = p.capture.unwrap();
        let start = 256 * 96 * 4;
        for i in 0..256 {
            let offset = start + i * 4;
            assert_eq!(
                &pixels[offset..offset + 3],
                &row[(first + i) * 4..(first + i) * 4 + 3],
                "column {}",
                first + i
            );
        }
    }
    Ok(())
}

#[test]
fn display_profile_only_affects_pixels_sent_to_the_monitor() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(300, 200, 96, false);
    v.open(fixtures().join("grid.bmp"));
    wait_for_frame(&mut v)?;
    v.view.actual();
    let original = v.displayed().unwrap().1.image.as_bgra().unwrap().to_vec();
    let before = capture(&surface, &mut renderer, &v)?;
    if before.backend != "flip" {
        return Ok(());
    }
    let data = moxcms::ColorProfile::new_display_p3().encode().unwrap();
    renderer.display.transform = ultrapxl_image::color::Transform::monitor(&data)?;
    renderer.invalidate_pixels();
    let converted = capture(&surface, &mut renderer, &v)?;
    assert_eq!(converted.upload, "tiles");
    assert_ne!(
        before.capture.as_ref().unwrap(),
        converted.capture.as_ref().unwrap()
    );
    assert_eq!(v.displayed().unwrap().1.image.as_bgra().unwrap(), original);
    renderer.display.transform = None;
    renderer.invalidate_pixels();
    let restored = capture(&surface, &mut renderer, &v)?;
    assert!(before.capture == restored.capture);
    Ok(())
}

#[test]
fn packed_tiles_match_bgra_at_seams_with_and_without_display_conversion() -> Result<()> {
    let surface = Surface::new(false)?;
    let mut renderer = Renderer::new()?;
    let mut v = Viewer::new(surface.hwnd, true);
    v.fullscreen = true;
    v.chrome = false;
    v.resize(318, 216, 120, false);
    v.open(fixtures().join("grid.bmp"));
    wait_for_frame(&mut v)?;
    fn swap_frame(v: &mut Viewer, other: &mut ultrapxl_image::Frame, renderer: &mut Renderer) {
        let photo = std::sync::Arc::get_mut(&mut v.photo.as_mut().unwrap().1).unwrap();
        std::mem::swap(other, &mut photo.image);
        renderer.invalidate_pixels();
    }
    let (width, height) = (2050, 258);
    let bgr: Vec<_> = (0..width * height)
        .flat_map(|i| [i as u8, (i / width) as u8, !(i as u8)])
        .collect();
    let pixels = bgr
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|&[b, g, r]| [b, g, r, 255])
        .collect();
    std::sync::Arc::get_mut(&mut v.photo.as_mut().unwrap().1)
        .unwrap()
        .image = ultrapxl_image::Image {
        width,
        height,
        pixels,
    }
    .into();
    let mut other = ultrapxl_image::Frame::from_bgr(width, height, bgr).unwrap();
    v.view.set_image(width, height);
    v.view.actual();
    let data = moxcms::ColorProfile::new_display_p3().encode().unwrap();
    for profile in [None, ultrapxl_image::color::Transform::monitor(&data)?] {
        renderer.display.transform = profile;
        for _ in 0..4 {
            for shift in [0., 6000., -6000.] {
                v.view.pan(shift, shift);
                let plain = capture(&surface, &mut renderer, &v)?;
                if plain.backend != "flip" {
                    return Ok(());
                }
                swap_frame(&mut v, &mut other, &mut renderer);
                let packed = capture(&surface, &mut renderer, &v)?;
                assert_eq!(packed.upload, "tiles");
                assert!(
                    plain.capture == packed.capture,
                    "turn {}, pan {shift}",
                    v.view.turns()
                );
                swap_frame(&mut v, &mut other, &mut renderer);
            }
            v.view.rotate(true);
        }
    }
    Ok(())
}
