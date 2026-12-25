//! Frame-driven animation helpers shared by every Kōon component.
//!
//! The model is deliberately small and fits iced's Elm architecture:
//!
//! * A [`Tween`] holds an animated `f32`. Calling [`Tween::set`] starts a
//!   transition from the current value to a new target; [`Tween::tick`]
//!   advances it to the frame's timestamp. A tween moves either along a
//!   timed curve ([`Easing`], e.g. the soft `cubic-bezier(0.2, 0, 0, 1)`
//!   of [`Easing::Smooth`]) or as a **damped spring** ([`Spring`]): a real
//!   mass–spring–damper integrated in closed form over the measured frame
//!   delta, so motion is identical at 60 Hz and 144 Hz (and after a dropped
//!   frame), retargeting keeps the current velocity, and nothing assumes a
//!   fixed 16 ms step.
//! * [`frames`] returns `window::frames()` **only while something is
//!   animating** and `Subscription::none()` otherwise. When every tween has
//!   reached its target the subscription is dropped, no more redraws are
//!   requested and the component idles at 0 % CPU/GPU.
//! * [`Transform`] scales and translates any widget at draw time (layout is
//!   untouched), which is what pop-in, hover-lift and shake effects need.
//! * [`opacity`] fades a whole subtree: while it draws, every
//!   [`crate::theme`] style and [`crate::theme::text_color`] multiplies its
//!   colours by [`group_opacity`]. Images and SVG handles drawn with their
//!   own `opacity` must be given it explicitly.
//! * [`reveal`] / [`clip_height`] show the top part of their content
//!   (expanding sub-panels, a card whose height springs to a new size)
//!   without squashing it.
//! * [`press`] gives any control a micro-scale "pressed" response. It runs
//!   its own spring inside the widget and asks for redraws only while it
//!   moves, because the application never sees presses that a button has
//!   already captured.
//! * [`Popover`] is the open/close transition of a popover surface.
//! * [`set_motion`] applies the user's `[appearance].motion`: every tween,
//!   spring and shake runs on a scaled clock (1× smooth, faster for
//!   "fast", near-instant for "reduced"). Animations still finish through
//!   frames, so code that waits for a closing animation keeps working.
//!
//! ```ignore
//! fn subscription(&self) -> Subscription<Message> {
//!     anim::frames(self.fade.is_animating(), Message::Frame)
//! }
//! // update(): Message::Frame(now) => { self.fade.tick(now); Task::none() }
//! ```

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use crate::config::Motion as MotionMode;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::{
    Color, Element, Event, Length, Rectangle, Size, Subscription, Transformation, Vector, mouse,
    touch, window,
};

static MOTION_MODE: AtomicU8 = AtomicU8::new(0);

/// Set the motion mode for this process (see [`crate::theme::apply`]).
pub fn set_motion(mode: MotionMode) {
    let v = match mode {
        MotionMode::Smooth => 0,
        MotionMode::Fast => 1,
        MotionMode::Reduced => 2,
    };
    MOTION_MODE.store(v, Ordering::Relaxed);
}

/// The current motion mode.
pub fn motion() -> MotionMode {
    match MOTION_MODE.load(Ordering::Relaxed) {
        1 => MotionMode::Fast,
        2 => MotionMode::Reduced,
        _ => MotionMode::Smooth,
    }
}

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Switch light mode for this process (see [`crate::perf`]): animations run
/// on the reduced-motion clock whatever `[appearance].motion` says, and
/// [`light`] tells widgets to skip decorative motion.
pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

/// Light mode is on: skip purely decorative motion (magnification waves,
/// bounces), keep functional transitions.
pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// How fast animation time runs relative to the wall clock.
pub fn time_scale() -> f32 {
    if light() {
        return 6.0;
    }
    match motion() {
        MotionMode::Smooth => 1.0,
        MotionMode::Fast => 1.6,
        MotionMode::Reduced => 6.0,
    }
}

/// Values closer than this to their target count as settled (relative to
/// the distance travelled for distances above 1, e.g. pixels).
pub const EPSILON: f32 = 0.001;

/// State colours of small controls (toggle tiles on/off, open popovers).
pub const QUICK: Duration = Duration::from_millis(140);
/// Hover / press / focus feedback.
pub const FAST: Duration = Duration::from_millis(120);
/// Default timed transition (fades, view changes).
pub const NORMAL: Duration = Duration::from_millis(180);
/// Larger timed movements.
pub const SLOW: Duration = Duration::from_millis(220);

/// Longest frame delta a spring integrates in one tick. A surface that was
/// hidden (no frame callbacks) resumes where it left off instead of
/// jumping to the end.
const MAX_DT: f32 = 0.1;

// ---------------------------------------------------------------------------
// Easing curves
// ---------------------------------------------------------------------------

/// Timing curve of a timed [`Tween`]. All curves map `0.0 → 0.0` and
/// `1.0 → 1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    Linear,
    /// `cubic-bezier(0.2, 0, 0, 1)`: fast out, gentle settle. Enter and
    /// expand.
    #[default]
    Smooth,
    /// `1 - (1 - t)³`.
    EaseOutCubic,
    /// `cubic-bezier(0.3, 0, 0.8, 0.15)`: exit and collapse.
    Exit,
    EaseInCubic,
    EaseInOutCubic,
}

