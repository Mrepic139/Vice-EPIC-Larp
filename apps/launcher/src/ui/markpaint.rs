//! The mark (`crate::icon_art`) as shapes instead of pixels: the same
//! geometry and colours, turned into one mesh with soft edges, so it is
//! sharp at any size and on any display scale, and each part can be drawn
//! part of the way (the welcome draws the ring closed, the sun up, the
//! skyline, the grid and the V's two arms one after another). The window's
//! bar draws it whole with this too.

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Vec2, pos2, vec2};

use crate::icon_art as art;

/// How far each part of the mark is drawn, 0 (not at all) to 1 (whole).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    /// The dark tile and everything on it but the V and the ring: its fade.
    pub tile: f32,
    /// The ring, closing from the foot up both sides to the top.
    pub ring: f32,
    /// The sun, rising from behind the horizon.
    pub sun: f32,
    /// The buildings, rising one after another.
    pub skyline: f32,
    /// The grid, running out from the horizon.
    pub grid: f32,
    pub palms: f32,
    /// The V's white arm, drawn from its head to the foot, and the neon
    /// arm, drawn from the foot up.
    pub white: f32,
    pub neon: f32,
}

impl Parts {
    pub const WHOLE: Parts = Parts {
        tile: 1.0,
        ring: 1.0,
        sun: 1.0,
        skyline: 1.0,
        grid: 1.0,
        palms: 1.0,
        white: 1.0,
        neon: 1.0,
    };
}

type Rgba = [f32; 4];

fn rgb(c: [u8; 3]) -> Rgba {
    [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0]
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn faded(c: Rgba, alpha: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * alpha.clamp(0.0, 1.0)]
}

