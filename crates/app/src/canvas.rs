//! Drawing over Direct2D. All lengths are device independent pixels.

use crate::geometry::{Color, Point, Rect};
use crate::graphics::Device;
use crate::icons::{self, Icon};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;
use trellis_files::api::Picture;
use windows::Win32::Globalization::{NormalizationC, NormalizeString};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{BOOL, HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular = 400,
    Medium = 500,
    Semibold = 600,
    Bold = 700,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// What stays readable when a line is too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Keep {
    Start,
    /// The middle of a name is left out. Names that begin alike differ in their ends, which also show what kind of
    /// file it is.
    Ends,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub size: f32,
    pub weight: Weight,
    pub align: Align,
    pub keep: Keep,
    /// Every character has the same width.
    pub fixed: bool,
    /// Every digit has the same width.
    pub tabular: bool,
}

impl Style {
    pub const fn new(size: f32, weight: Weight) -> Style {
        Style { size, weight, align: Align::Left, keep: Keep::Start, fixed: false, tabular: false }
    }

    pub const fn aligned(self, align: Align) -> Style {
        Style { align, ..self }
    }

    pub const fn keeping(self, keep: Keep) -> Style {
        Style { keep, ..self }
    }

    pub const fn fixed(self) -> Style {
        Style { fixed: true, ..self }
    }

    pub const fn tabular(self) -> Style {
        Style { tabular: true, ..self }
    }

    /// For the width of a text, which nothing else in the style changes.
    const fn measured(self) -> Style {
        self.aligned(Align::Left).keeping(Keep::Start)
    }

    pub fn line_height(&self) -> f32 {
        self.size * LINE
    }
}

/// Line height and baseline as parts of the font size. The baseline puts the middle of Hangul and
/// capital letters into the middle of the line, whatever fallback font a character comes from.
const LINE: f32 = 1.4;
const BASELINE: f32 = 1.05;
const UNLIMITED: f32 = 100_000.0;
/// So many bytes pictures may take before those out of sight make room.
const MOST_BYTES: usize = 224 << 20;

struct Layout {
    text: Box<str>,
    inner: IDWriteTextLayout,
    width: f32,
    height: f32,
    cut: bool,
    used: Cell<u64>,
}

struct Format {
    format: IDWriteTextFormat,
    ellipsis: IDWriteInlineObject,
}

struct Held {
    /// Keeps the address, which is the key, from being used again.
    picture: Arc<Picture>,
    bitmap: ID2D1Bitmap1,
    used: u64,
}

pub struct Canvas {
    pub device: Device,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    round_ends: ID2D1StrokeStyle1,
    /// Digits of equal width.
    figures: IDWriteTypography,
    /// Physical pixels per device independent pixel.
    scale: f32,
    frame: u64,
    language: trellis_words::Language,
    family: HSTRING,
    fixed_family: HSTRING,
    formats: HashMap<(u32, Weight, bool), Rc<Format>>,
    layouts: HashMap<u64, Rc<Layout>>,
    advances: HashMap<(char, u32, Weight, bool, bool), f32>,
    icons: HashMap<Icon, (ID2D1PathGeometry1, bool)>,
    pictures: HashMap<usize, Held>,
    grain: ID2D1BitmapBrush1,
}

fn vector(point: Point) -> Vector2 {
    Vector2 { x: point.x, y: point.y }
}

fn color(value: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: value.r, g: value.g, b: value.b, a: value.a }
}

fn edges(area: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: area.x, top: area.y, right: area.right(), bottom: area.bottom() }
}

fn rounded(area: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(area.w / 2.0).min(area.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: edges(area), radiusX: radius, radiusY: radius }
}

