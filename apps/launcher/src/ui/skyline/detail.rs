//! The skyline's finer detail, made from the scene with a seed of its own
//! so the city itself (its towers, its lit rooms, its palms) stays as it
//! was:
//!
//! - the rest of each tower's window grid, faintly lit by night, slowly
//!   glimmering, a few towers lit floor to roof like offices working late;
//! - neon on a few towers (a band under the roof, an upright sign, a lit
//!   crown) in the brand's pink, violet and orange, breathing and now and
//!   then flickering, with its broken reflection on the bay;
//! - the light of the towers broken on the water under each;
//! - a few bright stars, and the palms lit from behind by the city, with
//!   a thin lit edge, so they stand out against the night;
//! - and, drawn with the clock: high clouds drifting, two searchlights
//!   sweeping from downtown, a plane crossing with its lights, and a
//!   helicopter over the bay with its searchlight on the water.
//!
//! By day most of it is off: the window grids and the beams go with the
//! night, the neon is faint at dawn and off by day.

use eframe::egui::{Color32, Mesh, Rect, Vec2, pos2, vec2};

use super::{Geometry, Group, NEON, Palette, Pen, Place, SODIUM, Wave, additive, alpha, hue_colour, lerp_colour, rgb};
use crate::skyline_scene::{self as scene, FAR, Hue, MID, NEAR, Rng, Roof, Scene};

/// The detail's own seed (the city's is `scene::SEED`).
const SEED: u64 = 0xD37A_11ED_C17E_2026;

/// The brand's violet and a warm orange, beside its pink (`NEON`).
pub const VIOLET: Color32 = Color32::from_rgb(0xB0, 0x5C, 0xFF);
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x3D);
/// A searchlight's pale light.
const BEAM: Color32 = Color32::from_rgb(0xD8, 0xD0, 0xFF);

/// A window of a tower's grid, lit faintly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Win {
    pub layer: usize,
    pub rect: Rect,
    pub hue: Hue,
    pub level: f32,
    pub order: f32,
    pub phase: f32,
    pub toggles: bool,
}

/// A neon sign: one to three tubes, one colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Sign {
    pub layer: usize,
    pub tubes: Vec<Rect>,
    pub colour: Color32,
    pub phase: f32,
    pub order: f32,
}

/// A dash of light on the water: a tower's or a sign's, broken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dash {
    pub layer: usize,
    pub x: f32,
    pub y: f32,
    pub half_w: f32,
    pub thick: f32,
    pub colour: Color32,
    pub level: f32,
    pub phase: f32,
    /// A sign's (lit with the neon), not a tower's (lit with the night).
    pub neon: bool,
}

/// The colours a palm is drawn in: a silhouette by night, in colour by
/// day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub trunk: Color32,
    pub spine: Color32,
    pub leaf: Color32,
    pub tip: Color32,
}

impl Ink {
    pub fn one(c: Color32) -> Self {
        Ink { trunk: c, spine: c, leaf: c, tip: c }
    }

    pub fn of(pal: &Palette) -> Self {
        match pal.palm_colour {
            Some([trunk, spine, leaf]) => {
                let leaf = rgb(leaf);
                Ink { trunk: rgb(trunk), spine: rgb(spine), leaf, tip: lerp_colour(leaf, Color32::from_rgb(0xD8, 0xF0, 0x9C), 0.45) }
            }
            None => Self::one(rgb(pal.palm)),
        }
    }
}

/// The pastels the towers take by day: peach, mint, sky blue, sand,
/// lilac, coral.
const PASTELS: [Color32; 6] = [
    Color32::from_rgb(0xFF, 0xC9, 0xA8),
    Color32::from_rgb(0xA8, 0xEC, 0xCC),
    Color32::from_rgb(0xA6, 0xD8, 0xFF),
    Color32::from_rgb(0xF6, 0xE4, 0xB4),
    Color32::from_rgb(0xD4, 0xC2, 0xF4),
    Color32::from_rgb(0xFF, 0xB0, 0xB0),
];

