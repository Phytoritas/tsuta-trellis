//! Parts of a window that Windows moves by itself, on the graphics card and without this thread. A layer also knows
//! where it is at every moment, so the same screen can be painted into a picture without any window.

use crate::canvas::Canvas;
use crate::geometry::{Color, Point, Rect};
use crate::glass::GlassShape;
use crate::graphics::Device;
use crate::motion::Curve;
use crate::wave::{Wave, unfolding};
use std::cell::{Cell, OnceCell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::Picture;
use windows::Foundation::TimeSpan;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::UI::Composition::*;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop};
use windows::core::{HSTRING, Interface, Result, h};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

thread_local! {
    static AHEAD: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// The time by which layers move. It is the usual one, except for pictures that do not want to wait.
pub fn now() -> Instant {
    Instant::now() + AHEAD.get()
}

/// Lets time pass at once. Only for a [Stage::without_window], because Windows does not follow.
pub fn pass(time: Duration) {
    AHEAD.set(AHEAD.get() + time);
}

/// How something goes to its new place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub time: Duration,
    pub delay: Duration,
    pub curve: Curve,
    /// Begins anew whenever it ends.
    pub again: bool,
}

impl Motion {
    pub const AT_ONCE: Motion = Motion::new(0, Curve::STEADY);

    pub const fn new(milliseconds: u64, curve: Curve) -> Motion {
        Motion { time: Duration::from_millis(milliseconds), delay: Duration::ZERO, curve, again: false }
    }

    pub const fn after(self, milliseconds: u64) -> Motion {
        Motion { delay: Duration::from_millis(milliseconds), ..self }
    }

    pub const fn forever(self) -> Motion {
        Motion { again: true, ..self }
    }
}

/// A number on its way.
#[derive(Clone)]
struct Track {
    from: f32,
    to: f32,
    start: Option<Instant>,
    motion: Motion,
    /// Places it passes in equal times, for ways no curve describes.
    steps: Option<Rc<[f32]>>,
    /// Windows still has an animation that holds the value.
    held: bool,
}

impl Track {
    fn still(value: f32) -> Track {
        Track { from: value, to: value, start: None, motion: Motion::AT_ONCE, steps: None, held: false }
    }

    fn go(&mut self, to: f32, now: Instant, motion: Motion) {
        let from = self.at(now);
        let moves = !motion.time.is_zero();
        *self = Track { from, to, start: moves.then_some(now), motion, steps: None, held: self.held || moves };
    }

    fn at(&self, now: Instant) -> f32 {
        let Some(start) = self.start else { return self.to };
        let since = now.saturating_duration_since(start);
        let Some(since) = since.checked_sub(self.motion.delay) else { return self.from };
        let mut part = since.as_secs_f32() / self.motion.time.as_secs_f32();
        if self.motion.again {
            part = part.fract();
        } else if part >= 1.0 {
            return self.to;
        }
        if let Some(steps) = &self.steps {
            let place = part * (steps.len() - 1) as f32;
            let index = (place as usize).min(steps.len() - 2);
            return steps[index] + (steps[index + 1] - steps[index]) * (place - index as f32);
        }
        self.from + (self.to - self.from) * self.motion.curve.at(part)
    }
}

/// What Windows composition has for this thread. It lives as long as the thread.
struct Works {
    compositor: Compositor,
    /// Belongs to one Direct2D device and is made anew with the next one.
    graphics: RefCell<Option<(ID2D1Device, CompositionGraphicsDevice)>>,
}

thread_local! {
    static WORKS: OnceCell<ManuallyDrop<Works>> = const { OnceCell::new() };
}

/// The compositor all windows of this thread share.
pub(crate) fn compositor() -> Result<Compositor> {
    crate::graphics::ensure_queue()?;
    WORKS.with(|works| {
        if let Some(works) = works.get() {
            return Ok(works.compositor.clone());
        }
        let compositor = Compositor::new()?;
        let _ = works.set(ManuallyDrop::new(Works { compositor: compositor.clone(), graphics: RefCell::default() }));
        Ok(compositor)
    })
}

fn graphics(device: &Device) -> Result<CompositionGraphicsDevice> {
    let compositor = compositor()?;
    let own = unsafe { device.context.GetDevice()? };
    WORKS.with(|works| {
        let mut kept = works.get().map(|works| works.graphics.borrow_mut());
        if let Some(Some((known, graphics))) = kept.as_deref()
            && known.as_raw() == own.as_raw()
        {
            return Ok(graphics.clone());
        }
        let made = unsafe { compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&own)? };
        if let Some(kept) = &mut kept {
            **kept = Some((own, made.clone()));
        }
        Ok(made)
    })
}

/// Lets go of what belongs to a lost device.
pub fn forget_device() {
    WORKS.with(|works| {
        if let Some(works) = works.get() {
            works.graphics.borrow_mut().take();
        }
    });
}

/// The look of a ring. It is placed by its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub radius: f32,
    /// The largest radius it will get.
    pub most: f32,
    pub width: f32,
    pub color: Color,
    pub fill: Option<Color>,
    /// Length of a dash and of the space behind it, both as a part of the width.
    pub dashes: Option<(f32, f32)>,
}

impl Ring {
    pub const fn new(radius: f32, width: f32, color: Color) -> Ring {
        Ring { radius, most: radius, width, color, fill: None, dashes: None }
    }

    fn room(&self) -> f32 {
        self.most + self.width / 2.0 + 1.0
    }
}

enum Kind {
    Group,
    Image { bitmap: RefCell<Option<ID2D1Bitmap1>>, surface: RefCell<Option<CompositionDrawingSurface>> },
    Ring(Ring, Option<CompositionEllipseGeometry>),
    Plate { radius: f32, color: Color, geometry: Option<CompositionRoundedRectangleGeometry> },
}

/// Everything that can move.
struct Tracks {
    x: Track,
    y: Track,
    opacity: Track,
    scale: Track,
    turn: Track,
    width: Track,
    height: Track,
    radius: Track,
    part: Track,
    clip: Option<[Track; 4]>,
}