impl Easing {
    /// Map linear progress `t` (clamped to `0..=1`) through the curve.
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::Smooth => smooth(t),
            Easing::EaseOutCubic => ease_out_cubic(t),
            Easing::Exit => cubic_bezier(0.3, 0.0, 0.8, 0.15, t),
            Easing::EaseInCubic => t * t * t,
            Easing::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// `1 - (1 - t)³`.
pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// `cubic-bezier(0.2, 0, 0, 1)`.
pub fn smooth(t: f32) -> f32 {
    cubic_bezier(0.2, 0.0, 0.0, 1.0, t)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` evaluated at progress `t`
/// (`x1`/`x2` must lie in `0..=1`, as in CSS).
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    // B(s) = 3(1-s)²s·p1 + 3(1-s)s²·p2 + s³ for one axis.
    let bez = |p1: f32, p2: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
    };
    let dbez = |p1: f32, p2: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * p1 + 6.0 * u * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2)
    };
    // Newton on x(s) = t, falling back to bisection when the slope is flat.
    let mut s = t;
    for _ in 0..8 {
        let err = bez(x1, x2, s) - t;
        if err.abs() < 1e-6 {
            return bez(y1, y2, s);
        }
        let d = dbez(x1, x2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - err / d).clamp(0.0, 1.0);
    }
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    s = t;
    for _ in 0..32 {
        let x = bez(x1, x2, s);
        if (x - t).abs() < 1e-6 {
            break;
        }
        if x < t {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    bez(y1, y2, s)
}

/// Linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Component-wise colour interpolation (alpha included).
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

/// `color` with its alpha multiplied by `opacity`.
pub fn fade(color: Color, opacity: f32) -> Color {
    Color {
        a: color.a * opacity.clamp(0.0, 1.0),
        ..color
    }
}

/// Hermite smoothstep of `x` between `edge0` and `edge1`.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Magnification falloff of a dock-style wave: `1.0` under the pointer,
/// `½` one cell away, `⅙` two cells away and `0` from three cells on.
/// `distance` is measured in cells (cell pitch). Smooth everywhere, so the
/// wave rolls without kinks as the pointer moves.
pub fn wave_falloff(distance: f32) -> f32 {
    // (1 + c·d²)^-p fitted through d = 1 → ½ and d = 2 → ⅙ …
    const C: f32 = 0.62;
    const P: f32 = 1.437;
    let d = distance.abs();
    let core = (1.0 + C * d * d).powf(-P);
    // … then tapered to zero between two and three cells.
    core * (1.0 - smoothstep(2.0, 3.0, d))
}

// ---------------------------------------------------------------------------
// Spring physics
// ---------------------------------------------------------------------------

/// A unit-mass damped spring: `x'' = -stiffness·x - damping·x'`.
///
/// Damping ratio `ζ = damping / (2·√stiffness)`: `1.0` is critically damped
/// (fastest approach without overshoot), below `1.0` overshoots a little
/// and settles ("lightly damped"), above `1.0` creeps in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(stiffness: f32, damping: f32) -> Self {
        Self { stiffness, damping }
    }

    /// Designer-friendly form (as in SwiftUI / Core Animation): `response`
    /// is the undamped period in seconds, `damping_ratio` is `ζ`. A
    /// critically damped spring visually arrives after ≈ 0.75·`response`.
    pub const fn from_response(response: f32, damping_ratio: f32) -> Self {
        let omega = TAU / response;
        Self {
            stiffness: omega * omega,
            damping: 2.0 * damping_ratio * omega,
        }
    }

    /// Natural angular frequency `ω₀ = √k`.
    pub fn omega(&self) -> f32 {
        self.stiffness.max(1e-3).sqrt()
    }

    /// Damping ratio `ζ`.
    pub fn damping_ratio(&self) -> f32 {
        self.damping / (2.0 * self.omega())
    }

    /// Exact state after `dt` seconds for displacement `x0` (from the rest
    /// point) and velocity `v0`. Closed form, so it is stable for any `dt`.
    pub fn step(&self, x0: f32, v0: f32, dt: f32) -> (f32, f32) {
        let w = self.omega();
        let z = self.damping_ratio();
        if (z - 1.0).abs() < 1e-3 {
            // Critically damped.
            let e = (-w * dt).exp();
            let c = v0 + w * x0;
            ((x0 + c * dt) * e, (v0 - w * dt * c) * e)
        } else if z < 1.0 {
            // Under-damped.
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * dt).exp();
            let (sin, cos) = (wd * dt).sin_cos();
            let x = e * (x0 * cos + (v0 + z * w * x0) / wd * sin);
            let v = e * (v0 * cos - (z * w * v0 + w * w * x0) / wd * sin);
            (x, v)
        } else {
            // Over-damped.
            let root = (z * z - 1.0).sqrt();
            let r1 = -w * (z - root);
            let r2 = -w * (z + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        }
    }
}

/// Spring presets. Durations are perceived arrival times.
pub mod spring {
    use super::Spring;

    /// Opening / closing / resizing / sliding in: critically damped,
    /// arrives in ~200 ms.
    pub const SMOOTH: Spring = Spring::from_response(0.27, 1.0);
    /// Things leaving the screen: a little quicker, ~160 ms.
    pub const EXIT: Spring = Spring::from_response(0.21, 1.0);
    /// Pills and indicators gliding to a new place: one tiny overshoot,
    /// settled in ~180 ms.
    pub const GLIDE: Spring = Spring::from_response(0.24, 0.85);
    /// Selection highlight following the keyboard: fast and buttery.
    pub const SNAPPY: Spring = Spring::from_response(0.22, 0.92);
    /// Dock magnification tracking the pointer.
    pub const TRACK: Spring = Spring::from_response(0.20, 0.85);
    /// Dock icons dropping back to rest when the pointer leaves: a hint
    /// of a bounce, settled in ~180 ms.
    pub const SETTLE: Spring = Spring::from_response(0.21, 0.72);
    /// A popover opening: critically damped, arrives in ~170 ms.
    pub const POPOVER: Spring = Spring::from_response(0.22, 1.0);
    /// A popover closing: ~150 ms to invisible.
    pub const POPOVER_EXIT: Spring = Spring::from_response(0.19, 1.0);
    /// Sliders following a drag, the wheel or an external change: quick
    /// enough not to lag the pointer, ~140 ms.
    pub const FOLLOW: Spring = Spring::from_response(0.19, 1.0);
    /// [`super::press`]: a fast dip and a tiny rebound on release.
    pub const PRESS: Spring = Spring::from_response(0.20, 0.72);
}

// ---------------------------------------------------------------------------
// Tween
// ---------------------------------------------------------------------------

/// How a [`Tween`] moves towards its target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// Along an easing curve over a fixed duration.
    Timed(Duration, Easing),
    /// As a damped spring (no fixed duration; keeps momentum on retarget).
    Spring(Spring),
}

