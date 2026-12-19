//! PSD v1 merged image only. Skip the layer block without loading it.
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
use super::{Image, Request};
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
fn resources(input: &mut Input) -> Result<(), String> {
    let mut left = length(input)?;
    for _ in 0..65536 {
        if left == 0 {
            return Ok(());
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
        } else {
            skip(input, padded)?;
        }
    }
    Err(DAMAGED.into())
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
    if channels != 3 || read::<4>(&mut input)? != [0, 8, 0, 3] {
        return Err("PSD preview requires 8-bit RGB and exactly three channels.".into());
    }
    request.reserve(w, h)?;
    request.check()?;
    let mode_data = length(&mut input)?;
    skip(&mut input, mode_data)?;
    resources(&mut input)?;
    let layers = length(&mut input)?;
    skip(&mut input, layers)?;
    let compression = u16::from_be_bytes(read(&mut input)?);
    if compression > 1 {
        return Err("PSD preview supports uncompressed or RLE composite data.".into());
    }
    let width = w as usize;
    let rows = h as usize * 3;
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
    for (index, bytes) in lengths.into_iter().enumerate() {
        request.check()?;
        if compression == 1 {
            data.resize(usize::from(bytes), 0);
            input.read_exact(&mut data).map_err(|_| DAMAGED)?;
            unpack(&data, &mut row)?;
        } else {
            input.read_exact(&mut row).map_err(|_| DAMAGED)?;
        }
        let channel = 2 - index / (h as usize);
        let offset = 4 * width * (index % h as usize);
        for (pixel, &v) in frame.pixels[offset..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&row)
        {
            pixel[channel] = v;
            pixel[3] = 255;
        }
    }
    Ok(frame)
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