struct Node {
    kind: Kind,
    /// Pixels in a unit of length, for the parts of a window that are measured in pixels.
    unit: Cell<f32>,
    /// Stays where it is when the layer is scaled or turned.
    center: Cell<Point>,
    visual: Option<ContainerVisual>,
    clip: RefCell<Option<InsetClip>>,
    tracks: RefCell<Tracks>,
    children: RefCell<Vec<Layer>>,
}

/// A part of a window with a place, an opacity and a size of its own. Copies name the same part.
#[derive(Clone)]
pub struct Layer(Rc<Node>);

impl Layer {
    fn new(kind: Kind, visual: Option<ContainerVisual>, size: (f32, f32)) -> Layer {
        let still = Track::still;
        let radius = if let Kind::Ring(ring, _) = &kind { ring.radius } else { 0.0 };
        let tracks = Tracks {
            x: still(0.0),
            y: still(0.0),
            opacity: still(1.0),
            scale: still(1.0),
            turn: still(0.0),
            width: still(size.0),
            height: still(size.1),
            radius: still(radius),
            part: still(1.0),
            clip: None,
        };
        let layer = Layer(Rc::new(Node {
            kind,
            unit: Cell::new(1.0),
            center: Cell::default(),
            visual,
            clip: RefCell::default(),
            tracks: RefCell::new(tracks),
            children: RefCell::default(),
        }));
        layer.turn_about(Point { x: size.0 / 2.0, y: size.1 / 2.0 });
        layer
    }

    /// Wraps a part of a window that is there already.
    pub(crate) fn of(visual: ContainerVisual) -> Layer {
        Layer::new(Kind::Group, Some(visual), (0.0, 0.0))
    }

    pub fn is_same(&self, other: &Layer) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Puts another layer on top of those that are in this one.
    pub fn add(&self, layer: &Layer) {
        if let (Some(own), Some(new)) = (&self.0.visual, &layer.0.visual) {
            let _ = own.Children().and_then(|children| children.InsertAtTop(new));
        }
        self.0.children.borrow_mut().push(layer.clone());
    }

    pub fn remove(&self, layer: &Layer) {
        if let (Some(own), Some(old)) = (&self.0.visual, &layer.0.visual) {
            let _ = own.Children().and_then(|children| children.Remove(old));
        }
        self.0.children.borrow_mut().retain(|known| !known.is_same(layer));
    }

    pub fn clear(&self) {
        for layer in self.0.children.take() {
            if let (Some(own), Some(old)) = (&self.0.visual, &layer.0.visual) {
                let _ = own.Children().and_then(|children| children.Remove(old));
            }
        }
    }

    /// The place that stays where it is when the layer is scaled or turned. In the middle when nothing is said.
    pub fn turn_about(&self, center: Point) {
        self.0.center.set(center);
        if let Some(visual) = &self.0.visual {
            let unit = self.0.unit.get();
            let _ = visual.SetCenterPoint(Vector3 { x: center.x * unit, y: center.y * unit, z: 0.0 });
        }
    }

    pub fn move_to(&self, place: Point, motion: Motion) {
        let now = self::now();
        let mut tracks = self.0.tracks.borrow_mut();
        tracks.x.go(place.x, now, motion);
        tracks.y.go(place.y, now, motion);
        // A ring is placed by its middle, its picture by the corner.
        let (back, unit) = (self.middle(), self.0.unit.get());
        let Some(visual) = &self.0.visual else { return };
        let Tracks { x, y, .. } = &mut *tracks;
        give(visual, [(h!("Offset.X"), x), (h!("Offset.Y"), y)], -back, unit, |[x, y]| {
            visual.SetOffset(Vector3 { x, y, z: 0.0 })
        });
    }

    pub fn fade_to(&self, opacity: f32, motion: Motion) {
        let mut tracks = self.0.tracks.borrow_mut();
        tracks.opacity.go(opacity, self::now(), motion);
        if let Some(visual) = &self.0.visual {
            give(visual, [(h!("Opacity"), &mut tracks.opacity)], 0.0, 1.0, |[opacity]| visual.SetOpacity(opacity));
        }
    }

    pub fn scale_to(&self, scale: f32, motion: Motion) {
        let mut tracks = self.0.tracks.borrow_mut();
        tracks.scale.go(scale, self::now(), motion);
        if let Some(visual) = &self.0.visual {
            let mut other = tracks.scale.clone();
            give(visual, [(h!("Scale.X"), &mut tracks.scale), (h!("Scale.Y"), &mut other)], 0.0, 1.0, |[x, y]| {
                visual.SetScale(Vector3 { x, y, z: 1.0 })
            });
        }
    }

    /// Turns to an angle in degrees.
    pub fn turn_to(&self, angle: f32, motion: Motion) {
        let mut tracks = self.0.tracks.borrow_mut();
        tracks.turn.go(angle, self::now(), motion);
        if let Some(visual) = &self.0.visual {
            give(visual, [(h!("RotationAngleInDegrees"), &mut tracks.turn)], 0.0, 1.0, |[angle]| {
                visual.SetRotationAngleInDegrees(angle)
            });
        }
    }

    /// Goes through these heights in equal times.
    pub fn sink_through(&self, heights: Rc<[f32]>, motion: Motion) {
        let (Some(first), Some(last)) = (heights.first(), heights.last()) else { return };
        let mut tracks = self.0.tracks.borrow_mut();
        let start = (!motion.time.is_zero() && heights.len() > 1).then(self::now);
        let held = tracks.y.held || start.is_some();
        tracks.y = Track { from: *first, to: *last, start, motion, steps: Some(heights), held };
        if let Some(visual) = &self.0.visual {
            let (back, unit) = (self.middle(), self.0.unit.get());
            let x = (tracks.x.to - back) * unit;
            give(visual, [(h!("Offset.Y"), &mut tracks.y)], -back, unit, |[y]| visual.SetOffset(Vector3 { x, y, z: 0.0 }));
        }
    }

