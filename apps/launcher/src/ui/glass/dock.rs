//! Glass's dock: the sidebar as a slab of tinted glass floating a few
//! points in from the window's edges, lit from the top, with a thick rim
//! catching the light along its inner edge and a long soft shadow onto the
//! page. Under the pointer it tilts a degree or two toward it (its corners
//! move, nothing is skewed) and a light follows the pointer over the glass.
//!
//! What is on it: the mark (an extruded tile and V, a glint now and then
//! while the player uses the dock, a lean toward the pointer), the pages with their
//! group captions (a divider draws in and the caption slides in once, as the
//! window opens), a glass pill on the page on show that slides on a spring,
//! stretching like liquid and leaving a short light trail, the card at the
//! foot (neutral glass, only its icon tinted by its maker's colour, turning
//! over to its driver and refresh rate under the pointer) and the look's
//! switch (a liquid thumb).
//!
//! Each page's icon has its own short movement, played under the pointer
//! and again, stronger, when its page is picked, as the icon pops out of
//! the glass on its own sides and settles; the row under the pointer grows
//! (its neighbours a little). The rows take Glass's light (`fx`): a
//! spotlight following the pointer, a sheen as it comes in, a ripple from
//! the point pressed; a page picked flashes where the pill goes and sends
//! out sparks. Everything moves only while it changes: at rest the dock
//! asks for no frame. With Reduce motion nothing tilts, grows or moves:
//! changes show at once.
//!
//! The pure parts (the spring, the pill, magnification, tilt, the icons'
//! poses and pop, the glint's timing, the vendor colours, contrast) are
//! plain functions, tested below; `App::dock` draws with them.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Id, Key, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    Vec2, epaint::RectShape, pos2, vec2,
};

use super::super::{App, PAGES, Page, anim, markpaint, page_keys, tabdots, widgets as classic};
use super::depth;
use super::fx;
use super::shell;
use super::tokens::*;
use super::touch;
use super::widgets as glass;
use crate::config::Look;
use crate::icon_art as art;
use crate::motion;

// ------------------------------------------------------------- the slab ---

/// How far the slab floats in from the sidebar's edges.
pub const INSET: f32 = 8.0;
/// The slab's corners.
pub const SLAB_R: f32 = 20.0;
/// The glass's tint (a step up from the night), cooler at the top where the
/// light falls on it, and how much of it there is: a tenth of what is
/// behind shows through.
pub const SLAB_TINT: Color32 = Color32::from_rgb(0x15, 0x11, 0x2C);
pub const SLAB_TINT_TOP: Color32 = Color32::from_rgb(0x19, 0x14, 0x38);
pub const SLAB_ALPHA: f32 = 0.90;
/// White along the top of the glass, gone this far down (points).
pub const TOP_LIGHT: f32 = 0.03;
pub const LIGHT_FALL: f32 = 260.0;
/// The light that follows the pointer over the glass, at its middle.
pub const POINTER_LIGHT: f32 = 0.06;
/// The captions over the groups: secondary text, which keeps 4.5:1 on the
/// glass whatever is behind it.
pub const CAPTION_INK: Color32 = TEXT_2;
/// The rows start this far below the slab's top.
const NAV_TOP: f32 = 66.0;

/// How far down the light from the top has fallen `dy` points below the
/// slab's top: 1 at the top, 0 from [`LIGHT_FALL`] on.
fn fall(dy: f32) -> f32 {
    let lit = (1.0 - dy / LIGHT_FALL).clamp(0.0, 1.0);
    lit * lit
}

/// The white the top's light adds `dy` points below the slab's top.
pub fn top_light_at(dy: f32) -> f32 {
    TOP_LIGHT * fall(dy)
}

/// The slab's tint `dy` points below its top.
fn tint_at(dy: f32) -> Color32 {
    mix(SLAB_TINT, SLAB_TINT_TOP, fall(dy))
}

/// The slab's colour (opaque) `dy` points below its top, its light
/// included, over `behind`.
#[cfg(test)]
pub fn glass_at(behind: Color32, dy: f32) -> Color32 {
    let a = SLAB_ALPHA;
    let t = tint_at(dy);
    let ch = |t: u8, b: u8| (f32::from(t) * a + f32::from(b) * (1.0 - a)).round() as u8;
    let c = Color32::from_rgb(ch(t.r(), behind.r()), ch(t.g(), behind.g()), ch(t.b(), behind.b()));
    lit(c, top_light_at(dy))
}

/// `c` (opaque) with white at `share` over it.
#[cfg(test)]
pub fn lit(c: Color32, share: f32) -> Color32 {
    let s = share.clamp(0.0, 1.0);
    let ch = |v: u8| (f32::from(v) * (1.0 - s) + 255.0 * s).round() as u8;
    Color32::from_rgb(ch(c.r()), ch(c.g()), ch(c.b()))
}

/// WCAG contrast between two opaque colours, 1 to 21.
#[cfg(test)]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn lum(c: Color32) -> f32 {
        let ch = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// White at `share` (premultiplied).
fn light(share: f32) -> Color32 {
    let a = (share.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// `src` over `dst`, both premultiplied.
fn over(src: Color32, dst: Color32) -> Color32 {
    let k = 1.0 - f32::from(src.a()) / 255.0;
    let ch = |s: u8, d: u8| (f32::from(s) + f32::from(d) * k).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(ch(src.r(), dst.r()), ch(src.g(), dst.g()), ch(src.b(), dst.b()), ch(src.a(), dst.a()))
}

/// The points round a rounded rect, clockwise from the top-left corner's
/// start, `steps` on each corner's arc.
fn outline(rect: Rect, radius: f32, steps: usize, out: &mut Vec<Pos2>) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 0.5 * PI),
    ];
    let n = steps.max(1);
    for (c, start) in corners {
        for i in 0..=n {
            let a = start + FRAC_PI_2 * i as f32 / n as f32;
            out.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
}

/// A band `width` wide inside the edge of a rounded rect, each point's
/// colour at the edge from `edge`, fading to nothing inward.
fn edge_band(rect: Rect, radius: f32, width: f32, edge: impl Fn(Pos2) -> Color32) -> Mesh {
    let mut outer = Vec::with_capacity(44);
    outline(rect, radius, 10, &mut outer);
    let mut inner = Vec::with_capacity(44);
    outline(rect.shrink(width), (radius - width).max(0.0), 10, &mut inner);
    let mut m = Mesh::default();
    m.reserve_vertices(outer.len() * 2);
    m.reserve_triangles(outer.len() * 2);
    for (o, i) in outer.iter().zip(&inner) {
        m.colored_vertex(*o, edge(*o));
        m.colored_vertex(*i, Color32::TRANSPARENT);
    }
    let n = outer.len() as u32;
    for k in 0..n {
        let (a, b) = (2 * k, 2 * ((k + 1) % n));
        m.add_triangle(a, a + 1, b);
        m.add_triangle(a + 1, b + 1, b);
    }
    m
}

/// A rounded rect filled top to bottom by `colour` (by y), as a mesh of
/// bands: its top corners' arc, `stops` (points, any order) and its bottom
/// corners' arc.
fn rounded_fill(rect: Rect, radius: f32, stops: &[f32], colour: impl Fn(f32) -> Color32) -> Mesh {
    use std::f32::consts::FRAC_PI_2;
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let (top, bottom) = (rect.top(), rect.bottom());
    let mut levels: Vec<(f32, f32)> = Vec::with_capacity(24 + stops.len());
    for k in 0..=9 {
        let a = FRAC_PI_2 * k as f32 / 9.0;
        levels.push((top + r - r * a.cos(), r - r * a.sin()));
    }
    let mut inner: Vec<f32> = stops.iter().copied().filter(|y| *y > top + r + 1.0 && *y < bottom - r - 1.0).collect();
    inner.sort_by(f32::total_cmp);
    for y in inner {
        if levels.last().is_none_or(|l| y > l.0 + 1.0) {
            levels.push((y, 0.0));
        }
    }
    for k in 0..=9 {
        let a = FRAC_PI_2 * k as f32 / 9.0;
        levels.push((bottom - r + r * a.sin(), r - r * a.cos()));
    }
    let mut m = Mesh::default();
    m.reserve_vertices(levels.len() * 2);
    m.reserve_triangles(levels.len() * 2);
    for (y, inset) in &levels {
        let c = colour(*y);
        m.colored_vertex(pos2(rect.left() + inset, *y), c);
        m.colored_vertex(pos2(rect.right() - inset, *y), c);
    }
    for k in 0..levels.len().saturating_sub(1) as u32 {
        let (a, b) = (2 * k, 2 * k + 2);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(a + 1, b + 1, b);
    }
    m
}

/// How thick the slab shows: its side, below and to the right of its face.
pub const THICK: Vec2 = vec2(4.0, 6.0);

/// The slab's glass at rest, as one mesh: its side (the thickness showing
/// below and to the right, dark, a line of light along its lower edge), the
/// tinted face lit from the top and shaded at the foot, a bevel lit along
/// the top and left and shaded along the bottom and right, the 1 pt rim,
/// and a line of light caught inside the inner (right) edge. Built once for
/// a slab and kept.
pub fn slab_mesh(slab: Rect) -> Mesh {
    let r = SLAB_R.min(slab.width() / 2.0).min(slab.height() / 2.0);
    let (top, h) = (slab.top(), slab.height().max(1.0));
    // The side: the face's shape pushed down and right, darker the lower.
    let side = slab.translate(THICK);
    let mut m = rounded_fill(side, r, &[side.top() + h * 0.5], |y| {
        let u = ((y - side.top()) / h).clamp(0.0, 1.0);
        mix(Color32::from_rgb(0x2C, 0x24, 0x56), Color32::from_rgb(0x0C, 0x09, 0x1C), u)
    });
    m.append(edge_band(side, r, 1.5, |q| {
        let low = ((q.y - (side.bottom() - r - 6.0)) / (r + 6.0)).clamp(0.0, 1.0);
        let right = ((q.x - (side.right() - r)) / r).clamp(0.0, 1.0);
        light(0.20 * low.max(right * 0.7))
    }));
    // The face.
    let stops = [top + 40.0, top + 80.0, top + 130.0, top + 190.0, top + LIGHT_FALL, top + h * 0.5, top + h * 0.78, top + h * 0.9, top + h * 0.97];
    m.append(rounded_fill(slab, r, &stops, |y| {
        let u = ((y - top) / h).clamp(0.0, 1.0);
        let foot = ((u - 0.78) / 0.22).clamp(0.0, 1.0);
        let tint = tint_at(y - top).gamma_multiply(SLAB_ALPHA);
        over(light(top_light_at(y - top)), over(shadow(0.16 * foot), tint))
    }));
    // The bevel: lit along the top and the left, shaded along the bottom
    // and the right, 4 pt in.
    let reach = r + 4.0;
    m.append(edge_band(slab, r, 4.0, |q| {
        let up = ((slab.top() + reach - q.y) / reach).clamp(0.0, 1.0);
        let left = ((slab.left() + reach - q.x) / reach).clamp(0.0, 1.0);
        let down = ((q.y - (slab.bottom() - reach)) / reach).clamp(0.0, 1.0);
        let right = ((q.x - (slab.right() - reach)) / reach).clamp(0.0, 1.0);
        let along = ((q.y - top) / h).clamp(0.0, 1.0);
        let lit = (0.36 * up * (1.0 - 0.55 * ((q.x - slab.left()) / slab.width()).clamp(0.0, 1.0))).max(0.27 * left * (1.0 - 0.7 * along));
        let dark = 0.6 * down.max(right * 0.8);
        if lit >= dark * 0.6 { light(lit) } else { shadow(dark) }
    }));
    let mut out = Vec::with_capacity(2);
    depth::rim(&mut out, slab, r, 0.32, 0.10, 0.36);
    for s in out {
        if let Shape::Mesh(more) = s {
            m.append_ref(&more);
        }
    }
    // Light caught inside the inner edge: a thin Tide-white line a few
    // points in, brightest at the top.
    let x = slab.right() - 5.0;
    let (y0, y1) = (top + r + 2.0, slab.bottom() - r - 2.0);
    if y1 > y0 {
        let ink = |share: f32| fade(mix(TIDE, Color32::WHITE, 0.55), share);
        let base = m.vertices.len() as u32;
        for (y, a) in [(y0, 0.0), (y0 + 30.0, 0.45), (top + h * 0.45, 0.18), (y1, 0.0)] {
            m.colored_vertex(pos2(x - 1.0, y), ink(a));
            m.colored_vertex(pos2(x + 1.0, y), ink(a));
        }
        for k in 0..3u32 {
            let o = base + 2 * k;
            m.add_triangle(o, o + 1, o + 2);
            m.add_triangle(o + 1, o + 3, o + 2);
        }
    }
    m
}

// ------------------------------------------------------------ the spring ---

/// A damped spring toward `to`, in closed form from where it was and how
/// fast it went when last aimed: the same at any frame rate, and exactly
/// `to` once settled. Under critical damping, so it overshoots a little.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    from: f32,
    to: f32,
    v0: f32,
    start: f64,
    /// Natural frequency (radians a second) and damping ratio (0 to 1).
    omega: f32,
    zeta: f32,
}

