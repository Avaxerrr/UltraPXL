//! Windows file dialogs, Explorer, Recycle Bin, printing and clipboard.
mod print;
mod recycle;
use crate::runtime::{Photo, Revision, revision};
pub use print::print;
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

pub enum GitHubPage {
    BugReport,
    Author,
    Releases,
}

impl GitHubPage {
    pub fn url(&self) -> &'static str {
        match self {
            Self::BugReport => {
                "https://github.com/Avaxerrr/UltraPXL/issues/new?template=bug_report.md"
            }
            Self::Author => "https://github.com/Avaxerrr",
            Self::Releases => "https://github.com/Avaxerrr/UltraPXL/releases",
        }
    }

    pub fn open(&self, hwnd: HWND) -> bool {
        open_github(hwnd, self.url())
    }
}

pub fn download_release(hwnd: HWND, version: &str) -> bool {
    let Ok(version) = semver::Version::parse(version) else {
        return false;
    };
    let asset = if crate::prefs::portable() {
        "Portable-x64.zip"
    } else {
        "Setup-x64.exe"
    };
    open_github(
        hwnd,
        &format!(
            "{}/download/v{version}/UltraPXL-{version}-{asset}",
            GitHubPage::Releases.url()
        ),
    )
}

fn open_github(hwnd: HWND, url: &str) -> bool {
    // SAFETY: callers construct fixed GitHub links, and the UTF-16
    // buffer stays alive for the entire call.
    unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

pub fn report_bug(hwnd: HWND) {
    let page = GitHubPage::BugReport;
    if !page.open(hwnd) {
        warn(
            hwnd,
            &format!(
                "Couldn't open the browser. Visit this address to report a bug.\n\n{}",
                page.url()
            ),
        );
    }
}

pub fn default_apps(hwnd: HWND) {
    // SAFETY: launch only the Windows Default Apps page. Windows owns
    // the user's selection and any association changes.
    if unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            w!("ms-settings:defaultapps"),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize
        <= 32
    {
        warn(hwnd, "Open Windows Settings, then Apps → Default apps.");
    }
}

pub fn open(hwnd: HWND, subtitles: bool) -> Option<PathBuf> {
    let mut name = vec![0u16; 32768];
    let patterns = ultrapxl_image::EXTENSIONS
        .iter()
        .chain(ultrapxl_image::RAW_EXTENSIONS)
        .map(|x| format!("*.{x}"))
        .collect::<Vec<_>>()
        .join(";");
    let video = crate::runtime::video::EXTENSIONS
        .iter()
        .map(|x| format!("*.{x}"))
        .collect::<Vec<_>>()
        .join(";");
    let audio = crate::runtime::audio::EXTENSIONS
        .iter()
        .map(|e| format!("*.{e}"))
        .collect::<Vec<_>>()
        .join(";");
    let filter = if subtitles {
        wide("Subtitles\0*.srt;*.ass;*.ssa;*.vtt;*.sub;*.idx;*.sup\0")
    } else {
        wide(format!(
            "All supported media\0{patterns};{video};{audio};*.upxl\0UltraPXL edits\0*.upxl\0Audio and playlists\0{audio}\0Images\0{patterns}\0Videos\0{video}\0All files\0*.*\0"
        ))
    };
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrTitle: if subtitles {
            w!("Load subtitles")
        } else {
            w!("Open media")
        },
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
pub fn save_playlist(hwnd: HWND) -> Option<PathBuf> {
    let mut name = wide("Queue.m3u8");
    name.resize(32768, 0);
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrFilter: w!("UTF-8 playlist\0*.m3u8;*.m3u\0"),
        lpstrDefExt: w!("m3u8"),
        lpstrTitle: w!("Save play queue"),
        Flags: OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: the modal call borrows a live writable name and terminated strings.
    if unsafe { GetSaveFileNameW(&mut spec) } == 0 {
        return None;
    }
    let path = from_buffer(name);
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u8") || e.eq_ignore_ascii_case("m3u"))
    {
        warn(hwnd, "Choose a .m3u8 or .m3u filename for the queue.");
        return None;
    }
    Some(path)
}
pub fn save_frame(hwnd: HWND, movie: &Path, time: f64) -> Option<PathBuf> {
    let stem = movie
        .file_stem()?
        .to_string_lossy()
        .chars()
        .take(96)
        .collect::<String>();
    let mut name = wide(format!("{stem} - {:.3}s.png", time));
    name.resize(32768, 0);
    let folder = wide(movie.parent()?);
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrInitialDir: folder.as_ptr(),
        lpstrFilter: w!("PNG image\0*.png\0"),
        lpstrDefExt: w!("png"),
        lpstrTitle: w!("Save video frame"),
        Flags: OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: the filter is double-terminated and the dialog borrows
    // the initial folder and writable name for this call only.
    if unsafe { GetSaveFileNameW(&mut spec) } == 0 {
        return None;
    }
    let path = from_buffer(name);
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        warn(hwnd, "Choose a .png filename for the video frame.");
        return None;
    }
    Some(path)
}

fn from_buffer(mut data: Vec<u16>) -> PathBuf {
    data.truncate(data.iter().position(|x| *x == 0).unwrap_or(data.len()));
    std::ffi::OsString::from_wide(&data).into()
}

pub fn dropped(drop: HDROP) -> Vec<PathBuf> {
    // SAFETY: WM_DROPFILES transfers one HDROP. Read the paths while the
    // handle is owned by this call, then release it exactly once.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        let mut files = Vec::new();
        for index in 0..count {
            let len = DragQueryFileW(drop, index, null_mut(), 0);
            let mut data = vec![0; len as usize + 1];
            if DragQueryFileW(drop, index, data.as_mut_ptr(), len + 1) == 0 {
                continue;
            }
            let path = from_buffer(data);
            let audio = crate::runtime::audio::song(&path);
            if audio || files.is_empty() {
                files.push(path)
            }
            if !audio && files.len() == 1 && index == 0 {
                break;
            }
        }
        DragFinish(drop);
        files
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
    if !recycle::matches(path, expected) {
        warn(
            hwnd,
            "Recycling requires an unchanged local file on a fixed drive. Reload to check the current file.",
        );
        return false;
    }
    let data = wide(path);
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
        if !recycle::matches(path, expected) {
            warn(hwnd, "The file changed or is unavailable. Reopen it first.");
            return false;
        }
        let run = || -> windows::core::Result<bool> {
            let item: IShellItem =
                SHCreateItemFromParsingName(windows::core::PCWSTR(data.as_ptr()), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOwnerWindow(windows::Win32::Foundation::HWND(hwnd))?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | FOF_ALLOWUNDO)?;
            let guard = recycle::guard(path, expected);
            op.DeleteItem(&item, &guard)?;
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

pub fn open_with(hwnd: HWND, path: &Path) {
    let data = wide(path);
    let info = OPENASINFO {
        pcszFile: data.as_ptr(),
        pcszClass: null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    // SAFETY: let the system select the app. No shell command string or
    // default association change. The path outlives the modal dialog.
    unsafe {
        SHOpenWithDialog(hwnd, &info);
    }
}

pub fn wallpaper(hwnd: HWND, path: &Path, expected: Revision) {
    use windows::{
        Win32::{
            System::Com::{CLSCTX_ALL, CoCreateInstance},
            UI::Shell::{DesktopWallpaper, IDesktopWallpaper},
        },
        core::PCWSTR,
    };
    let prompt = wide(format!(
        "Set the original file as wallpaper on all displays?\n\n{}",
        path.display()
    ));
    // SAFETY: the UI thread owns the modal confirmation and COM apartment.
    // A null monitor selects all displays. The filename lives through the call.
    unsafe {
        if MessageBoxW(
            hwnd,
            prompt.as_ptr(),
            w!("UltraPXL"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) != IDYES
        {
            return;
        }
        if revision(path) != Some(expected) {
            warn(hwnd, "This file changed. Reload it first.");
            return;
        }
        let file = wide(path);
        let result: windows::core::Result<IDesktopWallpaper> =
            CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL);
        if result
            .and_then(|wall| wall.SetWallpaper(PCWSTR::null(), PCWSTR(file.as_ptr())))
            .is_err()
        {
            warn(hwnd, "Windows couldn't apply this file as wallpaper.");
        }
    }
}

const HEADER: usize = 40;
const V5_HEADER: usize = 124;

pub fn copy_alpha(hwnd: HWND, photo: &Photo, turns: u8) {
    // CF_DIBV5 is a separate explicit operation. Avoid keeping a second
    // full-resolution bitmap alongside the regular white-background copy.
    clipboard(hwnd, 17, V5_HEADER + photo.image.bgra_len(), |dst| {
        write_alpha_dib(&photo.image, turns, dst)
    });
}

fn write_alpha_dib(image: &ultrapxl_image::Frame, turns: u8, out: &mut [u8]) {
    let (w, h) = if turns.is_multiple_of(2) {
        (image.width, image.height)
    } else {
        (image.height, image.width)
    };
    out[..V5_HEADER].fill(0);
    // BITMAPV5HEADER, top-down BI_BITFIELDS with explicit BGRA masks,
    // sRGB and LCS_GM_IMAGES. Editors expect straight channel values.
    for (i, v) in [
        (0, 124u32),
        (1, w),
        (2, (-(h as i32)) as u32),
        (3, 0x00200001),
        (4, 3),
        (5, image.bgra_len() as u32),
        (10, 0xff0000),
        (11, 0xff00),
        (12, 0xff),
        (13, 0xff000000),
        (14, 0x73524742),
        (27, 4),
    ] {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    write_pixels(image, turns, &mut out[V5_HEADER..], |[b, g, r, a]| {
        if a == 0 || a == 255 {
            return [b, g, r, a];
        }
        let expand =
            |v: u8| ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
        [expand(b), expand(g), expand(r), a]
    });
}

fn write_dib(image: &ultrapxl_image::Frame, turns: u8, out: &mut [u8]) {
    let (w, h) = (image.width as usize, image.height as usize);
    let (width, height) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    // CF_DIB, top-down 32-bit BI_RGB. Composite premultiplied alpha on white.
    out[..HEADER].fill(0);
    for (i, n) in [40i32, width as i32, -(height as i32), 0x00200001]
        .iter()
        .enumerate()
    {
        out[i * 4..][..4].copy_from_slice(&n.to_le_bytes());
    }
    write_pixels(image, turns, &mut out[HEADER..], |[b, g, r, a]: [u8; 4]| {
        let white = 255 - a;
        [
            b.saturating_add(white),
            g.saturating_add(white),
            r.saturating_add(white),
            255,
        ]
    });
}
fn write_pixels(
    image: &ultrapxl_image::Frame,
    turns: u8,
    bits: &mut [u8],
    convert: impl Fn([u8; 4]) -> [u8; 4],
) {
    let (w, h) = (image.width as usize, image.height as usize);
    if turns.is_multiple_of(2) {
        if let Some(src) = image.as_bgra() {
            let dst = bits.as_chunks_mut::<4>().0;
            let src = src.as_chunks::<4>().0;
            if turns.is_multiple_of(4) {
                for (to, from) in dst.iter_mut().zip(src) {
                    *to = convert(*from);
                }
            } else {
                for (to, from) in dst.iter_mut().rev().zip(src) {
                    *to = convert(*from);
                }
            }
        } else {
            // Compact frames are opaque. Expand directly into the DIB.
            image.copy_region(0, 0, image.width, bits);
            if !turns.is_multiple_of(4) {
                bits.as_chunks_mut::<4>().0.reverse();
            }
        }
        return;
    }
    // Rotate small blocks so both the source and destination are accessed
    // in short adjacent runs, with only 16 KiB of extra space.
    const EDGE: usize = 64;
    let mut tile = [0; EDGE * EDGE * 4];
    let dst = bits.as_chunks_mut::<4>().0;
    let clockwise = turns % 4 == 1;
    for y in (0..h).step_by(EDGE) {
        let rows = (h - y).min(EDGE);
        for x in (0..w).step_by(EDGE) {
            let cols = (w - x).min(EDGE);
            let block = &mut tile[..rows * cols * 4];
            image.copy_region(x as u32, y as u32, cols as u32, block);
            let src = block.as_chunks::<4>().0;
            for i in 0..cols {
                let start = if clockwise {
                    (x + i) * h + h - y - rows
                } else {
                    (w - 1 - x - i) * h + y
                };
                for (j, pixel) in dst[start..start + rows].iter_mut().enumerate() {
                    let row = if clockwise { rows - 1 - j } else { j };
                    *pixel = convert(src[row * cols + i]);
                }
            }
        }
    }
}

pub fn copy(hwnd: HWND, path: &Path, image: Option<(&Photo, u8)>) {
    if let Some((photo, turns)) = image {
        // Write directly into the Windows clipboard block. A staging Vec
        // would briefly duplicate the full-resolution image again.
        clipboard(hwnd, 8, HEADER + photo.image.bgra_len(), |dst| {
            write_dib(&photo.image, turns, dst)
        });
    } else {
        let path = wide(path);
        clipboard(hwnd, 13, path.len() * 2, |dst| {
            for (unit, c) in dst.as_chunks_mut::<2>().0.iter_mut().zip(path) {
                *unit = c.to_le_bytes();
            }
        });
    }
}

pub fn copy_frame(hwnd: HWND, frame: &ultrapxl_image::Frame) -> bool {
    clipboard(hwnd, 8, HEADER + frame.bgra_len(), |dst| {
        write_dib(frame, 0, dst)
    })
}

fn clipboard(hwnd: HWND, format: u32, size: usize, fill: impl FnOnce(&mut [u8])) -> bool {
    // SAFETY: give Windows the moveable block only on successful publication.
    let copied = transfer_block(size, fill, |mem| unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(format, mem).is_null();
        CloseClipboard();
        ok
    });
    if !copied {
        warn(hwnd, "Couldn't copy to the clipboard. Try again.");
    }
    copied
}

// Returning false leaves ownership here. This also lets the integration
// test examine a real Win32 block without changing the user's clipboard.
fn transfer_block(
    size: usize,
    fill: impl FnOnce(&mut [u8]),
    publish: impl FnOnce(HGLOBAL) -> bool,
) -> bool {
    // SAFETY: the handle stays live and exclusively locked while filling.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size);
        if mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(mem);
        if !ptr.is_null() {
            fill(std::slice::from_raw_parts_mut(ptr.cast(), size));
            GlobalUnlock(mem);
            if publish(mem) {
                return true;
            }
        }
        GlobalFree(mem);
        false
    }
}
#[test]
fn captured_png_becomes_a_full_size_top_down_clipboard_dib() {
    let image = ultrapxl_image::Decoder::video_frame(
        include_bytes!("../../ultrapxl-image/tests/fixtures/grid.png"),
        24,
        &ultrapxl_image::Cancellation::default(),
    )
    .unwrap();
    let size = HEADER + image.bgra_len();
    let mut dib = Vec::new();
    assert!(!transfer_block(
        size,
        |b| write_dib(&image, 0, b),
        |mem| {
            // SAFETY: inspect the live block before the simulated rejected transfer.
            unsafe {
                assert!(GlobalSize(mem) >= size);
                let ptr = GlobalLock(mem);
                assert!(!ptr.is_null());
                dib.extend_from_slice(std::slice::from_raw_parts(ptr.cast::<u8>(), size));
                GlobalUnlock(mem);
            }
            false
        }
    ));
    assert_eq!(&dib[4..8], &3i32.to_le_bytes());
    assert_eq!(&dib[8..12], &(-2i32).to_le_bytes());
    for y in 0..image.height {
        for x in 0..image.width {
            let [b, g, r, a] = image.pixel(x, y);
            let i = HEADER + 4 * (y * image.width + x) as usize;
            assert_eq!(
                &dib[i..i + 4],
                &[b + (255 - a), g + (255 - a), r + (255 - a), 255]
            );
        }
    }
}

#[test]
fn clipboard_writes_full_oriented_pixels_directly() {
    let image = ultrapxl_image::Image {
        width: 3,
        height: 2,
        pixels: vec![
            1, 2, 3, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255, 5, 0, 0, 255, 0, 0, 0, 0,
        ],
    }
    .into();
    let mut buf = [0xaa; HEADER + 24];
    for (t, expected) in [
        [1, 2, 3, 4, 5, 255],
        [4, 1, 5, 2, 255, 3],
        [255, 5, 4, 3, 2, 1],
        [3, 255, 2, 5, 1, 4],
    ]
    .into_iter()
    .enumerate()
    {
        write_dib(&image, t as u8, &mut buf);
        let (w, h): (i32, i32) = if t.is_multiple_of(2) {
            (3, -2)
        } else {
            (2, -3)
        };
        assert_eq!(buf[4..8], w.to_le_bytes());
        assert_eq!(buf[8..12], h.to_le_bytes());
        assert_eq!(buf[16..HEADER], [0; HEADER - 16]);
        let px = buf[HEADER..].as_chunks::<4>().0;
        assert!(px.iter().map(|p| p[0]).eq(expected));
        assert!(px.contains(&[1, 2, 3, 255]));
        assert!(px.contains(&[255; 4]));
    }
}

#[test]
fn compact_clipboard_rotates_partial_blocks_without_losing_pixels() {
    let (w, h) = (131usize, 73usize);
    let gray: Vec<_> = (0..w * h).map(|i| i as u8).collect();
    let frame = ultrapxl_image::Frame::from_gray(w as u32, h as u32, gray).unwrap();
    assert!(frame.as_bgra().is_none());
    let mut out = vec![0; HEADER + frame.bgra_len()];
    assert_eq!(out.len(), HEADER + w * h * 4);
    for turn in 0..4 {
        write_dib(&frame, turn, &mut out);
        let pixels = out[HEADER..].as_chunks::<4>().0;
        for y in 0..h {
            for x in 0..w {
                let i = [
                    y * w + x,
                    x * h + h - 1 - y,
                    (h - y) * w - 1 - x,
                    (w - 1 - x) * h + y,
                ];
                let v = (y * w + x) as u8;
                assert_eq!(pixels[i[turn as usize]], [v, v, v, 255]);
            }
        }
    }
}

#[test]
fn v5_clipboard_keeps_alpha_in_all_rotations() {
    let image = ultrapxl_image::Image {
        width: 2,
        height: 1,
        pixels: vec![0, 0, 0, 0, 32, 64, 128, 128],
    }
    .into();
    let mut dib = [0u8; V5_HEADER + 8];
    for turn in 0..4 {
        write_alpha_dib(&image, turn, &mut dib);
        assert_eq!(&dib[52..56], &0xff000000u32.to_le_bytes());
        assert_eq!(dib[4], if turn % 2 == 0 { 2 } else { 1 });
        let colors = dib[V5_HEADER..].as_chunks::<4>().0;
        assert_eq!(colors[usize::from(turn < 2)], [64, 128, 255, 128]);
        assert_eq!(colors[usize::from(turn >= 2)], [0; 4]);
    }
}
