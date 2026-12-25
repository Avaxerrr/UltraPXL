use super::*;
pub(super) enum Drag {
    Slider(usize),
    Start,
    End,
    Head,
    Crop(crop::Grab),
    Draw(Vec<[f32; 2]>),
}
fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn fraction(x: i32, a: i32, b: i32) -> f64 {
    ((x - a) as f64 / f64::from((b - a).max(1))).clamp(0., 1.)
}
fn relative(r: RECT, x: i32, y: i32) -> [f32; 2] {
    [
        fraction(x, r.left, r.right) as f32,
        fraction(y, r.top, r.bottom) as f32,
    ]
}
impl Session {
    fn slider_at(&self, x: i32, y: i32) -> Option<usize> {
        self.rows.iter().enumerate().position(|(i, f)| {
            let top = row_y(i);
            f.slider.is_some()
                && inside(
                    area(self.h, SLIDER_START - 3, top + 7, SLIDER_END + 3, top + 20),
                    x,
                    y,
                )
        })
    }
    pub(super) fn cursor(&self) -> bool {
        if self.busy() || self.compare || self.invalid.is_some() {
            return false;
        }
        // SAFETY: use shared system cursors and the current editor's client coordinates.
        unsafe {
            let mut pt = windows_sys::Win32::Foundation::POINT::default();
            if GetCursorPos(&mut pt) == 0 || ScreenToClient(self.h, &mut pt) == 0 {
                return false;
            }
            let (x, y) = (pt.x, pt.y);
            let cursor = if self.slider_at(x, y).is_some()
                || self.s.kind != Kind::Photo && inside(self.timeline(), x, y)
            {
                IDC_SIZEWE
            } else if let Some(grab) = self.crop_grab(x, y) {
                grab.cursor()
            } else if self.page == Page::Markup
                && self.image.is_some()
                && inside(self.image_rect(), x, y)
            {
                IDC_CROSS
            } else {
                return false;
            };
            SetCursor(LoadCursorW(null_mut(), cursor));
            true
        }
    }

