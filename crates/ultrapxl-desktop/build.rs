use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut resources = winresource::WindowsResource::new();
    // Stable group IDs used by the window and the installer. Keep the
    // application icon first for shortcuts and Explorer's executable view.
    for (id, name) in [(1, "UltraPXL"), (2, "Video"), (3, "Audio"), (4, "Project")] {
        let path = out.join(format!("{name}.ico"));
        fs::write(&path, icon(id))?;
        if id <= 3 {
            let mut pixels = Vec::new();
            for y in 0..40 {
                for x in 0..40 {
                    let mut color = pixel(id, x, y, 40);
                    for i in 0..3 {
                        color[i] = ((color[i] as u16 * color[3] as u16 + 127) / 255) as u8;
                    }
                    pixels.extend(color);
                }
            }
            fs::write(out.join(format!("{name}.bgra")), pixels)?;
        }
        resources.set_icon_with_id(
            path.to_str().expect("UTF-8 build output path"),
            &id.to_string(),
        );
    }
    resources
        .set("OriginalFilename", "UltraPXL.exe")
        .set("ProductName", "UltraPXL")
        .set("FileDescription", "UltraPXL")
        .compile()
}

// Draw each icon at its final size. Coordinates span -10..10.
// Use the same artwork for the title bar and Explorer resources.
type Color = [u8; 3];
fn blend(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| {
        (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0., 1.)).round() as u8
    })
}
fn disc(x: f32, y: f32, r: f32) -> bool {
    x * x + y * y <= r * r
}
fn triangle(x: f32, y: f32) -> bool {
    // A triangle with rounded vertices: three strips and three end caps.
    let y = y.abs();
    let u = x + 2.5;
    let t = ((7.4 * u + 4.65 * (4.65 - y)) / (7.4 * 7.4 + 4.65 * 4.65)).clamp(0., 1.);
    (u >= -1.2 && u * 4.65 + y * 7.4 <= 7.4 * 4.65 && y <= 4.65)
        || disc(u - 7.4 * t, y - 4.65 * (1. - t), 1.2)
}
fn music(x: f32, y: f32) -> bool {
    // Beam and stems share the same slant at their joins. Keep both
    // stems thick enough to survive the 16 px Explorer rendering.
    let beam = y + 5.6 + 0.21 * (x - 1.);
    if disc(
        ((x - 1.).abs() - 3.75).max(0.),
        ((beam - 1.5).abs() - 0.55).max(0.),
        0.95,
    ) {
        return true;
    }
    for (right, base) in [(-1.7, 4.15), (5.7, 2.6)] {
        let u = x - right;
        let v = y - base;
        if ((-2.0..=0.).contains(&u) && beam >= 1.4 && v <= 0.)
            || disc((u + 2.55) / 2.55, (v + 0.18 * u) / 2.05, 1.)
        {
            return true;
        }
    }
    false
}
fn sample(id: u8, x: f32, y: f32) -> Option<Color> {
    let radius = (x.abs() - 3.6).max(0.).powf(2.55) + (y.abs() - 3.6).max(0.).powf(2.55);
    if radius > 6.4f32.powf(2.55) {
        return None;
    }
    let (bright, mid, deep) = match id {
        2 => ([239, 120, 255], [136, 60, 246], [53, 31, 181]),
        3 => ([36, 246, 179], [0, 165, 161], [0, 63, 135]),
        4 => ([255, 210, 77], [255, 131, 34], [209, 47, 45]),
        _ => ([84, 225, 255], [19, 132, 255], [18, 44, 181]),
    };
    let light = (((x + 7.) * 0.72).powi(2) + (y + 10.).powi(2)).sqrt() / 21.;
    let mut color = blend(
        blend(bright, mid, light * 1.65),
        deep,
        (light - 0.44) * 1.42,
    );
    let edge = |level: f32| (level - 0.038 * (x - 7.).powi(2)) - y;
    if edge(1.5) > 0. {
        color = blend(color, [255; 3], 0.12);
    }
    if edge(6.) < 0. {
        color = blend(color, deep, 0.22);
    }
    let white = blend([255; 3], blend(bright, [255; 3], 0.72), (y + 1.) / 9.);
    match id {
        2 => {
            if triangle(x - 0.1, y - 1.45) {
                color = blend(color, [104, 239, 255], 0.72);
            }
            if triangle(x + 1.4, y + 0.65) {
                color = blend(color, [255, 200, 255], 0.56);
            }
            if triangle(x - 0.35, y + 0.38) {
                color = white;
            }
        }
        3 => {
            if music(x, y - 0.68) {
                color = blend(color, deep, 0.38);
            }
            if music(x, y) {
                color = blend([255; 3], [170, 255, 241], (y + 0.5) / 8.);
            }
        }
        4 => {
            let (u, v) = (
                (x - y) * std::f32::consts::FRAC_1_SQRT_2,
                (x + y) * std::f32::consts::FRAC_1_SQRT_2,
            );
            let (u, v) = (u, v - 0.3);
            if disc(
                ((x + 1.35).abs() - 3.2).max(0.),
                ((y - 1.35).abs() - 3.2).max(0.),
                2.1,
            ) {
                color = blend(color, [255, 241, 152], 0.52);
            }
            if (-5.1..=4.2).contains(&u) && v.abs() <= 2.05
                || (-7.3..-5.1).contains(&u) && v.abs() <= (u + 7.3) * 0.93
                || (u >= 5.15 && disc((u - 6.15).max(0.), (v.abs() - 0.82).max(0.), 1.23))
            {
                color = blend([255; 3], [255, 225, 168], (v + 0.3) / 3.);
            }
        }
        _ => {
            if disc(x - 4.5, y + 4.7, 1.83) {
                color = white;
            }
            let ridge = |offset: f32| ((offset * offset + 0.35).sqrt() - 0.58) * 1.31;
            if y > ridge(x - 4.4) - 0.8 {
                color = blend([144, 254, 255], [47, 143, 246], y / 8.);
            }
            if y > ridge(x + 2.35) - 4.3 {
                color = blend(white, [151, 233, 255], (y + 4.) / 12.);
            }
            if y > ridge(x + 2.35) - 4.3 && x + 2.35 > 0.18 * (y + 4.3) {
                color = blend([206, 247, 255], [52, 150, 255], (y + 3.) / 10.);
            }
            if y > 4.2 - 0.18 * x + 1.3 * (x * 0.3).sin() {
                color = blend([59, 227, 255], [23, 87, 231], (y - 1.) / 9.);
            }
            if y > 6.5 - 0.22 * x - 0.94 * (x * 0.32).sin() {
                color = blend([26, 115, 250], [29, 41, 175], (y + 0.4 * x - 4.) / 7.);
            }
        }
    }
    Some(color)
}