/// Within this of its target and as slow as this, a spring is settled.
const SETTLE: f32 = 0.15;

impl Spring {
    pub fn at(value: f32, omega: f32, zeta: f32) -> Self {
        Self { from: value, to: value, v0: 0.0, start: f64::NEG_INFINITY, omega: omega.max(0.1), zeta: zeta.clamp(0.05, 0.98) }
    }

    fn parts(&self) -> (f32, f32, f32, f32) {
        let (z, w) = (self.zeta, self.omega);
        let wd = w * (1.0 - z * z).sqrt();
        let a = self.from - self.to;
        let b = (self.v0 + z * w * a) / wd;
        (z * w, wd, a, b)
    }

    /// How long after its start it is settled.
    pub fn settles_after(&self) -> f32 {
        let (decay, _, a, b) = self.parts();
        let size = (a * a + b * b).sqrt() + self.v0.abs() / self.omega;
        if size <= SETTLE * 0.5 {
            return 0.0;
        }
        (size / (SETTLE * 0.5)).ln() / decay
    }

    fn age(&self, now: f64) -> f32 {
        if self.start.is_finite() { ((now - self.start) as f32).max(0.0) } else { f32::INFINITY }
    }

    pub fn value(&self, now: f64) -> f32 {
        let t = self.age(now);
        if t >= self.settles_after() {
            return self.to;
        }
        let (decay, wd, a, b) = self.parts();
        self.to + (-decay * t).exp() * (a * (wd * t).cos() + b * (wd * t).sin())
    }

    pub fn velocity(&self, now: f64) -> f32 {
        let t = self.age(now);
        if t >= self.settles_after() {
            return 0.0;
        }
        let (decay, wd, a, b) = self.parts();
        let (c, s) = ((wd * t).cos(), (wd * t).sin());
        (-decay * t).exp() * (-decay * (a * c + b * s) + wd * (b * c - a * s))
    }

    pub fn moving(&self, now: f64) -> bool {
        self.age(now) < self.settles_after()
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Aims it at `to` from where it is and how fast it goes now.
    pub fn aim(&mut self, to: f32, now: f64) {
        if (to - self.to).abs() <= f32::EPSILON {
            return;
        }
        let (x, v) = (self.value(now), self.velocity(now));
        self.from = x;
        self.v0 = v;
        self.to = to;
        self.start = now;
    }

    /// Changes how it springs (from now on, from where it is).
    pub fn tune(&mut self, omega: f32, zeta: f32, now: f64) {
        let (x, v) = (self.value(now), self.velocity(now));
        *self = Self { from: x, to: self.to, v0: v, start: now, omega: omega.max(0.1), zeta: zeta.clamp(0.05, 0.98) };
    }

    pub fn snap(&mut self, to: f32) {
        *self = Self::at(to, self.omega, self.zeta);
    }

    /// When it settles (the window's clock).
    pub fn settled_at(&self) -> f64 {
        if self.start.is_finite() { self.start + f64::from(self.settles_after()) } else { f64::NEG_INFINITY }
    }
}

// ---------------------------------------------------------- the indicator ---

/// The pill's edges: the one in front springs quick and a little loose, the
/// one behind slower and firmer, so it stretches toward the pick, lands
/// past it a little and settles.
pub const LEAD: (f32, f32) = (17.0, 0.72);
pub const TRAIL: (f32, f32) = (12.0, 0.88);
/// How long it stretches at most (a share of a row over its height), and
/// how short it squashes.
pub const STRETCH_MAX: f32 = 1.4;
pub const SQUASH_MIN: f32 = 0.8;
/// Light left behind: this many ghosts, this far apart in time.
pub const TRAIL_GHOSTS: usize = 4;
const TRAIL_STEP: f64 = 0.022;
/// After it lands, its glow breathes this many times, each this long.
pub const BREATHS: f32 = 2.0;
pub const BREATH: f32 = 1.7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    top: Spring,
    bottom: Spring,
    height: f32,
}

impl Indicator {
    pub fn new(top: f32, height: f32) -> Self {
        Self { top: Spring::at(top, LEAD.0, LEAD.1), bottom: Spring::at(top + height, LEAD.0, LEAD.1), height }
    }

    /// Sends it to the row at `top`; with Reduce motion it is there at once.
    pub fn go(&mut self, top: f32, now: f64, reduced: bool) {
        if reduced {
            self.top.snap(top);
            self.bottom.snap(top + self.height);
            return;
        }
        if (top - self.top.target()).abs() <= f32::EPSILON {
            return;
        }
        let down = top > self.top.value(now);
        let (lead, trail) = if down { (&mut self.bottom, &mut self.top) } else { (&mut self.top, &mut self.bottom) };
        lead.tune(LEAD.0, LEAD.1, now);
        trail.tune(TRAIL.0, TRAIL.1, now);
        self.top.aim(top, now);
        self.bottom.aim(top + self.height, now);
    }

    /// Its top and bottom now, held within the stretch and squash.
    pub fn at(&self, now: f64) -> (f32, f32) {
        let (t, b) = (self.top.value(now), self.bottom.value(now));
        bounded(t, b, self.height)
    }

    pub fn moving(&self, now: f64) -> bool {
        self.top.moving(now) || self.bottom.moving(now)
    }

    /// How fast it goes, in points a second.
    pub fn speed(&self, now: f64) -> f32 {
        (self.top.velocity(now) + self.bottom.velocity(now)).abs() / 2.0
    }

    /// Where it was a moment ago, newest first, with how bright each ghost
    /// is (none at rest).
    pub fn trail(&self, now: f64) -> [(f32, f32, f32); TRAIL_GHOSTS] {
        let mut out = [(0.0, 0.0, 0.0); TRAIL_GHOSTS];
        let speed = (self.speed(now) / 900.0).clamp(0.0, 1.0);
        if speed <= 0.0 {
            return out;
        }
        for (k, g) in out.iter_mut().enumerate() {
            let then = now - TRAIL_STEP * (k + 1) as f64;
            let (t, b) = self.at(then);
            *g = (t, b, speed * (1.0 - (k as f32 + 1.0) / (TRAIL_GHOSTS as f32 + 1.0)));
        }
        out
    }

    /// When it came to rest.
    pub fn settled_at(&self) -> f64 {
        self.top.settled_at().max(self.bottom.settled_at())
    }
}

/// Edges `t` and `b` of a pill `h` tall at rest, held between
/// [`SQUASH_MIN`] and [`STRETCH_MAX`] of a row over `h` (about its middle).
pub fn bounded(t: f32, b: f32, h: f32) -> (f32, f32) {
    let (t, b) = if b < t { (b, t) } else { (t, b) };
    let len = b - t;
    let max = h * (1.0 + STRETCH_MAX);
    let min = h * SQUASH_MIN;
    if len > max {
        let mid = (t + b) / 2.0;
        (mid - max / 2.0, mid + max / 2.0)
    } else if len < min {
        let mid = (t + b) / 2.0;
        (mid - min / 2.0, mid + min / 2.0)
    } else {
        (t, b)
    }
}

/// The glow's breath, 0 to 1, `since` seconds after the pill landed: two
/// slow breaths, then still (0).
pub fn breath(since: f32) -> f32 {
    if !(0.0..BREATHS * BREATH).contains(&since) {
        return 0.0;
    }
    let s = (std::f32::consts::PI * since / BREATH).sin();
    s * s
}

// --------------------------------------------------------- magnification ---

/// The row under the pointer grows to this, its neighbours to the next.
pub const MAG_HOVER: f32 = 1.08;
pub const MAG_NEAR: f32 = 1.03;
const MAG_SECS: f32 = 0.2;

/// How large row `i` is drawn with `hovered` under the pointer.
pub fn magnification(i: usize, hovered: Option<usize>, reduced: bool) -> f32 {
    match hovered {
        _ if reduced => 1.0,
        Some(h) if h == i => MAG_HOVER,
        Some(h) if h.abs_diff(i) == 1 => MAG_NEAR,
        _ => 1.0,
    }
}

/// How far each row moves (down positive) to make room for the grown ones:
/// rows part about the growth's middle, so it stays put and the rows round
/// it move away from it. `pitch` is a row's height.
pub fn push_apart(scales: &[f32; 8], pitch: f32) -> [f32; 8] {
    let grow: [f32; 8] = std::array::from_fn(|i| (scales[i] - 1.0).max(0.0) * pitch);
    let total: f32 = grow.iter().sum();
    let mut out = [0.0; 8];
    if total <= 1e-4 {
        return out;
    }
    let mut before = 0.0;
    let mut centres = [0.0; 8];
    for i in 0..8 {
        centres[i] = before + grow[i] / 2.0;
        before += grow[i];
    }
    let middle: f32 = centres.iter().zip(&grow).map(|(c, g)| c * g).sum::<f32>() / total;
    for i in 0..8 {
        out[i] = centres[i] - middle;
    }
    out
}

// ------------------------------------------------------------------ tilt ---

/// The most the dock turns toward the pointer, each way.
pub const MAX_TILT_DEG: f32 = 1.5;
/// The eye's distance for the perspective, in points.
const FOCAL: f32 = 900.0;

/// The turn (radians, about the upright and the level axis) for a pointer
/// at `lean` (-1 to 1 each way) by `amount` (0 to 1).
pub fn tilt_angles(lean: Vec2, amount: f32, reduced: bool) -> Vec2 {
    if reduced || !lean.x.is_finite() || !lean.y.is_finite() || !amount.is_finite() {
        return Vec2::ZERO;
    }
    let k = MAX_TILT_DEG.to_radians() * amount.clamp(0.0, 1.0);
    vec2(lean.x.clamp(-1.0, 1.0) * k, lean.y.clamp(-1.0, 1.0) * k)
}

/// Where `p` shows when the surface about `c` is turned by `angles`: the
/// side toward the pointer comes nearer (and so grows), the other goes back.
pub fn tilt_point(p: Pos2, c: Pos2, angles: Vec2, focal: f32) -> Pos2 {
    if angles == Vec2::ZERO {
        return p;
    }
    let d = p - c;
    let z = d.x * angles.x.sin() + d.y * angles.y.sin();
    let k = focal / (focal - z).max(focal * 0.5);
    c + vec2(d.x * angles.x.cos(), d.y * angles.y.cos()) * k
}

fn tilt_mesh(m: &mut Mesh, c: Pos2, angles: Vec2, focal: f32) {
    for v in &mut m.vertices {
        v.pos = tilt_point(v.pos, c, angles, focal);
    }
}

// ----------------------------------------------------------------- icons ---

/// The pages' icons, each with its own movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Play,
    Mods,
    Runs,
    Graphics,
    Controls,
    Language,
    Tools,
    About,
}

impl Glyph {
    #[cfg(test)]
    pub const ALL: [Glyph; 8] =
        [Glyph::Play, Glyph::Mods, Glyph::Runs, Glyph::Graphics, Glyph::Controls, Glyph::Language, Glyph::Tools, Glyph::About];

    fn of(page: Page) -> Self {
        match page {
            Page::Play => Glyph::Play,
            Page::Mods => Glyph::Mods,
            Page::Runs => Glyph::Runs,
            Page::Graphics => Glyph::Graphics,
            Page::Controls => Glyph::Controls,
            Page::Language => Glyph::Language,
            Page::Tools => Glyph::Tools,
            Page::About => Glyph::About,
        }
    }

    /// How long its movement lasts.
    pub fn secs(self) -> f32 {
        match self {
            Glyph::Play => 0.56,
            Glyph::Mods => 0.42,
            Glyph::Runs => 0.52,
            Glyph::Graphics => 0.48,
            Glyph::Controls => 0.46,
            Glyph::Language => 0.6,
            Glyph::Tools => 0.5,
            Glyph::About => 0.52,
        }
    }
}

/// How an icon is drawn at a moment of its movement. All zero is at rest.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pose {
    /// A turn of the whole icon or its moving part (radians).
    pub turn: f32,
    /// How far its moving part has gone (a share of the icon's size).
    pub shift: f32,
    /// A light on it: a flicker, a blink, a shimmer's strength (0 to 1).
    pub glow: f32,
    /// A line or band crossing it, 0 to 1 of the way (0: none).
    pub sweep: f32,
    /// A ring going out from it, 0 to 1 of the way (0: none).
    pub ring: f32,
}

impl Pose {
    pub const REST: Pose = Pose { turn: 0.0, shift: 0.0, glow: 0.0, sweep: 0.0, ring: 0.0 };
}

/// Hover plays a movement at this strength; a pick plays it stronger.
pub const STRENGTH_HOVER: f32 = 1.0;
pub const STRENGTH_PICK: f32 = 1.5;

