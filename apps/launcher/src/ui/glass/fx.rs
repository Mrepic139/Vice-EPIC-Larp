//! Glass's effects: the light and motion that make a control read as a lit,
//! physical thing under the cursor. egui has no shaders here, so every
//! effect is a mesh with a colour on each vertex, built to keep exactly to
//! the control's rounded shape:
//!
//! - at rest: a light from above across the fill, a thin bright lip along
//!   the top edge, and a halo in the control's accent while it is on or
//!   picked;
//! - under the pointer (or the keyboard's focus): the control rises 1.5 px,
//!   a soft spotlight follows the cursor inside it, and a sheen sweeps
//!   across it once as the pointer comes in;
//! - pressed: a ripple goes out from the exact point pressed, and the
//!   control springs back a little past rest when let go;
//! - a choice made: a flash that blooms and settles to a steady glow, a
//!   burst of sparks in the accent flying clear of the control, a switch's
//!   knob that stretches as it travels and squashes against the end as its
//!   track fills like a wave, a segmented thumb that glides like liquid, a
//!   value that rolls over and a check that draws itself in.
//!
//! Each moving effect runs once and asks for frames only while it runs, so
//! a launcher at rest draws nothing. With Reduce motion nothing here moves:
//! no ripple, sparks, flash, sheen, squash, lift or spring, and changes land
//! at once; the light at rest and the halo stay.
//!
//! Colours come from the callers, which pass the tokens their control
//! already uses (Tide for a pick, Signal for on, a primary button's own
//! fill), so a change of accent flows through.
//!
//! The pieces, for a control drawn anywhere in Glass:
//!
//! - state: [`track`] gives a control's [`Live`] effects each frame (the
//!   light's place, the spotlight's strength, the sheen, ripple and spring
//!   back while they run) from its `Response`; [`follow`] gives a light
//!   that only follows the pointer (rows). `touch::touch` calls [`track`]
//!   for every control and hands the result on as `Touch::fx`;
//! - light over a rounded rect, from a [`Live`]: [`over`] (all of it, with
//!   the light from above and the lip), [`spot`] (all but those), or one
//!   at a time: [`spotlight`], [`sheen`], [`ripple`] (and `add_*` to add
//!   them to a mesh of one's own);
//! - glow: [`halo`] (steady), [`bloom`] and [`flare`] (a choice's flash,
//!   [`flash`] says how much is left);
//! - sparks: [`burst`] at a choice, then [`sparks`] each frame paints them
//!   until they die (a [`Burst`] is the plain state of one);
//! - motion: [`glide`] (a span moving like liquid), [`travel`] (a knob),
//!   [`squash`], [`stretch`], [`impact`], [`lift`], [`rebound`], [`roll`]
//!   and [`rolled`] (a value rolling over), [`tick`] and [`drawn_in`].

use eframe::egui::{
    self, Color32, Context, Id, Mesh, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2,
    epaint::RectShape, pos2, vec2,
};

use super::super::anim;
use super::depth::{self, Tilt};
use super::tokens::{self, corner, fade, mix};

// --------------------------------------------------------------- timing ---

/// How far a control rises under the pointer (points).
pub const LIFT: f32 = 1.5;
/// A sheen crossing a control once as the pointer comes in.
pub const SHEEN: f32 = 0.55;
/// A ripple going out from a press.
pub const RIPPLE: f32 = 0.62;
/// A control springing back past rest after a press.
pub const REBOUND: f32 = 0.42;
/// The longest a spark lives.
pub const SPARK_LIFE: f32 = 0.6;
/// The flash of light a choice gives off, settling to the glow.
pub const FLASH: f32 = 0.45;
/// A segmented thumb (or the sidebar's pill) gliding to the pick.
pub const GLIDE: f32 = 0.36;
/// A switch's knob travelling.
pub const TRAVEL: f32 = 0.48;
/// The most sparks a burst has.
pub const MAX_SPARKS: usize = 16;
/// How far past its control a spark may fly (points).
pub const SPARK_REACH: f32 = 56.0;

// ---------------------------------------------------------------- curves ---

fn unit(t: f32) -> f32 {
    if t.is_nan() { 1.0 } else { t.clamp(0.0, 1.0) }
}

/// A step from 0 to 1 over `t` (0 to 1) on a spring of damping `zeta`
/// (under 1: it overshoots) and `rate` (radians per unit of `t`), taken up
/// along the way so it lands exactly on 1.
pub fn spring(t: f32, zeta: f32, rate: f32) -> f32 {
    fn raw(t: f32, z: f32, w: f32) -> f32 {
        if z >= 1.0 {
            // Critically damped.
            return 1.0 - (-w * t).exp() * (1.0 + w * t);
        }
        let s = (1.0 - z * z).sqrt();
        let wd = w * s;
        1.0 - (-z * w * t).exp() * ((wd * t).cos() + z / s * (wd * t).sin())
    }
    let t = unit(t);
    if t >= 1.0 {
        return 1.0;
    }
    raw(t, zeta, rate) + (1.0 - raw(1.0, zeta, rate)) * t
}

/// The edge of a glide that leads: quick, landing past the pick by a
/// little (about 5%) and settling.
pub fn lead(t: f32) -> f32 {
    spring(t, 0.66, 13.0)
}

/// The edge that trails: slower, landing without a bounce.
pub fn trail(t: f32) -> f32 {
    spring(t, 0.95, 8.0)
}

/// A switch's knob: quick, past the end by about a sixth of its travel
/// (where it squashes against the end) and back.
pub fn knob(t: f32) -> f32 {
    spring(t, 0.5, 10.0)
}

/// How far from rest a control let go of at `from` (its scale less 1, a
/// press is about -0.03) still is `age` seconds later: it springs back past
/// rest by about a quarter of the press and settles, exactly at rest by
/// [`REBOUND`].
pub fn rebound(from: f32, age: f32) -> f32 {
    const Z: f32 = 0.42;
    const W: f32 = 26.0;
    if !(0.0..REBOUND).contains(&age) {
        return 0.0;
    }
    let x = |t: f32| {
        let s = (1.0 - Z * Z).sqrt();
        let wd = W * s;
        from * (-Z * W * t).exp() * ((wd * t).cos() + Z / s * (wd * t).sin())
    };
    x(age) - x(REBOUND) * (age / REBOUND)
}

/// A ripple `age` seconds into its [`RIPPLE`]: its radius as a share of the
/// farthest it goes, its ring's and its fill's opacity (0 to 1). None once
/// it is over.
pub fn ripple_at(age: f32) -> Option<(f32, f32, f32)> {
    if !(0.0..RIPPLE).contains(&age) {
        return None;
    }
    let t = age / RIPPLE;
    let grow = 1.0 - (1.0 - t).powi(3);
    let ring = (1.0 - t).powf(0.7);
    let fill = (1.0 - t) * (1.0 - t);
    Some((grow, ring, fill))
}

/// How much a thumb `width` wide, `rest` wide at rest, is squashed: the
/// points it loses in height while it is stretched (none at rest, at most 3).
pub fn squash(width: f32, rest: f32) -> f32 {
    if rest <= 0.0 || !width.is_finite() {
        return 0.0;
    }
    ((width / rest - 1.0).max(0.0) * 6.0).min(3.0)
}

/// How a knob moving at `speed` points a second stretches along its travel
/// and thins across it: (width factor, height factor). Still: (1, 1).
pub fn stretch(speed: f32) -> (f32, f32) {
    let s = if speed.is_finite() { (speed.abs() / 360.0).min(0.45) } else { 0.0 };
    (1.0 + s, 1.0 - 0.3 * s)
}

/// How a knob at `at` of its travel (0 to 1, past either end as its spring
/// lands) squashes against the end it hit: (width factor, height factor).
/// Within its travel: (1, 1).
pub fn impact(at: f32) -> (f32, f32) {
    let past = (at - 1.0).max(-at).max(0.0);
    let s = if past.is_finite() { (past * 1.8).min(0.2) } else { 0.0 };
    (1.0 - s, 1.0 + 0.35 * s)
}

/// How far a control is lifted for `hover` and `press` (0 to 1 each): up
/// [`LIFT`] under the pointer, back down as it is pressed, none with
/// motion reduced.
pub fn lift(hover: f32, press: f32, reduced: bool) -> Vec2 {
    if reduced {
        return Vec2::ZERO;
    }
    vec2(0.0, -LIFT * unit(hover) * (1.0 - unit(press)))
}

// -------------------------------------------------------------- geometry ---

/// The radius a rounded rect really has: no more than half its short side.
fn held(rect: Rect, radius: f32) -> f32 {
    radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0)
}