/// Tower `t`'s colours from its layer's `(top, foot)`: by day each takes
/// a pastel of its own (the far ones less, in the haze).
pub fn pastel((top, foot): (Color32, Color32), t: &scene::Tower, pal: &Palette) -> (Color32, Color32) {
    if pal.pastel <= 0.0 {
        return (top, foot);
    }
    let pick = ((t.left * 7.0 + t.top * 13.0).abs() as usize + t.layer) % PASTELS.len();
    let k = pal.pastel * if t.layer == FAR { 0.4 } else { 1.0 };
    let c = PASTELS[pick];
    (lerp_colour(top, c, k), lerp_colour(foot, c, k * 0.85))
}

/// The face of tower `t` toward the sun (at `sun_x`), lit warm: by day
/// most, a little at dawn and dusk.
pub(super) fn sunlit(pen: &mut Pen, t: &scene::Tower, face: f32, sun_x: f32, horizon: f32, pal: &Palette) {
    if pal.sunlit <= 0.0 {
        return;
    }
    let lit = if (t.left + t.right) * 0.5 < sun_x {
        Rect::from_min_max(pos2(t.right - face, t.top), pos2(t.right, horizon + 3.0))
    } else {
        Rect::from_min_max(pos2(t.left, t.top), pos2(t.left + face, horizon + 3.0))
    };
    let warm = Color32::from_rgb(0xFF, 0xF2, 0xD8);
    pen.rect(lit, additive(warm, 0.16 * pal.sunlit), additive(warm, 0.06 * pal.sunlit));
}

/// A bright star.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bright {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub phase: f32,
}

/// The detail of one scene.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extras {
    pub windows: Vec<Win>,
    pub signs: Vec<Sign>,
    pub dashes: Vec<Dash>,
    pub bright: Vec<Bright>,
    /// The sun's glints all over the water by day.
    pub sparkles: Vec<Dash>,
}

/// How lit the window grids and the towers' light on the water are under
/// `pal`: all by night, some at dusk, none by day.
pub fn night(pal: &Palette) -> f32 {
    ((pal.windows - 0.5) / 0.5).clamp(0.0, 1.0)
}

/// How lit the neon is: all by night and dusk, faint at dawn, off by day.
pub fn neon_level(pal: &Palette) -> f32 {
    (pal.lamps / 0.5).clamp(0.0, 1.0)
}

/// The city's own light (palms lit from behind, searchlights): night,
/// less at dusk, a little at dawn.
fn city(pal: &Palette) -> f32 {
    (pal.city_glow / 0.18).clamp(0.0, 1.0)
}

/// A window grid's slow glimmer, `t` the ambient clock.
pub fn glimmer(phase: f32, t: f32) -> f32 {
    0.8 + 0.2 * (phase + t * 0.45).sin()
}

/// Neon: it breathes, and once in a long while a tube flickers.
pub fn neon(phase: f32, t: f32) -> f32 {
    let at = (phase / std::f32::consts::TAU + t / 11.0).rem_euclid(1.0);
    let flicker = if (0.0..0.035).contains(&at) { if ((at * 120.0) as u32).is_multiple_of(2) { 0.42 } else { 0.9 } } else { 1.0 };
    (0.88 + 0.12 * (phase + t * 0.9).sin()) * flicker
}

