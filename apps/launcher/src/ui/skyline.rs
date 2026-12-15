//! The living skyline (`crate::skyline_scene`) drawn: the Play page's hero
//! and the welcome's opening shot, all of it shapes made in code. Each
//! layer is built into a mesh once (again only when the hero's size
//! changes); a frame then only moves a layer's mesh when the pointer, the
//! welcome or the page's first two seconds move it, and at rest draws the
//! meshes as they are and asks for no frame at all.
//!
//! The rounded corners are kept without clipping a mesh: the sky and the
//! water behind are one rounded shape, nothing that moves is drawn in the
//! corners' rows, and the promenade in front is tall enough to cover the
//! bottom ones whichever way it is moved.

use std::sync::Arc;

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Vec2, pos2, vec2};
use crate::skyline_scene::{self as scene, FAR, FRONT, Hue, LAYERS, MID, NEAR, Roof, SKY, Scene};

/// The hero's corner radius, and its height on the Play page.
pub const RADIUS: f32 = 22.0;
pub const HEIGHT: f32 = 320.0;

// The Glass palette (the design brief's tokens), kept here until the
// theme carries them.
const BAY_NIGHT: Color32 = Color32::from_rgb(0x0D, 0x0A, 0x1C);
const SODIUM: Color32 = Color32::from_rgb(0xFF, 0xB5, 0x47);
const NEON: Color32 = Color32::from_rgb(0xFF, 0x3E, 0xA5);
const TIDE: Color32 = Color32::from_rgb(0x3E, 0xC7, 0xF2);

/// The sky from the top down to the water line, then the water down to
/// the promenade: (share of the height, colour).
const SKY_STOPS: [(f32, [u8; 3]); 6] = [
    (-0.9, [0x08, 0x06, 0x14]),
    (0.0, [0x0D, 0x0A, 0x1C]),
    (0.28, [0x17, 0x0F, 0x33]),
    (0.47, [0x2A, 0x14, 0x4C]),
    (0.58, [0x4C, 0x1C, 0x60]),
    (scene::HORIZON, [0x8E, 0x34, 0x6C]),
];
const SEA_STOPS: [(f32, [u8; 3]); 4] = [
    (scene::HORIZON, [0x3A, 0x16, 0x4E]),
    (scene::HORIZON + 0.06, [0x1F, 0x0F, 0x37]),
    (0.86, [0x10, 0x0A, 0x22]),
    (0.93, [0x08, 0x06, 0x10]),
];
/// The promenade, and the palms on it.
const GROUND: Color32 = Color32::from_rgb(0x08, 0x06, 0x10);
const PALM: Color32 = Color32::from_rgb(0x07, 0x05, 0x0E);
/// Each layer's towers, at their tops and at the water line (hazier).
const TOWER: [([u8; 3], [u8; 3]); LAYERS] = [
    ([0; 3], [0; 3]),
    ([0x36, 0x19, 0x55], [0x58, 0x25, 0x6C]),
    ([0x18, 0x0E, 0x2E], [0x26, 0x13, 0x3F]),
    ([0x0F, 0x09, 0x1F], [0x15, 0x0C, 0x29]),
    ([0; 3], [0; 3]),
];

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn lerp_colour(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// Light that adds to what is under it (premultiplied with no alpha).
fn additive(c: Color32, level: f32) -> Color32 {
    let l = level.clamp(0.0, 1.0);
    let ch = |v: u8| (f32::from(v) * l).round() as u8;
    Color32::from_rgba_premultiplied(ch(c.r()), ch(c.g()), ch(c.b()), 0)
}

/// `c` at `alpha` (premultiplied).
fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

fn gradient(stops: &[(f32, [u8; 3])], y: f32) -> Color32 {
    let first = stops[0];
    if y <= first.0 {
        return rgb(first.1);
    }
    for w in stops.windows(2) {
        if y <= w[1].0 {
            let t = (y - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            return lerp_colour(rgb(w[0].1), rgb(w[1].1), t);
        }
    }
    rgb(stops[stops.len() - 1].1)
}

fn hue_colour(hue: Hue) -> Color32 {
    match hue {
        Hue::Warm => Color32::from_rgb(0xFF, 0xC0, 0x6A),
        Hue::Pale => Color32::from_rgb(0xFF, 0xE6, 0xBE),
        Hue::Cool => Color32::from_rgb(0x9C, 0xDE, 0xFF),
        Hue::Neon => NEON,
        Hue::Beacon => Color32::from_rgb(0xFF, 0x3A, 0x3A),
    }
}

// ----------------------------------------------------------------- pen ---

/// Puts shapes into a mesh, with a soft edge a pixel wide.
struct Pen<'a> {
    mesh: &'a mut Mesh,
    feather: f32,
}

impl Pen<'_> {
    fn vertex(&mut self, p: Pos2, c: Color32) -> u32 {
        let i = self.mesh.vertices.len() as u32;
        self.mesh.colored_vertex(p, c);
        i
    }

    /// A rectangle with a colour running from its top to its foot.
    fn rect(&mut self, r: Rect, top: Color32, foot: Color32) {
        if r.width() <= 0.0 || r.height() <= 0.0 {
            return;
        }
        let f = self.feather * 0.5;
        // One thinner than the soft edge is drawn as faint as it covers.
        let fade = (r.width().min(r.height()) / self.feather).min(1.0);
        let (top, foot) = (top.gamma_multiply(fade), foot.gamma_multiply(fade));
        let inner = r.shrink(f.min(r.width() * 0.5).min(r.height() * 0.5));
        let outer = r.expand(f);
        let base = self.mesh.vertices.len() as u32;
        self.vertex(inner.left_top(), top);
        self.vertex(inner.right_top(), top);
        self.vertex(inner.right_bottom(), foot);
        self.vertex(inner.left_bottom(), foot);
        self.vertex(outer.left_top(), Color32::TRANSPARENT);
        self.vertex(outer.right_top(), Color32::TRANSPARENT);
        self.vertex(outer.right_bottom(), Color32::TRANSPARENT);
        self.vertex(outer.left_bottom(), Color32::TRANSPARENT);
        self.mesh.add_triangle(base, base + 1, base + 2);
        self.mesh.add_triangle(base, base + 2, base + 3);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.mesh.add_triangle(base + i, base + 4 + i, base + 4 + j);
            self.mesh.add_triangle(base + i, base + 4 + j, base + j);
        }
    }

    /// A convex polygon, one colour, soft edged.
    fn poly(&mut self, pts: &[Pos2], colour: &dyn Fn(Pos2) -> Color32) {
        let n = pts.len();
        if n < 3 {
            return;
        }
        let area: f32 = (0..n).map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y).sum();
        if area.abs() < 1e-3 {
            return;
        }
        let sign = area.signum();
        let f = self.feather * 0.5;
        let out = |d: Vec2| vec2(d.y, -d.x) * sign;
        let base = self.mesh.vertices.len() as u32;
        for i in 0..n {
            let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (n0, n1) = (out((cur - prev).normalized()), out((next - cur).normalized()));
            let m = (n0 + n1).normalized();
            let m = m / m.dot(n0).max(0.5);
            let c = colour(cur);
            self.vertex(cur - m * f, c);
            self.vertex(cur + m * f, Color32::TRANSPARENT);
        }
        for i in 1..n as u32 - 1 {
            self.mesh.add_triangle(base, base + 2 * i, base + 2 * (i + 1));
        }
        for i in 0..n as u32 {
            let j = (i + 1) % n as u32;
            let (a, ao, b, bo) = (base + 2 * i, base + 2 * i + 1, base + 2 * j, base + 2 * j + 1);
            self.mesh.add_triangle(a, ao, bo);
            self.mesh.add_triangle(a, bo, b);
        }
    }

    /// A soft round glow (light added, not painted over).
    fn glow(&mut self, c: Pos2, radius: Vec2, core: Color32) {
        const AROUND: u32 = 14;
        let base = self.vertex(c, core);
        for i in 0..AROUND {
            let a = std::f32::consts::TAU * i as f32 / AROUND as f32;
            self.vertex(c + vec2(a.cos() * radius.x, a.sin() * radius.y), Color32::TRANSPARENT);
        }
        for i in 0..AROUND {
            self.mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % AROUND);
        }
    }

    /// A soft horizontal streak: clear at its ends and edges, `c` along its
    /// middle, `profile` giving its strength across (0 to 1 of its length).
    fn streak(&mut self, y: f32, x0: f32, x1: f32, thick: f32, c: Color32, profile: &dyn Fn(f32) -> f32) {
        const ALONG: u32 = 16;
        let base = self.mesh.vertices.len() as u32;
        for i in 0..=ALONG {
            let t = i as f32 / ALONG as f32;
            let x = x0 + (x1 - x0) * t;
            let k = profile(t);
            let k = if k.is_finite() { k.clamp(0.0, 1.0) } else { 0.0 };
            self.vertex(pos2(x, y - thick * 0.5), Color32::TRANSPARENT);
            self.vertex(pos2(x, y), c.gamma_multiply(k));
            self.vertex(pos2(x, y + thick * 0.5), Color32::TRANSPARENT);
        }
        for i in 0..ALONG {
            let (a, b) = (base + 3 * i, base + 3 * (i + 1));
            for k in 0..2 {
                self.mesh.add_triangle(a + k, b + k, b + k + 1);
                self.mesh.add_triangle(a + k, b + k + 1, a + k + 1);
            }
        }
    }

    /// A line through `pts`, as wide as twice each point's half width.
    fn ribbon(&mut self, pts: &[(Pos2, f32)], c: Color32) {
        if pts.len() < 2 {
            return;
        }
        let f = self.feather * 0.5;
        let base = self.mesh.vertices.len() as u32;
        for i in 0..pts.len() {
            let before = pts[i.saturating_sub(1)].0;
            let after = pts[(i + 1).min(pts.len() - 1)].0;
            let d = (after - before).normalized();
            let normal = vec2(d.y, -d.x);
            let (p, half) = pts[i];
            let (half, c) = if half * 2.0 < self.feather {
                (self.feather * 0.5, c.gamma_multiply((half * 2.0 / self.feather).max(0.0)))
            } else {
                (half, c)
            };
            let inner = (half - f).max(0.0);
            self.vertex(p - normal * (half + f), Color32::TRANSPARENT);
            self.vertex(p - normal * inner, c);
            self.vertex(p + normal * inner, c);
            self.vertex(p + normal * (half + f), Color32::TRANSPARENT);
        }
        for i in 0..pts.len() as u32 - 1 {
            let (a, b) = (base + 4 * i, base + 4 * (i + 1));
            for k in 0..3 {
                self.mesh.add_triangle(a + k, a + k + 1, b + k + 1);
                self.mesh.add_triangle(a + k, b + k + 1, b + k);
            }
        }
    }
}