/// 0 below `from`, 1 above `to`, smooth between: detail that comes in with
/// size instead of popping.
fn detail(px: f32, from: f32, to: f32) -> f32 {
    let t = ((px - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A mesh being put together in the unit square of `rect`.
struct Canvas {
    mesh: Mesh,
    rect: Rect,
    /// The soft edge's width in points: one pixel.
    feather: f32,
    opacity: f32,
}

impl Canvas {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.rect.left() + x * self.rect.width(), self.rect.top() + y * self.rect.height())
    }

    /// A length of the unit square in points.
    fn len(&self, v: f32) -> f32 {
        v * self.rect.width()
    }

    fn colour(&self, c: Rgba) -> Color32 {
        let a = (c[3] * self.opacity).clamp(0.0, 1.0);
        let ch = |v: f32| (v.clamp(0.0, 1.0) * a * 255.0).round() as u8;
        Color32::from_rgba_premultiplied(ch(c[0]), ch(c[1]), ch(c[2]), (a * 255.0).round() as u8)
    }

    fn vertex(&mut self, p: Pos2, c: Rgba) -> u32 {
        let i = self.mesh.vertices.len() as u32;
        let c = self.colour(c);
        self.mesh.colored_vertex(p, c);
        i
    }

    /// A convex polygon (in points) with a soft edge; `colour` says each
    /// corner's, and the mesh shades between them, so a colour that runs
    /// evenly across the shape is exact.
    fn poly(&mut self, pts: &[Pos2], colour: &dyn Fn(Pos2) -> Rgba) {
        let mut clean: Vec<Pos2> = Vec::with_capacity(pts.len());
        for &p in pts {
            if clean.last().is_none_or(|q| q.distance(p) > 1e-3) {
                clean.push(p);
            }
        }
        while clean.len() > 1 && clean[0].distance(clean[clean.len() - 1]) <= 1e-3 {
            clean.pop();
        }
        let n = clean.len();
        if n < 3 {
            return;
        }
        let area: f32 = (0..n)
            .map(|i| {
                let (a, b) = (clean[i], clean[(i + 1) % n]);
                a.x * b.y - b.x * a.y
            })
            .sum();
        if area.abs() < 1e-4 {
            return;
        }
        let sign = area.signum();
        let outward = |d: Vec2| vec2(d.y, -d.x) * sign;
        let f = self.feather * 0.5;
        let centre = clean.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n as f32;
        let centre = centre.to_pos2();
        let hub = self.vertex(centre, colour(centre));
        let first = self.mesh.vertices.len() as u32;
        for i in 0..n {
            let (prev, cur, next) = (clean[(i + n - 1) % n], clean[i], clean[(i + 1) % n]);
            let (n0, n1) = (outward((cur - prev).normalized()), outward((next - cur).normalized()));
            let mut m = n0 + n1;
            let len = m.length();
            m = if len < 1e-4 {
                n0
            } else {
                let m = m / len;
                // A sharp corner's point reaches no further than twice the edge.
                m / m.dot(n0).max(0.5)
            };
            let c = colour(cur);
            // Never pulled in past the middle, however small the shape.
            let pull = f.min(cur.distance(centre) * 0.5);
            self.vertex(cur - m * pull, c);
            self.vertex(cur + m * f, faded(c, 0.0));
        }
        for i in 0..n as u32 {
            let j = (i + 1) % n as u32;
            let (a, ao, b, bo) = (first + 2 * i, first + 2 * i + 1, first + 2 * j, first + 2 * j + 1);
            self.mesh.add_triangle(hub, a, b);
            self.mesh.add_triangle(a, ao, bo);
            self.mesh.add_triangle(a, bo, b);
        }
    }

    /// A line through `pts` (in points), as thick as twice each point's
    /// half-width, with soft sides. One thinner than a pixel is drawn a
    /// pixel thick and fainter, as it would cover.
    fn ribbon(&mut self, pts: &[(Pos2, f32)], colour: &dyn Fn(usize, Pos2) -> Rgba) {
        if pts.len() < 2 {
            return;
        }
        let f = self.feather;
        let mut rows = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let before = pts[i.saturating_sub(1)].0;
            let after = pts[(i + 1).min(pts.len() - 1)].0;
            let d = (after - before).normalized();
            if !d.x.is_finite() || !d.y.is_finite() || d == Vec2::ZERO {
                return;
            }
            let normal = vec2(d.y, -d.x);
            let (p, half) = pts[i];
            let mut c = colour(i, p);
            let mut half = half.max(0.0);
            if half * 2.0 < f {
                c = faded(c, half * 2.0 / f);
                half = f * 0.5;
            }
            let inner = half - f * 0.5;
            let outer = half + f * 0.5;
            let clear = faded(c, 0.0);
            rows.push([
                self.vertex(p - normal * outer, clear),
                self.vertex(p - normal * inner, c),
                self.vertex(p + normal * inner, c),
                self.vertex(p + normal * outer, clear),
            ]);
        }
        for w in rows.windows(2) {
            for k in 0..3 {
                self.mesh.add_triangle(w[0][k], w[0][k + 1], w[1][k + 1]);
                self.mesh.add_triangle(w[0][k], w[1][k + 1], w[1][k]);
            }
        }
    }
}

/// The part of a convex polygon where `a*x + b*y + c >= 0`.
fn clip(pts: &[Pos2], a: f32, b: f32, c: f32) -> Vec<Pos2> {
    let side = |p: Pos2| a * p.x + b * p.y + c;
    let mut out = Vec::with_capacity(pts.len() + 2);
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            out.push(p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            let t = sp / (sp - sq);
            out.push(p + (q - p) * t);
        }
    }
    out
}

/// The part of a convex polygon between two heights.
fn between(pts: &[Pos2], top: f32, bottom: f32) -> Vec<Pos2> {
    clip(&clip(pts, 0.0, 1.0, -top), 0.0, -1.0, bottom)
}

/// A convex polygon grown by `by` on every side.
fn grown(pts: &[Pos2], by: f32) -> Vec<Pos2> {
    let n = pts.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let sign = if area < 0.0 { -1.0 } else { 1.0 };
    (0..n)
        .map(|i| {
            let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let out = |d: Vec2| vec2(d.y, -d.x) * sign;
            let (n0, n1) = (out((cur - prev).normalized()), out((next - cur).normalized()));
            let m = (n0 + n1).normalized();
            cur + m * (by / m.dot(n0).max(0.5))
        })
        .collect()
}

