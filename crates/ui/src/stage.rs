//! Shows frames on one monitor and moves things to their new places.
//!
//! Each node of a frame is a visual in Windows' compositor. When a new frame
//! arrives, a node that was there before travels to its new place with a
//! spring, a new one fades in, and a missing one fades out. The compositor runs
//! all of that by itself. This process sleeps meanwhile.

use std::collections::HashMap;
use std::time::Duration;

use bar_core::frame::{Align, Content, Frame, Glass, Node, NodeId};
use bar_core::spring::{Motion, Spring};
use windows::Foundation::{IReference, TimeSpan};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionAnimation, Compositor, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::core::{HSTRING, Interface, Result, h};
use windows_numerics::{Vector2, Vector3};

use crate::graphics::{Graphics, shadow_margin};

pub struct Stage {
    root: ContainerVisual,
    /// Pixels per dip.
    scale: f32,
    parts: HashMap<NodeId, Part>,
    /// Fading out, until the time in seconds.
    leaving: Vec<(f64, SpriteVisual)>,
    /// Connects the visuals to the window.
    _target: DesktopWindowTarget,
}

struct Part {
    node: Node,
    body: SpriteVisual,
    /// Width and height in pixels that the content was painted for.
    size: (i32, i32),
    x: Motion,
    y: Motion,
    width: Motion,
    height: Motion,
    grown: Motion,
    opacity: Motion,
}

/// How far below its place something starts, in dips.
const RISE: f32 = 8.0;
const FIRST_RISE: f32 = 70.0;
/// Upwards, in dips per second. This makes a jump of about 14 dips.
const HOP: f32 = 620.0;
const FADE_SECONDS: f64 = 0.35;

impl Stage {
    pub fn new(graphics: &Graphics, window: HWND, dpi: u32) -> Result<Self> {
        let interop: ICompositorDesktopInterop = graphics.compositor.cast()?;
        // SAFETY: the window belongs to this thread and outlives the stage.
        let target = unsafe { interop.CreateDesktopWindowTarget(window, true) }?;
        let root = graphics.compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let scale = dpi as f32 / 96.0;
        Ok(Self { root, scale, parts: HashMap::new(), leaving: Vec::new(), _target: target })
    }

    /// Goes to this frame, with movement or at once.
    pub fn show(&mut self, graphics: &mut Graphics, frame: &Frame, animate: bool) -> Result<()> {
        let now = graphics.seconds();
        let children = self.root.Children()?;
        self.leaving.retain(|(until, body)| *until > now || children.Remove(body).is_err());

        let mut old = std::mem::take(&mut self.parts);
        let first = old.is_empty();
        let mut below: Option<SpriteVisual> = None;
        for node in &frame.nodes {
            let part = match old.remove(&node.id) {
                Some(mut part) => {
                    part.change(graphics, node, self.scale, now, animate)?;
                    part
                }
                None => {
                    let rise = if first { FIRST_RISE } else { RISE };
                    let part = Part::new(graphics, node, self.scale, now, animate.then_some(rise))?;
                    match &below {
                        Some(below) => children.InsertAbove(&part.body, below)?,
                        None => children.InsertAtBottom(&part.body)?,
                    }
                    part
                }
            };
            below = Some(part.body.clone());
            // Two nodes with one id are a mistake in the frame. Whatever loses
            // its place here must go, or it would stay on the screen for good.
            if let Some(lost) = self.parts.insert(node.id, part) {
                children.Remove(&lost.body)?;
            }
        }
        for (_, mut part) in old {
            if animate {
                part.fade_out(&graphics.compositor, now)?;
                self.leaving.push((now + FADE_SECONDS, part.body));
            } else {
                children.Remove(&part.body)?;
            }
        }
        Ok(())
    }

    /// Lets something jump up once. It lands by itself.
    pub fn hop(&mut self, graphics: &Graphics, id: NodeId) -> Result<()> {
        let now = graphics.seconds();
        let speed = -HOP * self.scale;
        match self.parts.get_mut(&id) {
            Some(part) => part.push_up(&graphics.compositor, speed, now),
            None => Ok(()),
        }
    }
}

/// Whole pixels, so text and icons stay sharp.
fn pixels(node: &Node, scale: f32) -> (f32, f32, f32, f32) {
    let r = node.rect;
    let (x, y) = ((r.x * scale).round(), (r.y * scale).round());
    let right = ((r.x + r.width) * scale).round();
    let bottom = ((r.y + r.height) * scale).round();
    (x, y, (right - x).max(1.0), (bottom - y).max(1.0))
}

