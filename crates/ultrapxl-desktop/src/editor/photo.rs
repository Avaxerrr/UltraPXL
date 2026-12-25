//! Quick Edit worker. Only scaled source pixels are cached across preview
//! changes. Every export starts with a fresh full-resolution decode.
use super::{Edits, Job, Output, Preview, Recipe};
use crate::runtime::{Revision, revision};
use std::{
    cell::RefCell,
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
use ultrapxl_image::edit::{Adjust, Info, Mark, Options, Picture};
mod optional;
#[cfg(test)]
mod tests;

struct Proxy {
    src: PathBuf,
    rev: Revision,
    page: u32,
    frame: u32,
    picture: Picture,
}
thread_local! {static PROXY:RefCell<Option<Proxy>>=const{RefCell::new(None)};}
fn fit(w: u32, h: u32, limit: u32) -> (u32, u32) {
    let scale = 1f64.min(limit as f64 / w.max(h) as f64);
    let scaled = |v: u32| (v as f64 * scale).round().max(1.) as u32;
    (scaled(w), scaled(h))
}

fn proxy<T>(
    src: &Path,
    e: &Edits,
    cancel: &dyn Fn() -> bool,
    read: impl FnOnce(&Picture) -> T,
) -> Result<T, String> {
    let rev = revision(src).ok_or("Cannot inspect photo.")?;
    PROXY.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(p) = &*cache
            && p.src == src
            && p.rev == rev
            && p.page == e.page
            && p.frame == e.frame
        {
            return Ok(read(&p.picture));
        }
        *cache = None;
        let mut picture = Picture::open(src, e.page, e.frame, cancel)?;
        let (w, h) = picture.size();
        // Match the preview worker's maximum so slider changes on an
        // uncropped photo can reuse the proxy without a second resample.
        let (w, h) = fit(w, h, 1440);
        picture.resize(w, h, "linear")?;
        let out = read(&picture);
        *cache = Some(Proxy {
            src: src.into(),
            rev,
            page: e.page,
            frame: e.frame,
            picture,
        });
        Ok(out)
    })
}
pub fn info(src: &Path, recipe: &Recipe) -> Result<(u32, u32), String> {
    let source = proxy(src, &recipe.edits, &|| false, |p| p.info)?;
    dimensions(source, &recipe.edits)?;
    Ok((source.width, source.height))
}
fn dimensions(info: Info, e: &Edits) -> Result<(u32, u32), String> {
    let (sw, sh) = (info.width, info.height);
    let [x, y, mut w, mut h] = e.crop.unwrap_or([0, 0, sw, sh]);
    if x >= sw || y >= sh || w == 0 || h == 0 || w > sw - x || h > sh - y {
        return Err(format!("Crop must fit inside the {sw} × {sh} source."));
    }
    if e.turns % 2 == 1 {
        std::mem::swap(&mut w, &mut h)
    }
    let (w, h) = match (e.width, e.height) {
        (0, 0) => (w, h),
        (0, b) => ((w as f64 * b as f64 / h as f64).round().max(1.) as u32, b),
        (a, 0) => (a, (h as f64 * a as f64 / w as f64).round().max(1.) as u32),
        dims => dims,
    };
    if w.max(h) > 32768 || u64::from(w) * u64::from(h) > 67_108_864 {
        return Err("Choose a photo size up to 67 MP and 32,768 pixels per side.".into());
    }
    Ok((w, h))
}

