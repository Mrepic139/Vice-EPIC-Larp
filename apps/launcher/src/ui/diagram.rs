//! Small drawn examples for the options' panels (`guide::Picture`): each
//! explains its option in a few strokes, in the theme's colours and one
//! stroke weight, moving once as its panel opens (or the pointer comes
//! over it) and still at rest. No image files: all of it is painted here.

use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::theme::*;
use super::{anim, widgets};
use crate::guide::Picture;
use crate::motion;

/// A diagram's size in points.
pub const SIZE: egui::Vec2 = vec2(248.0, 104.0);
const WEIGHT: f32 = 1.2;

fn line() -> Stroke {
    Stroke::new(WEIGHT, SOFT)
}

fn faint() -> Stroke {
    Stroke::new(1.0, EDGE)
}

fn accent() -> Stroke {
    Stroke::new(WEIGHT + 0.3, ACCENT)
}

fn label(p: &Painter, at: Pos2, align: Align2, text: &str, colour: Color32) {
    widgets::paint_caps(p, at, align, text, 9.0, colour);
}

/// Part `i` of `n` of a movement `t`, each part eased.
fn step(t: f32, i: usize, n: usize) -> f32 {
    motion::ease_out((t * n as f32 - i as f32).clamp(0.0, 1.0))
}

/// The diagram for `picture`, in a well of its own; it plays once when it
/// comes on show and again when the pointer comes over it.
pub fn show(ui: &mut egui::Ui, picture: Picture, id: egui::Id) {
    let (rect, response) = ui.allocate_exact_size(SIZE, Sense::hover());
    let ctx = ui.ctx().clone();
    let now = anim::now(&ctx);
    let shown = anim::shown_since(&ctx, id.with("shown"));
    let hovered = response.hovered();
    let since = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id.with("played"), || (shown, false));
        if s.0 < shown || (hovered && !s.1) {
            s.0 = now.max(shown);
        }
        s.1 = hovered;
        s.0
    });
    let secs = anim::secs(&ctx, 1.1);
    // A beat before it moves, so the panel is open when it does.
    let raw = motion::progress((now - since) as f32 - anim::secs(&ctx, motion::QUICK), secs);
    if raw < 1.0 {
        ctx.request_repaint();
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 3.0, WELL);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, HAIRLINE), StrokeKind::Inside);
    paint(&p, rect.shrink2(vec2(14.0, 12.0)), picture, raw);
}

/// Paints `picture` in `r`, `t` of the way through its movement.
pub fn paint(p: &Painter, r: Rect, picture: Picture, t: f32) {
    match picture {
        Picture::Upscale => upscale(p, r, t),
        Picture::Generated => generated(p, r, t),
        Picture::Capped => trace(p, r, t, Trace::Capped),
        Picture::Hitches => trace(p, r, t, Trace::Hitches),
        Picture::Log => trace(p, r, t, Trace::Log),
        Picture::Paced => paced(p, r, t),
        Picture::Tear => tear(p, r, t),
        Picture::Hdr => hdr(p, r, t),
        Picture::Window => window(p, r, t),
        Picture::Sizes => sizes(p, r, t),
        Picture::Threads => bars(p, r, t, &[("One thread", &[1.0]), ("Several", &[0.34, 0.3, 0.36])]),
        Picture::Share => share(p, r, t),
        Picture::Memory => memory(p, r, t),
        Picture::Slices => slices(p, r, t),
    }
}