    /// Changes the size of a plate or of a picture, whose pixels are stretched.
    pub fn size_to(&self, width: f32, height: f32, motion: Motion) {
        let now = self::now();
        let mut tracks = self.0.tracks.borrow_mut();
        tracks.width.go(width, now, motion);
        tracks.height.go(height, now, motion);
        let Tracks { width, height, .. } = &mut *tracks;
        let names = [h!("Size.X"), h!("Size.Y")];
        if let Kind::Plate { geometry: Some(geometry), .. } = &self.0.kind {
            let (mut width, mut height) = (width.clone(), height.clone());
            give(geometry, [(names[0], &mut width), (names[1], &mut height)], 0.0, 1.0, |[x, y]| {
                geometry.SetSize(Vector2 { x, y })
            });
        }
        if let Some(visual) = &self.0.visual {
            give(visual, [(names[0], width), (names[1], height)], 0.0, 1.0, |[x, y]| visual.SetSize(Vector2 { x, y }));
        }
    }

    /// Changes the radius of a ring, up to the largest one it was made for.
    pub fn radius_to(&self, radius: f32, motion: Motion) {
        if let Kind::Ring(ring, geometry) = &self.0.kind {
            let mut tracks = self.0.tracks.borrow_mut();
            tracks.radius.go(radius.clamp(0.0, ring.most), self::now(), motion);
            if let Some(geometry) = geometry {
                let mut other = tracks.radius.clone();
                let both = [(h!("Radius.X"), &mut tracks.radius), (h!("Radius.Y"), &mut other)];
                give(geometry, both, 0.0, 1.0, |[x, y]| geometry.SetRadius(Vector2 { x, y }));
            }
        }
    }

    /// Shows only this part of a ring, from the top and with the clock.
    pub fn part_to(&self, part: f32, motion: Motion) {
        if let Kind::Ring(_, geometry) = &self.0.kind {
            let mut tracks = self.0.tracks.borrow_mut();
            tracks.part.go(part.clamp(0.0, 1.0), self::now(), motion);
            if let Some(geometry) = geometry {
                give(geometry, [(h!("TrimEnd"), &mut tracks.part)], 0.0, 1.0, |[part]| geometry.SetTrimEnd(part));
            }
        }
    }

    /// Cuts off so much at the left, the top, the right and the bottom. For a layer with a size.
    pub fn cut_to(&self, sides: [f32; 4], motion: Motion) {
        const NAMES: [&HSTRING; 4] = [h!("LeftInset"), h!("TopInset"), h!("RightInset"), h!("BottomInset")];
        let now = self::now();
        let mut tracks = self.0.tracks.borrow_mut();
        let clip = tracks.clip.get_or_insert_with(|| std::array::from_fn(|_| Track::still(0.0)));
        clip.iter_mut().zip(sides).for_each(|(track, side)| track.go(side, now, motion));
        let Some(visual) = &self.0.visual else { return };
        let mut own = self.0.clip.borrow_mut();
        if own.is_none() {
            *own = visual.Compositor().and_then(|compositor| compositor.CreateInsetClip()).ok();
            if let Some(own) = &*own {
                let _ = visual.SetClip(own);
            }
        }
        if let Some(own) = &*own {
            let sides = clip.each_mut();
            let mut names = NAMES.into_iter();
            let sides = sides.map(|track| (names.next().unwrap_or(NAMES[0]), track));
            give(own, sides, 0.0, 1.0, |[left, top, right, bottom]| {
                own.SetLeftInset(left)?;
                own.SetTopInset(top)?;
                own.SetRightInset(right)?;
                own.SetBottomInset(bottom)
            });
        }
    }

    /// Where it is now.
    pub fn place(&self, now: Instant) -> Point {
        let tracks = self.0.tracks.borrow();
        Point { x: tracks.x.at(now), y: tracks.y.at(now) }
    }

    fn size(&self) -> (f32, f32) {
        let tracks = self.0.tracks.borrow();
        (tracks.width.to, tracks.height.to)
    }

    fn middle(&self) -> f32 {
        if let Kind::Ring(ring, _) = &self.0.kind { ring.room() } else { 0.0 }
    }

    /// From its own places to those of the layer it lies in.
    fn transform(&self, now: Instant) -> Matrix3x2 {
        let tracks = self.0.tracks.borrow();
        let center = self.0.center.get();
        let (center, back, scale) = (Vector2 { x: center.x, y: center.y }, self.middle(), tracks.scale.at(now));
        Matrix3x2::scale_around(scale, scale, center)
            * Matrix3x2::rotation_around(tracks.turn.at(now), center)
            * Matrix3x2::translation(tracks.x.at(now) - back, tracks.y.at(now) - back)
    }

    /// Paints it as it is at this moment, with everything in it.
    fn paint(&self, canvas: &mut Canvas, now: Instant, opacity: f32) {
        let tracks = self.0.tracks.borrow();
        let opacity = opacity * tracks.opacity.at(now);
        if opacity <= 0.001 {
            return;
        }
        let (width, height) = (tracks.width.at(now), tracks.height.at(now));
        let back = self.middle();
        let clip = tracks.clip.as_ref().map(|clip| {
            let [left, top, right, bottom] = std::array::from_fn(|index| clip[index].at(now));
            Rect::new(left, top, (width - left - right).max(0.0), (height - top - bottom).max(0.0))
        });
        canvas.placed(self.transform(now), |canvas| {
            let draw = |canvas: &mut Canvas| {
                match &self.0.kind {
                    Kind::Group => {}
                    Kind::Image { bitmap, .. } => {
                        if let Some(bitmap) = &*bitmap.borrow() {
                            canvas.bitmap(bitmap, Rect::new(0.0, 0.0, width, height), opacity);
                        }
                    }
                    Kind::Ring(ring, _) => {
                        let radius = tracks.radius.at(now);
                        let middle = Point { x: back, y: back };
                        if let Some(fill) = ring.fill {
                            canvas.circle(middle, radius, fill.fade(opacity));
                        }
                        canvas.dashed_ring(
                            middle,
                            radius,
                            ring.width,
                            tracks.part.at(now),
                            ring.dashes,
                            ring.color.fade(opacity),
                        );
                    }
                    Kind::Plate { radius, color, .. } => {
                        canvas.round(Rect::new(0.0, 0.0, width, height), *radius, color.fade(opacity));
                    }
                }
                self.0.children.borrow().iter().for_each(|layer| layer.paint(canvas, now, opacity));
            };
            match clip {
                Some(clip) => canvas.clipped(clip, draw),
                None => draw(canvas),
            }
        });
    }
}