/// `g`'s pose `t` (0 to 1) of the way through its movement at `strength`;
/// at rest before 0 and from 1 on.
pub fn pose(g: Glyph, t: f32, strength: f32) -> Pose {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    if !(t > 0.0 && t < 1.0) {
        return Pose::REST;
    }
    let k = strength.clamp(0.0, 2.0);
    let fall = 1.0 - t;
    let bell = (PI * t).sin();
    match g {
        // The triangle shimmers (a light crosses it) and a ring pulses out.
        Glyph::Play => Pose { glow: bell * (0.6 + 0.3 * k).min(1.0), sweep: motion::ease_in_out(t).clamp(0.001, 0.999), ring: t, ..Pose::REST },
        // The plus turns a quarter, past it a little and back: a plus
        // turned a quarter is the plus at rest.
        Glyph::Mods => {
            let c1 = 1.2 + 0.5 * k;
            let c3 = c1 + 1.0;
            let u = t - 1.0;
            Pose { turn: FRAC_PI_2 * (1.0 + c3 * u * u * u + c1 * u * u), ..Pose::REST }
        }
        // The needle sweeps back, then forward past rest, and settles.
        Glyph::Runs => Pose { turn: -0.9 * k * (1.5 * PI * t).sin() * fall * fall, ..Pose::REST },
        // The screen flickers on, a scanline runs down it, then it fades.
        Glyph::Graphics => {
            let flick = match (t * 12.0) as u32 {
                0 => 0.9,
                1 => 0.15,
                2 => 0.8,
                3 => 0.3,
                _ => 1.0,
            };
            let fade = if t < 0.35 { 1.0 } else { 1.0 - (t - 0.35) / 0.65 };
            Pose { glow: (flick * fade * (0.55 + 0.25 * k)).min(1.0), sweep: t.clamp(0.001, 0.999), ..Pose::REST }
        }
        // The pad wiggles and a button blinks twice.
        Glyph::Controls => {
            let blink = |a: f32, b: f32| ((t - a) * (b - t)).max(0.0) / ((b - a) * (b - a) / 4.0);
            Pose { turn: 0.13 * k * (TAU * 3.0 * t).sin() * fall, glow: (blink(0.12, 0.32) + blink(0.46, 0.66)).min(1.0), ..Pose::REST }
        }
        // The globe turns half round (its meridians come round to where
        // they were).
        Glyph::Language => Pose { turn: PI * motion::ease_in_out(t), glow: bell, ..Pose::REST },
        // The sliders slide out and back.
        Glyph::Tools => Pose { shift: 0.22 * k * (TAU * t).sin() * fall, ..Pose::REST },
        // The "i" bounces twice, lower the second time.
        Glyph::About => Pose { shift: -0.24 * k * (TAU * t).sin().abs() * fall * fall, ..Pose::REST },
    }
}

/// Paints `g` centred on `c`, about `size` across, in thin strokes of
/// `ink`, at `pose`; `accent` for what lights up.
fn paint_glyph(out: &mut Vec<Shape>, g: Glyph, c: Pos2, size: f32, ink: Color32, accent: Color32, pose: Pose) {
    paint_glyph_with(out, g, c, size, ink, accent, pose, true);
}

/// An icon in relief: a dark copy below and right, a light one above and
/// left, then the icon.
fn embossed(out: &mut Vec<Shape>, g: Glyph, c: Pos2, size: f32, ink: Color32, accent: Color32, pose: Pose) {
    paint_glyph_with(out, g, c + vec2(0.6, 1.1), size, shadow(0.85), accent, pose, false);
    paint_glyph_with(out, g, c - vec2(0.5, 0.6), size, light(0.14), accent, pose, false);
    paint_glyph(out, g, c, size, ink, accent, pose);
}

/// [`paint_glyph`]; `effects` says whether its lights (fills, sweeps,
/// rings) are drawn, or the strokes alone.
#[allow(clippy::too_many_arguments)]
fn paint_glyph_with(out: &mut Vec<Shape>, g: Glyph, c: Pos2, size: f32, ink: Color32, accent: Color32, pose: Pose, effects: bool) {
    let pose = if effects { pose } else { Pose { glow: 0.0, sweep: 0.0, ring: 0.0, ..pose } };
    use std::f32::consts::{FRAC_PI_2, PI};
    let h = size / 2.0;
    let s = Stroke::new((size / 11.0).max(1.2), ink);
    let turn = |q: Pos2, about: Pos2, a: f32| {
        let (sn, cs) = a.sin_cos();
        let d = q - about;
        about + vec2(d.x * cs - d.y * sn, d.x * sn + d.y * cs)
    };
    match g {
        Glyph::Play => {
            let (a, b, d) = (pos2(c.x - h * 0.6, c.y - h * 0.85), pos2(c.x + h * 0.85, c.y), pos2(c.x - h * 0.6, c.y + h * 0.85));
            if pose.glow > 0.0 {
                out.push(Shape::convex_polygon(vec![a, b, d], fade(accent, 0.22 * pose.glow), Stroke::NONE));
            }
            out.push(Shape::closed_line(vec![a, b, d], s));
            if pose.sweep > 0.0 {
                // The light: an upright line across the triangle.
                let x = a.x + (b.x - a.x) * pose.sweep;
                let reach = h * 0.85 * (1.0 - (x - a.x) / (b.x - a.x));
                out.push(Shape::line_segment(
                    [pos2(x, c.y - reach), pos2(x, c.y + reach)],
                    Stroke::new(s.width * 1.3, light(0.85 * pose.glow)),
                ));
            }
            if pose.ring > 0.0 {
                out.push(Shape::circle_stroke(
                    c,
                    h * (0.8 + 0.9 * motion::ease_out(pose.ring)),
                    Stroke::new(1.3, fade(accent, 0.7 * (1.0 - pose.ring))),
                ));
            }
        }
        Glyph::Mods => {
            for a in [0.0, FRAC_PI_2] {
                let d = vec2((a + pose.turn).cos(), (a + pose.turn).sin()) * h;
                out.push(Shape::line_segment([c - d, c + d], s));
            }
        }
        Glyph::Runs => {
            let hub = c + vec2(0.0, h * 0.3);
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = PI * (1.0 + i as f32 / 16.0);
                    hub + vec2(a.cos(), a.sin()) * h
                })
                .collect();
            out.push(Shape::line(arc, s));
            let rest = (-0.55f32).atan2(0.5);
            let a = (rest + pose.turn).clamp(-PI, 0.0);
            let len = h * 0.743;
            let tip = hub + vec2(a.cos(), a.sin()) * len;
            if pose.turn != 0.0 && effects {
                out.push(Shape::circle_filled(tip, 1.6, fade(accent, (pose.turn.abs() * 2.0).min(1.0))));
            }
            out.push(Shape::line_segment([hub, tip], s));
        }
        Glyph::Graphics => {
            let screen = Rect::from_center_size(c - vec2(0.0, h * 0.2), vec2(size, size * 0.64));
            if pose.glow > 0.0 {
                out.push(Shape::rect_filled(screen.shrink(1.0), 1.0, fade(accent, 0.38 * pose.glow)));
            }
            if pose.sweep > 0.0 {
                let y = screen.top() + 1.5 + (screen.height() - 3.0) * pose.sweep;
                out.push(Shape::line_segment(
                    [pos2(screen.left() + 1.5, y), pos2(screen.right() - 1.5, y)],
                    Stroke::new(1.2, light(0.9 * (PI * pose.sweep).sin())),
                ));
            }
            out.push(Shape::rect_stroke(screen, 1.5, s, egui::StrokeKind::Middle));
            out.push(Shape::line_segment([pos2(c.x, screen.max.y), pos2(c.x, c.y + h)], s));
            out.push(Shape::line_segment([pos2(c.x - h * 0.45, c.y + h), pos2(c.x + h * 0.45, c.y + h)], s));
        }
        Glyph::Controls => {
            let body = Rect::from_center_size(c, vec2(size * 1.1, size * 0.66));
            let mut pts = Vec::with_capacity(20);
            outline(body, size * 0.3, 4, &mut pts);
            let pts: Vec<Pos2> = pts.into_iter().map(|q| turn(q, c, pose.turn)).collect();
            out.push(Shape::closed_line(pts, s));
            let l = turn(c - vec2(h * 0.5, 0.0), c, pose.turn);
            let (dx, dy) = (turn(c + vec2(h * 0.22, 0.0), c, pose.turn) - c, turn(c + vec2(0.0, h * 0.22), c, pose.turn) - c);
            out.push(Shape::line_segment([l - dx, l + dx], s));
            out.push(Shape::line_segment([l - dy, l + dy], s));
            let button = turn(c + vec2(h * 0.5, 0.0), c, pose.turn);
            if pose.glow > 0.0 {
                out.push(Shape::circle_filled(button, size * 0.07 + 1.5 * pose.glow, fade(accent, pose.glow)));
            }
            out.push(Shape::circle_stroke(button, size * 0.07, s));
        }
        Glyph::Language => {
            out.push(Shape::circle_stroke(c, h, s));
            out.push(Shape::line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s));
            let rest = 0.45f32.asin();
            for (k, alpha) in [(0.0, 1.0), (1.0, pose.glow)] {
                if alpha <= 0.01 {
                    continue;
                }
                let rx = h * (rest + k * FRAC_PI_2 + pose.turn).sin().abs();
                let pts: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / 24.0;
                        c + vec2(a.cos() * rx, a.sin() * h)
                    })
                    .collect();
                let alpha = if effects { alpha } else { alpha.min(1.0) * (k == 0.0) as u8 as f32 };
                out.push(Shape::line(pts, Stroke::new(s.width, fade(ink, alpha))));
            }
        }
        Glyph::Tools => {
            for (i, knob) in [0.3f32, -0.25, 0.1].iter().enumerate() {
                let y = c.y - h * 0.7 + i as f32 * h * 0.7;
                let dir = if i == 1 { -1.0 } else { 1.0 };
                let x = (c.x + (knob + dir * pose.shift) * size).clamp(c.x - h, c.x + h);
                out.push(Shape::line_segment([pos2(c.x - h, y), pos2(c.x + h, y)], s));
                out.push(Shape::line_segment([pos2(x, y - h * 0.22), pos2(x, y + h * 0.22)], s));
            }
        }
        Glyph::About => {
            out.push(Shape::circle_stroke(c, h, s));
            let up = vec2(0.0, pose.shift * size);
            out.push(Shape::line_segment([c - vec2(0.0, h * 0.1) + up, c + vec2(0.0, h * 0.5) + up * 0.4], s));
            out.push(Shape::line_segment([c - vec2(0.0, h * 0.5) + up * 1.3, c - vec2(0.0, h * 0.38) + up * 1.3], s));
        }
    }
}

// ------------------------------------------------------------------- pop ---

/// A picked page's icon pops out of the glass: it grows by up to this
/// share, standing out on its own sides, and settles in this long.
pub const POP_GROW: f32 = 0.28;
pub const POP_SECS: f32 = 0.5;
/// The top of the pop's curve, `(1 - t)³ sin(2.5πt)`, near `t` = 0.147.
const POP_PEAK: f32 = 0.5676;

/// The icon's pop `t` (0 to 1) of the way through: how large it is drawn
/// (1 at rest) and how far out of the glass it stands (0 to 1). It comes
/// out quickly, dips a little under its size on the way back and is
/// exactly at rest at both ends.
pub fn pop(t: f32) -> (f32, f32) {
    if !(t > 0.0 && t < 1.0) {
        return (1.0, 0.0);
    }
    let f = (1.0 - t).powi(3) * (2.5 * std::f32::consts::PI * t).sin() / POP_PEAK;
    (1.0 + POP_GROW * f, f.clamp(0.0, 1.0))
}

/// An icon `out` (0 to 1) of the way out of the glass: at 0 as
/// [`embossed`]; further out its face comes up toward the light, it stands
/// on its own sides (a deep `accent`) and its shadow falls further.
#[allow(clippy::too_many_arguments)]
fn raised(shapes: &mut Vec<Shape>, g: Glyph, c: Pos2, size: f32, ink: Color32, accent: Color32, pose: Pose, out: f32) {
    if out <= 0.01 {
        embossed(shapes, g, c, size, ink, accent, pose);
        return;
    }
    let face = c - vec2(1.2, 2.2) * out;
    paint_glyph_with(shapes, g, c + vec2(0.6, 1.1) + vec2(1.6, 2.8) * out, size, shadow(0.85 - 0.35 * out), accent, pose, false);
    let side = mix(accent, BAY_NIGHT, 0.55);
    const SIDES: usize = 4;
    for k in (1..=SIDES).rev() {
        let at = face + (c - face) * (k as f32 / SIDES as f32);
        paint_glyph_with(shapes, g, at, size, side, accent, pose, false);
    }
    paint_glyph_with(shapes, g, face - vec2(0.5, 0.6), size, light(0.14 + 0.12 * out), accent, pose, false);
    paint_glyph(shapes, g, face, size, ink, accent, pose);
}

// ----------------------------------------------------------------- glint ---

/// The mark's glint: this soon after the pointer comes over the dock (the
/// window having the focus), then at most this often while the player
/// keeps using the window, and never once they have done nothing for this
/// long, so a pointer left still on the dock soon draws nothing.
pub const GLINT_FIRST: f64 = 0.35;
pub const GLINT_EVERY: f64 = 6.0;
pub const GLINT_IDLE: f64 = 5.0;

