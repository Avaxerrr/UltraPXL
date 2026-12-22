//! A disabled sibling of the embedded video HWND keeps the hover preview
//! above the picture without changing its size, input focus or playback.
use super::*;
use crate::{runtime::video::preview::Timeline as Worker, settings::paint::Canvas};
use std::sync::Arc;
use ultrapxl_image::Frame;
use windows_sys::Win32::{System::SystemServices::SS_OWNERDRAW, UI::Controls::DRAWITEMSTRUCT};

pub(super) const ID: usize = 0x4f21;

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
    label: String,
}

impl Timeline {
    fn update(&mut self, parent: HWND, v: &Viewer) -> Option<([i32; 4], bool)> {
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
        self.label = label;
        Some((bounds, changed))
    }
}

pub(super) fn sync(parent: HWND) {
    let change = with(|app| {
        let state = &mut app.timeline;
        let v = &app.viewer;
        let next = state.update(parent, v);
        let Some((bounds, changed)) = next else {
            return state.bounds.take().map(|_| (state.hwnd, None));
        };
        if state.bounds.replace(bounds) == Some(bounds) && !changed {
            return None;
        }
        Some((state.hwnd, Some(bounds)))
    });
    let Some((mut hwnd, bounds)) = change else {
        return;
    };
    // SAFETY: the UI thread owns the static control and parent. Creation,
    // visibility and size changes may re-enter the window procedure.
    unsafe {
        let Some([left, top, width, height]) = bounds else {
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_HIDE);
            }
            return;
        };
        if hwnd.is_null() {
            hwnd = CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                w!("STATIC"),
                null(),
                WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | SS_OWNERDRAW,
                0,
                0,
                width,
                height,
                parent,
                ID as HMENU,
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            with(|app| app.timeline.hwnd = hwnd);
        }
        SetWindowPos(
            hwnd,
            HWND_TOP,
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(hwnd, null(), 0);
    }
}

pub(super) fn draw(item: &DRAWITEMSTRUCT) {
    let Some((image, label, colors)) = with(|app| {
        let state = &app.timeline;
        let (_, image) = state.hover.as_ref()?.frame.as_ref()?;
        let colors = app
            .viewer
            .contrast
            .map_or_else(|| ui::Palette::new(app.viewer.dark), |c| c.0);
        Some((image.clone(), state.label.clone(), colors))
    }) else {
        return;
    };
    let Some(pixels) = image.as_bgra() else {
        return;
    };
    let dc = item.hDC;
    let canvas = Canvas::new(item.hwndItem, dc);
    let mut r = item.rcItem;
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