/// Lets Windows carry out what the track says.
/// Hands new values to Windows, which moves them there. Values that just change are set without an animation, because
/// each of those costs time at its beginning and wakes the program at its end.
fn give<const N: usize>(
    what: &impl Interface,
    parts: [(&HSTRING, &mut Track); N],
    shift: f32,
    unit: f32,
    set: impl FnOnce([f32; N]) -> Result<()>,
) {
    if parts.iter().any(|(_, track)| track.start.is_some()) {
        return parts.iter().for_each(|(name, track)| start(what, name, track, shift, unit));
    }
    let object = parts.iter().any(|(_, track)| track.held).then(|| what.cast::<CompositionObject>());
    let values = parts.map(|(name, track)| {
        if std::mem::take(&mut track.held)
            && let Some(Ok(object)) = &object
        {
            let _ = object.StopAnimation(name);
        }
        (track.to + shift) * unit
    });
    let _ = set(values);
}

fn start(what: &impl Interface, name: &HSTRING, track: &Track, shift: f32, unit: f32) {
    let value = |at: f32| (at + shift) * unit;
    let begin = || -> Result<()> {
        let what: CompositionObject = what.cast()?;
        let compositor = what.Compositor()?;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        if let Some(steps) = &track.steps {
            let even = compositor.CreateLinearEasingFunction()?;
            for (index, step) in steps.iter().enumerate() {
                let part = index as f32 / (steps.len() - 1) as f32;
                animation.InsertKeyFrameWithEasingFunction(part, value(*step), &even)?;
            }
        } else {
            animation.InsertKeyFrame(0.0, value(track.from))?;
            animation.InsertKeyFrameWithEasingFunction(1.0, value(track.to), &easing(&compositor, track.motion.curve)?)?;
        }
        animation.SetDuration(span(track.motion.time))?;
        if !track.motion.delay.is_zero() {
            animation.SetDelayTime(span(track.motion.delay))?;
            animation.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        }
        if track.motion.again {
            animation.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        }
        what.StartAnimation(name, &animation)
    };
    let _ = begin();
}

fn span(time: Duration) -> TimeSpan {
    TimeSpan { duration: (time.as_nanos() / 100) as i64 }
}

fn easing(compositor: &Compositor, curve: Curve) -> Result<CompositionEasingFunction> {
    let (from, to) = curve.pulls();
    let point = |(x, y)| Vector2 { x, y };
    compositor.CreateCubicBezierEasingFunction(point(from), point(to))?.cast()
}

/// How many places of the wave Windows gets for one way. It draws straight ways between them.
const STEPS: usize = 24;

/// A sheet that hangs from the bar with a wavy edge.
struct Fold {
    wave: Wave,
    path: Option<CompositionPathGeometry>,
    clip: Option<CompositionGeometricClip>,
    /// The line of light along the edge.
    rim: Option<(f32, Color)>,
    line: Option<ShapeVisual>,
    /// The soft shadow under the edge, and how far down it lies when the sheet is open.
    shadow: Option<(Layer, f32)>,
    opens: bool,
    /// Where this way began, how far open and with how much sway, and how far open it ends.
    from: (f32, f32),
    goal: f32,
    start: Option<Instant>,
    time: Duration,
}

impl Fold {
    /// How far it is open and how much it sways.
    fn at(&self, now: Instant) -> (f32, f32) {
        let since = self.start.map_or(self.time, |start| now.saturating_duration_since(start));
        self.step(if self.time.is_zero() { 1.0 } else { since.as_secs_f32() / self.time.as_secs_f32() })
    }

    /// The same after a part of the way. A way that begins in the middle takes the sway along and lets it fade.
    fn step(&self, part: f32) -> (f32, f32) {
        let (open, sway) = unfolding(self.opens, part);
        let done = if self.opens { open } else { 1.0 - open };
        let way = self.goal - self.from.0;
        let rest = 1.0 - part.clamp(0.0, 1.0);
        (self.from.0 + way * done, sway * way.abs().min(1.0) + self.from.1 * rest * rest * rest)
    }
}

/// The layers of one window. From below there are the shadow of the window, the body with the blurred desktop, what
/// lies under the painted picture, the painted picture itself, and what lies above it. Lengths are device independent
/// pixels.
pub struct Stage {
    device: Device,
    compositor: Option<Compositor>,
    scale: Cell<f32>,
    /// Everything in the window, for moving it as a whole.
    pub all: Layer,
    /// Under the body. The wave does not cut it.
    pub behind: Layer,
    pub body: Layer,
    pub below: Layer,
    /// The painted picture. Its size is that of the window.
    pub content: Layer,
    pub above: Layer,
    fold: RefCell<Option<Fold>>,
}

impl Stage {
    /// Layers without a window, for pictures.
    pub fn without_window(device: &Device, scale: f32) -> Stage {
        let group = || Layer::new(Kind::Group, None, (0.0, 0.0));
        Stage {
            device: device.clone(),
            compositor: None,
            scale: Cell::new(scale),
            all: group(),
            behind: group(),
            body: group(),
            below: group(),
            content: group(),
            above: group(),
            fold: RefCell::default(),
        }
    }

