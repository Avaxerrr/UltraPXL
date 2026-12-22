//! Small anti-aliased paths on native control DCs. The photo renderer
//! never goes through GDI+ and no decoder is initialized by this code.
use super::Canvas;
use std::ptr::null_mut;
use windows_sys::Win32::{Foundation::RECT, Graphics::GdiPlus as gp};

/// The caller holds one session for the lifetime of a modal surface.
pub(crate) struct Smoothing(usize);

impl Smoothing {
    pub(crate) fn start() -> Self {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        // SAFETY: synchronous initialization, no callbacks.
        if unsafe { gp::GdiplusStartup(&mut token, &input, null_mut()) } == gp::Ok {
            Self(token)
        } else {
            Self(0)
        }
    }
}

impl Drop for Smoothing {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: all drawing operations finished before the modal call returned.
            unsafe { gp::GdiplusShutdown(self.0) };
        }
    }
}

pub(crate) enum Mark {
    Down,
    Up,
    Right,
    Close,
    Check,
    Download,
}

impl Canvas {
    fn smooth(&self, draw: impl FnOnce(*mut gp::GpGraphics) -> bool) -> bool {
        // SAFETY: borrow this paint DC only until the drawing is complete.
        // Release the graphics before resuming normal GDI on the same DC.
        unsafe {
            let mut g = null_mut();
            if gp::GdipCreateFromHDC(self.dc, &mut g) != gp::Ok {
                return false;
            }
            gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias8x8);
            gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetModeHalf);
            let success = draw(g);
            gp::GdipDeleteGraphics(g);
            success
        }
    }

    pub(super) fn rounded(&self, r: RECT, radius: i32, fill: u32, edge: u32) -> bool {
        let scale = self.dpi as f32 / 96.;
        let w = (r.right - r.left) as f32;
        let h = (r.bottom - r.top) as f32;
        let diameter = (2. * radius as f32 * scale).min(w).min(h);
        // SAFETY: all handles are local to this call, with one matching
        // release after successful construction, including on draw failure.
        self.smooth(|g| unsafe {
            let mut path = null_mut();
            if gp::GdipCreatePath(gp::FillModeWinding, &mut path) != gp::Ok {
                return false;
            }
            let mut brush = null_mut();
            let mut ok = gp::GdipCreateSolidFill(0xff000000 | edge, &mut brush) == gp::Ok;
            if ok {
                // Fill nested contours. The outline stays inside the control
                // even when the scaled border is a fractional pixel wide.
                for inset in [0., scale] {
                    let x = r.left as f32 + inset;
                    let y = r.top as f32 + inset;
                    let d = diameter - 2. * inset;
                    if d <= 0. {
                        break;
                    }
                    let right = x + w - diameter;
                    let bottom = y + h - diameter;
                    gp::GdipResetPath(path);
                    for (a, b, angle) in [
                        (x, y, 180.),
                        (right, y, 270.),
                        (right, bottom, 0.),
                        (x, bottom, 90.),
                    ] {
                        gp::GdipAddPathArc(path, a, b, d, d, angle, 90.);
                    }
                    gp::GdipClosePathFigure(path);
                    ok &= gp::GdipFillPath(g, brush.cast(), path) == gp::Ok;
                    if fill == edge {
                        break;
                    }
                    gp::GdipSetSolidFillColor(brush, 0xff000000 | fill);
                }
                gp::GdipDeleteBrush(brush.cast());
            }
            gp::GdipDeletePath(path);
            ok
        })
    }

    pub(crate) fn mark(&self, x: i32, y: i32, ink: u32, mark: Mark) {
        let scale = self.dpi as f32 / 96.;
        let strokes: &[(f32, f32, f32, f32)] = match mark {
            Mark::Down => &[(-4., -2., 0., 2.), (0., 2., 4., -2.)],
            Mark::Up => &[(-4., 2., 0., -2.), (0., -2., 4., 2.)],
            Mark::Right => &[(-2., -4., 2., 0.), (2., 0., -2., 4.)],
            Mark::Close => &[(-4., -4., 4., 4.), (-4., 4., 4., -4.)],
            Mark::Check => &[(-5., 0., -1.5, 3.5), (-1.5, 3.5, 5., -3.5)],
            Mark::Download => &[
                (0., -6., 0., 2.),
                (-4., -1., 0., 3.),
                (0., 3., 4., -1.),
                (-5., 6., 5., 6.),
            ],
        };
        // SAFETY: the pen only lives for these strokes.
        let drawn = self.smooth(|g| unsafe {
            let mut pen = null_mut();
            if gp::GdipCreatePen1(0xff000000 | ink, 1.45 * scale, gp::UnitPixel, &mut pen) != gp::Ok
            {
                return false;
            }
            gp::GdipSetPenStartCap(pen, gp::LineCapRound);
            gp::GdipSetPenEndCap(pen, gp::LineCapRound);
            for &(a, b, c, d) in strokes {
                gp::GdipDrawLine(
                    g,
                    pen,
                    x as f32 + a * scale,
                    y as f32 + b * scale,
                    x as f32 + c * scale,
                    y as f32 + d * scale,
                );
            }
            gp::GdipDeletePen(pen);
            true
        });
        if !drawn {
            // SAFETY: the stock DC pen is selected by Canvas.
            unsafe {
                use windows_sys::Win32::Graphics::Gdi::*;
                SetDCPenColor(self.dc, super::bgr(ink));
                for &(a, b, c, d) in strokes {
                    MoveToEx(
                        self.dc,
                        x + (a * scale) as i32,
                        y + (b * scale) as i32,
                        null_mut(),
                    );
                    LineTo(self.dc, x + (c * scale) as i32, y + (d * scale) as i32);
                }
            }
        }
    }
}

#[test]
fn rounded_controls_and_chevrons_have_partial_coverage_at_each_scale() {
    use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::GetDesktopWindow};
    let _drawing = Smoothing::start();
    // SAFETY: paint only to the test bitmap and deselect it before release.
    unsafe {
        let owner = GetDesktopWindow();
        let screen = GetDC(owner);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 128, 64);
        ReleaseDC(owner, screen);
        let original = SelectObject(dc, bitmap);
        let mut canvas = Canvas::new(owner, dc);
        let partial = |x, y| {
            let pixel = GetPixel(dc, x, y);
            pixel > 0 && pixel < 0xffffff
        };
        for dpi in [96, 120, 144, 192] {
            canvas.dpi = dpi;
            canvas.panel(
                RECT {
                    left: 0,
                    top: 0,
                    right: 128,
                    bottom: 64,
                },
                0,
                0,
                0,
            );
            let h = canvas.px(16);
            canvas.panel(
                RECT {
                    left: 0,
                    top: 0,
                    right: canvas.px(30),
                    bottom: h,
                },
                8,
                0xffffff,
                0xffffff,
            );
            assert_eq!(GetPixel(dc, 0, 0), 0);
            assert_eq!(GetPixel(dc, h / 2, h / 2), 0xffffff);
            assert!(
                (0..h / 2).any(|y| (0..h / 2).any(|x| partial(x, y))),
                "corner at {dpi}"
            );
            canvas.mark(96, 32, 0xffffff, Mark::Right);
            assert!(
                (20..44).any(|y| (88..104).any(|x| partial(x, y))),
                "arrow at {dpi}"
            );
            assert_eq!(GetPixel(dc, 88, 32), 0, "no disk behind arrow");
        }
        drop(canvas);
        SelectObject(dc, original);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
}
