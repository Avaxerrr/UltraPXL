//! Crop coordinates are saved in source pixels. Hit testing, dragging and
//! aspect locks use the full image after its quarter turns and flips.
use super::*;

type BoxPx = [u32; 4];

fn rotate([x, y, w, h]: BoxPx, height: u32) -> BoxPx {
    [height - y - h, x, h, w]
}
fn flip(e: &Edits, [x, y, w, h]: BoxPx, (width, height): (u32, u32)) -> BoxPx {
    [
        if e.flip_x { width - x - w } else { x },
        if e.flip_y { height - y - h } else { y },
        w,
        h,
    ]
}

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub rect: BoxPx,
    size: (u32, u32),
}
impl Frame {
    pub fn new(e: &Edits, mut dim: (u32, u32)) -> Self {
        let (w, h) = dim;
        let mut rect = e
            .crop
            .filter(|&[x, y, a, b]| {
                a > 0
                    && b > 0
                    && x <= w.saturating_sub(a)
                    && y <= h.saturating_sub(b)
                    && a <= w
                    && b <= h
            })
            .unwrap_or([0, 0, w, h]);
        for _ in 0..e.turns {
            rect = rotate(rect, dim.1);
            dim = (dim.1, dim.0);
        }
        Self {
            rect: flip(e, rect, dim),
            size: dim,
        }
    }
    fn source(self, e: &Edits) -> Option<BoxPx> {
        let mut dim = self.size;
        if self.rect == [0, 0, dim.0, dim.1] {
            return None;
        }
        let mut rect = flip(e, self.rect, dim);
        for _ in 0..(4 - e.turns) % 4 {
            rect = rotate(rect, dim.1);
            dim = (dim.1, dim.0);
        }
        Some(rect)
    }
    fn aspect(&self, ratio: &str) -> Option<f64> {
        if ratio == "original" {
            return Some(self.size.0 as f64 / self.size.1.max(1) as f64);
        }
        let (a, b) = ratio.split_once(':')?;
        Some(a.parse::<u32>().ok()? as f64 / b.parse::<u32>().ok()?.max(1) as f64)
    }
    pub fn preset(mut self, e: &Edits, ratio: &str) -> Option<BoxPx> {
        let ar = self.aspect(ratio)?;
        let (w, h) = self.size;
        let width = w.min((h as f64 * ar).round().max(1.) as u32);
        let height = h.min((w as f64 / ar).round().max(1.) as u32);
        self.rect = [(w - width) / 2, (h - height) / 2, width, height];
        self.source(e)
    }
    pub fn display(&self, image: RECT) -> RECT {
        let [x, y, w, h] = self.rect;
        let at = |a: i32, b: i32, n: u32, span: u32| {
            a + ((b - a) as f64 * n as f64 / span.max(1) as f64).round() as i32
        };
        RECT {
            left: at(image.left, image.right, x, self.size.0),
            right: at(image.left, image.right, x + w, self.size.0),
            top: at(image.top, image.bottom, y, self.size.1),
            bottom: at(image.top, image.bottom, y + h, self.size.1),
        }
    }
}