fn pixel(id: u8, x: usize, y: usize, size: usize) -> [u8; 4] {
    // Supersample using 4x4 subpixels. DIB icons store straight-alpha BGRA.
    let coord =
        |p: usize, s: usize| (p as f32 + (s as f32 + 0.5) / 4.0) * 20.0 / size as f32 - 10.0;
    let (mut r, mut g, mut b, mut count) = (0u16, 0u16, 0u16, 0u16);
    for dy in 0..4 {
        for dx in 0..4 {
            if let Some([red, green, blue]) = sample(id, coord(x, dx), coord(y, dy)) {
                r += u16::from(red);
                g += u16::from(green);
                b += u16::from(blue);
                count += 1;
            }
        }
    }
    if count == 0 {
        return [0; 4];
    }
    [
        (b / count) as u8,
        (g / count) as u8,
        (r / count) as u8,
        ((255 * count + 8) / 16) as u8,
    ]
}

fn icon(id: u8) -> Vec<u8> {
    const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
    let mut directory = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut data = Vec::new();
    for n in SIZES {
        let stride = n.div_ceil(32) * 4;
        let bytes = 40 + 4 * n * n + stride * n;
        let offset = 6 + 16 * SIZES.len() + data.len();
        // ICONDIR uses 0 for 256 pixels.
        directory.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        directory.extend((bytes as u32).to_le_bytes());
        directory.extend((offset as u32).to_le_bytes());

        // BITMAPINFOHEADER: combined height of bitmap and transparency mask.
        data.extend(40u32.to_le_bytes());
        data.extend((n as u32).to_le_bytes());
        data.extend((2 * n as u32).to_le_bytes());
        data.extend([1, 0, 32, 0]);
        data.extend([0; 24]);
        let mut mask = vec![0; stride * n];
        for row in 0..n {
            for x in 0..n {
                let bgra = pixel(id, x, n - 1 - row, n);
                data.extend(bgra);
                if bgra[3] == 0 {
                    mask[row * stride + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
        data.extend(mask);
    }
    directory.extend(data);
    directory
}
