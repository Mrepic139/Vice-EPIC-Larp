//! The Play page's skyline as plain data: a night coast city across the
//! bay, made from one seed so it is the same at every start. Five layers,
//! back to front: the sky (its stars, the low sun behind haze and the sun's
//! path on the water), the far city, the city, the near towers that frame
//! it, and the palms on the promenade. Here only what is where and how each
//! part moves; `ui::skyline` turns it into shapes and draws it.
//!
//! Every size is in points of the scene, which is the hero's own size: `w`
//! by `h`, the top left at 0, 0. Things reach a little past the sides, so
//! that a layer moved with the pointer never shows an edge.

use crate::motion;

/// The seed the launcher's city is made from.
pub const SEED: u64 = 0x7E1A_C0A5_7A1D_2026;

/// The layers, back to front.
pub const SKY: usize = 0;
pub const FAR: usize = 1;
pub const MID: usize = 2;
pub const NEAR: usize = 3;
pub const FRONT: usize = 4;
pub const LAYERS: usize = 5;

/// How much of the pointer's pull each layer takes: none for the sky, all of
/// it for the palms in front.
pub const DEPTH: [f32; LAYERS] = [0.0, 0.12, 0.3, 0.56, 1.0];

/// How far (points) the front layer moves with the pointer at the window's
/// edge, across and up and down.
pub const SHIFT: [f32; 2] = [20.0, 5.0];

/// Where the water starts, as a share of the height.
pub const HORIZON: f32 = 0.64;

/// How far past each side the city is built, beyond the most a layer moves.
const SPARE: f32 = 8.0;

/// The ambient drift as the page appears: how long, and how far (as a
/// share of the pointer's pull).
pub const DRIFT_SECS: f32 = 2.0;
pub const DRIFT: f32 = 0.45;

/// How quickly the layers follow the pointer: the time constant, seconds.
pub const FOLLOW: f32 = 0.14;

/// Closer than this (of the pointer's pull) is there: nothing more moves.
pub const SETTLED: f32 = 0.0015;

/// How much smaller the nearest layer starts as the welcome's camera moves
/// in (the deeper a layer, the less it changes).
pub const DOLLY: f32 = 0.2;

/// A small fast generator (splitmix64): the same numbers for the same seed
/// on every machine.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 (included) to 1 (not).
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.unit()
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }
}

/// A tower's top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Roof {
    Flat,
    /// A narrower block on top, `inset` in from each side (share of the
    /// width), `rise` high.
    Stepped { inset: f32, rise: f32 },
    /// Two steps and a mast.
    Crown { rise: f32 },
    /// A thin mast from the middle.
    Spire { rise: f32 },
    /// The top cut at a slant, `drop` lower on one side.
    Slant { drop: f32, left: bool },
}

/// One building: its sides, its body's top (the roof is over it), and the
/// layer it is in. Its foot is a little under the water line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tower {
    pub layer: usize,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub roof: Roof,
}

impl Tower {
    /// The highest point of the tower, its roof and mast included.
    pub fn peak(&self) -> f32 {
        match self.roof {
            Roof::Flat => self.top,
            Roof::Slant { .. } => self.top,
            Roof::Stepped { rise, .. } => self.top - rise,
            Roof::Crown { rise } => self.top - rise * 2.6,
            Roof::Spire { rise } => self.top - rise,
        }
    }
}

/// The colour of a light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    /// A sodium-lit room: most of them.
    Warm,
    /// A pale, whiter room.
    Pale,
    /// A cool screen-lit room.
    Cool,
    /// A sign in the brand's neon.
    Neon,
    /// A mast's red warning light.
    Beacon,
}

/// A lit window, a strip of light on a tower, or a warning light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub layer: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub hue: Hue,
    /// How bright, 0 to 1.
    pub level: f32,
    /// When it comes on in the welcome's ripple, 0 (first) to 1 (last).
    pub order: f32,
    /// It casts a soft glow around itself.
    pub glow: bool,
    /// Its own moment in the slow cycles (a beacon's flash, a room's light
    /// going off and on), radians.
    pub phase: f32,
    /// A room whose light goes off and on now and then.
    pub toggles: bool,
}

/// A frond of a palm: its angle from the crown (degrees, 0 to the right,
/// -90 straight up), its length, and how much it hangs at the tip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frond {
    pub angle: f32,
    pub length: f32,
    pub droop: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Palm {
    /// Where the trunk leaves the promenade, and its crown.
    pub foot: (f32, f32),
    pub crown: (f32, f32),
    /// The trunk's width at its foot.
    pub girth: f32,
    pub fronds: Vec<Frond>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub level: f32,
    /// Where in its twinkle it starts, radians.
    pub phase: f32,
}

/// A car on the shore road: its lane (0 runs right, its rear lights red
/// toward us; 1 runs left, headlights), where along the road it starts (0
/// to 1), how fast (road lengths a second) and how long its streak is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    pub lane: usize,
    pub start: f32,
    pub speed: f32,
    pub length: f32,
}

/// A light's broken reflection on the water: a short dash that shimmers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glint {
    pub layer: usize,
    pub x: f32,
    pub y: f32,
    pub half_w: f32,
    pub thick: f32,
    pub hue: Hue,
    pub level: f32,
    /// Where in its shimmer it starts (radians).
    pub phase: f32,
}

/// The bridge over the bay at the left, in the far city.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bridge {
    pub left: f32,
    pub right: f32,
    pub deck: f32,
    /// Its two towers' x, and how high they stand over the deck.
    pub towers: (f32, f32),
    pub height: f32,
}