fn quadratic(a: Pos2, b: Pos2, c: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    pos2(u * u * a.x + 2.0 * u * t * b.x + t * t * c.x, u * u * a.y + 2.0 * u * t * b.y + t * t * c.y)
}

// ------------------------------------------------------------ geometry ---

/// How a group's brightness moves with the clock.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wave {
    Steady,
    /// A reflection on the water.
    Shimmer(f32),
    /// A star.
    Twinkle(f32),
    /// A mast's warning light.
    Blink(f32),
    /// A room going dark now and then.
    Toggle(f32),
}

impl Wave {
    fn at(self, t: f32) -> f32 {
        match self {
            Wave::Steady => 1.0,
            Wave::Shimmer(p) => scene::shimmer(p, t),
            Wave::Twinkle(p) => scene::twinkle(p, t),
            Wave::Blink(p) => scene::blink(p, t),
            Wave::Toggle(p) => scene::toggle(p, t),
        }
    }
}

/// A run of a layer's vertices that dims together: a window coming on in
/// the welcome, a reflection shimmering, a star, a beacon.
#[derive(Debug, Clone, Copy)]
struct Group {
    first: u32,
    count: u32,
    /// The window's place in the welcome's ripple (none: always on).
    order: Option<f32>,
    wave: Wave,
}

struct Layer {
    base: Mesh,
    groups: Vec<Group>,
}

/// The scene's meshes, in the scene's own points, for one size.
pub struct Geometry {
    key: (u32, u32, u32),
    w: f32,
    h: f32,
    horizon: f32,
    promenade: f32,
    road: (f32, f32),
    cars: Vec<scene::Car>,
    layers: [Layer; LAYERS],
}

