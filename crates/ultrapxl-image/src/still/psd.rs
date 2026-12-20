//! PSD v1 merged image only. Skip the layer block without loading it.
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
use super::{Image, Request};
use crate::color;
use std::{
    fs::File,
    io::{BufReader, Read, Seek},
};

type Input = BufReader<File>;
const DAMAGED: &str = "Missing or invalid PSD composite data.";

fn read<const N: usize>(input: &mut Input) -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).map_err(|_| DAMAGED)?;
    Ok(bytes)
}

fn length(input: &mut Input) -> Result<u64, String> {
    Ok(u32::from_be_bytes(read(input)?) as u64)
}

fn skip(input: &mut Input, bytes: u64) -> Result<(), String> {
    input
        .seek_relative(bytes as i64)
        .map_err(|_| DAMAGED.into())
}

// Version Info (1057) indicates when a saved compatibility image is missing.
// Skip the Pascal name and padded resource payload, including unknown blocks.
fn resources(input: &mut Input) -> Result<Vec<u8>, String> {
    let mut left = length(input)?;
    let mut profile = Vec::new();
    for _ in 0..65536 {
        if left == 0 {
            return Ok(profile);
        }
        if read::<4>(input)? != *b"8BIM" {
            return Err(DAMAGED.into());
        }
        let id = u16::from_be_bytes(read(input)?);
        let name = (1 + u64::from(read::<1>(input)?[0])).next_multiple_of(2);
        skip(input, name - 1)?;
        let size = length(input)?;
        let padded = size.next_multiple_of(2);
        left = left.checked_sub(10 + name + padded).ok_or(DAMAGED)?;
        if id == 1057 {
            if size < 5 || read::<5>(input)?[4] == 0 {
                return Err("PSD has no merged image. Save with Maximize Compatibility.".into());
            }
            skip(input, padded - 5)?;
        } else if id == 1039 && profile.is_empty() && size <= color::MAX_PROFILE as u64 {
            profile.resize(size as usize, 0);
            input.read_exact(&mut profile).map_err(|_| DAMAGED)?;
            skip(input, padded - size)?;
        } else {
            skip(input, padded)?;
        }
    }
    Err(DAMAGED.into())
}

// Only a negative layer count marks merged transparency. Otherwise extra
// channels are saved selections or spot plates and must not affect opacity.
fn layers(input: &mut Input) -> Result<bool, String> {
    let length = length(input)?;
    if length < 6 {
        skip(input, length)?;
        return Ok(false);
    }
    let info = u32::from_be_bytes(read(input)?) as u64;
    if info > length - 4 || info == 1 {
        return Err(DAMAGED.into());
    }
    let alpha = info >= 2 && i16::from_be_bytes(read(input)?) < 0;
    skip(input, length - if info >= 2 { 6 } else { 4 })?;
    Ok(alpha)
}

pub(crate) fn profile_status(input: &mut Input) -> Result<&'static str, String> {
    skip(input, 24)?;
    let mode = u16::from_be_bytes(read(input)?);
    let mode_data = length(input)?;
    skip(input, mode_data)?;
    let profile = resources(input)?;
    input.rewind().map_err(|_| DAMAGED)?;
    Ok(match mode {
        4 if color::cmyk(&profile).is_ok() => "CMYK converted to sRGB",
        4 => "Approximate CMYK",
        3 if profile.is_empty() => "No supported profile",
        3 => color::rgb_status(&profile),
        _ => "Invalid or unsupported",
    })
}

