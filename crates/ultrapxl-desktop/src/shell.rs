//! Windows file dialogs, Explorer, Recycle Bin and clipboard.
use crate::runtime::{Photo, Revision, revision};
use std::{
    ffi::OsStr,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Com::CoTaskMemFree, DataExchange::*, Memory::*},
        UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub fn warn(hwnd: HWND, msg: &str) {
    // SAFETY: the temporary UTF-16 buffer lives through the modal call.
    unsafe {
        MessageBoxW(
            hwnd,
            wide(msg).as_ptr(),
            w!("UltraPXL"),
            MB_OK | MB_ICONWARNING,
        );
    }
}
pub fn open(hwnd: HWND) -> Option<PathBuf> {
    let mut name = vec![0u16; 32768];
    let patterns = ultrapxl_image::EXTENSIONS
        .iter()
        .map(|x| format!("*.{x}"))
        .collect::<Vec<_>>()
        .join(";");
    let filter = wide(format!("Images\0{patterns}\0All files\0*.*\0"));
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrTitle: w!("Open image"),
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: filter is double-NUL terminated, name has nMaxFile writable units.
    if unsafe { GetOpenFileNameW(&mut spec) } == 0 {
        return None;
    }
    Some(from_buffer(name))
}
fn from_buffer(mut data: Vec<u16>) -> PathBuf {
    data.truncate(data.iter().position(|x| *x == 0).unwrap_or(data.len()));
    std::ffi::OsString::from_wide(&data).into()
}

pub fn dropped(drop: HDROP) -> Option<PathBuf> {
    // SAFETY: WM_DROPFILES transfers one HDROP. Always release it once read.
    unsafe {
        let len = DragQueryFileW(drop, 0, null_mut(), 0);
        let mut data = vec![0; len as usize + 1];
        let got = DragQueryFileW(drop, 0, data.as_mut_ptr(), len + 1);
        DragFinish(drop);
        (got != 0).then(|| from_buffer(data))
    }
}

pub fn reveal(hwnd: HWND, path: &Path, properties: bool) {
    let data = wide(path);
    // SAFETY: the fully qualified PIDL belongs to the caller until freed below.
    let success = unsafe {
        if properties {
            SHObjectProperties(hwnd, SHOP_FILEPATH as u32, data.as_ptr(), null()) != 0
        } else {
            let pidl = ILCreateFromPathW(data.as_ptr());
            if pidl.is_null() {
                false
            } else {
                let hr = SHOpenFolderAndSelectItems(pidl, 0, null(), 0);
                CoTaskMemFree(pidl.cast());
                hr >= 0
            }
        }
    };
    if !success {
        warn(hwnd, "Explorer couldn't open this item.")
    }
}

pub fn recycle(hwnd: HWND, path: &Path, expected: Revision) -> bool {
    use windows::Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation,
            IFileOperation, IShellItem, SHCreateItemFromParsingName,
        },
    };
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let data = wide(path);
    // Limit this operation to local fixed drives, and never request a permanent delete.
    if data.get(1) != Some(&(b':' as u16))
        || unsafe { GetDriveTypeW([data[0], 58, 92, 0].as_ptr()) } != 3
    {
        warn(hwnd, "Recycling is only available on local fixed drives.");
        return false;
    }
    let msg = format!("Move this image to the Recycle Bin?\n\n{}", path.display());
    // SAFETY: STA is initialized on the window thread and all COM interfaces
    // remain local. Leave shell warnings enabled if the item cannot be recycled.
    unsafe {
        if MessageBoxW(
            hwnd,
            wide(msg).as_ptr(),
            w!("UltraPXL"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) != IDYES
        {
            return false;
        }
        if revision(path) != Some(expected) || !fs_regular(path) {
            warn(hwnd, "The file changed or is unavailable. Reopen it first.");
            return false;
        }
        let run = || -> windows::core::Result<bool> {
            let item: IShellItem =
                SHCreateItemFromParsingName(windows::core::PCWSTR(data.as_ptr()), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOwnerWindow(windows::Win32::Foundation::HWND(hwnd))?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | FOF_ALLOWUNDO)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool() && !path.try_exists().unwrap_or(true))
        };
        match run() {
            Ok(done) => done,
            Err(_) => {
                warn(hwnd, "Windows couldn't recycle the file.");
                false
            }
        }
    }
}
fn fs_regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn dib(photo: &Photo, turns: u8) -> Vec<u8> {
    let image = &photo.image;
    let (w, h) = (image.width as usize, image.height as usize);
    let (width, height) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    // CF_DIB, top-down 32-bit BI_RGB. Composite premultiplied alpha on white.
    let mut out = vec![0; 40 + image.pixels.len()];
    for (i, n) in [40i32, width as i32, -(height as i32), 0x00200001]
        .iter()
        .enumerate()
    {
        out[i * 4..][..4].copy_from_slice(&n.to_le_bytes());
    }
    for (i, px) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let j = match turns % 4 {
            1 => x * h + h - 1 - y,
            2 => w * h - 1 - i,
            3 => (w - 1 - x) * h + y,
            _ => i,
        };
        let dst = &mut out[40 + 4 * j..][..4];
        for k in 0..3 {
            dst[k] = px[k].saturating_add(255 - px[3]);
        }
        dst[3] = 255;
    }
    out
}

pub fn copy(hwnd: HWND, path: &Path, image: Option<(&Photo, u8)>) {
    let (format, bytes): (u32, Vec<u8>) = match image {
        Some((photo, turns)) => (8, dib(photo, turns)),
        None => (
            13,
            wide(path).into_iter().flat_map(u16::to_le_bytes).collect(),
        ),
    };
    // SAFETY: transfer GMEM_MOVEABLE ownership only on successful SetClipboardData.
    let copied = unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if mem.is_null() {
            false
        } else {
            let ptr = GlobalLock(mem);
            let mut ok = false;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
                GlobalUnlock(mem);
                if OpenClipboard(hwnd) != 0 {
                    ok = EmptyClipboard() != 0 && !SetClipboardData(format, mem).is_null();
                    CloseClipboard();
                }
            }
            if !ok {
                GlobalFree(mem);
            }
            ok
        }
    };
    if !copied {
        warn(hwnd, "Couldn't copy to the clipboard. Try again.");
    }
}