/// The tile's outline in the unit square, `inset` in from its edge: a
/// closed run of points from the middle of the foot, by the left side, over
/// the top and back down the right.
fn outline(inset: f32) -> Vec<(f32, f32)> {
    const STEPS: usize = 12;
    let half = 0.5 - art::INSET - inset;
    let r = (art::RADIUS - inset).max(0.0);
    let flat = half - r;
    let mut pts = vec![(0.5, 0.5 + half)];
    // Each corner's middle, and the angle its arc starts at (y down).
    for (cx, cy, start) in [
        (0.5 - flat, 0.5 + flat, 90.0f32),
        (0.5 - flat, 0.5 - flat, 180.0),
        (0.5 + flat, 0.5 - flat, 270.0),
        (0.5 + flat, 0.5 + flat, 0.0),
    ] {
        for i in 0..=STEPS {
            let a = (start + 90.0 * i as f32 / STEPS as f32).to_radians();
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts.push((0.5, 0.5 + half));
    pts
}

/// Half the tile's width at height `y`, `inset` in from its edge.
fn half_width(y: f32, inset: f32) -> f32 {
    let half = 0.5 - art::INSET - inset;
    let r = (art::RADIUS - inset).max(0.0);
    let dy = (y - 0.5).abs() - (half - r);
    if dy <= 0.0 {
        half
    } else if dy >= r {
        0.0
    } else {
        (half - r) + (r * r - dy * dy).sqrt()
    }
}

/// The run of `pts` from `from` to `to` of its length (0 to 1 each).
fn part_of(pts: &[Pos2], from: f32, to: f32) -> Vec<Pos2> {
    let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    let (from, to) = (from.clamp(0.0, 1.0) * total, to.clamp(0.0, 1.0) * total);
    let mut out = Vec::new();
    let mut walked = 0.0;
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        let (a, b) = (walked, walked + len);
        if b >= from && a <= to && len > 0.0 {
            let (s, e) = ((from.max(a) - a) / len, (to.min(b) - a) / len);
            if out.is_empty() {
                out.push(w[0] + (w[1] - w[0]) * s);
            }
            out.push(w[0] + (w[1] - w[0]) * e);
        }
        walked = b;
    }
    out
}

fn quadratic(a: (f32, f32), b: (f32, f32), c: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * a.0 + 2.0 * u * t * b.0 + t * t * c.0,
        u * u * a.1 + 2.0 * u * t * b.1 + t * t * c.1,
    )
}

