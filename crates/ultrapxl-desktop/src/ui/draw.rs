//! Direct2D drawing primitives. The window thread owns the draw pass and COM objects.
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{Result, w};
use windows_numerics::Vector2;

pub(super) fn color(hex: u32, linear: bool) -> D2D1_COLOR_F {
    let c = |n: u32| {
        let v = ((hex >> n) & 255) as f32 / 255.;
        if !linear {
            v
        } else if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    D2D1_COLOR_F {
        r: c(16),
        g: c(8),
        b: c(0),
        a: 1.,
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Caption,
    Time,
    Skip,
    Body,
    Meta,
    Label,
    Heading,
    Icon,
}

struct Line {
    text: String,
    style: Style,
    layout: IDWriteTextLayout,
    width: f32,
}

pub(super) struct Text {
    factory: IDWriteFactory,
    lines: std::cell::RefCell<Vec<Line>>,
}

impl Text {
    pub(super) fn new() -> Result<Self> {
        // SAFETY: IDWriteFactory is the base interface of the shared DirectWrite factory.
        let factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self {
            factory,
            lines: Default::default(),
        })
    }

    // Keep a small set of recently painted labels. Pan and zoom repaint the
    // same captions repeatedly, and layouts do not depend on the render target.
    fn line(&self, text: &str, style: Style) -> Result<(IDWriteTextLayout, f32)> {
        let mut lines = self.lines.borrow_mut();
        if let Some(line) = lines.iter().find(|l| l.style == style && l.text == text) {
            return Ok((line.layout.clone(), line.width));
        }
        let (size, weight) = match style {
            Style::Time => (13., DWRITE_FONT_WEIGHT_NORMAL),
            Style::Skip => (10., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            Style::Caption => (13., DWRITE_FONT_WEIGHT_NORMAL),
            Style::Body => (14., DWRITE_FONT_WEIGHT_NORMAL),
            Style::Meta => (12., DWRITE_FONT_WEIGHT_NORMAL),
            Style::Label => (13., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            Style::Icon => (17., DWRITE_FONT_WEIGHT_NORMAL),
            Style::Heading => (24., DWRITE_FONT_WEIGHT_SEMI_BOLD),
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: All inputs remain alive through synchronous layout creation.
        // The returned layout holds its own copy of the string.
        let layout = unsafe {
            let format = self.factory.CreateTextFormat(
                if style == Style::Icon {
                    w!("Segoe MDL2 Assets")
                } else if style == Style::Time {
                    w!("Consolas")
                } else {
                    w!("Segoe UI")
                },
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-US"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let layout = self
                .factory
                .CreateTextLayout(&utf16, &format, 65536., 40.)?;
            layout.GetMetrics(&mut metrics)?;
            layout
        };
        if lines.len() >= 20 {
            lines.remove(0);
        }
        let width = metrics.width;
        lines.push(Line {
            text: text.to_string(),
            style,
            layout: layout.clone(),
            width,
        });
        Ok((layout, width))
    }

    pub(super) fn width(&self, text: &str, style: Style) -> f32 {
        self.line(text, style).map_or(0., |(_, w)| w)
    }
}

pub(super) struct Paint<'a> {
    pub target: &'a ID2D1RenderTarget,
    pub text: &'a Text,
    pub brush: &'a ID2D1SolidColorBrush,
    pub linear: bool,
}

impl<'a> Paint<'a> {
    // All primitives below issue synchronous commands on the current draw
    // pass. References point at live local values, and every brush and geometry
    // belongs to this target or its factory.
    fn ink(&self, color: u32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&self::color(color, self.linear)) };
        self.brush
    }
    pub fn fill(&self, r: D2D_RECT_F, radius: f32, color: u32) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.target.FillRoundedRectangle(&rr, self.ink(color)) }
    }
    pub fn overlay(&self, bounds: D2D_RECT_F, radius: f32, color: u32, opacity: f32) {
        // SAFETY: the live brush belongs to this render target. Restore
        // opacity before any subsequent glyphs or image controls draw.
        unsafe {
            self.brush.SetOpacity(opacity);
            self.fill(bounds, radius, color);
            self.brush.SetOpacity(1.);
        }
    }
    pub fn border(&self, r: D2D_RECT_F, radius: f32, color: u32, thickness: f32) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .DrawRoundedRectangle(&rr, self.ink(color), thickness, None)
        }
    }
    pub fn dot(&self, x: f32, y: f32, radius: f32, color: u32) {
        let shape = D2D1_ELLIPSE {
            point: Vector2::new(x, y),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.target.FillEllipse(&shape, self.ink(color)) }
    }
    pub fn segment(&self, a: (f32, f32), b: (f32, f32), color: u32, thickness: f32) {
        unsafe {
            self.target.DrawLine(
                Vector2::new(a.0, a.1),
                Vector2::new(b.0, b.1),
                self.ink(color),
                thickness,
                None,
            )
        }
    }
    pub fn arc(
        &self,
        start: (f32, f32),
        end: (f32, f32),
        radius: f32,
        clockwise: bool,
        large: bool,
        color: u32,
    ) -> Result<()> {
        // SAFETY: the path and geometry sink live through the synchronous draw.
        unsafe {
            let shape = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.BeginFigure(Vector2::new(start.0, start.1), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2::new(end.0, end.1),
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.,
                sweepDirection: if clockwise {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if large {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.target
                .DrawGeometry(&shape, self.ink(color), 1.55, None);
        }
        Ok(())
    }
    pub fn polygon(&self, vertices: &[(f32, f32)], color: u32) -> Result<()> {
        let Some((&(x, y), rest)) = vertices.split_first() else {
            return Ok(());
        };
        unsafe {
            let shape = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.BeginFigure(Vector2::new(x, y), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in rest {
                sink.AddLine(Vector2::new(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.target.FillGeometry(&shape, self.ink(color), None);
        }
        Ok(())
    }
    pub fn label(&self, text: &str, style: Style, color: u32, left: f32, cy: f32) {
        if let Ok((layout, _)) = self.text.line(text, style) {
            let origin = Vector2::new(left.round(), cy.round() - 20.);
            unsafe {
                self.target.DrawTextLayout(
                    origin,
                    &layout,
                    self.ink(color),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                )
            }
        }
    }
    pub fn center(&self, text: &str, style: Style, color: u32, x: f32, y: f32) {
        self.label(text, style, color, x - self.text.width(text, style) / 2., y)
    }
}