/// Everything in the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub w: f32,
    pub h: f32,
    pub horizon: f32,
    /// The sun's middle and radius.
    pub sun: (f32, f32, f32),
    /// Thin haze across the sun: its middle height, from x to x, thickness.
    pub haze: Vec<(f32, f32, f32, f32)>,
    pub towers: Vec<Tower>,
    pub lights: Vec<Light>,
    pub palms: Vec<Palm>,
    pub stars: Vec<Star>,
    pub glints: Vec<Glint>,
    pub bridge: Bridge,
    /// The promenade's top edge (the palms stand on it).
    pub promenade: f32,
    /// The shore road under the city: its two lanes' heights, and its cars.
    pub road: (f32, f32),
    pub cars: Vec<Car>,
}

/// A soft bump at `at`, `wide` across (shares of the width).
fn bump(x: f32, at: f32, wide: f32) -> f32 {
    let d = (x - at) / wide;
    (-d * d).exp()
}

/// How tall the city is at `x` (share of the width): downtown a little
/// right of the middle, a smaller cluster at the left, low at the ends.
fn envelope(x: f32) -> f32 {
    bump(x, 0.45, 0.13).max(0.62 * bump(x, 0.24, 0.08)).max(0.34 * bump(x, 0.88, 0.08))
}

/// The promenade's height under the palms: as tall as the corners' radius
/// with room for the front layer's move, so that nothing that moves ever
/// reaches into a rounded corner.
pub fn promenade_height(h: f32, radius: f32) -> f32 {
    (h * 0.075).max(radius + SHIFT[1] * 2.0 + 3.0)
}

struct Spec {
    layer: usize,
    /// Widths and heights, as shares of the scene's height.
    width: (f32, f32),
    height: (f32, f32),
    /// The height kept at the ends of the city (share of `height.1`).
    floor: f32,
    /// One floor's height (share of the scene's height), and how many
    /// windows are lit.
    storey: f32,
    lit: f32,
}

const SPECS: [Spec; 3] = [
    Spec { layer: FAR, width: (0.022, 0.06), height: (0.03, 0.13), floor: 0.35, storey: 0.0105, lit: 0.05 },
    Spec { layer: MID, width: (0.036, 0.095), height: (0.08, 0.4), floor: 0.16, storey: 0.02, lit: 0.15 },
    Spec { layer: NEAR, width: (0.08, 0.15), height: (0.13, 0.27), floor: 1.0, storey: 0.03, lit: 0.17 },
];

/// Where the sun stands across the scene (share of the width).
pub const SUN_AT: f32 = 0.53;

/// One floor's height in `layer`'s towers, as a share of the scene's
/// height (their windows' grid; none for the sky and the front).
pub fn storey(layer: usize) -> Option<f32> {
    SPECS.iter().find(|s| s.layer == layer).map(|s| s.storey)
}

fn hue(rng: &mut Rng) -> Hue {
    let r = rng.unit();
    if r < 0.64 {
        Hue::Warm
    } else if r < 0.86 {
        Hue::Pale
    } else if r < 0.985 {
        Hue::Cool
    } else {
        Hue::Neon
    }
}