    pub(crate) fn in_window(device: &Device, visuals: [&ContainerVisual; 6]) -> Result<Stage> {
        let [all, behind, body, below, content, above] = visuals.map(|visual| Layer::of(visual.clone()));
        let compositor = Some(compositor()?);
        Ok(Stage {
            device: device.clone(),
            compositor,
            scale: Cell::new(1.0),
            all,
            behind,
            body,
            below,
            content,
            above,
            fold: RefCell::default(),
        })
    }

    pub fn scale(&self) -> f32 {
        self.scale.get()
    }

    /// Follows the monitor. Painted layers have to be painted again.
    pub fn set_scale(&self, scale: f32) {
        self.scale.set(scale);
        for layer in [&self.behind, &self.below, &self.above] {
            if let Some(visual) = &layer.0.visual {
                let _ = visual.SetScale(Vector3 { x: scale, y: scale, z: 1.0 });
            }
        }
        for layer in [&self.all, &self.body, &self.content] {
            layer.0.unit.set(scale);
            layer.turn_about(layer.0.center.get());
        }
        if let Some(clip) = self.fold.borrow().as_ref().and_then(|fold| fold.clip.as_ref()) {
            let _ = clip.SetScale(Vector2 { x: scale, y: scale });
        }
    }

    /// Takes everything away that was added, and lets the window stand still.
    pub fn clear(&self) {
        for layer in [&self.behind, &self.below, &self.above] {
            layer.clear();
        }
        for layer in [&self.all, &self.body, &self.content, &self.behind, &self.below, &self.above] {
            layer.move_to(Point::default(), Motion::AT_ONCE);
            layer.fade_to(1.0, Motion::AT_ONCE);
        }
        for layer in [&self.all, &self.body, &self.content] {
            layer.scale_to(1.0, Motion::AT_ONCE);
        }
        if let Some(fold) = self.fold.take() {
            if let Some(visual) = &self.body.0.visual {
                let _ = visual.SetClip(None);
            }
            if let (Some(line), Some(above)) = (&fold.line, &self.above.0.visual) {
                let _ = above.Children().and_then(|children| children.Remove(line));
            }
        }
    }

    /// An empty layer that holds others.
    pub fn group(&self) -> Layer {
        let visual = self.compositor.as_ref().and_then(|compositor| compositor.CreateContainerVisual().ok());
        Layer::new(Kind::Group, visual, (0.0, 0.0))
    }

    /// A layer that is painted now and only moved afterwards. Not to be used while a window is being painted.
    pub fn painted(&self, canvas: &mut Canvas, width: f32, height: f32, paint: impl FnOnce(&mut Canvas)) -> Layer {
        let layer = self.image(width, height);
        self.paint_again(&layer, canvas, paint);
        layer
    }

    /// Another layer that shows the same painting, for one that stays as it is.
    pub fn twin(&self, layer: &Layer) -> Layer {
        let (width, height) = layer.size();
        let twin = self.image(width, height);
        if let (Kind::Image { bitmap: known, .. }, Kind::Image { bitmap, .. }) = (&layer.0.kind, &twin.0.kind) {
            *bitmap.borrow_mut() = known.borrow().clone();
        }
        if let (Some(known), Some(own)) = (&layer.0.visual, &twin.0.visual) {
            let share = || own.cast::<SpriteVisual>()?.SetBrush(&known.cast::<SpriteVisual>()?.Brush()?);
            let _ = share();
        }
        twin
    }

    /// Paints a painted layer anew, in the size it has.
    pub fn paint_again(&self, layer: &Layer, canvas: &mut Canvas, paint: impl FnOnce(&mut Canvas)) {
        let Kind::Image { bitmap, .. } = &layer.0.kind else { return };
        let scale = self.scale();
        let (width, height) = {
            let tracks = layer.0.tracks.borrow();
            (tracks.width.to, tracks.height.to)
        };
        let size = ((width * scale).ceil().max(1.0) as u32, (height * scale).ceil().max(1.0) as u32);
        let Ok(painted) = canvas.painted(size, scale, paint) else { return };
        if layer.0.visual.is_none() {
            *bitmap.borrow_mut() = Some(painted);
            return;
        }
        let whole = D2D_RECT_F { left: 0.0, top: 0.0, right: size.0 as f32, bottom: size.1 as f32 };
        self.fill(layer, size, |context, _| unsafe {
            let mode = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            context.DrawBitmap(&painted, Some(&whole), 1.0, mode, None, None);
            Ok(())
        });
    }