/// The detail made for `s`.
pub fn extras(s: &Scene) -> Extras {
    let mut rng = Rng::new(SEED);
    let (w, h, horizon) = (s.w, s.h, s.horizon);
    let reach = scene::SHIFT[0] + 8.0;
    let focus = (w * 0.5, horizon);
    let far_corner = ((w * 0.5 + reach).powi(2) + horizon.powi(2)).sqrt();
    let order = |rng: &mut Rng, x: f32, y: f32| {
        let d = ((x - focus.0).powi(2) + (y - focus.1).powi(2)).sqrt() / far_corner;
        (d * 0.88 + rng.unit() * 0.12).clamp(0.0, 1.0)
    };
    let mut out = Extras::default();

    // The rest of each tower's grid: its rooms as the city laid them out
    // (`scene::generate`), the ones not already lit, some lit faintly.
    for t in &s.towers {
        let Some(storey) = scene::storey(t.layer) else { continue };
        let storey = (storey * h).max(2.0);
        let pitch = storey * 0.78;
        let (win_w, win_h) = ((pitch * 0.46).max(1.0), (storey * 0.58).max(1.4));
        let width = t.right - t.left;
        let side = (width * 0.12).max(1.5);
        let cols = ((width - 2.0 * side) / pitch).floor().max(0.0) as usize;
        if cols == 0 {
            continue;
        }
        let mut first = t.left + (width - (cols as f32 - 1.0) * pitch - win_w) * 0.5;
        // The city's own lights on and around this tower: the grid lines up
        // with its lit windows and never covers one.
        let taken: Vec<Rect> = s
            .lights
            .iter()
            .filter(|l| l.layer == t.layer && l.x + l.w >= t.left - 1.0 && l.x <= t.right + 1.0)
            .map(|l| Rect::from_min_size(pos2(l.x, l.y), vec2(l.w, l.h)))
            .collect();
        if let Some(l) = s.lights.iter().find(|l| l.layer == t.layer && (l.w - win_w).abs() < 1e-3 && l.x >= t.left && l.x + l.w <= t.right && l.y > t.top) {
            first = l.x - ((l.x - first) / pitch).round() * pitch;
        }
        let (share, office) = match rng.unit() {
            r if r < 0.2 => (0.04, false),
            r if r < 0.8 => (0.3, false),
            _ => (0.66, true),
        };
        let office_hue = if rng.chance(0.55) { Hue::Pale } else { Hue::Cool };
        let dim = if t.layer == FAR { 0.6 } else { 1.0 };
        let mut y = t.top + storey * 0.9;
        while y + win_h < horizon - storey * 0.4 {
            let busy = rng.range(0.4, 1.5);
            for c in 0..cols {
                let x = first + c as f32 * pitch;
                let on = rng.chance((share * busy).min(0.95));
                let (hue, level, phase) = (
                    match rng.unit() {
                        _ if office => office_hue,
                        r if r < 0.64 => Hue::Warm,
                        r if r < 0.9 => Hue::Pale,
                        _ => Hue::Cool,
                    },
                    if office { rng.range(0.36, 0.46) } else { rng.range(0.22, 0.52) } * dim,
                    rng.range(0.0, std::f32::consts::TAU),
                );
                let toggles = rng.chance(0.05);
                let cell = Rect::from_min_size(pos2(x, y), vec2(win_w, win_h));
                let inside = cell.left() >= t.left + 0.5 && cell.right() <= t.right - 0.5;
                if !on || !inside || taken.iter().any(|r| r.expand(0.3).intersects(cell)) {
                    continue;
                }
                let order = order(&mut rng, x, y);
                out.windows.push(Win {
                    layer: t.layer,
                    rect: cell,
                    hue,
                    level,
                    order,
                    phase,
                    toggles,
                });
            }
            y += storey;
        }
    }

    // Neon on a few towers in sight, and its light on the water.
    let promenade = s.promenade;
    for t in &s.towers {
        let at = (t.left + t.right) * 0.5 / w;
        let (tall, width) = (horizon - t.top, t.right - t.left);
        let want = match t.layer {
            MID => tall > h * 0.12 && width > 8.0 && rng.chance(0.3),
            NEAR => width > 10.0 && rng.chance(0.5),
            _ => false,
        };
        if !want || !(0.03..0.97).contains(&at) || out.signs.len() >= 12 {
            continue;
        }
        let storey = scene::storey(t.layer).unwrap_or(0.02) * h;
        let colour = [NEON, VIOLET, ORANGE, NEON][(rng.next() % 4) as usize];
        let kind = rng.unit();
        let flat = matches!(t.roof, Roof::Flat | Roof::Stepped { .. } | Roof::Crown { .. });
        let tubes = if kind < 0.3 && flat {
            // The crown outlined: along the roof and a little down each side.
            let drop = storey * 2.2;
            vec![
                Rect::from_min_size(pos2(t.left + 0.5, t.top - 0.7), vec2(width - 1.0, 1.4)),
                Rect::from_min_size(pos2(t.left + 0.5, t.top), vec2(1.4, drop)),
                Rect::from_min_size(pos2(t.right - 1.9, t.top), vec2(1.4, drop)),
            ]
        } else if kind < 0.65 && width > 12.0 {
            // An upright sign down the face.
            let len = (tall * rng.range(0.16, 0.3)).min(tall - storey * 3.0).max(6.0);
            let x = t.left + width * rng.range(0.18, 0.72);
            let y = t.top + storey * rng.range(1.4, 3.0);
            vec![Rect::from_min_size(pos2(x, y), vec2(2.0, len))]
        } else {
            // A band under the roof.
            let y = t.top + storey * if flat { 0.45 } else { 1.8 };
            vec![Rect::from_min_size(pos2(t.left + width * 0.1, y), vec2(width * 0.8, 1.6))]
        };
        let tubes: Vec<Rect> = tubes.into_iter().filter(|r| r.bottom() < horizon - 2.0).collect();
        if tubes.is_empty() {
            continue;
        }
        let bounds = tubes.iter().skip(1).fold(tubes[0], |a, r| a.union(*r));
        let phase = rng.range(0.0, std::f32::consts::TAU);
        let order = order(&mut rng, bounds.center().x, bounds.top());
        // Its reflection: a broken column under it, longer the higher it is.
        let depth = ((horizon - bounds.top()) * 0.7).min(promenade - 4.0 - horizon);
        let mut y = horizon + 2.5;
        let mut k = 0.0f32;
        while y < horizon + depth {
            let fade = 1.0 - (y - horizon) / depth.max(1.0);
            out.dashes.push(Dash {
                layer: t.layer,
                x: bounds.center().x + rng.range(-1.5, 1.5),
                y,
                half_w: bounds.width() * 0.5 * rng.range(0.5, 1.1) + rng.range(1.0, 2.5),
                thick: rng.range(1.0, 1.8),
                colour,
                level: 0.6 * fade.powf(1.3),
                phase: rng.range(0.0, std::f32::consts::TAU),
                neon: true,
            });
            k += 1.0;
            y += 2.4 + k * 0.45 * (h / 400.0);
        }
        out.signs.push(Sign { layer: t.layer, tubes, colour, phase, order });
    }

    // The towers' own light broken on the water under them.
    for t in s.towers.iter().filter(|t| matches!(t.layer, MID | NEAR)) {
        let (width, at) = (t.right - t.left, (t.left + t.right) * 0.5);
        if at < -reach || at > w + reach || !rng.chance(if t.layer == MID { 0.8 } else { 1.0 }) {
            continue;
        }
        let depth = ((horizon - t.top) * 0.55).min(promenade - 4.0 - horizon);
        let warm = [Color32::from_rgb(0xFF, 0xC0, 0x6A), Color32::from_rgb(0xFF, 0xE6, 0xBE), SODIUM];
        let mut y = horizon + 2.5 + rng.range(0.0, 2.0);
        let mut k = 0.0f32;
        while y < horizon + depth {
            let fade = 1.0 - (y - horizon) / depth.max(1.0);
            out.dashes.push(Dash {
                layer: t.layer,
                x: at + rng.range(-0.25, 0.25) * width,
                y,
                half_w: width * 0.5 * rng.range(0.25, 0.85),
                thick: rng.range(0.9, 1.7),
                colour: warm[(rng.next() % 3) as usize],
                level: 0.3 * fade.powf(1.4) * rng.range(0.5, 1.0),
                phase: rng.range(0.0, std::f32::consts::TAU),
                neon: false,
            });
            k += 1.0;
            y += 2.2 + k * 0.4 * (h / 400.0);
        }
    }

    // The sun's glints on the water, thicker toward its path.
    while out.sparkles.len() < 160 {
        let y = rng.range(horizon + 2.0, promenade - 3.0);
        let near = rng.chance(0.45);
        let x = if near { s.sun.0 + rng.range(-1.0, 1.0) * s.sun.2 * 1.6 } else { rng.range(-reach, w + reach) };
        let fade = 1.0 - (y - horizon) / (promenade - horizon);
        out.sparkles.push(Dash {
            layer: scene::SKY,
            x,
            y,
            half_w: rng.range(1.2, 4.5) * (1.4 - fade * 0.6),
            thick: rng.range(0.8, 1.4),
            colour: Color32::from_rgb(0xFF, 0xFF, 0xF4),
            level: rng.range(0.35, 0.8) * if near { 1.0 } else { 0.6 },
            phase: rng.range(0.0, std::f32::consts::TAU),
            neon: false,
        });
    }

    // A few bright stars, none near the moon.
    while out.bright.len() < 9 {
        let (x, y) = (rng.range(-reach, w + reach), rng.range(h * 0.06, horizon - h * 0.32));
        let (size, phase) = (rng.range(1.2, 2.0), rng.range(0.0, std::f32::consts::TAU));
        if ((x - s.sun.0).powi(2) + (y - s.sun.1).powi(2)).sqrt() > s.sun.2 * 2.4 {
            out.bright.push(Bright { x, y, size, phase });
        }
    }
    out
}

