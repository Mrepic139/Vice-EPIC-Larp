//! A controller, drawn: an Xbox or a PlayStation one, its buttons lit as
//! they are pressed on the real one, a line from each to what it does; and
//! the dials the sticks are tuned on, where the dead zone and the curve are
//! dragged and the real stick shows what the game is given.

use eframe::egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::tokens::*;
use crate::keybind::{PAD_LT, PAD_RT};
use crate::pad::{self, Pad};

/// The right half of the silhouette, from the middle of the top round the
/// grip to the middle of the foot: curves end to end.
const HALF: [[(f32, f32); 4]; 8] = [
    [(0.0, -0.42), (0.10, -0.42), (0.18, -0.42), (0.24, -0.45)],
    [(0.24, -0.45), (0.32, -0.49), (0.38, -0.53), (0.50, -0.53)],
    [(0.50, -0.53), (0.66, -0.53), (0.76, -0.46), (0.83, -0.28)],
    [(0.83, -0.28), (0.92, -0.04), (1.02, 0.30), (1.04, 0.56)],
    [(1.04, 0.56), (1.06, 0.82), (0.96, 0.96), (0.83, 0.95)],
    [(0.83, 0.95), (0.68, 0.94), (0.60, 0.76), (0.50, 0.58)],
    [(0.50, 0.58), (0.42, 0.43), (0.36, 0.36), (0.24, 0.35)],
    [(0.24, 0.35), (0.16, 0.345), (0.08, 0.345), (0.0, 0.345)],
];

/// The whole outline, clockwise from the top's middle.
fn outline() -> Vec<Vec2> {
    const N: usize = 12;
    let mut half: Vec<Vec2> = Vec::with_capacity(HALF.len() * N + 1);
    for c in HALF {
        for i in 0..N {
            let t = i as f32 / N as f32;
            let k = [(1.0 - t).powi(3), 3.0 * t * (1.0 - t).powi(2), 3.0 * t * t * (1.0 - t), t.powi(3)];
            half.push(c.iter().zip(k).fold(Vec2::ZERO, |s, (p, k)| s + vec2(p.0, p.1) * k));
        }
    }
    half.push(vec2(0.0, 0.345));
    let left: Vec<Vec2> = half[1..half.len() - 1].iter().rev().map(|p| vec2(-p.x, p.y)).collect();
    half.extend(left);
    half
}

/// The outline and the triangles that fill it (a corner cut off at a time),
/// worked out once.
fn shell() -> &'static (Vec<Vec2>, Vec<[u32; 3]>) {
    static BODY: std::sync::OnceLock<(Vec<Vec2>, Vec<[u32; 3]>)> = std::sync::OnceLock::new();
    BODY.get_or_init(|| {
        let pts = outline();
        let cross = |a: Vec2, b: Vec2, c: Vec2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        let mut left: Vec<usize> = (0..pts.len()).collect();
        let mut out = Vec::with_capacity(pts.len());
        while left.len() > 3 {
            let n = left.len();
            let ear = (0..n).find(|&i| {
                let (a, b, c) = (pts[left[(i + n - 1) % n]], pts[left[i]], pts[left[(i + 1) % n]]);
                cross(a, b, c) > 0.0
                    && !left.iter().any(|&j| {
                        let p = pts[j];
                        p != a && p != b && p != c && cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
                    })
            });
            // (A straight run has no ear of its own: its middle point goes.)
            let i = ear.unwrap_or(0);
            if ear.is_some() {
                out.push([left[(i + n - 1) % n] as u32, left[i] as u32, left[(i + 1) % n] as u32]);
            }
            left.remove(i);
        }
        out.push([left[0] as u32, left[1] as u32, left[2] as u32]);
        (pts, out)
    })
}

/// Something on the pad: which button, where, and how large.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub button: u32,
    pub at: Vec2,
    pub size: Vec2,
    pub mark: &'static str,
}