    /// A photo that fills the area and is cut at the sides that are too long. Its pixels are taken as they are, so
    /// decode it at the size it is shown in.
    pub fn photo(&self, picture: &Arc<Picture>, width: f32, height: f32) -> Layer {
        const BAND: u32 = 256;
        let layer = self.image(width, height);
        let Kind::Image { bitmap, .. } = &layer.0.kind else { return layer };
        let size = (picture.width.max(1), picture.height.max(1));
        if layer.0.visual.is_none() {
            *bitmap.borrow_mut() = Canvas::bitmap_of(&self.device.context, picture, 0, size.1).ok();
            return layer;
        }
        // In bands, so that the photo is not in memory another time.
        self.fill(&layer, size, |context, _| {
            for top in (0..size.1).step_by(BAND as usize) {
                let height = BAND.min(size.1 - top);
                let band = Canvas::bitmap_of(context, picture, top, height)?;
                let (top, bottom) = (top as f32, (top + height) as f32);
                let place = D2D_RECT_F { left: 0.0, top, right: size.0 as f32, bottom };
                unsafe {
                    context.DrawBitmap(&band, Some(&place), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
                    context.Flush(None, None)?;
                }
            }
            Ok(())
        });
        layer
    }

    pub fn ring(&self, ring: Ring) -> Layer {
        let room = ring.room() * 2.0;
        let make = |compositor: &Compositor| -> Result<(ContainerVisual, CompositionEllipseGeometry)> {
            let geometry = compositor.CreateEllipseGeometry()?;
            geometry.SetCenter(Vector2 { x: room / 2.0, y: room / 2.0 })?;
            geometry.SetRadius(Vector2 { x: ring.radius, y: ring.radius })?;
            let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
            shape.SetStrokeThickness(ring.width)?;
            shape.SetStrokeBrush(&brush(compositor, ring.color)?)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            if let Some(fill) = ring.fill {
                shape.SetFillBrush(&brush(compositor, fill)?)?;
            }
            if let Some((dash, space)) = ring.dashes {
                // Windows counts pixels here, and leaves dashes without a length out.
                shape.StrokeDashArray()?.Append((dash * ring.width).max(0.01))?;
                shape.StrokeDashArray()?.Append(space * ring.width)?;
                shape.SetStrokeDashCap(CompositionStrokeCap::Round)?;
            }
            Ok((shapes(compositor, &shape, room, room)?.cast()?, geometry))
        };
        let (visual, geometry) = self.compositor.as_ref().and_then(|compositor| make(compositor).ok()).unzip();
        Layer::new(Kind::Ring(ring, geometry), visual, (room, room))
    }

    /// An area of one colour with round corners.
    pub fn plate(&self, width: f32, height: f32, radius: f32, color: Color) -> Layer {
        let make = |compositor: &Compositor| -> Result<(ContainerVisual, CompositionRoundedRectangleGeometry)> {
            let geometry = compositor.CreateRoundedRectangleGeometry()?;
            geometry.SetSize(Vector2 { x: width, y: height })?;
            geometry.SetCornerRadius(Vector2 { x: radius, y: radius })?;
            let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
            shape.SetFillBrush(&brush(compositor, color)?)?;
            Ok((shapes(compositor, &shape, width, height)?.cast()?, geometry))
        };
        let (visual, geometry) = self.compositor.as_ref().and_then(|compositor| make(compositor).ok()).unzip();
        Layer::new(Kind::Plate { radius, color, geometry }, visual, (width, height))
    }

    fn image(&self, width: f32, height: f32) -> Layer {
        let make = |compositor: &Compositor| -> Result<ContainerVisual> {
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetSize(Vector2 { x: width, y: height })?;
            visual.cast()
        };
        let visual = self.compositor.as_ref().and_then(|compositor| make(compositor).ok());
        Layer::new(Kind::Image { bitmap: RefCell::default(), surface: RefCell::default() }, visual, (width, height))
    }

    fn fill(&self, layer: &Layer, size: (u32, u32), draw: impl FnOnce(&ID2D1DeviceContext, POINT) -> Result<()>) {
        let Kind::Image { surface, .. } = &layer.0.kind else { return };
        let work = || -> Result<()> {
            let wanted = SizeInt32 { Width: size.0 as i32, Height: size.1 as i32 };
            let mut kept = surface.borrow_mut();
            if kept.as_ref().is_none_or(|kept| kept.SizeInt32().ok() != Some(wanted)) {
                let (format, alpha) = (DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied);
                let made = graphics(&self.device)?.CreateDrawingSurface2(wanted, format, alpha)?;
                if let (Some(compositor), Some(visual)) = (&self.compositor, &layer.0.visual) {
                    let brush = compositor.CreateSurfaceBrushWithSurface(&made)?;
                    brush.SetStretch(CompositionStretch::UniformToFill)?;
                    visual.cast::<SpriteVisual>()?.SetBrush(&brush)?;
                }
                *kept = Some(made);
            }
            let Some(surface) = &*kept else { return Ok(()) };
            let surface: ICompositionDrawingSurfaceInterop = surface.cast()?;
            let mut place = POINT::default();
            unsafe {
                let whole = RECT { left: 0, top: 0, right: wanted.Width, bottom: wanted.Height };
                let context: ID2D1DeviceContext = surface.BeginDraw(Some(&whole), &mut place)?;
                context.SetDpi(96.0, 96.0);
                context.SetTransform(&Matrix3x2::translation(place.x as f32, place.y as f32));
                context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                let drawn = draw(&context, place);
                context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                surface.EndDraw()?;
                drawn
            }
        };
        let _ = work();
    }

    /// Gives the body a wavy lower edge with a line of light on it. It is folded until [Stage::unfold].
    pub fn hang(&self, wave: Wave, rim: Option<(f32, Color)>) {
        let still = Duration::ZERO;
        let mut fold = Fold {
            wave,
            path: None,
            clip: None,
            rim,
            line: None,
            shadow: None,
            opens: false,
            from: (0.0, 0.0),
            goal: 0.0,
            start: None,
            time: still,
        };
        if let Some(compositor) = &self.compositor {
            let mut make = || -> Result<()> {
                let geometry = compositor.CreatePathGeometryWithPath(&self.path(&wave, 0.0, 0.0)?)?;
                let clip = compositor.CreateGeometricClipWithGeometry(&geometry)?;
                clip.SetScale(Vector2 { x: self.scale(), y: self.scale() })?;
                if let Some(visual) = &self.body.0.visual {
                    visual.SetClip(&clip)?;
                    visual.SetBorderMode(CompositionBorderMode::Soft)?;
                }
                if let Some((width, color)) = rim {
                    let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
                    shape.SetStrokeThickness(width)?;
                    shape.SetStrokeBrush(&brush(compositor, color)?)?;
                    let line = shapes(compositor, &shape, wave.width, wave.lowest + 40.0)?;
                    if let Some(above) = &self.above.0.visual {
                        above.Children()?.InsertAtBottom(&line)?;
                    }
                    fold.line = Some(line);
                }
                (fold.path, fold.clip) = (Some(geometry), Some(clip));
                Ok(())
            };
            let _ = make();
        }
        *self.fold.borrow_mut() = Some(fold);
    }

    /// Lays a soft shadow below the edge that [Stage::hang] made. It goes along with the sheet. The blur is that of
    /// a style sheet, half of the width of the soft border.
    pub fn shade_edge(&self, down: f32, blur: f32, color: Color) {
        // So soft a picture needs few pixels. The compositor makes them larger.
        const COARSE: f32 = 8.0;
        const HIDDEN: f32 = 12.0;
        let mut kept = self.fold.borrow_mut();
        let Some(fold) = &mut *kept else { return };
        let columns = (fold.wave.width / COARSE).ceil().max(1.0) as usize;
        let edge: Vec<f32> = (0..columns).map(|column| fold.wave.height_at((column as f32 + 0.5) * COARSE, 1.0)).collect();
        let top = edge.iter().copied().fold(fold.wave.lowest, f32::min) - HIDDEN;
        let rows = ((fold.wave.lowest + down + blur * 2.2 - top) / COARSE).ceil().max(1.0) as usize;
        let mut pixels = Vec::with_capacity(columns * rows * 4);
        for row in 0..rows {
            let y = top + (row as f32 + 0.5) * COARSE;
            for edge in &edge {
                // Close to the soft border a blurred half plane has. Under the sheet it would shine through.
                let soft = 1.0 / (1.0 + ((y - edge - down) / blur * 1.7).exp());
                let alpha = color.a * soft * ((y - edge) / HIDDEN + 1.0).clamp(0.0, 1.0);
                pixels.extend([color.b, color.g, color.r, 1.0].map(|part| (part * alpha * 255.0).round() as u8));
            }
        }
        let picture = Arc::new(Picture { width: columns as u32, height: rows as u32, pixels });
        let layer = self.photo(&picture, columns as f32 * COARSE, rows as f32 * COARSE);
        layer.move_to(Point { x: 0.0, y: top - (fold.wave.lowest - fold.wave.bar) }, Motion::AT_ONCE);
        self.behind.add(&layer);
        fold.shadow = Some((layer, top));
    }

    /// Paints everything as it is at this moment, for a stage without a window. The area is that of the window, the
    /// ground stands for the blurred desktop, and the content is what the window would paint.
    pub fn paint(
        &self,
        canvas: &mut Canvas,
        area: Rect,
        now: Instant,
        ground: impl FnOnce(&mut Canvas),
        content: impl FnOnce(&mut Canvas),
    ) {
        let folded = self.fold.borrow().as_ref().map(|fold| (fold.at(now), fold.wave, fold.rim));
        let shape = folded.and_then(|((open, sway), wave, _)| wave_shape(&self.device, &wave, open, sway).ok());
        let shape: Option<ID2D1Geometry> = shape.and_then(|shape| shape.cast().ok());
        let faded = |layer: &Layer| layer.0.tracks.borrow().opacity.at(now);
        canvas.faded(area, faded(&self.all), |canvas| {
            canvas.placed(self.all.transform(now), |canvas| {
                self.behind.paint(canvas, now, 1.0);
                canvas.within_shape(area, shape.clone(), |canvas| {
                    canvas.faded(area, faded(&self.body), |canvas| {
                        canvas.placed(self.body.transform(now), |canvas| {
                            ground(canvas);
                            self.below.paint(canvas, now, 1.0);
                            canvas.faded(area, faded(&self.content), |canvas| {
                                canvas.placed(self.content.transform(now), content);
                            });
                        });
                    });
                });
                if let (Some(shape), Some((_, _, Some((width, color))))) = (&shape, folded) {
                    canvas.outline_geometry(shape, width, color);
                }
                self.above.paint(canvas, now, 1.0);
            });
        });
    }

    /// How far the sheet is open now, from 0 to 1.
    pub fn openness(&self) -> f32 {
        self.fold.borrow().as_ref().map_or(0.0, |fold| fold.at(self::now()).0)
    }

    /// Holds the sheet at a height, for example while its handle is dragged. A little more than 1 stretches it.
    pub fn hold(&self, open: f32, rider: Option<&Layer>) {
        self.go(open >= 1.0, open, Duration::ZERO, rider);
    }

    /// Unfolds the sheet, or folds it up, from wherever it is now. A layer can ride with its middle on the lowest
    /// place of the edge, like the handle.
    pub fn unfold(&self, opens: bool, time: Duration, rider: Option<&Layer>) {
        self.go(opens, f32::from(opens), time, rider);
    }

    fn go(&self, opens: bool, goal: f32, time: Duration, rider: Option<&Layer>) {
        let mut kept = self.fold.borrow_mut();
        let Some(fold) = &mut *kept else { return };
        fold.from = fold.at(self::now());
        (fold.opens, fold.goal, fold.start, fold.time) = (opens, goal, Some(self::now()), time);
        // Without a time there is only the place where it ends.
        let count = if time.is_zero() { 0 } else { STEPS };
        let steps: Vec<(f32, f32)> = (0..=count).map(|step| fold.step(step as f32 / count.max(1) as f32)).collect();
        let steps = if count == 0 { vec![(goal, 0.0)] } else { steps };
        if let Some(rider) = rider {
            let (width, height) = rider.size();
            let place = |open: f32, sway: f32| {
                let middle = fold.wave.handle(open, sway);
                Point { x: middle.x - width / 2.0, y: middle.y - height / 2.0 }
            };
            rider.move_to(place(steps[0].0, steps[0].1), Motion::AT_ONCE);
            if count > 0 {
                let heights = steps.iter().map(|(open, sway)| place(*open, *sway).y).collect();
                rider.sink_through(heights, Motion::new(time.as_millis() as u64, Curve::STEADY));
            }
        }
        if let Some((shadow, top)) = &fold.shadow {
            let lowest = fold.wave.handle(1.0, 0.0).y;
            let height = |(open, sway): &(f32, f32)| top - lowest + fold.wave.handle(*open, *sway).y;
            if count > 0 {
                let heights = steps.iter().map(height).collect();
                shadow.sink_through(heights, Motion::new(time.as_millis() as u64, Curve::STEADY));
            } else {
                shadow.move_to(Point { x: 0.0, y: height(&steps[0]) }, Motion::AT_ONCE);
            }
        }
        let (Some(compositor), Some(path)) = (&self.compositor, &fold.path) else { return };
        let begin = || -> Result<()> {
            if time.is_zero() {
                path.StopAnimation(h!("Path"))?;
                return path.SetPath(&self.path(&fold.wave, goal, 0.0)?);
            }
            let (animation, even) = (compositor.CreatePathKeyFrameAnimation()?, compositor.CreateLinearEasingFunction()?);
            for (index, (open, sway)) in steps.iter().enumerate() {
                let shape = self.path(&fold.wave, *open, *sway)?;
                animation.InsertKeyFrameWithEasingFunction(index as f32 / STEPS as f32, &shape, &even)?;
            }
            animation.SetDuration(span(time))?;
            path.StartAnimation(h!("Path"), &animation)
        };
        let _ = begin();
    }

    fn path(&self, wave: &Wave, open: f32, sway: f32) -> Result<CompositionPath> {
        GlassShape::path(&wave_shape(&self.device, wave, open, sway)?.cast()?)
    }
}

/// The body of a sheet, a little larger than the screen where no edge belongs.
fn wave_shape(device: &Device, wave: &Wave, open: f32, sway: f32) -> Result<ID2D1PathGeometry> {
    const OUT: f32 = 8.0;
    let edge = wave.edge(open, sway).map(|point| Vector2 { x: point.x, y: point.y });
    let (first, last) = (edge[0], edge[9]);
    unsafe {
        let shape = device.d2d_factory.cast::<ID2D1Factory>()?.CreatePathGeometry()?;
        let sink = shape.Open()?;
        sink.BeginFigure(Vector2 { x: -OUT, y: -OUT }, D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(Vector2 { x: wave.width + OUT, y: -OUT });
        sink.AddLine(Vector2 { x: wave.width + OUT, y: first.y });
        sink.AddLine(first);
        for pull in edge[1..].as_chunks::<3>().0 {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pull[0], point2: pull[1], point3: pull[2] });
        }
        sink.AddLine(Vector2 { x: -OUT, y: last.y });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(shape)
    }
}

