//! A small software rasterizer for the share card: an RGBA canvas, and
//! paths (lines, quadratic and cubic curves, so glyph outlines too) filled
//! with anti-aliased coverage by the signed-area accumulation that font
//! rasterizers use. Plain arithmetic, no threads and no SIMD, so the same
//! card gives the same pixels on every machine.

/// A point in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub const fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

/// An outline made of straight segments (curves are flattened as they are
/// added); filled by the non-zero rule.
#[derive(Debug, Default, Clone)]
pub struct Path {
    lines: Vec<(Pt, Pt)>,
    start: Option<Pt>,
    at: Option<Pt>,
}

/// Curves are cut into segments that stray at most this far (pixels).
const TOLERANCE: f32 = 0.15;

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(&mut self, p: Pt) {
        self.close();
        self.start = Some(p);
        self.at = Some(p);
    }

    pub fn line_to(&mut self, p: Pt) {
        let Some(from) = self.at else {
            self.move_to(p);
            return;
        };
        if from != p {
            self.lines.push((from, p));
        }
        self.at = Some(p);
    }

    pub fn quad_to(&mut self, c: Pt, p: Pt) {
        let Some(p0) = self.at else {
            self.move_to(p);
            return;
        };
        // Wang's formula for a degree-2 curve.
        let dd = ((p0.x - 2.0 * c.x + p.x).powi(2) + (p0.y - 2.0 * c.y + p.y).powi(2)).sqrt();
        let n = ((dd / (4.0 * TOLERANCE)).sqrt().ceil() as usize).clamp(1, 64);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.line_to(pt(
                u * u * p0.x + 2.0 * u * t * c.x + t * t * p.x,
                u * u * p0.y + 2.0 * u * t * c.y + t * t * p.y,
            ));
        }
    }

    pub fn cubic_to(&mut self, c1: Pt, c2: Pt, p: Pt) {
        let Some(p0) = self.at else {
            self.move_to(p);
            return;
        };
        let d = |a: Pt, b: Pt, c: Pt| {
            ((a.x - 2.0 * b.x + c.x).powi(2) + (a.y - 2.0 * b.y + c.y).powi(2)).sqrt()
        };
        // Wang's formula for a degree-3 curve.
        let dd = d(p0, c1, c2).max(d(c1, c2, p));
        let n = ((0.75 * dd / TOLERANCE).sqrt().ceil() as usize).clamp(1, 96);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line_to(pt(
                a * p0.x + b * c1.x + c * c2.x + e * p.x,
                a * p0.y + b * c1.y + c * c2.y + e * p.y,
            ));
        }
    }

    /// Ends the outline being drawn back at its start.
    pub fn close(&mut self) {
        if let (Some(s), Some(a)) = (self.start, self.at)
            && s != a
        {
            self.lines.push((a, s));
        }
        self.at = self.start;
    }

    /// A rectangle.
    pub fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Path {
        let mut p = Path::new();
        p.move_to(pt(x0, y0));
        p.line_to(pt(x1, y0));
        p.line_to(pt(x1, y1));
        p.line_to(pt(x0, y1));
        p.close();
        p
    }

    /// A rectangle with corners of radius `r`.
    pub fn round_rect(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Path {
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        if r <= 0.0 {
            return Path::rect(x0, y0, x1, y1);
        }
        // The control distance of a quarter circle drawn as one cubic.
        let k = 0.552_284_8 * r;
        let mut p = Path::new();
        p.move_to(pt(x0 + r, y0));
        p.line_to(pt(x1 - r, y0));
        p.cubic_to(pt(x1 - r + k, y0), pt(x1, y0 + r - k), pt(x1, y0 + r));
        p.line_to(pt(x1, y1 - r));
        p.cubic_to(pt(x1, y1 - r + k), pt(x1 - r + k, y1), pt(x1 - r, y1));
        p.line_to(pt(x0 + r, y1));
        p.cubic_to(pt(x0 + r - k, y1), pt(x0, y1 - r + k), pt(x0, y1 - r));
        p.line_to(pt(x0, y0 + r));
        p.cubic_to(pt(x0, y0 + r - k), pt(x0 + r - k, y0), pt(x0 + r, y0));
        p.close();
        p
    }

    /// The segments, every outline closed.
    fn segments(&self) -> Vec<(Pt, Pt)> {
        let mut lines = self.lines.clone();
        if let (Some(s), Some(a)) = (self.start, self.at)
            && s != a
        {
            lines.push((a, s));
        }
        lines
    }
}