const fn part(button: u32, x: f32, y: f32, w: f32, h: f32, mark: &'static str) -> Part {
    Part { button, at: vec2(x, y), size: vec2(w, h), mark }
}

/// The sticks' places: the left one's and the right one's.
pub fn sticks(playstation: bool) -> [Vec2; 2] {
    if playstation { [vec2(-0.27, 0.12), vec2(0.27, 0.12)] } else { [vec2(-0.54, -0.16), vec2(0.25, 0.12)] }
}

/// The pad's buttons.
pub fn parts(playstation: bool) -> Vec<Part> {
    let (dx, dy) = if playstation { (-0.55, -0.16) } else { (-0.26, 0.12) };
    let (fx, fy) = (0.55, -0.16);
    let face = if playstation { ["×", "○", "□", "△"] } else { ["A", "B", "X", "Y"] };
    let shoulder = if playstation { ["L2", "R2", "L1", "R1"] } else { ["LT", "RT", "LB", "RB"] };
    vec![
        part(PAD_LT, -0.53, -0.74, 0.25, 0.20, shoulder[0]),
        part(PAD_RT, 0.53, -0.74, 0.25, 0.20, shoulder[1]),
        part(pad::LB as u32, -0.51, -0.585, 0.42, 0.13, shoulder[2]),
        part(pad::RB as u32, 0.51, -0.585, 0.42, 0.13, shoulder[3]),
        part(pad::A as u32, fx, fy + 0.13, 0.125, 0.125, face[0]),
        part(pad::B as u32, fx + 0.13, fy, 0.125, 0.125, face[1]),
        part(pad::X as u32, fx - 0.13, fy, 0.125, 0.125, face[2]),
        part(pad::Y as u32, fx, fy - 0.13, 0.125, 0.125, face[3]),
        part(pad::UP as u32, dx, dy - 0.085, 0.085, 0.095, ""),
        part(pad::DOWN as u32, dx, dy + 0.085, 0.085, 0.095, ""),
        part(pad::LEFT as u32, dx - 0.085, dy, 0.095, 0.085, ""),
        part(pad::RIGHT as u32, dx + 0.085, dy, 0.095, 0.085, ""),
        part(pad::VIEW as u32, if playstation { -0.33 } else { -0.13 }, if playstation { -0.34 } else { -0.18 }, 0.08, 0.055, ""),
        part(pad::MENU as u32, if playstation { 0.33 } else { 0.13 }, if playstation { -0.34 } else { -0.18 }, 0.08, 0.055, ""),
    ]
}

/// A line beside the pad: which button (a stick's press is its button), how
/// high its words stand, and whether the line leaves it up or down before it
/// turns to them (else straight to the side).
pub struct Line {
    pub button: u32,
    pub y: f32,
    pub turns: bool,
}

const fn line(button: u32, y: f32, turns: bool) -> Line {
    Line { button, y, turns }
}

/// The lines at the left and at the right, top down, so that none crosses
/// another.
pub fn lines(playstation: bool) -> [Vec<Line>; 2] {
    let b = |b: u16| u32::from(b);
    let left = if playstation {
        vec![
            line(PAD_LT, -0.80, false),
            line(b(pad::LB), -0.58, false),
            line(b(pad::VIEW), -0.37, false),
            line(b(pad::UP), -0.16, false),
            line(b(pad::RIGHT), 0.06, true),
            line(b(pad::LS), 0.46, true),
        ]
    } else {
        vec![
            line(PAD_LT, -0.80, false),
            line(b(pad::LB), -0.58, false),
            line(b(pad::VIEW), -0.38, true),
            line(b(pad::LS), -0.16, false),
            line(b(pad::UP), 0.06, false),
            line(b(pad::RIGHT), 0.30, true),
        ]
    };
    let right = vec![
        line(PAD_RT, -0.86, false),
        line(b(pad::RB), -0.66, false),
        line(b(pad::MENU), -0.46, true),
        line(b(pad::Y), -0.27, false),
        line(b(pad::B), -0.07, false),
        line(b(pad::A), 0.13, true),
        line(b(pad::X), 0.33, true),
        line(b(pad::RS), 0.53, true),
    ];
    [left, right]
}

