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
use crate::skyline_scene::{self as scene, FAR, FRONT, Hue, LAYERS, MID, NEAR, Phase, Roof, SKY, Scene, Sky};

mod detail;
pub(super) mod tilt;

/// The hero's corner radius, and its height on the Play page.
pub const RADIUS: f32 = 22.0;
pub const HEIGHT: f32 = 320.0;

// The Glass palette (the design brief's tokens), kept here until the
// theme carries them.
const BAY_NIGHT: Color32 = Color32::from_rgb(0x0D, 0x0A, 0x1C);
const SODIUM: Color32 = Color32::from_rgb(0xFF, 0xB5, 0x47);
const NEON: Color32 = Color32::from_rgb(0xFF, 0x3E, 0xA5);
const TIDE: Color32 = Color32::from_rgb(0x3E, 0xC7, 0xF2);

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

// -------------------------------------------------------------- palette ---

/// How the scene is coloured for one sky: the gradients, the towers, the
/// sun, how many windows are lit and how bright the lights are. Night is
/// the hero's first look, as it was; the others are set against it. Glass's
/// backdrop (`glass::backdrop`) takes its colours from here too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub(super) sky: [(f32, [u8; 3]); 6],
    sea: [(f32, [u8; 3]); 4],
    tower: [([u8; 3], [u8; 3]); LAYERS],
    ground: [u8; 3],
    palm: [u8; 3],
    /// The palms in colour by day (their bark, their fronds' spines and
    /// leaves); none: a silhouette in `palm`.
    palm_colour: Option<[[u8; 3]; 3]>,
    edge: [u8; 3],
    /// How far the towers take their own pastel (peach, mint, sky blue...),
    /// and how strongly the sun lights the faces toward it.
    pastel: f32,
    sunlit: f32,
    /// Stars' brightness (0: none drawn).
    pub(super) stars: f32,
    /// The sun: moved up by this share of the height, its size, its colour
    /// at the top and at the water line, how solid (0: behind cloud), and
    /// how thick the thin haze across it is.
    sun_lift: f32,
    sun_haze: f32,
    sun_size: f32,
    sun_top: [u8; 3],
    sun_low: [u8; 3],
    sun_alpha: f32,
    /// The two glows round the sun, and the two along the water line:
    /// colour and strength.
    pub(super) sun_glow: [([u8; 3], f32); 2],
    pub(super) horizon: [([u8; 3], f32); 2],
    /// The long thin clouds high up.
    clouds: ([u8; 3], f32),
    /// The city's own glow over downtown.
    city_glow: f32,
    /// The share of windows lit, and how bright they read.
    pub(super) windows: f32,
    window_level: f32,
    /// The towers' sides: the one away from the sun in shade, the edge
    /// toward it lit.
    shade: f32,
    rim: ([u8; 3], f32),
    /// The haze at the towers' feet.
    haze: f32,
    /// The shore road's lamps, the waterfront's lights, the cars.
    lamps: f32,
    shore: f32,
    cars: f32,
    /// The sun's path on the water (none: the lights' own colours), and
    /// the city's lights broken on it.
    sun_path: (Option<[u8; 3]>, f32),
    glints: f32,
    /// The ripple bands drifting on the bay.
    ripple: ([u8; 3], f32),
    /// The rain's streaks and rings, and how strong.
    pub(super) rain: ([u8; 3], f32),
    /// How dark the shade under the hero's words gets at its foot.
    pub caption_shade: f32,
}

const NIGHT: Palette = Palette {
    // Deep navy overhead, through indigo and violet to magenta at the
    // water line.
    sky: [
        (-0.9, [0x04, 0x05, 0x14]),
        (0.0, [0x07, 0x0A, 0x24]),
        (0.28, [0x10, 0x12, 0x3E]),
        (0.47, [0x2A, 0x16, 0x5A]),
        (0.58, [0x56, 0x1E, 0x70]),
        (scene::HORIZON, [0x9E, 0x36, 0x7A]),
    ],
    sea: [
        (scene::HORIZON, [0x42, 0x18, 0x5A]),
        (scene::HORIZON + 0.06, [0x22, 0x10, 0x40]),
        (0.86, [0x0F, 0x0B, 0x26]),
        (0.93, [0x07, 0x06, 0x12]),
    ],
    tower: [
        ([0; 3], [0; 3]),
        ([0x36, 0x19, 0x55], [0x58, 0x25, 0x6C]),
        ([0x18, 0x0E, 0x2E], [0x26, 0x13, 0x3F]),
        ([0x0F, 0x09, 0x1F], [0x15, 0x0C, 0x29]),
        ([0; 3], [0; 3]),
    ],
    ground: [0x08, 0x06, 0x10],
    palm: [0x07, 0x05, 0x0E],
    palm_colour: None,
    edge: [0x2C, 0x1C, 0x46],
    pastel: 0.0,
    sunlit: 0.0,
    stars: 1.0,
    sun_lift: 0.0,
    sun_haze: 0.85,
    sun_size: 1.0,
    sun_top: [0xFF, 0xC8, 0x6A],
    sun_low: [0xFF, 0x4E, 0x8E],
    sun_alpha: 0.92,
    sun_glow: [([0xFF, 0x3E, 0xA5], 0.22), ([0xFF, 0xB5, 0x47], 0.2)],
    horizon: [([0xFF, 0x3E, 0xA5], 0.22), ([0xFF, 0xB5, 0x47], 0.3)],
    clouds: ([0xFF, 0x3E, 0xA5], 0.07),
    city_glow: 0.18,
    windows: 1.0,
    window_level: 1.0,
    shade: 1.0,
    rim: ([0xFF, 0xB5, 0x47], 1.0),
    haze: 1.0,
    lamps: 0.55,
    shore: 0.55,
    cars: 1.0,
    sun_path: (None, 1.0),
    glints: 1.0,
    ripple: ([0x8A, 0x5C, 0xD8], 0.09),
    rain: ([0xB4, 0xB0, 0xD4], 0.3),
    caption_shade: 0.62,
};