/// An animated scalar. Cheap to copy; keep one per animated property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    from: f32,
    target: f32,
    value: f32,
    velocity: f32,
    /// Start of a timed transition.
    start: Instant,
    /// Timestamp of the last spring integration step.
    last: Instant,
    motion: Motion,
    tolerance: f32,
    moving: bool,
}

impl Tween {
    /// A settled tween at `value` that animates over `duration`.
    pub fn new(value: f32, duration: Duration, easing: Easing) -> Self {
        Self::with_motion(value, Motion::Timed(duration, easing))
    }

    /// A settled tween at `value` driven by `spring`.
    pub fn spring(value: f32, spring: Spring) -> Self {
        Self::with_motion(value, Motion::Spring(spring))
    }

    fn with_motion(value: f32, motion: Motion) -> Self {
        let now = Instant::now();
        Self {
            from: value,
            target: value,
            value,
            velocity: 0.0,
            start: now,
            last: now,
            motion,
            tolerance: EPSILON,
            moving: false,
        }
    }

    /// [`Easing::Smooth`] over [`NORMAL`].
    pub fn ease_out(value: f32) -> Self {
        Self::new(value, NORMAL, Easing::Smooth)
    }

    /// Settle threshold (default [`EPSILON`]); a coarser one lets exits
    /// finish as soon as the motion is invisible.
    pub fn with_tolerance(mut self, tolerance: f32) -> Self {
        self.tolerance = tolerance.max(f32::EPSILON);
        self
    }

    /// Current (last ticked) value. Springs may briefly overshoot.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Where the tween is heading.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Current velocity in units per second (springs only).
    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Still moving towards (or oscillating around) the target.
    pub fn is_animating(&self) -> bool {
        self.moving
    }

    /// Retarget from the current value (and, for springs, the current
    /// velocity). A no-op when `target` is already the target, so it is
    /// safe to call from every `update`.
    pub fn set(&mut self, target: f32) {
        self.set_at(target, Instant::now());
    }

    /// [`Tween::set`] with an explicit start time (tests, batching).
    pub fn set_at(&mut self, target: f32, now: Instant) {
        if (self.target - target).abs() <= f32::EPSILON {
            return;
        }
        if !self.moving {
            // Integrate from now, not from when the tween last settled.
            self.last = now;
            self.velocity = 0.0;
        }
        self.from = self.value;
        self.target = target;
        self.start = now;
        self.moving = true;
    }

    /// Change the motion used from now on (builder form).
    pub fn with(mut self, duration: Duration, easing: Easing) -> Self {
        self.motion = Motion::Timed(duration, easing);
        self
    }

    /// Switch to a timed curve (e.g. a faster one for closing).
    pub fn retime(&mut self, duration: Duration, easing: Easing) {
        self.motion = Motion::Timed(duration, easing);
    }

    /// Switch to `spring` without losing the current momentum.
    pub fn respring(&mut self, spring: Spring) {
        self.motion = Motion::Spring(spring);
    }

    /// Restart from `from` towards `target` (e.g. replay a bounce).
    pub fn restart(&mut self, from: f32, target: f32) {
        let now = Instant::now();
        self.value = from;
        self.from = from;
        self.target = target;
        self.velocity = 0.0;
        self.start = now;
        self.last = now;
        self.moving = (from - target).abs() > f32::EPSILON;
    }

    /// Jump to `value` without animating.
    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.target = value;
        self.value = value;
        self.velocity = 0.0;
        self.moving = false;
    }

    /// Linear progress `0..=1` of a running timed transition (`1.0` for
    /// springs and settled tweens).
    pub fn progress_at(&self, now: Instant) -> f32 {
        match self.motion {
            Motion::Timed(duration, _) if self.moving && !duration.is_zero() => {
                (now.saturating_duration_since(self.start).as_secs_f32() * time_scale()
                    / duration.as_secs_f32())
                .clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }

    /// Advance to `now` (the frame timestamp); returns whether the tween is
    /// still animating. Springs integrate the real elapsed time since the
    /// previous tick.
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.moving {
            self.value = self.target;
            self.last = now;
            return false;
        }
        match self.motion {
            Motion::Timed(_, easing) => {
                let t = self.progress_at(now);
                if t >= 1.0 {
                    self.settle();
                    return false;
                }
                self.value = lerp(self.from, self.target, easing.apply(t));
            }
            Motion::Spring(spring) => {
                let dt = now
                    .saturating_duration_since(self.last)
                    .as_secs_f32()
                    .min(MAX_DT)
                    * time_scale();
                self.last = now;
                if dt <= 0.0 {
                    return true;
                }
                let (x, v) = spring.step(self.value - self.target, self.velocity, dt);
                self.value = self.target + x;
                self.velocity = v;
                // Settled when the remaining excursion (position plus what
                // the velocity could still carry) is below the threshold.
                let tol = self.tolerance * (self.target - self.from).abs().max(1.0);
                if x.abs() + v.abs() / spring.omega() <= tol {
                    self.settle();
                    return false;
                }
            }
        }
        true
    }

    fn settle(&mut self) {
        self.value = self.target;
        self.from = self.target;
        self.velocity = 0.0;
        self.moving = false;
    }
}

impl Default for Tween {
    fn default() -> Self {
        Self::ease_out(0.0)
    }
}

/// A short, decaying horizontal shake (wrong password).
#[derive(Debug, Clone, Copy)]
pub struct Shake {
    start: Option<Instant>,
    offset: f32,
}

impl Shake {
    /// Total length of the shake.
    pub const DURATION: Duration = Duration::from_millis(280);
    /// Peak displacement in logical pixels.
    pub const AMPLITUDE: f32 = 8.0;

    pub const fn new() -> Self {
        Self {
            start: None,
            offset: 0.0,
        }
    }

    pub fn trigger(&mut self) {
        self.start = Some(Instant::now());
    }

    pub fn is_animating(&self) -> bool {
        self.start.is_some()
    }

    /// Current horizontal offset.
    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let Some(start) = self.start else {
            return false;
        };
        let t = now.saturating_duration_since(start).as_secs_f32() * time_scale()
            / Self::DURATION.as_secs_f32();
        if t >= 1.0 {
            self.start = None;
            self.offset = 0.0;
            return false;
        }
        self.offset = shake_offset(t);
        true
    }
}