struct Plan<'a> {
    jpeg: Option<ultrapxl_image::edit::JpegTransform>,
    opts: Options<'a>,
    external: bool,
    lossless: bool,
    alpha: bool,
    icc: bool,
    size: (u32, u32),
}
fn plan<'a>(source: Info, r: &'a Recipe) -> Result<Plan<'a>, String> {
    let o = &r.output;
    let format = o.format.as_str();
    let e = &r.edits;
    let jpeg = if format == "jpg"
        && (o.mode == "lossless" || (o.mode == "auto" && o.quality == 95))
        && o.chroma == "auto"
        && o.dpi == 0
        && (o.icc || !source.profile)
        && e.straighten == 0.
        && e.marks.is_empty()
        && e.width == 0
        && e.height == 0
        && e.exposure == 0.
        && e.brightness == 0
        && e.contrast == 0
        && e.saturation == 0
        && e.highlights == 0
        && e.shadows == 0
        && e.temperature == 0
        && e.sharpen == 0
        && e.denoise == 0
    {
        source.jpeg_transform(e.crop, e.turns, e.flip_x, e.flip_y)
    } else {
        None
    };
    let lossless = match format {
        "jpg" => jpeg.is_some(),
        "avif" => false,
        "png" | "tif" | "bmp" => true,
        "webp" | "jxl" => matches!(o.mode.as_str(), "auto" | "lossless"),
        _ => return Err("Choose a photo format.".into()),
    };
    let external = matches!(format, "jxl" | "avif") || format == "webp" && !lossless;
    let alpha = o.alpha && !matches!(format, "jpg" | "avif" | "bmp");
    let icc = o.icc && matches!(format, "jpg" | "webp" | "tif" | "png");
    let metadata = o.metadata && matches!(format, "jpg" | "png" | "webp");
    let mut depth = if o.depth == 0 { source.depth } else { o.depth };
    depth = match format {
        "png" | "tif" | "jxl" if depth >= 16 => 16,
        "avif" if depth >= 10 => 10,
        _ => 8,
    };
    let quality = o.quality.clamp(1, 100);
    let opts = Options {
        format,
        quality,
        depth,
        compression: o.compression,
        dpi: if o.dpi == 0 { source.dpi } else { o.dpi },
        chroma: &o.chroma,
        progressive: o.progressive,
        metadata,
        gps: o.gps,
    };
    Ok(Plan {
        jpeg,
        opts,
        lossless,
        alpha,
        icc,
        external,
        size: dimensions(source, &r.edits)?,
    })
}
fn validate(source: Info, p: &Plan, o: &Output) -> Result<(), String> {
    if o.mode == "copy" {
        return Err("For still images choose Auto or Lossless.".into());
    }
    if o.mode == "lossless"
        && (!p.lossless
            || source.depth > p.opts.depth
            || source.alpha && !p.alpha
            || source.profile && !p.icc)
    {
        return Err(
            "Choose lossless PNG or TIFF with original depth, profile and transparency.".into(),
        );
    }
    if p.external {
        super::ffmpeg()?;
    }
    Ok(())
}