pub(super) fn decode(
    mut input: Input,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Image, String> {
    if read::<6>(&mut input)? != *b"8BPS\0\x01" {
        return Err("Only PSD version 1 is supported.".into());
    }
    skip(&mut input, 6)?;
    let channels = u16::from_be_bytes(read(&mut input)?);
    let h = u32::from_be_bytes(read(&mut input)?);
    let w = u32::from_be_bytes(read(&mut input)?);
    let planes = match read::<4>(&mut input)? {
        [0, 8, 0, 3] if (3..=56).contains(&channels) => 3,
        [0, 8, 0, 4] if (4..=56).contains(&channels) => 4,
        _ => return Err("PSD preview requires 8-bit RGB or CMYK.".into()),
    };
    request.reserve(w, h)?;
    request.check()?;
    let mode_data = length(&mut input)?;
    skip(&mut input, mode_data)?;
    let profile = resources(&mut input)?;
    let alpha = layers(&mut input)?;
    if alpha && channels as usize == planes {
        return Err(DAMAGED.into());
    }
    let compression = u16::from_be_bytes(read(&mut input)?);
    if compression > 1 {
        return Err("PSD preview supports uncompressed or RLE composite data.".into());
    }
    let width = w as usize;
    let rows = h as usize * channels as usize;
    let mut lengths = vec![w as u16; rows];
    if compression == 1 {
        for len in &mut lengths {
            *len = u16::from_be_bytes(read(&mut input)?);
            if usize::from(*len) < width.div_ceil(128) * 2 {
                return Err(DAMAGED.into());
            }
        }
    }
    let end = input.stream_position().map_err(|_| DAMAGED)?
        + lengths.iter().copied().map(u64::from).sum::<u64>();
    if end > input.get_ref().metadata().map_err(|_| DAMAGED)?.len() {
        return Err(DAMAGED.into());
    }
    let mut frame = request.allocate(w, h)?;
    let mut data = Vec::new();
    let mut row = vec![0; width];
    let mut rgb = vec![0; width * 3];
    let cmyk = if planes == 4 {
        color::cmyk(&profile).ok()
    } else {
        None
    };
    let used = (planes + usize::from(alpha)) * h as usize;
    for (index, bytes) in lengths.into_iter().take(used).enumerate() {
        request.check()?;
        if compression == 1 {
            data.resize(usize::from(bytes), 0);
            input.read_exact(&mut data).map_err(|_| DAMAGED)?;
            unpack(&data, &mut row)?;
        } else {
            input.read_exact(&mut row).map_err(|_| DAMAGED)?;
        }
        let channel = index / (h as usize);
        let offset = 4 * width * (index % h as usize);
        let line = &mut frame.pixels[offset..offset + width * 4];
        if channel < planes {
            for (pixel, &v) in line.as_chunks_mut::<4>().0.iter_mut().zip(&row) {
                pixel[if planes == 3 { 2 - channel } else { channel }] = v;
                if planes == 3 {
                    pixel[3] = 255;
                }
            }
        }
        if channel + 1 == planes + usize::from(alpha) {
            if planes == 4 {
                cmyk_row(line, alpha.then_some(&row), cmyk.as_deref(), &mut rgb)?;
            } else if alpha {
                for (pixel, &a) in line.as_chunks_mut::<4>().0.iter_mut().zip(&row) {
                    // Photoshop writes merged RGB against white. Removing
                    // the matte directly produces premultiplied BGRA.
                    for v in &mut pixel[..3] {
                        *v = v.saturating_sub(255 - a);
                    }
                    pixel[3] = a;
                }
            }
        }
    }
    if planes == 3
        && let Ok(Some(transform)) = color::Transform::source(&profile)
    {
        transform.apply(&mut frame.pixels, request.cancel)?;
    }
    Ok(frame)
}

// Reuse the output buffer for the four ink planes. Only the alpha and RGB
// scratch rows must coexist with them. PSD ink samples are inverted.
fn cmyk_row(
    line: &mut [u8],
    alpha: Option<&[u8]>,
    transform: Option<&moxcms::Transform8BitExecutor>,
    rgb: &mut [u8],
) -> Result<(), String> {
    let opacity = |i: usize| alpha.map_or(255, |a| a[i]);
    for (i, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = opacity(i) as u16;
        for v in pixel {
            let ink = u16::from(255 - *v).min(a);
            *v = ((ink * 255 + a / 2) / a.max(1)) as u8;
        }
    }
    if let Some(transform) = transform {
        transform
            .transform(line, rgb)
            .map_err(|_| "Unable to convert PSD ink colors.")?;
    } else {
        // Unprofiled CMYK is only an approximation.
        for (&[c, m, y, k], out) in line
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgb.as_chunks_mut::<3>().0)
        {
            *out = [c, m, y].map(|v| ((u16::from(255 - v) * u16::from(255 - k) + 127) / 255) as u8);
        }
    }
    for (i, (pixel, &[r, g, b])) in line
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgb.as_chunks::<3>().0)
        .enumerate()
    {
        let a = opacity(i);
        let [b, g, r] = [b, g, r].map(|v| ((v as u16 * a as u16 + 127) / 255) as u8);
        *pixel = [b, g, r, a];
    }
    Ok(())
}

fn unpack(mut data: &[u8], mut row: &mut [u8]) -> Result<(), String> {
    while let Some((&code, rest)) = data.split_first() {
        data = rest;
        match code {
            128 => continue,
            0..=127 => {
                let n = usize::from(code) + 1;
                let (literal, tail) = data.split_at_checked(n).ok_or(DAMAGED)?;
                let (out, next) = row.split_at_mut_checked(n).ok_or(DAMAGED)?;
                out.copy_from_slice(literal);
                row = next;
                data = tail;
            }
            _ => {
                let (&value, tail) = data.split_first().ok_or(DAMAGED)?;
                let (out, next) = row
                    .split_at_mut_checked(257 - usize::from(code))
                    .ok_or(DAMAGED)?;
                out.fill(value);
                row = next;
                data = tail;
            }
        }
    }
    if !row.is_empty() {
        return Err(DAMAGED.into());
    }
    Ok(())
}