/// The scene made from `seed` for a hero of `w` by `h` points whose corners
/// are rounded by `radius`.
pub fn generate(seed: u64, w: f32, h: f32, radius: f32) -> Scene {
    let mut rng = Rng::new(seed);
    let w = w.max(64.0);
    let h = h.max(48.0);
    let horizon = (h * HORIZON).round();
    let reach = SHIFT[0] + SPARE;
    // The sun (the moon's disc by night) a little right of downtown, where
    // the hero's two panels leave the scene open.
    let sun = (w * SUN_AT, horizon - h * 0.13, h * 0.17);
    // The ripple starts where the camera looks: the middle of the water line.
    let focus = (w * 0.5, horizon);
    let far_corner = ((w * 0.5 + reach).powi(2) + horizon.powi(2)).sqrt();
    let order = |rng: &mut Rng, x: f32, y: f32| {
        let d = ((x - focus.0).powi(2) + (y - focus.1).powi(2)).sqrt() / far_corner;
        (d * 0.88 + rng.unit() * 0.12).clamp(0.0, 1.0)
    };

    let mut towers = Vec::new();
    let mut lights = Vec::new();
    for spec in &SPECS {
        let mut x = -reach - rng.range(0.0, spec.width.1 * h);
        while x < w + reach {
            let width = rng.range(spec.width.0, spec.width.1) * h;
            let at = (x + width * 0.5) / w;
            // The near towers only frame the city, at both sides.
            if spec.layer == NEAR && (0.17..0.8).contains(&at) {
                x += width * 0.6;
                continue;
            }
            let tall = if spec.layer == NEAR {
                rng.range(spec.height.0, spec.height.1)
            } else {
                let e = spec.floor + (1.0 - spec.floor) * envelope(at);
                (spec.height.0 + (spec.height.1 - spec.height.0) * e * rng.range(0.55, 1.0)).max(spec.height.0)
            };
            let top = (horizon - tall * h).round();
            let tall_px = horizon - top;
            let roof = {
                let r = rng.unit();
                if spec.layer == MID && tall_px > h * 0.27 && r < 0.3 {
                    Roof::Spire { rise: rng.range(0.05, 0.09) * h }
                } else if spec.layer != FAR && r < 0.42 {
                    Roof::Stepped { inset: rng.range(0.14, 0.3), rise: rng.range(0.015, 0.04) * h }
                } else if spec.layer == MID && tall_px > h * 0.18 && r < 0.56 {
                    Roof::Crown { rise: rng.range(0.012, 0.02) * h }
                } else if r < 0.68 {
                    Roof::Slant { drop: rng.range(0.012, 0.035) * h, left: rng.chance(0.5) }
                } else {
                    Roof::Flat
                }
            };
            let tower = Tower { layer: spec.layer, left: x.round(), right: (x + width).round(), top, roof };
            towers.push(tower);

            // Its windows: floors of a grid, lit in runs along a floor, some
            // floors busy and some dark, some towers dark altogether.
            let storey = (spec.storey * h).max(2.0);
            let pitch = storey * 0.78;
            let (win_w, win_h) = ((pitch * 0.46).max(1.0), (storey * 0.58).max(1.4));
            let mood = match rng.unit() {
                r if r < 0.16 => 0.15,
                r if r < 0.84 => 1.0,
                _ => 2.0,
            };
            let side = (width * 0.12).max(1.5);
            let cols = ((width - 2.0 * side) / pitch).floor().max(0.0) as usize;
            let first = tower.left + (width - (cols as f32 - 1.0) * pitch - win_w) * 0.5;
            let mut y = top + storey * 0.9;
            while y + win_h < horizon - storey * 0.4 && cols > 0 {
                let busy = match rng.unit() {
                    r if r < 0.42 => 0.12,
                    r if r < 0.82 => 1.0,
                    _ => 2.6,
                };
                let mut before = false;
                for c in 0..cols {
                    let mut p = spec.lit * busy * mood;
                    if before {
                        p *= 3.0;
                    }
                    before = rng.chance(p.min(0.9));
                    if before {
                        let wx = first + c as f32 * pitch;
                        lights.push(Light {
                            layer: spec.layer,
                            x: wx,
                            y,
                            w: win_w,
                            h: win_h,
                            hue: hue(&mut rng),
                            level: rng.range(0.5, 1.0) * if spec.layer == FAR { 0.7 } else { 1.0 },
                            order: order(&mut rng, wx, y),
                            glow: spec.layer != FAR && rng.chance(0.06),
                            phase: 0.0,
                            toggles: false,
                        });
                    }
                }
                y += storey;
            }
            // A few towers wear light: a band under the roof, or a neon
            // strip up one edge; the tallest a red light on their mast.
            if spec.layer != FAR && rng.chance(0.16) {
                let band_h = (storey * 0.22).max(1.0);
                lights.push(Light {
                    layer: spec.layer,
                    x: tower.left + 1.0,
                    y: top + storey * 0.25,
                    w: width - 2.0,
                    h: band_h,
                    hue: if rng.chance(0.75) { Hue::Pale } else { Hue::Cool },
                    level: rng.range(0.55, 0.85),
                    order: order(&mut rng, tower.left + width * 0.5, top),
                    glow: false,
                    phase: 0.0,
                    toggles: false,
                });
            }
            if spec.layer == MID && tall_px > h * 0.15 && rng.chance(0.09) {
                let left = rng.chance(0.5);
                let len = tall_px * rng.range(0.35, 0.7);
                lights.push(Light {
                    layer: spec.layer,
                    x: if left { tower.left + 0.5 } else { tower.right - 2.0 },
                    y: horizon - len - storey,
                    w: 1.5,
                    h: len,
                    hue: if rng.chance(0.6) { Hue::Neon } else { Hue::Cool },
                    level: rng.range(0.6, 0.9),
                    order: order(&mut rng, tower.left, horizon - len),
                    glow: true,
                    phase: 0.0,
                    toggles: false,
                });
            }
            if spec.layer == MID && tower.peak() < horizon - h * 0.3 {
                let cx = (tower.left + tower.right) * 0.5;
                lights.push(Light {
                    layer: spec.layer,
                    x: cx - 1.0,
                    y: tower.peak() - 1.0,
                    w: 2.0,
                    h: 2.0,
                    hue: Hue::Beacon,
                    level: 0.9,
                    order: order(&mut rng, cx, tower.peak()),
                    glow: true,
                    phase: 0.0,
                    toggles: false,
                });
            }
            let gap = if spec.layer == NEAR { rng.range(0.0, 0.03) * h } else if rng.chance(0.25) { rng.range(0.0, 0.012) * h } else { 0.0 };
            x += width + gap - if spec.layer == FAR { width * rng.range(0.0, 0.35) } else { 0.0 };
        }
    }

    // The bridge across the bay at the left, its deck strung with lights.
    let bridge = Bridge {
        left: -reach,
        right: w * 0.2,
        deck: horizon - h * 0.03,
        towers: (w * 0.035, w * 0.145),
        height: h * 0.12,
    };
    let mut x = bridge.left + 2.0;
    while x < bridge.right {
        let o = order(&mut rng, x, bridge.deck);
        lights.push(Light {
            layer: FAR,
            x,
            y: bridge.deck - 1.6,
            w: 1.4,
            h: 1.4,
            hue: Hue::Warm,
            level: rng.range(0.7, 1.0),
            order: o,
            glow: false,
            phase: 0.0,
            toggles: false,
        });
        x += (w * 0.009).max(4.0);
    }

    // Every light its own moment; a few rooms go dark and light again.
    for l in &mut lights {
        l.phase = rng.range(0.0, std::f32::consts::TAU);
        l.toggles = l.layer != FAR && matches!(l.hue, Hue::Warm | Hue::Pale | Hue::Cool) && l.h < 8.0 && rng.chance(0.05);
    }

    // Stars: few and faint, none near the sun.
    let mut stars = Vec::new();
    while stars.len() < 70 {
        let (x, y) = (rng.range(-reach, w + reach), rng.range(-h * 0.9, horizon - h * 0.3));
        let near_sun = ((x - sun.0).powi(2) + (y - sun.1).powi(2)).sqrt() < sun.2 * 2.0;
        let size = rng.range(0.6, 1.5);
        let level = rng.range(0.12, 0.6);
        let phase = rng.range(0.0, std::f32::consts::TAU);
        if !near_sun {
            stars.push(Star { x, y, size, level, phase });
        }
    }

    // Haze across the sun: a few thin streaks, wider than it.
    let mut haze = Vec::new();
    for k in 0..4 {
        let y = sun.1 - sun.2 * 0.55 + k as f32 * sun.2 * rng.range(0.3, 0.42);
        let half = sun.2 * rng.range(1.6, 2.6);
        let mid = sun.0 + rng.range(-0.4, 0.4) * sun.2;
        haze.push((y, mid - half, mid + half, rng.range(0.018, 0.03) * h));
    }

    // The water: the sun's path, then the city's lights broken on it.
    let promenade = h - promenade_height(h, radius);
    let mut glints = Vec::new();
    let mut y = horizon + 2.0;
    let mut k = 0.0f32;
    while y < promenade - 3.0 {
        let fade = 1.0 - (y - horizon) / (h - horizon);
        glints.push(Glint {
            layer: SKY,
            x: sun.0 + rng.range(-0.08, 0.08) * sun.2,
            y,
            half_w: sun.2 * (0.95 - 0.5 * (1.0 - fade)) * rng.range(0.55, 1.0),
            thick: rng.range(1.0, 2.2),
            hue: if fade > 0.7 { Hue::Warm } else { Hue::Neon },
            level: 0.75 * fade.powf(1.3),
            phase: rng.range(0.0, std::f32::consts::TAU),
        });
        k += 1.0;
        y += 2.6 + k * 0.55 * (h / 360.0);
    }
    for l in &lights {
        if !matches!(l.layer, MID | NEAR) || matches!(l.hue, Hue::Beacon) || l.h > 6.0 {
            continue;
        }
        let up = horizon - l.y;
        if up > h * 0.24 || !rng.chance(0.4) {
            continue;
        }
        let gy = horizon + 2.0 + up * rng.range(0.5, 0.75);
        if gy > promenade - 3.0 {
            continue;
        }
        glints.push(Glint {
            layer: MID,
            x: l.x + l.w * 0.5 + rng.range(-1.0, 1.0),
            y: gy,
            half_w: rng.range(1.5, 4.5),
            thick: rng.range(0.9, 1.6),
            hue: l.hue,
            level: l.level * 0.42 * (1.0 - up / (h * 0.3)),
            phase: rng.range(0.0, std::f32::consts::TAU),
        });
    }

    // The palms: two groups framing the hero, the middle kept clear.
    let mut palms = Vec::new();
    for &(at, tall, lean) in &[
        (0.035f32, 0.74f32, 0.1f32),
        (0.1, 0.56, -0.08),
        (0.155, 0.44, 0.12),
        (0.852, 0.5, -0.12),
        (0.91, 0.7, 0.06),
        (0.972, 0.47, -0.14),
    ] {
        let foot = (w * at + rng.range(-0.006, 0.006) * w, promenade + 2.0);
        let tall = tall * h * rng.range(0.95, 1.04);
        let crown = (foot.0 + lean * tall, foot.1 - tall);
        // A fan of fronds over the crown, arching out and falling, and a
        // few hanging under it.
        let count = 8 + (rng.next() % 3) as usize;
        let mut fronds: Vec<Frond> = (0..count)
            .map(|i| {
                let across = -172.0 + 164.0 * i as f32 / (count - 1) as f32;
                Frond {
                    angle: across + rng.range(-7.0, 7.0),
                    length: h * rng.range(0.2, 0.27) * (tall / h).powf(0.35),
                    droop: rng.range(0.45, 0.8),
                }
            })
            .collect();
        for _ in 0..2 + (rng.next() % 2) as usize {
            fronds.push(Frond {
                angle: rng.range(60.0, 120.0),
                length: h * rng.range(0.11, 0.16) * (tall / h).powf(0.35),
                droop: rng.range(0.1, 0.3),
            });
        }
        palms.push(Palm { foot, crown, girth: (h * 0.028 * (tall / h).sqrt()).max(4.0), fronds });
    }

    // The shore road along the water's edge, and its traffic.
    let road = (horizon - 3.4, horizon - 1.4);
    let cars = (0..30)
        .map(|i| Car {
            lane: i % 2,
            start: rng.unit(),
            speed: rng.range(0.012, 0.022),
            length: rng.range(7.0, 14.0),
        })
        .collect();

    Scene { w, h, horizon, sun, haze, towers, lights, palms, stars, glints, bridge, promenade, road, cars }
}