/// The mark's mesh in `rect` (points), `parts` of it drawn, at `opacity`.
/// `pixels_per_point` sets the soft edge to one pixel.
pub fn mesh(rect: Rect, parts: &Parts, opacity: f32, pixels_per_point: f32) -> Mesh {
    let mut cv = Canvas {
        mesh: Mesh::default(),
        rect,
        feather: 1.0 / pixels_per_point.max(0.1),
        opacity,
    };
    if opacity <= 0.0 || rect.width() < 2.0 {
        return cv.mesh;
    }
    // How many pixels across: what a size can show comes in with it.
    let px = rect.width() * pixels_per_point;
    let ring_w = (1.5 * cv.feather / rect.width()).max(0.014);
    let outline_w = (1.3 * cv.feather / rect.width()).max(0.016);
    let pink = rgb(art::PINK);
    let violet = rgb(art::VIOLET);
    let scene = parts.tile.clamp(0.0, 1.0);

    if scene > 0.0 {
        // The tile, in the ground's colour, and the sky over it in bands
        // (its colour does not run evenly), each lapping the next.
        let tile: Vec<Pos2> = outline(ring_w * 0.5).iter().map(|&(x, y)| cv.at(x, y)).collect();
        let ground = faded(rgb(art::GROUND), scene);
        cv.poly(&tile, &|_| ground);
        let sky_at = |y: f32| {
            mix(rgb(art::SKY_TOP), rgb(art::SKY_LOW), (y / art::HORIZON).clamp(0.0, 1.0).powf(1.6))
        };
        const BANDS: usize = 5;
        let horizon = cv.at(0.0, art::HORIZON).y;
        for k in 0..BANDS {
            let top = cv.at(0.0, art::HORIZON * k as f32 / BANDS as f32).y - cv.feather;
            let bottom = (cv.at(0.0, art::HORIZON * (k + 1) as f32 / BANDS as f32).y + cv.feather).min(horizon);
            let band = between(&tile, top, bottom);
            let rect = cv.rect;
            let shade = move |p: Pos2| {
                let y = (p.y - rect.top()) / rect.height().max(1e-6);
                faded(sky_at(y), scene)
            };
            cv.poly(&band, &shade);
        }

        // The sun: its glow, then the disc in bands between the gaps.
        let sun = parts.sun.clamp(0.0, 1.0);
        if sun > 0.0 {
            let down = (1.0 - sun) * (art::HORIZON - art::SUN.1 + art::SUN_R + art::HALO);
            let (cx, cy) = (art::SUN.0, art::SUN.1 + down);
            const AROUND: usize = 56;
            let ring_at = |r: f32| -> Vec<Pos2> {
                (0..AROUND)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / AROUND as f32;
                        let p = cv.at(cx + r * a.cos(), cy + r * a.sin());
                        pos2(p.x, p.y.min(horizon))
                    })
                    .collect()
            };
            let rings = [
                (ring_at(art::SUN_R), 0.38),
                (ring_at(art::SUN_R + art::HALO * 0.5), 0.095),
                (ring_at(art::SUN_R + art::HALO), 0.0),
            ];
            for pair in rings.windows(2) {
                let ((inner, a0), (outer, a1)) = (&pair[0], &pair[1]);
                let base = cv.mesh.vertices.len() as u32;
                for i in 0..AROUND {
                    cv.vertex(inner[i], faded(pink, a0 * scene));
                    cv.vertex(outer[i], faded(pink, a1 * scene));
                }
                for i in 0..AROUND as u32 {
                    let j = (i + 1) % AROUND as u32;
                    cv.mesh.add_triangle(base + 2 * i, base + 2 * i + 1, base + 2 * j + 1);
                    cv.mesh.add_triangle(base + 2 * i, base + 2 * j + 1, base + 2 * j);
                }
            }
            let disc: Vec<Pos2> = (0..AROUND)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / AROUND as f32;
                    cv.at(cx + art::SUN_R * a.cos(), cy + art::SUN_R * a.sin())
                })
                .collect();
            let top = cy - art::SUN_R;
            let rect = cv.rect;
            let shade = move |p: Pos2| {
                let y = (p.y - rect.top()) / rect.height().max(1e-6);
                faded(
                    mix(rgb(art::SUN_TOP), rgb(art::SUN_LOW), (y - top) / (art::HORIZON - top).max(1e-3)),
                    scene,
                )
            };
            // The gaps open with size, so a small mark has a whole sun.
            let open = detail(px, 26.0, 36.0);
            let mut from = top - 0.01;
            for k in 0..=art::STRIPES {
                let (to, next) = if k < art::STRIPES {
                    let (at, half) = art::stripe(k);
                    (at - half * open, at + half * open)
                } else {
                    (art::HORIZON, art::HORIZON)
                };
                if open > 0.0 || k == art::STRIPES {
                    let band = between(&disc, cv.at(0.0, from).y, cv.at(0.0, to.min(art::HORIZON)).y);
                    cv.poly(&band, &shade);
                    from = next;
                }
            }
        }

        // The city, each building rising a little after the one before.
        let city = parts.skyline.clamp(0.0, 1.0) * detail(px, 36.0, 56.0);
        if city > 0.0 {
            let colour = faded(rgb(art::SKYLINE), scene * detail(px, 36.0, 56.0));
            let count = art::BUILDINGS.len() as f32;
            for (i, &(l, r, roof)) in art::BUILDINGS.iter().enumerate() {
                let late = i as f32 / count * 0.5;
                let up = crate::motion::ease_out(((parts.skyline - late) / 0.5).clamp(0.0, 1.0));
                if up <= 0.0 {
                    continue;
                }
                let roof = art::HORIZON - (art::HORIZON - roof) * up;
                let (a, b) = (cv.at(l, roof), cv.at(r, art::HORIZON));
                cv.poly(&[a, pos2(b.x, a.y), b, pos2(a.x, b.y)], &|_| colour);
            }
        }

        // The grid: the lines across run out from the middle, the ones
        // toward the sun run down from the horizon.
        let grid = parts.grid.clamp(0.0, 1.0);
        let grid_shown = detail(px, 48.0, 80.0) * scene;
        if grid > 0.0 && grid_shown > 0.0 {
            let half_line = cv.len(art::GRID_LINE);
            let inside = ring_w + 0.004;
            let neon_at = |x: f32, depth: f32| {
                faded(mix(pink, violet, x), (0.25 + 0.45 * depth.max(0.0).sqrt()) * grid_shown)
            };
            let lines = art::GRID_ACROSS.len() as f32;
            for (k, &under) in art::GRID_ACROSS.iter().enumerate() {
                let run = crate::motion::ease_out(((grid - k as f32 / lines * 0.5) / 0.5).clamp(0.0, 1.0));
                if run <= 0.0 {
                    continue;
                }
                let y = art::HORIZON + under;
                let half = half_width(y, inside) * run;
                let depth = under / (1.0 - art::HORIZON);
                let (a, b) = (cv.at(0.5 - half, y), cv.at(0.5 + half, y));
                let colours = [neon_at(0.5 - half, depth), neon_at(0.5 + half, depth)];
                cv.ribbon(&[(a, half_line), (b, half_line)], &|i, _| colours[i]);
            }
            for j in -art::GRID_TOWARD..=art::GRID_TOWARD {
                // As far down as the tile goes along this line.
                let mut reach = 0.0;
                for step in 1..=32 {
                    let d = step as f32 / 32.0;
                    let (x, y) = (0.5 + j as f32 * art::GRID_SPREAD * d, art::HORIZON + d * (1.0 - art::HORIZON));
                    if art::tile_distance(x, y) < -inside {
                        reach = d;
                    } else {
                        break;
                    }
                }
                let reach = reach * crate::motion::ease_out(grid);
                if reach <= 0.0 {
                    continue;
                }
                const PARTS: usize = 6;
                let pts: Vec<(Pos2, f32, f32, f32)> = (0..=PARTS)
                    .map(|i| {
                        let d = reach * i as f32 / PARTS as f32;
                        let x = 0.5 + j as f32 * art::GRID_SPREAD * d;
                        (cv.at(x, art::HORIZON + d * (1.0 - art::HORIZON)), half_line, x, d)
                    })
                    .collect();
                let line: Vec<(Pos2, f32)> = pts.iter().map(|p| (p.0, p.1)).collect();
                cv.ribbon(&line, &|i, _| neon_at(pts[i].2, pts[i].3));
            }
        }

        // The palms: a trunk and its fronds, each a tapering line.
        let palms = parts.palms.clamp(0.0, 1.0) * detail(px, 72.0, 110.0) * scene;
        if palms > 0.0 {
            let colour = faded(rgb(art::PALM), palms);
            const ALONG: usize = 7;
            for palm in &art::PALMS {
                let s = palm.scale;
                let bend = (
                    palm.foot.0 + (palm.crown.0 - palm.foot.0) * 0.3 + 0.018 * s,
                    (palm.foot.1 + palm.crown.1) * 0.5,
                );
                let trunk: Vec<(Pos2, f32)> = (0..=ALONG)
                    .map(|i| {
                        let t = i as f32 / ALONG as f32;
                        let (x, y) = quadratic(palm.foot, bend, palm.crown, t);
                        (cv.at(x, y), cv.len((0.0075 + (0.0045 - 0.0075) * t) * s))
                    })
                    .collect();
                cv.ribbon(&trunk, &|_, _| colour);
                for &deg in &art::FRONDS {
                    let (dy, dx) = deg.to_radians().sin_cos();
                    let len = 0.105 * s;
                    let mid = (palm.crown.0 + dx * len * 0.55, palm.crown.1 + dy * len * 0.55 - 0.02 * s);
                    let tip = (palm.crown.0 + dx * len, palm.crown.1 + dy * len + 0.055 * s * dx.abs());
                    let frond: Vec<(Pos2, f32)> = (0..=ALONG)
                        .map(|i| {
                            let t = i as f32 / ALONG as f32;
                            let (x, y) = quadratic(palm.crown, mid, tip, t);
                            let leaf = 0.0135 * s * (0.25 + (std::f32::consts::PI * t).sin()) * (1.0 - 0.55 * t);
                            (cv.at(x, y), cv.len(leaf))
                        })
                        .collect();
                    cv.ribbon(&frond, &|_, _| colour);
                }
            }
        }
    }

    // The V: the neon arm from the foot up, then the white arm over it from
    // its head down, each on its ink.
    let ink = rgb(art::INK);
    let (v_top, v_foot) = (cv.at(0.0, art::V_TOP).y, cv.at(0.0, art::V_FOOT).y);
    let rect = cv.rect;
    let down = move |p: Pos2| {
        let y = (p.y - rect.top()) / rect.height().max(1e-6);
        ((y - art::V_TOP) / (art::V_FOOT - art::V_TOP)).clamp(0.0, 1.0)
    };
    let edge = cv.len(outline_w);
    let neon = parts.neon.clamp(0.0, 1.0);
    if neon > 0.0 {
        let arm: Vec<Pos2> = art::NEON_ARM.iter().map(|&(x, y)| cv.at(x, y)).collect();
        let from = v_foot - (v_foot - v_top) * neon;
        cv.poly(&between(&grown(&arm, edge), from - edge, v_foot + edge), &|_| ink);
        cv.poly(&between(&arm, from, v_foot), &|p| mix(pink, violet, down(p)));
    }
    let white = parts.white.clamp(0.0, 1.0);
    if white > 0.0 {
        let arm: Vec<Pos2> = art::WHITE_ARM.iter().map(|&(x, y)| cv.at(x, y)).collect();
        let to = v_top + (v_foot - v_top) * white;
        cv.poly(&between(&grown(&arm, edge), v_top - edge, to + edge), &|_| ink);
        cv.poly(&between(&arm, v_top, to), &|p| mix(rgb(art::WHITE), rgb(art::WHITE_FOOT), down(p)));
    }

    // The ring, closing from the foot up both sides.
    let ring = parts.ring.clamp(0.0, 1.0);
    if ring > 0.0 {
        let path: Vec<Pos2> = outline(ring_w * 0.5).iter().map(|&(x, y)| cv.at(x, y)).collect();
        let half = cv.len(ring_w) * 0.5;
        let rect = cv.rect;
        let shade = move |_: usize, p: Pos2| {
            let x = (p.x - rect.left()) / rect.width().max(1e-6);
            let y = (p.y - rect.top()) / rect.height().max(1e-6);
            mix(pink, violet, (x + y) * 0.5)
        };
        let runs = if ring >= 1.0 {
            vec![path]
        } else {
            vec![part_of(&path, 0.0, ring * 0.5), part_of(&path, 1.0 - ring * 0.5, 1.0)]
        };
        for run in runs {
            let line: Vec<(Pos2, f32)> = run.into_iter().map(|p| (p, half)).collect();
            cv.ribbon(&line, &shade);
        }
    }
    cv.mesh
}