/// A square of `n` by `n` cells showing a slanted edge, `shown` of its
/// columns drawn.
fn cells(p: &Painter, sq: Rect, n: usize, shown: f32) {
    let cell = sq.width() / n as f32;
    for y in 0..n {
        for x in 0..n {
            if (x as f32 + 0.5) / n as f32 > shown {
                continue;
            }
            // How much of the cell lies under the edge: its shade.
            let (cx, cy) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let d = (cx * 0.9 + cy - 0.95) * n as f32 * 0.8;
            let lit = (d + 0.5).clamp(0.0, 1.0);
            let c = lerp_colour(RAISED, ACCENT, lit * 0.9);
            let at = Rect::from_min_size(sq.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
            p.rect_filled(at.shrink(if n <= 6 { 0.75 } else { 0.25 }), 0.0, c);
        }
    }
}

fn upscale(p: &Painter, r: Rect, t: f32) {
    let side = (r.height() - 14.0).min(r.width() * 0.4);
    let left = Rect::from_min_size(r.left_top(), vec2(side, side));
    let right = Rect::from_min_size(pos2(r.right() - side, r.top()), vec2(side, side));
    cells(p, left, 5, 1.0);
    cells(p, right, 15, motion::ease_in_out(t));
    p.rect_stroke(left, 0.0, faint(), StrokeKind::Outside);
    p.rect_stroke(right, 0.0, faint(), StrokeKind::Outside);
    let y = left.center().y;
    let (a, b) = (left.right() + 10.0, right.left() - 10.0);
    p.line_segment([pos2(a, y), pos2(b, y)], line());
    p.line(vec![pos2(b - 5.0, y - 4.0), pos2(b, y), pos2(b - 5.0, y + 4.0)], line());
    label(p, left.left_bottom() + vec2(0.0, 12.0), Align2::LEFT_CENTER, "Drawn small", WEAK);
    label(p, right.right_bottom() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, "Shown full size", TEXT);
}

fn generated(p: &Painter, r: Rect, t: f32) {
    // Five slots: the game's frames in 0, 2 and 4, made-up ones between.
    let gap = 8.0;
    let w = (r.width() - gap * 4.0) / 5.0;
    let h = (r.height() - 34.0).min(w * 0.7);
    let top = r.top() + 4.0;
    for i in 0..5 {
        let at = Rect::from_min_size(pos2(r.left() + i as f32 * (w + gap), top), vec2(w, h));
        if i % 2 == 0 {
            p.rect_filled(at, 1.0, RAISED);
            p.rect_stroke(at, 1.0, line(), StrokeKind::Inside);
            // A dot moving across, a step a frame.
            p.circle_filled(pos2(at.left() + 6.0 + (at.width() - 12.0) * i as f32 / 4.0, at.center().y), 2.5, TEXT);
        } else {
            let a = step(t, i / 2, 2);
            if a > 0.0 {
                let at = at.translate(vec2(0.0, (1.0 - a) * 6.0));
                p.rect_stroke(at, 1.0, Stroke::new(WEIGHT, ACCENT.gamma_multiply(a)), StrokeKind::Inside);
                p.circle_filled(pos2(at.left() + 6.0 + (at.width() - 12.0) * i as f32 / 4.0, at.center().y), 2.5, ACCENT.gamma_multiply(a));
            }
        }
    }
    // The frame held back: the game's frame waits for the one after it.
    let y = top + h + 9.0;
    let a = step(t, 1, 2);
    let (x0, x1) = (r.left() + w * 0.5, r.left() + (w + gap) * 2.0 + w * 0.5);
    let x1 = x0 + (x1 - x0) * a.max(0.02);
    p.line_segment([pos2(x0, y), pos2(x1, y)], accent());
    p.line_segment([pos2(x0, y - 3.0), pos2(x0, y + 3.0)], accent());
    p.line_segment([pos2(x1, y - 3.0), pos2(x1, y + 3.0)], accent());
    label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "Made up between; one frame held back", ACCENT);
}

enum Trace {
    Capped,
    Hitches,
    Log,
}

