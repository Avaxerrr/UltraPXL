//! The playback surface belongs to another process. Give the preview its
//! own composited bitmap so moving it never copies pixels from the video.
use super::*;
use crate::{runtime::video::preview::Timeline as Worker, settings::paint::Canvas};
use std::sync::Arc;
use ultrapxl_image::Frame;

struct Hover {
    generation: u64,
    worker: Worker,
    frame: Option<(u64, Arc<Frame>)>,
}

#[derive(Default)]
pub(super) struct Timeline {
    hwnd: HWND,
    hover: Option<Hover>,
    bounds: Option<[i32; 4]>,
}

impl Timeline {
    fn update(&mut self, parent: HWND, v: &Viewer) -> Option<([i32; 4], bool, String)> {
        let Some(video) = v.video().filter(|s| s.ready && s.preview.is_some()) else {
            self.hover = None;
            return None;
        };
        if v.error.is_some() || v.pressed.is_some() || (v.fullscreen && !v.chrome) {
            self.hover = None;
            return None;
        }
        let fraction = video.preview?;
        let generation = v.gallery.generation();
        if self
            .hover
            .as_ref()
            .is_none_or(|h| h.generation != generation)
        {
            self.hover = Some(Hover {
                generation,
                worker: Worker::start(parent as usize, v.gallery.current()?.to_owned())?,
                frame: None,
            });
        }
        let hover = self.hover.as_mut()?;
        let new_frame = hover.worker.update(fraction, video.duration);
        let changed = new_frame.is_some();
        if changed {
            hover.frame = new_frame;
        }
        let (ms, _) = hover.frame.as_ref()?;
        let (bounds, label) = v.model().timeline_preview(v.scale, *ms)?;
        Some((bounds, changed, label))
    }
}

pub(super) fn clear(parent: HWND) {
    if with(|app| app.viewer.preview_seek(None) || app.timeline.bounds.is_some()) {
        sync(parent);
        repaint(parent);
    }
}

pub(super) fn sync(parent: HWND) {
    let change = with(|app| {
        let state = &mut app.timeline;
        let v = &app.viewer;
        let Some((bounds, changed, label)) = state.update(parent, v) else {
            return state.bounds.take().map(|_| (state.hwnd, None));
        };
        if state.bounds == Some(bounds) && !changed {
            return None;
        }
        let (_, frame) = state.hover.as_ref()?.frame.as_ref()?;
        let colors = v.contrast.map_or_else(|| ui::Palette::new(v.dark), |c| c.0);
        Some((state.hwnd, Some((bounds, frame.clone(), label, colors))))
    });
    let Some((mut hwnd, next)) = change else {
        return;
    };
    // SAFETY: the disabled tool window is owned and destroyed by the viewer.
    // Keep window operations outside App borrows because they can re-enter.
    unsafe {
        let Some((bounds, image, label, colors)) = next else {
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_HIDE);
            }
            return;
        };
        if hwnd.is_null() {
            hwnd = overlay(parent);
            if hwnd.is_null() {
                return;
            }
            with(|app| app.timeline.hwnd = hwnd);
        }
        let [x, y, cx, cy] = bounds;
        let mut position = POINT { x, y };
        let visible = ClientToScreen(parent, &mut position) != 0
            && present(hwnd, position, SIZE { cx, cy }, &image, &label, colors);
        with(|app| app.timeline.bounds = visible.then_some(bounds));
        ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

fn overlay(parent: HWND) -> HWND {
    // SAFETY: the static window has no user data. The owner destroys it.
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            null(),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            null_mut(),
            null(),
        )
    }
}