impl Default for Shake {
    fn default() -> Self {
        Self::new()
    }
}

/// Two and a half decaying oscillations over `t ∈ 0..=1`.
pub fn shake_offset(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    Shake::AMPLITUDE * (t * PI * 5.0).sin() * (1.0 - t).powi(2)
}

// ---------------------------------------------------------------------------
// Subscription
// ---------------------------------------------------------------------------

/// Frame ticks while `active`, nothing otherwise (0 % idle cost).
///
/// `f` must be non-capturing (e.g. a message constructor such as
/// `Message::Frame`), like every `Subscription::map` closure.
pub fn frames<M, F>(active: bool, f: F) -> Subscription<M>
where
    M: 'static,
    F: Fn(Instant) -> M + Clone + Send + Sync + 'static,
{
    if active {
        iced::window::frames().map(f)
    } else {
        Subscription::none()
    }
}

// ---------------------------------------------------------------------------
// Transform widget
// ---------------------------------------------------------------------------

/// Draws its content scaled around an origin (the centre by default) and
/// translated, without changing layout. Input is mapped through the inverse
/// transform, so buttons stay clickable while (and after) animating.
pub struct Transform<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    scale: f32,
    offset: Vector,
    /// Scale origin as fractions of the bounds (`0.5, 0.5` = centre).
    origin: Vector,
}

/// Wrap `content` in a [`Transform`].
pub fn transform<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Transform<'a, Message, Theme, Renderer> {
    Transform {
        content: content.into(),
        scale: 1.0,
        offset: Vector::ZERO,
        origin: Vector::new(0.5, 0.5),
    }
}

impl<'a, Message, Theme, Renderer> Transform<'a, Message, Theme, Renderer> {
    /// Uniform scale around the centre (`1.0` = unchanged).
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.01);
        self
    }

    /// Translation in logical pixels.
    pub fn translate(mut self, x: f32, y: f32) -> Self {
        self.offset = Vector::new(x, y);
        self
    }

    /// Scale around a point given as fractions of the bounds: `(0.0, 0.0)`
    /// is the top-left corner, `(1.0, 0.0)` the top-right one (a popover
    /// growing out of the panel's right end).
    pub fn origin(mut self, x: f32, y: f32) -> Self {
        self.origin = Vector::new(x, y);
        self
    }

    fn is_identity(&self) -> bool {
        (self.scale - 1.0).abs() < f32::EPSILON && self.offset == Vector::ZERO
    }

    fn transformation(&self, bounds: Rectangle) -> Transformation {
        scale_about(bounds, self.origin, self.scale, self.offset)
    }
}

/// Scale by `scale` around the point at fractions `origin` of `bounds`,
/// then translate by `offset`.
fn scale_about(bounds: Rectangle, origin: Vector, scale: f32, offset: Vector) -> Transformation {
    let ox = bounds.x + bounds.width * origin.x;
    let oy = bounds.y + bounds.height * origin.y;
    Transformation::translate(ox + offset.x, oy + offset.y)
        * Transformation::scale(scale)
        * Transformation::translate(-ox, -oy)
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Transform<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let (cursor, viewport) = if self.is_identity() {
            (cursor, *viewport)
        } else {
            let inverse = self.transformation(layout.bounds()).inverse();
            (cursor * inverse, *viewport * inverse)
        };
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, &viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if self.is_identity() {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
            return;
        }
        let transformation = self.transformation(layout.bounds());
        let inverse = transformation.inverse();
        renderer.with_transformation(transformation, |renderer| {
            self.content.as_widget().draw(
                tree,
                renderer,
                theme,
                style,
                layout,
                cursor * inverse,
                &(*viewport * inverse),
            );
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let cursor = if self.is_identity() {
            cursor
        } else {
            cursor * self.transformation(layout.bounds()).inverse()
        };
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<Transform<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(t: Transform<'a, Message, Theme, Renderer>) -> Self {
        Element::new(t)
    }
}

// ---------------------------------------------------------------------------
// Group opacity
// ---------------------------------------------------------------------------

thread_local! {
    /// Opacity of the [`Opacity`] groups currently being drawn (multiplied
    /// when nested). Only ever set for the duration of a `draw` call.
    static GROUP_OPACITY: Cell<f32> = const { Cell::new(1.0) };
}

/// Opacity of the [`opacity`] group being drawn (`1.0` outside any group).
/// Style functions call it at draw time; see [`group_fade`].
pub fn group_opacity() -> f32 {
    GROUP_OPACITY.with(Cell::get)
}

/// `color` faded by the current [`group_opacity`].
pub fn group_fade(color: Color) -> Color {
    let o = group_opacity();
    if o >= 1.0 { color } else { fade(color, o) }
}

/// Run `f` with the group opacity multiplied by `opacity`, restoring it
/// afterwards (also if `f` unwinds).
fn with_group_opacity<R>(opacity: f32, f: impl FnOnce() -> R) -> R {
    struct Restore(f32);
    impl Drop for Restore {
        fn drop(&mut self) {
            GROUP_OPACITY.with(|c| c.set(self.0));
        }
    }
    let outer = group_opacity();
    let _restore = Restore(outer);
    GROUP_OPACITY.with(|c| c.set(outer * opacity.clamp(0.0, 1.0)));
    f()
}

/// Below this a faded group is not drawn at all.
const INVISIBLE: f32 = 0.002;

/// Draws its content with every theme colour multiplied by an opacity, like
/// CSS `opacity` on a subtree. Layout and input are untouched unless the
/// group is made non-interactive.
pub struct Opacity<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    opacity: f32,
    interactive: bool,
}

/// Fade `content` as a group by `opacity` (`0.0..=1.0`).
pub fn opacity<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    opacity: f32,
) -> Opacity<'a, Message, Theme, Renderer> {
    Opacity {
        content: content.into(),
        opacity: opacity.clamp(0.0, 1.0),
        interactive: true,
    }
}

