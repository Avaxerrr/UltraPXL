//! Windows file identity and admission for background reads.
use std::{
    fs,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
    FILE_READ_ATTRIBUTES, FileBasicInfo, GetDriveTypeW, GetFileInformationByHandle,
    GetFileInformationByHandleEx,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Revision {
    pub(super) created: u64,
    written: u64,
    pub(crate) bytes: u64,
    identity: Option<(u32, u64)>,
    changed: i64,
}

impl Revision {
    // No paths in playback history. A changed or replaced file starts fresh.
    pub(crate) fn position_key(self) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        (self.identity?, self.created, self.written, self.bytes).hash(&mut hash);
        Some(hash.finish())
    }

    pub(super) fn raw_key(self, gpu: bool) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let (volume, index) = self.identity?;
        if self.changed == 0 {
            return None;
        }
        // Bump the format tag whenever LibRaw or our display processing changes.
        let mut key = Sha256::new();
        key.update(b"UltraPXL BGRA v1 LibRaw 0.22.3");
        if gpu {
            key.update(b" D3D11 AHD v1");
        }
        key.update(volume.to_le_bytes());
        key.update(index.to_le_bytes());
        key.update(self.created.to_le_bytes());
        key.update(self.written.to_le_bytes());
        key.update(self.bytes.to_le_bytes());
        key.update(self.changed.to_le_bytes());
        Some(key.finalize().into())
    }

    pub fn identifiable(self) -> bool {
        self.identity.is_some()
    }

    pub(super) fn same_file(self, rhs: Self) -> bool {
        self.identifiable() && self.identity == rhs.identity && self.created == rhs.created
    }
}

// Read attributes through a single handle. The volume + index distinguish
// replacements even if their size and timestamps were preserved by the editor.
pub fn revision(path: &Path) -> Option<Revision> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .open(path)
        .ok()?;
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut times = FILE_BASIC_INFO::default();
    // SAFETY: the file outlives the calls and both outputs are complete structures.
    unsafe {
        if GetFileInformationByHandle(handle, &mut info) == 0 {
            let m = file.metadata().ok()?;
            return m.is_file().then(|| Revision {
                created: m.creation_time(),
                written: m.last_write_time(),
                bytes: m.file_size(),
                identity: None,
                changed: 0,
            });
        }
        GetFileInformationByHandleEx(
            handle,
            FileBasicInfo,
            (&mut times as *mut FILE_BASIC_INFO).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        );
    }
    let pair = |hi: u32, lo: u32| (u64::from(hi) << 32) | u64::from(lo);
    let index = pair(info.nFileIndexHigh, info.nFileIndexLow);
    Some(Revision {
        created: pair(
            info.ftCreationTime.dwHighDateTime,
            info.ftCreationTime.dwLowDateTime,
        ),
        written: pair(
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
        ),
        bytes: pair(info.nFileSizeHigh, info.nFileSizeLow),
        identity: (index != 0).then_some((info.dwVolumeSerialNumber, index)),
        changed: times.ChangeTime,
    })
}

pub(crate) fn fixed_drive(path: &Path) -> bool {
    let [letter, b':', b'\\' | b'/', ..] = path.as_os_str().as_encoded_bytes() else {
        return false;
    };
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    let root = [u16::from(*letter), 58, 92, 0];
    // SAFETY: NUL-terminated drive root. DRIVE_FIXED excludes mapped network drives.
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}

pub(super) fn available(attributes: u32) -> bool {
    attributes
        & (FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        == 0
}

pub(crate) fn speculative_revision(path: &Path) -> Option<Revision> {
    // These decoders need floating-point workspaces much larger than BGRA.
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exr") || e.eq_ignore_ascii_case("hdr"))
    {
        return None;
    }
    local_revision(path)
}

pub(crate) fn local_revision(path: &Path) -> Option<Revision> {
    if !fixed_drive(path) {
        return None;
    }
    let m = fs::symlink_metadata(path).ok()?;
    if !m.is_file() || !available(m.file_attributes()) {
        return None;
    }
    revision(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_position_follows_a_file_revision_only() {
        let mut rev = Revision::default();
        assert!(rev.position_key().is_none());
        rev.identity = Some((1, 2));
        let key = rev.position_key().unwrap();
        rev.changed += 1;
        assert_eq!(Some(key), rev.position_key());
        rev.written += 1;
        assert_ne!(Some(key), rev.position_key());
        rev.written -= 1;
        rev.identity = Some((1, 3));
        assert_ne!(Some(key), rev.position_key());
    }

    #[test]
    fn background_reads_reject_cloud_stubs_and_unc_paths() {
        for flag in [
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        ] {
            assert!(!available(flag | 0x20));
        }
        assert!(available(0x20));
        assert!(!fixed_drive(Path::new(r"\\server\photos\image.png")));
        assert!(!fixed_drive(Path::new(r"\\?\UNC\server\photos\image.png")));
        assert!(!fixed_drive(Path::new(r"X:relative.png")));
    }
}