/// A frame-time trace across `r`: rough at `t` = 0, as the option leaves
/// it at 1.
fn trace(p: &Painter, r: Rect, t: f32, kind: Trace) {
    let plot = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 16.0));
    let settle = motion::ease_in_out(t);
    const N: usize = 48;
    let base = plot.bottom() - plot.height() * 0.28;
    let at = |settle: f32| -> Vec<Pos2> {
        (0..=N)
        .map(|i| {
            let x = i as f32 / N as f32;
            // A fixed wobble, so it is the same picture every time.
            let wobble = (x * 37.0).sin() * 0.5 + (x * 91.0 + 1.3).sin() * 0.3 + (x * 13.0 + 0.4).sin() * 0.2;
            let spike = if matches!(i, 9 | 22 | 23 | 37) { 1.0 } else { 0.0 };
            let up = match kind {
                Trace::Capped => (wobble * 0.32 + 0.1) * (1.0 - settle * 0.9),
                Trace::Hitches => wobble * 0.05 + spike * 0.7 * (1.0 - settle),
                Trace::Log => wobble * 0.22 + spike * 0.25,
            };
            pos2(plot.left() + x * plot.width(), base - up * plot.height())
        })
        .collect()
    };
    let pts = at(settle);
    // What it was before stays behind, faintly, so the still says it too.
    if !matches!(kind, Trace::Log) {
        p.line(at(0.0), Stroke::new(1.0, EDGE_HI.gamma_multiply(0.75)));
    }
    p.line_segment([plot.left_bottom(), plot.right_bottom()], faint());
    match kind {
        Trace::Capped => {
            p.line_segment([pos2(plot.left(), base), pos2(plot.right(), base)], Stroke::new(1.0, ACCENT.gamma_multiply(0.25 + 0.55 * settle)));
            p.line(pts, line());
            label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "Frame time", WEAK);
            label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "Even under the cap", lerp_colour(WEAK, ACCENT, settle));
        }
        Trace::Hitches => {
            p.line(pts, line());
            label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "Hitches while playing", lerp_colour(TEXT, WEAK, settle));
            label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "Made before", lerp_colour(WEAK, ACCENT, settle));
        }
        Trace::Log => {
            let shown = ((N as f32 * settle) as usize).max(1);
            p.line(pts[..=shown].to_vec(), line());
            for &q in pts[..=shown].iter().step_by(4) {
                p.circle_filled(q, 1.6, ACCENT);
            }
            label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "Every frame's time", WEAK);
            label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "frametimes.csv", TEXT);
        }
    }
}

fn paced(p: &Painter, r: Rect, t: f32) {
    let settle = motion::ease_in_out(t);
    let uneven = [0.0, 0.07, 0.25, 0.31, 0.52, 0.56, 0.75, 0.83, 1.0];
    for (row, name, moved) in [(0, "As they come", 0.0), (1, "Evenly spaced", settle)] {
        let y = r.top() + 16.0 + row as f32 * 38.0;
        p.line_segment([pos2(r.left(), y + 10.0), pos2(r.right(), y + 10.0)], faint());
        for (i, &u) in uneven.iter().enumerate() {
            let even = i as f32 / (uneven.len() - 1) as f32;
            let x = r.left() + (u + (even - u) * moved) * r.width();
            let stroke = if row == 1 { Stroke::new(WEIGHT + 0.3, lerp_colour(SOFT, ACCENT, moved)) } else { line() };
            p.line_segment([pos2(x, y), pos2(x, y + 10.0)], stroke);
        }
        label(p, pos2(r.left(), y - 7.0), Align2::LEFT_CENTER, name, if row == 1 { TEXT } else { WEAK });
    }
}

fn tear(p: &Painter, r: Rect, t: f32) {
    let w = (r.width() - 24.0) / 2.0;
    let h = r.height() - 16.0;
    let slip = 9.0;
    for (i, name, torn) in [(0, "Torn", true), (1, "Whole", false)] {
        let frame = Rect::from_min_size(pos2(r.left() + i as f32 * (w + 24.0), r.top()), vec2(w, h));
        let q = p.with_clip_rect(frame.intersect(p.clip_rect()));
        q.rect_filled(frame, 1.0, RAISED);
        let cut = frame.top() + h * 0.46;
        // An upright post and a horizon: the post breaks where the frame is cut.
        let x = frame.left() + w * 0.42;
        let shift = if torn { slip * step(t, 0, 1).max(0.35) } else { 0.0 };
        q.line_segment([pos2(x + shift, frame.top()), pos2(x + shift, cut)], Stroke::new(5.0, SOFT));
        q.line_segment([pos2(x, cut), pos2(x, frame.bottom())], Stroke::new(5.0, SOFT));
        if torn {
            q.line_segment([pos2(frame.left(), cut), pos2(frame.right(), cut)], accent());
        }
        p.rect_stroke(frame, 1.0, faint(), StrokeKind::Inside);
        label(p, pos2(frame.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, name, if torn { ACCENT } else { TEXT });
    }
}

fn hdr(p: &Painter, r: Rect, t: f32) {
    let plot = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 16.0));
    let white = plot.top() + plot.height() * 0.45;
    p.line_segment([plot.left_bottom(), plot.right_bottom()], faint());
    p.line_segment([pos2(plot.left(), white), pos2(plot.right(), white)], faint());
    label(p, pos2(plot.right(), white - 6.0), Align2::RIGHT_CENTER, "White", WEAK);
    let knee = plot.left() + plot.width() * 0.55;
    // Without HDR: up to white, then flat.
    p.line(vec![plot.left_bottom(), pos2(knee, white), pos2(plot.right(), white)], line());
    // With it: carried on past white.
    let reach = motion::ease_out(t);
    let end = pos2(knee + (plot.right() - knee) * reach, white - (white - plot.top() - 2.0) * reach);
    if reach > 0.0 {
        p.line_segment([pos2(knee, white), end], accent());
    }
    label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "Without: cut off", WEAK);
    label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "HDR: brighter", ACCENT);
}