/// The signed distance from `p` to a rounded rect's edge: below 0 inside.
pub fn sdf(rect: Rect, radius: f32, p: Pos2) -> f32 {
    let r = held(rect, radius);
    let c = rect.center();
    let half = rect.size() / 2.0 - Vec2::splat(r);
    let q = vec2((p.x - c.x).abs() - half.x, (p.y - c.y).abs() - half.y);
    vec2(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - r
}

/// How far from `from` (inside) along `dir` (a unit vector) the edge of a
/// rounded rect is, never past it.
fn exit(rect: Rect, radius: f32, from: Pos2, dir: Vec2) -> f32 {
    let (mut lo, mut hi) = (0.0f32, rect.size().length() + 1.0);
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if sdf(rect, radius, from + dir * mid) <= 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// `p`, brought inside a rounded rect (toward its middle) if it is not.
fn inside(rect: Rect, radius: f32, p: Pos2) -> Pos2 {
    let c = rect.center();
    if !p.x.is_finite() || !p.y.is_finite() {
        return c;
    }
    if sdf(rect, radius, p) <= -0.5 {
        return p;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        if sdf(rect, radius, c + (p - c) * mid) <= -0.5 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    c + (p - c) * lo
}

/// A share of `rect` (0 to 1 each way) as a point in it, and back.
fn at_share(rect: Rect, share: Vec2) -> Pos2 {
    rect.min + share * rect.size()
}

fn share_of(rect: Rect, p: Pos2) -> Vec2 {
    let size = rect.size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return Vec2::splat(0.5);
    }
    let s = (p - rect.min) / size;
    vec2(s.x.clamp(0.0, 1.0), s.y.clamp(0.0, 1.0))
}

const POLY: usize = 64;

/// A convex polygon of at most [`POLY`] points, kept on the stack.
#[derive(Clone, Copy)]
struct Poly {
    n: usize,
    p: [Pos2; POLY],
}

impl Poly {
    const EMPTY: Poly = Poly { n: 0, p: [Pos2::ZERO; POLY] };

    fn push(&mut self, q: Pos2) {
        if self.n < POLY {
            self.p[self.n] = q;
            self.n += 1;
        }
    }

    fn points(&self) -> &[Pos2] {
        &self.p[..self.n]
    }
}

/// The outline of a rounded rect, clockwise, each corner's arc in a few
/// steps (at most 9 points a corner).
fn outline(rect: Rect, radius: f32) -> Poly {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = held(rect, radius);
    let steps = ((r / 2.5).ceil() as usize).clamp(1, 8);
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
    ];
    let mut out = Poly::EMPTY;
    for (c, start) in corners {
        for i in 0..=steps {
            let a = start + FRAC_PI_2 * i as f32 / steps as f32;
            out.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    out
}

/// The part of `src` where `p · n <= c` (Sutherland and Hodgman, one edge).
fn clip(src: &Poly, n: Vec2, c: f32) -> Poly {
    let mut out = Poly::EMPTY;
    let pts = src.points();
    for (i, &a) in pts.iter().enumerate() {
        let b = pts[(i + 1) % pts.len()];
        let (da, db) = (a.to_vec2().dot(n) - c, b.to_vec2().dot(n) - c);
        if da <= 0.0 {
            out.push(a);
        }
        if (da <= 0.0) != (db <= 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// Premultiplied white at `a` (0 to 1) of full.
pub fn light(a: f32) -> Color32 {
    let v = (unit(a) * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(v, v, v, v)
}

const CLEAR: Color32 = Color32::TRANSPARENT;

/// Paints `poly` in a colour that changes along `dir` (a unit vector) by
/// `stops` (how far along `dir`, the colour there), in order; nothing
/// before the first stop or after the last. Each piece between two stops
/// is clipped out of the polygon and fanned, so the colour, affine on it,
/// is exact on every triangle and the shape is kept to the polygon.
fn linear(mesh: &mut Mesh, poly: &Poly, dir: Vec2, stops: &[(f32, Color32)]) {
    for w in stops.windows(2) {
        let ((s0, c0), (s1, c1)) = (w[0], w[1]);
        if s1 <= s0 || (c0.a() == 0 && c1.a() == 0) {
            continue;
        }
        let piece = clip(&clip(poly, -dir, -s0), dir, s1);
        if piece.n < 3 {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for q in piece.points() {
            let t = (q.to_vec2().dot(dir) - s0) / (s1 - s0);
            mesh.colored_vertex(*q, mix(c0, c1, t));
        }
        for i in 1..piece.n as u32 - 1 {
            mesh.add_triangle(base, base + i, base + i + 1);
        }
    }
}

/// The colour `stops` (distance, colour; in order) give at `d`.
fn sample(stops: &[(f32, Color32)], d: f32) -> Color32 {
    let Some(first) = stops.first() else { return CLEAR };
    if d <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let ((s0, c0), (s1, c1)) = (w[0], w[1]);
        if d <= s1 {
            return if s1 > s0 { mix(c0, c1, (d - s0) / (s1 - s0)) } else { c1 };
        }
    }
    stops[stops.len() - 1].1
}

/// A light round `centre` inside a rounded rect: its colour by the distance
/// from `centre` (`stops`, in order), cut off where the rect's edge is.
/// Rays go out from `centre`, each stopping at the edge, so every vertex is
/// inside the rect and, the rect being convex, every triangle is too.
fn radial(mesh: &mut Mesh, rect: Rect, radius: f32, centre: Pos2, rays: usize, stops: &[(f32, Color32)]) {
    let s = stops.len();
    if s < 2 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let c = inside(rect, radius, centre);
    let rays = rays.clamp(8, 128);
    let far = stops[s - 1].0;
    let base = mesh.vertices.len() as u32;
    mesh.reserve_vertices(rays * s);
    mesh.reserve_triangles(rays * (s - 1) * 2);
    for k in 0..rays {
        let a = std::f32::consts::TAU * k as f32 / rays as f32;
        let dir = vec2(a.cos(), a.sin());
        // A ray whose last stop is inside needs no search for the edge: the
        // shape is convex, so all of it is inside.
        let edge = if sdf(rect, radius, c + dir * far) <= 0.0 { far } else { exit(rect, radius, c, dir) };
        for &(d, _) in stops {
            let d = d.clamp(0.0, edge);
            mesh.colored_vertex(c + dir * d, sample(stops, d));
        }
    }
    let at = |k: usize, i: usize| base + (k * s + i) as u32;
    for k in 0..rays {
        let k1 = (k + 1) % rays;
        for i in 0..s - 1 {
            let quad = [at(k, i), at(k, i + 1), at(k1, i + 1), at(k1, i)];
            if quad.iter().all(|&v| mesh.vertices[v as usize].color.a() == 0) {
                continue;
            }
            mesh.add_triangle(quad[0], quad[1], quad[2]);
            mesh.add_triangle(quad[0], quad[2], quad[3]);
        }
    }
}

/// The lip: a thin bright line just inside the top edge, from part way
/// round the top-left corner to part way round the top-right one, fading at
/// its ends.
fn lip(mesh: &mut Mesh, rect: Rect, radius: f32, strength: f32) {
    use std::f32::consts::PI;
    if strength <= 0.0 || rect.width() < 6.0 || rect.height() < 6.0 {
        return;
    }
    let inner = rect.shrink(0.6);
    let r = held(inner, radius - 0.6);
    let width = 1.2;
    let steps = ((r / 3.0).ceil() as usize).clamp(1, 6);
    // From 205 degrees round the top-left corner to its top, along the top,
    // and round the top-right corner to 335.
    let mut points = [(Pos2::ZERO, Vec2::ZERO, 0.0f32); 16];
    let mut n = 0;
    let arc = |c: Pos2, a: f32| (c + vec2(a.cos(), a.sin()) * r, -vec2(a.cos(), a.sin()));
    let left = pos2(inner.left() + r, inner.top() + r);
    let right = pos2(inner.right() - r, inner.top() + r);
    let (a0, a1) = (PI * 205.0 / 180.0, PI * 1.5);
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * i as f32 / steps as f32;
        let (p, inward) = arc(left, a);
        points[n] = (p, inward, i as f32 / steps as f32);
        n += 1;
    }
    for i in 0..=steps {
        let a = a1 + (a1 - a0) * i as f32 / steps as f32;
        let (p, inward) = arc(right, a);
        points[n] = (p, inward, 1.0 - i as f32 / steps as f32);
        n += 1;
    }
    let base = mesh.vertices.len() as u32;
    for &(p, inward, k) in &points[..n] {
        let c = light(strength * k);
        mesh.colored_vertex(p, c);
        mesh.colored_vertex(p + inward * width, fade(c, 0.35));
    }
    for i in 0..n as u32 - 1 {
        let (a, b) = (base + 2 * i, base + 2 * i + 2);
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b + 1, b);
    }
}

// ----------------------------------------------------- a control's live ---

/// What the pointer has done to a control, for this frame: where its light
/// is and how strong, and which of its one-off effects are running.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    /// Where the spotlight is, as a share of the control (0 to 1 each way).
    pub light: Vec2,
    /// How strong the spotlight is (0 to 1, eased with the hover).
    pub spot: f32,
    /// How far a sheen is across it (0 to 1), while one runs.
    pub sheen: Option<f32>,
    /// A ripple: where it started (a share of the control) and its age.
    pub ripple: Option<(Vec2, f32)>,
    /// How far from rest its scale is while it springs back after a press.
    pub rebound: Option<f32>,
}

impl Live {
    pub const NONE: Live = Live { light: Vec2::splat(0.5), spot: 0.0, sheen: None, ripple: None, rebound: None };

    /// The same without the sheen (rows and lists, which would flicker with
    /// one on every row the pointer crosses).
    pub fn calm(self) -> Self {
        Self { sheen: None, ..self }
    }

    /// Whether anything of it still moves (and so wants frames).
    pub fn moving(&self) -> bool {
        self.sheen.is_some() || self.ripple.is_some() || self.rebound.is_some()
    }
}

/// What a control remembers between frames for its effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    over: bool,
    down: bool,
    entered: f64,
    light: Vec2,
    pressed: f64,
    origin: Vec2,
    /// A press began whose click has not come yet (its ripple has run).
    owed: bool,
    released: f64,
    from: f32,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            over: false,
            down: false,
            entered: f64::NEG_INFINITY,
            light: Vec2::splat(0.5),
            pressed: f64::NEG_INFINITY,
            origin: Vec2::splat(0.5),
            owed: false,
            released: f64::NEG_INFINITY,
            from: 0.0,
        }
    }
}

/// What egui says of a control this frame, for [`step`].
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub now: f64,
    /// The pointer is over it (and it is enabled).
    pub over: bool,
    /// It has the keyboard's focus.
    pub focus: bool,
    /// A pointer button is held on it.
    pub down: bool,
    pub clicked: bool,
    /// Where the pointer is, as a share of the control (when it is over it).
    pub pointer: Option<Vec2>,
    /// Where it was pressed, as a share of the control.
    pub press_at: Option<Vec2>,
    /// The hover eased (0 to 1), and the scale it is drawn at.
    pub hover: f32,
    pub scale: f32,
    pub reduced: bool,
}