impl Canvas {
    pub fn new(device: Device) -> Result<Canvas> {
        unsafe {
            let context = device.context.clone();
            let brush = context.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let round_ends = device.d2d_factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?;
            let language = trellis_words::Language::current();
            let family = ui_font(&device.dwrite, language);
            // Korean letters of the first ones are exactly two Latin letters wide.
            let fixed = ["Maple Mono Normal NF KR", "Maple Mono NF KR", "D2Coding", "Cascadia Mono", "Consolas"];
            let fixed_family = first_font(&device.dwrite, &fixed);
            let grain = grain(&context)?;
            let figures = device.dwrite.CreateTypography()?;
            figures.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Canvas {
                device,
                context,
                brush,
                round_ends,
                figures,
                scale: 1.0,
                frame: 0,
                language,
                family,
                fixed_family,
                formats: HashMap::new(),
                layouts: HashMap::new(),
                advances: HashMap::new(),
                icons: HashMap::new(),
                pictures: HashMap::new(),
                grain,
            })
        }
    }

    /// Call before each picture. Forgets text and images that were not shown for a while.
    pub fn begin(&mut self, scale: f32) {
        let language = trellis_words::Language::current();
        if language != self.language {
            self.language = language;
            self.family = ui_font(&self.device.dwrite, language);
            self.formats.clear();
            self.layouts.clear();
            self.advances.clear();
        }
        self.scale = scale;
        self.frame += 1;
        let oldest = self.frame.saturating_sub(240);
        if self.layouts.len() > 2_000 {
            self.layouts.retain(|_, layout| layout.used.get() >= oldest);
        }
        if self.pictures.len() > 600 {
            self.pictures.retain(|_, held| held.used >= oldest);
        }
        let bytes = |held: &Held| held.picture.pixels.len();
        if self.pictures.values().map(bytes).sum::<usize>() > MOST_BYTES {
            let last = self.frame.saturating_sub(2);
            self.pictures.retain(|_, held| held.used >= last);
        }
    }

    /// Frees what can be made again, while nothing is drawn for a longer time.
    pub fn rest(&mut self) {
        self.pictures.clear();
        self.layouts.clear();
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Moves a coordinate to the nearest physical pixel edge.
    pub fn snap(&self, value: f32) -> f32 {
        (value * self.scale).round() / self.scale
    }

    pub fn snapped(&self, area: Rect) -> Rect {
        let x = self.snap(area.x);
        let y = self.snap(area.y);
        Rect::new(x, y, self.snap(area.right()) - x, self.snap(area.bottom()) - y)
    }

    fn paint(&self, value: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(value)) };
        &self.brush
    }

    pub fn fill(&self, area: Rect, value: Color) {
        if !area.is_empty() && value.a > 0.0 {
            unsafe { self.context.FillRectangle(&edges(area), self.paint(value)) };
        }
    }

    pub fn round(&self, area: Rect, radius: f32, value: Color) {
        if !area.is_empty() && value.a > 0.0 {
            unsafe { self.context.FillRoundedRectangle(&rounded(area, radius), self.paint(value)) };
        }
    }

    /// A border that lies completely inside the area.
    pub fn outline(&self, area: Rect, radius: f32, width: f32, value: Color) {
        let inner = area.inset(width / 2.0, width / 2.0);
        if !inner.is_empty() && value.a > 0.0 {
            let shape = rounded(inner, radius - width / 2.0);
            unsafe { self.context.DrawRoundedRectangle(&shape, self.paint(value), width, None) };
        }
    }

    pub fn circle(&self, center: Point, radius: f32, value: Color) {
        let shape = D2D1_ELLIPSE { point: vector(center), radiusX: radius, radiusY: radius };
        unsafe { self.context.FillEllipse(&shape, self.paint(value)) };
    }

    pub fn line(&self, from: Point, to: Point, width: f32, value: Color) {
        unsafe { self.context.DrawLine(vector(from), vector(to), self.paint(value), width, None) };
    }

    /// An open arc of a circle, in turns clockwise from the top.
    pub fn arc(&self, center: Point, radius: f32, from: f32, length: f32, width: f32, value: Color) {
        let at = |turn: f32| {
            let angle = turn * std::f32::consts::TAU;
            Point { x: center.x + radius * angle.sin(), y: center.y - radius * angle.cos() }
        };
        let drawn = self.shape(|sink| unsafe {
            sink.BeginFigure(vector(at(from)), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: vector(at(from + length.min(0.999))),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if length > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let Ok(path) = drawn {
            unsafe { self.context.DrawGeometry(&path, self.paint(value), width, &self.round_ends) };
        }
    }

    /// The branch between two folders, level at both ends with round bends between them.
    pub fn branch(&self, from: Point, to: Point, width: f32, value: Color) {
        let middle = (from.x + to.x) / 2.0;
        let drop = to.y - from.y;
        let bend = ((to.x - from.x) / 2.0).min(drop.abs() / 2.0);
        let down = drop.signum();
        let drawn = self.shape(|sink| unsafe {
            sink.BeginFigure(vector(from), D2D1_FIGURE_BEGIN_HOLLOW);
            if bend > 0.5 {
                sink.AddLine(Vector2 { x: middle - bend, y: from.y });
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: Vector2 { x: middle, y: from.y },
                    point2: Vector2 { x: middle, y: from.y + bend * down },
                });
                sink.AddLine(Vector2 { x: middle, y: to.y - bend * down });
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: Vector2 { x: middle, y: to.y },
                    point2: Vector2 { x: middle + bend, y: to.y },
                });
            }
            sink.AddLine(vector(to));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let Ok(path) = drawn {
            unsafe { self.context.DrawGeometry(&path, self.paint(value), width, None) };
        }
    }

    fn shape(&self, trace: impl FnOnce(&ID2D1GeometrySink)) -> Result<ID2D1PathGeometry1> {
        unsafe {
            let path = self.device.d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            trace(&sink);
            sink.Close()?;
            Ok(path)
        }
    }

    pub fn icon(&mut self, icon: Icon, area: Rect, width: f32, value: Color) {
        if !self.icons.contains_key(&icon) {
            let (data, filled) = icons::shape(icon);
            let Ok(path) = self.shape(|sink| trace(data, filled, sink)) else {
                return;
            };
            self.icons.insert(icon, (path, filled));
        }
        let (path, filled) = &self.icons[&icon];
        let grow = area.w / 24.0;
        unsafe {
            self.context.SetTransform(&Matrix3x2 { m11: grow, m12: 0.0, m21: 0.0, m22: grow, m31: area.x, m32: area.y });
            if *filled {
                self.context.FillGeometry(path, self.paint(value), None);
            } else {
                self.context.DrawGeometry(path, self.paint(value), width / grow, &self.round_ends);
            }
            self.context.SetTransform(&Matrix3x2::identity());
        }
    }

    fn stops(&self, stops: &[(f32, Color)]) -> Result<ID2D1GradientStopCollection1> {
        let stops: Vec<_> =
            stops.iter().map(|(position, value)| D2D1_GRADIENT_STOP { position: *position, color: color(*value) }).collect();
        unsafe {
            self.context.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
        }
    }

    /// Fills the area with colours that change along the line between two points.
    pub fn blend(&self, area: Rect, radius: f32, from: Point, to: Point, stops: &[(f32, Color)]) {
        if area.is_empty() {
            return;
        }
        if let Ok(brush) = self.linear(from, to, stops) {
            unsafe { self.context.FillRoundedRectangle(&rounded(area, radius), &brush) };
        }
    }

    /// A border inside the area with colours that change along the line between two points.
    pub fn blend_outline(&self, area: Rect, radius: f32, width: f32, from: Point, to: Point, stops: &[(f32, Color)]) {
        let inner = area.inset(width / 2.0, width / 2.0);
        if let Ok(brush) = self.linear(from, to, stops) {
            unsafe { self.context.DrawRoundedRectangle(&rounded(inner, radius - width / 2.0), &brush, width, None) };
        }
    }

    fn linear(&self, from: Point, to: Point, stops: &[(f32, Color)]) -> Result<ID2D1LinearGradientBrush> {
        let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: vector(from), endPoint: vector(to) };
        let stops = self.stops(stops)?;
        unsafe { self.context.CreateLinearGradientBrush(&ends, None, &stops) }
    }

    /// A soft light that fades out towards the given radius.
    pub fn glow(&self, area: Rect, center: Point, radius: Point, value: Color) {
        if area.is_empty() || value.a <= 0.0 {
            return;
        }
        let stops = [(0.0, value), (0.35, value.fade(0.72)), (0.7, value.fade(0.22)), (1.0, value.alpha(0.0))];
        let made = self.stops(&stops).and_then(|stops| unsafe {
            self.context.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: vector(center),
                    gradientOriginOffset: Vector2 { x: 0.0, y: 0.0 },
                    radiusX: radius.x,
                    radiusY: radius.y,
                },
                None,
                &stops,
            )
        });
        if let Ok(brush) = made {
            unsafe { self.context.FillRectangle(&edges(area), &brush) };
        }
    }

    /// A soft shadow around the area, slightly lower than the area itself.
    pub fn shadow(&self, area: Rect, radius: f32, spread: f32, value: Color) {
        const STEPS: usize = 14;
        for step in 0..STEPS {
            let part = step as f32 / STEPS as f32;
            let grow = spread * (1.0 - part);
            let layer = area.inset(-grow, -grow).moved(0.0, spread * 0.28);
            self.round(layer, radius + grow, value.fade((0.25 + part) / STEPS as f32));
        }
    }

    /// The fine grain of frosted glass. It also hides the steps in very soft colour changes.
    pub fn grain(&self, area: Rect, opacity: f32) {
        let pixel = 1.0 / self.scale;
        unsafe {
            self.grain.SetOpacity(opacity);
            self.grain.SetTransform(&Matrix3x2 { m11: pixel, m12: 0.0, m21: 0.0, m22: pixel, m31: 0.0, m32: 0.0 });
            self.context.FillRectangle(&edges(area), &self.grain);
        }
    }

    /// Copies and blurs what was drawn inside the area so far. Nothing may be clipped at that time.
    pub fn frost(&self, area: Rect) -> Option<Frost> {
        const BLUR: f32 = 15.0;
        let area = self.snapped(area);
        let pixel = |value: f32| (value.max(0.0) * self.scale).round() as u32;
        let from =
            D2D_RECT_U { left: pixel(area.x), top: pixel(area.y), right: pixel(area.right()), bottom: pixel(area.bottom()) };
        let size = D2D_SIZE_U { width: from.right - from.left, height: from.bottom - from.top };
        let dpi = 96.0 * self.scale;
        let about = D2D1_BITMAP_PROPERTIES1 { pixelFormat: PIXELS, dpiX: dpi, dpiY: dpi, ..Default::default() };
        let part = D2D1_IMAGE_BRUSH_PROPERTIES {
            sourceRectangle: D2D_RECT_F { left: 0.0, top: 0.0, right: area.w, bottom: area.h },
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        let transform = Matrix3x2 { m31: area.x, m32: area.y, ..Matrix3x2::identity() };
        let brush = unsafe {
            let copy = self.context.CreateBitmap(size, None, 0, &about).ok()?;
            copy.CopyFromRenderTarget(None, &self.context, Some(&from)).ok()?;
            let blur = self.context.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
            blur.SetInput(0, &copy, true);
            let (spread, edge) =
                (D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32);
            blur.SetValue(spread, D2D1_PROPERTY_TYPE_FLOAT, &BLUR.to_ne_bytes()).ok()?;
            blur.SetValue(edge, D2D1_PROPERTY_TYPE_ENUM, &D2D1_BORDER_MODE_HARD.0.to_ne_bytes()).ok()?;
            let ink = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform };
            self.context.CreateImageBrush(&blur.GetOutput().ok()?, &part, Some(&ink)).ok()?
        };
        Some(Frost(brush))
    }

    /// Puts the blurred copy in place of what is there.
    pub fn frosted(&self, frost: &Frost, area: Rect, radius: f32) {
        unsafe {
            self.context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.context.FillRoundedRectangle(&rounded(self.snapped(area), radius), &frost.0);
            self.context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    /// Draws only inside the area.
    pub fn clipped<R>(&mut self, area: Rect, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let area = self.snapped(Rect { w: area.w.max(0.0), h: area.h.max(0.0), ..area });
        unsafe { self.context.PushAxisAlignedClip(&edges(area), D2D1_ANTIALIAS_MODE_ALIASED) };
        let result = draw(self);
        unsafe { self.context.PopAxisAlignedClip() };
        result
    }

    /// Draws everything as one group that is partly see-through.
    pub fn faded<R>(&mut self, area: Rect, opacity: f32, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        if opacity >= 0.999 {
            return draw(self);
        }
        self.grouped(area, opacity.max(0.0), None, draw)
    }

    /// Draws only inside the area. Where something is hidden behind the left or right side, the
    /// picture fades out towards it. The amounts tell how much is hidden.
    pub fn soft_sides<R>(&mut self, area: Rect, left: f32, right: f32, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let ends = (Point { x: area.x, y: 0.0 }, Point { x: area.right(), y: 0.0 });
        self.soft(area, ends, area.w, left, right, draw)
    }

    /// The same towards the upper and the lower side.
    pub fn soft_ends<R>(&mut self, area: Rect, above: f32, below: f32, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let ends = (Point { x: 0.0, y: area.y }, Point { x: 0.0, y: area.bottom() });
        self.soft(area, ends, area.h, above, below, draw)
    }

    fn soft<R>(
        &mut self,
        area: Rect,
        (from, to): (Point, Point),
        length: f32,
        before: f32,
        behind: f32,
        draw: impl FnOnce(&mut Canvas) -> R,
    ) -> R {
        const FADE: f32 = 26.0;
        let (before, behind) = ((before / FADE).clamp(0.0, 1.0), (behind / FADE).clamp(0.0, 1.0));
        if before + behind < 0.01 || length < FADE * 3.0 {
            return self.clipped(area, draw);
        }
        let ink = |amount: f32| Color::rgb(0).alpha(1.0 - amount);
        let part = FADE / length;
        let stops = [(0.0, ink(before)), (part, ink(0.0)), (1.0 - part, ink(0.0)), (1.0, ink(behind))];
        let brush = self.linear(from, to, &stops).and_then(|brush| brush.cast::<ID2D1Brush>()).ok();
        self.grouped(area, 1.0, brush, draw)
    }

    fn grouped<R>(&mut self, area: Rect, opacity: f32, brush: Option<ID2D1Brush>, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: edges(area),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(brush),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.context.PushLayer(&layer, None);
            ManuallyDrop::drop(&mut layer.opacityBrush);
        }
        let result = draw(self);
        unsafe { self.context.PopLayer() };
        result
    }

    /// Fills the area with the picture, cutting off what sticks out on the longer side.
    pub fn picture(&mut self, picture: &Arc<Picture>, area: Rect, radius: f32, opacity: f32) {
        if area.is_empty() || picture.width == 0 || picture.height == 0 {
            return;
        }
        let frame = self.frame;
        let key = Arc::as_ptr(picture) as usize;
        if !self.pictures.contains_key(&key) {
            let Ok(bitmap) = self.upload(picture) else {
                return;
            };
            self.pictures.insert(key, Held { picture: picture.clone(), bitmap, used: frame });
        }
        let Some(held) = self.pictures.get_mut(&key) else {
            return;
        };
        held.used = frame;
        let (width, height) = (picture.width as f32, picture.height as f32);
        let grow = (area.w / width).max(area.h / height);
        let transform = Matrix3x2 {
            m11: grow,
            m12: 0.0,
            m21: 0.0,
            m22: grow,
            m31: area.x + (area.w - width * grow) / 2.0,
            m32: area.y + (area.h - height * grow) / 2.0,
        };
        let shrinks = grow * self.scale < 0.75;
        let made = unsafe {
            self.context.CreateBitmapBrush(
                &held.bitmap,
                Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: if shrinks {
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
                    } else {
                        D2D1_INTERPOLATION_MODE_LINEAR
                    },
                }),
                Some(&D2D1_BRUSH_PROPERTIES { opacity, transform }),
            )
        };
        if let Ok(brush) = made {
            unsafe { self.context.FillRoundedRectangle(&rounded(area, radius), &brush) };
        }
    }

    fn upload(&self, picture: &Picture) -> Result<ID2D1Bitmap1> {
        debug_assert_eq!(picture.pixels.len(), picture.width as usize * picture.height as usize * 4);
        bitmap(&self.context, &picture.pixels, picture.width, picture.height)
    }
}