/// An RGBA picture, rows top to bottom, 8 bits a channel, not
/// premultiplied.
#[derive(Debug, Clone, PartialEq)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Canvas {
    /// A canvas of `width` x `height` filled with `colour`, opaque.
    pub fn new(width: u32, height: u32, colour: [u8; 3]) -> Self {
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..width as usize * height as usize {
            rgba.extend_from_slice(&[colour[0], colour[1], colour[2], 255]);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// The pixel at `x`, `y`.
    #[cfg(test)]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// Lays `colour` over the pixel at `x`, `y` by `cover` (0 to 1) and the
    /// colour's own alpha.
    fn blend(&mut self, x: usize, y: usize, cover: f32, colour: [u8; 4]) {
        let a = cover.clamp(0.0, 1.0) * f32::from(colour[3]) / 255.0;
        if a <= 0.0 {
            return;
        }
        let i = (y * self.width as usize + x) * 4;
        for c in 0..3 {
            let d = f32::from(self.rgba[i + c]);
            self.rgba[i + c] = (d + (f32::from(colour[c]) - d) * a).round() as u8;
        }
        let d = f32::from(self.rgba[i + 3]);
        self.rgba[i + 3] = (d + (255.0 - d) * a).round() as u8;
    }

    /// An axis-aligned rectangle, its edges anti-aliased.
    pub fn fill_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, colour: [u8; 4]) {
        self.fill(&Path::rect(x0, y0, x1, y1), colour);
    }

    /// `path` filled with `colour` (non-zero rule).
    pub fn fill(&mut self, path: &Path, colour: [u8; 4]) {
        let lines = path.segments();
        if lines.is_empty() || colour[3] == 0 {
            return;
        }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (a, b) in &lines {
            for p in [a, b] {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
        }
        if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
            return;
        }
        let x0 = (min_x.floor().max(0.0) as i64).min(i64::from(self.width));
        let y0 = (min_y.floor().max(0.0) as i64).min(i64::from(self.height));
        let x1 = (max_x.ceil().max(0.0) as i64).min(i64::from(self.width));
        let y1 = (max_y.ceil().max(0.0) as i64).min(i64::from(self.height));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut acc = Accumulator::new(w, h);
        let (ox, oy) = (x0 as f32, y0 as f32);
        for (a, b) in &lines {
            acc.line(pt(a.x - ox, a.y - oy), pt(b.x - ox, b.y - oy));
        }
        for row in 0..h {
            let mut sum = 0.0f32;
            for col in 0..w {
                sum += acc.area[row * (w + 2) + col];
                let cover = sum.abs().min(1.0);
                if cover > 1.0 / 512.0 {
                    self.blend(x0 as usize + col, y0 as usize + row, cover, colour);
                }
            }
        }
    }
}

/// Signed area per pixel, summed along each row into coverage.
struct Accumulator {
    w: usize,
    h: usize,
    area: Vec<f32>,
}

