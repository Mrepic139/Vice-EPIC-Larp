//! ViceLarp's mark, drawn in code at any size: a V, one arm white and one
//! neon pink to violet, before a striped synthwave sun setting behind a
//! skyline and palms over a glowing grid, on a dark tile ringed pink to
//! violet. The window's icon (`ui::icon`), the launcher's own logo and the
//! exe's icon (what Explorer, the taskbar and a shortcut show; `build.rs`
//! puts it in the exe) are all this drawing, so no image file is kept in the
//! repository. Small sizes leave the fine detail out and stay sharp.
//!
//! `build.rs` includes this file as a module of its own: nothing here but
//! the tests may name the rest of the crate.

/// The sky at the top, and low near the horizon.
pub const SKY_TOP: [u8; 3] = [0x15, 0x06, 0x1F];
pub const SKY_LOW: [u8; 3] = [0x3E, 0x0B, 0x4A];
/// The ground under the horizon.
pub const GROUND: [u8; 3] = [0x0A, 0x03, 0x10];
/// The sun at its top, and at the horizon.
pub const SUN_TOP: [u8; 3] = [0xFF, 0x6C, 0xA0];
pub const SUN_LOW: [u8; 3] = [0xB4, 0x1E, 0xDC];
/// The city, a shade lighter than the night.
pub const SKYLINE: [u8; 3] = [0x1F, 0x06, 0x30];
/// The palms, nearly black.
pub const PALM: [u8; 3] = [0x11, 0x03, 0x19];
/// The V's white arm, at its head and foot.
pub const WHITE: [u8; 3] = [0xF8, 0xF3, 0xF7];
pub const WHITE_FOOT: [u8; 3] = [0xE4, 0xD8, 0xEE];
/// The neon: the other arm, the ring and the grid run from pink to violet.
pub const PINK: [u8; 3] = [0xFF, 0x3E, 0xBF];
pub const VIOLET: [u8; 3] = [0x8C, 0x2B, 0xFF];
/// The ink round the V and inside the ring.
pub const INK: [u8; 3] = [0x0B, 0x03, 0x10];

/// The V's two arms in the unit square (x right, y down): as thick and
/// parallel-sided, meeting in a flat foot. The white arm lies over the
/// other one.
pub const WHITE_ARM: [(f32, f32); 4] = [(0.165, V_TOP), (0.345, V_TOP), (0.59, V_FOOT), (0.41, V_FOOT)];
pub const NEON_ARM: [(f32, f32); 4] = [(0.655, V_TOP), (0.835, V_TOP), (0.59, V_FOOT), (0.41, V_FOOT)];
pub const V_TOP: f32 = 0.20;
pub const V_FOOT: f32 = 0.825;

/// The tile: inset from the edge, and its corners' radius.
pub const INSET: f32 = 0.035;
pub const RADIUS: f32 = 0.21;

/// The horizon, and the sun on it.
pub const HORIZON: f32 = 0.70;
pub const SUN: (f32, f32) = (0.5, 0.47);
pub const SUN_R: f32 = 0.30;
pub const HALO: f32 = 0.085;

/// The city: each building's left, right and roof, standing on the horizon.
pub const BUILDINGS: [(f32, f32, f32); 12] = [
    (0.13, 0.19, 0.62),
    (0.19, 0.24, 0.575),
    (0.24, 0.285, 0.64),
    (0.285, 0.345, 0.55),
    (0.345, 0.40, 0.61),
    (0.40, 0.46, 0.565),
    (0.54, 0.60, 0.59),
    (0.60, 0.64, 0.53),
    (0.64, 0.70, 0.60),
    (0.70, 0.755, 0.555),
    (0.755, 0.81, 0.63),
    (0.81, 0.87, 0.585),
];

/// A palm: the foot of its trunk, its crown, and how big it is.
pub struct Palm {
    pub foot: (f32, f32),
    pub crown: (f32, f32),
    pub scale: f32,
}

pub const PALMS: [Palm; 4] = [
    Palm {
        foot: (0.19, 0.71),
        crown: (0.225, 0.465),
        scale: 1.0,
    },
    Palm {
        foot: (0.295, 0.71),
        crown: (0.28, 0.55),
        scale: 0.72,
    },
    Palm {
        foot: (0.81, 0.71),
        crown: (0.775, 0.455),
        scale: 1.0,
    },
    Palm {
        foot: (0.705, 0.71),
        crown: (0.72, 0.545),
        scale: 0.72,
    },
];