fn present(
    hwnd: HWND,
    position: POINT,
    size: SIZE,
    image: &Frame,
    label: &str,
    colors: ui::Palette,
) -> bool {
    let Some(pixels) = image.as_bgra() else {
        return false;
    };
    // SAFETY: draw the whole opaque preview offscreen. Submit its position
    // and pixels together, then restore and release all borrowed GDI objects.
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return false;
        }
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, size.cx, size.cy);
        ReleaseDC(null_mut(), screen);
        let mut ok = false;
        if !dc.is_null() && !bitmap.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                let rect = RECT {
                    right: size.cx,
                    bottom: size.cy,
                    ..Default::default()
                };
                draw(hwnd, dc, rect, image, pixels, label, colors);
                ok = UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    &position,
                    &size,
                    dc,
                    &POINT::default(),
                    0,
                    null(),
                    ULW_OPAQUE,
                ) != 0;
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        ok
    }
}

fn draw(
    hwnd: HWND,
    dc: HDC,
    mut r: RECT,
    image: &Frame,
    pixels: &[u8],
    label: &str,
    colors: ui::Palette,
) {
    let canvas = Canvas::new(hwnd, dc);
    canvas.panel(r, 0, colors.title, colors.accent);
    let pad = canvas.px(4);
    let bottom = r.bottom - canvas.px(24);
    let scale = ((r.right - 2 * pad) as f32 / image.width as f32)
        .min((bottom - pad) as f32 / image.height as f32);
    let w = (scale * image.width as f32).round() as i32;
    let h = (scale * image.height as f32).round() as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.width as i32,
            biHeight: -(image.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the frame owns tightly packed BGRA rows and outlives this
    // synchronous draw. Canvas restores the borrowed DC.
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            (r.right - w) / 2,
            pad + (bottom - pad - h) / 2,
            w,
            h,
            0,
            0,
            image.width as i32,
            image.height as i32,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
    r.top = bottom;
    let text = wide(label);
    // SAFETY: restore the borrowed font before deleting our caption font.
    unsafe {
        let font = CreateFontW(
            -canvas.px(13),
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dc, font);
        canvas.text(&text[..text.len() - 1], r, colors.text, DT_CENTER);
        SelectObject(dc, old);
        DeleteObject(font);
    }
}

#[test]
fn timeline_updates_replace_the_entire_bitmap_and_move_without_activation() {
    use crate::settings::paint::bgr;
    let colors = ui::Palette::new(true);
    let _smoothing = crate::settings::paint::Smoothing::start();
    let sample = |width, height, pixel: [u8; 4]| {
        Frame::from(ultrapxl_image::Image {
            width,
            height,
            pixels: pixel.repeat((width * height) as usize),
        })
    };
    let wide = sample(16, 9, [0, 0, 255, 255]);
    let tall = sample(9, 16, [255, 0, 0, 255]);
    // SAFETY: private, never-shown layered window and offscreen test DC.
    unsafe {
        let hwnd = overlay(null_mut());
        assert!(!hwnd.is_null());
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let required = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        assert_eq!(style & required, required);
        let size = SIZE { cx: 328, cy: 236 };
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, size.cx, size.cy);
        let old = SelectObject(dc, bitmap);
        ReleaseDC(null_mut(), screen);
        let rect = RECT {
            right: size.cx,
            bottom: size.cy,
            ..Default::default()
        };
        for (x, image) in [(20, &wide), (94, &tall), (66, &wide), (20, &tall)] {
            assert!(present(
                hwnd,
                POINT { x, y: 20 },
                size,
                image,
                "0:01.000",
                colors
            ));
            let mut bounds = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &mut bounds), 0);
            assert_eq!((bounds.left, bounds.right - bounds.left), (x, size.cx));
            draw(
                hwnd,
                dc,
                rect,
                image,
                image.as_bgra().unwrap(),
                "0:01.000",
                colors,
            );
            let portrait = image.height > image.width;
            assert_eq!(
                GetPixel(dc, 164, 96),
                if portrait {
                    bgr(0x0000ff)
                } else {
                    bgr(0xff0000)
                }
            );
            assert_eq!(
                GetPixel(dc, 60, 96),
                if portrait {
                    bgr(colors.title)
                } else {
                    bgr(0xff0000)
                }
            );
        }
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        DestroyWindow(hwnd);
    }
}