/// Whether the mark glints: now, at a time to come (a frame is asked for
/// then), or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glint {
    Now,
    At(f64),
    Not,
}

/// The mark's glint at `now`: the pointer came over the dock at
/// `over_since` (none while it is elsewhere), the mark last glinted at
/// `last` and the player last did something (moved, clicked, typed) at
/// `active`. Never without the window's focus, nor while loops may not run
/// (the game runs, Reduce motion), nor once the player is idle.
pub fn glint(now: f64, focused: bool, may_loop: bool, over_since: Option<f64>, last: f64, active: f64) -> Glint {
    let Some(since) = over_since.filter(|_| focused && may_loop) else { return Glint::Not };
    let due = (since + GLINT_FIRST).max(last + GLINT_EVERY);
    let idle_from = active + GLINT_IDLE;
    if due > idle_from || now > idle_from {
        Glint::Not
    } else if due <= now {
        Glint::Now
    } else {
        Glint::At(due)
    }
}

// ---------------------------------------------------------------- vendor ---

/// The card's vendor's own colour. Only a small tint of it shows, on the
/// card's icon ([`card_icon_ink`]): never on a border, where red reads as
/// an error.
pub fn vendor_colour(vendor: u32) -> Color32 {
    match vendor {
        crate::gpu::AMD => Color32::from_rgb(0xED, 0x1C, 0x24),
        crate::gpu::NVIDIA => Color32::from_rgb(0x76, 0xB9, 0x00),
        crate::gpu::INTEL => Color32::from_rgb(0x00, 0x71, 0xC5),
        _ => TIDE,
    }
}

/// The card's icon: secondary ink with a small tint of its vendor's colour.
pub fn card_icon_ink(vendor: u32) -> Color32 {
    mix(TEXT_2, vendor_colour(vendor), 0.3)
}

/// The card's name without its maker (the back of the card names it).
pub fn card_name(name: &str) -> String {
    let name = name.trim();
    for maker in ["AMD ", "NVIDIA ", "Intel(R) ", "Intel "] {
        if let Some(rest) = name.strip_prefix(maker) {
            return rest.trim_start().to_owned();
        }
    }
    name.to_owned()
}

/// The card's words start this far in from its left edge (past its icon)
/// and keep this far from its right one.
pub const CARD_TEXT_LEFT: f32 = 34.0;
pub const CARD_TEXT_RIGHT: f32 = 10.0;

/// The room the card's words have on a card `width` wide.
pub fn card_text_room(width: f32) -> f32 {
    (width - CARD_TEXT_LEFT - CARD_TEXT_RIGHT).max(10.0)
}

/// `text` in one line no wider than `width`, cut with "…" if longer.
pub fn one_line(ctx: &egui::Context, text: String, font: egui::FontId, ink: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat::simple(font, ink));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// A tip for something in the dock, out to the right of the dock (level
/// with it), so that it never covers another of the dock's items.
fn side_tip(response: &Response, right: f32, text: String) {
    let r = response.rect;
    let anchor = Rect::from_min_max(r.min, pos2(right.max(r.right()), r.bottom()));
    let mut tip = egui::containers::Tooltip::for_enabled(response);
    tip.popup = tip
        .popup
        .anchor(egui::PopupAnchor::ParentRect(anchor))
        .align(egui::RectAlign::RIGHT_START)
        .align_alternatives(&[])
        .gap(10.0);
    let words = text.clone();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
    tip.show(|ui| {
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.label(text);
    });
}

// ------------------------------------------------------------ the state ---

/// What the dock keeps between frames (in egui's memory).
#[derive(Clone)]
struct Dock {
    /// The frame it was last drawn in.
    pass: u64,
    indicator: Option<Indicator>,
    /// The row picked last frame.
    picked: Option<usize>,
    /// Which rows the pointer was over last frame.
    hovered: [bool; 8],
    /// Each row's icon movement: when it started and how strong.
    plays: [(f64, f32); 8],
    /// Each row's icon popping out of the glass: when it started.
    pops: [f64; 8],
    /// The ripple from a row's icon when a key picked its page: the row,
    /// when (a click's ripple is its own, from where it was pressed).
    ripple: Option<(usize, f64)>,
    /// The row clicked last, and when.
    clicked: Option<(usize, f64)>,
    /// The row a pick's sparks fly from.
    burst_row: Rect,
    /// The window opened (the captions come in from here).
    opened: Option<f64>,
    /// The glint: since when the pointer is over the dock, when the
    /// player last did something, when it last started.
    over_since: Option<f64>,
    active_at: f64,
    glint_at: f64,
    /// The look switch's thumb (its edges), the look it goes to and when.
    thumb: Option<(Spring, Spring)>,
    look_to: Option<(Look, f64)>,
    /// The newest run seen (ended, number): a newer one has a dot on Runs.
    runs_seen: Option<(u64, u32)>,
    /// The slab's glass, kept for the slab it was built for.
    slab: Option<(Rect, Arc<Mesh>)>,
    /// The mark, without its V and the V alone, for the rect and scale.
    mark: Option<(Rect, f32, Arc<Mesh>, Arc<Mesh>)>,
    /// The tilt this frame and the slab's right edge, for the shade on the
    /// page.
    shade: (f32, Vec2, f32),
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            pass: 0,
            indicator: None,
            picked: None,
            hovered: [false; 8],
            plays: [(f64::NEG_INFINITY, 0.0); 8],
            pops: [f64::NEG_INFINITY; 8],
            ripple: None,
            clicked: None,
            burst_row: Rect::NOTHING,
            opened: None,
            over_since: None,
            active_at: f64::NEG_INFINITY,
            glint_at: f64::NEG_INFINITY,
            thumb: None,
            look_to: None,
            runs_seen: None,
            slab: None,
            mark: None,
            shade: (0.0, Vec2::ZERO, 0.0),
        }
    }
}

fn key() -> Id {
    Id::unique("g-dock")
}

/// The sparks and flash of a page picked (one burst for the whole dock).
fn burst_id() -> Id {
    Id::unique("g-dock-pick")
}

fn glide(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    classic::glide_with(ctx, id, target, secs, motion::spring)
}

/// How far through something that started at `since` and lasts `secs` it
/// is now, or none when it is not under way.
fn running(now: f64, since: f64, secs: f32) -> Option<f32> {
    let t = ((now - since) as f32) / secs;
    (0.0..1.0).contains(&t).then_some(t)
}

/// The caption's entrance `delay` seconds after the window opened, over
/// `secs`, eased; whole with Reduce motion.
pub fn reveal(since_open: f32, delay: f32, secs: f32, reduced: bool) -> f32 {
    if reduced {
        return 1.0;
    }
    motion::ease_out(motion::progress(since_open - delay, secs))
}

/// The glint over the mark lasts this long.
pub const GLINT_SECS: f32 = 0.9;
/// The card turns over in this long.
const FLIP_SECS: f32 = 0.42;
/// The look switch's thumb springs, and the look changes once it is there.
const THUMB: (f32, f32) = (19.0, 0.66);
const LOOK_AFTER: f64 = 0.3;