/// Where a palm's fronds point, in degrees (0 right, -90 up).
pub const FRONDS: [f32; 10] = [
    -176.0, -150.0, -124.0, -100.0, -78.0, -54.0, -28.0, -4.0, 20.0, 158.0,
];

/// Samples a side for each pixel, for smooth edges: 64 in all at the icon
/// sizes, where every edge pixel shows, 16 from there up.
fn samples(size: usize) -> u32 {
    if size <= 64 { 8 } else { 4 }
}

/// What a size can show, and how thick its lines are.
struct Look {
    /// The tile's inset, and the V's head and foot: on whole pixels at the
    /// small sizes, so their edges are sharp lines and not grey rows.
    inset: f32,
    v_top: f32,
    v_foot: f32,
    /// How much of the sun's light is left (a small mark's sun is dimmed,
    /// so the V stands clear of it).
    sun: f32,
    ring: f32,
    gap: f32,
    outline: f32,
    seam: f32,
    stripes: bool,
    skyline: bool,
    palms: bool,
    grid: bool,
}

impl Look {
    fn at(size: usize) -> Look {
        let px = 1.0 / size as f32;
        let small = size < 48;
        let snap = |v: f32| if small { (v * size as f32).round() * px } else { v };
        Look {
            inset: if small { snap(INSET).max(px * 0.5) } else { INSET },
            v_top: snap(V_TOP),
            v_foot: snap(V_FOOT),
            sun: if size < 24 {
                0.5
            } else if size < 32 {
                0.75
            } else {
                1.0
            },
            // One whole pixel at the small sizes.
            ring: if small { px } else { (1.5 * px).max(0.014) },
            gap: if size >= 48 {
                (1.0 * px).max(0.010)
            } else {
                0.0
            },
            outline: if size < 24 { 0.8 * px } else { (1.2 * px).max(0.016) },
            seam: if size < 24 { 0.7 * px } else { (0.9 * px).max(0.011) },
            stripes: size >= 32,
            skyline: size >= 48,
            palms: size >= 96,
            grid: size >= 64,
        }
    }
}