/// Sunrise: a warm sun low on the water, the sky lighter and rosy, most
/// rooms still dark, the stars going.
const DAWN: Palette = Palette {
    sky: [
        (-0.9, [0x12, 0x16, 0x36]),
        (0.0, [0x1C, 0x22, 0x48]),
        (0.28, [0x36, 0x36, 0x68]),
        (0.47, [0x72, 0x50, 0x7E]),
        (0.58, [0xC4, 0x76, 0x72]),
        (scene::HORIZON, [0xFF, 0xB2, 0x72]),
    ],
    sea: [
        (scene::HORIZON, [0xB0, 0x6C, 0x66]),
        (scene::HORIZON + 0.06, [0x5C, 0x3C, 0x5C]),
        (0.86, [0x24, 0x1A, 0x34]),
        (0.93, [0x0E, 0x0A, 0x18]),
    ],
    tower: [
        ([0; 3], [0; 3]),
        ([0x6E, 0x52, 0x80], [0xA0, 0x6E, 0x80]),
        ([0x34, 0x28, 0x4E], [0x4A, 0x34, 0x58]),
        ([0x1C, 0x15, 0x2E], [0x26, 0x1B, 0x38]),
        ([0; 3], [0; 3]),
    ],
    ground: [0x0C, 0x09, 0x14],
    palm: [0x0B, 0x08, 0x13],
    palm_colour: None,
    edge: [0x4A, 0x32, 0x52],
    pastel: 0.0,
    sunlit: 0.5,
    stars: 0.25,
    sun_lift: -0.09,
    sun_haze: 0.85,
    sun_size: 1.05,
    sun_top: [0xFF, 0xE4, 0xA6],
    sun_low: [0xFF, 0x8C, 0x52],
    sun_alpha: 0.95,
    sun_glow: [([0xFF, 0x8A, 0x6A], 0.26), ([0xFF, 0xC8, 0x7A], 0.3)],
    horizon: [([0xFF, 0x7A, 0x8A], 0.14), ([0xFF, 0xC0, 0x6A], 0.4)],
    clouds: ([0xFF, 0x9C, 0x8C], 0.12),
    city_glow: 0.05,
    windows: 0.32,
    window_level: 0.85,
    shade: 0.8,
    rim: ([0xFF, 0xC0, 0x6A], 1.4),
    haze: 1.1,
    lamps: 0.25,
    shore: 0.3,
    cars: 0.7,
    sun_path: (Some([0xFF, 0xC4, 0x7A]), 1.0),
    glints: 0.5,
    ripple: ([0xFF, 0xC0, 0x96], 0.08),
    rain: ([0xE0, 0xD8, 0xE8], 0.3),
    caption_shade: 0.7,
};

/// Day: a bright, sunny coast. A clear sky from azure overhead to pale
/// turquoise at the water line, a crisp white-gold sun, towers in their own
/// pastels lit on the side toward it, turquoise water full of glints, and
/// the palms in colour.
const DAY: Palette = Palette {
    sky: [
        (-0.9, [0x10, 0x5C, 0xC0]),
        (0.0, [0x1C, 0x78, 0xD4]),
        (0.28, [0x2E, 0x9A, 0xE4]),
        (0.47, [0x4C, 0xBE, 0xEC]),
        (0.58, [0x7A, 0xD8, 0xEE]),
        (scene::HORIZON, [0xB4, 0xF0, 0xEC]),
    ],
    sea: [
        (scene::HORIZON, [0x52, 0xC8, 0xD2]),
        (scene::HORIZON + 0.06, [0x24, 0x9E, 0xBC]),
        (0.86, [0x10, 0x5E, 0x82]),
        (0.93, [0x08, 0x2E, 0x4A]),
    ],
    tower: [
        ([0; 3], [0; 3]),
        ([0xB4, 0xD8, 0xEA], [0xC8, 0xE6, 0xEE]),
        ([0xEC, 0xE4, 0xE0], [0xD6, 0xCE, 0xD0]),
        ([0xD8, 0xD0, 0xD4], [0xBE, 0xB6, 0xC0]),
        ([0; 3], [0; 3]),
    ],
    ground: [0x16, 0x2A, 0x3A],
    palm: [0x2E, 0x5E, 0x44],
    palm_colour: Some([[0x9C, 0x7C, 0x60], [0x2A, 0x78, 0x4C], [0x46, 0xB0, 0x6C]]),
    edge: [0x7C, 0xC8, 0xD8],
    pastel: 0.62,
    sunlit: 1.0,
    stars: 0.0,
    sun_lift: 0.3,
    sun_haze: 0.0,
    sun_size: 0.46,
    sun_top: [0xFF, 0xFF, 0xF4],
    sun_low: [0xFF, 0xEC, 0xA8],
    sun_alpha: 1.0,
    sun_glow: [([0xFF, 0xF0, 0xC0], 0.34), ([0xFF, 0xFF, 0xFF], 0.3)],
    horizon: [([0xFF, 0xFF, 0xFF], 0.1), ([0xE8, 0xFF, 0xF8], 0.18)],
    clouds: ([0xFF, 0xFF, 0xFF], 0.2),
    city_glow: 0.0,
    windows: 0.07,
    window_level: 0.55,
    shade: 0.9,
    rim: ([0xFF, 0xF6, 0xE0], 1.2),
    haze: 0.7,
    lamps: 0.0,
    shore: 0.1,
    cars: 0.45,
    sun_path: (Some([0xFF, 0xFF, 0xF0]), 0.85),
    glints: 0.3,
    ripple: ([0xE8, 0xFF, 0xFF], 0.1),
    rain: ([0xE8, 0xEE, 0xF6], 0.3),
    caption_shade: 0.8,
};

/// Sunset: the sun sinking on the water line, the sky afire, the city
/// lighting up.
const DUSK: Palette = Palette {
    sky: [
        (-0.9, [0x10, 0x0C, 0x2A]),
        (0.0, [0x1A, 0x12, 0x3A]),
        (0.28, [0x34, 0x1C, 0x56]),
        (0.47, [0x6E, 0x2A, 0x68]),
        (0.58, [0xBC, 0x46, 0x62]),
        (scene::HORIZON, [0xFF, 0x86, 0x56]),
    ],
    sea: [
        (scene::HORIZON, [0xA0, 0x44, 0x58]),
        (scene::HORIZON + 0.06, [0x4C, 0x20, 0x48]),
        (0.86, [0x1C, 0x0F, 0x2C]),
        (0.93, [0x0A, 0x07, 0x12]),
    ],
    tower: [
        ([0; 3], [0; 3]),
        ([0x58, 0x28, 0x64], [0x88, 0x3C, 0x6E]),
        ([0x22, 0x12, 0x38], [0x30, 0x18, 0x46]),
        ([0x13, 0x0B, 0x24], [0x1A, 0x0E, 0x2C]),
        ([0; 3], [0; 3]),
    ],
    ground: [0x09, 0x06, 0x11],
    palm: [0x08, 0x05, 0x0F],
    palm_colour: None,
    edge: [0x3C, 0x20, 0x4A],
    pastel: 0.0,
    sunlit: 0.35,
    stars: 0.35,
    sun_lift: -0.06,
    sun_haze: 0.85,
    sun_size: 1.1,
    sun_top: [0xFF, 0xD4, 0x7C],
    sun_low: [0xFF, 0x5A, 0x5E],
    sun_alpha: 0.95,
    sun_glow: [([0xFF, 0x4E, 0x8E], 0.26), ([0xFF, 0xB5, 0x47], 0.28)],
    horizon: [([0xFF, 0x4E, 0x8E], 0.26), ([0xFF, 0xB5, 0x47], 0.42)],
    clouds: ([0xFF, 0x6C, 0x7C], 0.12),
    city_glow: 0.12,
    windows: 0.7,
    window_level: 0.95,
    shade: 1.0,
    rim: ([0xFF, 0xB5, 0x47], 1.4),
    haze: 1.0,
    lamps: 0.5,
    shore: 0.5,
    cars: 1.0,
    sun_path: (None, 1.1),
    glints: 0.85,
    ripple: ([0xC4, 0x6C, 0xC8], 0.09),
    rain: ([0xC8, 0xB8, 0xDC], 0.3),
    caption_shade: 0.66,
};

/// Grey cloud over `c`: its colour drawn toward a cool grey of about its
/// own lightness.
fn overcast(c: [u8; 3], k: f32) -> [u8; 3] {
    let grey = (f32::from(c[0]) * 0.3 + f32::from(c[1]) * 0.5 + f32::from(c[2]) * 0.2).min(255.0);
    let to = [grey * 0.96, grey, grey * 1.1 + 6.0];
    std::array::from_fn(|i| (f32::from(c[i]) + (to[i].min(255.0) - f32::from(c[i])) * k).round() as u8)
}