    pub(super) fn step(&mut self, forward: bool) {
        if self.busy()
            || self.drag.is_some()
            || self.invalid.is_some()
            || self.s.kind != Kind::Video
        {
            return;
        }
        let fps = if self.s.fps > 0. { self.s.fps } else { 30. };
        self.form.at = (((self.form.at * fps).round() + if forward { 1. } else { -1. }) / fps)
            .clamp(0., (self.s.duration - 1. / fps).max(0.));
        self.form.at = (self.form.at * 100000.).round() / 100000.;
        self.rebuild();
        self.preview(40)
    }
    pub(super) fn pointer(&mut self, msg: u32, x: i32, y: i32) {
        if self.busy() || self.compare {
            return;
        }
        let h = self.h;
        let t = self.timeline();
        let r = self.image_rect();
        if msg == WM_LBUTTONDOWN {
            if self.invalid.is_some() {
                return;
            }
            self.commit();
            self.note.clear();
            self.warning = false;
            let e = &self.form.r.edits;
            let dur = self.s.duration;
            if let Some(i) = self.slider_at(x, y) {
                self.drag = Some(Drag::Slider(i))
            } else if self.s.kind != Kind::Photo
                && dur > 0.
                && inside(
                    RECT {
                        top: t.top - 8,
                        bottom: t.bottom + 8,
                        left: t.left - 8,
                        right: t.right + 8,
                    },
                    x,
                    y,
                )
            {
                let pos = fraction(x, t.left, t.right) * dur;
                let radius = dur * 11. / (t.right - t.left) as f64;
                let end = if e.end > 0. { e.end } else { dur };
                self.drag = Some(if (pos - e.start).abs() < radius {
                    Drag::Start
                } else if (pos - end).abs() < radius {
                    Drag::End
                } else {
                    Drag::Head
                })
            } else if let Some(grab) = self.crop_grab(x, y) {
                self.drag = Some(Drag::Crop(grab));
            } else if self.page == Page::Markup && self.image.is_some() && inside(r, x, y) {
                self.drag = Some(Drag::Draw(vec![relative(r, x, y)]))
            } else {
                return;
            }
            self.stop_sample();
            // SAFETY: the editor owns capture only for an active drag.
            unsafe {
                SetFocus(h);
                SetCapture(h);
            }
            self.typing = Some((usize::MAX, self.form.r.clone()));
        }
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        let finish = msg == WM_LBUTTONUP || msg == WM_CAPTURECHANGED;
        if msg != WM_CAPTURECHANGED {
            match &mut drag {
                Drag::Slider(i) => {
                    let track = area(h, SLIDER_START, 0, SLIDER_END, 1);
                    let f = &self.rows[*i];
                    let (a, b) = f.slider.unwrap();
                    let scale = match f.label {
                        "Exposure (EV)" => 100.,
                        "Straighten (°)" | "Gain (dB)" => 10.,
                        _ => 1.,
                    };
                    let value = ((a + (b - a) * fraction(x, track.left, track.right)) * scale)
                        .round()
                        / scale;
                    if self
                        .typing
                        .as_ref()
                        .is_some_and(|(idx, _)| *idx == usize::MAX)
                    {
                        self.typing = None
                    }
                    let value = value.to_string();
                    if f.value != value {
                        self.change(*i, &value, false);
                        set(h, INPUT + *i as i32, &value);
                        self.preview(if finish { 0 } else { 36 });
                    }
                }
                Drag::Crop(grab) => {
                    let next = grab.update(&self.form.r.edits, &self.form.ratio, x, y);
                    self.form.r.edits.crop = next;
                    if self.form.precise {
                        let values = next.unwrap_or([0, 0, self.s.dim.0, self.s.dim.1]);
                        for (i, (row, value)) in self.rows.iter_mut().zip(values).enumerate() {
                            let value = value.to_string();
                            if row.value != value {
                                row.value = value;
                                set(h, INPUT + i as i32, &row.value);
                            }
                        }
                    }
                }
                Drag::Draw(points) => {
                    let p = relative(r, x, y);
                    if points.len() == 1
                        || (self.form.brush.tool == "pen"
                            && self.page == Page::Markup
                            && points.len() < 4096)
                    {
                        points.push(p)
                    } else if let Some(last) = points.last_mut() {
                        *last = p
                    }
                    if finish {
                        if self.form.brush.tool == "text" && self.form.brush.text.trim().is_empty()
                        {
                            self.status("Enter a label first.", true)
                        } else if self.form.r.edits.marks.len() < 256 {
                            let mut mark = self.form.brush.clone();
                            mark.points = std::mem::take(points);
                            self.form.r.edits.marks.push(mark);
                            self.preview(0)
                        }
                    }
                }
                Drag::Head | Drag::Start | Drag::End => {
                    let d = self.s.duration;
                    let at = (fraction(x, t.left, t.right) * d * 1000.).round() / 1000.;
                    let e = &mut self.form.r.edits;
                    self.form.at = match drag {
                        Drag::Start => {
                            e.start =
                                at.min(((if e.end > 0. { e.end } else { d }) - 0.001).max(0.));
                            e.start
                        }
                        Drag::End => {
                            e.end = at.max(e.start + 0.001).min(d);
                            e.end
                        }
                        _ => at,
                    };
                    if self.page == Page::Trim {
                        // The trim layout stays fixed. Resetting combo boxes
                        // and changing visibility here forces nested redraws.
                        for (i, (row, value)) in self
                            .rows
                            .iter_mut()
                            .zip([self.form.at, e.start, e.end])
                            .enumerate()
                        {
                            let value = value.to_string();
                            if row.value != value {
                                row.value = value;
                                set(h, INPUT + i as i32, &row.value);
                            }
                        }
                    }
                    self.preview(if finish { 0 } else { 65 })
                }
            }
        }
        if finish {
            if matches!(drag, Drag::Crop(_)) {
                if msg == WM_CAPTURECHANGED
                    && let Some((_, old)) = &self.typing
                {
                    self.form.r.edits.crop = old.edits.crop;
                }
                self.rebuild();
            }
            self.commit();
            // SAFETY: release only capture held by our own editor.
            unsafe {
                if GetCapture() == h {
                    ReleaseCapture();
                }
            }
        } else {
            self.drag = Some(drag)
        }
        self.invalidate();
    }
}