/// One frame of a control's effects: what changed since the last, and what
/// runs now. Pure, so its rules can be tested without a window.
pub fn step(m: &mut Memory, s: &Seen) -> Live {
    let now = s.now;
    // The pointer came in: a sheen crosses it once.
    if s.over && !m.over {
        m.entered = now;
    }
    if let Some(p) = s.pointer.filter(|_| s.over) {
        m.light = p;
    } else if s.focus && !s.over {
        // The keyboard's focus: a light from the top middle.
        m.light = vec2(0.5, 0.3);
    }
    // A press began: a ripple from the point pressed.
    if s.down && !m.down {
        m.pressed = now;
        m.origin = s.press_at.unwrap_or(Vec2::splat(0.5));
        m.owed = true;
    }
    if s.clicked {
        if !m.owed {
            // A click with no press seen (a key, or a tap within a frame):
            // the ripple and the spring start now.
            m.pressed = now;
            m.origin = s.press_at.unwrap_or(Vec2::splat(0.5));
            if !s.down {
                m.released = now;
                m.from = tokens::PRESS_SCALE - 1.0;
            }
        }
        m.owed = false;
    }
    // Let go: it springs back past rest.
    if m.down && !s.down {
        m.released = now;
        m.from = s.scale - 1.0;
    }
    m.over = s.over;
    m.down = s.down;
    if s.reduced {
        return Live { light: m.light, spot: s.hover, ..Live::NONE };
    }
    let sheen = ((now - m.entered) as f32 / SHEEN).clamp(0.0, 2.0);
    let ripple_age = (now - m.pressed) as f32;
    let rebound_age = (now - m.released) as f32;
    Live {
        light: m.light,
        spot: s.hover,
        sheen: (s.over && sheen < 1.0).then_some(sheen),
        ripple: ripple_at(ripple_age).map(|_| (m.origin, ripple_age)),
        rebound: (!s.down && rebound_age < REBOUND && m.from != 0.0).then(|| rebound(m.from, rebound_age)),
    }
}

/// The effects of the control `response` is (keyed by `id`) this frame,
/// with its hover eased and the scale its press gives it. Asks for frames
/// while any of them runs.
pub fn track(ui: &Ui, id: Id, response: &Response, enabled: bool, hover: f32, scale: f32) -> Live {
    let ctx = ui.ctx();
    let rect = response.rect;
    let over = enabled && response.hovered();
    let seen = Seen {
        now: anim::now(ctx),
        over,
        focus: enabled && response.has_focus(),
        down: enabled && response.is_pointer_button_down_on(),
        clicked: enabled && response.clicked(),
        pointer: ctx.pointer_hover_pos().filter(|_| over).map(|p| share_of(rect, p)),
        press_at: response.interact_pointer_pos().map(|p| share_of(rect, p)),
        hover,
        scale,
        reduced: anim::reduced(ctx),
    };
    let live = ctx.data_mut(|d| step(d.get_temp_mut_or_insert_with(id.with("g-fx"), Memory::default), &seen));
    if live.moving() {
        ctx.request_repaint();
    }
    live
}

/// A light that only follows the pointer (rows, chips): where it is over
/// `rect`, or where it last was; strength `t`.
pub fn follow(ui: &Ui, id: Id, rect: Rect, t: f32) -> Live {
    let ctx = ui.ctx();
    let id = id.with("g-light");
    let over = ctx.pointer_hover_pos().filter(|p| rect.contains(*p) && ui.rect_contains_pointer(rect));
    let light = match over {
        Some(p) => {
            let s = share_of(rect, p);
            ctx.data_mut(|d| d.insert_temp(id, s));
            s
        }
        None => ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(Vec2::splat(0.5)),
    };
    Live { light, spot: t, ..Live::NONE }
}

// ------------------------------------------------------------- painting ---

/// How a lit surface is drawn: its radius and elevation, its fill, the
/// accent of its state and how much of its halo shows, and how lit it is by
/// the pointer or the focus.
#[derive(Clone, Copy, Debug)]
pub struct Lit {
    pub radius: f32,
    pub level: f32,
    pub fill: Color32,
    pub tint: Color32,
    pub glow: f32,
    pub hover: f32,
}

/// A halo of `tint` round a rounded rect, `amount` (0 to 1) of it.
pub fn halo(out: &mut Vec<Shape>, rect: Rect, radius: f32, tint: Color32, amount: f32) {
    if amount <= 0.01 {
        return;
    }
    out.push(Shape::Rect(
        RectShape::filled(rect.expand(2.0), corner(radius + 2.0), fade(tint, 0.5 * unit(amount))).with_blur_width(18.0),
    ));
}

/// The bloom of a choice under a control, `f` (1 at the choice, down to 0)
/// of it: a bright wide glow of `tint` that spreads as it fades into the
/// halo. Nothing once it is over.
pub fn bloom(rect: Rect, radius: f32, tint: Color32, f: f32) -> Shape {
    if f <= 0.01 || !f.is_finite() {
        return Shape::Noop;
    }
    let f = unit(f);
    let out = 2.0 + 10.0 * (1.0 - f);
    Shape::Rect(
        RectShape::filled(rect.expand(out), corner(radius + out), fade(tint, 0.8 * f)).with_blur_width(20.0 + 24.0 * (1.0 - f)),
    )
}

/// The flash over a control's face at a choice, `f` of it: its face lit
/// in a pale `tint`, kept to its shape.
pub fn flare(rect: Rect, radius: f32, tint: Color32, f: f32) -> Shape {
    if f <= 0.01 || !f.is_finite() {
        return Shape::Noop;
    }
    Shape::rect_filled(rect, corner(radius), fade(mix(tint, Color32::WHITE, 0.55), 0.35 * unit(f)))
}

/// The light over a control's fill, as one mesh: the light from above, the
/// spotlight, a sheen, a ripple and the lip, each kept to its rounded
/// shape. `top` is how strong the light from above is (1 for a surface, 0
/// for a part of one, as a segment).
pub fn over(rect: Rect, radius: f32, hover: f32, live: &Live, tint: Color32, top: f32) -> Mesh {
    let mut mesh = Mesh::default();
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return mesh;
    }
    let poly = outline(rect, radius);
    let h = rect.height();
    let hover = unit(hover);
    if top > 0.0 {
        let a = top * (0.075 + 0.04 * hover);
        linear(&mut mesh, &poly, Vec2::DOWN, &[(rect.top(), light(a)), (rect.top() + h * 0.62, CLEAR)]);
    }
    add_spotlight(&mut mesh, rect, radius, at_share(rect, live.light), live.spot, tint);
    if let Some(t) = live.sheen {
        sheen_into(&mut mesh, &poly, h, t);
    }
    if let Some((origin, age)) = live.ripple {
        add_ripple(&mut mesh, rect, radius, at_share(rect, origin), age, tint);
    }
    lip(&mut mesh, rect, radius, top * (0.14 + 0.12 * hover));
    mesh
}