fn build(scene: &Scene, ppp: f32) -> [Layer; LAYERS] {
    let feather = 1.0 / ppp.max(0.1);
    let mut layers: [Layer; LAYERS] = std::array::from_fn(|_| Layer { base: Mesh::default(), groups: Vec::new() });
    let (w, h, horizon) = (scene.w, scene.h, scene.horizon);
    let reach = scene::SHIFT[0] + 12.0;

    // The sky: stars, the glow along the water line, the sun behind haze,
    // and its path on the water.
    {
        let layer = &mut layers[SKY];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        for s in &scene.stars {
            let first = pen.mesh.vertices.len() as u32;
            let c = additive(Color32::from_rgb(0xE8, 0xE4, 0xFF), s.level);
            pen.rect(Rect::from_center_size(pos2(s.x, s.y), vec2(s.size, s.size)), c, c);
            let count = pen.mesh.vertices.len() as u32 - first;
            layer.groups.push(Group { first, count, order: None, wave: Wave::Twinkle(s.phase) });
        }
        let (sx, sy, sr) = scene.sun;
        let at_sun = sx / w;
        let glow = move |t: f32| {
            let x = -reach / w + t * (1.0 + 2.0 * reach / w);
            0.35 + 0.65 * (-((x - at_sun) / 0.28).powi(2)).exp()
        };
        pen.streak(horizon - h * 0.05, -reach, w + reach, h * 0.3, additive(NEON, 0.22), &glow);
        pen.streak(horizon - h * 0.012, -reach, w + reach, h * 0.07, additive(SODIUM, 0.3), &glow);
        pen.glow(pos2(sx, sy), vec2(sr * 2.4, sr * 1.7), additive(NEON, 0.22));
        pen.glow(pos2(sx, sy), vec2(sr * 1.45, sr * 1.3), additive(SODIUM, 0.2));
        let disc: Vec<Pos2> = (0..64)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 64.0;
                pos2(sx + sr * a.cos(), (sy + sr * a.sin()).min(horizon + 1.0))
            })
            .collect();
        let top = sy - sr;
        let sun_top = Color32::from_rgb(0xFF, 0xC8, 0x6A);
        let sun_low = Color32::from_rgb(0xFF, 0x4E, 0x8E);
        pen.poly(&disc, &|p| alpha(lerp_colour(sun_top, sun_low, (p.y - top) / (horizon - top)), 0.92));
        // Long thin clouds high up, lit from under by the city.
        for (k, &(at, from, to)) in [(0.2f32, 0.05f32, 0.55f32), (0.27, 0.4, 0.98), (0.36, -0.05, 0.35)].iter().enumerate() {
            let y = h * at;
            pen.streak(y, w * from, w * to, h * (0.018 + 0.006 * k as f32), additive(NEON, 0.07), &|t| (std::f32::consts::PI * t).sin().max(0.0).powf(1.5));
        }
        // The city's own glow over downtown.
        pen.glow(pos2(w * 0.45, horizon), vec2(w * 0.3, h * 0.42), additive(Color32::from_rgb(0x9A, 0x3C, 0xC8), 0.18));
        for &(y, x0, x1, thick) in &scene.haze {
            let c = gradient(&SKY_STOPS, y / h);
            pen.streak(y, x0, x1, thick, alpha(c, 0.85), &|t| (std::f32::consts::PI * t).sin().max(0.0).powf(0.6));
        }
        for g in scene.glints.iter().filter(|g| g.layer == SKY) {
            glint((&mut pen, &mut layer.groups), g);
        }
    }

    // The towers of each city layer, their windows and the haze at their
    // feet.
    for l in [FAR, MID, NEAR] {
        let layer = &mut layers[l];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        let (top_c, foot_c) = (rgb(TOWER[l].0), rgb(TOWER[l].1));
        let shade = |y: f32| lerp_colour(top_c, foot_c, ((y - horizon * 0.45) / (horizon * 0.55)).max(0.0).powf(1.6));
        if l == FAR {
            bridge(&mut pen, scene, top_c);
        }
        for t in scene.towers.iter().filter(|t| t.layer == l) {
            let foot = horizon + 3.0;
            let (left, right, top) = (t.left, t.right, t.top);
            let width = right - left;
            match t.roof {
                Roof::Slant { drop, left: low_left } => {
                    let (ly, ry) = if low_left { (top + drop, top) } else { (top, top + drop) };
                    pen.poly(
                        &[pos2(left, ly), pos2(right, ry), pos2(right, foot), pos2(left, foot)],
                        &|p| shade(p.y),
                    );
                }
                _ => pen.rect(Rect::from_min_max(pos2(left, top), pos2(right, foot)), shade(top), shade(foot)),
            }
            let block = |pen: &mut Pen, inset: f32, from: f32, rise: f32| {
                let r = Rect::from_min_max(pos2(left + width * inset, from - rise), pos2(right - width * inset, from + 0.5));
                pen.rect(r, shade(r.top()), shade(r.bottom()));
            };
            match t.roof {
                Roof::Stepped { inset, rise } => block(&mut pen, inset, top, rise),
                Roof::Crown { rise } => {
                    block(&mut pen, 0.12, top, rise);
                    block(&mut pen, 0.26, top - rise, rise);
                    let cx = (left + right) * 0.5;
                    pen.rect(Rect::from_min_max(pos2(cx - 0.6, t.peak()), pos2(cx + 0.6, top - rise * 2.0)), shade(top), shade(top));
                }
                Roof::Spire { rise } => {
                    let cx = (left + right) * 0.5;
                    let base_w = (width * 0.16).max(2.0);
                    pen.poly(
                        &[pos2(cx - 0.5, top - rise), pos2(cx + 0.5, top - rise), pos2(cx + base_w * 0.5, top + 0.5), pos2(cx - base_w * 0.5, top + 0.5)],
                        &|_| shade(top),
                    );
                }
                _ => {}
            }
            // The side away from the sun is in shade: the tower is a block,
            // not a card. The side toward it catches its light.
            if l != FAR && width > 8.0 {
                let face = (width * 0.2).round().max(2.0);
                let shaded = if (left + right) * 0.5 < scene.sun.0 {
                    Rect::from_min_max(pos2(left, top), pos2(left + face, horizon + 3.0))
                } else {
                    Rect::from_min_max(pos2(right - face, top), pos2(right, horizon + 3.0))
                };
                pen.rect(shaded, alpha(BAY_NIGHT, 0.35), alpha(BAY_NIGHT, 0.2));
            }
            if l != FAR {
                let toward = if (left + right) * 0.5 < scene.sun.0 { right - 1.0 } else { left };
                let rim = Rect::from_min_max(pos2(toward, top + 1.0), pos2(toward + 1.0, horizon));
                pen.rect(rim, additive(SODIUM, if l == NEAR { 0.16 } else { 0.11 }), Color32::TRANSPARENT);
            }
        }
        for light in scene.lights.iter().filter(|x| x.layer == l) {
            let first = pen.mesh.vertices.len() as u32;
            let c = hue_colour(light.hue);
            let r = Rect::from_min_size(pos2(light.x, light.y), vec2(light.w, light.h));
            pen.rect(r, alpha(c, light.level), alpha(c, light.level * 0.85));
            if light.glow {
                let size = vec2(light.w.max(2.0) * 1.2 + 2.5, light.h.max(2.0) * 1.2 + 2.5);
                let k = if light.hue == Hue::Beacon { 0.2 } else { 0.35 };
                pen.glow(r.center(), size, additive(c, light.level * k));
            }
            layer.groups.push(Group {
                first,
                count: pen.mesh.vertices.len() as u32 - first,
                order: Some(light.order),
                wave: if light.hue == Hue::Beacon {
                    Wave::Blink(light.phase)
                } else if light.toggles {
                    Wave::Toggle(light.phase)
                } else {
                    Wave::Steady
                },
            });
        }
        // Haze where the towers meet the water: the far city sinks into it.
        let haze = gradient(&SKY_STOPS, scene::HORIZON);
        let strength = match l {
            FAR => 0.55,
            MID => 0.3,
            _ => 0.12,
        };
        let band = h * if l == FAR { 0.07 } else { 0.09 };
        pen.rect(
            Rect::from_min_max(pos2(-reach, horizon - band), pos2(w + reach, horizon + 1.0)),
            Color32::TRANSPARENT,
            alpha(haze, strength),
        );
        // The towers upside down in the water, dim and short.
        if l != FAR {
            for t in scene.towers.iter().filter(|t| t.layer == l) {
                let depth = (horizon - t.top) * 0.42;
                pen.rect(
                    Rect::from_min_max(pos2(t.left, horizon + 1.0), pos2(t.right, horizon + 1.0 + depth)),
                    alpha(foot_c, 0.5),
                    Color32::TRANSPARENT,
                );
            }
        }
        if l == MID {
            // The shore road: a dark embankment along the water, its
            // lamps, and (drawn with the clock) its traffic.
            pen.rect(
                Rect::from_min_max(pos2(-reach, scene.road.0 - 2.5), pos2(w + reach, horizon + 1.0)),
                rgb(TOWER[NEAR].0),
                rgb(TOWER[NEAR].1),
            );
            let mut x = -reach;
            while x < w + reach {
                pen.glow(pos2(x, scene.road.0 - 3.5), vec2(2.6, 1.8), additive(SODIUM, 0.55));
                x += (w * 0.018).max(9.0);
            }
            // The waterfront's lights along the shore.
            pen.streak(horizon - 0.5, -reach, w + reach, 3.0, additive(SODIUM, 0.55), &|t| 0.5 + 0.5 * (t * 37.0).sin().abs());
            for g in scene.glints.iter().filter(|g| g.layer == MID) {
                glint((&mut pen, &mut layer.groups), g);
            }
        }
    }

    // The palms and the promenade they stand on.
    {
        let layer = &mut layers[FRONT];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        for p in &scene.palms {
            palm(&mut pen, p, h);
        }
        let top = scene.promenade;
        pen.rect(Rect::from_min_max(pos2(-reach, top), pos2(w + reach, h * 3.0)), GROUND, GROUND);
        pen.rect(
            Rect::from_min_max(pos2(-reach, top), pos2(w + reach, top + 1.0)),
            Color32::from_rgb(0x2C, 0x1C, 0x46),
            Color32::from_rgb(0x2C, 0x1C, 0x46),
        );
        pen.streak(top + 1.0, -reach, w + reach, 6.0, additive(TIDE, 0.06), &|_| 1.0);
    }
    layers
}