/// Where the pad stands in `rect`, and a unit's length (half its width).
pub fn place(rect: Rect) -> (Pos2, f32) {
    let u = (rect.width() * 0.235).min(rect.height() / 1.86);
    (pos2(rect.center().x, rect.center().y - 0.04 * u), u)
}

/// The pad in `rect`; `now`: how the real one is held; `does`: what a
/// button does, for the line beside it.
pub fn draw(p: &Painter, rect: Rect, playstation: bool, now: Option<Pad>, does: impl Fn(u32) -> Option<&'static str>) {
    let (c, u) = place(rect);
    let at = |v: Vec2| c + v * u;
    let pressed = |b: u32| {
        now.map_or(0.0, |n| match b {
            PAD_LT => n.lt,
            PAD_RT => n.rt,
            b => f32::from(u8::from(n.buttons & (b as u16) != 0)),
        })
    };
    let parts = parts(playstation);
    // The triggers and the shoulders stand behind the body.
    for part in &parts[..4] {
        button(p, part, at(part.at), u, pressed(part.button));
    }
    body_of(p, c, u);
    for part in &parts[4..] {
        button(p, part, at(part.at), u, pressed(part.button));
    }
    if playstation {
        let r = Rect::from_center_size(at(vec2(0.0, -0.26)), vec2(0.46, 0.24) * u);
        p.rect_filled(r, corner(8.0), white(5));
        p.rect_stroke(r, corner(8.0), Stroke::new(1.0, white(13)), StrokeKind::Inside);
    }
    for (i, s) in sticks(playstation).into_iter().enumerate() {
        let push = now.map_or(Vec2::ZERO, |n| if i == 0 { vec2(n.left.0, -n.left.1) } else { vec2(n.right.0, -n.right.1) });
        let held = pressed(u32::from(if i == 0 { pad::LS } else { pad::RS }));
        let o = at(s);
        p.circle_filled(o, 0.165 * u, mix(BAY_NIGHT, TEXT, 0.04));
        p.circle_stroke(o, 0.165 * u, Stroke::new(1.2, mix(white(15), TIDE, push.length().min(1.0))));
        let cap = o + push * 0.055 * u;
        p.circle_filled(cap, 0.115 * u, mix(mix(BAY_NIGHT, TEXT, 0.17), accent(), held));
        p.circle_stroke(cap, 0.115 * u, Stroke::new(1.4, white(20)));
        p.circle_stroke(cap, 0.075 * u, Stroke::new(1.0, white(10)));
    }
    // What each does, a line from it to its words.
    let find = |b: u32| {
        parts.iter().find(|q| q.button == b).map(|q| q.at).unwrap_or_else(|| sticks(playstation)[usize::from(b == u32::from(pad::RS))])
    };
    let mark = |b: u32| match b {
        b if b == u32::from(pad::LS) => if playstation { "L3" } else { "Left stick press" },
        b if b == u32::from(pad::RS) => if playstation { "R3" } else { "Right stick press" },
        b if b == u32::from(pad::UP) => "D-pad up",
        b if b == u32::from(pad::RIGHT) => "D-pad right",
        b if b == u32::from(pad::VIEW) => if playstation { "Create" } else { "View" },
        b if b == u32::from(pad::MENU) => if playstation { "Options" } else { "Menu" },
        b => parts.iter().find(|q| q.button == b).map_or("", |q| q.mark),
    };
    for (s, set) in lines(playstation).iter().enumerate() {
        let left = s == 0;
        for l in set {
            let Some(words) = does(l.button) else { continue };
            let lit = pressed(l.button).clamp(0.0, 1.0);
            let y = c.y + l.y * u;
            let edge = if left { rect.left() } else { rect.right() };
            let (align, sign) = if left { (Align2::LEFT_CENTER, -1.0) } else { (Align2::RIGHT_CENTER, 1.0) };
            let ink = mix(TEXT, accent(), lit);
            let name = p.text(pos2(edge, y - 8.0), align, words, strong(14.0), ink);
            let what = p.text(pos2(edge, y + 9.0), align, mark(l.button), body(12.0), TEXT_2);
            let end = pos2(if left { name.right().max(what.right()) + 10.0 } else { name.left().min(what.left()) - 10.0 }, y);
            // From the button's own edge, never over its letter.
            let o = at(find(l.button));
            let half = parts.iter().find(|q| q.button == l.button).map_or(Vec2::splat(0.165), |q| q.size * 0.5) * u;
            let pen = Stroke::new(1.0 + lit, mix(white(16), accent(), lit));
            let path = if l.turns {
                let up = if y < o.y { -1.0 } else { 1.0 };
                vec![o + vec2(0.0, up * (half.y + 3.0)), pos2(o.x, y), end]
            } else {
                let from = o + vec2(sign * (half.x + 3.0), 0.0);
                vec![from, pos2(from.x + sign * (y - from.y).abs(), y), end]
            };
            p.circle_filled(path[0], 2.2 + 1.2 * lit, mix(TEXT_2, accent(), lit));
            p.add(Shape::line(path, pen));
        }
    }
}