impl<Message, Theme, Renderer> Opacity<'_, Message, Theme, Renderer> {
    /// `false` ignores all input (a popover that is already closing).
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Opacity<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Redraw requests still reach the content so its own animations
        // keep running; pointer and keyboard input don't.
        if self.interactive || matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            self.content.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if self.opacity * group_opacity() <= INVISIBLE {
            return;
        }
        let style = renderer::Style {
            text_color: fade(style.text_color, self.opacity),
        };
        with_group_opacity(self.opacity, || {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, &style, layout, cursor, viewport);
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if !self.interactive {
            return mouse::Interaction::None;
        }
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        if !self.interactive {
            return None;
        }
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<Opacity<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(o: Opacity<'a, Message, Theme, Renderer>) -> Self {
        Element::new(o)
    }
}

// ---------------------------------------------------------------------------
// Reveal
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum Visible {
    /// Fraction of the natural height; the group fades with it.
    Fraction(f32),
    /// Fixed visible height in logical pixels.
    Height(f32),
}

/// Lays its content out at its natural height (never squashed) and shows
/// only the top part of it, clipped. Input outside the visible part is
/// ignored, so hidden rows can't be clicked through.
pub struct Reveal<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    visible: Visible,
}

/// Show `fraction` (`0..=1`, e.g. a spring) of `content`'s height, faded
/// by the same amount: an expanding sub-panel. At `0.0` it takes no space.
pub fn reveal<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    fraction: f32,
) -> Reveal<'a, Message, Theme, Renderer> {
    Reveal {
        content: content.into(),
        visible: Visible::Fraction(fraction.clamp(0.0, 1.0)),
    }
}

/// Show the top `height` logical pixels of `content` (a card whose height
/// animates while its content already has its final layout).
pub fn clip_height<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    height: f32,
) -> Reveal<'a, Message, Theme, Renderer> {
    Reveal {
        content: content.into(),
        visible: Visible::Height(height.max(0.0)),
    }
}