// The pieces of [`over`] one by one, for a control drawn elsewhere (the
// sidebar's, say): each over a rounded rect, from the state [`track`] or
// [`follow`] give ([`Live`]), as a mesh kept to the rect's shape. Empty
// when there is nothing of it to draw.

/// The spotlight under the pointer: a soft light round `live.light`,
/// `live.spot` of it, a little of `tint` in it.
pub fn spotlight(rect: Rect, radius: f32, live: &Live, tint: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    add_spotlight(&mut mesh, rect, radius, at_share(rect, live.light), live.spot, tint);
    mesh
}

/// The sheen crossing the rect once, while `live.sheen` runs.
pub fn sheen(rect: Rect, radius: f32, live: &Live) -> Mesh {
    let mut mesh = Mesh::default();
    if let Some(t) = live.sheen.filter(|_| rect.width() >= 2.0 && rect.height() >= 2.0) {
        sheen_into(&mut mesh, &outline(rect, radius), rect.height(), t);
    }
    mesh
}

/// The ripple from where the rect was pressed, while `live.ripple` runs.
pub fn ripple(rect: Rect, radius: f32, live: &Live, tint: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    if let Some((origin, age)) = live.ripple {
        add_ripple(&mut mesh, rect, radius, at_share(rect, origin), age, tint);
    }
    mesh
}

/// Adds a spotlight centred `at`, `strength` (0 to 1) of it, kept to the
/// rounded rect.
pub fn add_spotlight(mesh: &mut Mesh, rect: Rect, radius: f32, at: Pos2, strength: f32, tint: Color32) {
    if strength <= 0.01 || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let reach = (rect.width().max(rect.height()) * 0.7).clamp(30.0, 170.0);
    let tone = mix(Color32::WHITE, tint, 0.25);
    let a = 0.2 * unit(strength);
    let stops = [
        (0.0, fade(tone, a)),
        (reach * 0.3, fade(tone, a * 0.62)),
        (reach * 0.65, fade(tone, a * 0.2)),
        (reach, CLEAR),
    ];
    radial(mesh, rect, radius, at, 32, &stops);
}

/// The sheen `t` (0 to 1) of the way across `poly`, `h` high: a slanted
/// band of light crossing once, left to right.
fn sheen_into(mesh: &mut Mesh, poly: &Poly, h: f32, t: f32) {
    let dir = vec2(1.0, 0.42).normalized();
    let (lo, hi) = poly.points().iter().fold((f32::MAX, f32::MIN), |(a, b), q| {
        let d = q.to_vec2().dot(dir);
        (a.min(d), b.max(d))
    });
    let band = (h * 1.2).max(24.0);
    let t = unit(t);
    let e = crate::motion::ease_in_out(t);
    let c = lo - band + (hi - lo + 2.0 * band) * e;
    let a = 0.3 * (1.0 - 0.3 * t);
    linear(
        mesh,
        poly,
        dir,
        &[
            (c - band, CLEAR),
            (c - band * 0.25, light(a * 0.6)),
            (c, light(a)),
            (c + band * 0.12, light(a * 0.5)),
            (c + band * 0.35, CLEAR),
        ],
    );
}

/// Adds a ripple `age` seconds old from `origin`, kept to the rounded
/// rect: a soft fill and a bright ring going out to the farthest corner.
pub fn add_ripple(mesh: &mut Mesh, rect: Rect, radius: f32, origin: Pos2, age: f32, tint: Color32) {
    let Some((grow, ring, fill)) = ripple_at(age) else { return };
    let o = inside(rect, radius, origin);
    let far = [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()]
        .iter()
        .map(|c| c.distance(o))
        .fold(0.0f32, f32::max);
    let r = (far * grow).max(1.0);
    let tone = mix(Color32::WHITE, tint, 0.25);
    let (f, g) = (fade(tone, 0.26 * fill), fade(mix(tone, Color32::WHITE, 0.5), 0.85 * ring));
    // A soft fill, then light rising over its last 12 points to a bright
    // edge.
    let inner = (r - 12.0).max(0.0);
    let stops = [(0.0, f), (inner, f), ((r - 2.2).max(inner), g), (r, g), (r + 1.6, CLEAR)];
    let rays = ((std::f32::consts::TAU * r / 6.0) as usize).clamp(32, 128);
    radial(mesh, rect, radius, o, rays, &stops);
}

/// A lit glass surface: its halo, shadows, fill and rim (`depth`), then
/// the light over it ([`over`]), painted as one shape.
pub fn surface(p: &Painter, rect: Rect, lit: Lit, live: &Live) {
    let mut shapes = Vec::with_capacity(6);
    halo(&mut shapes, rect, lit.radius, lit.tint, lit.glow);
    depth::surface_shapes(&mut shapes, rect, lit.radius, lit.level, lit.fill, Tilt::NONE);
    shapes.push(Shape::mesh(over(rect, lit.radius, lit.hover, live, lit.tint, 1.0)));
    p.add(Shape::Vec(shapes));
}

/// The light over a part of a control (a segment, a row, a chip's face):
/// no light from above, the rest as [`over`].
pub fn spot(p: &Painter, rect: Rect, radius: f32, live: &Live, tint: Color32) {
    if live.spot > 0.01 || live.moving() {
        let mut mesh = spotlight(rect, radius, live, tint);
        mesh.append(sheen(rect, radius, live));
        mesh.append(ripple(rect, radius, live, tint));
        p.add(Shape::mesh(mesh));
    }
}

/// The light from above and the lip alone, for a small flat face (a key).
pub fn gloss(rect: Rect, radius: f32, hover: f32) -> Mesh {
    over(rect, radius, hover, &Live::NONE, Color32::WHITE, 0.8)
}

/// A chip's face, painted: the light from above and its lip, and while
/// `t` (its hover, eased) is up a small spotlight following the pointer.
pub fn chip(ui: &Ui, p: &Painter, response: &Response, rect: Rect, t: f32, tint: Color32) {
    let live = if t > 0.01 { follow(ui, response.id, rect, t) } else { Live::NONE };
    p.add(Shape::mesh(over(rect, rect.height() / 2.0, t, &live, tint, 0.8)));
}

/// A row's wash under the pointer, `t` of it, with a soft light following
/// the pointer along it (no sheen: it would flicker down a list).
pub fn row_wash(ui: &Ui, id: Id, rect: Rect, t: f32) -> Shape {
    let wash = Shape::rect_filled(rect, corner(tokens::R_CONTROL), tokens::white((5.0 * t).round() as u8));
    let mut live = follow(ui, id, rect, t);
    live.spot *= 0.8;
    Shape::Vec(vec![wash, Shape::mesh(spotlight(rect, tokens::R_CONTROL, &live, tokens::TIDE))])
}

// ---------------------------------------------------------------- glides ---

/// A span gliding from one place to the next like liquid: the edge in front
/// leads on a quick spring and lands a little past, the one behind trails,
/// so it stretches toward the pick and settles there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: (f32, f32),
    to: (f32, f32),
    since: f64,
}

impl Glide {
    pub fn at(lo: f32, hi: f32) -> Self {
        Self { from: (lo, hi), to: (lo, hi), since: f64::NEG_INFINITY }
    }

    /// Its edges at `now`, on a glide that takes `secs`.
    pub fn value(&self, now: f64, secs: f32) -> (f32, f32) {
        if secs <= 0.0 {
            return self.to;
        }
        let t = ((now - self.since) as f32 / secs).clamp(0.0, 1.0);
        let forward = self.to.0 + self.to.1 > self.from.0 + self.from.1;
        let (lo_t, hi_t) = if forward { (trail(t), lead(t)) } else { (lead(t), trail(t)) };
        (
            self.from.0 + (self.to.0 - self.from.0) * lo_t,
            self.from.1 + (self.to.1 - self.from.1) * hi_t,
        )
    }

    /// Glides on to `lo..hi` from where it is at `now`.
    pub fn set(&mut self, lo: f32, hi: f32, now: f64, secs: f32) {
        if (lo - self.to.0).abs() > 0.01 || (hi - self.to.1).abs() > 0.01 {
            self.from = self.value(now, secs);
            self.to = (lo, hi);
            self.since = now;
        }
        if secs <= 0.0 {
            *self = Self::at(lo, hi);
        }
    }

    pub fn moving(&self, now: f64, secs: f32) -> bool {
        secs > 0.0 && ((now - self.since) as f32) < secs
    }
}

