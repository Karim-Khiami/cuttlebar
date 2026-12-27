//! Paints the parts of a frame. The compositor's surfaces and the PNG files use
//! the same functions, so a PNG shows what the screen shows.

use std::mem::ManuallyDrop;

use bar_core::color::Color;
use bar_core::frame::{Align, Content, Glass, Measure, Picture};
use bar_core::glyph::{GRID, Glyph, LINE, Shape, Step};
use bar_core::layout::DipRect;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Shadow, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_PARAMETERS1, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4, D2D1_ROUNDED_RECT,
    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_SHADOW_PROP_COLOR, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory,
    ID2D1Geometry, ID2D1PathGeometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
};
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::device::bitmap_properties;

/// How far the shadow reaches around an island, in dips.
pub(crate) const SHADOW_MARGIN: f32 = 26.0;
pub(crate) const SHADOW_BLUR: f32 = 8.0;
const SHADOW_DROP: f32 = 4.0;

pub(crate) fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

pub(crate) fn rect(r: DipRect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height }
}

/// Half a rectangle's smaller side is the largest radius that makes sense.
pub(crate) fn rounded(r: DipRect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius }
}

fn shrunk(r: DipRect, by: f32) -> DipRect {
    DipRect::new(r.x + by, r.y + by, r.width - 2.0 * by, r.height - 2.0 * by)
}

pub(crate) fn bitmap(
    context: &ID2D1DeviceContext,
    picture: &Picture,
    dpi: f32,
) -> Result<ID2D1Bitmap1> {
    let size = D2D_SIZE_U { width: picture.width, height: picture.height };
    let pitch = picture.width * 4;
    assert!(picture.pixels.len() >= pitch as usize * picture.height as usize);
    let properties = bitmap_properties(D2D1_BITMAP_OPTIONS_NONE, dpi);
    // SAFETY: the pixels cover all rows, as checked above, and are copied
    // during the call.
    unsafe { context.CreateBitmap(size, Some(picture.pixels.as_ptr().cast()), pitch, &properties) }
}

/// Text measuring and layout. Lives as long as the app and needs no graphics card.
pub struct Fonts(IDWriteFactory);

impl Fonts {
    pub fn new() -> Result<Self> {
        // SAFETY: creates an independent object. It stays on this thread.
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.map(Self)
    }

    /// One line that ends with "…" when it doesn't fit.
    fn line(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        width: f32,
        height: f32,
    ) -> Result<IDWriteTextLayout> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        // SAFETY: all objects are alive, and the text lives through the call,
        // which copies it.
        unsafe {
            let format = self.0.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            format.SetTrimming(&trimming, &self.0.CreateEllipsisTrimmingSign(&format)?)?;
            self.0.CreateTextLayout(&text, &format, width, height)
        }
    }
}

impl Measure for Fonts {
    fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let measured = self.line(text, size, bold, 10_000.0, 100.0).and_then(|line| {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            // SAFETY: `metrics` is valid for writing.
            unsafe { line.GetMetrics(&mut metrics) }?;
            // A space at the end counts too, because a caret goes behind it.
            Ok(metrics.widthIncludingTrailingWhitespace)
        });
        // Text that can't be measured can't be drawn either. A guess is enough.
        measured.unwrap_or(text.len() as f32 * size * 0.5)
    }
}

/// Draws only inside a rounded rectangle.
///
/// # Safety
/// The context must be drawing.
pub(crate) unsafe fn inside(
    context: &ID2D1DeviceContext,
    place: DipRect,
    radius: f32,
    draw: impl FnOnce(),
) -> Result<()> {
    // SAFETY: the mask lives through PushLayer, which holds its own reference to
    // it. Each layer is popped. `mask` is released by hand, because the struct
    // doesn't do it.
    unsafe {
        let factory: ID2D1Factory = context.GetFactory()?;
        let shape = factory.CreateRoundedRectangleGeometry(&rounded(place, radius))?;
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect(place),
            geometricMask: ManuallyDrop::new(Some(shape.cast::<ID2D1Geometry>()?)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            ..Default::default()
        };
        context.PushLayer(&layer, None);
        draw();
        context.PopLayer();
        ManuallyDrop::drop(&mut layer.geometricMask);
    }
    Ok(())
}

