//! Optional, disposable full-resolution RAWs. Only photo workers touch disk.
use super::{Cancellation, Photo, Revision};
use crate::runtime::{files::fixed_drive, local_revision};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::Instant,
};
use ultrapxl_image::Image;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

const LIMIT: u64 = 2 << 30;
const HEADER: usize = 44;
const BLOCK: usize = 1 << 20;

#[derive(Clone)]
pub(super) struct Cache {
    dir: Arc<Path>,
    gpu: bool,
    live: Cancellation,
}

impl Cache {
    pub(super) fn new(dir: PathBuf, gpu: bool) -> Self {
        Self {
            dir: dir.into(),
            gpu,
            live: Cancellation::default(),
        }
    }
    pub(super) fn stop(&self) {
        self.live.cancel();
    }

    fn local_directory(&self) -> bool {
        fs::symlink_metadata(&self.dir)
            .is_ok_and(|m| m.is_dir() && crate::runtime::files::available(m.file_attributes()))
    }

    fn entry(&self, key: &[u8; 32]) -> PathBuf {
        self.dir.join(format!("{}.rawpx", hex(key)))
    }

    pub(super) fn read(
        &self,
        path: &Path,
        rev: Revision,
        cancel: &Cancellation,
        admit: impl FnOnce(usize) -> bool,
    ) -> Option<Arc<Photo>> {
        if !self.live.current() || !cancel.current() || !fixed_drive(&self.dir) {
            return None;
        }
        let start = Instant::now();
        let key = rev.raw_key(self.gpu)?;
        let name = self.entry(&key);
        if !self.local_directory() || !local_revision(&name)?.identifiable() {
            return None;
        }
        let mut file = File::open(&name).ok()?;
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header).ok()?;
        if header[..32] != key {
            return None;
        }
        let width = u32::from_le_bytes(header[32..36].try_into().ok()?);
        let height = u32::from_le_bytes(header[36..40].try_into().ok()?);
        let size = u64::from(width) * u64::from(height);
        if size == 0
            || width.max(height) > 16384
            || size > 64 * 1024 * 1024
            || file.metadata().ok()?.len() != size * 4 + HEADER as u64
        {
            return None;
        }
        let len = size as usize * 4;
        if !admit(len) {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        let mut sum = crc32fast::Hasher::new();
        sum.update(&header[..40]);
        while pixels.len() < len {
            if !self.live.current() || !cancel.current() {
                return None;
            }
            let pos = pixels.len();
            let count = (len - pos).min(BLOCK);
            if Read::by_ref(&mut file)
                .take(count as u64)
                .read_to_end(&mut pixels)
                .ok()?
                != count
            {
                return None;
            }
            sum.update(&pixels[pos..]);
        }
        if sum.finalize().to_le_bytes() != header[40..]
            || local_revision(path) != Some(rev)
            || !self.live.current()
            || !cancel.current()
        {
            return None;
        }
        Some(Arc::new(Photo {
            image: Image {
                width,
                height,
                pixels,
            }
            .into(),
            revision: rev,
            candidate: false,
            decode_us: start.elapsed().as_micros(),
            codec: "RAW disk cache",
        }))
    }