fn body_of(p: &Painter, c: Pos2, u: f32) {
    let (pts, fill) = shell();
    let (hi, lo) = (mix(BAY_NIGHT, TEXT, 0.19), mix(BAY_NIGHT, TEXT, 0.06));
    let mut m = Mesh::default();
    for q in pts {
        m.colored_vertex(c + *q * u, mix(hi, lo, ((q.y + 0.53) / 1.48).clamp(0.0, 1.0)));
    }
    for t in fill {
        m.add_triangle(t[0], t[1], t[2]);
    }
    p.add(Shape::Rect(
        eframe::egui::epaint::RectShape::filled(Rect::from_center_size(c + vec2(0.0, 0.34 * u), vec2(1.7, 0.9) * u), corner(90.0), shadow(0.55)).with_blur_width(46.0),
    ));
    p.add(Shape::mesh(m));
    p.add(Shape::closed_line(pts.iter().map(|q| c + *q * u).collect(), Stroke::new(1.6, white(24))));
}

fn button(p: &Painter, part: &Part, at: Pos2, u: f32, held: f32) {
    let r = Rect::from_center_size(at, part.size * u);
    let round = part.size.x == part.size.y;
    let radius = if round { corner(r.width() / 2.0) } else { corner((r.height() * 0.32).min(9.0)) };
    let ink = match part.mark {
        "A" => SIGNAL,
        "B" => ALERT,
        "X" => TIDE,
        "Y" => SODIUM,
        _ => accent(),
    };
    let r = if round { r.shrink(1.2 * held) } else { r };
    if held > 0.05 {
        p.add(Shape::Rect(eframe::egui::epaint::RectShape::filled(r.expand(4.0), corner(r.width()), fade(ink, 0.55 * held)).with_blur_width(16.0)));
    }
    p.rect_filled(r, radius, mix(mix(BAY_NIGHT, TEXT, 0.13), ink, held));
    p.rect_stroke(r, radius, Stroke::new(1.2, mix(white(20), ink, held)), StrokeKind::Inside);
    if !part.mark.is_empty() {
        let ink = mix(if round { mix(TEXT, ink, 0.55) } else { TEXT_2 }, BAY_NIGHT, held);
        p.text(r.center(), Align2::CENTER_CENTER, part.mark, strong((0.066 * u).clamp(9.0, 15.0)), ink);
    }
}

// ----------------------------------------------------------------- dials ---