/// The palette for `sky`.
pub fn palette(sky: Sky) -> Palette {
    let mut p = match sky.phase {
        Phase::Night => NIGHT,
        Phase::Dawn => DAWN,
        Phase::Day => DAY,
        Phase::Dusk => DUSK,
    };
    if sky.rain {
        // Low cloud: the colour drains from the sky and the water, the sun
        // and the stars are gone, more rooms are lit and the road shines.
        for stop in &mut p.sky {
            stop.1 = overcast(stop.1, 0.6);
        }
        for stop in &mut p.sea {
            stop.1 = overcast(stop.1, 0.5);
        }
        for t in &mut p.tower {
            *t = (overcast(t.0, 0.35), overcast(t.1, 0.45));
        }
        p.stars = 0.0;
        p.sun_alpha = 0.0;
        p.pastel *= 0.45;
        p.sunlit = 0.0;
        p.sun_glow[0].1 *= 0.3;
        p.sun_glow[1].1 *= 0.3;
        p.horizon[0].1 *= 0.5;
        p.horizon[1].1 *= 0.7;
        p.clouds = (overcast(p.clouds.0, 0.7), p.clouds.1 + 0.05);
        p.windows = (p.windows + 0.15).min(1.0);
        p.sun_path.1 *= 0.25;
        p.haze *= 1.3;
        p.cars *= 1.15;
        p.caption_shade = (p.caption_shade + 0.04).min(0.85);
    }
    p
}

/// Whether a light is on in a palette lit at `share`: by its own place in
/// a share (its phase), so the same rooms stay lit at every start. Mast
/// lights always are.
fn lit(light: &scene::Light, share: f32) -> bool {
    light.hue == Hue::Beacon || light.phase / std::f32::consts::TAU < share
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
    /// A window of a grid lit by night, slowly glimmering.
    Glimmer(f32),
    /// A neon sign breathing, and flickering now and then.
    Neon(f32),
}

