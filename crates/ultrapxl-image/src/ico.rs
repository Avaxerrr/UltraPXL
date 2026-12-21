//! Fallback for an ICO rejected by WIC before any frame was admitted.
//! Only read a bounded, directory-addressed PNG whose dimensions match.
use super::{Frame, Page, engine::Request, png};
use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom},
};

pub(super) fn png_entry(
    mut file: File,
    index: Option<u32>,
    request: &mut Request<'_, impl FnOnce(usize) -> bool>,
) -> Result<Frame, String> {
    const INVALID: &str = "Invalid or unsupported icon entry.";
    request.check()?;
    file.rewind().map_err(|_| INVALID)?;
    let mut head = [0; 6];
    file.read_exact(&mut head).map_err(|_| INVALID)?;
    let count = u32::from(u16::from_le_bytes([head[4], head[5]]));
    if count == 0 || index.is_some_and(|i| i >= count) {
        return Err(INVALID.into());
    }
    let side = |v: u8| if v == 0 { 256 } else { u32::from(v) };
    let mut entries = [[0u8; 16]; 256];
    let choices = if let Some(i) = index {
        file.seek(SeekFrom::Start(6 + u64::from(i) * 16))
            .map_err(|_| INVALID)?;
        1
    } else {
        count.min(256) as usize
    };
    let entries = &mut entries[..choices];
    file.read_exact(entries.as_flattened_mut())
        .map_err(|_| INVALID)?;
    let (n, entry) = entries
        .iter()
        .enumerate()
        .max_by_key(|(_, e)| side(e[0]) * side(e[1]))
        .ok_or(INVALID)?;
    let length = u32::from_le_bytes(entry[8..12].try_into().unwrap());
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap());
    if !(24..=4 << 20).contains(&length) || offset < 6 + count * 16 {
        return Err(INVALID.into());
    }
    file.seek(SeekFrom::Start(u64::from(offset)))
        .map_err(|_| INVALID)?;
    let mut data = vec![0; length as usize];
    file.read_exact(&mut data).map_err(|_| INVALID)?;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || data[16..20] != side(entry[0]).to_be_bytes()
        || data[20..24] != side(entry[1]).to_be_bytes()
    {
        return Err(INVALID.into());
    }
    let mut frame = png::decode_stream(Cursor::new(data), request, 1, false)?.ok_or(INVALID)?;
    frame.page = (count > 1).then_some(Page {
        index: index.unwrap_or(n as u32),
        count,
        icon: true,
    });
    Ok(frame)
}