fn glint((pen, groups): (&mut Pen, &mut Vec<Group>), g: &scene::Glint) {
    let first = pen.mesh.vertices.len() as u32;
    let c = additive(hue_colour(g.hue), g.level);
    pen.streak(g.y, g.x - g.half_w, g.x + g.half_w, g.thick * 2.0, c, &|t| (std::f32::consts::PI * t).sin());
    groups.push(Group { first, count: pen.mesh.vertices.len() as u32 - first, order: None, wave: Wave::Shimmer(g.phase) });
}

fn bridge(pen: &mut Pen, scene: &Scene, colour: Color32) {
    let b = scene.bridge;
    let deck = Rect::from_min_max(pos2(b.left, b.deck - 1.0), pos2(b.right, b.deck + 1.2));
    pen.rect(deck, colour, colour);
    for x in [b.towers.0, b.towers.1] {
        pen.rect(Rect::from_min_max(pos2(x - 1.2, b.deck - b.height), pos2(x + 1.2, scene.horizon + 2.0)), colour, colour);
    }
    // The cables: from each tower's top down to the deck between and
    // beyond.
    let cable = |pen: &mut Pen, from: Pos2, to: Pos2, sag: f32| {
        let mid = pos2((from.x + to.x) * 0.5, (from.y + to.y) * 0.5 + sag);
        let pts: Vec<(Pos2, f32)> = (0..=12).map(|i| (quadratic(from, mid, to, i as f32 / 12.0), 0.35)).collect();
        pen.ribbon(&pts, colour);
    };
    let (t0, t1) = (pos2(b.towers.0, b.deck - b.height), pos2(b.towers.1, b.deck - b.height));
    cable(pen, t0, t1, b.height * 0.9);
    cable(pen, pos2(b.left, b.deck), t0, b.height * 0.25);
    cable(pen, t1, pos2(b.right, b.deck), b.height * 0.25);
}

fn palm(pen: &mut Pen, p: &scene::Palm, h: f32) {
    let foot = pos2(p.foot.0, p.foot.1);
    let crown = pos2(p.crown.0, p.crown.1);
    let bend = pos2(foot.x + (crown.x - foot.x) * 0.1, (foot.y + crown.y) * 0.5);
    const ALONG: usize = 16;
    let trunk: Vec<(Pos2, f32)> = (0..=ALONG)
        .map(|i| {
            let t = i as f32 / ALONG as f32;
            let flare = 1.0 + 0.5 * (1.0 - t * 6.0).max(0.0);
            (quadratic(foot, bend, crown, t), p.girth * 0.5 * (1.0 - 0.45 * t) * flare)
        })
        .collect();
    pen.ribbon(&trunk, PALM);
    pen.glow(crown, vec2(p.girth * 1.1, p.girth * 0.9), PALM);
    let r = p.girth * 0.75;
    let knot: Vec<Pos2> = (0..12)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 12.0;
            crown + vec2(a.cos() * r, a.sin() * r * 0.8)
        })
        .collect();
    pen.poly(&knot, &|_| PALM);
    for f in &p.fronds {
        let a = f.angle.to_radians();
        let dir = vec2(a.cos(), a.sin());
        let len = f.length;
        // The fan over the crown arches out and falls; the fronds under it
        // hang.
        let (mid, tip) = if dir.y < 0.0 {
            let out = dir.x.signum() * dir.x.abs().max(0.4);
            (crown + dir * len * 0.5, crown + vec2(out * len * 0.92, dir.y * len * 0.2 + f.droop * len))
        } else {
            (crown + vec2(dir.x * len * 0.6, len * 0.2), crown + vec2(dir.x * len * 0.75, len * (0.7 + f.droop)))
        };
        const STEPS: usize = 14;
        let spine: Vec<Pos2> = (0..=STEPS).map(|i| quadratic(crown, mid, tip, i as f32 / STEPS as f32)).collect();
        let rib: Vec<(Pos2, f32)> = spine
            .iter()
            .enumerate()
            .map(|(i, &q)| {
                let t = i as f32 / STEPS as f32;
                (q, h * (0.003 + 0.007 * (std::f32::consts::PI * t.powf(0.7)).sin()) * (1.0 - 0.7 * t))
            })
            .collect();
        pen.ribbon(&rib, PALM);
        // Leaflets down both sides, longest in the middle, swept toward the
        // tip and hanging.
        for i in 1..STEPS {
            let t = i as f32 / STEPS as f32;
            let q = spine[i];
            let along = (spine[i + 1] - spine[i - 1]).normalized();
            let normal = vec2(-along.y, along.x);
            let leaf = len * 0.27 * (std::f32::consts::PI * t).sin().max(0.0).powf(0.6) * (1.0 - 0.35 * t);
            for side in [-1.0f32, 1.0] {
                let d = (normal * side * 0.5 + along * 0.45 + vec2(0.0, 0.8)).normalized();
                // Thin enough to need no soft edge: a plain triangle.
                let across = vec2(-d.y, d.x) * h * 0.0035;
                let base = pen.vertex(q - across, PALM);
                pen.vertex(q + across, PALM);
                pen.vertex(q + d * leaf, PALM);
                pen.mesh.add_triangle(base, base + 1, base + 2);
            }
        }
    }
}