/// A rectangle of one colour from top to foot, no soft edge (a window a
/// few pixels across).
fn quad(pen: &mut Pen, r: Rect, top: Color32, foot: Color32) {
    let base = pen.vertex(r.left_top(), top);
    pen.vertex(r.right_top(), top);
    pen.vertex(r.right_bottom(), foot);
    pen.vertex(r.left_bottom(), foot);
    pen.mesh.add_triangle(base, base + 1, base + 2);
    pen.mesh.add_triangle(base, base + 2, base + 3);
}

/// A short dash of light on the water: soft at its ends and edges.
fn dash(pen: &mut Pen, x: f32, y: f32, half_w: f32, thick: f32, c: Color32) {
    let t = Color32::TRANSPARENT;
    let inner = half_w * 0.55;
    let base = pen.vertex(pos2(x - half_w, y), t);
    for cx in [x - inner, x + inner] {
        pen.vertex(pos2(cx, y - thick * 0.5), t);
        pen.vertex(pos2(cx, y), c);
        pen.vertex(pos2(cx, y + thick * 0.5), t);
    }
    pen.vertex(pos2(x + half_w, y), t);
    let (tip_l, top_l, mid_l, bot_l, top_r, mid_r, bot_r, tip_r) = (base, base + 1, base + 2, base + 3, base + 4, base + 5, base + 6, base + 7);
    for [a, b, c] in [
        [tip_l, top_l, mid_l],
        [tip_l, mid_l, bot_l],
        [top_l, top_r, mid_r],
        [top_l, mid_r, mid_l],
        [mid_l, mid_r, bot_r],
        [mid_l, bot_r, bot_l],
        [top_r, tip_r, mid_r],
        [mid_r, tip_r, bot_r],
    ] {
        pen.mesh.add_triangle(a, b, c);
    }
}

