//! Print the full, oriented image through the native printer chooser.
use super::{HEADER, warn, write_dib};
use std::{borrow::Cow, ptr::null_mut};
use ultrapxl_image::Frame;
use windows_sys::{
    Win32::{
        Foundation::{ERROR_CANCELLED, GetLastError, GlobalFree, HWND},
        Graphics::Gdi::*,
        Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
        UI::Controls::Dialogs::*,
    },
    core::w,
};

pub fn print(hwnd: HWND, image: &Frame, turns: u8) {
    let mut choice = PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        hwndOwner: hwnd,
        Flags: PD_RETURNDC
            | PD_NOSELECTION
            | PD_NOPAGENUMS
            | PD_HIDEPRINTTOFILE
            | PD_USEDEVMODECOPIESANDCOLLATE,
        nMinPage: 1,
        nMaxPage: 1,
        nFromPage: 1,
        nToPage: 1,
        nCopies: 1,
        ..Default::default()
    };
    // SAFETY: modal chooser on the window thread. The initially empty
    // handles it returns are ours to release even on cancellation.
    let result = unsafe {
        let result = if PrintDlgW(&mut choice) == 0 {
            if CommDlgExtendedError() == 0 {
                Ok(())
            } else {
                Err("Windows couldn't open the print dialog. Check the available printers.")
            }
        } else if choice.hDC.is_null() {
            Err("Windows couldn't connect to the selected printer.")
        } else {
            submit(choice.hDC, image, turns)
        };
        if !choice.hDC.is_null() {
            DeleteDC(choice.hDC);
        }
        for block in [choice.hDevNames, choice.hDevMode] {
            if !block.is_null() {
                GlobalFree(block);
            }
        }
        result
    };
    if let Err(msg) = result {
        warn(hwnd, msg);
    }
}

// Use physical proportions even when horizontal and vertical printer DPI differ.
fn fit([w, h]: [i32; 2], [page_w, page_h]: [i32; 2], [dpi_x, dpi_y]: [i32; 2]) -> Option<[i32; 4]> {
    if [w, h, page_w, page_h, dpi_x, dpi_y]
        .into_iter()
        .any(|n| n <= 0)
    {
        return None;
    }
    let x = f64::from(w) * f64::from(dpi_x);
    let y = f64::from(h) * f64::from(dpi_y);
    let scale = (f64::from(page_w) / x).min(f64::from(page_h) / y);
    let width = ((scale * x).round() as i32).clamp(1, page_w);
    let height = ((scale * y).round() as i32).clamp(1, page_h);
    Some([(page_w - width) / 2, (page_h - height) / 2, width, height])
}

struct Page<'a> {
    size: [i32; 2],
    pixels: Cow<'a, [u8]>,
}

impl<'a> Page<'a> {
    fn new(image: &'a Frame, turns: u8) -> Result<Self, &'static str> {
        let (w, h) = (image.width as i32, image.height as i32);
        let pixels = image.as_bgra();
        if w <= 0 || h <= 0 || pixels.is_some_and(|p| p.len() != w as usize * h as usize * 4) {
            return Err("Invalid image layout.");
        }
        if turns.is_multiple_of(4)
            && let Some(pixels) = pixels
            && pixels.as_chunks::<4>().0.iter().all(|c| c[3] == 255)
        {
            return Ok(Self {
                size: [w, h],
                pixels: Cow::Borrowed(pixels),
            });
        }
        // Reuse the clipboard's rotation and white alpha background.
        let mut bytes = Vec::new();
        let size = HEADER + image.bgra_len();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| "Insufficient memory to prepare this print.")?;
        bytes.resize(size, 0);
        write_dib(image, turns, &mut bytes);
        Ok(Self {
            size: if turns.is_multiple_of(2) {
                [w, h]
            } else {
                [h, w]
            },
            pixels: Cow::Owned(bytes),
        })
    }