impl Geometry {
    fn new(key: (u32, u32, u32), w: f32, h: f32, ppp: f32) -> Self {
        let s = scene::generate(scene::SEED, w, h, RADIUS);
        Geometry {
            key,
            w,
            h,
            horizon: s.horizon,
            promenade: s.promenade,
            road: s.road,
            cars: s.cars.clone(),
            layers: build(&s, ppp),
        }
    }

    #[cfg(test)]
    fn vertices(&self) -> usize {
        self.layers.iter().map(|l| l.base.vertices.len()).sum()
    }
}

// ---------------------------------------------------------------- camera ---

/// Where the scene is on the screen and how it is seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// What shows: the rounded window onto the scene.
    pub frame: Rect,
    pub radius: f32,
    /// Where the whole scene lands with the camera at rest.
    pub view: Rect,
    /// The welcome's camera move: 0 far, 1 there.
    pub dolly: f32,
    /// The pull on the layers (pointer and drift), -1 to 1.
    pub pull: [f32; 2],
    /// The welcome's lights: 0 none on, 1 all on.
    pub lights: f32,
    /// The clock of what lives in the scene: reflections, stars, beacons,
    /// rooms, cars, ripples. It moves only while the scene does.
    pub clock: f32,
    pub opacity: f32,
}

/// A layer's place: scene points times `s`, plus `d`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    s: f32,
    d: Vec2,
}

impl Camera {
    fn place(&self, g: &Geometry, layer: usize) -> Place {
        let sv = self.view.width() / g.w.max(1.0);
        let focus = vec2(g.w * 0.5, g.horizon);
        let on_screen = self.view.min.to_vec2() + focus * sv;
        let s = sv * scene::layer_scale(self.dolly, layer);
        let [dx, dy] = scene::layer_shift(self.pull, layer);
        Place { s, d: on_screen - focus * s + vec2(dx, dy) * sv }
    }
}

/// What one viewer (the hero, or the welcome) last drew: the layers moved
/// into place, and the rounded sky and water behind them.
#[derive(Default)]
pub struct Live {
    key: (u32, u32, u32),
    meshes: Vec<Arc<Mesh>>,
    places: Vec<Option<Place>>,
    lights: f32,
    clock: f32,
    backdrop: Arc<Mesh>,
    backdrop_for: Option<(Rect, f32, Place)>,
    /// The ripples on the water and the cars on the shore road, made again
    /// only when the clock or their layer moves.
    ripples: Arc<Mesh>,
    cars: Arc<Mesh>,
    traffic_for: Option<(f32, Place, Place)>,
}

impl Live {
    fn reset(&mut self, g: &Geometry) {
        self.key = g.key;
        self.meshes = g.layers.iter().map(|l| Arc::new(l.base.clone())).collect();
        self.places = vec![None; LAYERS];
        self.lights = 1.0;
        self.clock = 0.0;
        self.backdrop_for = None;
        self.traffic_for = None;
    }
}

/// The rounded sky and water, `frame` with corners of `radius`, the scene's
/// heights placed by `place`.
fn backdrop(mesh: &mut Mesh, g: &Geometry, frame: Rect, radius: f32, place: Place, feather: f32) {
    mesh.clear();
    let r = radius.min(frame.width() * 0.5).min(frame.height() * 0.5).max(0.0);
    let to_scene = |y: f32| (y - place.d.y) / place.s / g.h;
    let colour = |y: f32| {
        let s = to_scene(y);
        if s < scene::HORIZON { gradient(&SKY_STOPS, s) } else { gradient(&SEA_STOPS, s) }
    };
    // Rows: the corners' arcs, and every stop of the gradients.
    let mut rows: [f32; 48] = [0.0; 48];
    let mut n = 0;
    const ARC: usize = 8;
    for i in 0..=ARC {
        let a = i as f32 / ARC as f32;
        rows[n] = frame.top() + r * (1.0 - (a * std::f32::consts::FRAC_PI_2).cos());
        n += 1;
        rows[n] = frame.bottom() - r * (1.0 - (a * std::f32::consts::FRAC_PI_2).cos());
        n += 1;
    }
    for &(s, _) in SKY_STOPS.iter().chain(SEA_STOPS.iter()) {
        let y = place.d.y + s * g.h * place.s;
        if y > frame.top() && y < frame.bottom() && n < rows.len() {
            rows[n] = y;
            n += 1;
        }
        // The water line itself is sharp: a row each side of it.
        if s == scene::HORIZON && n + 1 < rows.len() {
            rows[n] = (y + 0.5).clamp(frame.top(), frame.bottom());
            n += 1;
        }
    }
    let rows = &mut rows[..n];
    rows.sort_by(f32::total_cmp);
    let inset = |y: f32| {
        let into = if y < frame.top() + r {
            frame.top() + r - y
        } else if y > frame.bottom() - r {
            y - (frame.bottom() - r)
        } else {
            0.0
        };
        r - (r * r - into * into).max(0.0).sqrt()
    };
    let horizon_y = place.d.y + scene::HORIZON * g.h * place.s;
    let mut last: Option<u32> = None;
    let mut prev_y = f32::NAN;
    for &y in rows.iter() {
        if (y - prev_y).abs() < 0.01 {
            continue;
        }
        prev_y = y;
        let x = inset(y);
        // Just under the water line the water's colour, else the sky's.
        let c = if (y - horizon_y).abs() < 0.6 && y > horizon_y { gradient(&SEA_STOPS, scene::HORIZON) } else { colour(y) };
        let base = mesh.vertices.len() as u32;
        let f = feather;
        mesh.colored_vertex(pos2(frame.left() + x - f * 0.5, y), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(frame.left() + x + f * 0.5, y), c);
        mesh.colored_vertex(pos2(frame.right() - x - f * 0.5, y), c);
        mesh.colored_vertex(pos2(frame.right() - x + f * 0.5, y), Color32::TRANSPARENT);
        if let Some(a) = last {
            for k in 0..3 {
                mesh.add_triangle(a + k, a + k + 1, base + k + 1);
                mesh.add_triangle(a + k, base + k + 1, base + k);
            }
        }
        last = Some(base);
    }
}