/// Colours in the order blue, green, red, opacity, multiplied with the opacity already.
const PIXELS: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

/// A blurred copy of a part of the picture, the ground of glass that floats above it.
pub struct Frost(ID2D1ImageBrush);

fn bitmap(context: &ID2D1DeviceContext, pixels: &[u8], width: u32, height: u32) -> Result<ID2D1Bitmap1> {
    let about = D2D1_BITMAP_PROPERTIES1 { pixelFormat: PIXELS, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    unsafe { context.CreateBitmap(D2D_SIZE_U { width, height }, Some(pixels.as_ptr().cast()), width * 4, &about) }
}

/// Black and white dots of different strength, in a tile that repeats.
fn grain(context: &ID2D1DeviceContext) -> Result<ID2D1BitmapBrush1> {
    const SIDE: u32 = 128;
    let mut seed = 0x9E37_79B9u32;
    let dots = (0..SIDE * SIDE).flat_map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let strength = (seed >> 24) as u8;
        let shade = if seed & 1 == 0 { 0 } else { strength };
        [shade, shade, shade, strength]
    });
    let tile = bitmap(context, &dots.collect::<Vec<u8>>(), SIDE, SIDE)?;
    let repeated = D2D1_BITMAP_BRUSH_PROPERTIES1 {
        extendModeX: D2D1_EXTEND_MODE_WRAP,
        extendModeY: D2D1_EXTEND_MODE_WRAP,
        interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    };
    unsafe { context.CreateBitmapBrush(&tile, Some(&repeated), None) }
}