// -1 and 1 identify opposite handles. Zero on both axes moves the box.
#[derive(Clone, Copy)]
pub(super) struct Grab {
    origin: Frame,
    image: RECT,
    start: (i32, i32),
    axes: (i32, i32),
}
impl Grab {
    pub fn hit(origin: Frame, image: RECT, x: i32, y: i32, pad: i32) -> Option<Self> {
        let r = origin.display(image);
        let side = |v: i32, lo: i32, hi: i32| {
            if v < lo - pad || v > hi + pad {
                return None;
            }
            let dist = pad.min(((hi - lo) / 3).max(1));
            Some(if v <= lo + dist {
                -1
            } else if v >= hi - dist {
                1
            } else {
                0
            })
        };
        Some(Self {
            origin,
            image,
            start: (x, y),
            axes: (side(x, r.left, r.right)?, side(y, r.top, r.bottom)?),
        })
    }
    pub fn cursor(&self) -> *const u16 {
        match self.axes {
            (0, 0) => IDC_SIZEALL,
            (0, _) => IDC_SIZENS,
            (_, 0) => IDC_SIZEWE,
            (x, y) if x == y => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        }
    }
    pub fn update(&self, e: &Edits, ratio: &str, x: i32, y: i32) -> Option<BoxPx> {
        let mut frame = self.origin;
        let [left, top, w, h] = frame.rect;
        let (width, height) = frame.size;
        let (sx, sy) = self.axes;
        let px = width as f64 / (self.image.right - self.image.left).max(1) as f64;
        let py = height as f64 / (self.image.bottom - self.image.top).max(1) as f64;
        let dx = (x - self.start.0) as f64 * px;
        let dy = (y - self.start.1) as f64 * py;
        let pan = |pos: u32, delta: f64, max: u32| {
            (pos as f64 + delta).round().clamp(0., max as f64) as u32
        };
        if sx == 0 && sy == 0 {
            frame.rect = [pan(left, dx, width - w), pan(top, dy, height - h), w, h];
        } else if dx != 0. || dy != 0. {
            // Keep the opposite edge anchored. An aspect-locked side handle
            // grows around the midpoint on the other axis.
            let limit = |axis: i32, pos: u32, len: u32, span: u32| match axis {
                -1 => pos + len,
                1 => span - pos,
                _ => len + 2 * pos.min(span - pos - len),
            } as f64;
            let max_w = limit(sx, left, w, width);
            let max_h = limit(sy, top, h, height);
            let min_w = (px * 24.).ceil().clamp(1., w as f64);
            let min_h = (py * 24.).ceil().clamp(1., h as f64);
            let dw = dx * sx as f64;
            let dh = dy * sy as f64;
            let (nw, nh) = if let Some(ar) = frame.aspect(ratio) {
                let delta = if sx == 0 {
                    dh
                } else if sy == 0 {
                    dw / ar
                } else {
                    (ar * dw + dh) / (ar * ar + 1.)
                };
                let upper = max_h.min(max_w / ar);
                let target = (h as f64 + delta).clamp(min_h.max(min_w / ar).min(upper), upper);
                (target * ar, target)
            } else {
                (
                    (w as f64 + dw).clamp(min_w, max_w),
                    (h as f64 + dh).clamp(min_h, max_h),
                )
            };
            let nw = nw.round().max(1.) as u32;
            let nh = nh.round().max(1.) as u32;
            let anchor = |axis: i32, pos: u32, old: u32, new: u32| match axis {
                -1 => pos + old - new,
                1 => pos,
                _ => (2 * pos + old - new) / 2,
            };
            frame.rect = [anchor(sx, left, w, nw), anchor(sy, top, h, nh), nw, nh];
        }
        frame.source(e)
    }
}

