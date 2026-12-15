//! Depth, done honestly in 2D: an elevation (tinted shadows under a
//! surface, a lighter rim along its top and a faint shade inside its foot),
//! and the tilt a tile answers the pointer with: a specular highlight that
//! follows the cursor, the shadow shifting the other way and the content
//! leaning a little toward it. Nothing is skewed, so text stays sharp.

use eframe::egui::{
    Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2, epaint::RectShape, pos2, vec2,
};

use super::tokens::{self, Elevation};

/// How far a tile's shadow shifts away from the pointer, and how far its
/// content leans toward it, at full tilt (points).
pub const TILT_SHADOW: f32 = 4.0;
pub const TILT_CONTENT: f32 = 2.0;
/// The specular highlight's strength at full tilt (white, 0 to 1).
pub const TILT_SHINE: f32 = 0.08;

/// Where the pointer is over `rect`, from -1 (left, top) to 1 (right,
/// bottom), clamped; the centre when there is no pointer.
pub fn lean(rect: Rect, pointer: Option<Pos2>) -> Vec2 {
    let Some(p) = pointer else { return Vec2::ZERO };
    if rect.width() <= 0.0 || rect.height() <= 0.0 || !p.x.is_finite() || !p.y.is_finite() {
        return Vec2::ZERO;
    }
    let c = rect.center();
    vec2(
        ((p.x - c.x) / (rect.width() / 2.0)).clamp(-1.0, 1.0),
        ((p.y - c.y) / (rect.height() / 2.0)).clamp(-1.0, 1.0),
    )
}

/// A tilt: `lean` (from [`lean`]) by `amount` (0 at rest to 1 under the
/// pointer, eased).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tilt {
    /// Where the shadow goes: away from the pointer.
    pub shadow: Vec2,
    /// Where the content goes: toward it.
    pub content: Vec2,
    /// The highlight's strength.
    pub shine: f32,
}

impl Tilt {
    pub const NONE: Tilt = Tilt { shadow: Vec2::ZERO, content: Vec2::ZERO, shine: 0.0 };

    pub fn new(lean: Vec2, amount: f32) -> Self {
        let amount = if amount.is_nan() { 0.0 } else { amount.clamp(0.0, 1.0) };
        Self {
            shadow: -lean * TILT_SHADOW * amount,
            content: lean * TILT_CONTENT * amount,
            shine: TILT_SHINE * amount,
        }
    }
}

/// The shadows under a surface at `e`, shifted by `shift`.
pub fn shadow(out: &mut Vec<Shape>, rect: Rect, radius: f32, e: &Elevation, shift: Vec2) {
    if e.ambient_alpha > 0.0 {
        out.push(Shape::Rect(
            RectShape::filled(
                rect.translate(vec2(0.0, e.ambient_y) + shift * 1.5).shrink(2.0),
                tokens::corner(radius),
                tokens::shadow(e.ambient_alpha),
            )
            .with_blur_width(e.ambient_blur),
        ));
    }
    if e.key_alpha > 0.0 {
        out.push(Shape::Rect(
            RectShape::filled(
                rect.translate(vec2(0.0, e.key_y) + shift),
                tokens::corner(radius),
                tokens::shadow(e.key_alpha),
            )
            .with_blur_width(e.key_blur),
        ));
    }
}