fn brush(compositor: &Compositor, color: Color) -> Result<CompositionColorBrush> {
    let part = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    compositor.CreateColorBrushWithColor(windows::UI::Color {
        A: part(color.a),
        R: part(color.r),
        G: part(color.g),
        B: part(color.b),
    })
}

fn shapes(compositor: &Compositor, shape: &CompositionSpriteShape, width: f32, height: f32) -> Result<ShapeVisual> {
    let visual = compositor.CreateShapeVisual()?;
    visual.SetSize(Vector2 { x: width, y: height })?;
    visual.Shapes()?.Append(shape)?;
    // Without this the edges have steps.
    visual.SetBorderMode(CompositionBorderMode::Soft)?;
    Ok(visual)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, milliseconds: u64) -> Instant {
        start + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_track_waits_goes_and_arrives() {
        let start = Instant::now();
        let mut track = Track::still(10.0);
        track.go(110.0, start, Motion::new(200, Curve::STEADY).after(100));
        assert_eq!((track.at(start), track.at(after(start, 99))), (10.0, 10.0));
        assert!((track.at(after(start, 200)) - 60.0).abs() < 0.01);
        assert_eq!(track.at(after(start, 300)), 110.0);
        // On the way it sets out from where it is.
        track.go(10.0, after(start, 200), Motion::new(100, Curve::STEADY));
        assert!((track.at(after(start, 200)) - 60.0).abs() < 0.01);
        track.go(5.0, after(start, 250), Motion::AT_ONCE);
        assert_eq!(track.at(after(start, 250)), 5.0);
    }

    #[test]
    fn steps_and_endless_ways() {
        let start = Instant::now();
        let steps: Rc<[f32]> = Rc::new([0.0, 10.0, 0.0]);
        let motion = Motion::new(200, Curve::STEADY);
        let mut track = Track { from: 0.0, to: 0.0, start: Some(start), motion, steps: Some(steps), held: true };
        assert!((track.at(after(start, 50)) - 5.0).abs() < 0.01);
        assert!((track.at(after(start, 100)) - 10.0).abs() < 0.01);
        assert_eq!(track.at(after(start, 500)), 0.0);
        track = Track::still(0.0);
        track.go(1.0, start, motion.forever());
        assert!((track.at(after(start, 500)) - 0.5).abs() < 0.01);
    }

    #[test]
    fn a_sheet_turns_back_and_can_be_held() {
        let stage = Stage::without_window(&Device::quick().unwrap(), 1.0);
        stage.hang(Wave { width: 800.0, bar: 44.0, lowest: 400.0 }, None);
        assert_eq!(stage.openness(), 0.0);
        stage.unfold(true, Duration::from_millis(600), None);
        pass(Duration::from_millis(150));
        let open = stage.openness();
        assert!(open > 0.05 && open < 0.95, "{open}");
        stage.unfold(false, Duration::from_millis(400), None);
        assert!((stage.openness() - open).abs() < 0.05);
        pass(Duration::from_millis(400));
        assert!(stage.openness().abs() < 0.001);
        stage.hold(0.4, None);
        assert!((stage.openness() - 0.4).abs() < 0.001);
        stage.unfold(true, Duration::ZERO, None);
        assert!((stage.openness() - 1.0).abs() < 0.001);
    }

    #[test]
    fn layers_come_and_go() {
        let stage = Stage::without_window(&Device::quick().unwrap(), 1.0);
        let ring = stage.ring(Ring::new(8.0, 3.0, Color::rgb(0xFFFFFF)));
        let plate = stage.plate(10.0, 10.0, 2.0, Color::rgb(0));
        stage.below.add(&ring);
        stage.below.add(&plate);
        ring.move_to(Point { x: 20.0, y: 30.0 }, Motion::AT_ONCE);
        assert_eq!(ring.place(Instant::now()), Point { x: 20.0, y: 30.0 });
        stage.below.remove(&ring);
        assert!(stage.below.0.children.borrow().iter().all(|layer| layer.is_same(&plate)));
        stage.clear();
        assert!(stage.below.0.children.borrow().is_empty());
    }
}