/// Pushes a group for what was drawn since `first`.
fn group(pen: &Pen, groups: &mut Vec<Group>, first: u32, order: Option<f32>, wave: Wave) {
    groups.push(Group { first, count: pen.mesh.vertices.len() as u32 - first, order, wave });
}

/// The bright stars by night and the sun's glints on the water by day (in
/// the sky's layer).
pub(super) fn stars(pen: &mut Pen, groups: &mut Vec<Group>, x: &Extras, pal: &Palette) {
    if pal.sunlit >= 1.0 {
        for d in &x.sparkles {
            let first = pen.mesh.vertices.len() as u32;
            dash(pen, d.x, d.y, d.half_w, d.thick, additive(d.colour, d.level));
            group(pen, groups, first, None, Wave::Twinkle(d.phase));
        }
    }
    if pal.stars <= 0.0 {
        return;
    }
    let c = Color32::from_rgb(0xF0, 0xEC, 0xFF);
    for s in &x.bright {
        let first = pen.mesh.vertices.len() as u32;
        pen.glow(pos2(s.x, s.y), vec2(s.size * 3.2, s.size * 3.2), additive(c, 0.32 * pal.stars));
        quad(pen, Rect::from_center_size(pos2(s.x, s.y), vec2(s.size, s.size)), additive(c, pal.stars), additive(c, pal.stars));
        group(pen, groups, first, None, Wave::Twinkle(s.phase));
    }
}

