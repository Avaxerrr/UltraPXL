//! ICC metadata only, stopping at the first image data chunk. No seek or
//! extra file read is needed for metadata already in the decoder's buffer.
use super::MAX_PROFILE;
use flate2::{Crc, read::ZlibDecoder};
use std::io::{BufRead, BufReader, Read, Seek};

const MAX_HEADER: u64 = 8 << 20;
type Profile = Result<Option<Vec<u8>>, ()>;

pub(super) fn read<R: Read + Seek>(input: &mut BufReader<R>) -> Profile {
    let mut limited = input.take(MAX_HEADER);
    let result = scan(&mut limited);
    let used = MAX_HEADER - limited.limit();
    input.seek_relative(-(used as i64)).map_err(|_| ())?;
    result
}

fn bytes<const N: usize>(r: &mut impl Read) -> Result<[u8; N], ()> {
    let mut data = [0; N];
    r.read_exact(&mut data).map_err(|_| ())?;
    Ok(data)
}

fn skip(r: &mut impl BufRead, mut left: usize) -> Result<(), ()> {
    while left > 0 {
        let len = left.min(r.fill_buf().map_err(|_| ())?.len());
        if len == 0 {
            return Err(());
        }
        r.consume(len);
        left -= len;
    }
    Ok(())
}

fn body(r: &mut impl Read, size: usize) -> Result<Vec<u8>, ()> {
    if size > MAX_PROFILE {
        return Err(());
    }
    let mut data = vec![0; size];
    r.read_exact(&mut data).map_err(|_| ())?;
    Ok(data)
}

fn scan(input: &mut impl BufRead) -> Profile {
    let Ok(start) = bytes::<2>(input) else {
        return Ok(None);
    };
    if start == [0xff, 0xd8] {
        return jpeg(input);
    }
    let png = match &start {
        b"\x89P" if bytes::<6>(input)? == *b"NG\r\n\x1a\n" => true,
        b"RI" if bytes::<10>(input)?.ends_with(b"WEBP") => false,
        _ => return Ok(None),
    };
    for _ in 0..1024 {
        let chunk = bytes::<8>(input)?;
        if png {
            let len = u32::from_be_bytes(chunk[..4].try_into().unwrap()) as usize;
            match &chunk[4..] {
                b"IDAT" | b"IEND" | b"sRGB" => return Ok(None),
                b"iCCP" => return iccp(input, len),
                _ => skip(input, len.checked_add(4).ok_or(())?)?,
            }
        } else {
            let len = u32::from_le_bytes(chunk[4..].try_into().unwrap()) as usize;
            match &chunk[..4] {
                b"VP8 " | b"VP8L" | b"ANIM" | b"ANMF" => return Ok(None),
                b"ICCP" => return body(input, len).map(Some),
                _ => skip(input, len.checked_add(len & 1).ok_or(())?)?,
            }
        }
    }
    Err(())
}

fn iccp(input: &mut impl Read, len: usize) -> Profile {
    let data = body(input, len)?;
    let mut crc = Crc::new();
    crc.update(b"iCCP");
    crc.update(&data);
    if crc.sum() != u32::from_be_bytes(bytes(input)?) {
        return Err(());
    }
    let end = data.iter().position(|&b| b == 0).ok_or(())?;
    if !(1..=79).contains(&end) || data.get(end + 1) != Some(&0) {
        return Err(());
    }
    let mut out = Vec::new();
    ZlibDecoder::new(&data[end + 2..])
        .take(MAX_PROFILE as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| ())?;
    if out.len() > MAX_PROFILE {
        return Err(());
    }
    Ok(Some(out))
}

fn jpeg(input: &mut impl BufRead) -> Profile {
    let mut parts = Vec::<Option<Vec<u8>>>::new();
    let mut total = 0;
    for _ in 0..1024 {
        if bytes::<1>(input)? != [0xff] {
            return Err(());
        }
        let mut marker = bytes::<1>(input)?[0];
        while marker == 0xff {
            marker = bytes::<1>(input)?[0];
        }
        if matches!(marker, 0xda | 0xd9) {
            break;
        }
        let len = u16::from_be_bytes(bytes(input)?).checked_sub(2).ok_or(())? as usize;
        if marker != 0xe2 || len < 14 {
            if len > 0 {
                skip(input, len)?;
            }
            continue;
        }
        let header = bytes::<14>(input)?;
        if !header.starts_with(b"ICC_PROFILE\0") {
            skip(input, len - 14)?;
            continue;
        }
        let index = header[12] as usize;
        let count = header[13] as usize;
        if parts.is_empty() {
            parts.resize_with(count, || None);
        }
        total += len - 14;
        if count != parts.len()
            || index == 0
            || index > count
            || parts[index - 1].is_some()
            || total > MAX_PROFILE
        {
            return Err(());
        }
        parts[index - 1] = Some(body(input, len - 14)?);
    }
    if parts.is_empty() {
        return Ok(None);
    }
    if parts.len() == 1 {
        return parts.pop().ok_or(());
    }
    let mut out = Vec::with_capacity(total);
    for part in parts {
        out.extend_from_slice(&part.ok_or(())?);
    }
    Ok(Some(out))
}