/// Draws on a context between `BeginDraw` and `EndDraw`. Everything is in dips.
pub(crate) struct Brush<'a> {
    pub context: &'a ID2D1DeviceContext,
    pub fonts: &'a Fonts,
}

impl Brush<'_> {
    /// Everything except glass and images, which need more than one color.
    pub fn content(&self, content: &Content, r: DipRect) -> Result<()> {
        match content {
            Content::Fill { radius, color } => self.fill(r, *radius, *color),
            Content::Ring { radius, width, color } => self.ring(r, *radius, *width, *color),
            Content::Text { text, size, bold, align, color } => {
                self.text(r, text, *size, *bold, *align, *color)
            }
            Content::Glyph { glyph, color } => self.glyph(r, *glyph, *color),
            Content::Glass(_) | Content::Image(_) | Content::Cover { .. } => Ok(()),
        }
    }

    pub fn fill(&self, r: DipRect, radius: f32, fill: Color) -> Result<()> {
        // SAFETY: the context is drawing, and all values live through the calls.
        unsafe {
            let brush = self.context.CreateSolidColorBrush(&color(fill), None)?;
            self.context.FillRoundedRectangle(&rounded(r, radius), &brush);
        }
        Ok(())
    }

    pub fn ring(&self, r: DipRect, radius: f32, width: f32, line: Color) -> Result<()> {
        // SAFETY: as in `fill`.
        unsafe {
            let brush = self.context.CreateSolidColorBrush(&color(line), None)?;
            let shape = rounded(shrunk(r, width / 2.0), radius - width / 2.0);
            self.context.DrawRoundedRectangle(&shape, &brush, width, None);
        }
        Ok(())
    }

    fn text(
        &self,
        r: DipRect,
        text: &str,
        size: f32,
        bold: bool,
        align: Align,
        fill: Color,
    ) -> Result<()> {
        let line = self.fonts.line(text, size, bold, r.width, r.height)?;
        // SAFETY: as in `fill`.
        unsafe {
            line.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            self.context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = self.context.CreateSolidColorBrush(&color(fill), None)?;
            let corner = Vector2 { x: r.x, y: r.y };
            self.context.DrawTextLayout(corner, &line, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
        Ok(())
    }

    /// The color and the edge light of an island. The blur behind it isn't
    /// painted: it comes from the compositor.
    pub fn glass(&self, glass: &Glass, r: DipRect) -> Result<()> {
        if glass.tint == glass.low {
            self.fill(r, glass.radius, glass.tint)?;
        } else {
            self.fade(r, glass.radius, [glass.tint, glass.low])?;
        }
        let stop = |position, alpha: f32| D2D1_GRADIENT_STOP {
            position,
            color: color(glass.edge.alpha(glass.edge.a * alpha)),
        };
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { x: 0.0, y: r.y },
            endPoint: Vector2 { x: 0.0, y: r.y + r.height },
        };
        // SAFETY: as in `fill`.
        unsafe {
            let target: &ID2D1RenderTarget = self.context;
            let stops = target.CreateGradientStopCollection(
                &[stop(0.0, 1.0), stop(0.45, 0.25), stop(1.0, 0.4)],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = self.context.CreateLinearGradientBrush(&line, None, &stops)?;
            let shape = rounded(shrunk(r, 0.5), glass.radius - 0.5);
            self.context.DrawRoundedRectangle(&shape, &brush, 1.0, None);
        }
        Ok(())
    }

    /// From one color at the upper edge to another one at the lower edge.
    fn fade(&self, r: DipRect, radius: f32, colors: [Color; 2]) -> Result<()> {
        let stop = |position, c| D2D1_GRADIENT_STOP { position, color: color(c) };
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { x: 0.0, y: r.y },
            endPoint: Vector2 { x: 0.0, y: r.y + r.height },
        };
        // SAFETY: as in `fill`.
        unsafe {
            let target: &ID2D1RenderTarget = self.context;
            let stops = target.CreateGradientStopCollection(
                &[stop(0.0, colors[0]), stop(1.0, colors[1])],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = self.context.CreateLinearGradientBrush(&line, None, &stops)?;
            self.context.FillRoundedRectangle(&rounded(r, radius), &brush);
        }
        Ok(())
    }

    /// A soft shadow around `r`. It reaches `SHADOW_MARGIN` beyond it.
    pub fn shadow(&self, glass: &Glass, r: DipRect) -> Result<()> {
        // SAFETY: as in `fill`. The command list is only used after it is
        // closed, and the old target is put back before anything else is drawn.
        unsafe {
            let shape = self.context.CreateCommandList()?;
            let target = self.context.GetTarget()?;
            // The list remembers the transform it was made with, and drawing it
            // applies the current one too. So the shape is made without any.
            let mut transform = Matrix3x2::default();
            self.context.GetTransform(&mut transform);
            self.context.SetTransform(&Matrix3x2::identity());
            self.context.SetTarget(&shape);
            let filled = self.fill(shrunk(r, 1.0), glass.radius, glass.shadow.alpha(1.0));
            self.context.SetTarget(&target);
            self.context.SetTransform(&transform);
            filled?;
            shape.Close()?;

            let effect = self.context.CreateEffect(&CLSID_D2D1Shadow)?;
            effect.SetInput(0, &shape, true);
            effect.SetValue(
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &SHADOW_BLUR.to_ne_bytes(),
            )?;
            let c = glass.shadow;
            let bytes: Vec<u8> =
                [c.r, c.g, c.b, c.a].iter().flat_map(|v| v.to_ne_bytes()).collect();
            effect.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &bytes)?;
            self.context.DrawImage(
                &effect.GetOutput()?,
                Some(&Vector2 { x: 0.0, y: SHADOW_DROP }),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        }
        Ok(())
    }

    /// With a radius above 0, the corners are cut off.
    pub fn image(&self, picture: &Picture, r: DipRect, radius: f32) -> Result<()> {
        let bitmap = bitmap(self.context, picture, 96.0)?;
        // SAFETY: as in `fill`.
        let draw = || unsafe {
            self.context.DrawBitmap(
                &bitmap,
                Some(&rect(r)),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        };
        if radius > 0.0 {
            // SAFETY: the context is drawing.
            unsafe { inside(self.context, r, radius, draw) }?;
        } else {
            draw();
        }
        Ok(())
    }

    /// As large as possible in the middle of `r`.
    fn glyph(&self, r: DipRect, glyph: Glyph, fill: Color) -> Result<()> {
        let scale = r.width.min(r.height) / GRID;
        let place = r.centered(GRID * scale, GRID * scale);
        let point = |x: f32, y: f32| Vector2 { x: place.x + x * scale, y: place.y + y * scale };
        let round = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        // Lines and fills overlap. So everything is drawn opaque, and the layer
        // makes it transparent as a whole.
        let layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect(r),
            maskTransform: Matrix3x2::identity(),
            opacity: fill.a,
            ..Default::default()
        };
        let paths = || -> Result<Vec<(ID2D1PathGeometry, bool)>> {
            // SAFETY: the context is alive.
            let factory = unsafe { self.context.GetFactory() }?;
            // SAFETY: each sink is closed before its path is used, and the
            // segments live through their calls.
            let path = |shape: &Shape| unsafe {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                let mut open = false;
                for step in &shape.steps {
                    match *step {
                        Step::Move(x, y) => {
                            if open {
                                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                            }
                            sink.BeginFigure(point(x, y), D2D1_FIGURE_BEGIN_FILLED);
                            open = true;
                        }
                        Step::Line(x, y) => sink.AddLine(point(x, y)),
                        Step::Curve([a, b, c, d, x, y]) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: point(a, b),
                            point2: point(c, d),
                            point3: point(x, y),
                        }),
                        Step::Close => {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            open = false;
                        }
                    }
                }
                if open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sink.Close()?;
                Ok((path, shape.filled))
            };
            glyph.shapes().iter().map(path).collect()
        };
        let paths = paths()?;
        // SAFETY: as in `fill`. The layer is popped before anything can return.
        unsafe {
            let brush = self.context.CreateSolidColorBrush(&color(fill.alpha(1.0)), None)?;
            let style = self.context.GetFactory()?.CreateStrokeStyle(&round, None)?;
            self.context.PushLayer(&layer, None);
            for (path, filled) in &paths {
                if *filled {
                    self.context.FillGeometry(path, &brush, None);
                }
                self.context.DrawGeometry(path, &brush, LINE * scale, &style);
            }
            self.context.PopLayer();
        }
        Ok(())
    }
}