// ---------------------------------------------------------- time of day ---

/// The time of day the skyline shows, from the PC's own clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Phase {
    /// The city lit, the low neon sun (the hero's first look).
    #[default]
    Night,
    /// Sunrise: a warm low sun, a lighter sky, fewer lit windows.
    Dawn,
    /// A soft blue haze, most windows dark.
    Day,
    /// Sunset: the sun on the water line, the city lighting up.
    Dusk,
}

/// Where each phase starts, in seconds after local midnight: dawn at 5:30,
/// day at 8:00, dusk at 17:30, night at 20:00.
pub const DAWN_AT: u32 = 5 * 3600 + 1800;
pub const DAY_AT: u32 = 8 * 3600;
pub const DUSK_AT: u32 = 17 * 3600 + 1800;
pub const NIGHT_AT: u32 = 20 * 3600;
const DAY_SECS: u32 = 86_400;

/// The phase at `secs` after local midnight.
pub fn phase_at(secs: u32) -> Phase {
    match secs % DAY_SECS {
        s if s < DAWN_AT => Phase::Night,
        s if s < DAY_AT => Phase::Dawn,
        s if s < DUSK_AT => Phase::Day,
        s if s < NIGHT_AT => Phase::Dusk,
        _ => Phase::Night,
    }
}