/// The span `id` is, gliding like liquid to `lo..hi` (at once the first
/// time and with motion reduced). Asks for frames while it moves.
pub fn glide(ctx: &Context, id: Id, lo: f32, hi: f32) -> (f32, f32) {
    let now = anim::now(ctx);
    let secs = anim::secs(ctx, GLIDE);
    let (v, moving) = ctx.data_mut(|d| {
        let g = d.get_temp_mut_or_insert_with(id, || Glide::at(lo, hi));
        g.set(lo, hi, now, secs);
        (g.value(now, secs), g.moving(now, secs))
    });
    if moving {
        ctx.request_repaint();
    }
    v
}

/// A switch's knob travelling to `to` (0 or 1): where it is (0 to 1, a
/// little past at the end) and how fast it goes (shares of its travel a
/// second). At once the first time and with motion reduced.
pub fn travel(ctx: &Context, id: Id, to: f32) -> (f32, f32) {
    let now = anim::now(ctx);
    let secs = anim::secs(ctx, TRAVEL);
    let (v, speed, moving) = ctx.data_mut(|d| {
        let g = d.get_temp_mut_or_insert_with(id, || Glide::at(to, to));
        g.set(to, to, now, secs);
        let at = |t: f64| {
            if secs <= 0.0 {
                return g.to.0;
            }
            let k = ((t - g.since) as f32 / secs).clamp(0.0, 1.0);
            g.from.0 + (g.to.0 - g.from.0) * knob(k)
        };
        let h = 1.0 / 240.0;
        (at(now), (at(now + h) - at(now - h)) / (2.0 * h as f32), g.moving(now, secs))
    });
    if moving {
        ctx.request_repaint();
    }
    (v, speed)
}

// ---------------------------------------------------------------- sparks ---

/// One spark of a burst: which way it flies, how fast it starts, how thick
/// it is and how long it lives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spark {
    pub dir: Vec2,
    pub speed: f32,
    pub size: f32,
    pub life: f32,
}

/// How quickly a spark slows, and how much it falls.
const DRAG: f32 = 6.0;
const FALL: f32 = 40.0;

/// A burst of sparks from a point of a control, in a fixed buffer: where
/// from (from the control's top-left), how far out they start (the edge of
/// what they burst from), when, in what colour, and the sparks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub at: Vec2,
    pub ring: f32,
    pub since: f64,
    pub tint: Color32,
    pub n: usize,
    pub sparks: [Spark; MAX_SPARKS],
}