pub fn describe(src: &Path, r: &Recipe, tested: Option<u64>) -> Result<String, String> {
    let source = proxy(src, &r.edits, &|| false, |p| p.info)?;
    let p = plan(source, r)?;
    validate(source, &p, &r.output)?;
    let (w, h) = p.size;
    let mut summary = format!(
        "{} × {} → {w} × {h} · {}-bit · {}",
        source.width,
        source.height,
        p.opts.depth,
        if p.jpeg.is_some() {
            "Original JPEG coefficients preserved"
        } else if p.lossless {
            "Lossless encoding"
        } else {
            "Lossy encoding"
        }
    );
    if source.depth > p.opts.depth {
        summary.push_str(" · Reduced depth")
    }
    if source.display_fallback {
        summary.push_str(" · 8-bit SDR source rendering")
    }
    if source.alpha && !p.alpha {
        summary.push_str(" · Flattened alpha")
    }
    if source.profile && !p.icc {
        summary.push_str(" · Converted to sRGB")
    }
    if source.exif && !p.opts.metadata {
        summary.push_str(" · EXIF omitted")
    }
    if p.opts.metadata && source.exif && p.opts.gps {
        summary.push_str(" · GPS if present")
    }
    if let Some(bytes) = tested {
        summary.push_str(&format!(
            " · {:.1} KiB in test export",
            bytes as f64 / 1024.
        ));
        return Ok(summary);
    }
    let raw = w as f64
        * h as f64
        * if source.alpha && p.alpha { 4. } else { 3. }
        * if p.opts.depth > 8 { 2. } else { 1. };
    let ratio = match p.opts.format {
        "bmp" | "tif" => 1.,
        "png" if p.opts.compression == 0 => 1.,
        _ if p.lossless => 0.63,
        _ => 0.04 + 0.18 * (f64::from(p.opts.quality) / 100.).powi(4),
    };
    let kb = raw * ratio / 1024.;
    summary.push_str(&if kb >= 1024. {
        format!(" · ~{:.1} MiB", kb / 1024.)
    } else {
        format!(" · ~{} KiB", kb.ceil() as u64)
    });
    Ok(summary)
}
fn render(
    mut photo: Picture,
    r: &Recipe,
    p: &Plan,
    job: &Job,
    max: Option<u32>,
) -> Result<Picture, String> {
    let e = &r.edits;
    let cancelled = || job.cancelled();
    if cancelled() {
        return Err("Cancelled.".into());
    }
    let (w, h) = photo.size();
    let (sw, sh) = (photo.info.width, photo.info.height);
    let scale = (w as f32 / sw as f32).min(h as f32 / sh as f32);
    let crop = e.crop.map(|[x, y, cw, ch]| {
        let sx = |v: u32| (v as f64 * w as f64 / sw as f64).round() as u32;
        let sy = |v: u32| (v as f64 * h as f64 / sh as f64).round() as u32;
        let (left, top) = (sx(x).min(w - 1), sy(y).min(h - 1));
        [
            left,
            top,
            (sx(x + cw) - left).max(1),
            (sy(y + ch) - top).max(1),
        ]
    });
    if !p.icc {
        photo.to_srgb()?
    }
    photo.transform(crop, e.turns, e.flip_x, e.flip_y, e.straighten)?;
    if max.is_none() {
        job.progress(36)
    }
    photo.adjust(
        &Adjust {
            exposure: e.exposure,
            brightness: e.brightness,
            contrast: e.contrast,
            saturation: e.saturation,
            temperature: e.temperature,
            highlights: e.highlights,
            shadows: e.shadows,
            sharpen: e.sharpen,
            denoise: e.denoise,
        },
        &cancelled,
    )?;
    for mark in &e.marks {
        if cancelled() {
            return Err("Cancelled.".into());
        }
        photo.mark(
            Mark {
                tool: &mark.tool,
                points: &mark.points,
                color: mark.color,
                size: mark.size as f32 * scale,
                text: &mark.text,
            },
            &cancelled,
        )?;
    }
    if cancelled() {
        return Err("Cancelled.".into());
    }
    if max.is_none() {
        job.progress(55)
    }
    let (w, h) = p.size;
    let (w, h) = max.map_or((w, h), |m| fit(w, h, m));
    photo.resize(
        w,
        h,
        if max.is_some() && (w, h) != p.size {
            "linear"
        } else {
            &r.output.resize
        },
    )?;
    if !p.alpha {
        photo.flatten(r.output.background)
    }
    Ok(photo)
}
pub fn preview(src: &Path, r: &Recipe, max: u32, job: &Job) -> Result<Preview, String> {
    let image = proxy(src, &r.edits, &|| job.cancelled(), Picture::clone)?;
    let p = plan(image.info, r)?;
    let out = render(image, r, &p, job, Some(max.clamp(1, 2048)))?.preview()?;
    Ok(Preview {
        width: out.width,
        height: out.height,
        pixels: out.pixels,
    })
}
pub fn export(src: &Path, r: &Recipe, dest: &Path, job: &Job) -> Result<(), String> {
    let cancelled = || job.cancelled();
    if cancelled() {
        return Err("Cancelled.".into());
    }
    let image = Picture::open(src, r.edits.page, r.edits.frame, &cancelled)?;
    let p = plan(image.info, r)?;
    validate(image.info, &p, &r.output)?;
    job.progress(18);
    if let Some(transform) = p.jpeg {
        let bytes = transform.apply(src, image, &p.opts)?;
        if cancelled() {
            return Err("Cancelled.".into());
        }
        File::create_new(dest)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| e.to_string())?;
        job.progress(98);
        return Ok(());
    }
    let image = render(image, r, &p, job, None)?;
    if cancelled() {
        return Err("Cancelled.".into());
    }
    job.progress(72);
    if p.external {
        optional::encode(image, &p, dest, job)?;
    } else {
        let mut file = BufWriter::new(File::create_new(dest).map_err(|e| e.to_string())?);
        image.encode(&mut file, &p.opts, &cancelled)?;
        file.flush().map_err(|e| e.to_string())?;
    }
    if cancelled() {
        return Err("Cancelled.".into());
    }
    job.progress(98);
    Ok(())
}