impl Part {
    fn new(
        graphics: &mut Graphics,
        node: &Node,
        scale: f32,
        now: f64,
        rise: Option<f32>,
    ) -> Result<Self> {
        let (_, _, width, height) = pixels(node, scale);
        let body = graphics.compositor.CreateSpriteVisual()?;
        // Where it starts: in the thing that it grows out of, or a bit lower.
        let mut first = node.clone();
        match (rise, node.from) {
            (Some(_), Some(from)) => first.rect = from,
            (Some(rise), None) => first.rect.y += rise,
            _ => {}
        }
        let (x, y, first_width, first_height) = pixels(&first, scale);
        let opacity = if rise.is_some() { 0.0 } else { node.opacity };
        body.SetOffset(Vector3 { x, y, z: 0.0 })?;
        body.SetSize(Vector2 { x: first_width, y: first_height })?;
        body.SetScale(Vector3 { x: node.scale, y: node.scale, z: 1.0 })?;
        body.SetOpacity(opacity)?;
        let mut part = Self {
            node: node.clone(),
            body,
            size: (width as i32, height as i32),
            x: Motion::resting(x),
            y: Motion::resting(y),
            width: Motion::resting(first_width),
            height: Motion::resting(first_height),
            grown: Motion::resting(node.scale),
            opacity: Motion::resting(opacity),
        };
        part.paint(graphics, scale)?;
        part.go(&graphics.compositor, node, scale, now, true)?;
        Ok(part)
    }

    fn change(
        &mut self,
        graphics: &mut Graphics,
        node: &Node,
        scale: f32,
        now: f64,
        animate: bool,
    ) -> Result<()> {
        let (_, _, width, height) = pixels(node, scale);
        let size = (width as i32, height as i32);
        if self.node.content != node.content || self.size != size {
            self.size = size;
            self.node = node.clone();
            self.paint(graphics, scale)?;
        }
        self.go(&graphics.compositor, node, scale, now, animate && !node.still)
    }

    /// Starts the springs whose target has changed.
    fn go(
        &mut self,
        compositor: &Compositor,
        node: &Node,
        scale: f32,
        now: f64,
        animate: bool,
    ) -> Result<()> {
        let (x, y, width, height) = pixels(node, scale);
        if (self.x.target, self.y.target) != (x, y) {
            let speed = Vector3 {
                x: self.x.retarget(x, Spring::MOVE, now),
                y: self.y.retarget(y, Spring::MOVE, now),
                z: 0.0,
            };
            let place = Vector3 { x, y, z: 0.0 };
            if animate {
                self.start_offset(compositor, place, speed)?;
            } else {
                self.body.StopAnimation(h!("Offset"))?;
                self.body.SetOffset(place)?;
                (self.x, self.y) = (Motion::resting(x), Motion::resting(y));
            }
        }
        if (self.width.target, self.height.target) != (width, height) {
            let speed = Vector2 {
                x: self.width.retarget(width, Spring::MOVE, now),
                y: self.height.retarget(height, Spring::MOVE, now),
            };
            let size = Vector2 { x: width, y: height };
            if animate {
                let spring = compositor.CreateSpringVector2Animation()?;
                spring.SetDampingRatio(Spring::MOVE.damping)?;
                spring.SetPeriod(period(Spring::MOVE))?;
                spring.SetInitialVelocity(speed)?;
                spring.SetFinalValue(&IReference::from(size))?;
                self.start(h!("Size"), &spring)?;
            } else {
                self.body.StopAnimation(h!("Size"))?;
                self.body.SetSize(size)?;
                (self.width, self.height) = (Motion::resting(width), Motion::resting(height));
            }
        }
        // Things grow from the middle of their lower edge.
        self.body.SetCenterPoint(Vector3 { x: width / 2.0, y: height, z: 0.0 })?;
        if self.grown.target != node.scale {
            let speed = self.grown.retarget(node.scale, Spring::ICON, now);
            let grown = Vector3 { x: node.scale, y: node.scale, z: 1.0 };
            if animate {
                let speed = Vector3 { x: speed, y: speed, z: 0.0 };
                let spring = spring3(compositor, Spring::ICON, grown, speed)?;
                self.start(h!("Scale"), &spring)?;
            } else {
                self.body.StopAnimation(h!("Scale"))?;
                self.body.SetScale(grown)?;
                self.grown = Motion::resting(node.scale);
            }
        }
        if self.opacity.target != node.opacity {
            if animate {
                self.fade(compositor, node.opacity, now)?;
            } else {
                self.body.StopAnimation(h!("Opacity"))?;
                self.body.SetOpacity(node.opacity)?;
                self.opacity = Motion::resting(node.opacity);
            }
        }
        Ok(())
    }

    fn start(&self, property: &HSTRING, animation: &impl Interface) -> Result<()> {
        self.body.StartAnimation(property, &animation.cast::<CompositionAnimation>()?)
    }

    fn start_offset(&self, compositor: &Compositor, place: Vector3, speed: Vector3) -> Result<()> {
        self.start(h!("Offset"), &spring3(compositor, Spring::MOVE, place, speed)?)
    }

    fn push_up(&mut self, compositor: &Compositor, speed: f32, now: f64) -> Result<()> {
        let x = self.x.retarget(self.x.target, Spring::MOVE, now);
        self.y.push(speed, Spring::MOVE, now);
        let place = Vector3 { x: self.x.target, y: self.y.target, z: 0.0 };
        self.start_offset(compositor, place, Vector3 { x, y: speed, z: 0.0 })
    }