fn window(p: &Painter, r: Rect, t: f32) {
    let screen = Rect::from_center_size(r.center() - vec2(0.0, 8.0), vec2((r.height() - 18.0) * 1.7, r.height() - 18.0));
    p.rect_stroke(screen, 2.0, faint(), StrokeKind::Inside);
    let grow = motion::ease_in_out(t);
    let small = Rect::from_center_size(screen.center(), screen.size() * 0.55);
    let win = Rect::from_min_max(small.min.lerp(screen.min, grow), small.max.lerp(screen.max, grow));
    p.rect_filled(win, 1.0, RAISED);
    p.rect_stroke(small, 1.0, Stroke::new(1.0, EDGE_HI), StrokeKind::Inside);
    p.rect_stroke(win, 1.0, Stroke::new(WEIGHT, lerp_colour(SOFT, ACCENT, grow)), StrokeKind::Inside);
    p.line_segment([win.left_top() + vec2(0.0, 6.0), win.right_top() + vec2(0.0, 6.0)], Stroke::new(1.0, EDGE_HI.gamma_multiply(1.0 - grow)));
    label(p, pos2(r.left(), r.bottom() - 4.0), Align2::LEFT_CENTER, "A window", WEAK);
    label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "The whole screen", lerp_colour(WEAK, TEXT, grow));
}

fn sizes(p: &Painter, r: Rect, t: f32) {
    let h = r.height() - 4.0;
    let full = Rect::from_min_size(r.left_top(), vec2(h * 16.0 / 9.0, h));
    for (i, (share, name)) in [(1.0, "2160p"), (0.667, "1440p"), (0.5, "1080p")].into_iter().enumerate() {
        let a = step(t, i, 3);
        if a <= 0.0 {
            continue;
        }
        let at = Rect::from_min_size(pos2(full.left(), full.bottom() - h * share), full.size() * share);
        let c = if i == 0 { ACCENT } else { SOFT };
        p.rect_stroke(at, 1.0, Stroke::new(WEIGHT, c.gamma_multiply(a)), StrokeKind::Inside);
        label(p, at.right_top() + vec2(-5.0, 9.0), Align2::RIGHT_CENTER, name, c.gamma_multiply(a));
    }
    label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "More to draw", WEAK);
    label(p, pos2(r.right(), r.bottom() - 18.0), Align2::RIGHT_CENTER, "Bigger:", WEAK);
}

/// Rows of work: each row's pieces run side by side, so a row of several
/// short pieces is done sooner than one long one.
fn bars(p: &Painter, r: Rect, t: f32, rows: &[(&str, &[f32])]) {
    let go = motion::ease_out(t);
    for (i, (name, pieces)) in rows.iter().enumerate() {
        let top = r.top() + i as f32 * (r.height() / rows.len() as f32);
        label(p, pos2(r.left(), top + 6.0), Align2::LEFT_CENTER, name, if i == 0 { WEAK } else { TEXT });
        let lanes = pieces.len() as f32;
        let lane_h = ((r.height() / rows.len() as f32 - 20.0) / lanes).min(10.0);
        for (k, &len) in pieces.iter().enumerate() {
            let y = top + 15.0 + k as f32 * (lane_h + 2.0);
            let w = r.width() * len * go;
            let c = if i == 0 { SOFT } else { ACCENT };
            p.rect_filled(Rect::from_min_size(pos2(r.left(), y), vec2(w, lane_h - 1.0)), 1.0, c);
        }
    }
    label(p, pos2(r.right(), r.bottom() - 4.0), Align2::RIGHT_CENTER, "Done sooner", ACCENT);
}