impl App {
    /// The dock, once a frame (the sidebar's panel is `ui`).
    pub(in crate::ui) fn dock(&mut self, ui: &mut Ui) {
        #[cfg(feature = "preview")]
        let started = std::time::Instant::now();
        let ctx = ui.ctx().clone();
        let now = anim::now(&ctx);
        let reduced = anim::reduced(&ctx);
        let pass = ctx.cumulative_pass_nr();
        let mut d: Dock = ctx.data(|m| m.get_temp(key())).unwrap_or_default();
        let returning = d.pass > 0 && d.pass + 1 < pass;
        let first = d.pass == 0;
        d.pass = pass;
        let side = ui.max_rect();
        let slab = side.shrink(INSET);
        let p = ui.painter().clone();
        let mut busy = false;

        // The pointer, and the tilt it gives.
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let over = pointer.is_some_and(|q| side.contains(q));
        let lean = depth::lean(slab, pointer.filter(|_| over));
        let id = key();
        let lx = glide(&ctx, id.with("lean-x"), lean.x, 0.22);
        let ly = glide(&ctx, id.with("lean-y"), lean.y, 0.22);
        let amount = glide(&ctx, id.with("lean"), if over && !reduced { 1.0 } else { 0.0 }, 0.3);
        let angles = tilt_angles(vec2(lx, ly), amount, reduced);
        let centre = slab.center();
        let moved = |q: Pos2| tilt_point(q, centre, angles, FOCAL) - q;
        d.shade = (slab.right() - 2.0, vec2(lx, ly) * amount, amount);

        // The slab: its shadows, then its glass (kept), then the light
        // over it where the pointer is.
        let away = -vec2(lx, ly) * 3.0 * amount;
        let mut shapes: Vec<Shape> = Vec::with_capacity(64);
        shapes.push(Shape::Rect(
            RectShape::filled(slab.translate(vec2(6.0, 12.0) + away * 2.0), corner(SLAB_R), shadow(0.5)).with_blur_width(36.0),
        ));
        shapes.push(Shape::Rect(
            RectShape::filled(slab.translate(vec2(1.0, 3.0) + away), corner(SLAB_R), shadow(0.42)).with_blur_width(10.0),
        ));
        let glass_mesh = match &d.slab {
            Some((r, m)) if *r == slab => m.clone(),
            _ => {
                let m = Arc::new(slab_mesh(slab));
                d.slab = Some((slab, m.clone()));
                m
            }
        };
        if angles == Vec2::ZERO {
            shapes.push(Shape::Mesh(glass_mesh));
        } else {
            let mut m = (*glass_mesh).clone();
            tilt_mesh(&mut m, centre, angles, FOCAL);
            shapes.push(Shape::mesh(m));
        }
        if amount > 0.01 {
            let at = pos2(
                glide(&ctx, id.with("light-x"), pointer.map_or(centre.x, |q| q.x), 0.12),
                glide(&ctx, id.with("light-y"), pointer.map_or(centre.y, |q| q.y), 0.12),
            );
            // It keeps off the name at the top (its contrast).
            let near_name = ((at.y - slab.top() - 70.0) / 50.0).clamp(0.0, 1.0);
            let mut light_shapes = Vec::with_capacity(1);
            depth::highlight(&mut light_shapes, slab, SLAB_R, at, 170.0, POINTER_LIGHT * amount * near_name);
            for s in light_shapes {
                if let Shape::Mesh(m) = s {
                    let mut m = (*m).clone();
                    tilt_mesh(&mut m, centre, angles, FOCAL);
                    shapes.push(Shape::mesh(m));
                }
            }
        }
        p.extend(std::mem::take(&mut shapes));

        // The mark and the name: where the welcome lands.
        let owned = self.welcome.owns_brand(reduced);
        let mark = Rect::from_center_size(pos2(slab.left() + 28.0, slab.top() + 30.0), vec2(32.0, 32.0));
        self.welcome.slot = Some(mark);
        // The mark glints now and then while the player uses the dock
        // (the window has the focus), never while they leave it be.
        d.over_since = if over { Some(d.over_since.unwrap_or(now)) } else { None };
        let acted = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::Key { .. } | egui::Event::MouseWheel { .. })
            })
        });
        if acted {
            d.active_at = now;
        }
        match glint(now, ctx.input(|i| i.focused), anim::ambient(&ctx), d.over_since, d.glint_at, d.active_at) {
            Glint::Now if !owned => d.glint_at = now,
            Glint::At(due) => ctx.request_repaint_after(std::time::Duration::from_secs_f64((due - now).max(0.0))),
            _ => {}
        }
        let word_font = strong(HEADLINE);
        let vice_w = p.layout_no_wrap("Vice".into(), word_font.clone(), TEXT).size().x;
        let larp_w = p.layout_no_wrap("Larp".into(), word_font.clone(), NEON).size().x;
        let brand = Rect::from_min_max(mark.min - vec2(4.0, 4.0), pos2(mark.right() + 14.0 + vice_w + larp_w, mark.bottom() + 4.0));
        let brand_hover = ui.interact(brand, Id::unique("g-wordmark"), Sense::hover());
        let mark_lean = depth::lean(mark, pointer.filter(|_| brand_hover.hovered()));
        let mx = glide(&ctx, id.with("mark-x"), mark_lean.x, 0.2);
        let my = glide(&ctx, id.with("mark-y"), mark_lean.y, 0.2);
        let mark_amount = glide(&ctx, id.with("mark"), if brand_hover.hovered() && !reduced { 1.0 } else { 0.0 }, 0.25);
        if !owned {
            busy |= self.paint_mark(&p, &mut d, mark, moved(mark.center()), vec2(mx, my) * mark_amount, now);
        }
        let shown = if owned { 0.0 } else { 1.0 };
        let name_at = pos2(mark.right() + 11.0, mark.center().y) + moved(mark.center()) + vec2(mx, my) * mark_amount;
        let vice = p.text(name_at, Align2::LEFT_CENTER, "Vice", word_font.clone(), fade(TEXT, shown));
        p.text(pos2(vice.right(), name_at.y), Align2::LEFT_CENTER, "Larp", word_font, fade(NEON, shown));
        side_tip(&brand_hover, slab.right(), match self.welcome.summary() {
            Some(lines) => format!("ViceLarp, launcher {}\n\n{lines}", crate::VERSION),
            None => format!("ViceLarp, launcher {}", crate::VERSION),
        });

        // The pages, in their groups.
        if d.opened.is_none() && !self.welcome.covering() {
            d.opened = Some(now);
        }
        let since_open = d.opened.map_or(0.0, |o| (now - o) as f32);
        let top = slab.top() + NAV_TOP;
        let (rows, captions) = shell::nav_layout();
        let row_left = slab.left() + 8.0;
        let row_w = slab.width() - 16.0;
        let base = |i: usize| Rect::from_min_size(pos2(row_left, top + rows[i].1), vec2(row_w, SIDEBAR_ROW_H));
        for (c, (caption, y)) in captions.iter().enumerate() {
            let next = rows.iter().map(|r| r.1).find(|r| r > y).unwrap_or(y + 24.0);
            let foot = top + next - 5.0;
            let delay = 0.12 * c as f32;
            let line_t = reveal(since_open, 0.08 + delay, 0.5, reduced);
            let word_t = reveal(since_open, 0.16 + delay, 0.38, reduced);
            // Under the welcome they wait unseen, asking for no frames.
            busy |= d.opened.is_some() && (word_t < 1.0 || line_t < 1.0);
            let at = pos2(row_left + 12.0 - 8.0 * (1.0 - word_t), foot);
            let at = at + moved(at);
            let g = p.layout_no_wrap((*caption).to_owned(), strong(CAPTION), CAPTION_INK);
            let w = g.size().x;
            p.galley(at - vec2(0.0, g.size().y), g, fade(CAPTION_INK, word_t));
            let (x0, x1) = (row_left + 12.0 + w + 8.0, row_left + row_w - 6.0);
            if line_t > 0.0 && x1 > x0 {
                let ly = foot - 6.5;
                let x1 = x0 + (x1 - x0) * line_t;
                let a = pos2(x0, ly) + moved(pos2(x0, ly));
                let b = pos2(x1, ly) + moved(pos2(x1, ly));
                let mut m = Mesh::default();
                m.colored_vertex(a, white(10));
                m.colored_vertex(b, Color32::TRANSPARENT);
                m.colored_vertex(b + vec2(0.0, 1.0), Color32::TRANSPARENT);
                m.colored_vertex(a + vec2(0.0, 1.0), white(10));
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                p.add(Shape::mesh(m));
            }
        }

        let picked = rows.iter().position(|r| r.0 == self.page).unwrap_or(0);
        let responses: [Response; 8] = std::array::from_fn(|i| {
            ui.interact(base(i), Id::unique(("g-nav", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        let hovered = responses.iter().position(Response::hovered);
        let scales: [f32; 8] =
            std::array::from_fn(|i| glide(&ctx, id.with(("mag", i)), magnification(i, hovered, reduced), MAG_SECS));
        let push = push_apart(&scales, SIDEBAR_ROW_H + 2.0);

        // A page picked (a click, a key, Ctrl and its number): the pill
        // goes, and its icon plays stronger with a burst of sparks.
        let indicator = d.indicator.get_or_insert_with(|| Indicator::new(base(picked).top(), SIDEBAR_ROW_H));
        if d.picked != Some(picked) {
            indicator.go(base(picked).top(), now, reduced || d.picked.is_none());
            if d.picked.is_some() && !reduced {
                d.plays[picked] = (now, STRENGTH_PICK);
                d.pops[picked] = now;
                let row = base(picked).translate(vec2(0.0, push[picked]));
                let icon = pos2(row.left() + 20.0, row.center().y);
                fx::burst(&ctx, burst_id(), row, icon + moved(icon), 11.0, TIDE);
                d.burst_row = row;
                // A key picked it: a ripple from its icon (a click's comes
                // from where it was pressed).
                if !d.clicked.is_some_and(|(r, at)| r == picked && now - at < 0.5) {
                    d.ripple = Some((picked, now));
                }
            }
            d.picked = Some(picked);
        }
        let indicator = *indicator;
        busy |= indicator.moving(now);

        // The pill: its trail, its glow (breathing a little once landed),
        // and the glass.
        let (pt, pb) = indicator.at(now);
        let pill_at = |t: f32, b: f32| {
            let stretch = ((b - t) / SIDEBAR_ROW_H - 1.0).max(0.0);
            let w = row_w * (1.0 - 0.05 * stretch.min(1.0));
            let r = Rect::from_min_max(pos2(row_left + (row_w - w) / 2.0, t), pos2(row_left + (row_w + w) / 2.0, b));
            r.translate(vec2(0.0, push[picked]) + moved(r.center()))
        };
        let pill = pill_at(pt, pb);
        for (t, b, a) in indicator.trail(now) {
            if a > 0.01 {
                let g = pill_at(t, b);
                shapes.push(Shape::rect_filled(g, corner(R_CONTROL), fade(TIDE, 0.10 * a)));
            }
        }
        let landed = (now - indicator.settled_at()) as f32;
        let breathing = !indicator.moving(now) && anim::ambient(&ctx) && landed < BREATHS * BREATH;
        let glow = 1.0 + 0.6 * if breathing { breath(landed) } else { 0.0 };
        if breathing {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        // A pick flashes where the pill goes: a bloom of Tide under the row
        // and its face lit, settling to the pill's glow (as a choice, `fx`).
        let flash = fx::flash(&ctx, burst_id());
        let goal = pill_at(base(picked).top(), base(picked).bottom());
        shapes.push(fx::bloom(goal, R_CONTROL, TIDE, flash));
        pill_shapes(&mut shapes, pill, glow);
        shapes.push(fx::flare(goal, R_CONTROL, TIDE, flash));
        p.extend(std::mem::take(&mut shapes));

        let dots = self.tab_dots();
        let wanting = self.trial.wanting();
        let suspects = self.modwatch_finding().map_or(0, |f| f.suspects.len());
        let newest_run = self.settings.runs.iter().map(|r| (r.ended, r.number)).max();
        if d.runs_seen.is_none() || self.page == Page::Runs {
            d.runs_seen = Some(newest_run.unwrap_or((0, 0)));
        }
        let run_unread = newest_run.is_some_and(|n| Some(n) > d.runs_seen);
        let mut go = None;
        for (i, (page, _)) in rows.iter().enumerate() {
            let Some((_, _, name, _)) = PAGES.iter().find(|q| q.0 == *page) else { continue };
            let keys = page_keys(*page);
            let response = &responses[i];
            let selected = i == picked;
            let glyph = Glyph::of(*page);
            let t = touch::touch(ui, response, true, 0.0);
            if response.hovered() && !d.hovered[i] && !reduced && running(now, d.plays[i].0, glyph.secs()).is_none() {
                d.plays[i] = (now, STRENGTH_HOVER);
            }
            d.hovered[i] = response.hovered();
            let s = scales[i] * t.scale;
            // Under the pointer a row rises a little (the picked one stays
            // on its pill).
            let lift = if selected { Vec2::ZERO } else { t.lift };
            let mid = base(i).center() + vec2(0.0, push[i]) + lift;
            let mid = mid + moved(mid);
            let grow = (scales[i] - 1.0) * 20.0;
            let plate = Rect::from_center_size(mid, vec2(row_w + 2.0 * grow, SIDEBAR_ROW_H * s));
            if !selected && t.hover > 0.01 {
                depth::surface_shapes(&mut shapes, plate, R_CONTROL, 0.8 * t.hover, fade(white(7), t.hover), depth::Tilt::NONE);
            }
            p.extend(std::mem::take(&mut shapes));
            // Glass's light on it (`fx`): a spotlight following the pointer, a
            // sheen as the pointer comes in, a ripple from the point pressed
            // (from its icon when a key picked its page).
            let mut live = t.fx;
            if let Some((row, since)) = d.ripple
                && row == i
                && live.ripple.is_none()
            {
                let age = (now - since) as f32;
                if fx::ripple_at(age).is_some() {
                    busy = true;
                    live.ripple = Some((vec2((20.0 + grow) / plate.width().max(1.0), 0.5), age));
                } else {
                    d.ripple = None;
                }
            }
            fx::spot(&p, plate, R_CONTROL, &live, TIDE);

            // The icon, playing its movement.
            let pose = match running(now, d.plays[i].0, anim::secs(&ctx, glyph.secs())) {
                Some(u) => {
                    busy = true;
                    pose(glyph, u, d.plays[i].1)
                }
                None => Pose::REST,
            };
            let nudge = if reduced { 0.0 } else { 2.0 * t.hover };
            let ink = if selected { TEXT } else { mix(TEXT_2, TEXT, t.hover) };
            let icon_ink = if selected { TIDE } else { ink };
            let icon_at = pos2(plate.left() + 20.0 + grow + nudge, plate.center().y);
            // Picked: the icon pops out of the glass and settles.
            let (big, out) = match running(now, d.pops[i], anim::secs(&ctx, POP_SECS)) {
                Some(u) => {
                    busy = true;
                    pop(u)
                }
                None => (1.0, 0.0),
            };
            if selected {
                let lamp = 20.0 + 10.0 * out;
                shapes.push(Shape::Rect(
                    RectShape::filled(Rect::from_center_size(icon_at, vec2(lamp, lamp)), corner(lamp / 2.0), fade(TIDE, 0.30 * glow + 0.3 * out))
                        .with_blur_width(14.0),
                ));
            }
            raised(&mut shapes, glyph, icon_at, 17.0 * s * big, icon_ink, TIDE, pose, out);
            p.extend(std::mem::take(&mut shapes));
            let font = if selected { strong(BODY) } else { body(BODY) };
            let slide = if reduced { 0.0 } else { 4.0 * t.hover };
            let at = pos2(plate.left() + 40.0 + 2.0 * grow + slide, plate.center().y);
            p.text(at + vec2(0.0, 1.0), Align2::LEFT_CENTER, *name, font.clone(), shadow(0.75));
            p.text(at, Align2::LEFT_CENTER, *name, font, ink);

            // Its key, in the row at its right while the pointer (or the
            // keyboard's focus) is on it; what wants a look there to its
            // left: the Mods count, a dot on Runs for a run not seen yet,
            // the page's dot.
            let mut right = plate.right() - 8.0;
            let key_t = glide(&ctx, id.with(("key", i)), if response.hovered() || response.has_focus() { 1.0 } else { 0.0 }, HOVER);
            if key_t > 0.01 {
                let chip = key_chip(&p, pos2(right + 3.0 * (1.0 - key_t), plate.center().y), keys, key_t);
                right = chip.left() - 4.0;
            }
            let mut dot_x = right - 6.0;
            let count = if *page == Page::Mods { wanting.total() + suspects } else { 0 };
            if count > 0 {
                let pop = badge_pop(&ctx, Id::unique(("g-dock-badge", count)));
                busy |= pop < 1.0;
                let badge = badge(&p, pos2(right - 2.0, plate.center().y), count, pop);
                let mut words = wanting.words();
                if suspects > 0 {
                    if !words.is_empty() {
                        words.push_str(" · ");
                    }
                    words.push_str(&match suspects {
                        1 => "1 mod named by Autopilot for mods".to_owned(),
                        n => format!("{n} mods named by Autopilot for mods"),
                    });
                }
                side_tip(&ui.interact(badge, Id::unique("g-mods-badge"), Sense::hover()), slab.right(), words);
                dot_x = badge.left() - 8.0;
            }
            if *page == Page::Runs && run_unread {
                let pop = badge_pop(&ctx, Id::unique("g-dock-runs-dot"));
                busy |= pop < 1.0;
                let c = pos2(right - 6.0, plate.center().y);
                p.circle_filled(c, 7.0 * pop, fade(TIDE, 0.18));
                p.circle_filled(c, 3.5 * pop, TIDE);
                let dot = ui.interact(Rect::from_center_size(c, vec2(16.0, 16.0)), Id::unique("g-runs-dot"), Sense::hover());
                side_tip(&dot, slab.right(), "A new run: its report is on the Runs page".to_owned());
                dot_x = c.x - 14.0;
            }
            tabdots::paint(&p, &ctx, response.id, pos2(dot_x, plate.center().y), dots.of(*page));
            glass::focus_ring(ui, response, plate, R_CONTROL);
            if response.clicked() {
                go = Some(*page);
                d.clicked = Some((i, now));
            }
            if response.has_focus() {
                let step = ui.input(|inp| {
                    (inp.key_pressed(Key::ArrowDown) || inp.key_pressed(Key::ArrowRight)) as i32
                        - (inp.key_pressed(Key::ArrowUp) || inp.key_pressed(Key::ArrowLeft)) as i32
                });
                if step != 0 {
                    let next = (i as i32 + step).rem_euclid(rows.len() as i32) as usize;
                    go = Some(rows[next].0);
                    ui.memory_mut(|m| m.request_focus(Id::unique(("g-nav", next))));
                }
            }
        }
        // A pick's sparks, kept to the slab.
        fx::sparks(&p.with_clip_rect(slab.intersect(p.clip_rect())), &ctx, burst_id(), d.burst_row);

        // The welcome's tip, kept in the room between the pages and the foot.
        let room_top = top + rows.last().map_or(0.0, |r| r.1) + SIDEBAR_ROW_H + 16.0;
        let room_foot = slab.bottom() - 12.0 - if self.card.is_some() { 126.0 } else { 70.0 };
        self.sidebar_tip(ui, Rect::from_min_max(pos2(row_left, room_top), pos2(row_left + row_w, room_foot)));

        // At the foot: the look's switch, and the card over it.
        let foot = slab.bottom() - 12.0;
        let switch_rect = Rect::from_min_max(pos2(row_left, foot - 32.0), pos2(row_left + row_w, foot));
        busy |= self.look_switch(ui, &mut d, switch_rect, moved(switch_rect.center()), now, reduced, returning, first);
        let label = pos2(row_left + 2.0, switch_rect.top() - 8.0);
        p.text(label + moved(label), Align2::LEFT_BOTTOM, "Look", strong(CAPTION), CAPTION_INK);
        if self.card.is_some() {
            let card_rect = Rect::from_min_max(pos2(row_left, switch_rect.top() - 30.0 - 54.0), pos2(row_left + row_w, switch_rect.top() - 30.0));
            busy |= self.gpu_card(ui, card_rect, moved(card_rect.center()), slab.right(), reduced);
        }

        if let Some(page) = go {
            self.go(page, &ctx);
        }
        if busy {
            ctx.request_repaint();
        }
        ctx.data_mut(|m| m.insert_temp(key(), d));

        #[cfg(feature = "preview")]
        {
            static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *ON.get_or_init(|| std::env::var_os("LARPCITY_PREVIEW_FRAMES").is_some()) {
                eprintln!("dock {:.1}", started.elapsed().as_secs_f64() * 1e6);
            }
        }
    }

    /// The mark with depth: its tile in layers behind it (the sides darker),
    /// the scene, the V standing out of it on its own sides, the glint while
    /// it runs ([`glint`]); leaning with `lean` toward the pointer.
    /// Whether it moves.
    #[allow(clippy::too_many_arguments)]
    fn paint_mark(&self, p: &Painter, d: &mut Dock, mark: Rect, shift: Vec2, lean: Vec2, now: f64) -> bool {
        let ppp = p.ctx().pixels_per_point();
        let (scene, v) = match &d.mark {
            Some((r, s, a, b)) if *r == mark && *s == ppp => (a.clone(), b.clone()),
            _ => {
                let without_v = markpaint::Parts { white: 0.0, neon: 0.0, ..markpaint::Parts::WHOLE };
                let only_v = markpaint::Parts { tile: 0.0, ring: 0.0, sun: 0.0, skyline: 0.0, grid: 0.0, palms: 0.0, white: 1.0, neon: 1.0 };
                let a = Arc::new(markpaint::mesh(mark, &without_v, 1.0, ppp));
                let b = Arc::new(markpaint::mesh(mark, &only_v, 1.0, ppp));
                d.mark = Some((mark, ppp, a.clone(), b.clone()));
                (a, b)
            }
        };
        let size = mark.width();
        let face = shift + lean * 1.2;
        // The sides go away from the light (top left) and from the pointer.
        let side = vec2(0.55 - 0.7 * lean.x, 0.8 - 0.7 * lean.y);
        let tile = mark.shrink(art::INSET * size);
        let radius = art::RADIUS * size;
        let ink = Color32::from_rgb(art::INK[0], art::INK[1], art::INK[2]);
        let violet = Color32::from_rgb(art::VIOLET[0], art::VIOLET[1], art::VIOLET[2]);
        let mut out = Vec::with_capacity(12);
        out.push(Shape::Rect(
            RectShape::filled(tile.translate(face + side * 4.0), corner(radius), shadow(0.55)).with_blur_width(7.0),
        ));
        for k in (1..=3).rev() {
            let shade = mix(ink, violet, 0.34 - 0.07 * k as f32);
            out.push(Shape::rect_filled(tile.translate(face + side * k as f32 * 0.85), corner(radius), shade));
        }
        let angles = vec2(lean.x, lean.y) * 0.16;
        let place = |m: &Arc<Mesh>| -> Shape {
            if face == Vec2::ZERO && angles == Vec2::ZERO {
                return Shape::Mesh(m.clone());
            }
            let mut m = (**m).clone();
            tilt_mesh(&mut m, mark.center(), angles, 120.0);
            m.translate(face);
            Shape::mesh(m)
        };
        out.push(place(&scene));
        // The V's own sides, under it.
        let white_side = mix(Color32::from_rgb(art::WHITE_FOOT[0], art::WHITE_FOOT[1], art::WHITE_FOOT[2]), ink, 0.62);
        let neon_side = mix(violet, ink, 0.5);
        for k in (1..=2).rev() {
            let off = face + side * 0.55 * k as f32;
            for (arm, colour) in [(art::NEON_ARM, neon_side), (art::WHITE_ARM, white_side)] {
                let pts: Vec<Pos2> = arm.iter().map(|&(x, y)| mark.min + vec2(x, y) * size + off).collect();
                out.push(Shape::convex_polygon(pts, colour, Stroke::NONE));
            }
        }
        out.push(place(&v));
        let mut moving = false;
        if let Some(u) = running(now, d.glint_at, GLINT_SECS) {
            moving = true;
            let m = markpaint::shine_mesh(mark, motion::ease_in_out(u), 1.0, ppp);
            if !m.is_empty() {
                out.push(place(&Arc::new(m)));
            }
        }
        p.extend(out);
        moving
    }

    /// The look's switch: Glass and Classic in a track, a liquid thumb
    /// under the one picked, stretching as it goes and squashing as it
    /// lands; the look changes once the thumb is there. Whether it moves.
    #[allow(clippy::too_many_arguments)]
    fn look_switch(&mut self, ui: &mut Ui, d: &mut Dock, rect: Rect, shift: Vec2, now: f64, reduced: bool, returning: bool, first: bool) -> bool {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let rect = rect.translate(shift);
        let half = rect.width() / 2.0;
        let slot = |i: usize| Rect::from_min_size(pos2(rect.left() + 2.0 + i as f32 * (half - 2.0), rect.top() + 2.0), vec2(half - 2.0, rect.height() - 4.0));
        let target = match d.look_to {
            Some((Look::Classic, _)) => 1,
            _ => 0,
        };
        let thumb = d.thumb.get_or_insert_with(|| {
            let s = slot(0);
            (Spring::at(s.left(), THUMB.0, THUMB.1), Spring::at(s.right(), THUMB.0, THUMB.1))
        });
        if returning && !reduced && !first {
            // Back from Classic: the thumb comes over from it.
            let s = slot(1);
            thumb.0.snap(s.left());
            thumb.1.snap(s.right());
        }
        let goal = slot(target);
        if reduced {
            thumb.0.snap(goal.left());
            thumb.1.snap(goal.right());
        } else {
            let rightward = goal.left() > thumb.0.value(now);
            let (lead, trail) = if rightward { (&mut thumb.1, &mut thumb.0) } else { (&mut thumb.0, &mut thumb.1) };
            if (lead.target() - if rightward { goal.right() } else { goal.left() }).abs() > f32::EPSILON {
                lead.tune(THUMB.0 * 1.25, THUMB.1, now);
                trail.tune(THUMB.0 * 0.8, 0.85, now);
            }
            thumb.0.aim(goal.left(), now);
            thumb.1.aim(goal.right(), now);
        }
        let (l, r) = (thumb.0.value(now), thumb.1.value(now));
        let moving = thumb.0.moving(now) || thumb.1.moving(now);
        p.rect_filled(rect, corner(rect.height() / 2.0), shadow(0.28));
        let mut track = Vec::with_capacity(1);
        depth::rim(&mut track, rect, rect.height() / 2.0, 0.0, 0.05, 0.0);
        p.extend(track);
        let mut words_hover = [0.0f32; 2];
        let mut picked = None;
        for i in 0..2 {
            let s = slot(i);
            let resp = ui.interact(s, Id::unique(("g-look", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let t = touch::touch(ui, &resp, i != target, 0.0);
            words_hover[i] = t.hover;
            if t.hover > 0.01 && i != target {
                p.rect_filled(s, corner(s.height() / 2.0), white((6.0 * t.hover) as u8));
            }
            if resp.clicked() && i != target {
                picked = Some(i);
            }
            glass::focus_ring(ui, &resp, s, s.height() / 2.0);
        }
        // Under the pointer, the thumb reaches a little toward the other side.
        let other = 1 - target;
        let reach = glide(&ctx, Id::unique("g-look-reach"), if words_hover[other] > 0.5 && !reduced { 1.0 } else { 0.0 }, HOVER);
        let (l, r) = if other == 1 { (l, r + 6.0 * reach) } else { (l - 6.0 * reach, r) };
        let w0 = half - 2.0;
        let w = (r - l).max(4.0);
        let h0 = rect.height() - 4.0;
        let h = (h0 * (w0 / w).sqrt()).clamp(h0 * 0.82, h0 * 1.08);
        let thumb_rect = Rect::from_min_max(pos2(l, rect.center().y - h / 2.0), pos2(r, rect.center().y + h / 2.0));
        depth::surface(&p, thumb_rect, h / 2.0, 1.0, Color32::from_rgb(0x4A, 0x45, 0x63), depth::Tilt::NONE);
        let mut out = Vec::with_capacity(1);
        depth::rim(&mut out, thumb_rect, h / 2.0, 0.2, 0.05, 0.0);
        p.extend(out);
        for (i, words) in ["Glass", "Classic"].iter().enumerate() {
            let s = slot(i);
            let on = i == target;
            let colour = if on { TEXT } else { mix(TEXT_2, TEXT, words_hover[i]) };
            p.text(s.center(), Align2::CENTER_CENTER, *words, strong(13.5), colour);
        }
        if let Some(i) = picked {
            let look = if i == 1 { Look::Classic } else { Look::Glass };
            d.look_to = Some((look, now));
        }
        // The look changes once the thumb is (nearly) there.
        if let Some((look, since)) = d.look_to
            && (reduced || now - since >= LOOK_AFTER)
        {
            d.look_to = None;
            if look != self.settings.look {
                self.settings.look = look;
            }
            if look == Look::Classic {
                // Glass comes back with the thumb on Glass's side.
                let s = slot(0);
                thumb.0.snap(s.left());
                thumb.1.snap(s.right());
            }
        }
        moving || d.look_to.is_some() || reach > 0.0 && reach < 1.0
    }

    /// The card at the foot: neutral glass with a lit rim, its name without
    /// its maker (cut with "…" if it is too long; the tip beside the dock
    /// has it whole); under the pointer it turns over to the driver and the
    /// refresh rate. Whether it moves.
    fn gpu_card(&self, ui: &mut Ui, rect: Rect, shift: Vec2, dock_right: f32, reduced: bool) -> bool {
        let Some(card) = &self.card else { return false };
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let resp = ui.interact(rect, Id::unique("g-card"), Sense::hover());
        let flip = classic::glide_with(&ctx, Id::unique("g-card-flip"), if resp.hovered() { 1.0 } else { 0.0 }, FLIP_SECS, motion::ease_in_out);
        let flip = if reduced { if resp.hovered() { 1.0 } else { 0.0 } } else { flip };
        let angle = std::f32::consts::PI * flip;
        let squash = angle.cos().abs().max(0.04);
        let narrow = 1.0 - 0.06 * angle.sin();
        let r = Rect::from_center_size(rect.center() + shift, vec2(rect.width() * narrow, rect.height() * squash));
        // Neutral glass with a lit rim (brighter, a touch of the accent,
        // under the pointer); the vendor shows only as a tint on the icon.
        let mut out = Vec::with_capacity(6);
        let level = if resp.hovered() { 1.5 } else { 1.0 };
        depth::surface_shapes(&mut out, r, 12.0, level, shadow(0.22), depth::Tilt::NONE);
        let lit = if resp.hovered() { 1.0 } else { 0.0 };
        let edge = r;
        out.push(Shape::mesh(edge_band(r, 12.0, 1.2, |q| {
            let u = ((q.y - edge.top()) / edge.height().max(1.0)).clamp(0.0, 1.0);
            mix(white((34.0 - 24.0 * u) as u8), fade(TIDE, 0.35 - 0.25 * u), 0.5 * lit)
        })));
        p.extend(out);
        // The words: the face on show, fading as it turns edge on, each
        // line cut with "…" at the card's inner width.
        let words = smooth((squash - 0.25) / 0.6);
        let back = flip > 0.5;
        let clip = p.with_clip_rect(r.intersect(p.clip_rect()));
        let x = r.left() + CARD_TEXT_LEFT;
        let room = card_text_room(r.width());
        let (top, foot) = if !back {
            let mut detail = vec![format!("{} GB", (card.vram_mb + 512) / 1024)];
            if let Some(hz) = self.refresh_hz {
                detail.push(format!("{hz} Hz"));
            }
            (card_name(&card.name), detail.join(" · "))
        } else {
            let driver = card.driver_text().map_or_else(|| "Driver not reported".to_owned(), |v| format!("Driver {v}"));
            let hz = self.refresh_hz.map_or_else(|| "Refresh rate not reported".to_owned(), |hz| format!("{hz} Hz display · {}", card.vendor_name()));
            (driver, hz)
        };
        let icon = if back { classic::Icon::Display } else { classic::Icon::Chip };
        classic::paint_icon(&clip, icon, pos2(r.left() + 18.0, r.center().y), 15.0, fade(card_icon_ink(card.vendor), words));
        let a = one_line(&ctx, top, strong(FOOTNOTE), fade(TEXT, words), room);
        let b = one_line(&ctx, foot, body(CAPTION), fade(TEXT_2, words), room);
        let gap = 2.0;
        let y = r.center().y - (a.size().y + gap + b.size().y) / 2.0;
        let b_at = pos2(x, y + a.size().y + gap);
        clip.galley(pos2(x, y), a, TEXT);
        clip.galley(b_at, b, TEXT_2);
        // Its full name (and memory) in a tip out to the dock's right.
        let mut tip = card.name.clone();
        tip.push_str(&format!("\n{:.1} GB of its own memory", card.vram_mb as f64 / 1024.0));
        if let Some(g) = card.amd_generation() {
            tip.push_str(&format!(" · {g}"));
        }
        side_tip(&resp, dock_right, tip);
        flip > 0.0 && flip < 1.0
    }
}

/// The picked page's pill: a glowing glass capsule lit from inside by a
/// small Tide lamp at its left end, its light falling across it; lighter at
/// the top, a bright top edge and a darker foot. `glow` 1 at rest (more
/// while it breathes).
fn pill_shapes(out: &mut Vec<Shape>, pill: Rect, glow: f32) {
    fx::halo(out, pill, R_CONTROL, TIDE, 0.4 * glow);
    depth::shadow(out, pill, R_CONTROL, &elevation(1.5), Vec2::ZERO);
    let (top, h) = (pill.top(), pill.height().max(1.0));
    out.push(Shape::mesh(rounded_fill(pill, R_CONTROL, &[top + h * 0.45], |y| {
        let u = ((y - top) / h).clamp(0.0, 1.0);
        mix(fade(mix(TIDE, Color32::WHITE, 0.2), 0.34), fade(TIDE, 0.13), u)
    })));
    let lamp = Rect::from_center_size(pos2(pill.left() + 5.5, pill.center().y), vec2(3.0, (pill.height() * 0.46).max(6.0)));
    depth::highlight(out, pill, R_CONTROL, lamp.center() + vec2(8.0, 0.0), pill.width() * 0.75, 0.13 * glow);
    out.push(Shape::Rect(
        RectShape::filled(lamp.expand(2.0), corner(3.0), fade(TIDE, (0.75 * glow).min(1.0))).with_blur_width(10.0),
    ));
    out.push(Shape::rect_filled(lamp, corner(1.5), mix(TIDE, Color32::WHITE, 0.55)));
    depth::rim(out, pill, R_CONTROL, 0.40, 0.08, 0.22);
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A row's key ("Ctrl+4") in a small dark capsule, its right edge at
/// `right_center`, at `shown` (0 to 1) of its opacity. Gives its rect.
fn key_chip(p: &Painter, right_center: Pos2, keys: &str, shown: f32) -> Rect {
    let g = p.layout_no_wrap(keys.to_owned(), strong(CAPTION - 1.0), TEXT_2);
    let w = g.size().x + 12.0;
    let rect = Rect::from_min_size(pos2(right_center.x - w, right_center.y - 9.0), vec2(w, 18.0));
    p.rect_filled(rect, corner(6.0), fade(shadow(0.45), shown));
    p.rect_stroke(rect, corner(6.0), Stroke::new(1.0, fade(white(12), shown)), egui::StrokeKind::Inside);
    p.galley(rect.center() - g.size() / 2.0, g, fade(TEXT_2, shown));
    rect
}

/// A badge's pop as it comes on show: from small, a little past its size
/// and back; whole with Reduce motion.
fn badge_pop(ctx: &egui::Context, id: Id) -> f32 {
    let since = anim::shown_since(ctx, id);
    let t = motion::progress((anim::now(ctx) - since) as f32, anim::secs(ctx, 0.38));
    motion::lerp(0.4, 1.0, motion::overshoot(t))
}

/// A count in a Tide pill, its right edge at `right_center`, at `scale` of
/// its size. Gives its rect (at full size).
fn badge(p: &Painter, right_center: Pos2, count: usize, scale: f32) -> Rect {
    let words = if count > 99 { "99+".to_owned() } else { count.to_string() };
    let g = p.layout_no_wrap(words, strong(CAPTION - 0.5), TIDE);
    let w = (g.size().x + 12.0).max(20.0);
    let rect = Rect::from_min_size(pos2(right_center.x - w, right_center.y - 9.0), vec2(w, 18.0));
    let shown = Rect::from_center_size(rect.center(), rect.size() * scale);
    p.rect_filled(shown, pill(18.0 * scale), fade(TIDE, 0.18));
    p.rect_stroke(shown, pill(18.0 * scale), Stroke::new(1.0, fade(TIDE, 0.30)), egui::StrokeKind::Inside);
    let words = ((scale - 0.7) / 0.3).clamp(0.0, 1.0);
    p.galley(rect.center() - g.size() / 2.0, g, fade(TIDE, words));
    rect
}

/// The dock's long shadow on the page beside it: painted over the page and
/// the bar at its foot, after them, strongest at the dock's edge.
pub fn cast_shadow(ui: &Ui) {
    let ctx = ui.ctx();
    let Some(d) = ctx.data(|m| m.get_temp::<Dock>(key())) else { return };
    let (edge, lean, amount) = d.shade;
    let window = ctx.content_rect();
    let reach = 64.0 - 8.0 * lean.x * amount;
    let top = window.top() + 22.0 - 4.0 * lean.y;
    let mut m = Mesh::default();
    const STEPS: usize = 5;
    for k in 0..=STEPS {
        let u = k as f32 / STEPS as f32;
        let x = edge + reach * u;
        let c = shadow(0.42 * (1.0 - u) * (1.0 - u));
        m.colored_vertex(pos2(x, top), c);
        m.colored_vertex(pos2(x, window.bottom()), c);
    }
    for k in 0..STEPS as u32 {
        let o = 2 * k;
        m.add_triangle(o, o + 1, o + 2);
        m.add_triangle(o + 1, o + 3, o + 2);
    }
    ui.painter().add(Shape::mesh(m));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_lands_exactly_on_its_target_and_overshoots_a_little() {
        let mut s = Spring::at(0.0, LEAD.0, LEAD.1);
        s.aim(100.0, 10.0);
        assert_eq!(s.value(10.0), 0.0);
        let mut peak = 0.0f32;
        for k in 0..400 {
            let v = s.value(10.0 + k as f64 / 240.0);
            assert!(v.is_finite());
            peak = peak.max(v);
        }
        assert!(peak > 100.0, "it lands past the target: {peak}");
        assert!(peak < 106.0, "by a little: {peak}");
        let done = 10.0 + f64::from(s.settles_after());
        assert_eq!(s.value(done), 100.0);
        assert_eq!(s.velocity(done), 0.0);
        assert!(!s.moving(done) && s.moving(10.1));
        assert!(s.settles_after() < 1.0, "{}", s.settles_after());
        // Aimed again on the way: it goes on from where it is, no jump.
        let mut s = Spring::at(0.0, LEAD.0, LEAD.1);
        s.aim(100.0, 0.0);
        let x = s.value(0.1);
        s.aim(-50.0, 0.1);
        assert!((s.value(0.1) - x).abs() < 1e-3);
        assert_eq!(s.value(5.0), -50.0);
    }

    #[test]
    fn the_pill_stretches_toward_the_pick_within_bounds_and_settles_on_the_row() {
        let h = SIDEBAR_ROW_H;
        for (from, to) in [(0.0, 38.0), (0.0, 400.0), (400.0, 0.0), (120.0, 158.0), (300.0, 76.0)] {
            let mut ind = Indicator::new(from, h);
            ind.go(to, 1.0, false);
            let mut stretched = false;
            let mut over = 0.0f32;
            for k in 0..600 {
                let now = 1.0 + k as f64 / 300.0;
                let (t, b) = ind.at(now);
                let len = b - t;
                assert!(len <= h * (1.0 + STRETCH_MAX) + 1e-3 && len >= h * SQUASH_MIN - 1e-3, "{from}->{to} at {now}: {len}");
                stretched |= len > h + 2.0;
                let past = if to > from { (t - to).max(b - (to + h)) } else { (to - t).max(to + h - b) };
                over = over.max(past);
            }
            assert!(stretched, "{from}->{to} stretches on the way");
            // A small overshoot: under 6% of the way, never more than 16 pt.
            assert!(over <= (to - from).abs() * 0.06 + 0.5 && over <= 16.0, "{from}->{to}: {over}");
            let end = ind.settled_at() + 0.001;
            assert_eq!(ind.at(end), (to, to + h));
            assert!(!ind.moving(end));
            assert!(ind.trail(end).iter().all(|g| g.2 == 0.0));
        }
        // Reduce motion: there at once, no trail.
        let mut ind = Indicator::new(0.0, h);
        ind.go(200.0, 3.0, true);
        assert_eq!(ind.at(3.0), (200.0, 200.0 + h));
        assert!(!ind.moving(3.0));
        assert!(ind.trail(3.0).iter().all(|g| g.2 == 0.0));
        assert_eq!(bounded(10.0, 5.0, 36.0), bounded(5.0, 10.0, 36.0));
    }

    #[test]
    fn the_glow_breathes_twice_after_landing_then_is_still() {
        assert_eq!(breath(-0.1), 0.0);
        assert_eq!(breath(0.0), 0.0);
        assert!((breath(BREATH / 2.0) - 1.0).abs() < 1e-4);
        assert!(breath(BREATH * 1.5) > 0.99);
        assert_eq!(breath(BREATHS * BREATH), 0.0);
        assert_eq!(breath(100.0), 0.0);
    }

    #[test]
    fn the_row_under_the_pointer_grows_and_its_neighbours_a_little() {
        assert_eq!(magnification(3, Some(3), false), MAG_HOVER);
        assert_eq!(magnification(2, Some(3), false), MAG_NEAR);
        assert_eq!(magnification(4, Some(3), false), MAG_NEAR);
        assert_eq!(magnification(5, Some(3), false), 1.0);
        assert_eq!(magnification(0, None, false), 1.0);
        assert_eq!(magnification(3, Some(3), true), 1.0);
        assert!((MAG_HOVER - 1.08).abs() < 1e-6 && (MAG_NEAR - 1.03).abs() < 1e-6);
        // The rows part about the grown one, which stays put.
        let pitch = SIDEBAR_ROW_H + 2.0;
        let scales: [f32; 8] = std::array::from_fn(|i| magnification(i, Some(4), false));
        let push = push_apart(&scales, pitch);
        assert!(push[4].abs() < 0.5, "{push:?}");
        assert!(push[0] < 0.0 && push[7] > 0.0);
        assert!(push.windows(2).all(|w| w[0] <= w[1]));
        let total: f32 = scales.iter().map(|s| (s - 1.0) * pitch).sum();
        assert!(push.iter().all(|p| p.abs() <= total));
        assert_eq!(push_apart(&[1.0; 8], pitch), [0.0; 8]);
    }

    #[test]
    fn the_tilt_is_a_degree_or_two_and_moves_the_slab_a_few_points() {
        let slab = Rect::from_min_size(pos2(8.0, 8.0), vec2(216.0, 900.0));
        let c = slab.center();
        for lean in [vec2(1.0, 1.0), vec2(-1.0, 0.3), vec2(9.0, -9.0), vec2(f32::NAN, 0.0)] {
            let a = tilt_angles(lean, 1.0, false);
            assert!(a.x.abs().to_degrees() <= 2.0 && a.y.abs().to_degrees() <= 2.0, "{a:?}");
            for q in [slab.left_top(), slab.right_top(), slab.left_bottom(), slab.right_bottom(), c] {
                let moved = tilt_point(q, c, a, FOCAL);
                assert!(moved.distance(q) <= 8.0, "{q:?} -> {moved:?}");
            }
        }
        assert!((MAX_TILT_DEG - 1.5).abs() < 1e-6);
        // The side toward the pointer comes nearer: it grows.
        let a = tilt_angles(vec2(1.0, 0.0), 1.0, false);
        let right = tilt_point(slab.right_top(), c, a, FOCAL);
        let left = tilt_point(slab.left_top(), c, a, FOCAL);
        assert!((right.y - c.y).abs() > (left.y - c.y).abs());
        assert_eq!(tilt_angles(vec2(1.0, 1.0), 0.0, false), Vec2::ZERO);
        assert_eq!(tilt_point(slab.left_top(), c, Vec2::ZERO, FOCAL), slab.left_top());
    }

    #[test]
    fn every_icon_movement_starts_and_ends_at_rest() {
        for g in Glyph::ALL {
            for strength in [STRENGTH_HOVER, STRENGTH_PICK] {
                assert_eq!(pose(g, 0.0, strength), Pose::REST, "{g:?}");
                assert_eq!(pose(g, 1.0, strength), Pose::REST, "{g:?}");
                assert_eq!(pose(g, 1.7, strength), Pose::REST, "{g:?}");
                assert_eq!(pose(g, f32::NAN, strength), Pose::REST, "{g:?}");
                // Close to the end it is nearly at rest (no jump as it stops);
                // a plus a quarter turned is the plus at rest.
                let late = pose(g, 0.995, strength);
                let turn = if g == Glyph::Mods { late.turn - std::f32::consts::FRAC_PI_2 } else { late.turn };
                let turn = if g == Glyph::Language { late.turn - std::f32::consts::PI } else { turn };
                assert!(turn.abs() < 0.03 && late.shift.abs() < 0.01 && late.glow < 0.06 && late.ring <= 1.0, "{g:?} {late:?}");
                // And it moves at all somewhere along the way.
                let moves = (1..20).any(|k| pose(g, k as f32 / 20.0, strength) != Pose::REST);
                assert!(moves, "{g:?}");
            }
            let s = g.secs();
            assert!((0.3..=0.6).contains(&s), "{g:?}: {s}");
        }
        // A pick plays the same movement, stronger.
        let hover = pose(Glyph::Runs, 0.2, STRENGTH_HOVER).turn.abs();
        let pick = pose(Glyph::Runs, 0.2, STRENGTH_PICK).turn.abs();
        assert!(pick > hover);
    }

    #[test]
    fn a_picked_icon_pops_out_and_settles_exactly() {
        assert_eq!(pop(0.0), (1.0, 0.0));
        assert_eq!(pop(1.0), (1.0, 0.0));
        assert_eq!(pop(3.0), (1.0, 0.0));
        assert_eq!(pop(f32::NAN), (1.0, 0.0));
        let (mut top, mut low, mut out) = (1.0f32, 1.0f32, 0.0f32);
        for k in 1..400 {
            let (s, o) = pop(k as f32 / 400.0);
            assert!(s.is_finite() && (0.0..=1.0).contains(&o), "{k}: {s} {o}");
            top = top.max(s);
            low = low.min(s);
            out = out.max(o);
        }
        assert!((1.26..=1.29).contains(&top), "{top}");
        assert!(low < 1.0 && low > 0.95, "a small dip: {low}");
        assert!(out > 0.99);
        // Out early (a pop), back in later, nearly at rest just before the end.
        assert!(pop(0.15).0 > 1.25 && pop(0.15).1 > 0.95);
        assert_eq!(pop(0.6).1, 0.0);
        assert!((pop(0.98).0 - 1.0).abs() < 0.01);
        assert!((0.3..=0.6).contains(&POP_SECS));
    }

    #[test]
    fn the_mark_glints_only_while_the_player_uses_the_dock() {
        let never = f64::NEG_INFINITY;
        // The pointer came over the dock at 10 s, moving: a glint soon after.
        assert_eq!(glint(10.0, true, true, Some(10.0), never, 10.0), Glint::At(10.0 + GLINT_FIRST));
        assert_eq!(glint(10.5, true, true, Some(10.0), never, 10.4), Glint::Now);
        // Not again for a while, and only if the player is still at it.
        assert_eq!(glint(11.0, true, true, Some(10.0), 10.5, 11.0), Glint::Not);
        assert_eq!(glint(12.0, true, true, Some(10.0), 10.5, 12.0), Glint::At(10.5 + GLINT_EVERY));
        assert_eq!(glint(16.5, true, true, Some(10.0), 10.5, 16.4), Glint::Now);
        // Idle (nothing done for a while): never, the pointer on the dock or not.
        assert_eq!(glint(30.0, true, true, Some(10.0), 16.5, 20.0), Glint::Not);
        assert_eq!(glint(10.5, true, true, Some(10.0), never, never), Glint::Not);
        // Nor off the dock, without the window's focus, or while loops may
        // not run (the game runs, Reduce motion).
        assert_eq!(glint(10.5, true, true, None, never, 10.4), Glint::Not);
        assert_eq!(glint(10.5, false, true, Some(10.0), never, 10.4), Glint::Not);
        assert_eq!(glint(10.5, true, false, Some(10.0), never, 10.4), Glint::Not);
        // A still pointer gets one more glint at most, then the dock is quiet.
        const { assert!(GLINT_IDLE < GLINT_EVERY) };
    }

    #[test]
    fn reduce_motion_turns_the_movement_off() {
        assert_eq!(magnification(2, Some(2), true), 1.0);
        assert_eq!(tilt_angles(vec2(1.0, -1.0), 1.0, true), Vec2::ZERO);
        let mut ind = Indicator::new(0.0, 36.0);
        ind.go(300.0, 0.0, true);
        assert!(!ind.moving(0.0) && ind.at(0.0) == (300.0, 336.0));
        assert_eq!(reveal(0.0, 0.3, 0.4, true), 1.0);
        assert!(reveal(0.0, 0.3, 0.4, false) < 1.0);
        assert_eq!(reveal(5.0, 0.3, 0.4, false), 1.0);
    }

    #[test]
    fn ctrl_and_a_number_opens_the_nth_page_down_the_dock() {
        use super::super::super::{key_order, page_keys_in};
        // Glass: the sidebar's order, top to bottom, is the keys' order, and
        // each row's chip names the key that opens it.
        let (rows, _) = shell::nav_layout();
        assert_eq!(key_order(true), rows.map(|r| r.0));
        for (i, (page, _)) in rows.iter().enumerate() {
            assert_eq!(page_keys_in(*page, true), format!("Ctrl+{}", i + 1));
        }
        assert!(
            key_order(true)
                == [Page::Play, Page::Mods, Page::Runs, Page::Graphics, Page::Controls, Page::Language, Page::Tools, Page::About]
        );
        assert_eq!(page_keys_in(Page::Graphics, true), "Ctrl+4");
        assert_eq!(page_keys_in(Page::Language, true), "Ctrl+6");
        assert_eq!(page_keys_in(Page::Tools, true), "Ctrl+7");
        // Classic: its tabs' order, which its tooltips already name.
        for (i, (page, _, _, keys)) in PAGES.iter().enumerate() {
            assert_eq!(key_order(false)[i], *page);
            assert_eq!(page_keys_in(*page, false), *keys);
        }
    }

    #[test]
    fn the_card_takes_its_vendors_colour() {
        assert_eq!(vendor_colour(crate::gpu::AMD), Color32::from_rgb(0xED, 0x1C, 0x24));
        assert_eq!(vendor_colour(crate::gpu::NVIDIA), Color32::from_rgb(0x76, 0xB9, 0x00));
        assert_eq!(vendor_colour(crate::gpu::INTEL), Color32::from_rgb(0x00, 0x71, 0xC5));
        assert_eq!(vendor_colour(0x1234), TIDE);
        // Red, green and blue: each its own.
        let amd = vendor_colour(crate::gpu::AMD);
        assert!(amd.r() > amd.g() && amd.r() > amd.b());
        let nv = vendor_colour(crate::gpu::NVIDIA);
        assert!(nv.g() > nv.r() && nv.g() > nv.b());
        let intel = vendor_colour(crate::gpu::INTEL);
        assert!(intel.b() > intel.r() && intel.b() > intel.g());
        // It shows only as a tint on the icon: AMD's red is not the card's
        // colour (red reads as an error), the icon stays mostly grey ink.
        let icon = card_icon_ink(crate::gpu::AMD);
        assert!(i32::from(icon.r()) - i32::from(icon.g()) < 100, "{icon:?}");
        assert_ne!(icon, card_icon_ink(crate::gpu::NVIDIA));
        assert_ne!(icon, ALERT);
    }

    #[test]
    fn the_cards_name_drops_its_maker_and_is_cut_to_the_card() {
        assert_eq!(card_name("AMD Radeon RX 9070 XT"), "Radeon RX 9070 XT");
        assert_eq!(card_name("NVIDIA GeForce RTX 5090 D Laptop GPU"), "GeForce RTX 5090 D Laptop GPU");
        assert_eq!(card_name("Intel(R) Arc(TM) A770 Graphics"), "Arc(TM) A770 Graphics");
        assert_eq!(card_name("  Some Card  "), "Some Card");
        assert_eq!(card_name("AMD"), "AMD");
        // The words have the card less its icon and margins.
        assert_eq!(card_text_room(200.0), 200.0 - CARD_TEXT_LEFT - CARD_TEXT_RIGHT);
        assert!(card_text_room(0.0) > 0.0);
        // A long name at every text size and display scale: one line, no
        // wider than the room, cut with "…"; a short one whole.
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::super::theme::classic_fonts());
        for ppp in [1.0, 1.25, 1.3, 1.5] {
            ctx.set_pixels_per_point(ppp);
            let mut out = Vec::new();
            let mut pass = ctx.run_pass(egui::RawInput::default(), |ctx| {
                let room = card_text_room(200.0);
                for name in ["NVIDIA GeForce RTX 5090 D Laptop GPU", "AMD Radeon RX 9070 XT"] {
                    let g = one_line(ctx, card_name(name), strong(FOOTNOTE), TEXT, room);
                    let shown: String = g.rows.iter().map(|r| r.text()).collect();
                    out.push((name, g.rows.len(), g.size().x, shown, room));
                }
            });
            pass.textures_delta.clear();
            let (_, rows, w, text, room) = &out[0];
            assert_eq!(*rows, 1, "{ppp}: {text}");
            assert!(*w <= room + 0.5, "{ppp}: {w} > {room}: {text}");
            assert!(text.ends_with('…') && text.starts_with("GeForce"), "{ppp}: {text}");
            let (_, rows, w, text, room) = &out[1];
            assert_eq!((*rows, text.as_str()), (1, "Radeon RX 9070 XT"), "{ppp}");
            assert!(*w <= *room);
        }
    }

    #[test]
    fn text_on_the_translucent_dock_keeps_its_contrast_whatever_shows_through() {
        // The rows and captions (the first caption is over 100 pt down):
        // through the glass the night, bright night scenes, or the worst,
        // white; lit by the top's light where they are and the pointer's.
        for behind in [BAY_NIGHT, SODIUM, TIDE, Color32::WHITE] {
            for dy in [100.0, 160.0, 300.0, 800.0] {
                for pointer in [0.0, POINTER_LIGHT] {
                    let bg = lit(glass_at(behind, dy), pointer);
                    for (ink, name) in [(TEXT, "text"), (TEXT_2, "secondary"), (CAPTION_INK, "caption")] {
                        let c = contrast(ink, bg);
                        assert!(c >= 4.5, "{name} over {behind:?} {dy} pt down, pointer {pointer}: {c:.2}");
                    }
                }
            }
        }
        // The name at the top (the pointer's light keeps off it: a quarter
        // at most reaches it): "Vice" over anything, "Larp" in Neon over the
        // night and a bright night sky.
        let violet = Color32::from_rgb(art::VIOLET[0], art::VIOLET[1], art::VIOLET[2]);
        for dy in [16.0, 30.0, 44.0] {
            for behind in [BAY_NIGHT, violet, Color32::WHITE] {
                let c = contrast(TEXT, lit(glass_at(behind, dy), POINTER_LIGHT / 4.0));
                assert!(c >= 4.5, "Vice over {behind:?}: {c:.2}");
            }
            for behind in [BAY_NIGHT, violet] {
                let c = contrast(NEON, lit(glass_at(behind, dy), POINTER_LIGHT / 4.0));
                assert!(c >= 4.5, "Larp over {behind:?}: {c:.2}");
            }
        }
        // The glass lets something through, but only a little.
        const { assert!(SLAB_ALPHA < 1.0 && SLAB_ALPHA >= 0.85) };
        assert_ne!(glass_at(Color32::WHITE, 400.0), glass_at(Color32::BLACK, 400.0));
        assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
        // Lit from the top: lighter there than lower down.
        assert!(glass_at(BAY_NIGHT, 0.0).g() > glass_at(BAY_NIGHT, 400.0).g());
    }

    #[test]
    fn the_slab_is_one_valid_mesh_inside_the_slab() {
        let slab = Rect::from_min_size(pos2(8.0, 8.0), vec2(216.0, 840.0));
        let m = slab_mesh(slab);
        assert!(m.is_valid() && !m.is_empty());
        let with_side = slab.union(slab.translate(THICK));
        assert!(with_side.expand(0.01).contains_rect(m.calc_bounds()), "{:?}", m.calc_bounds());
        // It fits the inset it floats in.
        const { assert!(THICK.x < INSET && THICK.y < INSET) };
        // Lit from the top: lighter near the top than in the middle.
        assert!(glass_at(BAY_NIGHT, 30.0).r() >= glass_at(BAY_NIGHT, slab.height() / 2.0).r());
        // Small and kept: a few hundred points.
        assert!(m.vertices.len() < 900, "{}", m.vertices.len());
    }
}