impl Accumulator {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            area: vec![0.0; (w + 2) * h],
        }
    }

    fn add(&mut self, row: usize, col: i64, v: f32) {
        let col = col.clamp(0, self.w as i64 + 1) as usize;
        self.area[row * (self.w + 2) + col] += v;
    }

    /// The segment from `p0` to `p1` (in the accumulator's pixels).
    fn line(&mut self, p0: Pt, p1: Pt) {
        if p0.y == p1.y {
            return;
        }
        let (dir, p0, p1) = if p0.y < p1.y {
            (1.0, p0, p1)
        } else {
            (-1.0, p1, p0)
        };
        let dxdy = (p1.x - p0.x) / (p1.y - p0.y);
        let top = p0.y.max(0.0);
        let bottom = p1.y.min(self.h as f32);
        if bottom <= top {
            return;
        }
        let mut x = p0.x + (top - p0.y) * dxdy;
        let wf = self.w as f32;
        let mut y = top.floor() as usize;
        while (y as f32) < bottom && y < self.h {
            let row_top = (y as f32).max(top);
            let row_bottom = ((y + 1) as f32).min(bottom);
            let dy = row_bottom - row_top;
            let x_next = x + dxdy * dy;
            let d = dy * dir;
            // Within the row's pixels: what lies left of them counts as at
            // their left edge, what lies right of them is outside.
            let (a, b) = if x < x_next { (x, x_next) } else { (x_next, x) };
            let (a, b) = (a.clamp(0.0, wf), b.clamp(0.0, wf));
            let a_floor = a.floor();
            let ai = a_floor as i64;
            let b_ceil = b.ceil();
            let bi = b_ceil as i64;
            if bi <= ai + 1 {
                let mid = 0.5 * (a + b) - a_floor;
                self.add(y, ai, d - d * mid);
                self.add(y, ai + 1, d * mid);
            } else {
                let s = 1.0 / (b - a);
                let af = a - a_floor;
                let a0 = 0.5 * s * (1.0 - af) * (1.0 - af);
                let bf = b - b_ceil + 1.0;
                let am = 0.5 * s * bf * bf;
                self.add(y, ai, d * a0);
                if bi == ai + 2 {
                    self.add(y, ai + 1, d * (1.0 - a0 - am));
                } else {
                    let a1 = s * (1.5 - af);
                    self.add(y, ai + 1, d * (a1 - a0));
                    for xi in ai + 2..bi - 1 {
                        self.add(y, xi, d * s);
                    }
                    let a2 = a1 + (bi - ai - 3) as f32 * s;
                    self.add(y, bi - 1, d * (1.0 - a2 - am));
                }
                self.add(y, bi, d * am);
            }
            x = x_next;
            y += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 4] = [255, 255, 255, 255];

    #[test]
    fn a_whole_pixel_rectangle_fills_exactly() {
        let mut c = Canvas::new(8, 6, [0, 0, 0]);
        c.fill_rect(2.0, 1.0, 5.0, 4.0, WHITE);
        for y in 0..6 {
            for x in 0..8 {
                let inside = (2..5).contains(&x) && (1..4).contains(&y);
                let want = if inside { 255 } else { 0 };
                assert_eq!(c.pixel(x, y), [want, want, want, 255], "({x}, {y})");
            }
        }
    }

    #[test]
    fn half_pixel_edges_are_half_covered() {
        let mut c = Canvas::new(4, 1, [0, 0, 0]);
        c.fill_rect(0.5, 0.0, 2.5, 1.0, WHITE);
        let row: Vec<u8> = (0..4).map(|x| c.pixel(x, 0)[0]).collect();
        assert_eq!(row, [128, 255, 128, 0]);
    }

    #[test]
    fn a_circle_covers_about_its_area() {
        let mut c = Canvas::new(64, 64, [0, 0, 0]);
        let r = 20.0;
        c.fill(&Path::round_rect(12.0, 12.0, 52.0, 52.0, r), WHITE);
        let total: f64 = (0..64)
            .flat_map(|y| (0..64).map(move |x| (x, y)))
            .map(|(x, y)| f64::from(c.pixel(x, y)[0]) / 255.0)
            .sum();
        let want = std::f64::consts::PI * 400.0;
        assert!((total - want).abs() / want < 0.01, "{total} against {want}");
    }

    #[test]
    fn overlapping_outlines_of_one_direction_do_not_double() {
        // Variable fonts draw a glyph as overlapping outlines: non-zero.
        let mut p = Path::rect(0.0, 0.0, 6.0, 4.0);
        let q = Path::rect(3.0, 0.0, 8.0, 4.0);
        p.lines.extend(q.segments());
        let mut c = Canvas::new(8, 4, [0, 0, 0]);
        c.fill(&p, [200, 100, 50, 255]);
        assert_eq!(c.pixel(4, 2), [200, 100, 50, 255]);
        assert_eq!(c.pixel(7, 2), [200, 100, 50, 255]);
    }

    #[test]
    fn shapes_off_the_canvas_are_clipped() {
        let mut c = Canvas::new(4, 4, [0, 0, 0]);
        c.fill_rect(-10.0, -10.0, 2.0, 2.0, WHITE);
        c.fill_rect(10.0, 10.0, 20.0, 20.0, WHITE);
        assert_eq!(c.pixel(0, 0)[0], 255);
        assert_eq!(c.pixel(1, 1)[0], 255);
        assert_eq!(c.pixel(2, 2)[0], 0);
        assert_eq!(c.pixel(3, 3)[0], 0);
    }

    #[test]
    fn translucent_colours_blend_over_what_is_there() {
        let mut c = Canvas::new(1, 1, [100, 100, 100]);
        c.fill_rect(0.0, 0.0, 1.0, 1.0, [200, 0, 100, 128]);
        assert_eq!(c.pixel(0, 0), [150, 50, 100, 255]);
    }
}