fn share(p: &Painter, r: Rect, t: f32) {
    let go = motion::ease_in_out(t);
    let bar = Rect::from_min_size(pos2(r.left(), r.top() + 26.0), vec2(r.width(), 16.0));
    // The game's share grows as the other job steps back.
    let split = bar.left() + bar.width() * (0.55 + 0.33 * go);
    p.rect_filled(Rect::from_min_max(bar.min, pos2(split - 1.0, bar.bottom())), 1.0, ACCENT);
    p.rect_filled(Rect::from_min_max(pos2(split + 1.0, bar.top()), bar.max), 1.0, EDGE_HI);
    label(p, pos2(r.left(), r.top() + 10.0), Align2::LEFT_CENTER, "The processor's time", WEAK);
    label(p, pos2(bar.left(), bar.bottom() + 14.0), Align2::LEFT_CENTER, "What you are doing", ACCENT);
    label(p, pos2(bar.right(), bar.bottom() + 14.0), Align2::RIGHT_CENTER, "The other job", SOFT);
}

fn memory(p: &Painter, r: Rect, t: f32) {
    let go = motion::ease_out(t);
    label(p, pos2(r.left(), r.top() + 6.0), Align2::LEFT_CENTER, "The card's own memory", WEAK);
    for (i, (name, want)) in [("Asked for more than it has", 1.18f32), ("Fits", 0.72)].into_iter().enumerate() {
        let y = r.top() + 20.0 + i as f32 * 34.0;
        let limit = r.left() + r.width() * 0.8;
        let w = r.width() * 0.8 * want * go;
        let over = want > 1.0;
        p.rect_filled(Rect::from_min_size(pos2(r.left(), y), vec2(w.min(limit - r.left()), 10.0)), 1.0, if over { SOFT } else { ACCENT });
        if over && r.left() + w > limit {
            p.rect_filled(Rect::from_min_max(pos2(limit, y), pos2(r.left() + w, y + 10.0)), 1.0, BAD);
        }
        p.line_segment([pos2(limit, y - 3.0), pos2(limit, y + 13.0)], Stroke::new(1.0, TEXT));
        label(p, pos2(r.left(), y + 20.0), Align2::LEFT_CENTER, name, if over { WEAK } else { TEXT });
    }
}

fn slices(p: &Painter, r: Rect, t: f32) {
    let bar = Rect::from_min_size(pos2(r.left(), r.top() + 26.0), vec2(r.width(), 16.0));
    label(p, pos2(r.left(), r.top() + 10.0), Align2::LEFT_CENTER, "One frame's time, by kind of work", WEAK);
    let parts = [(0.34, ACCENT), (0.22, SOFT), (0.18, EDGE_HI), (0.14, WEAK), (0.12, FAINT)];
    let mut x = bar.left();
    for (i, (share, c)) in parts.into_iter().enumerate() {
        let w = bar.width() * share;
        let a = step(t, i, parts.len());
        p.rect_filled(Rect::from_min_size(pos2(x + 1.0, bar.top()), vec2((w - 2.0) * a, bar.height())), 1.0, c);
        x += w;
    }
    label(p, pos2(bar.left(), bar.bottom() + 14.0), Align2::LEFT_CENTER, "Where the stutter is", ACCENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_a_movement_come_one_after_another() {
        assert_eq!(step(0.0, 0, 3), 0.0);
        assert_eq!(step(1.0, 2, 3), 1.0);
        assert!(step(0.4, 0, 3) > step(0.4, 1, 3));
        assert_eq!(step(0.3, 2, 3), 0.0);
    }
}