/// Paints the mark in `rect`, `parts` of it drawn.
pub fn paint(p: &Painter, rect: Rect, parts: &Parts, opacity: f32) {
    let m = mesh(rect, parts, opacity * p.opacity(), p.ctx().pixels_per_point());
    if !m.is_empty() {
        p.add(egui::Shape::mesh(m));
    }
}

/// A band of light passing over the mark, `at` of the way across (from
/// its top left to its bottom right; nothing outside 0 to 1): the
/// welcome's shine as the mark is finished. Kept inside the tile.
pub fn shine_mesh(rect: Rect, at: f32, opacity: f32, pixels_per_point: f32) -> Mesh {
    let mut cv = Canvas {
        mesh: Mesh::default(),
        rect,
        feather: 1.0 / pixels_per_point.max(0.1),
        opacity,
    };
    if !(0.0..1.0).contains(&at) || opacity <= 0.0 || rect.width() < 2.0 {
        return cv.mesh;
    }
    let tile: Vec<Pos2> = outline(0.0).iter().map(|&(x, y)| cv.at(x, y)).collect();
    // The band runs at 45 degrees: along x + y = c, its middle sweeping
    // from before the tile to past it, fading from its middle to its edges.
    let half = 0.16 * rect.width();
    let middle = rect.left() + rect.top() + (-0.25 + 2.5 * at) * rect.width();
    let strength = (std::f32::consts::PI * at).sin();
    let light = rgb(art::WHITE);
    for side in [-1.0f32, 1.0] {
        // From the middle line (c = middle) to one edge (c = middle ± half):
        // a·x + b·y + k >= 0 for each side of the strip.
        let near = clip(&tile, side, side, -side * middle);
        let part = clip(&near, -side, -side, side * (middle + side * half));
        if part.len() >= 3 {
            let shade = move |p: Pos2| {
                let d = ((p.x + p.y) - middle).abs() / half;
                faded(light, 0.42 * strength * (1.0 - d).clamp(0.0, 1.0))
            };
            cv.poly(&part, &shade);
        }
    }
    cv.mesh
}