/// The points round a rounded rect, clockwise from the top-left corner's
/// start, `per_corner` on each corner's arc.
fn outline(rect: Rect, radius: f32, per_corner: usize, out: &mut Vec<Pos2>) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * std::f32::consts::PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 0.5 * std::f32::consts::PI),
    ];
    let n = per_corner.max(1);
    for (c, start) in corners {
        for i in 0..=n {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / n as f32;
            out.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
}

/// The segments a corner's arc gets at `radius`.
fn arc_steps(radius: f32) -> usize {
    ((radius / 2.5).ceil() as usize).clamp(2, 10)
}

/// The rim: a 1 px band inside the edge, light along the top (`top`, a
/// white share), fading down the sides to `side`, and a dark shade along
/// the foot (`foot`).
pub fn rim(out: &mut Vec<Shape>, rect: Rect, radius: f32, top: f32, side: f32, foot: f32) {
    let mut pts = Vec::with_capacity(4 * 11);
    outline(rect, radius, arc_steps(radius), &mut pts);
    let inner_rect = rect.shrink(1.0);
    let mut inner = Vec::with_capacity(pts.len());
    outline(inner_rect, (radius - 1.0).max(0.0), arc_steps(radius), &mut inner);
    let reach = (radius * 1.6).max(10.0).min(rect.height() / 2.0);
    let colour = |y: f32| -> Color32 {
        let from_top = ((y - rect.top()) / reach).clamp(0.0, 1.0);
        let from_foot = ((rect.bottom() - y) / reach).clamp(0.0, 1.0);
        let light = side + (top - side) * (1.0 - from_top) * (1.0 - from_top);
        let dark = foot * (1.0 - from_foot);
        if dark > light * 0.5 {
            tokens::shadow(dark)
        } else {
            tokens::white((light * 100.0).round().clamp(0.0, 100.0) as u8)
        }
    };
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(pts.len() * 2);
    mesh.reserve_triangles(pts.len() * 2);
    for (o, i) in pts.iter().zip(&inner) {
        let c = colour(o.y);
        mesh.colored_vertex(*o, c);
        mesh.colored_vertex(*i, c);
    }
    let n = pts.len() as u32;
    for k in 0..n {
        let (a, b) = (2 * k, 2 * ((k + 1) % n));
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b + 1, b);
    }
    out.push(Shape::mesh(mesh));
}