/// The ripple bands drifting on the water and the cars' light streaks on
/// the shore road, on the screen, at the clock's moment.
fn moving_parts(ripples: &mut Mesh, cars: &mut Mesh, g: &Geometry, (clock, sky, mid): (f32, Place, Place), feather: f32) {
    ripples.clear();
    cars.clear();
    let reach = scene::SHIFT[0] + 12.0;
    let at = |p: Place, x: f32, y: f32| pos2(x * p.s + p.d.x, y * p.s + p.d.y);
    let mut pen = Pen { mesh: ripples, feather };
    const BANDS: usize = 7;
    for k in 0..BANDS {
        let r = scene::ripple(k, BANDS, clock);
        let y = g.horizon + 3.0 + r * (g.promenade - g.horizon - 6.0);
        let (a, b) = (at(sky, -reach, y), at(sky, g.w + reach, y));
        // Faint where they start at the water line and as they reach us.
        let k = (r * 6.0).min(1.0) * (1.0 - r).powf(0.5);
        let c = additive(Color32::from_rgb(0x8A, 0x5C, 0xD8), 0.09 * k);
        pen.streak(a.y, a.x, b.x, (1.5 + 7.0 * r) * sky.s, c, &|t| 0.4 + 0.6 * (std::f32::consts::PI * t).sin());
    }
    let mut pen = Pen { mesh: cars, feather };
    let span = g.w + 2.0 * reach;
    for car in &g.cars {
        let x = -reach + scene::car_at(car, clock) * span;
        let (y, c) = if car.lane == 0 {
            (g.road.0, additive(Color32::from_rgb(0xFF, 0x46, 0x36), 0.85))
        } else {
            (g.road.1, additive(Color32::from_rgb(0xFF, 0xE2, 0xA8), 0.95))
        };
        // The streak trails behind the car.
        let (from, to) = if car.lane == 0 { (x - car.length, x) } else { (x, x + car.length) };
        let (a, b) = (at(mid, from, y), at(mid, to, y));
        let lead = car.lane == 0;
        pen.streak(a.y, a.x, b.x, 2.4 * mid.s, c, &move |t| if lead { t } else { 1.0 - t });
    }
}

/// Draws the scene `g` as `cam` sees it, keeping what it moved in `live`.
fn paint(p: &Painter, g: &Geometry, live: &mut Live, cam: &Camera) {
    if live.key != g.key || live.meshes.len() != LAYERS {
        live.reset(g);
    }
    let feather = 1.0 / p.ctx().pixels_per_point().max(0.1);
    let sky = cam.place(g, SKY);
    let wanted = (cam.frame, cam.radius, sky);
    if live.backdrop_for != Some(wanted) {
        backdrop(Arc::make_mut(&mut live.backdrop), g, cam.frame, cam.radius, sky, feather);
        live.backdrop_for = Some(wanted);
    }
    let p = if cam.opacity < 1.0 {
        let mut p = p.clone();
        p.multiply_opacity(cam.opacity);
        p
    } else {
        p.clone()
    };
    p.add(egui::Shape::Mesh(Arc::clone(&live.backdrop)));
    // Nothing that moves in the corners' rows.
    let r = cam.radius.min(cam.frame.height() * 0.5);
    let inner = p.with_clip_rect(Rect::from_min_max(
        pos2(cam.frame.left(), cam.frame.top() + r),
        pos2(cam.frame.right(), cam.frame.bottom() - r),
    ));
    let (lights_changed, clock_changed) = (live.lights != cam.lights, live.clock != cam.clock);
    let traffic = (cam.clock, sky, cam.place(g, MID));
    if live.traffic_for != Some(traffic) {
        moving_parts(Arc::make_mut(&mut live.ripples), Arc::make_mut(&mut live.cars), g, traffic, feather);
        live.traffic_for = Some(traffic);
    }
    for (i, layer) in g.layers.iter().enumerate() {
        let place = cam.place(g, i);
        let moved = live.places[i] != Some(place);
        let recolour = |gr: &Group| (lights_changed && gr.order.is_some()) || (clock_changed && gr.wave != Wave::Steady);
        if moved || layer.groups.iter().any(recolour) {
            let mesh = Arc::make_mut(&mut live.meshes[i]);
            if moved {
                for (v, b) in mesh.vertices.iter_mut().zip(&layer.base.vertices) {
                    v.pos = pos2(b.pos.x * place.s + place.d.x, b.pos.y * place.s + place.d.y);
                }
                live.places[i] = Some(place);
            }
            for gr in layer.groups.iter().filter(|gr| recolour(gr)) {
                let k = gr.order.map_or(1.0, |o| scene::window_on(cam.lights, o))
                    * gr.wave.at(cam.clock);
                let range = gr.first as usize..(gr.first + gr.count) as usize;
                for (v, b) in mesh.vertices[range.clone()].iter_mut().zip(&layer.base.vertices[range]) {
                    v.color = b.color.gamma_multiply(k);
                }
            }
        }
        inner.add(egui::Shape::Mesh(Arc::clone(&live.meshes[i])));
        if i == SKY {
            inner.add(egui::Shape::Mesh(Arc::clone(&live.ripples)));
        } else if i == MID {
            inner.add(egui::Shape::Mesh(Arc::clone(&live.cars)));
        }
    }
    live.lights = cam.lights;
    live.clock = cam.clock;
}

// ---------------------------------------------------------------- state ---

/// The skyline's state across frames: its meshes, where the pointer has
/// pulled it, and when the page it is on appeared.
#[derive(Default)]
pub struct SkylineState {
    geometry: Option<Arc<Geometry>>,
    hero: Live,
    /// What the welcome draws with (its own, so the two never fight over
    /// a mesh while both show).
    pub(super) intro: Live,
    pull: [f32; 2],
    target: [f32; 2],
    last_pointer: Option<Pos2>,
    clock: f32,
    /// When the last ambient frame was drawn (the clock steps by real time).
    ambient_at: f64,
    appeared: f64,
    last_pass: Option<u64>,
    /// The hero's place, and the pass it was drawn in.
    rect: Option<(Rect, u64)>,
}