/// Paints the light passing over the mark in `rect` (see [`shine_mesh`]).
pub fn paint_shine(p: &Painter, rect: Rect, at: f32, opacity: f32) {
    let m = shine_mesh(rect, at, opacity * p.opacity(), p.ctx().pixels_per_point());
    if !m.is_empty() {
        p.add(egui::Shape::mesh(m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(m: &Mesh) -> Rect {
        m.calc_bounds()
    }

    #[test]
    fn the_whole_mark_is_a_valid_mesh_inside_its_rect_at_every_size() {
        for size in [16.0f32, 24.0, 30.0, 48.0, 96.0, 256.0] {
            for ppp in [1.0f32, 1.5, 2.0] {
                let rect = Rect::from_min_size(pos2(40.0, 20.0), vec2(size, size));
                let m = mesh(rect, &Parts::WHOLE, 1.0, ppp);
                assert!(m.is_valid(), "{size} at {ppp}");
                assert!(!m.is_empty());
                // Nothing reaches out of the rect by more than the soft edge.
                let b = bounds(&m);
                assert!(rect.expand(1.0 / ppp + 0.01).contains_rect(b), "{size} at {ppp}: {b:?}");
                assert!(m.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()));
            }
        }
    }

    #[test]
    fn nothing_is_drawn_of_parts_not_started_and_more_as_they_go() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(96.0, 96.0));
        let none = Parts {
            tile: 0.0,
            ring: 0.0,
            sun: 0.0,
            skyline: 0.0,
            grid: 0.0,
            palms: 0.0,
            white: 0.0,
            neon: 0.0,
        };
        assert!(mesh(rect, &none, 1.0, 1.0).is_empty());
        assert!(mesh(rect, &Parts::WHOLE, 0.0, 1.0).is_empty());
        // Half a ring is two runs that stay in the tile's lower half... no:
        // they climb both sides, so their top is half way up.
        let half_ring = mesh(rect, &Parts { ring: 0.5, ..none }, 1.0, 1.0);
        assert!(half_ring.is_valid() && !half_ring.is_empty());
        let top = bounds(&half_ring).top();
        assert!(top > 20.0 && top < 70.0, "{top}");
        // The white arm drawn half way ends half way down the V.
        let half_arm = mesh(rect, &Parts { white: 0.5, ..none }, 1.0, 1.0);
        let b = bounds(&half_arm);
        let middle = 96.0 * (art::V_TOP + art::V_FOOT) * 0.5;
        assert!((b.bottom() - middle).abs() < 4.0, "{b:?}");
        // The neon arm comes up from the foot.
        let neon = mesh(rect, &Parts { neon: 0.25, ..none }, 1.0, 1.0);
        assert!(bounds(&neon).top() > middle);
        // Each part adds to the mesh.
        let mut count = 0;
        let mut parts = none;
        for step in 0..8 {
            match step {
                0 => parts.tile = 1.0,
                1 => parts.sun = 1.0,
                2 => parts.skyline = 1.0,
                3 => parts.grid = 1.0,
                4 => parts.palms = 1.0,
                5 => parts.white = 1.0,
                6 => parts.neon = 1.0,
                _ => parts.ring = 1.0,
            }
            let now = mesh(rect, &parts, 1.0, 1.0).indices.len();
            assert!(now > count, "step {step}");
            count = now;
        }
    }

    #[test]
    fn a_small_mark_leaves_the_fine_detail_out() {
        let at = |size: f32| mesh(Rect::from_min_size(Pos2::ZERO, vec2(size, size)), &Parts::WHOLE, 1.0, 1.0).indices.len();
        // No palms, grid or skyline at 16: far fewer triangles than at 96.
        assert!(at(16.0) * 3 < at(96.0), "{} vs {}", at(16.0), at(96.0));
        assert_eq!(detail(16.0, 36.0, 56.0), 0.0);
        assert_eq!(detail(64.0, 36.0, 56.0), 1.0);
    }

    #[test]
    fn clipping_keeps_the_side_asked_for() {
        let square = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        let top = between(&square, -5.0, 4.0);
        assert!(top.iter().all(|p| p.y <= 4.0 + 1e-4));
        assert!(top.iter().any(|p| (p.y - 4.0).abs() < 1e-4));
        assert!(between(&square, 20.0, 30.0).len() < 3);
        let big = grown(&square, 2.0);
        assert!(big.iter().any(|p| p.distance(pos2(-2.0, -2.0)) < 1e-3), "{big:?}");
        assert!(big.iter().any(|p| p.distance(pos2(12.0, 12.0)) < 1e-3), "{big:?}");
        // The outline is closed and symmetric: half its length is at the top.
        let path: Vec<Pos2> = outline(0.0).iter().map(|&(x, y)| pos2(x, y)).collect();
        assert_eq!(path.first(), path.last());
        let half = part_of(&path, 0.0, 0.5);
        let end = half[half.len() - 1];
        assert!((end.x - 0.5).abs() < 1e-3 && end.y < 0.1, "{end:?}");
        assert!((half_width(0.5, 0.0) - (0.5 - art::INSET)).abs() < 1e-6);
        assert!(half_width(art::INSET + 0.001, 0.0) < 0.5 - art::INSET - 0.1);
    }

    #[test]
    fn the_shine_passes_over_the_tile_and_stays_inside_it() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(96.0, 96.0));
        assert!(shine_mesh(rect, -1.0, 1.0, 1.0).is_empty());
        assert!(shine_mesh(rect, 1.0, 1.0, 1.0).is_empty());
        assert!(shine_mesh(rect, 0.5, 0.0, 1.0).is_empty());
        let mut lefts = Vec::new();
        for at in [0.25f32, 0.5, 0.75] {
            let m = shine_mesh(rect, at, 1.0, 1.0);
            assert!(m.is_valid() && !m.is_empty(), "{at}");
            let b = m.calc_bounds();
            assert!(rect.expand(1.01).contains_rect(b), "{at}: {b:?}");
            lefts.push(b.left() + b.top());
        }
        // It moves from the top left toward the bottom right.
        assert!(lefts[0] < lefts[1] && lefts[1] < lefts[2], "{lefts:?}");
    }
}