/// Text.
impl Canvas {
    /// One line in the middle of the area. Returns true when it had to be cut.
    pub fn text(&mut self, text: &str, area: Rect, style: Style, value: Color) -> bool {
        if text.is_empty() || area.w <= 1.0 {
            return false;
        }
        let Some(layout) = self.layout(text, style, area.w, false) else {
            return false;
        };
        let top = area.y + (area.h - style.line_height()) / 2.0;
        self.draw_layout(&layout, Point { x: area.x, y: top }, value);
        layout.cut
    }

    /// Several lines from the top of the area. Returns their height.
    pub fn paragraph(&mut self, text: &str, area: Rect, style: Style, value: Color) -> f32 {
        let Some(layout) = self.layout(text, style, area.w, true) else {
            return 0.0;
        };
        self.draw_layout(&layout, Point { x: area.x, y: area.y }, value);
        layout.height
    }

    pub fn paragraph_height(&mut self, text: &str, width: f32, style: Style) -> f32 {
        self.layout(text, style, width, true).map_or(0.0, |layout| layout.height)
    }

    pub fn width(&mut self, text: &str, style: Style) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.layout(text, style.measured(), UNLIMITED, false).map_or(0.0, |layout| layout.width)
    }

    /// Adds up the widths of single characters. Quick enough for thousands of names.
    pub fn rough_width(&mut self, text: &str, style: Style) -> f32 {
        composed(text).chars().map(|letter| self.advance(letter, style)).sum()
    }

    /// The width of one character.
    pub fn advance(&mut self, letter: char, style: Style) -> f32 {
        // All syllables are as wide as each other, and so are all Chinese characters.
        let alike = match letter {
            '가'..='힣' => '가',
            '\u{4E00}'..='\u{9FFF}' => '\u{4E00}',
            _ => letter,
        };
        let key = (alike, style.size.to_bits(), style.weight, style.fixed, style.tabular);
        if let Some(advance) = self.advances.get(&key) {
            return *advance;
        }
        if letter.is_ascii_graphic() {
            // All of them together take no longer than one. The spaces keep them from joining each other.
            let letters: String = ('!'..='~').flat_map(|letter| [letter, ' ']).collect();
            let stops = self.stops_of(&letters, style);
            for (letter, around) in ('!'..='~').zip(stops.windows(2).step_by(2)) {
                self.advances.insert((letter, key.1, key.2, key.3, key.4), around[1].1 - around[0].1);
            }
            if let Some(advance) = self.advances.get(&key) {
                return *advance;
            }
        }
        let advance = self.width(alike.encode_utf8(&mut [0; 4]), style);
        self.advances.insert(key, advance);
        advance
    }

    /// Horizontal position in front of every character and behind the last one, with byte indexes.
    pub fn stops_of(&mut self, text: &str, style: Style) -> Vec<(usize, f32)> {
        let mut stops = vec![(0, 0.0)];
        let Some(layout) = self.layout(text, style.measured(), UNLIMITED, false) else {
            return stops;
        };
        let mut position = 0;
        let mut last = 0.0f32;
        for (index, letter) in text.char_indices() {
            position += letter.len_utf16() as u32;
            let (mut x, mut y) = (0.0, 0.0);
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            if unsafe { layout.inner.HitTestTextPosition(position, false, &mut x, &mut y, &mut metrics) }.is_ok() {
                last = last.max(x);
            }
            stops.push((index + letter.len_utf8(), last));
        }
        stops
    }

    fn draw_layout(&self, layout: &Layout, at: Point, value: Color) {
        unsafe {
            self.context.DrawTextLayout(
                Vector2 { x: at.x, y: self.snap(at.y) },
                &layout.inner,
                self.paint(value),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    fn layout(&mut self, text: &str, style: Style, width: f32, wrap: bool) -> Option<Rc<Layout>> {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        (style.size.to_bits(), style.weight, style.align, style.keep, style.fixed, style.tabular).hash(&mut hasher);
        (width.to_bits(), wrap).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(layout) = self.layouts.get(&key)
            && *layout.text == *text
        {
            layout.used.set(self.frame);
            return Some(layout.clone());
        }
        let layout = Rc::new(self.build(text, style, width, wrap)?);
        self.layouts.insert(key, layout.clone());
        Some(layout)
    }

    fn build(&mut self, text: &str, style: Style, width: f32, wrap: bool) -> Option<Layout> {
        let ends = style.keep == Keep::Ends && !wrap;
        // Letters next to each other are sometimes narrower than one by one.
        if !ends || self.rough_width(text, style) <= width * 1.02 + 1.0 {
            let whole = self.build_layout(text, style, width, wrap).ok()?;
            if !ends || !whole.cut {
                return Some(whole);
            }
        }
        match self.build_ends(text, style, width) {
            Some(short) => Some(Layout { text: text.into(), cut: true, ..short }),
            None => self.build_layout(text, style, width, wrap).ok(),
        }
    }

    /// The start and the end of a line that is too long, with a sign for what is missing between them.
    fn build_ends(&mut self, text: &str, style: Style, width: f32) -> Option<Layout> {
        let letters: Vec<char> = composed(text).chars().collect();
        let widths: Vec<f32> = letters.iter().map(|letter| self.advance(*letter, style)).collect();
        let mut room = width - self.advance('…', style);
        for _ in 0..4 {
            let (head, tail) = ends(&letters, &widths, room);
            if head == 0 || tail == 0 {
                break;
            }
            let head: String = letters[..head].iter().collect();
            let tail: String = letters[letters.len() - tail..].iter().collect();
            let short = format!("{}…{}", head.trim_end(), tail.trim_start());
            // Letters next to each other are sometimes wider than one by one, too.
            let over = self.width(&short, style) - width;
            if over <= 0.0 {
                return self.build_layout(&short, style, width, false).ok().filter(|layout| !layout.cut);
            }
            room -= over + 0.5;
        }
        None
    }

    fn build_layout(&mut self, text: &str, style: Style, width: f32, wrap: bool) -> Result<Layout> {
        let format = self.format(style)?;
        let letters: Vec<u16> = composed(text).encode_utf16().collect();
        unsafe {
            let inner = self.device.dwrite.CreateTextLayout(&letters, &format.format, width.max(1.0), UNLIMITED)?;
            inner.SetTextAlignment(match style.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if style.tabular {
                let whole = DWRITE_TEXT_RANGE { startPosition: 0, length: letters.len() as u32 };
                inner.SetTypography(&self.figures, whole)?;
            }
            if wrap {
                inner.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            } else {
                let by_letters =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                inner.SetTrimming(&by_letters, &format.ellipsis)?;
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            inner.GetMetrics(&mut metrics)?;
            let mut lines = [DWRITE_LINE_METRICS::default(); 1];
            let mut count = 0;
            let cut = !wrap && inner.GetLineMetrics(Some(&mut lines), &mut count).is_ok() && lines[0].isTrimmed.as_bool();
            Ok(Layout {
                text: text.into(),
                inner,
                width: metrics.widthIncludingTrailingWhitespace,
                height: metrics.height,
                cut,
                used: Cell::new(self.frame),
            })
        }
    }

    fn format(&mut self, style: Style) -> Result<Rc<Format>> {
        let key = (style.size.to_bits(), style.weight, style.fixed);
        if let Some(format) = self.formats.get(&key) {
            return Ok(format.clone());
        }
        let family = if style.fixed { &self.fixed_family } else { &self.family };
        let format = unsafe {
            let format = self.device.dwrite.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(style.weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                if self.language == trellis_words::Language::Korean { w!("ko-KR") } else { w!("en-US") },
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, style.size * LINE, style.size * BASELINE)?;
            let ellipsis = self.device.dwrite.CreateEllipsisTrimmingSign(&format)?;
            Rc::new(Format { format, ellipsis })
        };
        self.formats.insert(key, format.clone());
        Ok(format)
    }
}

fn ui_font(dwrite: &IDWriteFactory3, language: trellis_words::Language) -> HSTRING {
    if language == trellis_words::Language::Korean {
        first_font(dwrite, &["Pretendard", "Pretendard Variable", "Noto Sans KR", "Malgun Gothic"])
    } else {
        first_font(dwrite, &["Segoe UI Variable Text", "Segoe UI"])
    }
}

fn first_font(dwrite: &IDWriteFactory3, names: &[&str]) -> HSTRING {
    let factory: &IDWriteFactory = dwrite;
    let mut fonts = None;
    unsafe {
        if factory.GetSystemFontCollection(&mut fonts, false).is_ok()
            && let Some(fonts) = fonts
        {
            for name in names {
                let (mut index, mut exists) = (0, BOOL::default());
                let name = HSTRING::from(*name);
                if fonts.FindFamilyName(&name, &mut index, &mut exists).is_ok() && exists.as_bool() {
                    return name;
                }
            }
        }
    }
    HSTRING::from("Segoe UI")
}

/// How many letters of a line stay at its start and at its end when the middle is left out, given the width of each.
/// The end gets the smaller part, or as much as the ending of a file name needs.
fn ends(letters: &[char], widths: &[f32], room: f32) -> (usize, usize) {
    let dot = letters.iter().rposition(|letter| *letter == '.').filter(|dot| *dot > 0 && letters.len() - dot <= 9);
    let ending: f32 = dot.map_or(0.0, |dot| widths[dot..].iter().sum());
    let part = if ending <= room * 0.7 { ending.max(room * 0.4) } else { room * 0.4 };
    let count = |widths: &mut dyn Iterator<Item = &f32>, room: f32| {
        let mut taken = 0.0;
        widths
            .take_while(|width| {
                taken += **width;
                taken <= room + 0.01
            })
            .count()
    };
    let mut tail = count(&mut widths.iter().rev(), part);
    // A sign without a width belongs to the letter in front of it.
    while tail > 0 && widths[letters.len() - tail] == 0.0 {
        tail -= 1;
    }
    let (start, end) = widths.split_at(letters.len() - tail);
    (count(&mut start.iter(), room - end.iter().sum::<f32>()), tail)
}

/// Names from macOS store Hangul and accents in pieces. Puts them together for display.
pub fn composed(text: &str) -> Cow<'_, str> {
    let in_pieces = text.chars().any(|letter| {
        matches!(letter,
            '\u{0300}'..='\u{036F}' | '\u{1100}'..='\u{11FF}' | '\u{3099}'..='\u{309A}'
            | '\u{A960}'..='\u{A97F}' | '\u{D7B0}'..='\u{D7FF}')
    });
    if !in_pieces {
        return Cow::Borrowed(text);
    }
    let letters: Vec<u16> = text.encode_utf16().collect();
    let mut whole = vec![0u16; letters.len() + 16];
    let length = unsafe { NormalizeString(NormalizationC, &letters, Some(&mut whole)) };
    if length <= 0 {
        return Cow::Borrowed(text);
    }
    Cow::Owned(String::from_utf16_lossy(&whole[..length as usize]))
}

/// Turns SVG path data with absolute commands into a Direct2D figure.
fn trace(data: &str, filled: bool, sink: &ID2D1GeometrySink) {
    let mut numbers = Vec::new();
    let mut command = ' ';
    let mut at = Vector2 { x: 0.0, y: 0.0 };
    let mut open = false;
    let begin = if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW };
    let mut run = |command: char, numbers: &[f32]| unsafe {
        let end = |count: usize| Vector2 { x: numbers[count - 2], y: numbers[count - 1] };
        match command {
            'M' => {
                if open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                at = end(2);
                sink.BeginFigure(at, begin);
                open = true;
            }
            'L' => {
                at = end(2);
                sink.AddLine(at);
            }
            'H' => {
                at.x = numbers[0];
                sink.AddLine(at);
            }
            'V' => {
                at.y = numbers[0];
                sink.AddLine(at);
            }
            'Q' => {
                at = end(4);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: end(2), point2: at });
            }
            'C' => {
                at = end(6);
                sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: end(2), point2: end(4), point3: at });
            }
            'A' => {
                at = end(7);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: at,
                    size: D2D_SIZE_F { width: numbers[0], height: numbers[1] },
                    rotationAngle: numbers[2],
                    arcSize: if numbers[3] != 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    sweepDirection: if numbers[4] != 0.0 {
                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                    } else {
                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                    },
                });
            }
            'Z' => {
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                open = false;
            }
            _ => {}
        }
    };
    for word in data.split([' ', ',', '\n']).filter(|word| !word.is_empty()) {
        let mut rest = word;
        if let Some(letter) = word.chars().next().filter(char::is_ascii_alphabetic) {
            command = letter;
            numbers.clear();
            rest = &word[1..];
        }
        if let Ok(number) = rest.parse::<f32>() {
            numbers.push(number);
        }
        let needed = match command {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => 0,
        };
        if numbers.len() == needed {
            run(command, &numbers);
            numbers.clear();
        }
    }
    if open {
        unsafe { sink.EndFigure(D2D1_FIGURE_END_OPEN) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_in_pieces_is_put_together() {
        assert_eq!(composed("\u{1100}\u{116A}\u{1109}\u{1175}\u{11AF}.jpg"), "과실.jpg");
        assert!(matches!(composed("과실.jpg"), Cow::Borrowed(_)));
    }

    #[test]
    fn both_ends_of_a_long_name_stay() {
        let cut = |name: &str, room: f32| {
            let letters: Vec<char> = name.chars().collect();
            let widths: Vec<f32> = letters.iter().map(|letter| if *letter == '\u{FE0F}' { 0.0 } else { 10.0 }).collect();
            let (head, tail) = ends(&letters, &widths, room);
            (letters[..head].iter().collect::<String>(), letters[letters.len() - tail..].iter().collect::<String>())
        };
        let both = |head: &str, tail: &str| (head.to_owned(), tail.to_owned());
        assert_eq!(cut("기공 전도도 분석 v12.docx", 100.0), both("기공 전도", ".docx"));
        assert_eq!(cut("기공 전도도 분석 v12.docx", 150.0), both("기공 전도도 분석", "2.docx"));
        assert_eq!(cut("amd64_windows_9818_c8366", 100.0), both("amd64_", "8366"));
        // An ending longer than the room does not push the start away.
        assert_eq!(cut("사진 목록.markdown", 60.0), both("사진 목", "wn"));
        assert_eq!(cut("연구 노트 ❤\u{FE0F}", 40.0), both("연구 ", "❤\u{FE0F}"));
        assert_eq!(cut("연구", 5.0), both("", ""));
    }
}