/// The mark, `size` × `size` pixels of straight-alpha RGBA, rows from the
/// top: what an icon's image and egui's `IconData` both take.
pub fn draw(size: u32) -> Vec<u8> {
    let n = size.max(1) as usize;
    let mut out = vec![0u8; n * n * 4];
    let side = samples(n);
    let step = 1.0 / (n as f32 * side as f32);
    let look = Look::at(n);
    for py in 0..n {
        for px in 0..n {
            // Premultiplied sums over the pixel's samples.
            let mut sum = [0.0f32; 4];
            for sy in 0..side {
                for sx in 0..side {
                    let x = (px as f32 * side as f32 + sx as f32 + 0.5) * step;
                    let y = (py as f32 * side as f32 + sy as f32 + 0.5) * step;
                    if let Some(c) = colour_at(x, y, &look) {
                        for (s, v) in sum.iter_mut().zip(c) {
                            *s += v;
                        }
                        sum[3] += 1.0;
                    }
                }
            }
            let cover = sum[3] / (side * side) as f32;
            if cover <= 0.0 {
                continue;
            }
            let at = (py * n + px) * 4;
            for k in 0..3 {
                out[at + k] = (sum[k] / sum[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            out[at + 3] = (cover * 255.0).round() as u8;
        }
    }
    out
}

/// The colour (0..1 each) at a point of the unit square, or `None` off the
/// tile.
fn colour_at(x: f32, y: f32, look: &Look) -> Option<[f32; 3]> {
    let edge = tile_distance_inset(x, y, look.inset);
    if edge > 0.0 {
        return None;
    }
    if edge > -look.ring {
        // The ring: pink at the top left to violet at the bottom right.
        return Some(blend(
            unit(PINK),
            unit(VIOLET),
            ((x + y) * 0.5).clamp(0.0, 1.0),
        ));
    }
    if edge > -look.ring - look.gap {
        return Some(unit(INK));
    }
    if let Some(c) = the_v(x, y, look) {
        return Some(c);
    }
    Some(scene(x, y, look))
}

/// The V, its seam and its outline, or `None` beside it.
fn the_v(x: f32, y: f32, look: &Look) -> Option<[f32; 3]> {
    let reach = look.outline;
    if !(WHITE_ARM[0].0 - reach..=NEON_ARM[1].0 + reach).contains(&x)
        || !(look.v_top - reach..=look.v_foot + reach).contains(&y)
    {
        return None;
    }
    // The arms, their head and foot on this size's pixel rows.
    let row = |p: (f32, f32)| (p.0, if p.1 == V_TOP { look.v_top } else { look.v_foot });
    let (white_arm, neon_arm) = (WHITE_ARM.map(row), NEON_ARM.map(row));
    let t = ((y - look.v_top) / (look.v_foot - look.v_top)).clamp(0.0, 1.0);
    if inside(&white_arm, x, y) {
        return Some(blend(unit(WHITE), unit(WHITE_FOOT), t));
    }
    let to_white = polygon_distance(&white_arm, x, y);
    if inside(&neon_arm, x, y) {
        // A dark seam where the neon arm goes under the white one.
        if to_white < look.seam {
            return Some(unit(INK));
        }
        return Some(blend(unit(PINK), unit(VIOLET), t));
    }
    (to_white.min(polygon_distance(&neon_arm, x, y)) < look.outline).then(|| unit(INK))
}

/// Everything behind the V.
fn scene(x: f32, y: f32, look: &Look) -> [f32; 3] {
    let mut c = if y >= HORIZON {
        ground(x, y, look)
    } else {
        sky(x, y, look)
    };
    if look.palms && PALMS.iter().any(|p| palm_at(p, x, y)) {
        c = unit(PALM);
    }
    c
}

fn sky(x: f32, y: f32, look: &Look) -> [f32; 3] {
    let mut c = blend(
        unit(SKY_TOP),
        unit(SKY_LOW),
        (y / HORIZON).clamp(0.0, 1.0).powf(1.6),
    );
    let d = ((x - SUN.0).powi(2) + (y - SUN.1).powi(2)).sqrt();
    if d < SUN_R {
        if !(look.stripes && in_stripe(y)) {
            let top = SUN.1 - SUN_R;
            let lit = blend(
                unit(SUN_TOP),
                unit(SUN_LOW),
                ((y - top) / (HORIZON - top)).clamp(0.0, 1.0),
            );
            c = blend(c, lit, look.sun);
        }
    } else if d < SUN_R + HALO {
        let glow = (1.0 - (d - SUN_R) / HALO).powi(2) * 0.38 * look.sun;
        c = blend(c, unit(PINK), glow);
    }
    if look.skyline
        && BUILDINGS
            .iter()
            .any(|&(l, r, roof)| x >= l && x < r && y >= roof)
    {
        c = unit(SKYLINE);
    }
    c
}

/// The gaps across the sun's lower half, wider toward the horizon: the
/// `k`th one's middle and half its height.
pub const STRIPES: usize = 6;
pub fn stripe(k: usize) -> (f32, f32) {
    (0.43 + k as f32 * 0.046, 0.0045 + k as f32 * 0.0026)
}

fn in_stripe(y: f32) -> bool {
    (0..STRIPES).any(|k| {
        let (at, half) = stripe(k);
        (y - at).abs() < half
    })
}

/// The grid: half a line's thickness, how far under the horizon each line
/// across lies, how many lines run toward the sun on each side of the middle
/// one, and how far apart they are at the tile's foot.
pub const GRID_LINE: f32 = 0.0035;
pub const GRID_ACROSS: [f32; 6] = [0.012, 0.03, 0.055, 0.09, 0.14, 0.21];
pub const GRID_TOWARD: i32 = 6;
pub const GRID_SPREAD: f32 = 0.13;

/// The ground, and its grid running to the sun.
fn ground(x: f32, y: f32, look: &Look) -> [f32; 3] {
    let c = unit(GROUND);
    if !look.grid {
        return c;
    }
    let depth = (y - HORIZON) / (1.0 - HORIZON);
    let line = GRID_LINE;
    let across = GRID_ACROSS
        .iter()
        .any(|&at| (y - HORIZON - at).abs() < line);
    let toward = (-GRID_TOWARD..=GRID_TOWARD).any(|j| {
        let lx = 0.5 + j as f32 * GRID_SPREAD * depth;
        (x - lx).abs() < line
    });
    if across || toward {
        let neon = blend(unit(PINK), unit(VIOLET), (x).clamp(0.0, 1.0));
        return blend(c, neon, 0.25 + 0.45 * depth.sqrt());
    }
    c
}

/// Whether a point is on a palm: its trunk or a frond.
fn palm_at(p: &Palm, x: f32, y: f32) -> bool {
    let s = p.scale;
    let reach = 0.14 * s;
    if x < p.crown.0 - reach || x > p.crown.0 + reach || y < p.crown.1 - 0.07 * s || y > p.foot.1 {
        return false;
    }
    // The trunk, leaning and thinning to the crown.
    let bend = (
        p.foot.0 + (p.crown.0 - p.foot.0) * 0.3 + 0.018 * s,
        (p.foot.1 + p.crown.1) * 0.5,
    );
    if near_curve(
        p.foot,
        bend,
        p.crown,
        |t| (0.0075 + (0.0045 - 0.0075) * t) * s,
        x,
        y,
    ) {
        return true;
    }
    FRONDS.iter().any(|&deg| {
        let (dy, dx) = deg.to_radians().sin_cos();
        let len = 0.105 * s;
        let mid = (
            p.crown.0 + dx * len * 0.55,
            p.crown.1 + dy * len * 0.55 - 0.02 * s,
        );
        let tip = (
            p.crown.0 + dx * len,
            p.crown.1 + dy * len + 0.055 * s * dx.abs(),
        );
        // A leaf: narrow at the crown, full in the middle, to a point.
        let leaf =
            |t: f32| 0.0135 * s * (0.25 + (std::f32::consts::PI * t).sin()) * (1.0 - 0.55 * t);
        near_curve(p.crown, mid, tip, leaf, x, y)
    })
}

/// Whether a point is within a quadratic curve's thickness, the curve as
/// thick as `width` says at each point along it (0 at its start, 1 at its end).
fn near_curve(
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    width: impl Fn(f32) -> f32,
    x: f32,
    y: f32,
) -> bool {
    const PARTS: usize = 6;
    let at = |t: f32| {
        let u = 1.0 - t;
        (
            u * u * a.0 + 2.0 * u * t * b.0 + t * t * c.0,
            u * u * a.1 + 2.0 * u * t * b.1 + t * t * c.1,
        )
    };
    let mut prev = a;
    for i in 1..=PARTS {
        let next = at(i as f32 / PARTS as f32);
        let (d, u) = segment_distance(prev, next, x, y);
        let t = (i as f32 - 1.0 + u) / PARTS as f32;
        if d < width(t) {
            return true;
        }
        prev = next;
    }
    false
}

/// The distance from a point to a segment, and how far along it the nearest
/// point is (0..1).
fn segment_distance(a: (f32, f32), b: (f32, f32), x: f32, y: f32) -> (f32, f32) {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len = vx * vx + vy * vy;
    let u = if len > 0.0 {
        (((x - a.0) * vx + (y - a.1) * vy) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (px, py) = (a.0 + vx * u, a.1 + vy * u);
    (((x - px).powi(2) + (y - py).powi(2)).sqrt(), u)
}

/// The distance from a point to a polygon's edges.
fn polygon_distance(poly: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut best = f32::MAX;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        best = best.min(segment_distance(poly[j], poly[i], x, y).0);
        j = i;
    }
    best
}

/// Signed distance to the tile's rounded square: negative inside.
pub fn tile_distance(x: f32, y: f32) -> f32 {
    tile_distance_inset(x, y, INSET)
}

fn tile_distance_inset(x: f32, y: f32, inset: f32) -> f32 {
    let half = 0.5 - inset;
    let dx = (x - 0.5).abs() - (half - RADIUS);
    let dy = (y - 0.5).abs() - (half - RADIUS);
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    outside + dx.max(dy).min(0.0) - RADIUS
}

/// Even-odd test: whether `(x, y)` is inside the polygon.
fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut odd = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_a_white_and_neon_v_at_every_icon_size() {
        for size in [16u32, 20, 24, 32, 48, 64, 128, 256] {
            let px = draw(size);
            let n = size as usize;
            assert_eq!(px.len(), n * n * 4);
            let at = |x: f32, y: f32| {
                let (x, y) = ((x * n as f32) as usize, (y * n as f32) as usize);
                let i = (y * n + x) * 4;
                [px[i], px[i + 1], px[i + 2], px[i + 3]]
            };
            // The corners are clear.
            assert_eq!(at(0.0, 0.0)[3], 0, "{size}");
            assert_eq!(at(0.999, 0.999)[3], 0, "{size}");
            // The white arm.
            let white = at(0.34, 0.40);
            assert_eq!(white[3], 255, "{size}");
            assert!(white.iter().take(3).all(|&v| v > 0xC0), "{size}: {white:?}");
            // The neon arm: pink to violet, no green in it.
            let neon = at(0.66, 0.40);
            assert_eq!(neon[3], 255, "{size}");
            assert!(
                neon[0] > 0xB0 && neon[2] > 0xB0 && neon[1] < 0x70,
                "{size}: {neon:?}"
            );
            // The night beside the V's foot, inside the ring.
            let night = at(0.30, 0.80);
            assert_eq!(night[3], 255, "{size}");
            assert!(night[0] < 0x30 && night[1] < 0x20, "{size}: {night:?}");
        }
    }

    /// How bright a pixel looks, 0 to 1.
    fn luma(p: [u8; 4]) -> f32 {
        (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0
    }

    #[test]
    fn at_the_small_sizes_the_v_stands_clear_of_the_tile() {
        for size in [16u32, 20, 24, 32, 48] {
            let px = draw(size);
            let n = size as usize;
            let at = |x: usize, y: usize| {
                let i = (y * n + x) * 4;
                [px[i], px[i + 1], px[i + 2], px[i + 3]]
            };
            let look = Look::at(n);
            let row = ((look.v_top + look.v_foot) * 0.5 * n as f32) as usize;
            let lumas: Vec<f32> = (0..n).map(|x| luma(at(x, row))).collect();
            // Across the V's middle row: the white arm is the brightest
            // thing by far, and the tile between the arms is dark.
            let white = lumas.iter().cloned().fold(0.0, f32::max);
            assert!(white > 0.8, "{size}: {white}");
            let between = lumas[n / 2];
            assert!(white - between > 0.45, "{size}: white {white} on {between}");
            // The neon arm is on the right half, and clear of the tile too.
            let neon = (n / 2..n).map(|x| at(x, row)).find(|p| p[0] > 0x90 && p[1] < 0x80 && p[2] > 0x80);
            let neon = neon.unwrap_or_else(|| panic!("{size}: no neon arm on row {row}"));
            assert!(luma(neon) - between > 0.08, "{size}: neon {} on {between}", luma(neon));
            // The head and the foot of the V are whole rows: the row above
            // the head holds none of the white.
            let head = (look.v_top * n as f32).round() as usize;
            let above = (0..n).map(|x| luma(at(x, head - 1))).fold(0.0, f32::max);
            let on = (0..n).map(|x| luma(at(x, head))).fold(0.0, f32::max);
            assert!(on > 0.6 && on - above > 0.2, "{size}: head {on}, above it {above}");
            // The ring's left edge is one clear pixel on the tile's middle row.
            let edge = (look.inset * n as f32).round() as usize;
            let ring = at(edge, n / 2);
            assert!(ring[3] == 255 && ring[0] > 0xA0 && ring[2] > 0x90, "{size}: {ring:?}");
        }
    }

    #[test]
    fn the_sun_sets_behind_the_v_in_stripes() {
        let n = 256usize;
        let px = draw(n as u32);
        let at = |x: f32, y: f32| {
            let i = ((y * n as f32) as usize * n + (x * n as f32) as usize) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        // Lit beside the V's head, a gap across its lower half.
        let sun = at(0.5, 0.25);
        assert!(sun[0] > 0xE0 && sun[1] > 0x50, "{sun:?}");
        let gap = at(0.5, 0.43);
        assert!(gap[0] < 0x60, "{gap:?}");
    }
}
