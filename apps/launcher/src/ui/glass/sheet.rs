//! Sheets (the mod trial's review, What's new): in Glass they rise from
//! the bottom on the spring while the page behind dims and steps back to
//! 0.98 of its size, and sink the same way when they go.

use eframe::egui::{self, Color32, LayerId, emath::TSTransform};

use super::super::anim;
use super::tokens::{self, DIM};
use crate::motion;

/// How far below its place a sheet starts.
pub const RISE: f32 = 90.0;
/// The page's scale behind a sheet that is up.
pub const BEHIND: f32 = 0.98;

/// How far a sheet keyed by `id` has come up, 0 to 1 on the spring, from
/// the first frame it is shown; `leaving` from when it started to go.
/// Asks for frames while it moves.
pub fn shown(ctx: &egui::Context, id: egui::Id, leaving: Option<f64>) -> f32 {
    let now = anim::now(ctx);
    let since = anim::shown_since(ctx, id.with("g-sheet"));
    let secs = anim::secs(ctx, tokens::SHEET);
    let come = motion::progress((now - since) as f32, secs);
    let go = leaving.map_or(0.0, |at| motion::progress((now - at) as f32, anim::secs(ctx, tokens::STATE)));
    if come < 1.0 || (leaving.is_some() && go < 1.0) {
        ctx.request_repaint();
    }
    (motion::spring(come) * (1.0 - motion::ease_in(go))).clamp(0.0, 1.0)
}

/// Where a sheet `shown` of the way up sits below its place.
pub fn offset(shown: f32) -> f32 {
    (1.0 - shown) * RISE
}

/// The page dimmed behind a sheet `shown` of the way up.
pub fn backdrop(shown: f32) -> Color32 {
    DIM.gamma_multiply(shown.clamp(0.0, 1.0))
}

/// The page's scale behind a sheet `shown` of the way up.
pub fn behind_scale(shown: f32) -> f32 {
    motion::lerp(1.0, BEHIND, shown.clamp(0.0, 1.0))
}

/// Steps the page (everything drawn so far in the background layer: the
/// sidebar, the bars and the page) back behind a sheet. Call after the
/// page is drawn.
pub fn step_back(ctx: &egui::Context, shown: f32) {
    let s = behind_scale(shown);
    if s >= 1.0 {
        return;
    }
    let c = ctx.content_rect().center().to_vec2();
    let t = TSTransform::from_translation(c) * TSTransform::from_scaling(s) * TSTransform::from_translation(-c);
    ctx.transform_layer_shapes(LayerId::background(), t);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_rises_and_the_page_steps_back_as_it_comes_up() {
        assert_eq!(offset(0.0), RISE);
        assert_eq!(offset(1.0), 0.0);
        assert_eq!(behind_scale(0.0), 1.0);
        assert!((behind_scale(1.0) - 0.98).abs() < 1e-6);
        assert!((behind_scale(0.5) - 0.99).abs() < 1e-6);
        assert_eq!(backdrop(0.0), Color32::TRANSPARENT);
        assert_eq!(backdrop(1.0), DIM);
        assert_eq!(behind_scale(7.0), behind_scale(1.0));
    }
}
