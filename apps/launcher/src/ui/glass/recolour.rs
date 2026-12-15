//! The pages' own painting, in Glass's palette: what a page paints by hand
//! in Classic's colours (`theme::TEXT`, `theme::ACCENT`, ...) is re-coloured
//! into Glass's (`tokens::CLASSIC_TO_GLASS`) as the frame ends, before it
//! is turned into triangles. Glass's own colours are not in the table and
//! pass through. Runs only on frames that are drawn (none at rest), in
//! place, without allocating except for a rare text of several colours.

use std::cell::RefCell;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, LayerId, Shape,
    epaint::{ColorMode, PathStroke},
    layers::ShapeIdx,
};

use super::tokens::recolour;

thread_local! {
    /// The layers to go through, kept between frames so the list is not
    /// built anew each one.
    static LAYERS: RefCell<Vec<LayerId>> = const { RefCell::new(Vec::new()) };
}

/// Re-colours every layer painted this frame.
pub fn frame(ctx: &egui::Context) {
    LAYERS.with_borrow_mut(|layers| {
        layers.clear();
        layers.push(LayerId::background());
        ctx.memory(|m| layers.extend(m.layer_ids()));
        ctx.graphics_mut(|g| {
            for layer in layers.iter() {
                let Some(list) = g.get_mut(*layer) else { continue };
                for i in 0..list.next_idx().0 {
                    list.mutate_shape(ShapeIdx(i), |s| shape(&mut s.shape));
                }
            }
        });
    });
}

fn stroke(s: &mut egui::Stroke) {
    s.color = recolour(s.color);
}

fn path_stroke(s: &mut PathStroke) {
    if let ColorMode::Solid(c) = &mut s.color {
        *c = recolour(*c);
    }
}

/// One shape, in place.
pub fn shape(s: &mut Shape) {
    match s {
        Shape::Noop | Shape::Callback(_) | Shape::Clear(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(shape),
        Shape::Circle(c) => {
            c.fill = recolour(c.fill);
            stroke(&mut c.stroke);
        }
        Shape::Ellipse(e) => {
            e.fill = recolour(e.fill);
            stroke(&mut e.stroke);
        }
        Shape::LineSegment { stroke: s, .. } => stroke(s),
        Shape::Path(p) => {
            p.fill = recolour(p.fill);
            path_stroke(&mut p.stroke);
        }
        Shape::Band(b) => {
            b.fill = recolour(b.fill);
            stroke(&mut b.stroke);
        }
        Shape::Rect(r) => {
            r.fill = recolour(r.fill);
            stroke(&mut r.stroke);
        }
        Shape::QuadraticBezier(b) => {
            b.fill = recolour(b.fill);
            path_stroke(&mut b.stroke);
        }
        Shape::CubicBezier(b) => {
            b.fill = recolour(b.fill);
            path_stroke(&mut b.stroke);
        }
        Shape::Mesh(m) => {
            if m.vertices.iter().any(|v| recolour(v.color) != v.color) {
                for v in &mut Arc::make_mut(m).vertices {
                    v.color = recolour(v.color);
                }
            }
        }
        Shape::Text(t) => {
            t.fallback_color = recolour(t.fallback_color);
            t.underline.color = recolour(t.underline.color);
            if let Some(c) = &mut t.override_text_color {
                *c = recolour(*c);
                return;
            }
            // One colour (most text): told by the override, which costs
            // nothing. Several: each glyph's own, on a copy.
            let sections = &t.galley.job.sections;
            let Some(first) = sections.first().map(|s| s.format.color) else { return };
            if first == Color32::PLACEHOLDER {
                return;
            }
            if sections.iter().all(|s| s.format.color == first) {
                let to = recolour(first);
                if to != first {
                    t.override_text_color = Some(to);
                }
            } else if sections.iter().any(|s| recolour(s.format.color) != s.format.color) {
                let galley = Arc::make_mut(&mut t.galley);
                for row in &mut galley.rows {
                    let row = Arc::make_mut(&mut row.row);
                    for v in &mut row.visuals.mesh.vertices {
                        v.color = recolour(v.color);
                    }
                }
            }
        }
    }
}