/// The window grids and the neon of `layer`'s towers.
pub(super) fn windows(pen: &mut Pen, groups: &mut Vec<Group>, x: &Extras, layer: usize, pal: &Palette) {
    if pal.pastel > 0.0 {
        // By day the grid is glass: a little darker than the face.
        let glass = Color32::from_rgb(0x2C, 0x4C, 0x6C);
        let first = pen.mesh.vertices.len() as u32;
        for win in x.windows.iter().filter(|w| w.layer == layer) {
            quad(pen, win.rect, alpha(glass, 0.3 * pal.pastel), alpha(glass, 0.18 * pal.pastel));
        }
        if pen.mesh.vertices.len() as u32 > first {
            group(pen, groups, first, None, Wave::Steady);
        }
    }
    let k = night(pal) * pal.window_level;
    if k > 0.0 {
        for win in x.windows.iter().filter(|w| w.layer == layer) {
            let first = pen.mesh.vertices.len() as u32;
            let c = hue_colour(win.hue);
            quad(pen, win.rect, alpha(c, win.level * k), alpha(c, win.level * k * 0.8));
            let wave = if win.toggles { Wave::Toggle(win.phase) } else { Wave::Glimmer(win.phase) };
            group(pen, groups, first, Some(win.order), wave);
        }
    }
    let k = neon_level(pal);
    if k <= 0.0 {
        return;
    }
    for sign in x.signs.iter().filter(|s| s.layer == layer) {
        let first = pen.mesh.vertices.len() as u32;
        for r in &sign.tubes {
            pen.glow(r.center(), r.size() * 0.5 + vec2(7.0, 7.0), additive(sign.colour, 0.34 * k));
        }
        let core = lerp_colour(sign.colour, Color32::WHITE, 0.4);
        for r in &sign.tubes {
            pen.rect(*r, alpha(core, 0.95 * k), alpha(core, 0.95 * k));
        }
        group(pen, groups, first, Some(sign.order), Wave::Neon(sign.phase));
    }
}

/// The light of `layer`'s towers and signs on the water.
pub(super) fn water(pen: &mut Pen, groups: &mut Vec<Group>, x: &Extras, layer: usize, pal: &Palette) {
    let (towers, signs) = (night(pal), neon_level(pal));
    for d in x.dashes.iter().filter(|d| d.layer == layer) {
        let k = if d.neon { signs } else { towers };
        if k <= 0.0 {
            continue;
        }
        let first = pen.mesh.vertices.len() as u32;
        dash(pen, d.x, d.y, d.half_w, d.thick, additive(d.colour, d.level * k));
        group(pen, groups, first, None, Wave::Shimmer(d.phase));
    }
}

/// The palms lit from behind by the city, each with a thin lit edge, drawn
/// before (under) the palms themselves.
pub(super) fn palms(pen: &mut Pen, s: &Scene, pal: &Palette) {
    let k = city(pal);
    if k <= 0.0 {
        return;
    }
    for (i, p) in s.palms.iter().enumerate() {
        let colour = if i % 2 == 0 { NEON } else { VIOLET };
        pen.glow(pos2(p.crown.0, p.crown.1 + s.h * 0.04), vec2(s.h * 0.24, s.h * 0.2), additive(colour, 0.1 * k));
    }
    let rim = additive(lerp_colour(rgb(pal.rim.0), NEON, 0.45), 0.42 * k);
    for p in &s.palms {
        let mut lit = p.clone();
        let shift = (1.0, -0.9);
        lit.foot = (lit.foot.0 + shift.0, lit.foot.1 + shift.1);
        lit.crown = (lit.crown.0 + shift.0, lit.crown.1 + shift.1);
        super::palm(pen, &lit, s.h, Ink::one(rim));
    }
}

/// A beam of light from `from` to `to`, `spread` wide at its far end:
/// bright along its middle, clear at its edges, fading as it goes.
fn beam(mesh: &mut Mesh, from: eframe::egui::Pos2, to: eframe::egui::Pos2, spread: f32, c: Color32, far: f32) {
    let along = (to - from).normalized();
    let across = vec2(-along.y, along.x);
    let t = Color32::TRANSPARENT;
    let base = mesh.vertices.len() as u32;
    for (p, col) in [(from - across * 1.2, t), (from, c), (from + across * 1.2, t)] {
        mesh.colored_vertex(p, col);
    }
    for (p, col) in [(to - across * spread, t), (to, c.gamma_multiply(far)), (to + across * spread, t)] {
        mesh.colored_vertex(p, col);
    }
    for [a, b, d] in [[0, 3, 4], [0, 4, 1], [1, 4, 5], [1, 5, 2]] {
        mesh.add_triangle(base + a, base + b, base + d);
    }
}