impl Wave {
    fn at(self, t: f32) -> f32 {
        match self {
            Wave::Steady => 1.0,
            Wave::Shimmer(p) => scene::shimmer(p, t),
            Wave::Twinkle(p) => scene::twinkle(p, t),
            Wave::Blink(p) => scene::blink(p, t),
            Wave::Toggle(p) => scene::toggle(p, t),
            Wave::Glimmer(p) => detail::glimmer(p, t),
            Wave::Neon(p) => detail::neon(p, t),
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

/// What a scene's meshes are built for: its size and the screen's scale
/// (both doubled and rounded), and its sky.
type Key = (u32, u32, u32, Sky);

/// The scene's meshes, in the scene's own points, for one size and sky.
pub struct Geometry {
    key: Key,
    w: f32,
    h: f32,
    horizon: f32,
    promenade: f32,
    road: (f32, f32),
    cars: Vec<scene::Car>,
    layers: [Layer; LAYERS],
    pal: Palette,
    /// The rain, when it rains (empty when not).
    drops: Vec<scene::Drop>,
    splashes: Vec<scene::Splash>,
}

fn build(scene: &Scene, extras: &detail::Extras, ppp: f32, pal: &Palette) -> [Layer; LAYERS] {
    let feather = 1.0 / ppp.max(0.1);
    let mut layers: [Layer; LAYERS] = std::array::from_fn(|_| Layer { base: Mesh::default(), groups: Vec::new() });
    let (w, h, horizon) = (scene.w, scene.h, scene.horizon);
    let reach = scene::SHIFT[0] + 12.0;

    // The sky: stars, the glow along the water line, the sun behind haze,
    // and its path on the water.
    {
        let layer = &mut layers[SKY];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        for s in scene.stars.iter().filter(|_| pal.stars > 0.0) {
            let first = pen.mesh.vertices.len() as u32;
            let c = additive(Color32::from_rgb(0xE8, 0xE4, 0xFF), s.level * pal.stars);
            pen.rect(Rect::from_center_size(pos2(s.x, s.y), vec2(s.size, s.size)), c, c);
            let count = pen.mesh.vertices.len() as u32 - first;
            layer.groups.push(Group { first, count, order: None, wave: Wave::Twinkle(s.phase) });
        }
        detail::stars(&mut pen, &mut layer.groups, extras, pal);
        let (sx, sy, sr) = scene.sun;
        // The sun as the hour has it: higher by day, on the water line at
        // dawn and dusk.
        let lift = -pal.sun_lift * h;
        let (sy, sr) = (sy + lift, sr * pal.sun_size);
        let at_sun = sx / w;
        let glow = move |t: f32| {
            let x = -reach / w + t * (1.0 + 2.0 * reach / w);
            0.35 + 0.65 * (-((x - at_sun) / 0.28).powi(2)).exp()
        };
        let [(c0, k0), (c1, k1)] = pal.horizon;
        pen.streak(horizon - h * 0.05, -reach, w + reach, h * 0.3, additive(rgb(c0), k0), &glow);
        pen.streak(horizon - h * 0.012, -reach, w + reach, h * 0.07, additive(rgb(c1), k1), &glow);
        let [(c0, k0), (c1, k1)] = pal.sun_glow;
        pen.glow(pos2(sx, sy), vec2(sr * 2.4, sr * 1.7), additive(rgb(c0), k0));
        pen.glow(pos2(sx, sy), vec2(sr * 1.45, sr * 1.3), additive(rgb(c1), k1));
        let disc: Vec<Pos2> = (0..64)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 64.0;
                pos2(sx + sr * a.cos(), (sy + sr * a.sin()).min(horizon + 1.0))
            })
            .collect();
        let top = sy - sr;
        let (sun_top, sun_low) = (rgb(pal.sun_top), rgb(pal.sun_low));
        // The disc's colour runs from its top to the water line (or its
        // own foot, high in the day sky).
        let foot = (sy + sr).min(horizon);
        if pal.sun_alpha > 0.0 {
            pen.poly(&disc, &|p| alpha(lerp_colour(sun_top, sun_low, (p.y - top) / (foot - top).max(1.0)), pal.sun_alpha));
        }
        // Long thin clouds high up, lit from under by the city.
        for (k, &(at, from, to)) in [(0.2f32, 0.05f32, 0.55f32), (0.27, 0.4, 0.98), (0.36, -0.05, 0.35)].iter().enumerate() {
            let y = h * at;
            pen.streak(y, w * from, w * to, h * (0.018 + 0.006 * k as f32), additive(rgb(pal.clouds.0), pal.clouds.1), &|t| (std::f32::consts::PI * t).sin().max(0.0).powf(1.5));
        }
        // The city's own glow over downtown.
        if pal.city_glow > 0.0 {
            pen.glow(pos2(w * 0.45, horizon), vec2(w * 0.3, h * 0.42), additive(Color32::from_rgb(0x9A, 0x3C, 0xC8), pal.city_glow));
        }
        for &(y, x0, x1, thick) in scene.haze.iter().filter(|_| pal.sun_haze > 0.0) {
            let y = y + lift;
            let c = gradient(&pal.sky, y / h);
            pen.streak(y, x0, x1, thick, alpha(c, pal.sun_haze), &|t| (std::f32::consts::PI * t).sin().max(0.0).powf(0.6));
        }
        for g in scene.glints.iter().filter(|g| g.layer == SKY) {
            glint((&mut pen, &mut layer.groups), g, pal.sun_path.0.map(rgb), pal.sun_path.1);
        }
    }

    // The towers of each city layer, their windows and the haze at their
    // feet.
    for l in [FAR, MID, NEAR] {
        let layer = &mut layers[l];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        let (top_c, foot_c) = (rgb(pal.tower[l].0), rgb(pal.tower[l].1));
        if l == FAR {
            bridge(&mut pen, scene, top_c);
        }
        for t in scene.towers.iter().filter(|t| t.layer == l) {
            let (top_c, foot_c) = detail::pastel((top_c, foot_c), t, pal);
            let shade = |y: f32| lerp_colour(top_c, foot_c, ((y - horizon * 0.45) / (horizon * 0.55)).max(0.0).powf(1.6));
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
                pen.rect(shaded, alpha(BAY_NIGHT, 0.35 * pal.shade), alpha(BAY_NIGHT, 0.2 * pal.shade));
                detail::sunlit(&mut pen, t, face, scene.sun.0, horizon, pal);
            }
            if l != FAR {
                let toward = if (left + right) * 0.5 < scene.sun.0 { right - 1.0 } else { left };
                let rim = Rect::from_min_max(pos2(toward, top + 1.0), pos2(toward + 1.0, horizon));
                let k = if l == NEAR { 0.16 } else { 0.11 };
                pen.rect(rim, additive(rgb(pal.rim.0), k * pal.rim.1), Color32::TRANSPARENT);
            }
        }
        for light in scene.lights.iter().filter(|x| x.layer == l && lit(x, pal.windows)) {
            let first = pen.mesh.vertices.len() as u32;
            let c = hue_colour(light.hue);
            let r = Rect::from_min_size(pos2(light.x, light.y), vec2(light.w, light.h));
            let level = light.level * pal.window_level;
            pen.rect(r, alpha(c, level), alpha(c, level * 0.85));
            if light.glow {
                let size = vec2(light.w.max(2.0) * 1.2 + 2.5, light.h.max(2.0) * 1.2 + 2.5);
                let k = if light.hue == Hue::Beacon { 0.2 } else { 0.35 };
                pen.glow(r.center(), size, additive(c, level * k));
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
        detail::windows(&mut pen, &mut layer.groups, extras, l, pal);
        // Haze where the towers meet the water: the far city sinks into it.
        let haze = gradient(&pal.sky, scene::HORIZON);
        let strength = pal.haze
            * match l {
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
        detail::water(&mut pen, &mut layer.groups, extras, l, pal);
        if l == MID {
            // The shore road: a dark embankment along the water, its
            // lamps, and (drawn with the clock) its traffic.
            pen.rect(
                Rect::from_min_max(pos2(-reach, scene.road.0 - 2.5), pos2(w + reach, horizon + 1.0)),
                rgb(pal.tower[NEAR].0),
                rgb(pal.tower[NEAR].1),
            );
            let mut x = -reach;
            while x < w + reach && pal.lamps > 0.0 {
                pen.glow(pos2(x, scene.road.0 - 3.5), vec2(2.6, 1.8), additive(SODIUM, pal.lamps));
                x += (w * 0.018).max(9.0);
            }
            // The waterfront's lights along the shore.
            pen.streak(horizon - 0.5, -reach, w + reach, 3.0, additive(SODIUM, pal.shore), &|t| 0.5 + 0.5 * (t * 37.0).sin().abs());
            for g in scene.glints.iter().filter(|g| g.layer == MID) {
                glint((&mut pen, &mut layer.groups), g, None, pal.glints);
            }
        }
    }

    // The palms and the promenade they stand on.
    {
        let layer = &mut layers[FRONT];
        let mut pen = Pen { mesh: &mut layer.base, feather };
        detail::palms(&mut pen, scene, pal);
        for p in &scene.palms {
            palm(&mut pen, p, h, detail::Ink::of(pal));
        }
        let top = scene.promenade;
        pen.rect(Rect::from_min_max(pos2(-reach, top), pos2(w + reach, h * 3.0)), rgb(pal.ground), rgb(pal.ground));
        pen.rect(Rect::from_min_max(pos2(-reach, top), pos2(w + reach, top + 1.0)), rgb(pal.edge), rgb(pal.edge));
        pen.streak(top + 1.0, -reach, w + reach, 6.0, additive(TIDE, 0.06), &|_| 1.0);
    }
    layers
}

/// A reflection on the water: in `colour` (none: its light's own), at
/// `level` of its own brightness.
fn glint((pen, groups): (&mut Pen, &mut Vec<Group>), g: &scene::Glint, colour: Option<Color32>, level: f32) {
    if level <= 0.0 {
        return;
    }
    let first = pen.mesh.vertices.len() as u32;
    let c = additive(colour.unwrap_or_else(|| hue_colour(g.hue)), g.level * level);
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

fn palm(pen: &mut Pen, p: &scene::Palm, h: f32, ink: detail::Ink) {
    let colour = ink.trunk;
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
    pen.ribbon(&trunk, colour);
    pen.glow(crown, vec2(p.girth * 1.1, p.girth * 0.9), colour);
    let r = p.girth * 0.75;
    let knot: Vec<Pos2> = (0..12)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 12.0;
            crown + vec2(a.cos() * r, a.sin() * r * 0.8)
        })
        .collect();
    pen.poly(&knot, &|_| ink.spine);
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
        pen.ribbon(&rib, ink.spine);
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
                // Lighter toward the tips, in the sun.
                let tip = lerp_colour(ink.leaf, ink.tip, t);
                let base = pen.vertex(q - across, ink.leaf);
                pen.vertex(q + across, ink.leaf);
                pen.vertex(q + d * leaf, tip);
                pen.mesh.add_triangle(base, base + 1, base + 2);
            }
        }
    }
}