/// A rounded rect filled from `top` to `bottom` (a vertical gradient).
pub fn gradient(out: &mut Vec<Shape>, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let mut pts = Vec::with_capacity(4 * 11);
    outline(rect, radius, arc_steps(radius), &mut pts);
    let mut mesh = Mesh::default();
    let c = rect.center();
    let at = |y: f32| tokens::mix(top, bottom, (y - rect.top()) / rect.height().max(1.0));
    mesh.colored_vertex(c, at(c.y));
    for q in &pts {
        mesh.colored_vertex(*q, at(q.y));
    }
    let n = pts.len() as u32;
    for k in 0..n {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    out.push(Shape::mesh(mesh));
}

/// A light on a rounded rect at `at` (inside it), `strength` of white at
/// its middle, gone by `reach`: a fan from the light to the edge, so it
/// keeps to the rounded corners.
pub fn highlight(out: &mut Vec<Shape>, rect: Rect, radius: f32, at: Pos2, reach: f32, strength: f32) {
    if strength <= 0.0 || reach <= 0.0 {
        return;
    }
    let at = rect.shrink(1.0).clamp(at);
    let mut pts = Vec::with_capacity(4 * 11);
    outline(rect, radius, arc_steps(radius), &mut pts);
    let glow = |q: Pos2| {
        let d = (1.0 - q.distance(at) / reach).clamp(0.0, 1.0);
        tokens::white((strength * d * d * 100.0).round().clamp(0.0, 100.0) as u8)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(at, glow(at));
    // Two rings: half way out and the edge, so the fall-off reads round.
    for q in &pts {
        let mid = at + (*q - at) * 0.5;
        mesh.colored_vertex(mid, glow(mid));
        mesh.colored_vertex(*q, glow(*q));
    }
    let n = pts.len() as u32;
    for k in 0..n {
        let (m0, e0) = (1 + 2 * k, 2 + 2 * k);
        let (m1, e1) = (1 + 2 * ((k + 1) % n), 2 + 2 * ((k + 1) % n));
        mesh.add_triangle(0, m0, m1);
        mesh.add_triangle(m0, e0, e1);
        mesh.add_triangle(m0, e1, m1);
    }
    out.push(Shape::mesh(mesh));
}

/// A glass surface at elevation `level`: its shadows, its fill and its
/// rim (light along the top, a shade inside the foot), as shapes.
pub fn surface_shapes(out: &mut Vec<Shape>, rect: Rect, radius: f32, level: f32, fill: Color32, tilt: Tilt) {
    let e = tokens::elevation(level);
    shadow(out, rect, radius, &e, tilt.shadow);
    out.push(Shape::Rect(RectShape::filled(rect, tokens::corner(radius), fill)));
    rim(out, rect, radius, 0.14 * e.rim, 0.045, e.shade);
}

/// [`surface_shapes`], painted.
pub fn surface(p: &Painter, rect: Rect, radius: f32, level: f32, fill: Color32, tilt: Tilt) {
    let mut out = Vec::with_capacity(5);
    surface_shapes(&mut out, rect, radius, level, fill, tilt);
    p.add(Shape::Vec(out));
}

/// The specular light of a tilted tile, painted (none without shine).
pub fn shine(p: &Painter, rect: Rect, radius: f32, at: Pos2, tilt: Tilt) {
    if tilt.shine > 0.0 {
        let mut out = Vec::with_capacity(1);
        highlight(&mut out, rect, radius, at, rect.width().max(rect.height()) * 0.75, tilt.shine);
        p.add(Shape::Vec(out));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lean_is_where_the_pointer_is_clamped_to_the_tile() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        assert_eq!(lean(r, Some(pos2(100.0, 50.0))), Vec2::ZERO);
        assert_eq!(lean(r, Some(pos2(200.0, 0.0))), vec2(1.0, -1.0));
        assert_eq!(lean(r, Some(pos2(150.0, 75.0))), vec2(0.5, 0.5));
        assert_eq!(lean(r, Some(pos2(900.0, -900.0))), vec2(1.0, -1.0));
        assert_eq!(lean(r, None), Vec2::ZERO);
        assert_eq!(lean(Rect::NOTHING, Some(pos2(1.0, 1.0))), Vec2::ZERO);
        assert_eq!(lean(r, Some(pos2(f32::NAN, 1.0))), Vec2::ZERO);
    }

    #[test]
    fn a_tilt_shifts_the_shadow_away_and_the_content_toward_the_pointer() {
        let t = Tilt::new(vec2(1.0, -0.5), 1.0);
        assert_eq!(t.shadow, vec2(-TILT_SHADOW, TILT_SHADOW / 2.0));
        assert_eq!(t.content, vec2(TILT_CONTENT, -TILT_CONTENT / 2.0));
        assert!((t.shine - TILT_SHINE).abs() < 1e-6);
        // Within the brief's bounds: 4 px of shadow, 2 px of content, a
        // highlight of 6 to 10% white.
        assert!(TILT_SHADOW <= 4.0 && TILT_CONTENT <= 2.0);
        assert!((0.06..=0.10).contains(&TILT_SHINE));
        assert_eq!(Tilt::new(vec2(1.0, 1.0), 0.0), Tilt::NONE);
        assert_eq!(Tilt::new(vec2(1.0, 1.0), f32::NAN), Tilt::NONE);
        let half = Tilt::new(vec2(1.0, 0.0), 0.5);
        assert_eq!(half.content, vec2(TILT_CONTENT / 2.0, 0.0));
    }

    #[test]
    fn the_outline_goes_round_the_rounded_rect() {
        let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 40.0));
        let mut pts = Vec::new();
        outline(r, 10.0, 4, &mut pts);
        assert_eq!(pts.len(), 4 * 5);
        for q in &pts {
            assert!(r.expand(0.01).contains(*q), "{q:?}");
        }
        // The first corner starts on the left edge and ends on the top.
        assert!((pts[0].x - 10.0).abs() < 1e-3 && (pts[4].y - 10.0).abs() < 1e-3);
        // A radius past half the height is held to it.
        pts.clear();
        outline(r, 80.0, 2, &mut pts);
        assert!(pts.iter().all(|q| r.expand(0.01).contains(*q)));
    }
}