/// What moves in the sky, at the clock's moment `clock`, placed by `sky`:
/// the high clouds drifting, the searchlights' sweep, a plane's lights.
pub(super) fn sky_moving(pen: &mut Pen, g: &Geometry, clock: f32, sky: Place) {
    let (w, h, horizon) = (g.w, g.h, g.horizon);
    let reach = scene::SHIFT[0] + 12.0;
    let at = |x: f32, y: f32| pos2(x * sky.s + sky.d.x, y * sky.s + sky.d.y);
    // Clouds: long and soft, each at its own pace.
    for &(y, len, speed, start) in &[(0.1f32, 0.34f32, 2.6f32, 0.15f32), (0.17, 0.46, 1.7, 0.6), (0.3, 0.26, 3.6, 0.85)] {
        let len = len * w;
        let span = w + 2.0 * reach + len;
        let x0 = -reach - len + (start + clock * speed / span).rem_euclid(1.0) * span;
        let (a, b) = (at(x0, h * y), at(x0 + len, h * y));
        let c = additive(rgb(g.pal.clouds.0), (g.pal.clouds.1 * 1.25).min(1.0));
        pen.streak(a.y, a.x, b.x, h * 0.032 * sky.s, c, &|t| (std::f32::consts::PI * t).sin().max(0.0).powf(1.5));
    }
    // The searchlights: from behind downtown, up into the dark, slowly.
    let k = city(&g.pal);
    if k > 0.0 {
        for &(x, phase, lean) in &[(0.36f32, 0.0f32, -0.14f32), (0.66, 2.3, 0.16)] {
            let a = lean + 0.36 * (clock * 0.19 + phase).sin();
            let from = (w * x, horizon - h * 0.012);
            let top = h * 0.09;
            let len = (from.1 - top) / a.cos();
            let to = (from.0 + a.sin() * len, top);
            beam(&mut *pen.mesh, at(from.0, from.1), at(to.0, to.1), h * 0.06 * sky.s, additive(BEAM, 0.09 * k), 0.15);
        }
    }
    // A plane crossing high up: its strobe, its red and green lights.
    let f = (0.35 + clock / 46.0).rem_euclid(1.0);
    let p = at(-reach + f * (w + 2.0 * reach), h * (0.115 + 0.03 * f));
    let lights = 0.4 + 0.6 * k;
    pen.glow(p, vec2(1.8, 1.8) * sky.s, additive(Color32::from_rgb(0xFF, 0xF2, 0xE0), 0.7 * lights));
    pen.glow(p + vec2(-2.4, 0.4) * sky.s, vec2(1.6, 1.6) * sky.s, additive(Color32::from_rgb(0xFF, 0x40, 0x40), 0.8 * lights));
    pen.glow(p + vec2(2.4, 0.4) * sky.s, vec2(1.6, 1.6) * sky.s, additive(Color32::from_rgb(0x40, 0xFF, 0x90), 0.7 * lights));
    if (clock / 1.4 + 0.3).rem_euclid(1.0) < 0.07 {
        pen.glow(p, vec2(5.0, 5.0) * sky.s, additive(Color32::WHITE, 0.9));
    }
}

