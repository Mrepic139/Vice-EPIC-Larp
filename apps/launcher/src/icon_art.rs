//! ViceLarp's mark, drawn in code at any size: an amber V, lit from above
//! like a sodium streetlight, on the launcher's dark rounded tile. The
//! window's icon (`ui::icon`) and the exe's own icon (what Explorer, the
//! taskbar and a shortcut show; `build.rs` puts it in the exe) are both
//! this drawing, so no image file is kept in the repository.
//!
//! `build.rs` includes this file as a module of its own: nothing here but
//! the tests may name the rest of the crate. The colours are the palette's
//! (`crate::palette`), written out; a test checks they still match.

/// The tile at its foot: the palette's `BG`.
pub const TILE_FOOT: [u8; 3] = [0x0E, 0x0D, 0x0C];
/// The tile at its head, a step lighter.
pub const TILE_HEAD: [u8; 3] = [0x2A, 0x26, 0x21];
/// The tile's outline: the palette's `EDGE`.
pub const EDGE: [u8; 3] = [0x3B, 0x37, 0x32];
/// The V at its head: the launcher's bright accent.
pub const V_HEAD: [u8; 3] = [0xFF, 0xB8, 0x45];
/// The V at its foot: the palette's `AMBER`.
pub const V_FOOT: [u8; 3] = [0xF5, 0xA5, 0x24];

/// The V, in the unit square (x right, y down): both arms are as thick and
/// parallel-sided, meeting in a flat foot.
const V: [(f32, f32); 7] = [
    (0.20, 0.22),
    (0.37, 0.22),
    (0.50, 0.5707),
    (0.63, 0.22),
    (0.80, 0.22),
    (0.585, 0.80),
    (0.415, 0.80),
];

/// The tile: inset from the edge, and its corners' radius.
const INSET: f32 = 0.035;
const RADIUS: f32 = 0.21;
/// How wide the outline is: about a pixel and a half on a small icon, a
/// hairline on a large one.
fn ring(size: usize) -> f32 {
    (1.5 / size as f32).max(0.012)
}
/// Samples a side for each pixel (16 in all), for smooth edges.
const SAMPLES: u32 = 4;

/// The mark, `size` × `size` pixels of straight-alpha RGBA, rows from the
/// top: what an icon's image and egui's `IconData` both take.
pub fn draw(size: u32) -> Vec<u8> {
    let n = size.max(1) as usize;
    let mut out = vec![0u8; n * n * 4];
    let step = 1.0 / (n as f32 * SAMPLES as f32);
    let ring = ring(n);
    for py in 0..n {
        for px in 0..n {
            // Premultiplied sums over the pixel's samples.
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 * SAMPLES as f32 + sx as f32 + 0.5) * step;
                    let y = (py as f32 * SAMPLES as f32 + sy as f32 + 0.5) * step;
                    if let Some(c) = colour_at(x, y, ring) {
                        for (s, v) in sum.iter_mut().zip([c[0], c[1], c[2]]) {
                            *s += v;
                        }
                        sum[3] += 1.0;
                    }
                }
            }
            let cover = sum[3] / (SAMPLES * SAMPLES) as f32;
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
fn colour_at(x: f32, y: f32, ring: f32) -> Option<[f32; 3]> {
    let edge = tile_distance(x, y);
    if edge > 0.0 {
        return None;
    }
    if inside(&V, x, y) {
        let t = ((y - 0.22) / (0.80 - 0.22)).clamp(0.0, 1.0);
        return Some(mix(V_HEAD, V_FOOT, t));
    }
    let mut c = mix(TILE_HEAD, TILE_FOOT, y.clamp(0.0, 1.0));
    // The streetlight's glow behind the V's head.
    let (dx, dy) = (x - 0.5, (y - 0.30) * 1.25);
    let glow = (1.0 - (dx * dx + dy * dy).sqrt() / 0.46).clamp(0.0, 1.0);
    let glow = glow * glow * 0.16;
    let amber = unit(V_FOOT);
    for (v, a) in c.iter_mut().zip(amber) {
        *v += (a - *v) * glow;
    }
    if edge > -ring {
        let e = unit(EDGE);
        for (v, a) in c.iter_mut().zip(e) {
            *v += (a - *v) * 0.85;
        }
    }
    Some(c)
}

/// Signed distance to the tile's rounded square: negative inside.
fn tile_distance(x: f32, y: f32) -> f32 {
    let half = 0.5 - INSET;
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

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [f32; 3] {
    let (a, b) = (unit(a), unit(b));
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette;

    #[test]
    fn the_marks_colours_are_the_palettes() {
        assert_eq!(TILE_FOOT, palette::BG);
        assert_eq!(EDGE, palette::EDGE);
        assert_eq!(V_FOOT, palette::AMBER);
    }

    #[test]
    fn the_mark_is_a_lit_v_on_a_dark_tile_at_every_icon_size() {
        for size in [16u32, 24, 32, 48, 64, 128, 256] {
            let px = draw(size);
            let n = size as usize;
            assert_eq!(px.len(), n * n * 4);
            let at = |x: f32, y: f32| {
                let (x, y) = ((x * n as f32) as usize, (y * n as f32) as usize);
                let i = (y * n + x) * 4;
                [px[i], px[i + 1], px[i + 2], px[i + 3]]
            };
            // The corners are clear, the tile is opaque and dark, the V amber.
            assert_eq!(at(0.0, 0.0)[3], 0, "{size}");
            assert_eq!(at(0.999, 0.999)[3], 0, "{size}");
            // Under the V's foot, inside the outline.
            let tile = at(0.5, 0.84);
            assert_eq!(tile[3], 255, "{size}");
            assert!(tile[0] < 0x30 && tile[1] < 0x30, "{size}: {tile:?}");
            let v = at(0.5, 0.74);
            assert_eq!(v[3], 255, "{size}");
            assert!(v[0] > 0xE0 && v[1] > 0x90 && v[2] < 0x60, "{size}: {v:?}");
        }
    }
}