/// What the last few draws took, for the preview's frame lines.
#[cfg(feature = "preview")]
pub static DRAW_MICROS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl SkylineState {
    /// The meshes for a hero of `size`, built if not yet built for it.
    pub(super) fn geometry(&mut self, size: Vec2, ppp: f32) -> Arc<Geometry> {
        let key = ((size.x * 2.0).round() as u32, (size.y * 2.0).round() as u32, (ppp * 100.0).round() as u32);
        match &self.geometry {
            Some(g) if g.key == key => Arc::clone(g),
            _ => {
                let g = Arc::new(Geometry::new(key, size.x, size.y, ppp));
                self.geometry = Some(Arc::clone(&g));
                g
            }
        }
    }

    /// The hero's place on the screen if it was drawn this pass.
    pub(super) fn hero_rect(&self, ctx: &egui::Context) -> Option<Rect> {
        self.rect.filter(|(_, pass)| *pass == ctx.cumulative_pass_nr()).map(|(r, _)| r)
    }

    /// The pull on the layers now (the welcome hands over with it).
    pub(super) fn pull(&self) -> [f32; 2] {
        self.pull
    }

    pub(super) fn clock(&self) -> f32 {
        self.clock
    }

    /// The welcome brought the page in: the hero does not drift as well.
    pub(super) fn arrived(&mut self) {
        self.appeared = f64::NEG_INFINITY;
    }

    pub(super) fn draw(p: &Painter, g: &Geometry, live: &mut Live, cam: &Camera) {
        paint(p, g, live, cam);
    }

    #[cfg(test)]
    fn vertices(&self) -> usize {
        self.geometry.as_ref().map_or(0, |g| g.vertices())
    }
}

/// How often the scene's own slow life (stars, beacons, cars, ripples) is
/// drawn while the pointer rests on it: 30 frames a second at most.
const AMBIENT_FRAME: f32 = 1.0 / 30.0;

/// The living skyline in `rect`: the Play page's hero. Moves with the
/// pointer (eased, deeper layers less) and drifts for two seconds after its
/// page appears. While the pointer rests on it, in a focused window, its
/// slow life goes on at 30 frames a second; otherwise it is still and asks
/// for no frame. With motion reduced it is always still.
pub fn hero(ui: &mut egui::Ui, rect: Rect, state: &mut SkylineState, reduce_motion: bool) {
    #[cfg(feature = "preview")]
    let started = std::time::Instant::now();
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    let g = state.geometry(rect.size(), ctx.pixels_per_point());
    // Drawn last pass too, or appearing now (the page opened).
    if state.last_pass.is_none_or(|p| p + 1 < pass) {
        state.appeared = now;
    }
    state.last_pass = Some(pass);
    state.rect = Some((rect, pass));
    if !ui.is_visible() || !ui.is_rect_visible(rect) {
        return;
    }
    let (dt, pointer, focused) = ctx.input(|i| (i.stable_dt.min(1.0 / 20.0), i.pointer.latest_pos(), i.focused));
    // The pull follows the pointer only while it moves over the window.
    if !reduce_motion
        && let Some(at) = pointer
        && state.last_pointer.is_some_and(|before| before != at)
    {
        let screen = ctx.content_rect();
        state.target = scene::pull((at.x, at.y), (screen.center().x, screen.center().y), (screen.width() * 0.5, screen.height() * 0.5));
    }
    state.last_pointer = pointer;
    if reduce_motion {
        state.target = [0.0, 0.0];
        state.pull = [0.0, 0.0];
    }
    let before = state.pull;
    state.pull = scene::follow(state.pull, state.target, dt);
    let since = (now - state.appeared) as f32;
    let drift = if reduce_motion { 0.0 } else { scene::drift(since) };
    let moving = state.pull != before || state.pull != state.target || drift > 0.0;
    // The slow life: only under a resting pointer, in a focused window,
    // and when loops may run at all (not while the game runs).
    let alive = !reduce_motion
        && focused
        && super::anim::ambient(&ctx)
        && pointer.is_some_and(|p| rect.contains(p));
    if moving {
        state.clock += dt;
        ctx.request_repaint();
    } else if alive {
        state.clock += (now - state.ambient_at).clamp(0.0, 0.1) as f32;
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(AMBIENT_FRAME));
    }
    state.ambient_at = now;
    let cam = Camera {
        frame: rect,
        radius: RADIUS,
        view: rect,
        dolly: 1.0,
        pull: [state.pull[0] + drift, state.pull[1]],
        lights: 1.0,
        clock: state.clock,
        opacity: 1.0,
    };
    paint(ui.painter(), &g, &mut state.hero, &cam);
    #[cfg(feature = "preview")]
    {
        let took = started.elapsed().as_micros() as u64;
        DRAW_MICROS.store(took, std::sync::atomic::Ordering::Relaxed);
        if std::env::var_os("LARPCITY_PREVIEW_FRAMES").is_some() {
            let what = if moving { " moving" } else if alive { " ambient" } else { "" };
            eprintln!("skyline {:.3} ms{what}", took as f64 / 1000.0);
        }
    }
}

/// The words over the hero, at its foot on the left: what the game's state
/// is (22 points, semibold) and one line of detail under it (13), on a
/// soft shade so they read over the city. `alpha` fades them.
pub fn caption(p: &Painter, rect: Rect, title: &str, detail: &str, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let inner = p.with_clip_rect(Rect::from_min_max(pos2(rect.left(), rect.top() + RADIUS), pos2(rect.right(), rect.bottom() - RADIUS)));
    // The shade: from clear to the promenade's dark, over the lower part.
    let shade = Rect::from_min_max(pos2(rect.left(), rect.bottom() - rect.height() * 0.42), rect.right_bottom());
    let mut m = Mesh::default();
    let mut pen = Pen { mesh: &mut m, feather: 0.0 };
    let dark = |a: f32| Color32::from_rgba_premultiplied(0x06, 0x04, 0x0C, (a * 255.0) as u8);
    pen.rect(shade, Color32::TRANSPARENT, dark(0.62 * alpha));
    inner.add(egui::Shape::mesh(m));
    let left = rect.left() + 28.0;
    let foot = rect.bottom() - 22.0;
    let text = Color32::from_rgb(0xF4, 0xF2, 0xFA).gamma_multiply(alpha);
    let soft = Color32::from_rgb(0xAB, 0xA5, 0xC2).gamma_multiply(alpha);
    let detail_rect = p.text(pos2(left, foot), egui::Align2::LEFT_BOTTOM, detail, super::theme::regular(13.0), soft);
    p.text(pos2(left, detail_rect.top() - 4.0), egui::Align2::LEFT_BOTTOM, title, super::theme::semibold(22.0), text);
}

/// The welcome's view of the scene filling `area`: a little wider than it,
/// its foot on the area's foot, so the night sky takes the rest.
pub fn cover(area: Rect, g_size: Vec2) -> Rect {
    let s = area.width() / g_size.x.max(1.0) * 1.1;
    let size = g_size * s;
    Rect::from_min_size(pos2(area.center().x - size.x * 0.5, area.bottom() - size.y), size)
}

/// Between two rects, `t` of the way.
pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
}