/// What moves over the city, placed by `mid`: from dusk to dawn, a
/// helicopter over the bay, its searchlight on the water.
pub(super) fn city_moving(pen: &mut Pen, g: &Geometry, clock: f32, mid: Place) {
    let (w, h, horizon) = (g.w, g.h, g.horizon);
    let at = |x: f32, y: f32| pos2(x * mid.s + mid.d.x, y * mid.s + mid.d.y);
    let heli = (w * (0.5 + 0.06 * (clock * 0.11).sin()), h * (0.2 + 0.025 * (clock * 0.22).sin()));
    let k = city(&g.pal);
    // By day it is a speck against the sky: it flies from dusk to dawn.
    if k <= 0.0 {
        return;
    }
    {
        let spot = (heli.0 + w * 0.03 * (clock * 0.29).sin(), horizon + h * 0.09);
        let light = Color32::from_rgb(0xE8, 0xF0, 0xFF);
        beam(&mut *pen.mesh, at(heli.0, heli.1 + 1.0), at(spot.0, spot.1), h * 0.04 * mid.s, additive(light, 0.11 * k), 0.35);
        pen.glow(at(spot.0, spot.1), vec2(h * 0.05, h * 0.014) * mid.s, additive(light, 0.28 * k));
    }
    let body = at(heli.0, heli.1);
    let dark = Color32::from_rgb(0x06, 0x05, 0x0C);
    quad(pen, Rect::from_center_size(body, vec2(4.0, 1.6) * mid.s), dark, dark);
    quad(pen, Rect::from_center_size(body + vec2(-3.4, -0.2) * mid.s, vec2(3.4, 0.7) * mid.s), dark, dark);
    let on = (clock / 1.1).rem_euclid(1.0) < 0.5;
    pen.glow(body + Vec2::new(0.0, -1.2) * mid.s, vec2(1.8, 1.8) * mid.s, additive(Color32::from_rgb(0xFF, 0x3A, 0x3A), if on { 0.9 } else { 0.25 }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skyline_scene::{Phase, Sky};

    fn scene_at(w: f32, h: f32) -> Scene {
        scene::generate(scene::SEED, w, h, super::super::RADIUS)
    }

    #[test]
    fn the_detail_is_the_same_each_time_and_leaves_the_city_as_it_was() {
        let s = scene_at(1000.0, 476.0);
        let before = s.clone();
        let a = extras(&s);
        assert_eq!(a, extras(&s));
        assert_eq!(s, before);
        // Rich, but bounded: the meshes stay small.
        assert!((200..6000).contains(&a.windows.len()), "{}", a.windows.len());
        assert!((3..=12).contains(&a.signs.len()), "{}", a.signs.len());
        assert!(a.dashes.len() < 2500, "{}", a.dashes.len());
        // No grid window where the city already lit a room, all above the
        // water, and each in its tower.
        for win in &a.windows {
            let rect = |l: &scene::Light| Rect::from_min_size(pos2(l.x, l.y), vec2(l.w, l.h));
            assert!(!s.lights.iter().any(|l| l.layer == win.layer && rect(l).intersects(win.rect)), "{win:?}");
            assert!(win.rect.bottom() < s.horizon && (0.0..=1.0).contains(&win.order));
            assert!(s.towers.iter().any(|t| t.layer == win.layer && t.left <= win.rect.left() && win.rect.right() <= t.right));
        }
        // The signs in the brand's colours, the light on the water under
        // the water line and over the promenade.
        assert!(a.signs.iter().all(|g| [NEON, VIOLET, ORANGE].contains(&g.colour) && g.tubes.iter().all(|r| r.bottom() < s.horizon)));
        assert!(a.dashes.iter().all(|d| d.y > s.horizon && d.y < s.promenade));
    }

    #[test]
    fn the_night_has_it_all_and_the_day_none_of_it() {
        let pal = |phase| super::super::palette(Sky { phase, rain: false });
        assert_eq!((night(&pal(Phase::Night)), neon_level(&pal(Phase::Night)), city(&pal(Phase::Night))), (1.0, 1.0, 1.0));
        assert_eq!((night(&pal(Phase::Day)), neon_level(&pal(Phase::Day)), city(&pal(Phase::Day))), (0.0, 0.0, 0.0));
        let dusk = pal(Phase::Dusk);
        assert!(night(&dusk) > 0.0 && night(&dusk) < 1.0 && neon_level(&dusk) > 0.9);
        assert_eq!(night(&pal(Phase::Dawn)), 0.0);
        // The glimmer and the neon stay lit, never dark, and settle back.
        for i in 0..400 {
            let t = i as f32 * 0.05;
            assert!((0.6..=1.0).contains(&glimmer(1.0, t)));
            assert!((0.3..=1.0).contains(&neon(2.0, t)));
        }
    }
}