    // One replaceable weak reference, so queued saves never pin old images.
    pub(super) fn save(&self, path: &Path, weak: Weak<Photo>) -> io::Result<()> {
        let Some(photo) = weak.upgrade() else {
            return Ok(());
        };
        if !self.live.current()
            || !fixed_drive(&self.dir)
            || local_revision(path) != Some(photo.revision)
        {
            return Ok(());
        }
        let Some(key) = photo.revision.raw_key(self.gpu) else {
            return Ok(());
        };
        let Some(pixels) = photo.image.as_bgra() else {
            return Ok(());
        };
        let dest = self.entry(&key);
        if dest.exists() {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        if !self.local_directory() {
            return Ok(());
        }
        let mut free = 0;
        // SAFETY: the directory string is NUL-terminated and the output is valid.
        if unsafe {
            GetDiskFreeSpaceExW(
                crate::shell::wide(self.dir.as_os_str()).as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } == 0
            || free < (1 << 30) + pixels.len() as u64
        {
            return Ok(());
        }
        let mut header = [0u8; HEADER];
        header[..32].copy_from_slice(&key);
        header[32..36].copy_from_slice(&photo.image.width.to_le_bytes());
        header[36..40].copy_from_slice(&photo.image.height.to_le_bytes());
        let mut sum = crc32fast::Hasher::new();
        sum.update(&header[..40]);
        for bytes in pixels.chunks(BLOCK) {
            if !self.live.current() {
                return Ok(());
            }
            sum.update(bytes);
        }
        header[40..].copy_from_slice(&sum.finalize().to_le_bytes());
        let temp = dest.with_extension(format!("{}.partial", std::process::id()));
        let mut file = File::create_new(&temp)?;
        let saved = (|| {
            file.write_all(&header)?;
            for bytes in pixels.chunks(BLOCK) {
                if !self.live.current() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                file.write_all(bytes)?;
            }
            drop(file);
            if !self.live.current() || local_revision(path) != Some(photo.revision) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            fs::rename(&temp, &dest)
        })();
        if saved.is_err() {
            let _ = fs::remove_file(temp);
        }
        saved?;
        trim(&self.dir, LIMIT)
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(result, "{b:02x}").unwrap();
    }
    result
}

fn trim(dir: &Path, limit: u64) -> io::Result<()> {
    let mut entries = Vec::new();
    let mut total = 0u64;
    for e in fs::read_dir(dir)?.flatten() {
        let name = e.file_name();
        let Some((id, ext)) = name.to_str().and_then(|s| s.split_once('.')) else {
            continue;
        };
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() || !crate::runtime::files::available(m.file_attributes()) {
            continue;
        }
        if ext == "rawpx" {
            total = total.saturating_add(m.len());
            entries.push((m.last_write_time(), e.path(), m.len()));
        } else if ext
            .strip_suffix(".partial")
            .is_some_and(|pid| pid.parse::<u32>().is_ok())
            && m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86400)
        {
            let _ = fs::remove_file(e.path());
        }
    }
    entries.sort_unstable();
    for (_, path, len) in entries {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_pixels_require_revision_budget_and_checksum() {
        let dir = std::env::temp_dir().join(format!(
            "ultrapxl-raw-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("sample.nef");
        fs::write(&path, b"original").unwrap();
        let rev = local_revision(&path).unwrap();
        let mut image = Image {
            width: 1024,
            height: 300,
            pixels: vec![27; 1228800],
        };
        image.pixels[0] = 111;
        let photo = Arc::new(Photo {
            image: image.into(),
            revision: rev,
            decode_us: 0,
            candidate: false,
            codec: "libraw",
        });
        let disk = Cache::new(dir.clone(), false);
        let token = Cancellation::default();
        disk.save(&path, Arc::downgrade(&photo)).unwrap();
        let entry = disk.entry(&rev.raw_key(false).unwrap());
        assert!(
            Cache::new(dir.clone(), true)
                .read(&path, rev, &token, |_| true)
                .is_none()
        );
        let read = || disk.read(&path, rev, &token, |bytes| bytes == 1228800);
        assert_eq!(read().unwrap().image.as_bgra(), photo.image.as_bgra());
        assert!(disk.read(&path, rev, &token, |_| false).is_none());
        let canceled = Cancellation::default();
        canceled.cancel();
        assert!(disk.read(&path, rev, &canceled, |_| true).is_none());
        let mut bytes = fs::read(&entry).unwrap();
        bytes[HEADER] ^= 1;
        fs::write(&entry, &bytes).unwrap();
        assert!(read().is_none());
        bytes[HEADER] ^= 1;
        fs::write(&entry, &bytes[..HEADER]).unwrap();
        assert!(read().is_none());
        fs::write(&entry, &bytes).unwrap();
        fs::write(&path, b"revision two").unwrap();
        assert_ne!(
            local_revision(&path).unwrap().raw_key(false),
            rev.raw_key(false)
        );
        assert!(read().is_none());
        trim(&dir, 0).unwrap();
        assert!(!entry.exists());
        assert_eq!(fs::read(&path).unwrap(), b"revision two");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
