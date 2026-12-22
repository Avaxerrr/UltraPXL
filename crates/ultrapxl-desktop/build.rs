use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("UltraPXL.ico");
    fs::write(&path, icon())?;
    winresource::WindowsResource::new()
        .set("OriginalFilename", "UltraPXL.exe")
        .set("ProductName", "UltraPXL")
        .set("FileDescription", "UltraPXL")
        .set_icon(path.to_str().expect("UTF-8 build output path"))
        .compile()
}

// Match the 20-DIP landscape in ui/icons.rs. Render each size independently
// for taskbars, captions, and Explorer without resampling an existing icon.
fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    let dx = (x.abs() - 5.0).max(0.0);
    let dy = (y.abs() - 5.0).max(0.0);
    if dx * dx + dy * dy > 25.0 {
        None
    } else if (x - 4.5).powi(2) + (y + 4.5).powi(2) <= 1.8 * 1.8 {
        Some([199, 243, 255])
    } else if y <= 5.0
        && ((x >= -2.0 - (y + 6.0) * 2.0 / 11.0 && x <= -2.0 + (y + 6.0) * 4.0 / 7.0)
            || (x >= 4.0 - (y + 2.0) * 2.0 / 3.0 && x <= 4.0 + (y + 2.0) * 4.0 / 7.0))
    {
        Some([114, 206, 255])
    } else if y <= 5.0 && (x + 2.0).abs() <= (y + 6.0) * 6.0 / 11.0 {
        Some([255, 255, 255])
    } else {
        Some([16, 103, 200])
    }
}

fn pixel(x: usize, y: usize, size: usize) -> [u8; 4] {
    // Supersample using 4x4 subpixels. DIB icons store straight-alpha BGRA.
    let coord =
        |p: usize, s: usize| (p as f32 + (s as f32 + 0.5) / 4.0) * 20.0 / size as f32 - 10.0;
    let (mut r, mut g, mut b, mut count) = (0u16, 0u16, 0u16, 0u16);
    for dy in 0..4 {
        for dx in 0..4 {
            if let Some([red, green, blue]) = sample(coord(x, dx), coord(y, dy)) {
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

fn icon() -> Vec<u8> {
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
                let bgra = pixel(x, n - 1 - row, n);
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