/// The dial: the stick's travel, `dead` of it dark in the middle, where the
/// real stick is (`raw`) and what the game is given of it (`given`).
pub fn dial(p: &Painter, c: Pos2, r: f32, dead: f32, grabbed: f32, raw: Option<(f32, f32)>, curve: f32) {
    p.circle_filled(c, r, mix(BAY_NIGHT, TEXT, 0.05));
    for k in 1..4 {
        p.circle_stroke(c, r * k as f32 / 4.0, Stroke::new(1.0, white(5)));
    }
    p.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], Stroke::new(1.0, white(6)));
    p.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], Stroke::new(1.0, white(6)));
    p.circle_stroke(c, r, Stroke::new(1.5, white(20)));
    let d = (dead * r).max(4.0);
    p.circle_filled(c, d, fade(SODIUM, 0.16 + 0.12 * grabbed));
    p.circle_stroke(c, d, Stroke::new(1.5 + grabbed, SODIUM));
    // The handle the dead zone is dragged by.
    p.circle_filled(c + vec2(d.max(9.0), 0.0), 5.0 + 2.0 * grabbed, SODIUM);
    if let Some((x, y)) = raw {
        let at = c + vec2(x, -y) * r;
        let len = pad::push((x, y));
        if len > 0.001 {
            let g = c + vec2(x, -y) / x.hypot(y) * pad::shaped(len, dead, curve) * r;
            p.line_segment([c, g], Stroke::new(2.0, fade(TIDE, 0.8)));
            p.circle_filled(g, 5.5, TIDE);
        }
        p.circle_stroke(at, 7.0, Stroke::new(1.6, TEXT));
    }
}

/// The curve: how far the stick is pushed across, what the game is given
/// up. The handle is the curve half way past the dead zone.
pub fn curve(p: &Painter, r: Rect, dead: f32, curve: f32, grabbed: f32, raw: Option<(f32, f32)>) {
    p.rect_filled(r, corner(R_CONTROL), mix(BAY_NIGHT, TEXT, 0.05));
    p.rect_stroke(r, corner(R_CONTROL), Stroke::new(1.0, white(12)), StrokeKind::Inside);
    let q = r.shrink(10.0);
    let at = |x: f32, y: f32| pos2(q.left() + x * q.width(), q.bottom() - y * q.height());
    if dead > 0.0 {
        p.rect_filled(Rect::from_min_max(at(0.0, 1.0), at(dead, 0.0)), 0.0, fade(SODIUM, 0.13));
    }
    p.line_segment([at(0.0, 0.0), at(1.0, 1.0)], Stroke::new(1.0, white(10)));
    let line: Vec<Pos2> = (0..=60).map(|i| i as f32 / 60.0).map(|x| at(x, pad::shaped(x, dead, curve))).collect();
    p.add(Shape::line(line, Stroke::new(2.2, TIDE)));
    p.circle_filled(handle(q, dead, curve), 6.0 + 2.0 * grabbed, accent());
    if let Some(s) = raw {
        let x = pad::push(s);
        p.circle_stroke(at(x, pad::shaped(x, dead, curve)), 6.5, Stroke::new(1.8, TEXT));
    }
}

/// Where the curve's handle stands in the drawing's inside `q`.
pub fn handle(q: Rect, dead: f32, curve: f32) -> Pos2 {
    let x = dead + (1.0 - dead) * 0.5;
    pos2(q.left() + x * q.width(), q.bottom() - pad::shaped(x, dead, curve) * q.height())
}

/// A curve in a word.
pub fn curve_word(curve: f32) -> &'static str {
    match curve {
        c if c < 0.95 => "quicker",
        c if c <= 1.05 => "straight",
        c if c < 1.8 => "finer",
        _ => "much finer",
    }
}