impl Session {
    pub(super) fn show_page(&mut self, page: Page) {
        self.page = page;
        self.set_frame(page == Page::Transform);
        self.note.clear();
        self.warning = false;
        self.rebuild()
    }
    pub(super) fn set_frame(&mut self, on: bool) {
        if self.compare {
            self.compare(false);
        }
        if self.framing == on {
            return;
        }
        self.framing = on;
        set(
            self.h,
            APPLY_CROP,
            if on { "Apply crop" } else { "Edit crop" },
        );
        if self.state == State::Preview {
            self.worker.job.cancel();
            self.state = State::Idle;
        }
        // Do not allow a new drag against a previously cropped preview.
        if on && self.form.r.edits.crop.is_some() {
            self.image = None;
        }
        self.preview(0);
    }
    pub(super) fn crop_grab(&self, x: i32, y: i32) -> Option<Grab> {
        if !self.framing || self.image.is_none() || self.s.dim.0 == 0 || self.s.dim.1 == 0 {
            return None;
        }
        // SAFETY: coordinates use this live dialog's DPI.
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.h) };
        Grab::hit(
            Frame::new(&self.form.r.edits, self.s.dim),
            self.image_rect(),
            x,
            y,
            (dpi as i32 * 8 / 96).max(6),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const IMAGE: RECT = RECT {
        left: 50,
        top: 40,
        right: 850,
        bottom: 640,
    };
    #[test]
    fn source_round_trips_all_orientations() {
        for turns in 0..4 {
            for flip_x in [false, true] {
                for flip_y in [false, true] {
                    let e = Edits {
                        turns,
                        flip_x,
                        flip_y,
                        crop: Some([20, 70, 480, 315]),
                        ..Default::default()
                    };
                    let frame = Frame::new(&e, (800, 600));
                    assert_eq!(frame.source(&e), e.crop);
                    let square = frame.preset(&e, "1:1");
                    assert_eq!(square, Some([100, 0, 600, 600]));
                    let mut locked = e.clone();
                    locked.crop = frame.preset(&e, "16:9");
                    let [_, _, w, h] = Frame::new(&locked, (800, 600)).rect;
                    assert!((w as f64 / h as f64 - 16. / 9.).abs() < 0.01);
                }
            }
        }
    }
    #[test]
    fn eight_handles_anchor_opposite_sides_and_preserve_bounds() {
        let e = Edits::default();
        let frame = Frame::new(&e, (800, 600));
        for sx in -1..=1 {
            for sy in -1..=1 {
                if (sx, sy) == (0, 0) {
                    continue;
                }
                let (x, y) = (450 + 400 * sx, 340 + 300 * sy);
                let grab = Grab::hit(frame, IMAGE, x, y, 8).unwrap();
                assert_eq!(grab.axes, (sx, sy));
                assert_eq!(grab.update(&e, "free", x, y), None);
                let result = grab.update(&e, "free", x - sx * 50, y - sy * 50);
                assert_eq!(
                    result,
                    Some([
                        if sx < 0 { 50 } else { 0 },
                        if sy < 0 { 50 } else { 0 },
                        if sx == 0 { 800 } else { 750 },
                        if sy == 0 { 600 } else { 550 }
                    ])
                );
                assert_eq!(grab.update(&e, "free", x + sx * 200, y + sy * 200), None);
                for ratio in ["free", "16:9", "3:4", "1:1", "original"] {
                    let [l, t, w, h] = grab
                        .update(&e, ratio, x - 5000 * sx, y - 5000 * sy)
                        .unwrap();
                    assert!(w > 0 && h > 0 && l + w <= 800 && t + h <= 600);
                }
            }
        }
    }
    #[test]
    fn move_expand_and_lock_a_saved_crop() {
        let e = Edits {
            crop: Some([100, 100, 400, 400]),
            ..Default::default()
        };
        let frame = Frame::new(&e, (800, 600));
        let drag = |x, y| Grab::hit(frame, IMAGE, x, y, 8).unwrap();
        assert_eq!(
            drag(300, 300).update(&e, "free", 900, -80),
            Some([400, 0, 400, 400])
        );
        assert_eq!(
            drag(150, 140).update(&e, "free", 70, 60),
            Some([20, 20, 480, 480])
        );
        assert_eq!(
            drag(550, 300).update(&e, "1:1", 650, 300),
            Some([100, 50, 500, 500])
        );
        assert_eq!(
            drag(150, 140).update(&e, "1:1", 0, 0),
            Some([0, 0, 500, 500])
        );
        assert!(Grab::hit(frame, IMAGE, 50, 40, 8).is_none());
    }
    #[test]
    fn exact_origin_reduces_remaining_width() {
        let mut f = Form::new(Recipe::default(), 0.);
        f.dim = (800, 600);
        f.precise = true;
        let rows = f
            .rows(Kind::Photo, Page::Transform, Some((0, "125")))
            .unwrap();
        assert_eq!(rows[2].value, "675");
        assert_eq!(f.r.edits.crop, Some([125, 0, 675, 600]));
        assert!(
            f.rows(Kind::Photo, Page::Transform, Some((2, "676")))
                .is_err()
        );
    }
}