/// The next of a small deterministic sequence (splitmix64).
fn next(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

impl Burst {
    /// `count` sparks (at most [`MAX_SPARKS`]) spread all round from `ring`
    /// out of `at`, each a little different by `seed`.
    pub fn new(at: Vec2, ring: f32, since: f64, tint: Color32, count: usize, seed: u64) -> Self {
        let n = count.min(MAX_SPARKS);
        let mut s = seed;
        let mut sparks = [Spark::default(); MAX_SPARKS];
        for (i, spark) in sparks.iter_mut().enumerate().take(n) {
            let a = std::f32::consts::TAU * (i as f32 + 0.7 * (next(&mut s) - 0.5)) / n.max(1) as f32;
            *spark = Spark {
                dir: vec2(a.cos(), a.sin()),
                speed: 190.0 + 120.0 * next(&mut s),
                size: 2.2 + 1.3 * next(&mut s),
                life: SPARK_LIFE * (0.6 + 0.4 * next(&mut s)),
            };
        }
        Self { at, ring: ring.max(0.0), since, tint, n, sparks }
    }

    pub fn alive(&self, now: f64) -> bool {
        let age = (now - self.since) as f32;
        (0.0..SPARK_LIFE).contains(&age) && self.n > 0
    }

    /// Spark `i` at `age` over `rect`: its head and its tail (both inside
    /// the bounds, [`SPARK_REACH`] round `rect`), how bright (0 to 1) and how
    /// thick. None once it has died.
    pub fn spark_at(&self, i: usize, age: f32, rect: Rect) -> Option<(Pos2, Pos2, f32, f32)> {
        let sp = self.sparks.get(i).filter(|_| i < self.n)?;
        if !(0.0..sp.life).contains(&age) {
            return None;
        }
        let bounds = rect.expand(SPARK_REACH);
        let origin = bounds.clamp(rect.min + self.at);
        let pos = |t: f32| {
            let t = t.max(0.0);
            let go = self.ring + sp.speed * (1.0 - (-DRAG * t).exp()) / DRAG;
            bounds.clamp(origin + sp.dir * go + vec2(0.0, 0.5 * FALL * t * t))
        };
        let k = age / sp.life;
        let bright = (1.0 - k) * (1.0 - k);
        Some((pos(age), pos(age - 0.09), bright, sp.size * (1.0 - 0.45 * k)))
    }
}

/// Starts a burst of sparks from `ring` out of `at` over the control `id`
/// is (in `rect`), in `tint`: 12 to 16 of them. None with motion reduced.
pub fn burst(ctx: &Context, id: Id, rect: Rect, at: Pos2, ring: f32, tint: Color32) {
    if anim::reduced(ctx) {
        return;
    }
    let now = anim::now(ctx);
    let seed = id.value() ^ now.to_bits();
    let count = 12 + (seed % 5) as usize;
    let b = Burst::new(at - rect.min, ring, now, tint, count, seed);
    ctx.data_mut(|d| d.insert_temp(id.with("g-sparks"), b));
    ctx.request_repaint();
}

/// The sparks of the control `id` is (in `rect`), while its burst lives:
/// each a short streak, bright at its head, as one mesh.
pub fn sparks(p: &Painter, ctx: &Context, id: Id, rect: Rect) {
    let key = id.with("g-sparks");
    let Some(b) = ctx.data(|d| d.get_temp::<Burst>(key)) else { return };
    let now = anim::now(ctx);
    if !b.alive(now) || anim::reduced(ctx) {
        ctx.data_mut(|d| d.remove::<Burst>(key));
        return;
    }
    ctx.request_repaint();
    p.add(Shape::mesh(burst_mesh(&b, (now - b.since) as f32, rect)));
}

/// The sparks of burst `b` at `age` over `rect`, as one mesh: each a short
/// streak, bright at its head, with a soft glow round it. Empty once they
/// have died.
pub fn burst_mesh(b: &Burst, age: f32, rect: Rect) -> Mesh {
    let hot = mix(b.tint, Color32::WHITE, 0.55);
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(9 * b.n);
    mesh.reserve_triangles(6 * b.n);
    for i in 0..b.n {
        let Some((head, tail, bright, size)) = b.spark_at(i, age, rect) else { continue };
        let along = head - tail;
        let dir = if along.length() > 0.01 { along.normalized() } else { b.sparks[i].dir };
        let across = dir.rot90();
        let side = across * (size * 0.5);
        // The streak: clear at its tail, bright at its head.
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(tail, CLEAR);
        mesh.colored_vertex(head + side, fade(b.tint, bright));
        mesh.colored_vertex(head + dir * size * 0.9, fade(hot, bright));
        mesh.colored_vertex(head - side, fade(b.tint, bright));
        mesh.add_triangle(base, base + 1, base + 3);
        mesh.add_triangle(base + 1, base + 2, base + 3);
        // A soft glow round its head.
        let base = mesh.vertices.len() as u32;
        let g = size * 2.4;
        mesh.colored_vertex(head, fade(hot, 0.5 * bright));
        for v in [dir, across, -dir, -across] {
            mesh.colored_vertex(head + v * g, CLEAR);
        }
        for k in 0..4 {
            mesh.add_triangle(base, base + 1 + k, base + 1 + (k + 1) % 4);
        }
    }
    mesh
}

/// How much of the flash of a choice on the control `id` is left (1 at the
/// choice, 0 after [`FLASH`]): it comes with the control's sparks, so none
/// with motion reduced. Its frames are asked for by the sparks.
pub fn flash(ctx: &Context, id: Id) -> f32 {
    let Some(b) = ctx.data(|d| d.get_temp::<Burst>(id.with("g-sparks"))) else { return 0.0 };
    flash_at((anim::now(ctx) - b.since) as f32)
}

/// The flash `age` seconds after a choice: up to 1 over its first 60 ms
/// (so it lights where the control goes, not where it was), then easing
/// out to 0 at [`FLASH`].
pub fn flash_at(age: f32) -> f32 {
    const RISE: f32 = 0.06;
    if !(0.0..FLASH).contains(&age) {
        return 0.0;
    }
    if age < RISE {
        return age / RISE;
    }
    let k = 1.0 - (age - RISE) / (FLASH - RISE);
    k * k
}

// ---------------------------------------------------------- the switch ---

/// A switch's track filling with `on` like a wave: the colour runs in from
/// the left as `fill` goes 0 to 1 (and back out as it falls), its front
/// soft, a brighter crest on it, leaning with the knob's `speed` (shares
/// of the travel a second) as liquid would.
pub fn wave(rect: Rect, fill: f32, speed: f32, on: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    if fill <= 0.0 {
        return mesh;
    }
    let poly = outline(rect, rect.height() / 2.0);
    if fill >= 1.0 {
        linear(&mut mesh, &poly, Vec2::RIGHT, &[(rect.left() - 1.0, on), (rect.right() + 1.0, on)]);
        return mesh;
    }
    let lean = (speed * 0.08).clamp(-0.45, 0.45);
    let dir = vec2(1.0, -lean).normalized();
    let (lo, hi) = poly.points().iter().fold((f32::MAX, f32::MIN), |(a, b), q| {
        let d = q.to_vec2().dot(dir);
        (a.min(d), b.max(d))
    });
    let feather = 9.0;
    let front = lo - feather + (hi - lo + 2.0 * feather) * fill;
    let crest = mix(on, Color32::WHITE, 0.35);
    linear(
        &mut mesh,
        &poly,
        dir,
        &[(lo - 1.0, on), (front - feather, on), (front - feather * 0.35, crest), (front, fade(on, 0.0))],
    );
    mesh
}

/// The soft round shadow under a knob raised `lift` (0 to 1): darker close
/// under it, gone a few points out. A blurred rect this small and this soft
/// breaks up into streaks; this keeps round.
pub fn ball_shadow(rect: Rect, lift: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let lift = unit(lift);
    let r = rect.height().min(rect.width()) / 2.0;
    let reach = r + 5.0 + 3.0 * lift;
    let c = rect.center() + vec2(0.0, 1.0 + 1.5 * lift);
    let area = Rect::from_center_size(c, Vec2::splat(2.0 * reach) + vec2(rect.width() - 2.0 * r, 0.0));
    let s = 0.42 + 0.12 * lift;
    let stops = [
        (0.0, tokens::shadow(s)),
        (r - 1.0, tokens::shadow(s * 0.9)),
        (r + 1.0, tokens::shadow(s * 0.55)),
        (reach, CLEAR),
    ];
    radial(&mut mesh, area, reach, c, 40, &stops);
    mesh
}

/// A white knob's roundness: a soft tinted shade toward its foot.
pub fn ball(rect: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    let poly = outline(rect, rect.height().min(rect.width()) / 2.0);
    linear(&mut mesh, &poly, Vec2::DOWN, &[(rect.center().y - 2.0, CLEAR), (rect.bottom(), tokens::shadow(0.16))]);
    mesh
}

// --------------------------------------------------------- check marks ---

/// The first `t` (0 to 1) of a tick through `points`, by length: the points
/// to draw, how many of them.
pub fn tick_points(points: [Pos2; 3], t: f32) -> ([Pos2; 3], usize) {
    let t = unit(t);
    if t <= 0.0 {
        return (points, 0);
    }
    if t >= 1.0 {
        return (points, 3);
    }
    let a = points[0].distance(points[1]);
    let b = points[1].distance(points[2]);
    let go = (a + b) * t;
    if go <= a {
        let p = points[0] + (points[1] - points[0]) * if a > 0.0 { go / a } else { 1.0 };
        return ([points[0], p, p], 2);
    }
    let k = if b > 0.0 { (go - a) / b } else { 1.0 };
    ([points[0], points[1], points[1] + (points[2] - points[1]) * k], 3)
}

/// A tick through `points`, drawn in to `t` of its length.
pub fn tick(p: &Painter, points: [Pos2; 3], t: f32, stroke: Stroke) {
    let (pts, n) = tick_points(points, t);
    if n >= 2 {
        p.add(Shape::line(pts[..n].to_vec(), stroke));
    }
}

/// The check by the item picked in an open list, centred at `c`: its tick.
pub fn check_mark(c: Pos2, size: f32) -> [Pos2; 3] {
    [c + vec2(-0.45, 0.02) * size, c + vec2(-0.12, 0.34) * size, c + vec2(0.48, -0.36) * size]
}

/// How far something shown since `shown` became true has drawn in over
/// `secs` (0 to 1), forgotten when it is not shown. Asks for frames while
/// it draws.
pub fn drawn_in(ctx: &Context, id: Id, shown: bool, secs: f32) -> f32 {
    let key = id.with("g-drawn");
    if !shown {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return 0.0;
    }
    let now = anim::now(ctx);
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
    let t = crate::motion::progress((now - since) as f32, anim::secs(ctx, secs));
    if t < 1.0 {
        ctx.request_repaint();
    }
    crate::motion::ease_out(t)
}

// -------------------------------------------------------- values rolling ---

#[derive(Clone)]
struct Roll {
    shown: String,
    from: String,
    since: f64,
}

/// A value shown by `id` that rolls over when it changes: the old one and
/// how far the roll is (0 to 1), while it rolls. None at rest, the first
/// time and with motion reduced.
pub fn roll(ctx: &Context, id: Id, text: &str) -> Option<(String, f32)> {
    let key = id.with("g-roll");
    let now = anim::now(ctx);
    let secs = anim::secs(ctx, tokens::STATE);
    let out = ctx.data_mut(|d| {
        let r = d.get_temp_mut_or_insert_with(key, || Roll { shown: text.to_owned(), from: String::new(), since: f64::NEG_INFINITY });
        if r.shown != text {
            r.from = std::mem::replace(&mut r.shown, text.to_owned());
            r.since = now;
        }
        let t = crate::motion::progress((now - r.since) as f32, secs);
        (t < 1.0).then(|| (r.from.clone(), t))
    });
    if out.is_some() {
        ctx.request_repaint();
    }
    out
}

/// Paints `text` rolling in over `old` at `t` of the roll (old up and out,
/// new up from below), or `text` alone; left at `at`'s left, centred on it,
/// cut to its width and kept inside `clip`.
pub fn rolled(p: &Painter, at: Rect, clip: Rect, text: &str, rolling: Option<(String, f32)>, font: egui::FontId, colour: Color32) {
    let p = p.with_clip_rect(clip.intersect(p.clip_rect()));
    let galley = |s: &str| {
        let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), font.clone(), colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(at.width().max(1.0));
        p.layout_job(job)
    };
    let place = |g: &std::sync::Arc<egui::Galley>, dy: f32| pos2(at.left(), at.center().y - g.size().y / 2.0 + dy);
    match rolling {
        Some((old, t)) => {
            let e = crate::motion::spring(t);
            let rise = at.height() * 0.6;
            let a = galley(&old);
            p.galley_with_override_text_color(place(&a, -rise * e), a, fade(colour, 1.0 - e));
            let b = galley(text);
            p.galley_with_override_text_color(place(&b, rise * (1.0 - e)), b, fade(colour, e));
        }
        None => {
            let g = galley(text);
            p.galley(place(&g, 0.0), g, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(160.0, 32.0))
    }

    #[test]
    fn a_ripple_grows_fades_and_ends_at_nothing() {
        let mut last = (0.0, 2.0, 2.0);
        for i in 0..55 {
            let age = i as f32 * 0.01;
            let (grow, ring, fill) = ripple_at(age).expect("running");
            assert!(grow >= last.0, "it only grows: {age}");
            assert!(ring <= last.1 && fill <= last.2, "it only fades: {age}");
            assert!((0.0..=1.0).contains(&grow) && (0.0..=1.0).contains(&ring) && (0.0..=1.0).contains(&fill));
            last = (grow, ring, fill);
        }
        assert_eq!(ripple_at(0.0), Some((0.0, 1.0, 1.0)));
        // At its end it is all but gone, and then nothing.
        let (grow, ring, fill) = ripple_at(RIPPLE - 1e-4).unwrap();
        assert!(grow > 0.999 && ring < 0.01 && fill < 1e-6, "{grow} {ring} {fill}");
        assert_eq!(ripple_at(RIPPLE), None);
        assert_eq!(ripple_at(9.0), None);
        assert_eq!(ripple_at(-0.1), None);
        assert_eq!(ripple_at(f32::NAN), None);
    }

    #[test]
    fn a_ripple_reaches_the_farthest_corner_and_keeps_inside() {
        let r = rect();
        let mut mesh = Mesh::default();
        add_ripple(&mut mesh, r, 10.0, pos2(110.0, 60.0), RIPPLE * 0.7, tokens::TIDE);
        assert!(!mesh.vertices.is_empty());
        for v in &mesh.vertices {
            assert!(sdf(r, 10.0, v.pos) <= 0.01, "{:?}", v.pos);
        }
        // Grown far, it reaches the far side.
        assert!(mesh.vertices.iter().any(|v| v.pos.x > r.right() - 2.0));
    }

    #[test]
    fn springs_land_exactly_and_overshoot_within_bounds() {
        let peak = |f: fn(f32) -> f32| (0..=1000).map(|i| f(i as f32 / 1000.0)).fold(f32::MIN, f32::max);
        for f in [lead as fn(f32) -> f32, trail, knob] {
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert_eq!(f(f32::NAN), 1.0);
            assert_eq!(f(7.0), 1.0);
        }
        // The leading edge lands past the pick by a little; the trailing one
        // does not bounce; the knob lands past its end by a sixth or so of
        // its travel, where it squashes against the end.
        let (l, t, k) = (peak(lead), peak(trail), peak(knob));
        assert!(l > 1.02 && l < 1.08, "lead {l}");
        assert!(t <= 1.005, "trail {t}");
        assert!(k > 1.10 && k < 1.20, "knob {k}");
        // Settled near the end: within half a percent over the last tenth.
        for f in [lead as fn(f32) -> f32, trail, knob] {
            for i in 900..=1000 {
                let v = f(i as f32 / 1000.0);
                assert!((v - 1.0).abs() < 0.03, "{v}");
            }
        }
    }

    #[test]
    fn a_press_springs_back_past_rest_and_settles() {
        let from = tokens::PRESS_SCALE - 1.0;
        let samples: Vec<f32> = (0..=420).map(|i| rebound(from, i as f32 / 1000.0)).collect();
        let over = samples.iter().copied().fold(f32::MIN, f32::max);
        let under = samples.iter().copied().fold(f32::MAX, f32::min);
        // Past rest by a small part of the press, never deeper than it.
        assert!(over > 0.1 * from.abs() && over < 0.35 * from.abs(), "{over}");
        assert!(under >= from - 1e-6, "{under}");
        assert!((rebound(from, 0.0) - from).abs() < 1e-3);
        assert_eq!(rebound(from, REBOUND), 0.0);
        assert_eq!(rebound(from, 3.0), 0.0);
        assert!(rebound(from, REBOUND - 0.001).abs() < 1e-3);
        assert_eq!(rebound(0.0, 0.1), 0.0);
    }

    #[test]
    fn a_glide_stretches_toward_the_pick_and_settles_on_it() {
        let mut g = Glide::at(0.0, 60.0);
        g.set(60.0, 140.0, 10.0, GLIDE);
        let widths: Vec<f32> = (0..=36).map(|i| {
            let (l, r) = g.value(10.0 + i as f64 * 0.01, GLIDE);
            assert!(l <= r, "{l} {r}");
            r - l
        }).collect();
        // It stretches past both its old width and its new one.
        assert!(widths.iter().copied().fold(0.0, f32::max) > 90.0, "{widths:?}");
        assert_eq!(g.value(10.0 + GLIDE as f64, GLIDE), (60.0, 140.0));
        assert_eq!(g.value(99.0, GLIDE), (60.0, 140.0));
        assert!(!g.moving(10.0 + GLIDE as f64, GLIDE) && g.moving(10.1, GLIDE));
        // Back the other way: the left edge leads.
        g.set(0.0, 60.0, 20.0, GLIDE);
        let (l, r) = g.value(20.08, GLIDE);
        assert!(60.0 - l > 140.0 - r, "{l} {r}");
        // With no time to take, it is there at once.
        g.set(200.0, 260.0, 30.0, 0.0);
        assert_eq!(g.value(30.0, 0.0), (200.0, 260.0));
        // Squashed only while stretched, by at most 3 points.
        assert_eq!(squash(80.0, 80.0), 0.0);
        assert_eq!(squash(60.0, 80.0), 0.0);
        assert!(squash(100.0, 80.0) > 0.0 && squash(900.0, 80.0) == 3.0);
        assert_eq!(squash(f32::NAN, 80.0), 0.0);
        assert_eq!(stretch(0.0), (1.0, 1.0));
        let (w, h) = stretch(1.0e6);
        assert!(w <= 1.45 && h >= 0.86);
        assert_eq!(stretch(f32::NAN), (1.0, 1.0));
        // A knob squashes only past either end, by at most a fifth.
        assert_eq!(impact(0.0), (1.0, 1.0));
        assert_eq!(impact(0.5), (1.0, 1.0));
        assert_eq!(impact(1.0), (1.0, 1.0));
        let (w, h) = impact(1.08);
        assert!(w < 1.0 && h > 1.0, "{w} {h}");
        let (w2, h2) = impact(-0.08);
        assert!((w - w2).abs() < 1e-5 && (h - h2).abs() < 1e-5, "the same at either end");
        assert_eq!(impact(9.0), (0.8, 1.0 + 0.35 * 0.2));
        assert_eq!(impact(f32::NAN), (1.0, 1.0));
    }

    #[test]
    fn a_choice_flashes_once_and_settles() {
        // Up quickly, then down, never past 1.
        assert_eq!(flash_at(0.0), 0.0);
        assert!(flash_at(0.03) > 0.0 && flash_at(0.03) < flash_at(0.06));
        assert_eq!(flash_at(0.06), 1.0);
        let mut last = 1.0;
        for i in 7..45 {
            let f = flash_at(i as f32 * 0.01);
            assert!(f < last && f > 0.0, "{f}");
            last = f;
        }
        assert_eq!(flash_at(FLASH), 0.0);
        assert_eq!(flash_at(-0.1), 0.0);
        assert_eq!(flash_at(f32::NAN), 0.0);
        // Nothing drawn once it is over; while it lasts, the bloom spreads.
        let r = rect();
        assert!(matches!(bloom(r, 8.0, tokens::TIDE, 0.0), Shape::Noop));
        assert!(matches!(flare(r, 8.0, tokens::TIDE, f32::NAN), Shape::Noop));
        let spread = |f: f32| match bloom(r, 8.0, tokens::TIDE, f) {
            Shape::Rect(s) => s.rect.width(),
            _ => 0.0,
        };
        assert!(spread(0.2) > spread(0.9) && spread(0.9) > r.width());
    }

    #[test]
    fn sparks_stay_in_bounds_die_and_never_pass_the_buffer() {
        let r = rect();
        let b = Burst::new(vec2(150.0, 16.0), 14.0, 5.0, tokens::SIGNAL, 50, 0xC0FFEE);
        assert_eq!(b.n, MAX_SPARKS);
        assert!(b.sparks.iter().all(|s| s.life > 0.0 && s.life <= SPARK_LIFE && s.speed > 0.0));
        let bounds = r.expand(SPARK_REACH);
        for step in 0..=60 {
            let age = step as f32 * 0.01;
            for i in 0..MAX_SPARKS + 3 {
                if let Some((head, tail, bright, size)) = b.spark_at(i, age, r) {
                    assert!(i < MAX_SPARKS);
                    assert!(bounds.contains(head) && bounds.contains(tail), "{head:?} {tail:?}");
                    assert!((0.0..=1.0).contains(&bright) && size > 0.0);
                }
            }
        }
        // All gone by the end of their life, and the burst with them.
        for i in 0..MAX_SPARKS {
            assert_eq!(b.spark_at(i, SPARK_LIFE, r), None);
        }
        assert!(b.alive(5.2) && !b.alive(5.0 + SPARK_LIFE as f64) && !b.alive(4.9));
        // They start on the ring round their point, not on the point.
        let (head, _, _, _) = b.spark_at(0, 0.0, r).unwrap();
        assert!((head.distance(r.min + vec2(150.0, 16.0)) - 14.0).abs() < 0.01);
        // Each flies well clear of where it started before it dies.
        for i in 0..MAX_SPARKS {
            let far = (0..60)
                .filter_map(|k| b.spark_at(i, k as f32 * 0.01, r))
                .map(|(head, ..)| head.distance(r.min + vec2(150.0, 16.0)) - 14.0)
                .fold(0.0, f32::max);
            assert!(far > 24.0, "spark {i} went {far}");
        }
        // A burst of as many as asked, and none of nothing.
        let small = Burst::new(Vec2::ZERO, 0.0, 0.0, tokens::TIDE, 13, 1);
        assert_eq!(small.n, 13);
        assert_eq!(small.spark_at(13, 0.1, r), None);
        assert!(!Burst::new(Vec2::ZERO, 0.0, 0.0, tokens::TIDE, 0, 1).alive(0.1));
        // A burst from far outside its control still starts inside bounds.
        let far = Burst::new(vec2(-900.0, 900.0), 6.0, 0.0, tokens::TIDE, 10, 3);
        for i in 0..10 {
            if let Some((h, t, _, _)) = far.spark_at(i, 0.2, r) {
                assert!(bounds.contains(h) && bounds.contains(t));
            }
        }
    }

    #[test]
    fn the_spotlight_keeps_inside_the_rounded_rect() {
        let r = rect();
        for (radius, at) in [
            (10.0, pos2(100.5, 50.5)),
            (16.0, pos2(260.0, 82.0)),
            (16.0, pos2(180.0, 66.0)),
            (4.0, pos2(9999.0, -50.0)),
            (10.0, pos2(f32::NAN, 60.0)),
        ] {
            let live = Live { light: share_of(r, at), spot: 1.0, ..Live::NONE };
            let mesh = over(r, radius, 1.0, &live, tokens::TIDE, 0.0);
            assert!(!mesh.vertices.is_empty());
            for v in &mesh.vertices {
                assert!(sdf(r, radius, v.pos) <= 0.01, "{radius} {at:?}: {:?}", v.pos);
            }
            // Every triangle's corners are inside, and the shape is convex:
            // so is every triangle.
            assert_eq!(mesh.indices.len() % 3, 0);
            assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
        }
        // The corner itself is cut off: nothing lies out in the rounding.
        let mut mesh = Mesh::default();
        radial(&mut mesh, r, 16.0, r.left_top(), 64, &[(0.0, light(0.2)), (60.0, CLEAR)]);
        assert!(mesh.vertices.iter().all(|v| v.pos.distance(r.left_top()) > 4.0));
    }

    #[test]
    fn the_pieces_alone_draw_only_while_on_and_keep_to_the_shape() {
        let r = rect();
        // Nothing of any of them at rest.
        assert!(spotlight(r, 12.0, &Live::NONE, tokens::TIDE).vertices.is_empty());
        assert!(sheen(r, 12.0, &Live::NONE).vertices.is_empty());
        assert!(ripple(r, 12.0, &Live::NONE, tokens::TIDE).vertices.is_empty());
        // Each while its state is on, inside the rounded rect.
        let live = Live {
            light: vec2(0.3, 0.5),
            spot: 1.0,
            sheen: Some(0.5),
            ripple: Some((vec2(0.8, 0.2), RIPPLE * 0.4)),
            rebound: None,
        };
        for mesh in [spotlight(r, 12.0, &live, tokens::TIDE), sheen(r, 12.0, &live), ripple(r, 12.0, &live, tokens::TIDE)] {
            assert!(!mesh.vertices.is_empty());
            assert!(mesh.vertices.iter().all(|v| sdf(r, 12.0, v.pos) <= 0.01));
        }
        // Too small a rect: nothing.
        let dot = Rect::from_min_size(r.min, vec2(1.0, 1.0));
        assert!(spotlight(dot, 1.0, &live, tokens::TIDE).vertices.is_empty());
        assert!(sheen(dot, 1.0, &live).vertices.is_empty());
    }

    #[test]
    fn the_light_and_the_wave_keep_to_their_shape() {
        let r = rect();
        let live = Live { sheen: Some(0.5), ripple: Some((vec2(0.2, 0.5), 0.2)), spot: 1.0, ..Live::NONE };
        let mesh = over(r, 12.0, 1.0, &live, tokens::SODIUM, 1.0);
        for v in &mesh.vertices {
            assert!(sdf(r, 12.0, v.pos) <= 0.01, "{:?}", v.pos);
        }
        let track = Rect::from_min_size(pos2(0.0, 0.0), vec2(51.0, 31.0));
        for fill in [0.0, 0.2, 0.5, 0.9, 1.0] {
            for speed in [-6.0, 0.0, 4.0] {
                let mesh = wave(track, fill, speed, tokens::SIGNAL);
                assert_eq!(mesh.vertices.is_empty(), fill == 0.0);
                for v in &mesh.vertices {
                    assert!(sdf(track, 15.5, v.pos) <= 0.01, "{fill} {speed}: {:?}", v.pos);
                }
            }
        }
        let full = wave(track, 1.0, 0.0, tokens::SIGNAL);
        assert!(full.vertices.iter().all(|v| v.color == tokens::SIGNAL));
    }

    fn seen(now: f64) -> Seen {
        Seen {
            now,
            over: false,
            focus: false,
            down: false,
            clicked: false,
            pointer: None,
            press_at: None,
            hover: 0.0,
            scale: 1.0,
            reduced: false,
        }
    }

    #[test]
    fn the_sheen_runs_once_each_time_the_pointer_comes_in() {
        let mut m = Memory::default();
        assert_eq!(step(&mut m, &seen(1.0)).sheen, None);
        let over = |now: f64| Seen { over: true, pointer: Some(vec2(0.3, 0.5)), hover: 1.0, ..seen(now) };
        assert_eq!(step(&mut m, &over(2.0)).sheen, Some(0.0));
        let mid = step(&mut m, &over(2.2)).sheen.expect("crossing");
        assert!(mid > 0.0 && mid < 1.0);
        // Across once: staying over it brings no second.
        for i in 0..40 {
            let t = 2.0 + SHEEN as f64 + 0.01 + i as f64 * 0.1;
            assert_eq!(step(&mut m, &over(t)).sheen, None, "{t}");
        }
        // Out and in again: once more.
        step(&mut m, &seen(7.0));
        assert_eq!(step(&mut m, &over(8.0)).sheen, Some(0.0));
        // The spotlight follows the pointer.
        let live = step(&mut m, &Seen { pointer: Some(vec2(0.9, 0.1)), ..over(8.1) });
        assert_eq!(live.light, vec2(0.9, 0.1));
        // Nothing runs at rest.
        let rest = step(&mut m, &seen(20.0));
        assert!(!rest.moving(), "{rest:?}");
    }

    #[test]
    fn a_press_ripples_from_where_it_was_and_springs_back_when_let_go() {
        let mut m = Memory::default();
        let down = |now: f64| Seen { over: true, down: true, press_at: Some(vec2(0.25, 0.75)), scale: 0.97, ..seen(now) };
        let live = step(&mut m, &down(1.0));
        assert_eq!(live.ripple, Some((vec2(0.25, 0.75), 0.0)));
        assert_eq!(live.rebound, None, "no spring while held");
        let live = step(&mut m, &Seen { over: true, clicked: true, press_at: Some(vec2(0.25, 0.75)), scale: 0.975, ..seen(1.1) });
        let (_, age) = live.ripple.expect("still going");
        assert!((age - 0.1).abs() < 1e-6, "the click starts no second ripple");
        let r = live.rebound.expect("springing back");
        assert!((r - (0.975 - 1.0)).abs() < 1e-4);
        // Both over in their time.
        let later = step(&mut m, &seen(1.1 + REBOUND as f64 + RIPPLE as f64));
        assert!(!later.moving());
        // A key's click, with no press seen: a ripple from the middle.
        let live = step(&mut m, &Seen { clicked: true, focus: true, ..seen(5.0) });
        assert_eq!(live.ripple, Some((Vec2::splat(0.5), 0.0)));
        assert!(live.rebound.is_some());
    }

    #[test]
    fn reduce_motion_turns_the_moving_effects_off() {
        let mut m = Memory::default();
        let s = Seen {
            over: true,
            down: true,
            pointer: Some(vec2(0.5, 0.5)),
            press_at: Some(vec2(0.5, 0.5)),
            hover: 1.0,
            reduced: true,
            ..seen(1.0)
        };
        let live = step(&mut m, &s);
        assert_eq!((live.sheen, live.ripple, live.rebound), (None, None, None));
        let live = step(&mut m, &Seen { down: false, clicked: true, ..s });
        assert!(!live.moving());
        // The light at rest stays.
        assert_eq!(live.spot, 1.0);
        assert_eq!(lift(1.0, 0.0, true), Vec2::ZERO);
        assert_eq!(lift(1.0, 0.0, false), vec2(0.0, -LIFT));
        assert_eq!(lift(1.0, 1.0, false), Vec2::ZERO);
        // Glides and the knob land at once.
        let mut g = Glide::at(0.0, 10.0);
        g.set(50.0, 60.0, 1.0, 0.0);
        assert!(!g.moving(1.0, 0.0));
        assert_eq!(g.value(1.0, 0.0), (50.0, 60.0));
    }

    #[test]
    fn a_tick_draws_itself_in_by_length() {
        let pts = check_mark(pos2(0.0, 0.0), 10.0);
        assert_eq!(tick_points(pts, 0.0).1, 0);
        let (p, n) = tick_points(pts, 1.0);
        assert_eq!((n, p), (3, pts));
        // A little way: part of the first stroke only.
        let (p, n) = tick_points(pts, 0.1);
        assert_eq!(n, 2);
        assert!(p[1].distance(pts[0]) < pts[0].distance(pts[1]));
        // Past the corner: the second stroke has begun.
        let (p, n) = tick_points(pts, 0.8);
        assert_eq!((n, p[1]), (3, pts[1]));
        assert!(p[2].distance(pts[2]) > 0.0);
    }

    #[test]
    fn the_polygon_clip_keeps_the_side_asked() {
        let poly = outline(rect(), 10.0);
        assert!(poly.n > 8 && poly.n <= POLY);
        let left = clip(&poly, Vec2::RIGHT, 150.0);
        assert!(left.n >= 4 && left.points().iter().all(|p| p.x <= 150.0 + 1e-3));
        let none = clip(&poly, Vec2::RIGHT, 0.0);
        assert_eq!(none.n, 0);
        let all = clip(&poly, Vec2::RIGHT, 1e6);
        assert_eq!(all.n, poly.n);
    }
}