/// Seconds from `secs` after local midnight to the next phase's start
/// (at least one).
pub fn until_next_phase(secs: u32) -> u32 {
    let s = secs % DAY_SECS;
    let next = [DAWN_AT, DAY_AT, DUSK_AT, NIGHT_AT].into_iter().find(|&b| b > s).unwrap_or(DAY_SECS + DAWN_AT);
    (next - s).max(1)
}

/// What the sky over the city is like: the time of day, and whether it rains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sky {
    pub phase: Phase,
    pub rain: bool,
}

/// The day the weather belongs to: the local date (days since 1970) of the
/// moment, counted from dawn, so a rainy evening's night stays rainy until
/// the next dawn.
pub fn weather_day(days: i64, secs: u32) -> i64 {
    if secs % DAY_SECS < DAWN_AT { days - 1 } else { days }
}

/// Whether it rains over the city on `day` (a [`weather_day`]): about one
/// day in six, all day long, the same on every PC. No forecast is asked
/// for: it is chosen from the date alone.
pub fn rains_on(day: i64) -> bool {
    let mut r = Rng::new(SEED ^ (day as u64).wrapping_mul(0xA24B_AED4_963E_E407));
    r.next().is_multiple_of(6)
}

/// The sky at local `secs` after midnight of `days` since 1970.
pub fn sky_at(days: i64, secs: u32) -> Sky {
    Sky { phase: phase_at(secs), rain: rains_on(weather_day(days, secs)) }
}

/// Days since 1970 of a date (Howard Hinnant's days_from_civil).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let (m, d) = (i64::from(m), i64::from(d));
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The PC's local clock: days since 1970 and seconds since midnight, as
/// Windows' own clock reads (its time zone and summer time included).
#[cfg(windows)]
pub fn local_now() -> (i64, u32) {
    // SAFETY: a plain query that fills in a SYSTEMTIME.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let days = days_from_civil(i64::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay));
    (days, u32::from(t.wHour) * 3600 + u32::from(t.wMinute) * 60 + u32::from(t.wSecond))
}

/// Off Windows (the preview and the tests): UTC stands in for the local
/// clock.
#[cfg(not(windows))]
pub fn local_now() -> (i64, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    ((secs / 86_400) as i64, (secs % 86_400) as u32)
}

/// PREVIEW ONLY (`LARPCITY_PREVIEW_SKYLINE`, for screenshots): a phase
/// and/or rain to show in place of the clock's, as words split by commas:
/// `night`, `dawn` (or `sunrise`), `day`, `dusk`, `rain`, `dry`.
#[cfg(any(test, feature = "preview"))]
pub fn preview_sky(text: &str) -> (Option<Phase>, Option<bool>) {
    let mut out = (None, None);
    for word in text.split(',').map(|w| w.trim().to_ascii_lowercase()) {
        match word.as_str() {
            "night" => out.0 = Some(Phase::Night),
            "dawn" | "sunrise" => out.0 = Some(Phase::Dawn),
            "day" => out.0 = Some(Phase::Day),
            "dusk" | "sunset" => out.0 = Some(Phase::Dusk),
            "rain" => out.1 = Some(true),
            "dry" => out.1 = Some(false),
            _ => {}
        }
    }
    out
}

/// A raindrop's streak: where across it falls (scene points), where in
/// its fall it starts (0 to 1), how fast (falls a second), how long its
/// streak is and how bright.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    pub x: f32,
    pub start: f32,
    pub speed: f32,
    pub length: f32,
    pub level: f32,
}

/// A ripple where rain lands in a puddle on the promenade or on the bay:
/// its middle, its widest reach, how long one ring takes and when it
/// starts (0 to 1 of that).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splash {
    pub x: f32,
    pub y: f32,
    pub reach: f32,
    pub period: f32,
    pub start: f32,
}

/// The rain over a scene, the same every time for the same scene.
pub fn rain(scene: &Scene) -> (Vec<Drop>, Vec<Splash>) {
    let mut rng = Rng::new(SEED ^ 0x5241_494E);
    let (w, h) = (scene.w, scene.h);
    let reach = SHIFT[0] + SPARE;
    let drops = (0..((w / 9.0) as usize).clamp(40, 220))
        .map(|_| Drop {
            x: rng.range(-reach, w + reach + h * 0.2),
            start: rng.unit(),
            speed: rng.range(1.1, 1.6),
            length: rng.range(0.05, 0.09) * h,
            level: rng.range(0.35, 1.0),
        })
        .collect();
    let mut splashes = Vec::new();
    // Puddles on the promenade, clear of the caption at the left.
    for _ in 0..7 {
        splashes.push(Splash {
            x: rng.range(0.42, 0.97) * w,
            y: scene.promenade + rng.range(2.5, 9.0),
            reach: rng.range(5.0, 9.0),
            period: rng.range(1.3, 2.1),
            start: rng.unit(),
        });
    }
    // Rings on the bay, wider nearer the shore.
    for _ in 0..9 {
        let at = rng.range(0.25, 0.9);
        splashes.push(Splash {
            x: rng.range(0.3, 0.98) * w,
            y: scene.horizon + (scene.promenade - 4.0 - scene.horizon) * at,
            reach: 3.0 + 7.0 * at,
            period: rng.range(1.4, 2.4),
            start: rng.unit(),
        });
    }
    (drops, splashes)
}

/// How far a drop has fallen at `t` (the ambient clock): 0 at the top of
/// its fall to 1 at its foot, round again.
pub fn fall(drop: &Drop, t: f32) -> f32 {
    (drop.start + drop.speed * t * 0.55).rem_euclid(1.0)
}

/// A ripple at `t`: how far its ring has spread (0 to 1) and how bright it
/// still is.
pub fn splash_at(s: &Splash, t: f32) -> (f32, f32) {
    let p = (s.start + t / s.period.max(0.1)).rem_euclid(1.0);
    (p, (1.0 - p).powf(1.5))
}

