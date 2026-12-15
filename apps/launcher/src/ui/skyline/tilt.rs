//! The hero's tilt: the whole scene, its rounded frame included, turned a
//! few degrees about its upright middle line toward the pointer, by moving
//! its meshes' vertices (a perspective, so straight lines stay straight).
//! The side away from the pointer recedes: it gets shorter and narrower,
//! and the middle of the scene moves toward it. The two upright edges stay
//! where the hero's place has them, and nothing grows past its top or its
//! foot, so the page around never moves.

use eframe::egui::{Mesh, Pos2, Rect, pos2};

/// How much shorter the receding edge is at a full pull: about 3 degrees
/// of turn, seen from a hero's width away.
pub const TILT_EDGE: f32 = 0.05;

/// The perspective for one frame (none: the scene as laid out).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Warp {
    /// The frame's middle, and half its width.
    c: Pos2,
    half: f32,
    /// The turn: positive turns the right edge away.
    e: f32,
}

impl Warp {
    pub const NONE: Warp = Warp { c: Pos2::ZERO, half: 0.0, e: 0.0 };

    /// The tilt of `frame` for a `lean` of -1 (the left edge away) to 1
    /// (the right edge away).
    pub fn new(frame: Rect, lean: f32) -> Self {
        let lean = if lean.is_finite() { lean.clamp(-1.0, 1.0) } else { 0.0 };
        if lean == 0.0 || frame.width() <= 0.0 {
            return Self::NONE;
        }
        // The depth term (2e) sets how much the far edge shortens.
        Warp { c: frame.center(), half: frame.width() * 0.5, e: lean * TILT_EDGE * 0.5 }
    }

    pub fn is_none(&self) -> bool {
        self.e == 0.0
    }

    /// Where `p` lands. The x is the perspective, scaled and moved so the
    /// two upright edges stay put; the y is scaled so the nearer edge keeps
    /// its height.
    pub fn at(&self, p: Pos2) -> Pos2 {
        if self.e == 0.0 || self.half <= 0.0 {
            return p;
        }
        let e = self.e;
        let u = (p.x - self.c.x) / self.half;
        // Past the edges only by the layers' spare room: d stays near 1.
        let d = (1.0 + e * u).max(0.5);
        let x = self.c.x + self.half * ((1.0 - e * e) * u / d + e);
        let y = self.c.y + (p.y - self.c.y) * (1.0 - e.abs()) / d;
        pos2(x, y)
    }

    /// Every vertex of `mesh` moved.
    pub fn mesh(&self, mesh: &mut Mesh) {
        if self.is_none() {
            return;
        }
        for v in &mut mesh.vertices {
            v.pos = self.at(v.pos);
        }
    }

    /// The rows between which moving parts may be drawn: under the top
    /// corners and over the bottom ones of `frame` (radius `r`) as tilted.
    pub fn inner_rows(&self, frame: Rect, r: f32) -> (f32, f32) {
        let top = [frame.left(), frame.right()].map(|x| self.at(pos2(x, frame.top() + r)).y);
        let foot = [frame.left(), frame.right()].map(|x| self.at(pos2(x, frame.bottom() - r)).y);
        (top[0].max(top[1]), foot[0].min(foot[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    fn frame() -> Rect {
        Rect::from_min_size(pos2(100.0, 40.0), vec2(1000.0, 476.0))
    }

    #[test]
    fn at_rest_nothing_moves() {
        let f = frame();
        for lean in [0.0, f32::NAN, f32::INFINITY] {
            let w = Warp::new(f, lean);
            assert!(w.is_none());
            assert_eq!(w.at(pos2(123.0, 456.0)), pos2(123.0, 456.0));
        }
    }

    #[test]
    fn the_tilt_is_a_few_degrees_and_keeps_inside_the_heros_place() {
        let f = frame();
        for lean in [-1.0f32, -0.4, 0.3, 1.0, 7.0] {
            let w = Warp::new(f, lean);
            // The upright edges stay where they are, and stay upright.
            for y in [f.top(), f.center().y, f.bottom()] {
                assert!((w.at(pos2(f.left(), y)).x - f.left()).abs() < 1e-3);
                assert!((w.at(pos2(f.right(), y)).x - f.right()).abs() < 1e-3);
            }
            // Nothing grows past the top or the foot.
            for x in [f.left(), f.center().x, f.right()] {
                assert!(w.at(pos2(x, f.top())).y >= f.top() - 1e-3);
                assert!(w.at(pos2(x, f.bottom())).y <= f.bottom() + 1e-3);
            }
            // The receding edge is shorter, by no more than TILT_EDGE.
            let height = |x: f32| w.at(pos2(x, f.bottom())).y - w.at(pos2(x, f.top())).y;
            let (near, far) = if lean > 0.0 { (f.left(), f.right()) } else { (f.right(), f.left()) };
            assert!((height(near) - f.height()).abs() < 1e-2, "{lean}");
            let short = 1.0 - height(far) / f.height();
            assert!(short > 0.0 && short <= TILT_EDGE + 1e-4, "{lean}: {short}");
            // In degrees, seen from a frame's width away (the far edge's
            // shortening is the sine of the turn): a few.
            let degrees = short.asin().to_degrees();
            assert!(degrees < 3.5, "{degrees}");
            if lean.abs() >= 1.0 {
                assert!(degrees > 2.0, "{degrees}");
            }
            // Straight lines stay straight: three points on a slanted line.
            let (a, b) = (pos2(200.0, 100.0), pos2(900.0, 400.0));
            let m = a.lerp(b, 0.37);
            let (wa, wb, wm) = (w.at(a), w.at(b), w.at(m));
            let cross = (wb - wa).x * (wm - wa).y - (wb - wa).y * (wm - wa).x;
            assert!(cross.abs() < 0.05, "{cross}");
        }
        // The moving parts' rows keep clear of the tilted corners.
        let w = Warp::new(f, 1.0);
        let (top, foot) = w.inner_rows(f, 22.0);
        assert!(top >= f.top() + 22.0 && foot <= f.bottom() - 22.0 && top < foot);
    }
}