impl super::App {
    /// The hero on the Play page: as wide as the column, 320 points tall,
    /// with the game's state over it (the Glass look's call).
    #[allow(dead_code)]
    pub(super) fn skyline_hero(&mut self, ui: &mut egui::Ui) -> Rect {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, HEIGHT), egui::Sense::hover());
        let reduced = self.settings.reduce_motion;
        hero(ui, rect, &mut self.welcome.skyline, reduced);
        let (title, detail) = self.hero_words();
        caption(ui.painter(), rect, &title, &detail, 1.0);
        rect
    }

    /// What the hero says: the game's state, and one line under it, from
    /// what the launcher knows (as the Play page's top says it).
    pub(super) fn hero_words(&mut self) -> (String, String) {
        if let (Some(pct), Some(m)) = (self.moving_percent(), &self.moving) {
            return ("Bringing your things over".into(), format!("From {}: {pct}%", m.from.display()));
        }
        if self.ready() {
            return ("Ready to play".into(), self.pace_words());
        }
        if !self.game_ok() {
            return ("Let's find your game".into(), "Pick the folder with game_scarlett_master.exe below".into());
        }
        ("Almost there".into(), "bin\\larp.exe is missing: keep ViceLarp.exe in the Larp folder".into())
    }

    /// The preview's `LARPCITY_PREVIEW_SKYLINE=1`: the hero in place of the
    /// Play page's top block, to see it. Always false in the real launcher.
    pub(super) fn skyline_preview(&mut self, ui: &mut egui::Ui) -> bool {
        if !glass_preview() {
            return false;
        }
        self.skyline_hero(ui);
        ui.add_space(8.0);
        true
    }
}

/// Whether the preview was asked to show the skyline (and its welcome).
pub(super) fn glass_preview() -> bool {
    #[cfg(feature = "preview")]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("LARPCITY_PREVIEW_SKYLINE").as_deref() == Ok("1"))
    }
    #[cfg(not(feature = "preview"))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::epaint::Vertex;

    #[test]
    fn the_meshes_are_built_once_for_a_size_and_again_only_when_it_changes() {
        let mut s = SkylineState::default();
        let a = s.geometry(vec2(1060.0, 360.0), 1.0);
        let b = s.geometry(vec2(1060.0, 360.0), 1.0);
        assert!(Arc::ptr_eq(&a, &b));
        assert!(a.layers.iter().all(|l| l.base.is_valid() && !l.base.is_empty()));
        let c = s.geometry(vec2(980.0, 340.0), 1.0);
        assert!(!Arc::ptr_eq(&a, &c));
        assert!(s.vertices() > 1000);
        for (i, l) in a.layers.iter().enumerate() {
            eprintln!("layer {i}: {} vertices, {} triangles", l.base.vertices.len(), l.base.indices.len() / 3);
        }
        // The same size makes the same meshes.
        let again = Geometry::new(a.key, 1060.0, 360.0, 1.0);
        for (x, y) in a.layers.iter().zip(&again.layers) {
            assert_eq!(x.base.vertices.len(), y.base.vertices.len());
            assert_eq!(x.base.indices, y.base.indices);
        }
    }

    #[test]
    fn at_rest_the_layers_land_on_the_hero_and_the_pull_moves_them() {
        let g = Geometry::new((0, 0, 0), 1000.0, 360.0, 1.0);
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(1000.0, 360.0));
        let cam = Camera { frame: rect, radius: RADIUS, view: rect, dolly: 1.0, pull: [0.0, 0.0], lights: 1.0, clock: 0.0, opacity: 1.0 };
        for layer in 0..LAYERS {
            let p = cam.place(&g, layer);
            assert!((p.s - 1.0).abs() < 1e-6);
            assert!((p.d - vec2(100.0, 50.0)).length() < 1e-3, "{p:?}");
        }
        let pulled = Camera { pull: [1.0, 0.0], ..cam };
        assert_eq!(pulled.place(&g, SKY), cam.place(&g, SKY));
        assert!((pulled.place(&g, FRONT).d.x - (100.0 - scene::SHIFT[0])).abs() < 1e-3);
        // Moving in: the front starts smaller and the water line's middle
        // stays put.
        let far = Camera { dolly: 0.0, ..cam };
        let front = far.place(&g, FRONT);
        assert!(front.s < 1.0);
        let mid = vec2(500.0, g.horizon);
        assert!(((mid * front.s + front.d) - (mid + vec2(100.0, 50.0))).length() < 1e-3);
    }

    #[test]
    fn the_backdrop_is_rounded_and_inside_its_frame() {
        let g = Geometry::new((0, 0, 0), 1000.0, 360.0, 1.0);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 360.0));
        let mut m = Mesh::default();
        backdrop(&mut m, &g, rect, RADIUS, Place { s: 1.0, d: Vec2::ZERO }, 1.0);
        assert!(m.is_valid() && !m.is_empty());
        assert!(rect.expand(1.0).contains_rect(m.calc_bounds()));
        // The top row is pulled in by the corner's radius.
        let top: Vec<&Vertex> = m.vertices.iter().filter(|v| v.pos.y < 0.01).collect();
        assert!(top.iter().all(|v| v.pos.x > RADIUS - 1.0 && v.pos.x < 1000.0 - RADIUS + 1.0), "{top:?}");
    }

    /// What a frame of the hero costs at 1280 by 900, at rest and moving,
    /// and egui's turning it into triangles (`cargo test -- --ignored
    /// --nocapture hero_cost`).
    #[test]
    #[ignore]
    fn hero_cost() {
        let ctx = egui::Context::default();
        let mut state = SkylineState::default();
        let mut times = Vec::new();
        for frame in 0..120 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))),
                ..Default::default()
            };
            let x = if frame < 60 { 640.0 } else { 200.0 + frame as f32 * 7.0 };
            input.events.push(egui::Event::PointerMoved(pos2(x, 400.0)));
            let started = std::time::Instant::now();
            let mut drew = 0.0;
            let mut out = ctx.run_ui(input, |ui| {
                let rect = Rect::from_min_size(pos2(110.0, 90.0), vec2(1060.0, 360.0));
                let t = std::time::Instant::now();
                hero(ui, rect, &mut state, false);
                drew = t.elapsed().as_secs_f64() * 1000.0;
            });
            let run = started.elapsed().as_secs_f64() * 1000.0;
            out.textures_delta.clear();
            let t = std::time::Instant::now();
            let prims = ctx.tessellate(out.shapes, 1.0);
            let tess = t.elapsed().as_secs_f64() * 1000.0;
            times.push((frame, drew, run, tess, prims.len()));
        }
        for (frame, drew, run, tess, n) in times.iter().step_by(10) {
            eprintln!("frame {frame}: hero {drew:.3} ms, pass {run:.3} ms, tessellate {tess:.3} ms, {n} primitives");
        }
    }
}