    fn draw(&self, dc: HDC, [x, y, w, h]: [i32; 4]) -> bool {
        let [width, height] = self.size;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let bits = match &self.pixels {
            Cow::Borrowed(rgb) => *rgb,
            Cow::Owned(dib) => &dib[HEADER..],
        };
        // SAFETY: live DC, top-down 32-bit image with exactly width*height*4
        // initialized bytes. StretchDIBits consumes the pixels synchronously.
        unsafe {
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            StretchDIBits(
                dc,
                x,
                y,
                w,
                h,
                0,
                0,
                width,
                height,
                bits.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            ) > 0
        }
    }
}

fn submit(dc: HDC, image: &Frame, turns: u8) -> Result<(), &'static str> {
    let page = Page::new(image, turns)?;
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("UltraPXL photo"),
        ..Default::default()
    };
    // SAFETY: the caller owns the printer DC for this entire call. Begin a
    // single page only after confirmation and abort any incomplete job.
    unsafe {
        let area = fit(
            page.size,
            [
                GetDeviceCaps(dc, HORZRES as i32),
                GetDeviceCaps(dc, VERTRES as i32),
            ],
            [
                GetDeviceCaps(dc, LOGPIXELSX as i32),
                GetDeviceCaps(dc, LOGPIXELSY as i32),
            ],
        )
        .ok_or("The printer reported an invalid printable area.")?;
        if StartDocW(dc, &doc) <= 0 {
            if GetLastError() == ERROR_CANCELLED {
                return Ok(());
            }
            return Err("Windows couldn't start the print job.");
        }
        if StartPage(dc) <= 0 || !page.draw(dc, area) || EndPage(dc) <= 0 || EndDoc(dc) <= 0 {
            AbortDoc(dc);
            return Err("Windows couldn't complete the print job.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_fit_centers_without_cropping_or_stretching() {
        assert_eq!(
            fit([4, 3], [1200, 1500], [300, 300]),
            Some([0, 300, 1200, 900])
        );
        assert_eq!(
            fit([3, 4], [1500, 1200], [300, 300]),
            Some([300, 0, 900, 1200])
        );
        assert_eq!(
            fit([1, 1], [1500, 1500], [600, 300]),
            Some([0, 375, 1500, 750])
        );
        assert_eq!(fit([1, 16384], [1, 1], [300, 300]), Some([0, 0, 1, 1]));
        assert_eq!(fit([2, 3], [0, 500], [300, 300]), None);
        assert_eq!(fit([2, 3], [100, 500], [0, 300]), None);
    }

    #[test]
    fn compact_print_uses_full_oriented_page() {
        let frame = Frame::from_rgb(2, 1, vec![10, 20, 30, 40, 50, 60]).unwrap();
        let page = Page::new(&frame, 3).unwrap();
        assert_eq!(page.size, [1, 2]);
        assert_eq!(&page.pixels[HEADER..], &[60, 50, 40, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn printing_draws_oriented_pixels_to_memory_without_a_printer() {
        let pair = |second| {
            Frame::from(ultrapxl_image::Image {
                width: 2,
                height: 1,
                pixels: [[0, 0, 255, 255], second].concat(),
            })
        };
        assert!(matches!(
            Page::new(&pair([255, 0, 0, 255]), 0).unwrap().pixels,
            Cow::Borrowed(_)
        ));
        let image = pair([0; 4]);
        let page = Page::new(&image, 1).unwrap();
        assert_eq!(page.size, [1, 2]);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: -2,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: use only a temporary memory DC. Restore the old object
        // before freeing the DIB section, then release the DC.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut bits = null_mut();
            let target = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!target.is_null());
            let old = SelectObject(dc, target);
            let drawn = page.draw(dc, [0, 0, 1, 2]);
            let colors = [GetPixel(dc, 0, 0), GetPixel(dc, 0, 1)];
            SelectObject(dc, old);
            DeleteObject(target);
            DeleteDC(dc);
            assert!(drawn);
            assert_eq!(colors, [0x0000ff, 0xffffff]);
        }
    }
}