// ------------------------------------------------------------- movement ---

/// The pointer's place over the window as a pull, -1 to 1 each way from
/// the middle.
pub fn pull(pointer: (f32, f32), centre: (f32, f32), half: (f32, f32)) -> [f32; 2] {
    let axis = |p: f32, c: f32, h: f32| if h > 0.0 { ((p - c) / h).clamp(-1.0, 1.0) } else { 0.0 };
    [axis(pointer.0, centre.0, half.0), axis(pointer.1, centre.1, half.1)]
}

/// How far (points) `layer` is moved by a pull: away from the pointer, more
/// the nearer it is.
pub fn layer_shift(pull: [f32; 2], layer: usize) -> [f32; 2] {
    let d = DEPTH[layer.min(LAYERS - 1)];
    [-pull[0] * SHIFT[0] * d, -pull[1] * SHIFT[1] * d]
}

/// One frame's step of the layers toward the pointer's pull, `dt` seconds
/// on: eased, and exactly there once close enough (so nothing moves after).
pub fn follow(now: [f32; 2], target: [f32; 2], dt: f32) -> [f32; 2] {
    let k = 1.0 - (-dt.max(0.0) / FOLLOW).exp();
    let step = |a: f32, b: f32| {
        let next = a + (b - a) * k;
        if (b - next).abs() < SETTLED { b } else { next }
    };
    [step(now[0], target[0]), step(now[1], target[1])]
}

/// The ambient drift's pull `since` seconds after the page appeared: a
/// slow glide that ends, still, at none.
pub fn drift(since: f32) -> f32 {
    if !(0.0..DRIFT_SECS).contains(&since) {
        return 0.0;
    }
    DRIFT * (1.0 - motion::ease_in_out(since / DRIFT_SECS))
}

/// How big `layer` is as the welcome's camera moves in, `dolly` 0 (far)
/// to 1 (there): the nearer the layer, the more it grows.
pub fn layer_scale(dolly: f32, layer: usize) -> f32 {
    1.0 - (1.0 - dolly.clamp(0.0, 1.0)) * DOLLY * DEPTH[layer.min(LAYERS - 1)]
}

