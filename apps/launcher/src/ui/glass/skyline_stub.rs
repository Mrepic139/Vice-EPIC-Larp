//! MERGE (skyline-dec15): a stand-in for `ui::skyline::hero`, the living
//! skyline the welcome flies into, which another branch builds. Until it
//! lands the Play page's hero is a plain glass panel. On merge: delete this
//! file and its `mod` line in `glass/mod.rs`, and in `ui/glass/play.rs` change
//! `use super::skyline_stub as skyline;` to `use super::super::skyline;`
//! (adjusting the call if its signature differs).

use eframe::egui::{Rect, Shape, Ui};

use super::depth::{self, Tilt};
use super::tokens::*;

/// The hero's panel over `rect`: glass at level 2 with the sheet radius
/// and a night gradient (no image, no neon).
pub fn hero(ui: &Ui, rect: Rect, ready: bool) {
    let p = ui.painter();
    let mut out = Vec::with_capacity(8);
    // The one coloured ambient Glass allows: a soft Tide light under the hero.
    out.push(Shape::Rect(
        eframe::egui::epaint::RectShape::filled(rect.translate(eframe::egui::vec2(0.0, 18.0)).shrink2(eframe::egui::vec2(60.0, 20.0)), corner(R_SHEET), fade(TIDE, 0.10))
            .with_blur_width(70.0),
    ));
    depth::surface_shapes(&mut out, rect, R_SHEET, 2.0, GLASS, Tilt::NONE);
    let low = if ready { fade(TIDE, 0.10) } else { fade(SODIUM, 0.08) };
    depth::gradient(&mut out, rect.shrink(1.0), R_SHEET - 1.0, white(5), low);
    p.add(Shape::Vec(out));
}