/// The colour of a view of the keyboard.
pub fn colour_of(group: crate::keybind::Group) -> Color32 {
    match group {
        crate::keybind::Group::OnFoot => TIDE,
        crate::keybind::Group::Driving => NEON,
        crate::keybind::Group::Menus => SIGNAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(p: Vec2) -> bool {
        let pts = outline();
        let mut odd = false;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                odd = !odd;
            }
        }
        odd
    }

    #[test]
    fn the_body_is_one_shape_with_everything_on_it() {
        let (pts, fill) = shell();
        let area = |a: Vec2, b: Vec2, c: Vec2| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0;
        let whole: f32 = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).map(|(a, b)| (a.x * b.y - b.x * a.y) / 2.0).sum();
        let filled: f32 = fill.iter().map(|t| area(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]).abs()).sum();
        assert!(whole > 1.5 && (filled - whole).abs() < 0.01, "filled once, no more: {filled} of {whole}");
        for ps in [false, true] {
            for q in &parts(ps)[4..] {
                for d in [vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(-0.5, 0.5), vec2(0.5, 0.5)] {
                    assert!(inside(q.at + d * q.size), "{q:?}");
                }
            }
            for s in sticks(ps) {
                for a in 0..12 {
                    assert!(inside(s + Vec2::angled(a as f32 * 0.5236) * 0.165), "{s:?}");
                }
            }
        }
    }

    #[test]
    fn no_two_parts_are_drawn_over_each_other() {
        for ps in [false, true] {
            let mut all: Vec<Rect> = parts(ps).iter().map(|q| Rect::from_center_size(q.at.to_pos2(), q.size * 0.96)).collect();
            all.extend(sticks(ps).map(|s| Rect::from_center_size(s.to_pos2(), Vec2::splat(0.23))));
            for (i, a) in all.iter().enumerate() {
                for b in &all[..i] {
                    // Round ones may share a box's corner.
                    assert!(!a.shrink(0.012).intersect(b.shrink(0.012)).is_positive(), "{ps} {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn every_line_names_a_button_and_none_crosses_another() {
        for ps in [false, true] {
            for (side, set) in lines(ps).iter().enumerate() {
                assert!(set.iter().all(|l| crate::keybind::pad_does(l.button).is_some()));
                assert!(set.windows(2).all(|w| w[1].y - w[0].y >= 0.185), "room for two lines of words");
                let path = |l: &Line| {
                    let o = parts(ps).iter().find(|q| q.button == l.button).map(|q| q.at).unwrap_or_else(|| sticks(ps)[usize::from(l.button == u32::from(pad::RS))]);
                    let out: f32 = if side == 0 { -1.6 } else { 1.6 };
                    let bend = if l.turns { vec2(o.x, l.y) } else { vec2(o.x + out.signum() * (l.y - o.y).abs(), l.y) };
                    [o, bend, vec2(out, l.y)]
                };
                let cross = |a: Vec2, b: Vec2, c: Vec2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
                let hits = |a: [Vec2; 2], b: [Vec2; 2]| {
                    cross(a[0], a[1], b[0]) * cross(a[0], a[1], b[1]) < -1e-6 && cross(b[0], b[1], a[0]) * cross(b[0], b[1], a[1]) < -1e-6
                };
                for (i, a) in set.iter().enumerate() {
                    for b in &set[..i] {
                        let (p, q) = (path(a), path(b));
                        for m in 0..2 {
                            for n in 0..2 {
                                assert!(!hits([p[m], p[m + 1]], [q[n], q[n + 1]]), "{ps} {side}: {:#x} {:#x}", a.button, b.button);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_curves_handle_is_on_the_curve_and_a_drag_puts_it_under_the_finger() {
        let q = Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 100.0));
        for dead in [0.0, 0.2] {
            for y in [0.25f32, 0.5] {
                let c = pad::curve_through(y);
                assert!((q.bottom() - handle(q, dead, c).y - y * 100.0).abs() < 2.0, "{dead} {y}");
            }
        }
    }
}