/// How lit a window is as the welcome's lights come on: `ripple` 0 to 1
/// across the city, the window's `order` in it.
pub fn window_on(ripple: f32, order: f32) -> f32 {
    if ripple >= 1.0 {
        return 1.0;
    }
    let t = ((ripple * 1.15 - order) / 0.15).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A reflection's brightness, `phase` its own, `t` the water's clock.
pub fn shimmer(phase: f32, t: f32) -> f32 {
    0.72 + 0.28 * (phase + t * 1.7).sin() * (phase * 1.3 + t * 0.9).cos()
}

/// A star's brightness, `t` the ambient clock: a slow, faint twinkle.
pub fn twinkle(phase: f32, t: f32) -> f32 {
    0.78 + 0.22 * (phase + t * 2.3).sin() * (phase * 0.7 + t * 1.1).sin()
}

/// A mast's warning light: a short flash every two seconds or so, dim
/// between.
pub fn blink(phase: f32, t: f32) -> f32 {
    let at = (phase / std::f32::consts::TAU + t / 1.9).rem_euclid(1.0);
    if at < 0.12 { 1.0 } else if at < 0.24 { 1.0 - (at - 0.12) / 0.12 * 0.65 } else { 0.35 }
}

/// A room that goes dark now and then: on most of a long cycle, off for a
/// while, fading each way.
pub fn toggle(phase: f32, t: f32) -> f32 {
    let at = (phase / std::f32::consts::TAU + t / 9.0).rem_euclid(1.0);
    let edge = |x: f32| x.clamp(0.0, 1.0);
    // Off between 0.6 and 0.85 of the cycle, a fifth of a second to fade.
    1.0 - edge((at - 0.6) * 45.0) * edge((0.85 - at) * 45.0)
}

/// Where a car is along the road (0 left end, 1 right end), `t` the ambient
/// clock.
pub fn car_at(car: &Car, t: f32) -> f32 {
    let run = car.start + car.speed * t;
    if car.lane == 0 { run.rem_euclid(1.0) } else { 1.0 - run.rem_euclid(1.0) }
}

/// The `k`th of `n` ripple bands on the water, `t` the ambient clock: how
/// far down from the water line (0) to the promenade (1). They drift toward
/// the viewer and spread as they come, the nearer ones further apart.
pub fn ripple(k: usize, n: usize, t: f32) -> f32 {
    let at = (k as f32 / n.max(1) as f32 + t * 0.035).rem_euclid(1.0);
    at * at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phase_follows_the_local_clock() {
        let at = |h: u32, m: u32| h * 3600 + m * 60;
        assert_eq!(phase_at(0), Phase::Night);
        assert_eq!(phase_at(at(5, 29)), Phase::Night);
        assert_eq!(phase_at(at(5, 30)), Phase::Dawn);
        assert_eq!(phase_at(at(7, 59)), Phase::Dawn);
        assert_eq!(phase_at(at(8, 0)), Phase::Day);
        assert_eq!(phase_at(at(13, 0)), Phase::Day);
        assert_eq!(phase_at(at(17, 30)), Phase::Dusk);
        assert_eq!(phase_at(at(19, 59) + 59), Phase::Dusk);
        assert_eq!(phase_at(at(20, 0)), Phase::Night);
        assert_eq!(phase_at(at(23, 59) + 59), Phase::Night);
        // The next change: one repaint, then, not a poll.
        assert_eq!(until_next_phase(at(5, 0)), 1800);
        assert_eq!(until_next_phase(at(12, 0)), at(5, 30));
        assert_eq!(until_next_phase(at(21, 0)), at(8, 30));
        assert_eq!(until_next_phase(DAWN_AT), DAY_AT - DAWN_AT);
        for s in (0..DAY_SECS).step_by(97) {
            let wait = until_next_phase(s);
            assert!((1..=DAY_SECS).contains(&wait));
            assert_eq!(phase_at(s + wait - 1), phase_at(s), "{s}");
            assert_ne!(phase_at((s + wait) % DAY_SECS), phase_at(s), "{s}");
        }
    }

    #[test]
    fn rain_is_chosen_by_the_date_alone_and_now_and_then() {
        // The same day, the same weather, every time and all day long.
        let day = days_from_civil(2026, 12, 15);
        assert_eq!(day, 20_802);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        for d in day..day + 50 {
            assert_eq!(rains_on(d), rains_on(d));
            let morning = sky_at(d, DAWN_AT + 60);
            assert_eq!(morning.rain, sky_at(d, NIGHT_AT + 60).rain);
            // The small hours belong to the day before.
            assert_eq!(sky_at(d + 1, 3600).rain, morning.rain);
        }
        // Now and then: some days of a year, not most.
        let wet = (day..day + 365).filter(|&d| rains_on(d)).count();
        assert!((30..100).contains(&wet), "{wet}");
        assert!((day..day + 30).any(|d| !rains_on(d)));
    }

    #[test]
    fn the_preview_can_pick_a_phase_and_rain() {
        assert_eq!(preview_sky("dawn"), (Some(Phase::Dawn), None));
        assert_eq!(preview_sky("sunrise"), (Some(Phase::Dawn), None));
        assert_eq!(preview_sky(" Day , rain"), (Some(Phase::Day), Some(true)));
        assert_eq!(preview_sky("rain"), (None, Some(true)));
        assert_eq!(preview_sky("dusk,dry"), (Some(Phase::Dusk), Some(false)));
        assert_eq!(preview_sky("1"), (None, None));
    }

    #[test]
    fn the_rain_stays_in_its_place_and_its_rings_fade_as_they_spread() {
        let s = generate(SEED, 1060.0, 320.0, 22.0);
        let (drops, splashes) = rain(&s);
        assert_eq!(rain(&s), (drops.clone(), splashes.clone()));
        assert!((40..=220).contains(&drops.len()));
        assert!(splashes.iter().all(|p| p.y > s.horizon && p.y < s.h && p.x > 0.0 && p.x < s.w));
        // The caption's corner (the left of the promenade) is kept clear.
        assert!(splashes.iter().filter(|p| p.y > s.promenade).all(|p| p.x > 0.4 * s.w));
        for i in 0..200 {
            let t = i as f32 * 0.07;
            assert!((0.0..1.0).contains(&fall(&drops[i % drops.len()], t)));
            let (spread, bright) = splash_at(&splashes[i % splashes.len()], t);
            assert!((0.0..1.0).contains(&spread) && (0.0..=1.0).contains(&bright));
        }
        let p = Splash { x: 0.0, y: 0.0, reach: 5.0, period: 2.0, start: 0.0 };
        assert!(splash_at(&p, 0.2).1 > splash_at(&p, 1.6).1);
    }

    #[test]
    fn the_same_seed_makes_the_same_city_and_another_a_different_one() {
        let a = generate(SEED, 1060.0, 360.0, 22.0);
        let b = generate(SEED, 1060.0, 360.0, 22.0);
        assert_eq!(a, b);
        let c = generate(SEED ^ 1, 1060.0, 360.0, 22.0);
        assert_ne!(a.towers, c.towers);
        // The generator itself: fixed numbers for a fixed seed.
        let mut r = Rng::new(1);
        let first: Vec<u64> = (0..3).map(|_| r.next()).collect();
        let mut r = Rng::new(1);
        assert_eq!(first, (0..3).map(|_| r.next()).collect::<Vec<_>>());
        let mut r = Rng::new(7);
        assert!((0..1000).map(|_| r.unit()).all(|u| (0.0..1.0).contains(&u)));
    }

    #[test]
    fn the_city_fills_the_width_with_room_to_move_and_stays_clear_of_the_corners() {
        for (w, h) in [(1060.0f32, 360.0f32), (980.0, 340.0), (640.0, 240.0), (1600.0, 520.0)] {
            let s = generate(SEED, w, h, 22.0);
            for layer in [FAR, MID] {
                let mut row: Vec<&Tower> = s.towers.iter().filter(|t| t.layer == layer).collect();
                row.sort_by(|a, b| a.left.total_cmp(&b.left));
                assert!(row[0].left <= -SHIFT[0], "{layer}: {}", row[0].left);
                assert!(row.last().is_some_and(|t| t.right >= w + SHIFT[0]), "{layer}");
            }
            // The tallest roof or mast stays under the top corners.
            for t in &s.towers {
                assert!(t.peak() > 22.0 + SHIFT[1], "{w}x{h}: {t:?}");
                assert!(t.right > t.left && t.top < s.horizon);
            }
            // The near towers frame the city: none in the middle.
            assert!(s.towers.iter().filter(|t| t.layer == NEAR).all(|t| {
                let at = (t.left + t.right) * 0.5 / w;
                !(0.17..0.8).contains(&at)
            }));
            // Windows are on their towers' faces, above the water.
            assert!(s.lights.iter().all(|l| l.y < s.horizon && l.order >= 0.0 && l.order <= 1.0));
            // Lit, but sparse: a city at night, not a lit board.
            let windows = s.lights.iter().filter(|l| l.layer == MID).count();
            assert!((40..2000).contains(&windows), "{windows}");
            // The promenade covers the bottom corners with room to move.
            assert!(h - s.promenade >= 22.0 + 2.0 * SHIFT[1]);
            assert!(s.palms.iter().all(|p| p.crown.1 > 0.0 && p.foot.1 > s.promenade));
            assert!(s.glints.iter().all(|g| g.y > s.horizon && g.y < s.promenade));
        }
    }

    #[test]
    fn deeper_layers_move_less_and_the_sky_not_at_all() {
        let toward = [1.0, -1.0];
        assert_eq!(layer_shift(toward, SKY), [-0.0, 0.0]);
        let mut last = 0.0;
        for layer in FAR..LAYERS {
            let [x, y] = layer_shift(toward, layer);
            assert!(x < 0.0 && y > 0.0, "away from the pointer");
            assert!(x.abs() > last, "{layer}");
            last = x.abs();
        }
        assert_eq!(layer_shift(toward, FRONT), [-SHIFT[0], SHIFT[1]]);
        assert_eq!(pull((640.0, 400.0), (640.0, 400.0), (640.0, 400.0)), [0.0, 0.0]);
        assert_eq!(pull((0.0, 9999.0), (640.0, 400.0), (640.0, 400.0)), [-1.0, 1.0]);
        assert_eq!(pull((5.0, 5.0), (0.0, 0.0), (0.0, 0.0)), [0.0, 0.0]);
    }

    #[test]
    fn the_layers_ease_after_the_pointer_and_then_stop() {
        let target = [0.8, -0.3];
        let mut now = [0.0, 0.0];
        let mut frames = 0;
        while now != target {
            let next = follow(now, target, 1.0 / 60.0);
            // Always toward it, never past it.
            assert!(next[0] >= now[0] && next[0] <= target[0]);
            assert!(next[1] <= now[1] && next[1] >= target[1]);
            now = next;
            frames += 1;
            assert!(frames < 120, "settles within two seconds");
        }
        // The first frame goes a good part of the way: it answers at once.
        assert!(follow([0.0, 0.0], [1.0, 0.0], 1.0 / 60.0)[0] > 0.08);
        // No time, no move.
        assert_eq!(follow([0.2, 0.2], target, 0.0), [0.2, 0.2]);
    }

    #[test]
    fn the_ambient_cycles_stay_in_range_and_repeat() {
        for i in 0..400 {
            let t = i as f32 * 0.05;
            let p = (i % 7) as f32;
            assert!((0.5..=1.0).contains(&twinkle(p, t)));
            assert!((0.35..=1.0).contains(&blink(p, t)));
            assert!((0.0..=1.0).contains(&toggle(p, t)));
            assert!((0.0..1.0).contains(&ripple(i % 6, 6, t)));
        }
        // A beacon flashes and rests; a room is mostly on.
        let flashes: Vec<f32> = (0..190).map(|i| blink(0.0, i as f32 * 0.01)).collect();
        assert_eq!(flashes[0], 1.0);
        assert_eq!(flashes[100], 0.35);
        let on = (0..900).filter(|i| toggle(1.0, *i as f32 * 0.01) > 0.99).count();
        assert!((600..800).contains(&on), "{on}");
        // A car comes round again, each lane its own way.
        let car = Car { lane: 0, start: 0.25, speed: 0.1, length: 4.0 };
        assert!((car_at(&car, 0.0) - 0.25).abs() < 1e-6);
        assert!((car_at(&car, 10.0) - 0.25).abs() < 1e-4);
        assert!(car_at(&car, 1.0) > car_at(&car, 0.0));
        let back = Car { lane: 1, ..car };
        assert!(car_at(&back, 1.0) < car_at(&back, 0.0));
        // The bands are spread wider nearer the viewer.
        assert!(ripple(5, 6, 0.0) - ripple(4, 6, 0.0) > ripple(1, 6, 0.0) - ripple(0, 6, 0.0));
    }

    #[test]
    fn the_drift_glides_to_rest_and_is_still_after() {
        assert_eq!(drift(0.0), DRIFT);
        assert!(drift(1.0) < DRIFT && drift(1.0) > 0.0);
        assert_eq!(drift(DRIFT_SECS), 0.0);
        assert_eq!(drift(30.0), 0.0);
        assert_eq!(drift(-1.0), 0.0);
        let mut last = drift(0.0);
        for i in 1..=100 {
            let d = drift(DRIFT_SECS * i as f32 / 100.0);
            assert!(d <= last);
            last = d;
        }
    }

    #[test]
    fn the_camera_moves_in_with_the_near_layers_growing_most() {
        assert_eq!(layer_scale(0.0, SKY), 1.0);
        assert_eq!(layer_scale(0.0, FRONT), 1.0 - DOLLY);
        for layer in 0..LAYERS {
            assert_eq!(layer_scale(1.0, layer), 1.0);
        }
        assert!(layer_scale(0.5, FAR) > layer_scale(0.5, NEAR));
    }

    #[test]
    fn the_lights_come_on_from_the_middle_out_and_are_all_on_at_the_end() {
        assert_eq!(window_on(0.0, 0.0), 0.0);
        assert_eq!(window_on(1.0, 1.0), 1.0);
        assert_eq!(window_on(1.0, 0.3), 1.0);
        // Halfway, a window near the middle is on and one at the edge not.
        assert_eq!(window_on(0.5, 0.1), 1.0);
        assert_eq!(window_on(0.5, 0.9), 0.0);
        // Each comes on and stays on.
        for order in [0.0, 0.4, 0.99] {
            let mut last = 0.0;
            for i in 0..=50 {
                let v = window_on(i as f32 / 50.0, order);
                assert!(v >= last);
                last = v;
            }
            assert_eq!(last, 1.0);
        }
        for i in 0..100 {
            let s = shimmer(i as f32 * 0.37, i as f32 * 0.1);
            assert!((0.44..=1.0).contains(&s), "{s}");
        }
    }
}