impl Geometry {
    fn new(key: Key, w: f32, h: f32, ppp: f32) -> Self {
        let s = scene::generate(scene::SEED, w, h, RADIUS);
        let sky = key.3;
        let pal = palette(sky);
        let (drops, splashes) = if sky.rain { scene::rain(&s) } else { (Vec::new(), Vec::new()) };
        Geometry {
            key,
            w,
            h,
            horizon: s.horizon,
            promenade: s.promenade,
            road: s.road,
            cars: s.cars.clone(),
            layers: build(&s, &detail::extras(&s), ppp, &pal),
            pal,
            drops,
            splashes,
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
    key: Key,
    meshes: Vec<Arc<Mesh>>,
    places: Vec<Option<Place>>,
    lights: f32,
    clock: f32,
    backdrop: Arc<Mesh>,
    backdrop_for: Option<(Rect, f32, Place, tilt::Warp)>,
    /// The ripples on the water and the cars on the shore road, made again
    /// only when the clock or their layer moves.
    ripples: Arc<Mesh>,
    cars: Arc<Mesh>,
    /// The rain's streaks and the rings in the puddles, in front of all.
    rain: Arc<Mesh>,
    traffic_for: Option<(f32, Place, Place, Place, tilt::Warp)>,
    /// The tilt to draw with (the hero's; none for the welcome), and the one
    /// the layers were last moved with.
    warp: tilt::Warp,
    warp_for: tilt::Warp,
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
        self.warp_for = tilt::Warp::NONE;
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
        if s < scene::HORIZON { gradient(&g.pal.sky, s) } else { gradient(&g.pal.sea, s) }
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
    for &(s, _) in g.pal.sky.iter().chain(g.pal.sea.iter()) {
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
        let c = if (y - horizon_y).abs() < 0.6 && y > horizon_y { gradient(&g.pal.sea, scene::HORIZON) } else { colour(y) };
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

/// The ripple bands drifting on the water, the cars' light streaks on the
/// shore road and, when it rains, the rain, on the screen, at the clock's
/// moment.
fn moving_parts(
    (ripples, cars, rain): (&mut Mesh, &mut Mesh, &mut Mesh),
    g: &Geometry,
    (clock, sky, mid, front): (f32, Place, Place, Place),
    feather: f32,
) {
    ripples.clear();
    cars.clear();
    rain.clear();
    let reach = scene::SHIFT[0] + 12.0;
    let at = |p: Place, x: f32, y: f32| pos2(x * p.s + p.d.x, y * p.s + p.d.y);
    let mut pen = Pen { mesh: &mut *ripples, feather };
    const BANDS: usize = 7;
    for k in 0..BANDS {
        let r = scene::ripple(k, BANDS, clock);
        let y = g.horizon + 3.0 + r * (g.promenade - g.horizon - 6.0);
        let (a, b) = (at(sky, -reach, y), at(sky, g.w + reach, y));
        // Faint where they start at the water line and as they reach us.
        let k = (r * 6.0).min(1.0) * (1.0 - r).powf(0.5);
        let c = additive(rgb(g.pal.ripple.0), g.pal.ripple.1 * k);
        pen.streak(a.y, a.x, b.x, (1.5 + 7.0 * r) * sky.s, c, &|t| 0.4 + 0.6 * (std::f32::consts::PI * t).sin());
    }
    detail::sky_moving(&mut pen, g, clock, sky);
    let mut pen = Pen { mesh: &mut *cars, feather };
    let span = g.w + 2.0 * reach;
    for car in &g.cars {
        let x = -reach + scene::car_at(car, clock) * span;
        let (y, c) = if car.lane == 0 {
            (g.road.0, additive(Color32::from_rgb(0xFF, 0x46, 0x36), (0.85 * g.pal.cars).min(1.0)))
        } else {
            (g.road.1, additive(Color32::from_rgb(0xFF, 0xE2, 0xA8), (0.95 * g.pal.cars).min(1.0)))
        };
        // The streak trails behind the car.
        let (from, to) = if car.lane == 0 { (x - car.length, x) } else { (x, x + car.length) };
        let (a, b) = (at(mid, from, y), at(mid, to, y));
        let lead = car.lane == 0;
        pen.streak(a.y, a.x, b.x, 2.4 * mid.s, c, &move |t| if lead { t } else { 1.0 - t });
    }
    detail::city_moving(&mut pen, g, clock, mid);
    if g.drops.is_empty() {
        return;
    }
    // The rain: thin streaks falling at a slant, in front of everything,
    // coming out of the low cloud under the hero's top edge.
    let (tint, strength) = (rgb(g.pal.rain.0), g.pal.rain.1);
    const SLANT: f32 = 0.16;
    for d in &g.drops {
        let len = d.length;
        let top = scene::fall(d, clock) * (g.h + len) - len;
        let foot = top + len;
        let into = ((foot - RADIUS) / 40.0).clamp(0.0, 1.0);
        if into <= 0.0 {
            continue;
        }
        let (a, b) = (at(front, d.x - SLANT * top, top), at(front, d.x - SLANT * foot, foot));
        let c = alpha(tint, strength * d.level * into);
        let half = vec2(0.5 * front.s.max(0.5), 0.0);
        let base = rain.vertices.len() as u32;
        rain.colored_vertex(a - half, Color32::TRANSPARENT);
        rain.colored_vertex(a + half, Color32::TRANSPARENT);
        rain.colored_vertex(b + half, c);
        rain.colored_vertex(b - half, c);
        rain.add_triangle(base, base + 1, base + 2);
        rain.add_triangle(base, base + 2, base + 3);
    }
    // Rings where it lands: in the puddles on the promenade (in front, with
    // the rain) and on the bay (with the water, under the city).
    for sp in &g.splashes {
        let (spread, bright) = scene::splash_at(sp, clock);
        let on_shore = sp.y > g.promenade;
        let place = if on_shore { front } else { sky };
        let centre = at(place, sp.x, sp.y);
        let rx = (1.0 + sp.reach * spread) * place.s;
        let ry = rx * 0.3;
        let c = alpha(tint, strength * 1.6 * bright);
        let ring: Vec<(Pos2, f32)> = (0..=18)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 18.0;
                (centre + vec2(a.cos() * rx, a.sin() * ry), 0.45)
            })
            .collect();
        let mut pen = Pen { mesh: if on_shore { &mut *rain } else { &mut *ripples }, feather };
        pen.ribbon(&ring, c);
    }
}

/// Draws the scene `g` as `cam` sees it, keeping what it moved in `live`.
fn paint(p: &Painter, g: &Geometry, live: &mut Live, cam: &Camera) {
    if live.key != g.key || live.meshes.len() != LAYERS {
        live.reset(g);
    }
    let feather = 1.0 / p.ctx().pixels_per_point().max(0.1);
    let sky = cam.place(g, SKY);
    let warp = live.warp;
    let wanted = (cam.frame, cam.radius, sky, warp);
    if live.backdrop_for != Some(wanted) {
        let mesh = Arc::make_mut(&mut live.backdrop);
        backdrop(mesh, g, cam.frame, cam.radius, sky, feather);
        warp.mesh(mesh);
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
    let (top, foot) = warp.inner_rows(cam.frame, r);
    let inner = p.with_clip_rect(Rect::from_min_max(pos2(cam.frame.left(), top), pos2(cam.frame.right(), foot)));
    let (lights_changed, clock_changed) = (live.lights != cam.lights, live.clock != cam.clock);
    let traffic = (cam.clock, sky, cam.place(g, MID), cam.place(g, FRONT), warp);
    if live.traffic_for != Some(traffic) {
        let meshes = (Arc::make_mut(&mut live.ripples), Arc::make_mut(&mut live.cars), Arc::make_mut(&mut live.rain));
        moving_parts(meshes, g, (traffic.0, traffic.1, traffic.2, traffic.3), feather);
        for mesh in [&mut live.ripples, &mut live.cars, &mut live.rain] {
            warp.mesh(Arc::make_mut(mesh));
        }
        live.traffic_for = Some(traffic);
    }
    for (i, layer) in g.layers.iter().enumerate() {
        let place = cam.place(g, i);
        let moved = live.places[i] != Some(place) || live.warp_for != warp;
        let recolour = |gr: &Group| (lights_changed && gr.order.is_some()) || (clock_changed && gr.wave != Wave::Steady);
        if moved || layer.groups.iter().any(recolour) {
            let mesh = Arc::make_mut(&mut live.meshes[i]);
            if moved {
                for (v, b) in mesh.vertices.iter_mut().zip(&layer.base.vertices) {
                    v.pos = warp.at(pos2(b.pos.x * place.s + place.d.x, b.pos.y * place.s + place.d.y));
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
    if !live.rain.is_empty() {
        inner.add(egui::Shape::Mesh(Arc::clone(&live.rain)));
    }
    live.lights = cam.lights;
    live.clock = cam.clock;
    live.warp_for = warp;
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
    /// When the pointer last moved over the window.
    moved_at: f64,
    clock: f32,
    /// When the last ambient frame was drawn (the clock steps by real time).
    ambient_at: f64,
    appeared: f64,
    last_pass: Option<u64>,
    /// The hero's place, and the pass it was drawn in.
    rect: Option<(Rect, u64)>,
    /// The last pass the hero was seen in, and when it came into view:
    /// its tilt comes in from there (none under the welcome).
    seen_pass: Option<u64>,
    seen_at: f64,
    /// The sky as the PC's clock last had it.
    sky: Sky,
    /// The tests' own sky, in place of the clock's.
    #[cfg(test)]
    pinned: Option<Sky>,
}

/// PREVIEW ONLY: `LARPCITY_PREVIEW_SKYLINE` (`dawn`, `day,rain`, ...): a
/// phase and rain for screenshots in place of the clock's. Read once; the
/// real launcher has no such switch.
#[cfg(feature = "preview")]
fn preview_sky() -> (Option<Phase>, Option<bool>) {
    static SKY: std::sync::OnceLock<(Option<Phase>, Option<bool>)> = std::sync::OnceLock::new();
    *SKY.get_or_init(|| std::env::var("LARPCITY_PREVIEW_SKYLINE").map_or((None, None), |v| scene::preview_sky(&v)))
}

/// What the last few draws took, for the preview's frame lines.
#[cfg(feature = "preview")]
pub static DRAW_MICROS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl SkylineState {
    /// Reads the PC's clock for the sky to show (the time of day, and the
    /// day's rain), and asks for one frame at the next phase's start, so
    /// the change comes in on time with no polling. A new sky's meshes are
    /// built at the next [`Self::geometry`].
    pub(super) fn read_clock(&mut self, ctx: &egui::Context) {
        let (days, secs) = scene::local_now();
        #[allow(unused_mut)]
        let mut sky = scene::sky_at(days, secs);
        #[cfg(feature = "preview")]
        {
            let (phase, rain) = preview_sky();
            sky.phase = phase.unwrap_or(sky.phase);
            sky.rain = rain.unwrap_or(sky.rain);
        }
        #[cfg(test)]
        if let Some(pinned) = self.pinned {
            sky = pinned;
        }
        self.sky = sky;
        ctx.request_repaint_after(std::time::Duration::from_secs(u64::from(scene::until_next_phase(secs))));
    }

    /// The sky the scene is drawn for.
    pub(super) fn sky(&self) -> Sky {
        self.sky
    }

    /// The meshes for a hero of `size` under the sky last read, built if
    /// not yet built for them.
    pub(super) fn geometry(&mut self, size: Vec2, ppp: f32) -> Arc<Geometry> {
        let key = ((size.x * 2.0).round() as u32, (size.y * 2.0).round() as u32, (ppp * 100.0).round() as u32, self.sky);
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

    /// The hero's tilt as it was last drawn (for what is drawn over it).
    pub(super) fn warp(&self) -> tilt::Warp {
        self.hero.warp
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
/// drawn while the pointer is on it: 30 frames a second at most.
const AMBIENT_FRAME: f32 = 1.0 / 30.0;
/// Seconds the slow life goes on under a pointer that has stopped moving;
/// then it rests until the pointer moves again.
const AMBIENT_FOR: f32 = 6.0;

/// How long the tilt takes to come in once the hero is in view.
const TILT_IN: f32 = 0.6;

/// How much of the tilt there is `since` seconds after the hero came into
/// view: none with motion reduced.
fn tilt_in(since: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    crate::motion::ease_out(crate::motion::progress(since, TILT_IN))
}

/// When the scene's slow life draws its next frame: only with motion on,
/// in a focused window, while loops may run (never while the game does)
/// and the pointer is on the hero, until it has `rested` (not moved)
/// [`AMBIENT_FOR`] seconds; then at 30 frames a second at most.
fn ambient_frame(reduce_motion: bool, focused: bool, loops: bool, pointer_on: bool, rested: f32) -> Option<f32> {
    // A rest that is not a number stands it still too.
    (!reduce_motion && focused && loops && pointer_on && rested < AMBIENT_FOR).then_some(AMBIENT_FRAME)
}

/// The living skyline in `rect`: the Play page's hero. Moves with the
/// pointer (eased, deeper layers less) and drifts for two seconds after its
/// page appears. While the pointer is on it, in a focused window, its slow
/// life goes on at 30 frames a second, until the pointer has not moved for
/// [`AMBIENT_FOR`] seconds; otherwise it is still and asks for no frame.
/// With motion reduced it is always still.
pub fn hero(ui: &mut egui::Ui, rect: Rect, state: &mut SkylineState, reduce_motion: bool) {
    #[cfg(feature = "preview")]
    let started = std::time::Instant::now();
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    state.read_clock(&ctx);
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
    if pointer != state.last_pointer {
        state.moved_at = now;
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
    // The slow life: only under the pointer, a few seconds after it last
    // moved, in a focused window, and when loops may run at all (not while
    // the game runs).
    let on = pointer.is_some_and(|p| rect.contains(p));
    let frame = ambient_frame(reduce_motion, focused, super::anim::ambient(&ctx), on, (now - state.moved_at) as f32);
    if moving {
        state.clock += dt;
        ctx.request_repaint();
    } else if let Some(frame) = frame {
        state.clock += (now - state.ambient_at).clamp(0.0, 0.1) as f32;
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(frame));
    }
    state.ambient_at = now;
    // The tilt: the pull across, as the layers have it, coming in over the
    // hero's first moments in view (so it starts flat, as the welcome left
    // it).
    if state.seen_pass.is_none_or(|p| p + 1 < pass) {
        state.seen_at = now;
    }
    state.seen_pass = Some(pass);
    let lean = state.pull[0] + drift;
    let coming = tilt_in((now - state.seen_at) as f32, reduce_motion);
    state.hero.warp = tilt::Warp::new(rect, lean * coming);
    if coming < 1.0 && lean != 0.0 {
        ctx.request_repaint();
    }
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
            let what = if moving { " moving" } else if frame.is_some() { " ambient" } else { "" };
            eprintln!("skyline {:.3} ms{what}", took as f64 / 1000.0);
        }
    }
}

/// The words over the hero, at its foot on the left: what the game's state
/// is (22 points, semibold) and one line of detail under it (13), on a
/// soft shade so they read over the city under `sky` (darker by day).
/// `alpha` fades them.
pub fn caption(p: &Painter, rect: Rect, title: &str, detail: &str, alpha: f32, sky: Sky) {
    if alpha <= 0.0 {
        return;
    }
    let inner = p.with_clip_rect(Rect::from_min_max(pos2(rect.left(), rect.top() + RADIUS), pos2(rect.right(), rect.bottom() - RADIUS)));
    // The shade: from clear to the promenade's dark, over the lower part.
    let shade = Rect::from_min_max(pos2(rect.left(), rect.bottom() - rect.height() * 0.42), rect.right_bottom());
    let mut m = Mesh::default();
    let mut pen = Pen { mesh: &mut m, feather: 0.0 };
    let dark = |a: f32| Color32::from_rgba_premultiplied(0x06, 0x04, 0x0C, (a * 255.0) as u8);
    pen.rect(shade, Color32::TRANSPARENT, dark(palette(sky).caption_shade * alpha));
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

/// The light the scene casts on what floats in front of it: where its sun
/// stands (the neon disc by night), its colour and how strong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunLight {
    pub at: Pos2,
    pub tint: Color32,
    /// 0 to 1: a dim, cool light from the cloud when it rains.
    pub strength: f32,
}

/// The sun's light in a hero at `rect` under `sky`, its sky layer pulled
/// by `pull` as the scene draws it: high and white-gold by day, low and
/// warm at sunrise and sunset, the neon disc's pink-orange by night.
pub fn sun_light(sky: Sky, rect: Rect, pull: [f32; 2]) -> SunLight {
    let pal = palette(sky);
    let [dx, dy] = scene::layer_shift(pull, SKY);
    let y = scene::HORIZON - 0.13 - pal.sun_lift;
    let at = pos2(rect.left() + rect.width() * scene::SUN_AT + dx, rect.top() + rect.height() * y + dy);
    let tint = lerp_colour(rgb(pal.sun_top), rgb(pal.sun_glow[0].0), 0.45);
    if pal.sun_alpha <= 0.0 {
        return SunLight { at, tint: lerp_colour(tint, Color32::from_rgb(0xB4, 0xC0, 0xD6), 0.7), strength: 0.35 };
    }
    SunLight { at, tint, strength: pal.sun_alpha.clamp(0.0, 1.0) }
}

impl super::App {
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
}

/// The sky's colour at `y` (a share of the height) under `sky`, as the
/// backdrop paints it: for the contrast of words drawn over it.
#[cfg(test)]
pub(super) fn sky_at(sky: Sky, y: f32) -> [f32; 3] {
    let c = gradient(&palette(sky).sky, y);
    [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())]
}

/// The most light the sky's own parts add over the hero's top left (the
/// high clouds, and a star at its brightest), for the same checks.
#[cfg(test)]
pub(super) fn cloud_light(sky: Sky) -> [f32; 3] {
    let pal = palette(sky);
    let star = 0.6 * pal.stars;
    [0, 1, 2].map(|i| f32::from(pal.clouds.0[i]) * pal.clouds.1 + f32::from([0xE8u8, 0xE4, 0xFF][i]) * star)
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
        let g = Geometry::new((0, 0, 0, Sky::default()), 1000.0, 360.0, 1.0);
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
        let g = Geometry::new((0, 0, 0, Sky::default()), 1000.0, 360.0, 1.0);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 360.0));
        let mut m = Mesh::default();
        backdrop(&mut m, &g, rect, RADIUS, Place { s: 1.0, d: Vec2::ZERO }, 1.0);
        assert!(m.is_valid() && !m.is_empty());
        assert!(rect.expand(1.0).contains_rect(m.calc_bounds()));
        // The top row is pulled in by the corner's radius.
        let top: Vec<&Vertex> = m.vertices.iter().filter(|v| v.pos.y < 0.01).collect();
        assert!(top.iter().all(|v| v.pos.x > RADIUS - 1.0 && v.pos.x < 1000.0 - RADIUS + 1.0), "{top:?}");
    }

    const SKIES: [Sky; 8] = [
        Sky { phase: Phase::Night, rain: false },
        Sky { phase: Phase::Dawn, rain: false },
        Sky { phase: Phase::Day, rain: false },
        Sky { phase: Phase::Dusk, rain: false },
        Sky { phase: Phase::Night, rain: true },
        Sky { phase: Phase::Dawn, rain: true },
        Sky { phase: Phase::Day, rain: true },
        Sky { phase: Phase::Dusk, rain: true },
    ];

    /// Relative luminance (WCAG) of an opaque colour.
    fn luminance(c: [f32; 3]) -> f32 {
        let lin = |v: f32| {
            let v = v / 255.0;
            if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn the_caption_reads_in_every_sky() {
        // The hero's words sit on the water and the promenade at its foot,
        // over the shade: check the brightest the water gets under them
        // (its ripples added) against both the title's and the detail's
        // colour, where the shade is lightest.
        let (h, foot) = (HEIGHT, HEIGHT);
        let shade_top = foot - h * 0.42;
        for sky in SKIES {
            let pal = palette(sky);
            for (top, bottom, ink) in [(foot - 72.0, foot - 40.0, [0xF4u8, 0xF2, 0xFA]), (foot - 40.0, foot - 20.0, [0xABu8, 0xA5, 0xC2])] {
                let ink = ink.map(f32::from);
                let mut y = top;
                while y <= bottom {
                    let c = gradient(&pal.sea, y / h);
                    let ripple = pal.ripple.0.map(|v| f32::from(v) * pal.ripple.1);
                    let bg = [0, 1, 2].map(|i| (f32::from([c.r(), c.g(), c.b()][i]) + ripple[i]).min(255.0));
                    let a = pal.caption_shade * ((y - shade_top) / (h * 0.42)).clamp(0.0, 1.0);
                    let dark = [6.0, 4.0, 12.0];
                    let under = [0, 1, 2].map(|i| bg[i] * (1.0 - a) + dark[i] * a);
                    let k = contrast(ink, under);
                    assert!(k >= 4.5, "{sky:?} at {y}: {k:.2} on {under:?}");
                    y += 2.0;
                }
            }
        }
    }

    #[test]
    fn night_is_the_first_look_and_the_day_has_its_windows_dark() {
        let night = palette(Sky::default());
        assert_eq!(night, NIGHT);
        assert_eq!(night.windows, 1.0);
        let (dawn, day, dusk) = (palette(SKIES[1]), palette(SKIES[2]), palette(SKIES[3]));
        // Fewer windows lit as it gets light; no stars by day.
        assert!(day.windows < dawn.windows && dawn.windows < dusk.windows && dusk.windows < night.windows);
        assert_eq!(day.stars, 0.0);
        // Lighter skies than the night's at the water line.
        let lum = |p: &Palette| luminance(p.sky[5].1.map(f32::from));
        assert!(lum(&dawn) > lum(&night) && lum(&day) > lum(&night));
        // Rain hides the sun and the stars, and lights more rooms.
        let wet = palette(SKIES[6]);
        assert_eq!((wet.sun_alpha, wet.stars), (0.0, 0.0));
        assert!(wet.windows > day.windows);
        // The same rooms stay lit at every start, and a mast's light always is.
        let s = scene::generate(scene::SEED, 1000.0, 320.0, RADIUS);
        let on = |share: f32| s.lights.iter().filter(|l| lit(l, share)).count();
        assert_eq!(on(1.0), s.lights.len());
        assert!(on(day.windows) < on(dawn.windows) && on(dawn.windows) < on(1.0));
        assert!(s.lights.iter().filter(|l| l.hue == Hue::Beacon).all(|l| lit(l, 0.0)));
    }

    #[test]
    fn each_sky_builds_its_own_meshes_and_rain_only_when_it_rains() {
        let mut state = SkylineState::default();
        let a = state.geometry(vec2(1000.0, 320.0), 1.0);
        let b = state.geometry(vec2(1000.0, 320.0), 1.0);
        assert!(Arc::ptr_eq(&a, &b));
        assert!(a.drops.is_empty() && a.splashes.is_empty());
        for sky in SKIES {
            state.sky = sky;
            let g = state.geometry(vec2(1000.0, 320.0), 1.0);
            assert_eq!(g.key.3, sky);
            assert_eq!(!g.drops.is_empty(), sky.rain);
            assert!(g.layers.iter().all(|l| l.base.is_valid()));
            // A frame of it draws, rain and all, in a still frame and moved.
            let mut live = Live::default();
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 320.0));
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                for clock in [0.0, 0.5] {
                    let cam = Camera { frame: rect, radius: RADIUS, view: rect, dolly: 1.0, pull: [0.0, 0.0], lights: 1.0, clock, opacity: 1.0 };
                    paint(ui.painter(), &g, &mut live, &cam);
                    assert_eq!(!live.rain.is_empty(), sky.rain);
                    assert!(live.rain.is_valid() && live.ripples.is_valid());
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn the_slow_life_runs_only_under_the_pointer_and_at_30_frames_at_most() {
        assert_eq!(ambient_frame(false, true, true, true, 0.0), Some(AMBIENT_FRAME));
        assert_eq!(ambient_frame(false, true, true, true, AMBIENT_FOR - 0.1), Some(AMBIENT_FRAME));
        // Rested (or a rest that is not a number): still.
        for rested in [AMBIENT_FOR, 600.0, f32::NAN] {
            assert_eq!(ambient_frame(false, true, true, true, rested), None, "{rested}");
        }
        const _: () = assert!(AMBIENT_FRAME >= 1.0 / 30.0);
        // Motion reduced, the window not focused, loops off (the game
        // running: `anim::configure`), or the pointer off the hero: still.
        for (reduce, focused, loops, on) in [(true, true, true, true), (false, false, true, true), (false, true, false, true), (false, true, true, false)] {
            assert_eq!(ambient_frame(reduce, focused, loops, on, 0.0), None);
        }
        // The tilt comes in once the hero is in view, and never with motion
        // reduced.
        assert_eq!(tilt_in(0.0, false), 0.0);
        assert_eq!(tilt_in(TILT_IN, false), 1.0);
        assert!(tilt_in(TILT_IN * 0.5, false) > 0.0 && tilt_in(TILT_IN * 0.5, false) < 1.0);
        assert_eq!(tilt_in(5.0, true), 0.0);
    }

    #[test]
    fn the_slow_life_rests_once_the_pointer_has_rested_a_few_seconds() {
        // Motion answers what a person does: a pointer left on the hero
        // keeps its slow life going a few seconds, then the window asks for
        // no frame until the pointer moves again.
        let ctx = egui::Context::default();
        super::super::anim::configure(&ctx, false, true);
        let mut state = SkylineState::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(480.0, 240.0));
        let on = pos2(240.0, 120.0);
        let mut frame = |t: f64, to: Option<Pos2>| {
            let mut input = egui::RawInput { time: Some(t), focused: true, ..Default::default() };
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)));
            input.events.extend(to.map(egui::Event::PointerMoved));
            let mut out = ctx.run_ui(input, |ui| hero(ui, rect, &mut state, false));
            out.textures_delta.clear();
            out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay)
        };
        // The pointer comes onto the hero and moves a little, then rests.
        let mut t = 0.0;
        for k in 0..20 {
            t = k as f64 * 0.1;
            frame(t, Some(on + vec2(k as f32, 0.0)));
        }
        // Resting a few seconds (the drift and the pull long settled): the
        // slow life still goes on.
        let mut last = std::time::Duration::ZERO;
        while t < 2.0 + 4.0 {
            t += 0.1;
            last = frame(t, None);
        }
        assert!(last <= std::time::Duration::from_secs_f32(AMBIENT_FRAME + 0.001), "{last:?}");
        // Then it rests: no frame asked for but the next light of day
        // (minutes away at least).
        while t < 2.0 + AMBIENT_FOR as f64 + 0.5 {
            t += 0.1;
            last = frame(t, None);
        }
        assert!(last >= std::time::Duration::from_secs(60), "still asking after {t} s: {last:?}");
        // A move on the hero wakes it.
        assert!(frame(t + 0.1, Some(on + vec2(-5.0, 3.0))) < std::time::Duration::from_secs(1));
    }

    #[test]
    fn the_tilted_hero_keeps_its_parts_together() {
        // Tilted, the layers, the sky and water behind and the moving parts
        // are all moved by the same perspective, and the moving parts keep
        // clear of the tilted corners.
        let g = Geometry::new((0, 0, 0, Sky::default()), 1000.0, 476.0, 1.0);
        let rect = Rect::from_min_size(pos2(50.0, 20.0), vec2(1000.0, 476.0));
        let cam = Camera { frame: rect, radius: RADIUS, view: rect, dolly: 1.0, pull: [1.0, 0.0], lights: 1.0, clock: 3.0, opacity: 1.0 };
        let warp = tilt::Warp::new(rect, 1.0);
        let ctx = egui::Context::default();
        let mut flat = Live::default();
        let mut tilted = Live { warp, ..Live::default() };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(ui.painter(), &g, &mut flat, &cam);
            paint(ui.painter(), &g, &mut tilted, &cam);
        });
        out.textures_delta.clear();
        for (a, b) in flat.meshes.iter().zip(&tilted.meshes) {
            for (u, v) in a.vertices.iter().zip(&b.vertices) {
                assert!((warp.at(u.pos) - v.pos).length() < 1e-3);
            }
        }
        for (u, v) in flat.backdrop.vertices.iter().zip(&tilted.backdrop.vertices) {
            assert!((warp.at(u.pos) - v.pos).length() < 1e-3);
        }
        // The tilted frame stays in the hero's place (its soft edge aside).
        assert!(rect.expand(1.0).contains_rect(tilted.backdrop.calc_bounds()), "{:?}", tilted.backdrop.calc_bounds());
        assert_eq!(tilted.cars.vertices.len(), flat.cars.vertices.len());
    }

    /// What a frame of the hero costs at 1280 by 900, at rest and moving,
    /// and egui's turning it into triangles, for each sky (`cargo test --
    /// --ignored --nocapture hero_cost`).
    #[test]
    #[ignore]
    fn hero_cost() {
        for sky in SKIES {
            eprintln!("{sky:?}");
            hero_cost_in(sky);
        }
    }

    fn hero_cost_in(sky: Sky) {
        let ctx = egui::Context::default();
        let mut state = SkylineState { pinned: Some(sky), ..SkylineState::default() };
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
                let rect = Rect::from_min_size(pos2(110.0, 90.0), vec2(1060.0, 476.0));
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
        // Frames after the first (which builds the meshes): at rest, then moving.
        let mean = |r: std::ops::Range<usize>| times[r.clone()].iter().map(|t| t.1).sum::<f64>() / r.len() as f64;
        let tess = |r: std::ops::Range<usize>| times[r.clone()].iter().map(|t| t.3).sum::<f64>() / r.len() as f64;
        eprintln!("  mean hero: rest {:.3} ms, moving {:.3} ms; tessellate moving {:.3} ms", mean(5..60), mean(60..120), tess(60..120));
    }
}