impl<Message, Theme, Renderer> Reveal<'_, Message, Theme, Renderer> {
    fn group_opacity(&self) -> f32 {
        match self.visible {
            Visible::Fraction(f) => f,
            Visible::Height(_) => 1.0,
        }
    }

    /// `cursor`, or unavailable when it is over the hidden part of the
    /// content (outside the hidden part, e.g. while dragging a slider past
    /// the card, it passes through).
    fn mask(cursor: mouse::Cursor, visible: Rectangle, content: Rectangle) -> mouse::Cursor {
        match cursor.position() {
            Some(p) if content.contains(p) && !visible.contains(p) => mouse::Cursor::Unavailable,
            _ => cursor,
        }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Reveal<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.content.as_widget().size().width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = self.content.as_widget().size().width;
        let unbounded = layout::Limits::new(
            Size::new(limits.min().width, 0.0),
            Size::new(limits.max().width, f32::INFINITY),
        );
        let child = self
            .content
            .as_widget_mut()
            .layout(tree, renderer, &unbounded);
        let natural = child.size();
        let visible = match self.visible {
            Visible::Fraction(f) => natural.height * f,
            Visible::Height(h) => h,
        };
        let size = limits.resolve(width, Length::Shrink, Size::new(natural.width, visible));
        layout::Node::with_children(size, vec![child])
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(child) = layout.children().next() else {
            return;
        };
        let cursor = Self::mask(cursor, layout.bounds(), child.bounds());
        self.content.as_widget_mut().update(
            tree, event, child, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let o = self.group_opacity();
        if bounds.height < 0.5 || o * group_opacity() <= INVISIBLE {
            return;
        }
        let (Some(child), Some(clip)) = (layout.children().next(), bounds.intersection(viewport))
        else {
            return;
        };
        let cursor = Self::mask(cursor, bounds, child.bounds());
        let style = renderer::Style {
            text_color: fade(style.text_color, o),
        };
        renderer.with_layer(clip, |renderer| {
            with_group_opacity(o, || {
                self.content
                    .as_widget()
                    .draw(tree, renderer, theme, &style, child, cursor, &clip);
            });
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let Some(child) = layout.children().next() else {
            return mouse::Interaction::None;
        };
        let cursor = Self::mask(cursor, layout.bounds(), child.bounds());
        self.content
            .as_widget()
            .mouse_interaction(tree, child, cursor, viewport, renderer)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(child) = layout.children().next() {
            self.content
                .as_widget_mut()
                .operate(tree, child, renderer, operation);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let child = layout.children().next()?;
        self.content
            .as_widget_mut()
            .overlay(tree, child, renderer, viewport, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<Reveal<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(r: Reveal<'a, Message, Theme, Renderer>) -> Self {
        Element::new(r)
    }
}

// ---------------------------------------------------------------------------
// Press feedback
// ---------------------------------------------------------------------------

/// Default scale of a pressed control.
pub const PRESS_SCALE: f32 = 0.97;

/// Per-widget state of [`Press`]: whether the pointer went down on it and
/// the spring that dips the scale.
struct PressState {
    pressed: bool,
    dip: Tween,
}

impl Default for PressState {
    fn default() -> Self {
        Self {
            pressed: false,
            dip: Tween::spring(0.0, spring::PRESS),
        }
    }
}

/// Shrinks its content slightly while the left button (or a finger) is
/// down on it and springs back on release. The content still receives every
/// event (a button inside keeps working); the dip is drawn around the
/// centre and needs no application state or frame subscription: the widget
/// requests redraws itself, only while the spring moves.
pub struct Press<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    scale: f32,
}

/// Give `content` a pressed micro-scale ([`PRESS_SCALE`] by default).
pub fn press<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Press<'a, Message, Theme, Renderer> {
    Press {
        content: content.into(),
        scale: PRESS_SCALE,
    }
}

impl<Message, Theme, Renderer> Press<'_, Message, Theme, Renderer> {
    /// Scale while fully pressed.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.clamp(0.5, 1.0);
        self
    }

    fn transformation(&self, state: &PressState, bounds: Rectangle) -> Option<Transformation> {
        let s = lerp(1.0, self.scale, state.dip.value());
        ((s - 1.0).abs() > 1e-4)
            .then(|| scale_about(bounds, Vector::new(0.5, 0.5), s, Vector::ZERO))
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Press<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<PressState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(PressState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<PressState>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if cursor.is_over(bounds) =>
            {
                state.pressed = true;
                state.dip.set(1.0);
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
                if state.pressed =>
            {
                state.pressed = false;
                state.dip.set(0.0);
                shell.request_redraw();
            }
            // Keep asking for frames until the spring has settled.
            Event::Window(window::Event::RedrawRequested(now))
                if state.dip.is_animating() && state.dip.tick(*now) =>
            {
                shell.request_redraw();
            }
            _ => {}
        }

        // Input is mapped through the dip like `Transform` does.
        let state = tree.state.downcast_ref::<PressState>();
        let cursor = match self.transformation(state, bounds) {
            Some(t) => cursor * t.inverse(),
            None => cursor,
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<PressState>();
        let content = &tree.children[0];
        match self.transformation(state, layout.bounds()) {
            None => self
                .content
                .as_widget()
                .draw(content, renderer, theme, style, layout, cursor, viewport),
            Some(t) => {
                let inverse = t.inverse();
                renderer.with_transformation(t, |renderer| {
                    self.content.as_widget().draw(
                        content,
                        renderer,
                        theme,
                        style,
                        layout,
                        cursor * inverse,
                        &(*viewport * inverse),
                    );
                });
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<PressState>();
        let cursor = match self.transformation(state, layout.bounds()) {
            Some(t) => cursor * t.inverse(),
            None => cursor,
        };
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Press<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(p: Press<'a, Message, Theme, Renderer>) -> Self {
        Element::new(p)
    }
}

// ---------------------------------------------------------------------------
// Popover transition
// ---------------------------------------------------------------------------

/// Open/close transition of a popover surface that drops down from the
/// panel (Quick Settings, tray menus, the notification drawer).
///
/// Opening springs `0 → 1` ([`spring::POPOVER`], ~170 ms): the card scales
/// `0.96 → 1.0` out of its top-right corner, slides down `-8 → 0 px` and
/// fades in. Closing plays the reverse ([`spring::POPOVER_EXIT`], ~150 ms:
/// `1.0 → 0.97`, `0 → -4 px`, fading out); keep the surface until
/// [`Popover::is_closed`], then remove it. Re-opening while it closes
/// continues from where it is.
#[derive(Debug, Clone, Copy)]
pub struct Popover {
    t: Tween,
    closing: bool,
}

impl Popover {
    pub const OPEN_SCALE: f32 = 0.96;
    pub const OPEN_SHIFT: f32 = -8.0;
    pub const CLOSE_SCALE: f32 = 0.97;
    pub const CLOSE_SHIFT: f32 = -4.0;
    /// The closing card counts as gone below this opacity.
    const GONE: f32 = 0.03;

    /// Closed and invisible.
    pub fn new() -> Self {
        Self {
            t: Tween::spring(0.0, spring::POPOVER),
            closing: false,
        }
    }

    /// Start (or resume) opening.
    pub fn open(&mut self) {
        self.open_at(Instant::now());
    }

    /// [`Popover::open`] with an explicit start time (tests).
    pub fn open_at(&mut self, now: Instant) {
        self.closing = false;
        self.t.respring(spring::POPOVER);
        self.t.set_at(1.0, now);
    }

    /// Start closing; a no-op while already closing.
    pub fn close(&mut self) {
        self.close_at(Instant::now());
    }

    /// [`Popover::close`] with an explicit start time (tests).
    pub fn close_at(&mut self, now: Instant) {
        if !self.closing {
            self.closing = true;
            self.t.respring(spring::POPOVER_EXIT);
            self.t.set_at(0.0, now);
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.t.tick(now)
    }

    pub fn is_animating(&self) -> bool {
        self.t.is_animating()
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// The close animation has finished: remove the surface now.
    pub fn is_closed(&self) -> bool {
        self.closing && (!self.t.is_animating() || self.t.value() <= Self::GONE)
    }

    /// `0` = hidden, `1` = fully open.
    pub fn progress(&self) -> f32 {
        self.t.value().clamp(0.0, 1.0)
    }

    pub fn opacity(&self) -> f32 {
        self.progress()
    }

    pub fn scale(&self) -> f32 {
        let from = if self.closing {
            Self::CLOSE_SCALE
        } else {
            Self::OPEN_SCALE
        };
        lerp(from, 1.0, self.progress())
    }

    /// Vertical offset in logical pixels (negative = up, under the panel).
    pub fn offset_y(&self) -> f32 {
        let from = if self.closing {
            Self::CLOSE_SHIFT
        } else {
            Self::OPEN_SHIFT
        };
        lerp(from, 0.0, self.progress())
    }

    /// Wrap the popover's card: scaled from the top-right corner, shifted,
    /// faded as a group and inert while closing.
    pub fn view<'a, Message: 'a>(
        &self,
        card: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        transform(opacity(card, self.opacity()).interactive(!self.closing))
            .origin(1.0, 0.0)
            .scale(self.scale())
            .translate(0.0, self.offset_y())
            .into()
    }
}

impl Default for Popover {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Entrance transition
// ---------------------------------------------------------------------------

/// Length of an [`Entrance`].
pub const ENTER: Duration = Duration::from_millis(180);

/// Opening transition for surfaces that must never be drawn half
/// transparent (the full-screen launcher, Quick Settings): the card slides
/// a few pixels and scales `0.97 → 1.0` over [`ENTER`] with the enter
/// curve, at full opacity from its first frame. A fading full-screen
/// overlay reads as ghosting, so there is no fade, and no closing
/// animation either: the surface goes in the update that closes it, which
/// releases keyboard and pointer focus at once.
#[derive(Debug, Clone)]
pub struct Entrance {
    t: Tween,
    /// Started, waiting for the surface's first frame tick.
    pending: bool,
    /// [`Entrance::view`] has built the card since [`Entrance::start`]. In
    /// a multi-surface daemon frame ticks come from every surface, so the
    /// clock waits until this one is being drawn.
    drawn: std::cell::Cell<bool>,
}

impl Entrance {
    pub const SCALE: f32 = 0.97;

    /// Settled (fully in place).
    pub fn new() -> Self {
        let mut t = Tween::new(1.0, ENTER, Easing::Smooth);
        t.snap(1.0);
        Self {
            t,
            pending: false,
            drawn: std::cell::Cell::new(true),
        }
    }

    /// Play it from the start for a newly opened surface. The clock starts
    /// at the first frame tick, not now: a new layer surface takes a while
    /// (configure, GPU surface) before it draws, and a clock started here
    /// would already have run out, turning the slide into a jump.
    pub fn start(&mut self) {
        self.t.snap(0.0);
        self.pending = true;
        self.drawn.set(false);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if self.pending {
            if !self.drawn.get() {
                return true;
            }
            self.pending = false;
            self.t.set_at(1.0, now);
            return true;
        }
        self.t.tick(now)
    }

    pub fn is_animating(&self) -> bool {
        self.pending || self.t.is_animating()
    }

    /// `0` = just opened, `1` = in place.
    pub fn progress(&self) -> f32 {
        self.t.value().clamp(0.0, 1.0)
    }

    /// Wrap the card: scaled around `origin` (fractions of its size) and
    /// shifted by `shift_y` px at the start, both easing to nothing.
    pub fn view<'a, Message: 'a>(
        &self,
        card: impl Into<Element<'a, Message>>,
        origin: (f32, f32),
        shift_y: f32,
    ) -> Element<'a, Message> {
        self.drawn.set(true);
        let p = self.progress();
        transform(card)
            .origin(origin.0, origin.1)
            .scale(lerp(Self::SCALE, 1.0, p))
            .translate(0.0, lerp(shift_y, 0.0, p))
            .into()
    }
}

impl Default for Entrance {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tick `t` at a fixed rate until it settles; returns the elapsed time.
    fn run(t: &mut Tween, start: Instant, hz: f32, mut probe: impl FnMut(f32)) -> f32 {
        let step = Duration::from_secs_f32(1.0 / hz);
        let mut now = start;
        for _ in 0..(hz as usize * 5) {
            now += step;
            let moving = t.tick(now);
            probe(t.value());
            if !moving {
                break;
            }
        }
        now.duration_since(start).as_secs_f32()
    }

    #[test]
    fn entrance_is_quick_and_opaque() {
        let mut e = Entrance::new();
        assert!(!e.is_animating());
        e.start();
        assert!(e.is_animating());
        // Ticks from other surfaces before this card is drawn don't count.
        assert!(e.tick(Instant::now()));
        assert!(e.progress() < 0.01);
        let _ = e.view::<()>(iced::widget::Space::new(), (0.5, 0.5), 10.0);
        // However late the first frame comes, the slide starts there.
        let first = Instant::now() + Duration::from_millis(400);
        assert!(e.tick(first));
        assert!(e.progress() < 0.01, "already at {}", e.progress());
        let mut now = first;
        let step = Duration::from_millis(8);
        while e.tick(now + step) {
            now += step;
            assert!(now.duration_since(first) < Duration::from_millis(250));
        }
        // 180 ms (± a frame; other tests may switch the process
        // to the faster reduced-motion clock, which only shortens it).
        assert!(now.duration_since(first) <= Duration::from_millis(190));
        assert!((e.progress() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn easings_hit_endpoints() {
        for e in [
            Easing::Linear,
            Easing::Smooth,
            Easing::EaseOutCubic,
            Easing::Exit,
            Easing::EaseInCubic,
            Easing::EaseInOutCubic,
        ] {
            assert!(e.apply(0.0).abs() < 1e-3, "{e:?} at 0");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-6, "{e:?} at 1");
        }
        assert!(ease_out_cubic(0.5) > 0.5, "ease-out front-loads motion");
    }

    #[test]
    fn bezier_matches_reference() {
        // Linear control points give the identity.
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            assert!((cubic_bezier(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, t) - t).abs() < 1e-4);
        }
        // The soft curve is monotonic and front-loaded.
        let mut prev = 0.0;
        for i in 1..=100 {
            let y = smooth(i as f32 / 100.0);
            assert!(y + 1e-5 >= prev, "monotonic at {i}");
            prev = y;
        }
        assert!(smooth(0.25) > 0.55, "{}", smooth(0.25));
    }

    #[test]
    fn critically_damped_spring_lands_in_time_without_overshoot() {
        let start = Instant::now();
        let mut t = Tween::spring(0.0, spring::SMOOTH);
        t.set_at(1.0, start);
        let mut peak = 0.0_f32;
        let mut arrived = None;
        let mut elapsed = 0.0;
        let step = 1.0 / 120.0;
        let elapsed_total = run(&mut t, start, 120.0, |v| {
            elapsed += step;
            peak = peak.max(v);
            if arrived.is_none() && v >= 0.95 {
                arrived = Some(elapsed);
            }
        });
        let arrived = arrived.unwrap();
        assert!((0.16..=0.24).contains(&arrived), "95 % after {arrived}s");
        assert!(peak <= 1.0 + 1e-4, "peak {peak}");
        assert!(elapsed_total < 0.6, "settled after {elapsed_total}s");
        assert!(!t.is_animating());
        assert_eq!(t.value(), 1.0);
    }

    #[test]
    fn spring_is_frame_rate_independent() {
        let start = Instant::now();
        let sample = |hz: f32| {
            let mut t = Tween::spring(0.0, spring::GLIDE);
            t.set_at(100.0, start);
            let frames = (hz * 0.15) as u32;
            let mut now = start;
            for _ in 0..frames {
                now += Duration::from_secs_f32(1.0 / hz);
                t.tick(now);
            }
            // Same wall-clock instant for every rate.
            t.tick(start + Duration::from_millis(150));
            t.value()
        };
        let (a, b, c) = (sample(60.0), sample(144.0), sample(30.0));
        assert!((a - b).abs() < 0.01, "60 Hz {a} vs 144 Hz {b}");
        assert!((a - c).abs() < 0.01, "60 Hz {a} vs 30 Hz {c}");
    }

    #[test]
    fn lightly_damped_spring_overshoots_a_little() {
        let start = Instant::now();
        let mut t = Tween::spring(0.0, spring::SETTLE);
        t.set_at(1.0, start);
        let mut peak = 0.0_f32;
        run(&mut t, start, 60.0, |v| peak = peak.max(v));
        assert!(peak > 1.0 && peak < 1.1, "peak {peak}");
    }

    #[test]
    fn spring_retarget_keeps_momentum() {
        let start = Instant::now();
        let mut t = Tween::spring(0.0, spring::SMOOTH);
        t.set_at(1.0, start);
        t.tick(start + Duration::from_millis(50));
        let v = t.velocity();
        assert!(v > 0.0);
        t.set_at(0.0, start + Duration::from_millis(50));
        assert_eq!(t.velocity(), v);
        t.tick(start + Duration::from_millis(60));
        assert!(t.value() > 0.0, "still carried forward briefly");
    }

    #[test]
    fn idle_spring_does_not_jump_on_first_frame() {
        let start = Instant::now();
        let mut t = Tween::spring(0.0, spring::SMOOTH);
        // Set long after construction: integration starts at `set`.
        let later = start + Duration::from_secs(5);
        t.set_at(1.0, later);
        t.tick(later + Duration::from_millis(16));
        assert!(t.value() < 0.2, "{}", t.value());
    }

    #[test]
    fn tween_settles_and_stops() {
        let start = Instant::now();
        let mut t = Tween::new(0.0, Duration::from_millis(100), Easing::EaseOutCubic);
        assert!(!t.is_animating());
        t.set_at(1.0, start);
        assert!(t.is_animating());
        assert!(t.tick(start + Duration::from_millis(50)));
        assert!(t.value() > 0.5 && t.value() < 1.0);
        assert!(!t.tick(start + Duration::from_millis(100)));
        assert_eq!(t.value(), 1.0);
        assert!(!t.is_animating());
    }

    #[test]
    fn retarget_starts_from_current_value() {
        let start = Instant::now();
        let mut t = Tween::new(0.0, Duration::from_millis(100), Easing::Linear);
        t.set_at(1.0, start);
        t.tick(start + Duration::from_millis(50));
        t.set_at(0.0, start + Duration::from_millis(50));
        t.tick(start + Duration::from_millis(50));
        assert!((t.value() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn wave_falloff_profile() {
        assert!((wave_falloff(0.0) - 1.0).abs() < 1e-6);
        assert!((wave_falloff(1.0) - 0.5).abs() < 0.01);
        assert!((wave_falloff(-2.0) - 1.0 / 6.0).abs() < 0.01);
        assert_eq!(wave_falloff(3.0), 0.0);
        assert_eq!(wave_falloff(7.5), 0.0);
        let mut prev = 1.0;
        for i in 1..=60 {
            let v = wave_falloff(i as f32 / 20.0);
            assert!(v <= prev, "decreasing at {i}");
            prev = v;
        }
    }

    /// Time until `p` gets within 5 % of where it is heading.
    fn arrival(p: &mut Popover, start: Instant, target: f32) -> f32 {
        let step = Duration::from_secs_f32(1.0 / 120.0);
        let mut now = start;
        for _ in 0..240 {
            now += step;
            p.tick(now);
            if (p.progress() - target).abs() <= 0.05 {
                return now.duration_since(start).as_secs_f32();
            }
        }
        panic!("popover never arrived");
    }

    #[test]
    fn popover_opens_and_closes_in_spec() {
        let start = Instant::now();
        let mut p = Popover::new();
        assert_eq!(p.opacity(), 0.0);
        assert_eq!(p.scale(), Popover::OPEN_SCALE);
        assert_eq!(p.offset_y(), Popover::OPEN_SHIFT);

        p.open_at(start);
        let opened = arrival(&mut p, start, 1.0);
        assert!((0.15..=0.19).contains(&opened), "open took {opened}s");
        // Let it settle.
        let mut now = start;
        for _ in 0..120 {
            now += Duration::from_millis(16);
            p.tick(now);
        }
        assert!(!p.is_animating());
        assert_eq!((p.scale(), p.offset_y(), p.opacity()), (1.0, 0.0, 1.0));

        p.close_at(now);
        assert!(p.is_closing() && !p.is_closed());
        let closed = arrival(&mut p, now, 0.0);
        assert!((0.12..=0.17).contains(&closed), "close took {closed}s");
        // Closing heads for its own end pose.
        assert!(p.scale() < 1.0 && p.scale() >= Popover::CLOSE_SCALE);
        for _ in 0..30 {
            now += Duration::from_millis(16);
            p.tick(now);
        }
        assert!(p.is_closed());
    }

    #[test]
    fn popover_reopens_from_where_it_is() {
        let start = Instant::now();
        let mut p = Popover::new();
        p.open_at(start);
        p.tick(start + Duration::from_millis(400));
        p.close_at(start + Duration::from_millis(400));
        p.tick(start + Duration::from_millis(440));
        let midway = p.progress();
        assert!(midway > 0.2 && midway < 1.0, "{midway}");
        p.open_at(start + Duration::from_millis(440));
        assert!(!p.is_closing() && !p.is_closed());
        p.tick(start + Duration::from_millis(450));
        assert!(p.progress() > 0.1, "no jump back to zero");
    }

    #[test]
    fn group_opacity_nests_and_restores() {
        assert_eq!(group_opacity(), 1.0);
        let c = Color::from_rgba(1.0, 1.0, 1.0, 0.8);
        assert_eq!(group_fade(c), c);
        with_group_opacity(0.5, || {
            assert!((group_opacity() - 0.5).abs() < 1e-6);
            with_group_opacity(0.5, || {
                assert!((group_opacity() - 0.25).abs() < 1e-6);
                assert!((group_fade(c).a - 0.2).abs() < 1e-6);
            });
            assert!((group_opacity() - 0.5).abs() < 1e-6);
        });
        assert_eq!(group_opacity(), 1.0);
    }

    #[test]
    fn shake_decays_to_zero() {
        assert_eq!(shake_offset(0.0), 0.0);
        assert!(shake_offset(1.0).abs() < 1e-4);
        let mut s = Shake::new();
        s.trigger();
        assert!(s.is_animating());
        assert!(!s.tick(Instant::now() + Shake::DURATION));
        assert_eq!(s.offset(), 0.0);
    }
}