    fn fade(&mut self, compositor: &Compositor, to: f32, now: f64) -> Result<()> {
        let spring = compositor.CreateSpringScalarAnimation()?;
        spring.SetDampingRatio(Spring::FADE.damping)?;
        spring.SetPeriod(period(Spring::FADE))?;
        spring.SetInitialVelocity(self.opacity.retarget(to, Spring::FADE, now))?;
        spring.SetFinalValue(&IReference::from(to))?;
        self.start(h!("Opacity"), &spring)
    }

    fn fade_out(&mut self, compositor: &Compositor, now: f64) -> Result<()> {
        self.fade(compositor, 0.0, now)
    }

    fn paint(&mut self, graphics: &mut Graphics, scale: f32) -> Result<()> {
        let (width, height) = self.size;
        // No corner can be rounder than half of the smaller side.
        let limit = width.min(height) as f32 / 2.0 / scale;
        match &self.node.content {
            Content::Glass(glass) => {
                let glass = Glass { radius: glass.radius.min(limit), ..*glass };
                self.paint_glass(graphics, &glass, scale)
            }
            Content::Fill { radius, color } => {
                let radius = radius.min(limit);
                let key = format!("fill {scale} {radius} {color:?}");
                let brush = graphics
                    .rounded(key, radius, scale, |brush, area| brush.fill(area, radius, *color))?;
                self.body.SetBrush(&brush)
            }
            Content::Ring { radius, width: line, color } => {
                let radius = radius.min(limit);
                let key = format!("ring {scale} {radius} {line} {color:?}");
                let brush = graphics.rounded(key, radius, scale, |brush, area| {
                    brush.ring(area, radius, *line, *color)
                })?;
                self.body.SetBrush(&brush)
            }
            content @ (Content::Text { .. } | Content::Glyph { .. }) => {
                let surface = graphics
                    .surface(self.size, scale, |brush, area| brush.content(content, area))?;
                let brush = graphics.brush(&surface)?;
                // While its place still changes size, the text stays in shape.
                let side = match content {
                    Content::Text { align: Align::Left, .. } => 0.0,
                    Content::Text { align: Align::Right, .. } => 1.0,
                    _ => 0.5,
                };
                brush.SetHorizontalAlignmentRatio(side)?;
                self.body.SetBrush(&brush)
            }
            content @ (Content::Image(image) | Content::Cover { image, .. }) => {
                let radius = match content {
                    Content::Cover { radius, .. } => *radius,
                    _ => 0.0,
                };
                match graphics.image(*image, self.size, scale, radius)? {
                    Some(brush) => self.body.SetBrush(&brush),
                    None => Ok(()),
                }
            }
        }
    }

    /// Three layers: the shadow, the blurred background, and the color with the
    /// light along the edge. They follow the size of the body by themselves.
    fn paint_glass(&self, graphics: &mut Graphics, glass: &Glass, scale: f32) -> Result<()> {
        let layers = self.body.Children()?;
        layers.RemoveAll()?;
        let compositor = graphics.compositor.clone();
        let add = |margin: f32| -> Result<SpriteVisual> {
            let layer = compositor.CreateSpriteVisual()?;
            layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            layer.SetSize(Vector2 { x: 2.0 * margin, y: 2.0 * margin })?;
            layer.SetOffset(Vector3 { x: -margin, y: -margin, z: 0.0 })?;
            layers.InsertAtTop(&layer)?;
            Ok(layer)
        };
        add(shadow_margin(scale) as f32)?.SetBrush(&graphics.shadow(glass, self.size, scale)?)?;
        if glass.tint.a < 1.0 {
            let shape = compositor.CreateRoundedRectangleGeometry()?;
            let radius = glass.radius * scale;
            shape.SetCornerRadius(Vector2 { x: radius, y: radius })?;
            let follow = compositor.CreateExpressionAnimationWithExpression(h!("body.Size"))?;
            follow.SetReferenceParameter(h!("body"), &self.body)?;
            shape.StartAnimation(h!("Size"), &follow)?;
            let blurred = add(0.0)?;
            blurred.SetBrush(&graphics.backdrop)?;
            blurred.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
        }
        add(0.0)?.SetBrush(&graphics.glass(glass, self.size.1, scale)?)
    }
}

fn period(spring: Spring) -> TimeSpan {
    TimeSpan::try_from(Duration::from_secs_f32(spring.period)).unwrap_or_default()
}

fn spring3(
    compositor: &Compositor,
    spring: Spring,
    to: Vector3,
    speed: Vector3,
) -> Result<CompositionAnimation> {
    let animation = compositor.CreateSpringVector3Animation()?;
    animation.SetDampingRatio(spring.damping)?;
    animation.SetPeriod(period(spring))?;
    animation.SetInitialVelocity(speed)?;
    animation.SetFinalValue(&IReference::from(to))?;
    animation.cast()
}
