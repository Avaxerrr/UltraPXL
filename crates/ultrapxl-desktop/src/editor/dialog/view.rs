use super::*;
use crate::ui::Palette;
// GDI+ fills the rounded border and interior in separate passes. A
// composited dialog can still expose these passes when native controls
// repaint during a drag. Reuse one bitmap for the lifetime of this size.
pub(super) struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    size: (i32, i32),
}
impl Surface {
    fn new(dest: HDC, size: (i32, i32)) -> Option<Self> {
        // SAFETY: the destination DC is borrowed only during construction.
        // The memory DC owns the selection until Drop restores it.
        unsafe {
            let dc = CreateCompatibleDC(dest);
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateCompatibleBitmap(dest, size.0, size.1);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let original = SelectObject(dc, bitmap);
            if original.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                original,
                size,
            })
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: deselect the bitmap before releasing either owned handle.
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub(super) fn blend(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        (((a >> shift) & 255) * (100 - percent) + ((b >> shift) & 255) * percent) / 100
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}
pub(super) fn label(c: &Canvas, s: &str, r: RECT, ink: u32, align: u32) {
    if s.is_empty() {
        return;
    }
    let text: Vec<_> = s.encode_utf16().collect();
    c.text(&text, r, ink, DT_NOPREFIX | DT_END_ELLIPSIS | align)
}
fn clock(sec: f64) -> String {
    let ms = (sec * 1000.).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, (ms / 1000) % 60, ms % 1000)
}
pub(super) fn x_at(r: RECT, x: f64) -> i32 {
    r.left + ((r.right - r.left) as f64 * x.clamp(0., 1.)).round() as i32
}
pub(super) fn point(r: RECT, p: [f32; 2]) -> (i32, i32) {
    (
        x_at(r, p[0] as f64),
        r.top + ((r.bottom - r.top) as f32 * p[1]).round() as i32,
    )
}
fn bitmap(dc: HDC, display: RECT, img: &Preview) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: img.width as i32,
            biHeight: -(img.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: both decoders deliver complete top-down BGRA rows.
    if img.pixels.len() == img.width as usize * img.height as usize * 4 {
        unsafe {
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            StretchDIBits(
                dc,
                display.left,
                display.top,
                display.right - display.left,
                display.bottom - display.top,
                0,
                0,
                img.width as i32,
                img.height as i32,
                img.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}
impl Session {
    pub(super) fn image_rect(&self) -> RECT {
        let mut r = area(
            self.h,
            CANVAS[0],
            CANVAS[1],
            PANEL - 9,
            if self.s.kind == Kind::Photo {
                BAR - 9
            } else {
                VIDEO_BOTTOM
            },
        );
        if let Some(img) = &self.image {
            let scale = ((r.right - r.left) as f64 / img.width as f64)
                .min((r.bottom - r.top) as f64 / img.height as f64);
            let w = (img.width as f64 * scale).round() as i32;
            let h = (img.height as f64 * scale).round() as i32;
            r.left += (r.right - r.left - w) / 2;
            r.top += (r.bottom - r.top - h) / 2;
            r.right = r.left + w;
            r.bottom = r.top + h;
        }
        r
    }
    pub(super) fn timeline(&self) -> RECT {
        let audio = self.s.kind == Kind::Audio;
        area(
            self.h,
            RAIL + 15,
            if audio { 121 } else { 246 },
            PANEL - 15,
            if audio { 216 } else { 270 },
        )
    }
    fn timeline_draw(&self, c: &Canvas, p: Palette, dc: HDC) {
        let r = self.timeline();
        let e = &self.form.r.edits;
        let dur = self.s.duration.max(0.001);
        let a = x_at(r, e.start / dur);
        let b = x_at(r, if e.end > 0. { e.end / dur } else { 1. });
        let head = x_at(r, self.form.at / dur);
        let fill = if e.cut { p.warning } else { p.accent };
        let mid = (r.top + r.bottom) / 2;
        c.panel(r, 4, p.title, p.edge);
        if b > a {
            c.panel(
                RECT {
                    left: a,
                    right: b,
                    ..r
                },
                3,
                p.hover,
                p.hover,
            )
        }
        if let Some(strip) = &self.strip {
            bitmap(dc, r, strip);
            for y in [r.top, r.bottom - 2] {
                if b > a {
                    c.panel(
                        RECT {
                            left: a,
                            right: b,
                            top: y,
                            bottom: y + 2,
                        },
                        0,
                        fill,
                        fill,
                    )
                }
            }
        } else {
            let wave = self
                .s
                .peaks
                .as_ref()
                .map(|s| s.peaks.as_slice())
                .unwrap_or_default();
            let width = (r.right - r.left) as usize;
            for i in (0..width).step_by(3) {
                let x = r.left + i as i32;
                let h = if wave.is_empty() {
                    c.px(2)
                } else {
                    let start = i * wave.len() / width;
                    let end = ((i + 3) * wave.len() / width).clamp(start + 1, wave.len());
                    let peak = *wave[start..end].iter().max().unwrap();
                    1 + ((mid - r.top - 4) as f32 * (peak as f32 / 32768.).min(1.).sqrt()) as i32
                };
                let color = if x >= a && x <= b { fill } else { p.disabled };
                c.panel(
                    RECT {
                        left: x,
                        top: mid - h,
                        right: x + 2,
                        bottom: mid + h,
                    },
                    0,
                    color,
                    color,
                )
            }
        }
        for x in [a, b] {
            let w = c.px(5);
            let grip = RECT {
                left: x - w,
                right: x + w,
                top: r.top - c.px(2),
                bottom: r.bottom + c.px(2),
            };
            c.panel(grip, 4, fill, fill);
            c.panel(
                RECT {
                    left: x - 1,
                    right: x + 1,
                    top: mid - c.px(6),
                    bottom: mid + c.px(6),
                },
                1,
                p.on_accent,
                p.on_accent,
            );
        }
        let top = r.top - c.px(5);
        c.panel(
            RECT {
                left: head - 1,
                right: head + 1,
                top,
                bottom: r.bottom + c.px(4),
            },
            1,
            p.text,
            p.text,
        );
        c.panel(
            RECT {
                left: head - c.px(4),
                right: head + c.px(4),
                top: top - c.px(2),
                bottom: top + c.px(4),
            },
            2,
            p.text,
            p.text,
        );
        let audio = self.s.kind == Kind::Audio;
        let y = if audio { 96 } else { 226 };
        label(
            c,
            &format!("{}   /   {}", clock(self.form.at), clock(self.s.duration)),
            area(self.h, RAIL + 13, y, RAIL + 187, y + 15),
            p.text,
            0,
        );
        label(
            c,
            &format!(
                "{}   {}  –  {}",
                if e.cut { "Remove" } else { "Keep" },
                clock(e.start),
                clock(if e.end > 0. { e.end } else { self.s.duration })
            ),
            area(self.h, RAIL + 188, y, PANEL - 13, y + 15),
            fill,
            DT_RIGHT,
        );
        if audio {
            buttons::icon(
                c,
                dc,
                area(self.h, RAIL + 12, 52, RAIL + 36, 75),
                0xe8d6,
                p.accent,
                22,
            );
            let title = self
                .s
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let title = if e.title.is_empty() {
                title.as_ref()
            } else {
                e.title.as_str()
            };
            if !title.is_empty() {
                c.heading(
                    title,
                    area(self.h, RAIL + 40, 51, PANEL - 14, 68),
                    p.text,
                    17,
                );
            }
            label(
                c,
                if e.artist.is_empty() {
                    "Audio waveform"
                } else {
                    &e.artist
                },
                area(self.h, RAIL + 40, 68, PANEL - 14, 82),
                p.muted,
                0,
            );
            for i in 0..=8 {
                let t = i as f64 / 8.;
                let x = x_at(r, t);
                let top = r.bottom + c.px(8);
                c.panel(
                    RECT {
                        left: x,
                        top,
                        right: x + 1,
                        bottom: top + c.px(4),
                    },
                    0,
                    p.disabled,
                    p.disabled,
                );
                if i % 2 == 0 {
                    let w = c.px(74);
                    let left = (x - w / 2).clamp(r.left, r.right - w);
                    let sec = (dur * t).round() as u64;
                    let ts = if dur < 10. {
                        format!("{:.1}s", dur * t)
                    } else {
                        format!("{}:{:02}", sec / 60, sec % 60)
                    };
                    label(
                        c,
                        &ts,
                        RECT {
                            left,
                            right: left + w,
                            top: top + c.px(7),
                            bottom: top + c.px(27),
                        },
                        p.muted,
                        if i == 0 {
                            0
                        } else if i == 8 {
                            DT_RIGHT
                        } else {
                            DT_CENTER
                        },
                    );
                }
            }
            label(
                c,
                "Drag the handles to select a range. Click the waveform to move the playhead.",
                area(self.h, RAIL + 12, 247, PANEL - 12, 264),
                p.muted,
                DT_CENTER,
            );
        }
    }
    fn hint(&self) -> String {
        match self.page {
            Page::Transform if self.framing => "Drag a corner or edge to resize. Drag inside to move. Press Enter to apply.".into(),
            Page::Transform => "Choose Edit crop to adjust the frame again. Set width or height to 0 for automatic sizing.".into(),
            Page::Adjust => {
                "Drag a slider or enter a value. Hold Space to compare with the original.".into()
            }
            Page::Markup => {
                "Drag on the photo to add a mark. Enter a label before using Text.".into()
            }
            Page::Trim => {
                if self.s.kind == Kind::Video {
                    "Drag the range ends. End 0 keeps the rest. Use , and . to step by frame."
                        .into()
                } else {
                    "Set End to 0 for the end of the track. Gain and fades apply only to the copy."
                        .into()
                }
            }
            Page::Tags => {
                if let Some(path) = &self.form.r.edits.artwork {
                    format!("New cover  ·  {}", path.display())
                } else {
                    "Leave a tag blank to keep its existing value when Keep tags is on.".into()
                }
            }
            Page::Presets => {
                "Choose a preset to apply its export settings, or save the current settings.".into()
            }
            Page::Export | Page::Advanced => {
                let o = &self.form.r.output;
                let note = if o.mode == "copy" {
                    "Packet cuts may include adjacent material."
                } else if self.s.kind == Kind::Video && AUDIO.contains(&o.format.as_str()) {
                    "Audio extraction only"
                } else if self.s.kind == Kind::Video && o.format == "png" {
                    "Still frame from selection start"
                } else if self.s.kind == Kind::Photo {
                    "Test compression to see the encoded size."
                } else {
                    "0 uses automatic values. Review quality before saving."
                };
                format!("{}  ·  {}  ·  {note}", o.format.to_uppercase(), o.mode)
            }
        }
    }
    pub(super) fn present(&mut self, dest: HDC, update: RECT) {
        let (w, h) = (update.right - update.left, update.bottom - update.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let mut bounds = RECT::default();
        // SAFETY: this is the editor's live client area during WM_PAINT.
        unsafe {
            GetClientRect(self.h, &mut bounds);
        }
        let size = (bounds.right, bounds.bottom);
        if self.surface.as_ref().is_none_or(|s| s.size != size) {
            self.surface = Surface::new(dest, size);
        }
        if let Some(surface) = &self.surface {
            self.paint(surface.dc);
            // SAFETY: BeginPaint clips the copy to the update region and
            // excludes child windows. Both DCs remain live through the copy.
            if unsafe {
                BitBlt(
                    dest,
                    update.left,
                    update.top,
                    w,
                    h,
                    surface.dc,
                    update.left,
                    update.top,
                    SRCCOPY,
                )
            } != 0
            {
                return;
            }
        }
        // Keep the editor usable if GDI cannot allocate a compatible bitmap.
        self.paint(dest);
    }

    pub(super) fn paint(&self, dc: HDC) {
        let h = self.h;
        let c = Canvas::new(h, dc);
        let p = paint::colors(self.dark);
        let line = blend(p.title, p.text, 12);
        let stage = if self.dark {
            blend(p.title, 0, 33)
        } else {
            blend(p.title, p.text, 6)
        };
        let solid = |r: RECT, color| c.panel(r, 0, color, color);
        let vertical = |x, y, end| {
            let mut r = area(h, x, y, x, end);
            r.right += 1;
            solid(r, line);
        };
        let horizontal = |x, y, end| {
            let mut r = area(h, x, y, end, y);
            r.bottom += 1;
            solid(r, line);
        };
        solid(area(h, 0, 0, W, H), p.title);
        solid(
            area(
                h,
                RAIL,
                TOP,
                PANEL,
                if self.s.kind == Kind::Video {
                    VIDEO_BOTTOM + 7
                } else {
                    BAR
                },
            ),
            stage,
        );
        solid(area(h, PANEL, TOP, W, BOTTOM), p.panel);
        vertical(RAIL, TOP, BOTTOM);
        vertical(PANEL, TOP, BOTTOM);
        horizontal(0, TOP, W);
        horizontal(RAIL, BAR, W);
        horizontal(0, BOTTOM, W);
        horizontal(9, 187, RAIL - 9);
        buttons::icon(&c, dc, area(h, 9, 2, 23, TOP - 2), 0xe70f, p.accent, 16);
        c.heading("Quick Edit", area(h, 27, 1, 87, TOP - 1), p.text, 15);
        vertical(86, 8, 20);
        let name = self
            .s
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        if self.form.r != self.saved {
            c.panel(area(h, 94, 12, 99, 16), 5, p.accent, p.accent);
        }
        label(
            &c,
            &name,
            area(
                h,
                if self.form.r != self.saved { 103 } else { 94 },
                1,
                238,
                TOP - 1,
            ),
            p.muted,
            0,
        );
        vertical(334, 8, 20);
        vertical(636, 7, 21);
        let heading = match self.page {
            Page::Adjust => "Adjustments",
            Page::Transform if self.form.precise => "Exact crop",
            Page::Export => "Export settings",
            Page::Advanced => "Advanced export",
            Page::Presets => "Export presets",
            _ => self.page.title(),
        };
        c.heading(heading, area(h, PANEL + 12, 32, W - 11, 51), p.text, 17);
        horizontal(PANEL + 12, 51, RIGHT);
        let media = self
            .s
            .path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase();
        let kind = match self.s.kind {
            Kind::Photo => "Photo",
            Kind::Video => "Video",
            Kind::Audio => "Audio",
        };
        let details = if self.framing {
            let [_, _, w, h] = crop::Frame::new(&self.form.r.edits, self.s.dim).rect;
            format!("Crop     {w} × {h} px")
        } else if self.s.dim.0 > 0 {
            format!("{media}     ·     {} × {}", self.s.dim.0, self.s.dim.1)
        } else {
            format!("{media}     ·     {kind}")
        };
        label(
            &c,
            &details,
            area(
                h,
                RAIL + 12,
                BAR,
                if self.page == Page::Transform {
                    PANEL - 265
                } else {
                    PANEL - 182
                },
                BOTTOM,
            ),
            p.muted,
            0,
        );
        let display = self.image_rect();
        if let Some(img) = &self.image {
            bitmap(dc, display, img);
            if self.histogram && self.page == Page::Adjust {
                let box_rect = area(h, RAIL + 14, TOP + 14, RAIL + 147, TOP + 61);
                c.panel(box_rect, 6, p.title, p.edge);
                let inset = c.px(6);
                let max = self.bins.iter().copied().max().unwrap_or(1).max(1) as f64;
                let inner = RECT {
                    left: box_rect.left + inset,
                    right: box_rect.right - inset,
                    top: box_rect.top + inset,
                    bottom: box_rect.bottom - inset,
                };
                for (i, &v) in self.bins.iter().enumerate() {
                    let height = ((inner.bottom - inner.top) as f64 * (v as f64 / max).sqrt())
                        .round() as i32;
                    if height > 0 {
                        c.panel(
                            RECT {
                                left: x_at(inner, i as f64 / 128.),
                                right: x_at(inner, (i + 1) as f64 / 128.),
                                top: inner.bottom - height,
                                bottom: inner.bottom,
                            },
                            0,
                            p.accent,
                            p.accent,
                        )
                    }
                }
            }
            if self.compare {
                let tag = area(h, RAIL + 14, TOP + 14, RAIL + 78, TOP + 30);
                c.panel(tag, 5, p.title, p.edge);
                label(&c, "Original", tag, p.text, DT_CENTER);
            }
            if self.framing && !self.compare && self.player.is_none() {
                let frame = crop::Frame::new(&self.form.r.edits, self.s.dim);
                crop_guide(&c, dc, display, frame.display(display));
            }
            if let Some(Drag::Draw(points)) = &self.drag {
                let (x, y) = point(display, points[0]);
                let (u, v) = point(display, *points.last().unwrap());
                if matches!(
                    self.form.brush.tool.as_str(),
                    "rectangle" | "pixelate" | "blur"
                ) {
                    for i in [x, u] {
                        c.panel(
                            RECT {
                                left: i - 1,
                                right: i + 1,
                                top: y.min(v),
                                bottom: y.max(v),
                            },
                            0,
                            p.accent,
                            p.accent,
                        );
                    }
                    for i in [y, v] {
                        c.panel(
                            RECT {
                                left: x.min(u),
                                right: x.max(u),
                                top: i - 1,
                                bottom: i + 1,
                            },
                            0,
                            p.accent,
                            p.accent,
                        );
                    }
                } else {
                    // SAFETY: stock DC pen is selected by Canvas.
                    unsafe {
                        SetDCPenColor(dc, paint::bgr(p.accent));
                        MoveToEx(dc, x, y, null_mut());
                        for &p in points.iter().skip(1) {
                            let (a, b) = point(display, p);
                            LineTo(dc, a, b);
                        }
                    }
                }
            }
        } else if self.s.kind != Kind::Audio {
            label(
                &c,
                if self.warning {
                    "Preview unavailable"
                } else {
                    "Preparing preview…"
                },
                display,
                p.muted,
                DT_CENTER,
            )
        }
        if self.s.kind != Kind::Photo {
            self.timeline_draw(&c, p, dc)
        }
        for (i, f) in self.rows.iter().enumerate() {
            let y = row_y(i);
            let end = if f.slider.is_some() {
                SLIDER_END
            } else if f.is_switch() {
                RIGHT - 30
            } else {
                VALUE - 3
            };
            label(
                &c,
                f.label,
                area(
                    h,
                    PANEL + 12,
                    y,
                    end,
                    y + if f.slider.is_some() { 10 } else { 15 },
                ),
                p.text,
                0,
            );
            if let Some((lo, hi)) = f.slider {
                let mut track = area(h, SLIDER_START, y + 14, SLIDER_END, y + 15);
                track.bottom = track.top + c.px(3);
                let x = x_at(
                    track,
                    (f.value.parse::<f64>().unwrap_or(0.) - lo) / (hi - lo),
                );
                let base = x_at(track, (-lo) / (hi - lo));
                let active = matches!(self.drag,Some(Drag::Slider(row)) if row==i);
                c.panel(
                    track,
                    2,
                    blend(p.panel, p.text, 25),
                    blend(p.panel, p.text, 25),
                );
                if x != base {
                    c.panel(
                        RECT {
                            left: x.min(base),
                            right: x.max(base),
                            ..track
                        },
                        2,
                        p.accent,
                        p.accent,
                    );
                }
                let mid = (track.top + track.bottom) / 2;
                let radius = c.px(if active { 7 } else { 6 });
                c.panel(
                    RECT {
                        left: x - radius,
                        top: mid - radius,
                        right: x + radius,
                        bottom: mid + radius,
                    },
                    8,
                    p.accent,
                    p.panel,
                );
            }
            if f.options.is_empty() {
                // SAFETY: handles are compared only.
                let focused = unsafe { GetFocus() == GetDlgItem(h, INPUT + i as i32) };
                let border = if self.invalid == Some(i) {
                    p.warning
                } else if focused {
                    p.accent
                } else {
                    line
                };
                c.panel(area(h, input_x(f), y, RIGHT, y + 15), 6, p.title, border);
                if focused {
                    let mut underline = area(h, input_x(f) + 3, y + 15, RIGHT - 3, y + 15);
                    underline.top -= c.px(2);
                    solid(underline, border);
                }
            }
        }
        let y = row_y(self.rows.len());
        if y <= 236 {
            let tip = match self.page {
                Page::Markup => {
                    "Place marks after cropping. Recheck any redactions before sharing."
                }
                Page::Presets => {
                    "Presets store export options only. Save edits keeps your full project."
                }
                Page::Tags => {
                    "Choose a local JPEG or PNG cover. Clear cover removes existing art from the copy."
                }
                Page::Advanced => {
                    "Use 0 for automatic values. Choose format and quality in Output."
                }
                Page::Export => {
                    "Export creates a separate file. You can review the conversion before saving."
                }
                _ => "",
            };
            if !tip.is_empty() {
                let mut r = area(h, PANEL + 12, y + 4, RIGHT, BAR - 3);
                let bytes = wide(tip);
                // SAFETY: UTF-16 storage remains alive for the call.
                unsafe {
                    SetTextColor(dc, paint::bgr(p.muted));
                    DrawTextW(dc, bytes.as_ptr(), -1, &mut r, DT_WORDBREAK | DT_NOPREFIX);
                }
            }
        }
        let status = match self.state {
            State::Opening => "Reading original…".into(),
            State::Sample => "Rendering a short preview…".into(),
            State::Saving => "Saving edit instructions…".into(),
            State::Review => "Checking export quality…".into(),
            State::Compression | State::Export => format!(
                "Rendering {}  ·  {}%     ·     Esc to cancel",
                self.form.r.output.format.to_uppercase(),
                self.last_percent
            ),
            _ if !self.note.is_empty() => self.note.clone(),
            _ => self.hint(),
        };
        let ink = if self.warning {
            p.warning
        } else if self.busy() {
            p.accent
        } else {
            p.muted
        };
        let mut r = area(h, 28, BOTTOM + 2, W - 10, H - 2);
        buttons::icon(
            &c,
            dc,
            area(h, 9, BOTTOM, 22, H),
            if self.warning { 0xe7ba } else { 0xe946 },
            ink,
            14,
        );
        let bytes = wide(status);
        // SAFETY: the footer owns a two-line clipping rectangle.
        unsafe {
            SetTextColor(dc, paint::bgr(ink));
            DrawTextW(
                dc,
                bytes.as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
    }
}

// Keep the original visible behind the handles. No image decode, resampling
// or media seek is needed while the selection moves.
fn crop_guide(c: &Canvas, dc: HDC, image: RECT, r: RECT) {
    if (r.left > image.left
        || r.top > image.top
        || r.right < image.right
        || r.bottom < image.bottom)
        && let Some(shade) = Surface::new(dc, (1, 1))
    {
        // SAFETY: the destination and the black source pixel stay selected
        // throughout the four non-overlapping constant-alpha fills.
        unsafe {
            PatBlt(shade.dc, 0, 0, 1, 1, BLACKNESS);
            for (l, t, right, b) in [
                (image.left, image.top, image.right, r.top),
                (image.left, r.bottom, image.right, image.bottom),
                (image.left, r.top, r.left, r.bottom),
                (r.right, r.top, image.right, r.bottom),
            ] {
                if right > l && b > t {
                    AlphaBlend(
                        dc,
                        l,
                        t,
                        right - l,
                        b - t,
                        shade.dc,
                        0,
                        0,
                        1,
                        1,
                        BLENDFUNCTION {
                            SourceConstantAlpha: 148,
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }
    let line = |left, top, right, bottom, color| {
        c.panel(
            RECT {
                left,
                top,
                right,
                bottom,
            },
            0,
            color,
            color,
        )
    };
    let (l, t, x, y) = (r.left, r.top, r.right, r.bottom);
    let w = x - l;
    let h = y - t;
    if w > c.px(48) && h > c.px(48) {
        for i in 1..3 {
            let gx = l + i * w / 3;
            let gy = t + i * h / 3;
            line(gx, t, gx + 1, y, 0xe6e6e6);
            line(l, gy, x, gy + 1, 0xe6e6e6);
        }
    }
    for a in [l, x] {
        line(a - 1, t, a + 2, y, 0x202020);
        line(a, t, a + 1, y, 0xffffff);
    }
    for b in [t, y] {
        line(l, b - 1, x, b + 2, 0x202020);
        line(l, b, x, b + 1, 0xffffff);
    }
    let thick = c.px(2);
    let len = c.px(14).min(w.min(h) / 3).max(thick);
    let bar = |a, b, u, v| {
        line(a - 1, b - 1, u + 1, v + 1, 0x252525);
        line(a, b, u, v, 0xffffff);
    };
    for (a, dx) in [(l, len), (x, -len)] {
        for (b, dy) in [(t, len), (y, -len)] {
            bar(
                a.min(a + dx) - thick,
                b - thick,
                a.max(a + dx) + thick,
                b + thick,
            );
            bar(
                a - thick,
                b.min(b + dy) - thick,
                a + thick,
                b.max(b + dy) + thick,
            );
            line(a - thick - 1, b - thick, a + thick + 1, b + thick, 0xffffff);
        }
    }
    let mid_x = l + w / 2;
    let mid_y = t + h / 2;
    let grip = c.px(9);
    if w > len * 4 {
        for b in [t, y] {
            bar(mid_x - grip, b - thick, mid_x + grip, b + thick);
        }
    }
    if h > len * 4 {
        for a in [l, x] {
            bar(a - thick, mid_y - grip, a + thick, mid_y + grip);
        }
    }
}
