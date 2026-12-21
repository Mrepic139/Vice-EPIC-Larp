//! The launcher's own widgets, drawn as an instrument panel: sections
//! under a hairline with their names in spaced capitals, rectangular
//! switches whose knob slides, segmented pickers with a sliding underline,
//! labels over tabular figures that count, status lamps, notices that
//! unfold, and the Play button through its states. Every one answers the
//! pointer (hover, press, keyboard focus) through `anim`, and moves only
//! while it changes.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Galley, Id, Label, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextFormat, Ui, UiBuilder, pos2, text::LayoutJob,
    vec2,
};

use super::anim;
use super::glass;
use super::theme::{self, *};
use crate::config::{self, Choice};
use crate::motion;

/// A value that glides to `target` over `secs` (eased out), kept in egui's
/// memory under `id` (the first call starts it at `target`).
pub fn glide(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    glide_with(ctx, id, target, secs, motion::ease_out)
}

/// [`glide`] along another curve (`motion::ease_in_out` for what travels,
/// `motion::overshoot` for a switch's knob).
pub fn glide_with(
    ctx: &egui::Context,
    id: Id,
    target: f32,
    secs: f32,
    ease: fn(f32) -> f32,
) -> f32 {
    let now = ctx.input(|i| i.time);
    let secs = anim::secs(ctx, secs);
    let (value, moving) = ctx.data_mut(|d| {
        let t = d.get_temp_mut_or_insert_with(id, || Tween::eased(target, secs, ease));
        t.set(target, now, secs);
        (t.value(now), t.moving(now))
    });
    if moving {
        ctx.request_repaint();
    }
    value
}

#[derive(Clone)]
struct Span {
    left: Tween,
    right: Tween,
    rightward: bool,
}

/// A span (an indicator under a tab or an option) gliding to
/// `left..right`: the edge in front leads and the one behind follows
/// (`motion::LEAD`, `motion::TRAIL`), so it stretches toward the pick and
/// settles there.
pub fn span(ctx: &egui::Context, id: Id, left: f32, right: f32) -> (f32, f32) {
    let now = ctx.input(|i| i.time);
    let secs = anim::secs(ctx, motion::MOVE);
    let (l, r, moving) = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || Span {
            left: Tween::eased(left, secs, motion::ease_in_out),
            right: Tween::eased(right, secs, motion::ease_in_out),
            rightward: true,
        });
        if (left - s.left.target()).abs() > f32::EPSILON {
            s.rightward = left > s.left.target();
        }
        let (lead, trail) = (secs * motion::LEAD, secs * motion::TRAIL);
        let (l_secs, r_secs) = if s.rightward { (trail, lead) } else { (lead, trail) };
        s.left.set(left, now, l_secs);
        s.right.set(right, now, r_secs);
        (
            s.left.value(now),
            s.right.value(now),
            s.left.moving(now) || s.right.moving(now),
        )
    });
    if moving {
        ctx.request_repaint();
    }
    (l, r)
}

/// The icons the launcher paints (no font in egui's defaults has them):
/// thin strokes in one colour. The pages use few of them now; the rest are
/// kept for code written against them.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Stop,
    Display,
    Pad,
    Keyboard,
    Tools,
    Info,
    Check,
    Cross,
    Warn,
    Folder,
    Chip,
    Bolt,
    Clock,
    Disk,
    Spark,
    Shield,
    Log,
    Gauge,
    Globe,
    /// Bars of a chart, for figures side by side.
    Bars,
    /// A puzzle piece: a mod's own file (Glass rows).
    Puzzle,
}

/// Paints `icon` centred on `c`, about `size` across, in thin strokes.
pub fn paint_icon(p: &egui::Painter, icon: Icon, c: Pos2, size: f32, colour: Color32) {
    let h = size / 2.0;
    let s = Stroke::new((size / 11.0).max(1.2), colour);
    match icon {
        Icon::Play => {
            p.add(Shape::closed_line(
                vec![
                    pos2(c.x - h * 0.6, c.y - h * 0.85),
                    pos2(c.x + h * 0.85, c.y),
                    pos2(c.x - h * 0.6, c.y + h * 0.85),
                ],
                s,
            ));
        }
        Icon::Stop => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(size * 0.72, size * 0.72)),
                1.0,
                s,
                StrokeKind::Middle,
            );
        }
        Icon::Display => {
            let screen = Rect::from_center_size(c - vec2(0.0, h * 0.2), vec2(size, size * 0.64));
            p.rect_stroke(screen, 1.5, s, StrokeKind::Middle);
            p.line_segment([pos2(c.x, screen.max.y), pos2(c.x, c.y + h)], s);
            p.line_segment(
                [pos2(c.x - h * 0.45, c.y + h), pos2(c.x + h * 0.45, c.y + h)],
                s,
            );
        }
        Icon::Pad => {
            let body = Rect::from_center_size(c, vec2(size * 1.1, size * 0.66));
            p.rect_stroke(body, size * 0.3, s, StrokeKind::Middle);
            let l = c - vec2(h * 0.5, 0.0);
            p.line_segment([l - vec2(h * 0.22, 0.0), l + vec2(h * 0.22, 0.0)], s);
            p.line_segment([l - vec2(0.0, h * 0.22), l + vec2(0.0, h * 0.22)], s);
            p.circle_stroke(c + vec2(h * 0.5, 0.0), size * 0.07, s);
        }
        Icon::Keyboard => {
            let body = Rect::from_center_size(c, vec2(size * 1.1, size * 0.66));
            p.rect_stroke(body, 1.5, s, StrokeKind::Middle);
            for row in 0..2 {
                let y = body.min.y + size * (0.2 + row as f32 * 0.16);
                p.line_segment(
                    [
                        pos2(body.min.x + size * 0.18, y),
                        pos2(body.max.x - size * 0.18, y),
                    ],
                    s,
                );
            }
            let y = body.max.y - size * 0.15;
            p.line_segment([pos2(c.x - h * 0.4, y), pos2(c.x + h * 0.4, y)], s);
        }
        Icon::Tools => {
            for (i, knob) in [0.3, -0.25, 0.1].iter().enumerate() {
                let y = c.y - h * 0.7 + i as f32 * h * 0.7;
                p.line_segment([pos2(c.x - h, y), pos2(c.x + h, y)], s);
                p.line_segment(
                    [
                        pos2(c.x + knob * size, y - h * 0.22),
                        pos2(c.x + knob * size, y + h * 0.22),
                    ],
                    s,
                );
            }
        }
        Icon::Info => {
            p.circle_stroke(c, h, s);
            p.line_segment([c - vec2(0.0, h * 0.1), c + vec2(0.0, h * 0.5)], s);
            p.line_segment([c - vec2(0.0, h * 0.5), c - vec2(0.0, h * 0.38)], s);
        }
        Icon::Check => {
            p.line(
                vec![
                    pos2(c.x - h * 0.75, c.y + h * 0.05),
                    pos2(c.x - h * 0.2, c.y + h * 0.55),
                    pos2(c.x + h * 0.8, c.y - h * 0.55),
                ],
                s,
            );
        }
        Icon::Cross => {
            p.line_segment([c - vec2(h * 0.6, h * 0.6), c + vec2(h * 0.6, h * 0.6)], s);
            p.line_segment(
                [c + vec2(-h * 0.6, h * 0.6), c + vec2(h * 0.6, -h * 0.6)],
                s,
            );
        }
        Icon::Warn => {
            p.add(Shape::closed_line(
                vec![
                    pos2(c.x, c.y - h * 0.9),
                    pos2(c.x + h, c.y + h * 0.8),
                    pos2(c.x - h, c.y + h * 0.8),
                ],
                s,
            ));
            p.line_segment([pos2(c.x, c.y - h * 0.25), pos2(c.x, c.y + h * 0.25)], s);
            p.line_segment([pos2(c.x, c.y + h * 0.45), pos2(c.x, c.y + h * 0.55)], s);
        }
        Icon::Folder => {
            let body =
                Rect::from_min_max(pos2(c.x - h, c.y - h * 0.5), pos2(c.x + h, c.y + h * 0.75));
            p.rect_stroke(body, 1.0, s, StrokeKind::Middle);
            p.line(
                vec![
                    pos2(c.x - h, c.y - h * 0.5),
                    pos2(c.x - h, c.y - h * 0.78),
                    pos2(c.x - h * 0.2, c.y - h * 0.78),
                    pos2(c.x, c.y - h * 0.5),
                ],
                s,
            );
        }
        Icon::Chip => {
            let body = Rect::from_center_size(c, vec2(size * 0.6, size * 0.6));
            p.rect_stroke(body, 1.0, s, StrokeKind::Middle);
            for i in 0..3 {
                let o = (i as f32 - 1.0) * size * 0.17;
                for (a, b) in [
                    (pos2(c.x + o, body.min.y), pos2(c.x + o, c.y - h)),
                    (pos2(c.x + o, body.max.y), pos2(c.x + o, c.y + h)),
                    (pos2(body.min.x, c.y + o), pos2(c.x - h, c.y + o)),
                    (pos2(body.max.x, c.y + o), pos2(c.x + h, c.y + o)),
                ] {
                    p.line_segment([a, b], s);
                }
            }
        }
        Icon::Bolt => {
            p.add(Shape::closed_line(
                vec![
                    pos2(c.x + h * 0.15, c.y - h),
                    pos2(c.x - h * 0.55, c.y + h * 0.12),
                    pos2(c.x - h * 0.02, c.y + h * 0.12),
                    pos2(c.x - h * 0.15, c.y + h),
                    pos2(c.x + h * 0.55, c.y - h * 0.12),
                    pos2(c.x + h * 0.02, c.y - h * 0.12),
                ],
                s,
            ));
        }
        Icon::Clock => {
            p.circle_stroke(c, h, s);
            p.line_segment([c, c - vec2(0.0, h * 0.6)], s);
            p.line_segment([c, c + vec2(h * 0.45, h * 0.2)], s);
        }
        Icon::Disk => {
            let body = Rect::from_center_size(c, vec2(size, size * 0.86));
            p.rect_stroke(body, 1.5, s, StrokeKind::Middle);
            for f in [-0.15, 0.3] {
                p.line_segment(
                    [pos2(body.min.x, c.y + h * f), pos2(body.max.x, c.y + h * f)],
                    s,
                );
            }
        }
        // Classic keeps its cross; in Glass a cross reads as "add", so the
        // spark is a sparkle there.
        Icon::Spark if glass::on() => {
            for shape in sparkles(c, h, 0.0, s) {
                p.add(shape);
            }
        }
        Icon::Spark => {
            p.line_segment([c - vec2(0.0, h), c + vec2(0.0, h)], s);
            p.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
        }
        Icon::Shield => {
            p.add(Shape::closed_line(
                vec![
                    pos2(c.x, c.y - h),
                    pos2(c.x + h * 0.85, c.y - h * 0.6),
                    pos2(c.x + h * 0.7, c.y + h * 0.3),
                    pos2(c.x, c.y + h),
                    pos2(c.x - h * 0.7, c.y + h * 0.3),
                    pos2(c.x - h * 0.85, c.y - h * 0.6),
                ],
                s,
            ));
        }
        Icon::Log => {
            let page = Rect::from_center_size(c, vec2(size * 0.78, size));
            p.rect_stroke(page, 1.0, s, StrokeKind::Middle);
            for i in 0..3 {
                let y = page.min.y + size * (0.28 + i as f32 * 0.22);
                p.line_segment(
                    [
                        pos2(page.min.x + size * 0.16, y),
                        pos2(page.max.x - size * 0.16, y),
                    ],
                    s,
                );
            }
        }
        Icon::Gauge => {
            let hub = c + vec2(0.0, h * 0.3);
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                    hub + vec2(a.cos(), a.sin()) * h
                })
                .collect();
            p.line(arc, s);
            p.line_segment([hub, hub + vec2(h * 0.5, -h * 0.55)], s);
        }
        Icon::Globe => {
            p.circle_stroke(c, h, s);
            p.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
            let meridian: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 16.0) - std::f32::consts::FRAC_PI_2;
                    c + vec2(a.cos() * h * 0.45, a.sin() * h)
                })
                .collect();
            let mirrored: Vec<_> = meridian
                .iter()
                .map(|q| pos2(2.0 * c.x - q.x, q.y))
                .collect();
            p.line(meridian, s);
            p.line(mirrored, s);
        }
        Icon::Bars => {
            for (i, long) in [1.0, 0.6, 0.8].iter().enumerate() {
                let y = c.y + (i as f32 - 1.0) * h * 0.66;
                p.line_segment([pos2(c.x - h, y), pos2(c.x - h + 2.0 * h * long, y)], s);
            }
        }
        Icon::Puzzle => {
            p.add(Shape::closed_line(puzzle(c, h), s));
        }
    }
}

/// The outline of a puzzle piece about `2h` across: a square with a knob
/// out of its top and one out of its right.
fn puzzle(c: Pos2, h: f32) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (x0, y0, x1, y1) = (c.x - h * 0.85, c.y - h * 0.45, c.x + h * 0.45, c.y + h * 0.85);
    let (xm, ym, k) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, h * 0.32);
    let arc = |centre: Pos2, from: f32, to: f32| {
        (0..=8).map(move |i| {
            let a = from + (to - from) * i as f32 / 8.0;
            centre + vec2(a.cos(), a.sin()) * k
        })
    };
    // Each knob's centre is past its edge by `OUT` of its radius, so the
    // circle meets the edge `s` (radians) below its sides.
    const OUT: f32 = 0.55;
    let s = OUT.asin();
    let mut points = vec![pos2(x0, y0)];
    // Up and over the top knob, left to right (y grows downwards).
    points.extend(arc(pos2(xm, y0 - k * OUT), PI - s, 2.0 * PI + s));
    points.push(pos2(x1, y0));
    // Out and round the right knob, top to bottom.
    points.extend(arc(pos2(x1 + k * OUT, ym), -(FRAC_PI_2 + s), FRAC_PI_2 + s));
    points.push(pos2(x1, y1));
    points.push(pos2(x0, y1));
    points
}

/// The outline of a four-point star: its tips `r` from `c`, the first at
/// `turn` (radians, 0 is to the right), its sides curving in to the middle.
pub fn star(c: Pos2, r: f32, turn: f32) -> Vec<Pos2> {
    const STEPS: usize = 6;
    let tip = |k: usize| {
        let a = turn + k as f32 * std::f32::consts::FRAC_PI_2;
        c + vec2(a.cos(), a.sin()) * r
    };
    let mut points = Vec::with_capacity(4 * STEPS);
    for k in 0..4 {
        let (a, b) = (tip(k), tip(k + 1));
        // A quadratic curve from tip to tip, pulled in towards the middle
        // (not all the way, or the star is a thin cross).
        let pull = c + ((a - c) + (b - c)).normalized() * r * 0.24;
        for i in 0..STEPS {
            let t = i as f32 / STEPS as f32;
            let u = 1.0 - t;
            points.push(pos2(
                u * u * a.x + 2.0 * u * t * pull.x + t * t * b.x,
                u * u * a.y + 2.0 * u * t * pull.y + t * t * b.y,
            ));
        }
    }
    points
}

/// Glass's sparkle, about `2h` across: a four-point star with a small one
/// at its shoulder, the two turned by `turn` about `c`.
pub fn sparkles(c: Pos2, h: f32, turn: f32, s: Stroke) -> [Shape; 2] {
    let (sin, cos) = turn.sin_cos();
    let at = |d: egui::Vec2| c + vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
    let big = at(vec2(-h * 0.16, h * 0.16));
    let small = at(vec2(h * 0.58, -h * 0.58));
    [
        Shape::closed_line(star(big, h * 0.8, turn - std::f32::consts::FRAC_PI_2), s),
        Shape::closed_line(star(small, h * 0.34, turn - std::f32::consts::FRAC_PI_2), Stroke::new(s.width * 0.85, s.color)),
    ]
}

// ----------------------------------------------------------------- type ---

/// `text` in spaced capitals: labels over figures, section names, the
/// page names, the Play button.
pub fn caps_job(text: &str, font: FontId, colour: Color32) -> LayoutJob {
    if glass::on() {
        return glass::widgets::label_job(text, font, colour);
    }
    let spacing = (font.size * 0.11).max(0.8);
    let mut job = LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        TextFormat {
            font_id: font,
            color: colour,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    job
}

/// A label in spaced capitals (Bahnschrift SemiBold), wrapping.
pub fn caps(ui: &mut Ui, text: &str, size: f32, colour: Color32) -> Response {
    ui.add(Label::new(caps_job(text, display_strong(size), colour)).wrap())
}

/// Paints `text` in spaced capitals at `pos` (by `align`); gives its rect.
pub fn paint_caps(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    colour: Color32,
) -> Rect {
    let font = display_strong(size);
    let spacing = if glass::on() { 0.0 } else { (size * 0.11).max(0.8) };
    let galley = p.layout_job(caps_job(text, font, colour));
    // The spacing after the last letter is not part of the word.
    let rect = align.anchor_size(pos, galley.size() - vec2(spacing, 0.0));
    p.galley(rect.min, galley, colour);
    rect
}

/// `text` laid out with every digit in a cell of one width (tabular
/// figures, which egui cannot ask the font for), so a figure that counts or
/// changes does not shuffle sideways: the pieces and their x, and the size.
fn tabular(
    p: &egui::Painter,
    text: &str,
    font: &FontId,
    colour: Color32,
) -> (Vec<(f32, Arc<Galley>)>, egui::Vec2) {
    // The widest digit, measured once per font and kept.
    let id = egui::Id::unique(("tabular-cell", font));
    let cell = match p.ctx().data(|d| d.get_temp::<f32>(id)) {
        Some(cell) => cell,
        None => {
            let cell = (0..10)
                .map(|d| p.layout_no_wrap(d.to_string(), font.clone(), colour).size().x)
                .fold(0.0, f32::max);
            p.ctx().data_mut(|d| d.insert_temp(id, cell));
            cell
        }
    };
    let mut pieces = Vec::new();
    let (mut x, mut height) = (0.0, 0.0f32);
    let mut run = String::new();
    let mut flush = |run: &mut String, x: &mut f32, pieces: &mut Vec<(f32, Arc<Galley>)>| {
        if !run.is_empty() {
            let g = p.layout_no_wrap(std::mem::take(run), font.clone(), colour);
            height = height.max(g.size().y);
            let w = g.size().x;
            pieces.push((*x, g));
            *x += w;
        }
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            flush(&mut run, &mut x, &mut pieces);
            let g = p.layout_no_wrap(c.to_string(), font.clone(), colour);
            pieces.push((x + (cell - g.size().x) / 2.0, g));
            x += cell;
        } else {
            run.push(c);
        }
    }
    flush(&mut run, &mut x, &mut pieces);
    let height = pieces
        .iter()
        .map(|(_, g)| g.size().y)
        .fold(height, f32::max);
    (pieces, vec2(x, height))
}

/// The distance from a galley's top to its first line's baseline.
fn ascent(g: &Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.row.glyphs.first())
        .map_or(g.size().y * 0.8, |gl| gl.font_ascent)
}

/// Paints a figure in tabular digits at `pos` (by `align`); gives its rect.
pub fn paint_figure(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    colour: Color32,
) -> Rect {
    let (pieces, size) = tabular(p, text, &font, colour);
    let rect = align.anchor_size(pos, size);
    for (x, g) in pieces {
        p.galley(pos2(rect.left() + x, rect.top()), g, colour);
    }
    rect
}

/// A figure and its unit on one baseline, the figure large and tabular,
/// the unit small: `104.2 fps`, `16 GB`. Gives the rect painted.
pub fn paint_reading(
    p: &egui::Painter,
    top_left: Pos2,
    value: &str,
    unit: &str,
    size: f32,
    colour: Color32,
) -> Rect {
    let font = display_light(size);
    let rect = paint_figure(p, top_left, Align2::LEFT_TOP, value, font.clone(), colour);
    if unit.is_empty() {
        return rect;
    }
    let big = p.layout_no_wrap("0".into(), font, colour);
    let small = p.layout_no_wrap(unit.to_owned(), regular((size * 0.42).max(11.0)), WEAK);
    let y = rect.top() + ascent(&big) - ascent(&small);
    let at = pos2(rect.right() + (size * 0.14).max(4.0), y);
    let unit_rect = Rect::from_min_size(at, small.size());
    p.galley(at, small, WEAK);
    rect.union(unit_rect)
}

/// A figure with its label over it, as the instruments show them: the
/// label in spaced capitals, the figure large in tabular digits with its
/// unit small beside it. It counts up as its page opens and tweens to a
/// new value. `size` is the figure's height in points.
pub fn readout(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &str,
    unit: &str,
    size: f32,
) -> Response {
    let h = 18.0 + size * 1.2;
    let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let shown = anim::figure(ui.ctx(), response.id.with("figure"), value);
    if ui.is_rect_visible(rect) {
        let p = ui
            .painter()
            .with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
        paint_caps(&p, rect.left_top(), Align2::LEFT_TOP, label, 10.5, WEAK);
        paint_reading(
            &p,
            rect.left_top() + vec2(-1.0, 16.0),
            &shown,
            unit,
            size,
            TEXT,
        );
    }
    response
}

// ------------------------------------------------------------- feedback ---

/// The accent ring around a control with the keyboard's focus, drawn in as
/// it gains it.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if glass::on() {
        return glass::widgets::focus_ring(ui, response, rect, radius.max(glass::tokens::R_CONTROL));
    }
    let t = anim::toward(
        ui.ctx(),
        response.id.with("focus-ring"),
        response.has_focus(),
        motion::QUICK,
    );
    if t > 0.0 {
        ui.painter().rect_stroke(
            rect.expand(1.0 + 2.0 * t),
            radius + 2.0,
            Stroke::new(1.5, ACCENT.gamma_multiply(t)),
            StrokeKind::Outside,
        );
    }
}

/// How hovered and how pressed `response` is, 0 to 1 each, eased.
fn touch(ui: &Ui, response: &Response, live: bool) -> (f32, f32) {
    let ctx = ui.ctx();
    (
        anim::toward(
            ctx,
            response.id.with("hover"),
            live && response.hovered(),
            motion::FAST,
        ),
        anim::toward(
            ctx,
            response.id.with("press"),
            live && response.is_pointer_button_down_on(),
            motion::FAST,
        ),
    )
}

// ------------------------------------------------------------- controls ---

/// An on/off switch: a square knob that slides (with a little overshoot)
/// along a track that takes the accent when on.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    if glass::on() {
        return glass::widgets::toggle(ui, on);
    }
    let (rect, mut response) = ui.allocate_exact_size(vec2(44.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let ctx = ui.ctx().clone();
    let knob_t = glide_with(
        &ctx,
        response.id.with("knob"),
        if *on { 1.0 } else { 0.0 },
        motion::MOVE,
        motion::overshoot,
    );
    let lit = anim::toward(&ctx, response.id.with("lit"), *on, motion::QUICK);
    let (hover, press) = touch(ui, &response, true);
    if ui.is_rect_visible(rect) {
        let r = theme::scaled(rect, 1.0 - 0.02 * press);
        let p = ui.painter();
        let track = lerp_colour(RAISED, lerp_colour(BG, ACCENT, 0.22), lit);
        p.rect_filled(r, 3.0, track);
        let edge = lerp_colour(
            lerp_colour(EDGE, EDGE_HI, hover),
            lerp_colour(ACCENT, ACCENT_HI, hover),
            lit,
        );
        p.rect_stroke(r, 3.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        let inset = 4.0;
        let k = r.height() - inset * 2.0;
        let x = egui::lerp((r.left() + inset)..=(r.right() - inset - k), knob_t);
        let knob = Rect::from_min_size(pos2(x, r.top() + inset), vec2(k, k));
        let knob_colour = lerp_colour(lerp_colour(WEAK, TEXT, hover), ACCENT, lit);
        p.rect_filled(knob, 2.0, knob_colour);
    }
    focus_ring(ui, &response, rect, 3.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row of options: the one picked raised, with an accent underline that
/// slides to the next pick. The icons are no longer drawn.
pub fn segmented(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    options: &[(&str, &str, Option<Icon>)],
) -> Response {
    if glass::on() {
        return glass::widgets::segmented(ui, id, value, options);
    }
    let font = semibold(13.0);
    let pad = 16.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, words, _)| {
            ui.painter()
                .layout_no_wrap((*words).to_owned(), font.clone(), TEXT)
                .size()
                .x
                + pad * 2.0
        })
        .collect();
    let total = widths.iter().sum::<f32>() + 2.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(total, 32.0), Sense::hover());
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);

    let mut x = rect.left() + 1.0;
    let mut slots = Vec::with_capacity(options.len());
    for w in &widths {
        slots.push(Rect::from_min_size(
            pos2(x, rect.top() + 1.0),
            vec2(*w, rect.height() - 2.0),
        ));
        x += w;
    }
    for s in slots.iter().skip(1) {
        p.rect_filled(
            Rect::from_min_size(pos2(s.left(), s.top() + 8.0), vec2(1.0, s.height() - 16.0)),
            0.0,
            HAIRLINE,
        );
    }
    let picked = options.iter().position(|o| o.0 == value.as_str());
    let base = Id::unique(("segmented", id));
    if let Some(i) = picked {
        let (left, right) = span(&ctx, base.with("span"), slots[i].left(), slots[i].right());
        let sel = Rect::from_x_y_ranges(left..=right, slots[i].y_range());
        p.rect_filled(sel, 2.0, RAISED);
        p.rect_filled(
            Rect::from_min_max(
                pos2(sel.left() + 8.0, sel.bottom() - 2.0),
                pos2(sel.right() - 8.0, sel.bottom()),
            ),
            0.0,
            ACCENT,
        );
    }
    for (i, ((v, words, _), slot)) in options.iter().zip(&slots).enumerate() {
        let r = ui
            .interact(*slot, base.with(i), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = picked == Some(i);
        if r.clicked() && !on {
            *value = (*v).to_owned();
            response.mark_changed();
        }
        let (hover, press) = touch(ui, &r, !on);
        let colour = if on {
            TEXT
        } else {
            lerp_colour(WEAK, TEXT, hover)
        };
        p.text(
            slot.center() + vec2(0.0, press * 0.5 - 0.5),
            Align2::CENTER_CENTER,
            *words,
            font.clone(),
            colour,
        );
        focus_ring(ui, &r, slot.shrink(1.0), 2.0);
    }
    response
}

/// A thin chevron for drop-downs, turning over as the list opens.
pub fn chevron_icon(id: Id) -> impl FnOnce(&Ui, Rect, &egui::style::WidgetVisuals, bool) + 'static {
    move |ui, rect, visuals, open| {
        if glass::on() {
            return glass::widgets::chevron_icon(id)(ui, rect, visuals, open);
        }
        let t = anim::toward(ui.ctx(), id.with("chevron"), open, motion::QUICK);
        let c = rect.center();
        let w = rect.width().min(9.0);
        let h = w * 0.3 * (1.0 - 2.0 * t);
        ui.painter().line(
            vec![
                c + vec2(-w / 2.0, -h),
                c + vec2(0.0, h),
                c + vec2(w / 2.0, -h),
            ],
            Stroke::new(1.3, visuals.fg_stroke.color.gamma_multiply(0.8)),
        );
    }
}

/// Glass's light over a drop-down drawn with egui's own field (none in
/// Classic).
pub fn field_light(ui: &Ui, response: &Response) {
    if glass::on() {
        glass::widgets::field_light(ui, response);
    }
}

/// How far the `index`th row of an open drop-down has unfolded (0 to 1):
/// rows cascade in from the top as the list opens. `open` keys when it
/// opened; [`folded`] forgets it once the list closes.
pub fn unfold(ui: &Ui, open: Id, index: usize) -> f32 {
    let ctx = ui.ctx();
    let now = anim::now(ctx);
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(open, || now));
    let t = motion::progress(
        (now - since) as f32 - index.min(12) as f32 * 0.016,
        anim::secs(ctx, motion::QUICK),
    );
    if t < 1.0 {
        ctx.request_repaint();
    }
    motion::ease_out(t)
}

/// A line of words with a chevron that opens and closes what is under it:
/// closed until clicked, and kept open or closed for this session only
/// (egui's memory, not launcher.ini). Whether it is open.
pub fn disclosure(ui: &mut Ui, id: Id, text: &str) -> bool {
    if glass::on() {
        return glass::widgets::disclosure(ui, id, text);
    }
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(13.0), SOFT);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    if response.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    let turn = anim::toward(ui.ctx(), id.with("turn"), open, motion::QUICK);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let ink = if response.hovered() { TEXT } else { SOFT };
        // Pointing right when closed, down when open.
        let a = turn * std::f32::consts::FRAC_PI_2;
        let (sin, cos) = a.sin_cos();
        let c = pos2(rect.left() + 5.0, rect.center().y);
        let points = [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)]
            .map(|v| c + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos));
        p.line(points.to_vec(), Stroke::new(1.4, ink));
        p.galley_with_override_text_color(
            pos2(rect.left() + 18.0, rect.center().y - galley.size().y / 2.0),
            galley,
            ink,
        );
    }
    focus_ring(ui, &response, rect, 2.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    open
}

/// The drop-down `open` closed: the next opening unfolds again.
pub fn folded(ui: &Ui, open: Id) {
    ui.ctx().data_mut(|d| d.remove::<f64>(open));
}

/// A drop-down of `choices`.
pub fn combo(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    choices: &[Choice],
    width: f32,
) -> Response {
    if glass::on() {
        return glass::widgets::combo(ui, id, value, choices, width);
    }
    let before = value.clone();
    let open = Id::unique(("combo-open", id));
    let inner = egui::ComboBox::from_id_salt(id)
        .width(width)
        .height(360.0)
        .selected_text(RichText::new(config::label(choices, value)).color(TEXT))
        .icon(chevron_icon(open))
        .show_ui(ui, |ui| {
            for (i, (v, words)) in choices.iter().enumerate() {
                let t = unfold(ui, open, i);
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    ui.selectable_value(value, (*v).to_owned(), *words);
                });
            }
        });
    if inner.inner.is_none() {
        folded(ui, open);
    }
    let mut r = inner.response;
    if *value != before {
        r.mark_changed();
    }
    focus_ring(ui, &r, r.rect, 3.0);
    r
}

/// How far a row's hover wash reaches past what it holds.
const WASH_PAD: egui::Vec2 = vec2(12.0, 6.0);

/// A row of a page (`add`) that answers the pointer: a faint wash comes up
/// behind it while the pointer is on it, quickly, and goes as quickly. One
/// look for every row that uses it; nothing moves, so what is in the row
/// stays where the eye left it.
pub fn hover_row<R>(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    if glass::on() {
        return glass::widgets::hover_row(ui, salt, add);
    }
    let wash = ui.painter().add(Shape::Noop);
    let inner = ui.scope(add);
    let rect = inner.response.rect.expand2(WASH_PAD);
    let over = ui.rect_contains_pointer(rect) && ui.is_enabled();
    let t = anim::toward(ui.ctx(), ui.make_persistent_id(("row-hover", salt)), over, motion::FAST);
    if t > 0.0 {
        ui.painter().set(wash, Shape::rect_filled(rect, 3.0, ROW_WASH.gamma_multiply(t)));
    }
    inner.inner
}

/// The wash behind a row under the pointer: a step up from the page.
const ROW_WASH: Color32 = Color32::from_rgba_premultiplied(0x17, 0x16, 0x15, 0xB0);

/// A setting: its name and what it does on the left, its control on the
/// right, centred on the text. Comes in with its page, and lifts out of it
/// under the pointer (`hover_row`).
pub fn setting(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    // Left out by Glass's search on the Graphics page (`cmdpal`).
    if super::cmdpal::filter_out(ui.ctx(), title, about) {
        return;
    }
    let top = ui.cursor().min.y;
    setting_row(ui, title, about, control);
    // The row the command palette asked for (`cmdpal`).
    super::cmdpal::found_row(ui, title, top);
    // The row acted on, for Glass's Undo note (`undo`).
    super::undo::touched_row(ui, title, top);
}

fn setting_row(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    if glass::on() {
        return glass::widgets::setting(ui, title, about, control);
    }
    // Its sign for this PC, if it is an option with guidance (`guideui`),
    // shows while the pointer rests on its name.
    let guidance = super::guideui::find(ui.ctx(), title);
    hover_row(ui, title, |ui| anim::entering(ui, |ui, _| {
        let width = ui.available_width();
        let control_w = (width * 0.36).clamp(150.0, 300.0);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width - control_w - 24.0, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let name = ui.add(
                        Label::new(RichText::new(title).font(semibold(14.0)).color(TEXT)).wrap(),
                    );
                    if let Some(g) = &guidance {
                        name.on_hover_ui(|ui| super::guideui::hover(ui, g));
                    }
                    if !about.is_empty() {
                        ui.add(Label::new(RichText::new(about).size(12.5).color(WEAK)).wrap());
                    }
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    }));
}

/// Buttons that act on the setting above them, in a line that wraps,
/// starting where the setting's words start.
pub fn under_setting<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !glass::on() {
        return ui.horizontal_wrapped(add).inner;
    }
    ui.horizontal_top(|ui| {
        ui.add_space(glass::rows::SETTING_LEAD);
        ui.vertical(|ui| ui.horizontal_wrapped(add).inner).inner
    })
    .inner
}

/// A hairline between settings, drawn in from the left with its page.
pub fn divider(ui: &mut Ui) {
    if super::cmdpal::filtering(ui.ctx()) {
        return;
    }
    if glass::on() {
        return glass::widgets::divider(ui);
    }
    ui.add_space(9.0);
    let t = anim::enter(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    theme::rule(
        ui.painter(),
        rect.left(),
        rect.right(),
        rect.top(),
        t,
        HAIRLINE,
    );
    ui.add_space(9.0);
}

// ------------------------------------------------------------- sections ---

/// The narrowest a page can be and still give a section's name a column of
/// its own beside what is in it.
const TWO_COLUMNS_FROM: f32 = 700.0;

/// A section of a page: a hairline across, its number and name in spaced
/// capitals, and what `add` puts in. On a wide page the name has a column
/// of its own at the left; on a narrow one it sits above. (The icon is no
/// longer drawn.)
pub fn card(ui: &mut Ui, icon: Icon, title: &str, add: impl FnOnce(&mut Ui)) {
    card_with(ui, icon, title, |_| {}, add);
}

/// A section with something (`trailing`) by its name: a status, a button.
pub fn card_with(
    ui: &mut Ui,
    _icon: Icon,
    title: &str,
    trailing: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui),
) {
    if super::cmdpal::section_hidden(ui.ctx(), title) {
        return;
    }
    if glass::on() {
        // Graphics: "Reset" by a section's name (`undo`).
        let trailing = |ui: &mut Ui| {
            trailing(ui);
            super::undo::reset_button(ui, title);
        };
        return glass::widgets::card_with(ui, title, trailing, add);
    }
    anim::entering(ui, |ui, t| {
        let full = ui.available_width();
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        theme::rule(ui.painter(), left, left + full, top, t, HAIRLINE);
        ui.add_space(18.0);
        let head = |ui: &mut Ui| {
            ui.add(Label::new(caps_job(title, display_strong(13.0), TEXT)).wrap());
        };
        if full >= TWO_COLUMNS_FROM {
            let col = (full * 0.22).clamp(160.0, 230.0);
            let gap = 32.0;
            let body = full - col - gap;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(vec2(col, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(col);
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    head(ui);
                    ui.add_space(8.0);
                    ui.with_layout(
                        Layout::left_to_right(Align::Center).with_main_wrap(true),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            trailing(ui);
                        },
                    );
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(vec2(body, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(body);
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    add(ui);
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                head(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), trailing);
            });
            ui.add_space(12.0);
            add(ui);
        }
    });
    ui.add_space(40.0);
}

/// A status lamp: a small square in `colour`.
pub fn lamp(p: &egui::Painter, c: Pos2, colour: Color32) {
    if glass::on() {
        p.circle_filled(c, 3.5, colour);
        return;
    }
    p.rect_filled(Rect::from_center_size(c, vec2(6.0, 6.0)), 1.0, colour);
}

fn is_status(colour: Color32) -> bool {
    [GOOD, BAD, WARN].contains(&colour)
}

/// A small tag in spaced capitals inside a hairline: with a lamp in
/// `colour` when it is a status (green, red, the accent), plain otherwise.
pub fn chip(ui: &mut Ui, text: &str, colour: Color32) -> Response {
    let status = is_status(colour);
    if glass::on() {
        return glass::widgets::chip(ui, text, colour, status);
    }
    let ink = if status { TEXT } else { WEAK };
    let galley = ui
        .painter()
        .layout_job(caps_job(text, display_strong(10.5), ink));
    let lamp_w = if status { 12.0 } else { 0.0 };
    let size = vec2(galley.size().x + 14.0 + lamp_w, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_stroke(rect, 2.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
        if status {
            lamp(p, pos2(rect.left() + 10.0, rect.center().y), colour);
        }
        p.galley(
            pos2(
                rect.left() + 7.0 + lamp_w,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            ink,
        );
    }
    response
}

/// A plain tag (it was a chip on a picture; the icon is no longer drawn).
/// Kept for code written against it; the pages use [`chip`].
#[allow(dead_code)]
pub fn glass_chip(ui: &mut Ui, icon: Option<Icon>, text: &str) {
    let _ = icon;
    chip(ui, text, WEAK);
}

/// A key on a keyboard, for shortcuts.
pub fn keycap(ui: &mut Ui, key: &str) {
    if glass::on() {
        return glass::widgets::keycap(ui, key);
    }
    let galley = ui
        .painter()
        .layout_job(caps_job(key, display_strong(11.0), TEXT));
    let w = (galley.size().x + 14.0).max(26.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, RAISED);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    // The key's lower lip.
    p.rect_filled(
        Rect::from_min_max(
            pos2(rect.left() + 3.0, rect.bottom() - 2.0),
            pos2(rect.right() - 3.0, rect.bottom() - 1.0),
        ),
        0.0,
        EDGE,
    );
    p.galley(
        rect.center() - galley.size() / 2.0 - vec2(0.0, 1.0),
        galley,
        TEXT,
    );
}

/// A figure with a caption, for stats: the caption in spaced capitals over
/// the figure in tabular digits, after a hairline. Counts up with its page.
/// (The icon and colour are no longer drawn.)
pub fn stat(ui: &mut Ui, width: f32, icon: Icon, colour: Color32, value: &str, caption: &str) {
    let _ = (icon, colour);
    if glass::on() {
        return glass::widgets::stat(ui, width, icon, colour, value, caption);
    }
    let (rect, response) = ui.allocate_exact_size(vec2(width, 60.0), Sense::hover());
    let shown = anim::figure(ui.ctx(), response.id.with("figure"), value);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(1.0, rect.height())),
        0.0,
        HAIRLINE,
    );
    let mut job = caps_job(caption, display_strong(10.5), WEAK);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 16.0);
    let caption = p.layout_job(job);
    p.galley(rect.min + vec2(14.0, 2.0), caption, WEAK);
    let (number, unit) = split_unit(&shown);
    paint_reading(&p, rect.min + vec2(13.0, 20.0), number, unit, 24.0, TEXT);
}

/// `104.2 fps` as `104.2` and `fps`; a figure with words between its
/// numbers (`24 h 00 min`, `3 h ago`) stays whole.
pub fn split_unit(text: &str) -> (&str, &str) {
    let last_digit = text.rfind(|c: char| c.is_ascii_digit());
    match last_digit {
        Some(i) => {
            let (number, rest) = text.split_at(i + 1);
            let unit = rest.trim();
            let letters_inside = number.chars().any(|c| c.is_alphabetic());
            if letters_inside || unit.is_empty() {
                (text, "")
            } else {
                (number, unit)
            }
        }
        None => (text, ""),
    }
}

// ---------------------------------------------------------------- lines ---

/// The glyph a line of text starts with: a check, a cross or a warning
/// sign for status, a short dash for anything else.
pub fn line_glyph(p: &egui::Painter, icon: Icon, c: Pos2, colour: Color32) {
    if glass::on() {
        // Glass: the line's own icon, small, never a bare dash.
        return paint_icon(p, icon, c, 12.0, colour);
    }
    match icon {
        Icon::Check | Icon::Cross | Icon::Warn => paint_icon(p, icon, c, 11.0, colour),
        _ => {
            p.rect_filled(Rect::from_center_size(c, vec2(6.0, 1.5)), 0.0, colour);
        }
    }
}

/// A line of `text` after a glyph in `colour`, wrapping under itself. The
/// text keeps a text tone; a status colour goes to the glyph alone.
pub fn icon_line(ui: &mut Ui, icon: Icon, text: &str, colour: Color32) {
    let ink = if [TEXT, SOFT, WEAK, FAINT].contains(&colour) {
        colour
    } else {
        SOFT
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 19.0), Sense::hover());
        line_glyph(ui.painter(), icon, rect.center(), colour);
        ui.add(Label::new(RichText::new(text).color(ink)).wrap());
    });
}

pub fn ok_line(ui: &mut Ui, text: &str) {
    icon_line(ui, Icon::Check, text, GOOD);
}

pub fn bad_line(ui: &mut Ui, text: &str) {
    status_line(ui, Icon::Cross, BAD, text);
}

pub fn warn_line(ui: &mut Ui, text: &str) {
    status_line(ui, Icon::Warn, WARN, text);
}

/// A line that needs reading: its glyph in the status colour, its text in
/// the brightest tone.
fn status_line(ui: &mut Ui, icon: Icon, colour: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 19.0), Sense::hover());
        line_glyph(ui.painter(), icon, rect.center(), colour);
        ui.add(Label::new(RichText::new(text).color(TEXT)).wrap());
    });
}

/// A note set apart: a bar in `colour` down its left and the text beside
/// it, fading and rising in when it first shows. (The icon is no longer
/// drawn.)
pub fn callout(ui: &mut Ui, icon: Icon, colour: Color32, text: &str) {
    let _ = icon;
    if glass::on() {
        return glass::widgets::callout(ui, colour, text);
    }
    let id = ui.scope_id().with(("callout", text));
    let t = anim::reveal(ui.ctx(), id, motion::MOVE);
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        let frame = egui::Frame::new()
            .fill(PANEL)
            .corner_radius(2)
            .inner_margin(Margin {
                left: 14,
                right: 12,
                top: 9,
                bottom: 9,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(text).size(13.0).color(SOFT)).wrap());
            });
        let r = frame.response.rect;
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(2.0, r.height() * t)),
            0.0,
            colour,
        );
    });
    ui.add_space(4.0);
}

// -------------------------------------------------------------- buttons ---

/// A button. Plain ones are a hairline that lifts and underlines in the
/// accent under the pointer; `primary` ones are drawn in the accent. Only
/// Folder and Log icons are drawn, as a small arrow: it opens something
/// outside the launcher.
pub fn button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    primary: bool,
    enabled: bool,
) -> Response {
    button_with(ui, icon, text, primary, enabled, false, 0.0)
}

/// A [`button`] at least `width` wide, for a column of them that lines up.
pub fn button_wide(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    primary: bool,
    enabled: bool,
    width: f32,
) -> Response {
    button_with(ui, icon, text, primary, enabled, false, width)
}

/// A button that copies: once clicked its words turn over to a tick and
/// "Copied" for a moment, in place, then back. The caller copies.
pub fn copy_button(ui: &mut Ui, text: &str, primary: bool, enabled: bool) -> Response {
    button_with(ui, None, text, primary, enabled, true, 0.0)
}

/// How long "Copied" stays on a copy button.
const COPIED_SECS: f64 = 1.4;

/// How far a copy button has turned to "Copied", 0 to 1: in quickly after
/// the click, held, then back.
pub(super) fn copied(ui: &Ui, response: &Response) -> f32 {
    let ctx = ui.ctx();
    let id = response.id.with("copied");
    let now = anim::now(ctx);
    if response.clicked() {
        ctx.data_mut(|d| d.insert_temp(id, now));
    }
    let Some(at) = ctx.data(|d| d.get_temp::<f64>(id)) else {
        return 0.0;
    };
    let age = (now - at) as f32;
    let turn = anim::secs(ctx, motion::QUICK);
    let hold = COPIED_SECS as f32;
    if age >= hold + turn {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return 0.0;
    }
    // Drawn each frame only while it turns; held, the next frame is the
    // one where it starts back.
    if age < turn || age >= hold {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(hold - age));
    }
    let t = if age < hold {
        motion::progress(age, turn)
    } else {
        1.0 - motion::progress(age - hold, turn)
    };
    motion::ease_out(t)
}

fn button_with(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    primary: bool,
    enabled: bool,
    copies: bool,
    min_w: f32,
) -> Response {
    if glass::on() {
        return glass::widgets::button(ui, icon, text, primary, enabled, copies, min_w);
    }
    let font = semibold(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT);
    let done = copies.then(|| ui.painter().layout_no_wrap("Copied".to_owned(), font.clone(), TEXT));
    let opens = matches!(icon, Some(Icon::Folder | Icon::Log));
    // Wide enough for either label, so the row beside it never jumps.
    let words = done.as_ref().map_or(galley.size().x, |d| galley.size().x.max(d.size().x + 16.0));
    let w = (words + 28.0 + if opens { 14.0 } else { 0.0 }).max(min_w);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(w, 30.0), sense);
    let (hover, press) = touch(ui, &response, enabled);
    let turned = if copies { copied(ui, &response) } else { 0.0 };
    if ui.is_rect_visible(rect) {
        let r = theme::scaled(rect.translate(vec2(0.0, -hover)), 1.0 - 0.02 * press);
        let p = ui.painter();
        let fg = match (enabled, primary) {
            (false, _) => FAINT,
            (true, true) => lerp_colour(ACCENT, ACCENT_HI, hover),
            (true, false) => lerp_colour(SOFT, TEXT, hover),
        };
        let edge = match (enabled, primary) {
            (false, _) => HAIRLINE,
            (true, true) => lerp_colour(ACCENT.gamma_multiply(0.75), ACCENT_HI, hover),
            (true, false) => lerp_colour(EDGE, EDGE_HI, hover),
        };
        if enabled && hover > 0.0 {
            let fill = if primary {
                ACCENT.gamma_multiply(0.12)
            } else {
                RAISED
            };
            p.rect_filled(r, 3.0, fill.gamma_multiply(hover));
        }
        p.rect_stroke(r, 3.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        if enabled && !primary && hover > 0.0 {
            // The underline, wiping out from the middle.
            let half = (r.width() - 16.0) / 2.0 * hover;
            p.rect_filled(
                Rect::from_min_max(
                    pos2(r.center().x - half, r.bottom() - 1.0),
                    pos2(r.center().x + half, r.bottom()),
                ),
                0.0,
                ACCENT,
            );
        }
        let text_pos = pos2(
            r.center().x - galley.size().x / 2.0 - if opens { 7.0 } else { 0.0 },
            r.center().y - galley.size().y / 2.0,
        );
        if turned < 1.0 {
            // The words leave upward as "Copied" comes up from below.
            p.galley_with_override_text_color(
                text_pos - vec2(0.0, 7.0 * turned),
                galley.clone(),
                fg.gamma_multiply(1.0 - turned),
            );
        }
        if let (Some(done), true) = (&done, turned > 0.0) {
            let lift = 7.0 * (1.0 - turned);
            let width = done.size().x + 16.0;
            let left = r.center().x - width / 2.0;
            let c = pos2(left + 5.0, r.center().y + lift);
            let tick = Stroke::new(1.6, GOOD.gamma_multiply(turned));
            p.line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.2, 3.0), c + vec2(4.5, -3.5)], tick);
            p.galley_with_override_text_color(
                pos2(left + 16.0, r.center().y - done.size().y / 2.0 + lift),
                done.clone(),
                GOOD.gamma_multiply(turned),
            );
        }
        if opens {
            let c = pos2(r.right() - 15.0, r.center().y);
            let s = Stroke::new(1.2, fg.gamma_multiply(0.75));
            p.line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], s);
            p.line(
                vec![
                    c + vec2(-1.0, -3.0),
                    c + vec2(3.0, -3.0),
                    c + vec2(3.0, 1.0),
                ],
                s,
            );
        }
    }
    focus_ring(ui, &response, rect, 3.0);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A link to a web page (egui's, in Classic; Glass draws its underline
/// in under the pointer).
pub fn link(ui: &mut Ui, text: RichText, url: &str) -> Response {
    if glass::on() {
        return glass::widgets::link(ui, text, url);
    }
    ui.hyperlink_to(text, url)
}

// --------------------------------------------------------- busy and scan ---

/// A ring of ticks with one lit, stepping round, for work under way (still,
/// all half lit, when motion may not run).
pub fn spinner(p: &egui::Painter, c: Pos2, r: f32, time: f64, colour: Color32) {
    const TICKS: usize = 12;
    // It steps 12 times a second: the window draws again at the next step,
    // not every frame.
    let lit = anim::ambient(p.ctx()).then(|| {
        let step = time * TICKS as f64;
        let next = (step.floor() + 1.0 - step) / TICKS as f64;
        p.ctx().request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.004)));
        (step as usize) % TICKS
    });
    for i in 0..TICKS {
        let a = i as f32 / TICKS as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let dir = vec2(a.cos(), a.sin());
        let alpha = match lit {
            Some(l) => {
                let behind = (l + TICKS - i) % TICKS;
                if behind < 4 {
                    1.0 - behind as f32 * 0.22
                } else {
                    0.18
                }
            }
            None => 0.5,
        };
        p.line_segment(
            [c + dir * r * 0.55, c + dir * r],
            Stroke::new((r * 0.18).max(1.2), colour.gamma_multiply(alpha)),
        );
    }
}

/// A scanning head sweeping to and fro along a hairline, for a search of
/// the drives; a still line in the accent when motion may not run.
pub fn scan_line(ui: &mut Ui, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + 1.0));
    p.rect_filled(track, 0.0, HAIRLINE);
    match anim::ambient_phase(ui.ctx(), 1.8) {
        Some(phase) => {
            // To and fro, slowing at the ends.
            let tri = 1.0 - (2.0 * phase - 1.0).abs();
            let x = rect.left() + motion::ease_in_out(tri) * rect.width();
            let head = 56.0f32.min(rect.width() / 3.0);
            let going_right = phase < 0.5;
            let (tail_l, tail_r) = if going_right {
                (x - head, x)
            } else {
                (x, x + head)
            };
            let glow =
                Rect::from_min_max(pos2(tail_l, y - 1.0), pos2(tail_r, y + 2.0)).intersect(rect);
            let (a, b) = if going_right {
                (Color32::TRANSPARENT, ACCENT)
            } else {
                (ACCENT, Color32::TRANSPARENT)
            };
            if glow.width() > 0.0 {
                theme::ramp(p, glow, a, b);
            }
            p.rect_filled(
                Rect::from_center_size(pos2(x, y + 0.5), vec2(2.0, 8.0)),
                0.0,
                ACCENT,
            );
        }
        None => {
            p.rect_filled(track, 0.0, ACCENT.gamma_multiply(0.55));
        }
    }
    response
}

/// A run's frame rate on a scale up to its cap: the 1% low and the average
/// as marks on one line with the stretch between them lit, the cap a tick,
/// and the scale's steps under it. Sweeps to its values as the page opens.
pub fn range_meter(ui: &mut Ui, low: f32, average: f32, cap: Option<f32>) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    // Grows in from the left the first time it shows, not on every visit.
    let t = anim::sweep_once(ui.ctx(), response.id, 0.12, motion::SLOW);
    let p = ui.painter();
    let top = rect.top() + 12.0;
    // A little past the cap (or the average, uncapped), so neither sits on
    // the edge.
    let scale = (cap.unwrap_or(0.0).max(average) * 1.06).max(1.0);
    let x = |v: f32| rect.left() + rect.width() * (v / scale).clamp(0.0, 1.0);
    theme::rule(p, rect.left(), rect.right(), top, t.max(0.0), HAIRLINE);
    // Steps of 30 fps (60 on a long scale), labelled.
    let step = if scale > 200.0 { 60.0 } else { 30.0 };
    let mut v = 0.0;
    while v <= scale + 0.5 {
        let sx = x(v);
        p.rect_filled(
            Rect::from_min_size(pos2(sx, top + 3.0), vec2(1.0, 4.0)),
            0.0,
            FAINT,
        );
        let align = if v == 0.0 {
            Align2::LEFT_TOP
        } else {
            Align2::CENTER_TOP
        };
        if rect.right() - sx > 10.0 || v == 0.0 {
            paint_figure(
                p,
                pos2(sx, top + 9.0),
                align,
                &format!("{v:.0}"),
                display(10.5),
                WEAK,
            );
        }
        v += step;
    }
    let (lx, ax) = (x(low * t), x(average * t));
    p.rect_filled(
        Rect::from_min_max(pos2(lx, top - 1.0), pos2(ax, top + 2.0)),
        0.0,
        ACCENT.gamma_multiply(0.55),
    );
    p.rect_filled(
        Rect::from_center_size(pos2(lx, top), vec2(1.5, 12.0)),
        0.0,
        SOFT,
    );
    p.rect_filled(
        Rect::from_center_size(pos2(ax, top), vec2(2.0, 16.0)),
        0.0,
        ACCENT,
    );
    if let Some(c) = cap.filter(|c| *c > 0.0 && *c <= scale) {
        let cx = x(c);
        for i in 0..4 {
            let y0 = top - 10.0 + i as f32 * 5.0;
            p.rect_filled(
                Rect::from_min_size(pos2(cx - 0.5, y0), vec2(1.0, 3.0)),
                0.0,
                TEXT,
            );
        }
        // Glass: right of the tick when the run's own bar sits under the
        // label's place at the left (a run that ended at its cap).
        let label_w = p.layout_job(caps_job("cap", display_strong(9.5), WEAK)).size().x;
        let right = glass::on() && cap_label_right(cx, x(low), x(average), rect.right(), label_w);
        let (at, align) = if right {
            (pos2(cx + 5.0, top - 12.0), Align2::LEFT_TOP)
        } else {
            (pos2(cx - 5.0, top - 12.0), Align2::RIGHT_TOP)
        };
        paint_caps(p, at, align, "cap", 9.5, WEAK);
    }
    response
}

/// Whether the cap's label goes right of its tick: where its place at the
/// left (`label_w` wide, 5 from the tick) would sit over the run's bar
/// from `low_x` to `average_x`, and the right has the room. The finished
/// bar decides, so the label does not hop sides as the bar grows in.
fn cap_label_right(cap_x: f32, low_x: f32, average_x: f32, right_edge: f32, label_w: f32) -> bool {
    let (from, to) = (cap_x - 5.0 - label_w, cap_x - 5.0);
    let over_bar = from <= average_x + 2.0 && low_x - 2.0 <= to;
    over_bar && right_edge - cap_x - 5.0 >= label_w
}

// --------------------------------------------------------------- notice ---

/// What a notice is about, by the colour of its bar and lamp.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoticeTone {
    /// Good news: found, done.
    Ok,
    /// Needs the player: not found, a problem.
    Warn,
    /// For information, or work under way.
    Neutral,
}

impl NoticeTone {
    pub fn colour(self) -> Color32 {
        match self {
            Self::Ok => GOOD,
            Self::Warn => WARN,
            Self::Neutral => WEAK,
        }
    }
}

/// A notice across the page: a bar in its tone down the left, a title,
/// what it means and the buttons that act on it (the first in the accent).
/// It unfolds to its height the first time it shows and follows its
/// height after. Gives the index of the button clicked.
pub fn notice(
    ui: &mut Ui,
    id: &str,
    tone: NoticeTone,
    title: &str,
    body: &str,
    buttons: &[&str],
) -> Option<usize> {
    let mut clicked = None;
    notice_with(ui, id, tone, "", title, |ui| {
        if !body.is_empty() {
            ui.add(Label::new(RichText::new(body).size(13.0).color(SOFT)).wrap());
        }
        if !buttons.is_empty() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (i, words) in buttons.iter().enumerate() {
                    if button(ui, None, words, i == 0, true).clicked() {
                        clicked = Some(i);
                    }
                }
            });
        }
    });
    clicked
}

/// [`notice`] with a body of its own (lines, buttons, a list), and `tag`,
/// a word in capitals with a lamp in the tone beside the title (none when
/// empty).
pub fn notice_with(
    ui: &mut Ui,
    id: &str,
    tone: NoticeTone,
    tag: &str,
    title: &str,
    add: impl FnOnce(&mut Ui),
) {
    if glass::on() {
        return glass::widgets::notice_with(ui, id, tone, tag, title, add);
    }
    let ctx = ui.ctx().clone();
    let id = Id::unique(("notice", id));
    let now = anim::now(&ctx);
    let fresh = anim::shown_since(&ctx, id) >= now;
    let (height_id, grow_id) = (id.with("height"), id.with("grow"));
    if fresh {
        ctx.data_mut(|d| {
            d.remove::<f32>(height_id);
            d.remove::<Tween>(grow_id);
        });
    }
    let measured: f32 = ctx.data(|d| d.get_temp(height_id)).unwrap_or(0.0);
    let shown_h = glide(&ctx, grow_id, measured, motion::MOVE);
    let fade = if measured > 0.0 {
        (shown_h / measured).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let width = ui.available_width();
    let (outer, _) = ui.allocate_exact_size(vec2(width, shown_h.max(0.0)), Sense::hover());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(outer.min, vec2(width, 4000.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(outer.intersect(ui.clip_rect()));
    child.multiply_opacity(fade);
    let colour = tone.colour();
    let frame = egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(3)
        .inner_margin(Margin {
            left: 22,
            right: 18,
            top: 14,
            bottom: 16,
        })
        .show(&mut child, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if !tag.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                    lamp(ui.painter(), r.center(), colour);
                    ui.label(caps_job(tag, display_strong(10.5), colour_text(tone)));
                    ui.add_space(4.0);
                }
                ui.add(Label::new(RichText::new(title).font(semibold(15.5)).color(TEXT)).wrap());
            });
            ui.add_space(2.0);
            add(ui);
        });
    let rect = frame.response.rect;
    let height = rect.height();
    if (height - measured).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(height_id, height));
        ctx.request_repaint();
    }
    // The bar down the left, drawn down as the notice unfolds.
    child.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(2.0, height * fade)),
        egui::CornerRadius {
            nw: 3,
            sw: 3,
            ne: 0,
            se: 0,
        },
        colour,
    );
    if shown_h > 0.5 {
        ui.add_space(20.0);
    }
}

/// A notice's tag in the tone, or in the text's own when the tone is plain.
fn colour_text(tone: NoticeTone) -> Color32 {
    match tone {
        NoticeTone::Neutral => SOFT,
        _ => tone.colour(),
    }
}

// ---------------------------------------------------------- Play button ---

/// What the Play button shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Ready,
    NotReady,
    Starting,
}

/// The Play button's states, from ready to the game stopped again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// No game folder (or no larp.exe): nothing to start.
    NotReady,
    Ready,
    /// Started, not yet running: a light sweeping across it.
    Launching,
    /// The game is running: it says so with the time played and a quiet
    /// beat, and under the pointer turns to Stop, which stops it.
    Running,
    /// The game closed: ready to play again.
    Stopped,
}

impl Launch {
    fn words(self) -> &'static str {
        match self {
            Self::NotReady | Self::Ready => "Play",
            Self::Launching => "Starting",
            Self::Running => "Running",
            Self::Stopped => "Play again",
        }
    }

    fn live(self) -> bool {
        matches!(self, Self::Ready | Self::Running | Self::Stopped)
    }

    fn lit(self) -> bool {
        matches!(self, Self::Ready | Self::Stopped)
    }
}

#[derive(Clone, Copy)]
struct Morph {
    now: Launch,
    was: Launch,
    since: f64,
}

/// The Play button through its states: the accent when there is a game to
/// start, a light sweeping across it while it starts, Running (with the
/// time and a lamp beating once a second, Stop under the pointer) while it
/// runs, Play again once it stopped. A new state's word slides up into
/// place as the old one leaves.
pub fn launch_button(ui: &mut Ui, state: Launch) -> Response {
    launch_button_timed(ui, state, None)
}

/// The Play button while the game runs, with how long it has run.
pub fn running_button(ui: &mut Ui, secs: u64) -> Response {
    launch_button_timed(ui, Launch::Running, Some(secs))
}

/// A run's time as the Running button shows it: `4:07`, `1:02:03`.
pub fn run_clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn launch_button_timed(ui: &mut Ui, state: Launch, elapsed: Option<u64>) -> Response {
    if glass::on() {
        return glass::widgets::launch_button(ui, state, elapsed);
    }
    let sense = if state.live() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(208.0, 48.0), sense);
    let ctx = ui.ctx().clone();
    let id = Id::unique("launch-button");
    let now = anim::now(&ctx);
    let m = ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_insert_with(id, || Morph {
            now: state,
            was: state,
            since: f64::NEG_INFINITY,
        });
        if m.now != state {
            m.was = m.now;
            m.now = state;
            m.since = now;
        }
        *m
    });
    let raw = motion::progress((now - m.since) as f32, anim::secs(&ctx, motion::MOVE));
    if raw < 1.0 {
        ctx.request_repaint();
    }
    let swap = motion::ease_out(raw);
    let lit = anim::toward(&ctx, id.with("lit"), state.lit(), motion::QUICK);
    let (hover, press) = touch(ui, &response, state.live());
    let r = theme::scaled(rect.translate(vec2(0.0, -hover)), 1.0 - 0.02 * press);
    let p = ui.painter();
    p.rect_filled(
        r,
        3.0,
        lerp_colour(RAISED, lerp_colour(ACCENT, ACCENT_HI, hover), lit),
    );
    if lit < 1.0 {
        let edge = match state {
            Launch::Launching => ACCENT.gamma_multiply(0.7),
            Launch::Running => lerp_colour(EDGE, BAD.gamma_multiply(0.8), hover),
            Launch::NotReady => HAIRLINE,
            _ => EDGE,
        };
        p.rect_stroke(
            r,
            3.0,
            Stroke::new(1.0, edge.gamma_multiply(1.0 - lit)),
            StrokeKind::Inside,
        );
    }
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let ink = |s: Launch| match s {
        Launch::NotReady => FAINT,
        Launch::Ready | Launch::Stopped => lerp_colour(TEXT, INK, lit),
        _ => TEXT,
    };
    // Running: the word turns to Stop under the pointer, and the lamp
    // beats with the once-a-second redraw of the time (no frames of its own).
    let stop = if state == Launch::Running { hover } else { 0.0 };
    let beat = motion::beat(elapsed.unwrap_or(0), anim::reduced(&ctx) || elapsed.is_none());
    let label = |s: Launch, dy: f32, alpha: f32| {
        if alpha <= 0.0 {
            return;
        }
        let c = r.center() + vec2(0.0, dy);
        let colour = ink(s).gamma_multiply(alpha);
        if s == Launch::Running {
            let run = alpha * (1.0 - stop);
            let words = paint_caps(&clip, c - vec2(0.0, 8.0 * stop), Align2::CENTER_CENTER, s.words(), 16.0, TEXT.gamma_multiply(run));
            let quit = paint_caps(&clip, c + vec2(0.0, 8.0 * (1.0 - stop)), Align2::CENTER_CENTER, "Stop", 16.0, TEXT.gamma_multiply(alpha * stop));
            let lamp_x = motion::lerp(words.left(), quit.left(), stop) - 12.0;
            let lit = lerp_colour(GOOD.gamma_multiply(beat), BAD, stop);
            lamp(&clip, pos2(lamp_x, c.y), lit.gamma_multiply(alpha));
            if let Some(secs) = elapsed {
                paint_figure(
                    &clip,
                    pos2(r.right() - 12.0, c.y),
                    Align2::RIGHT_CENTER,
                    &run_clock(secs),
                    display(11.0),
                    WEAK.gamma_multiply(alpha),
                );
            }
            return;
        }
        paint_caps(&clip, c, Align2::CENTER_CENTER, s.words(), 16.0, colour);
        if s.lit() {
            paint_caps(
                &clip,
                pos2(r.right() - 12.0, c.y),
                Align2::RIGHT_CENTER,
                "F5",
                10.0,
                colour.gamma_multiply(0.55),
            );
        }
    };
    if swap < 1.0 && m.was != m.now {
        label(m.was, -12.0 * swap, 1.0 - swap);
    }
    label(
        m.now,
        12.0 * (1.0 - swap),
        if m.was == m.now { 1.0 } else { swap },
    );
    if state == Launch::Launching {
        let foot = Rect::from_min_max(
            pos2(r.left() + 1.0, r.bottom() - 3.0),
            pos2(r.right() - 1.0, r.bottom() - 1.0),
        );
        match anim::ambient_phase(&ctx, 1.2) {
            Some(phase) => {
                // A soft light crossing the face, and its edge along the foot.
                let sheen = r.width() * 0.45;
                let sx = r.left() - sheen + phase * (r.width() + sheen);
                let half = sheen / 2.0;
                let glow = ACCENT.gamma_multiply(0.10);
                theme::ramp(&clip, Rect::from_min_max(pos2(sx, r.top()), pos2(sx + half, r.bottom())), Color32::TRANSPARENT, glow);
                theme::ramp(&clip, Rect::from_min_max(pos2(sx + half, r.top()), pos2(sx + sheen, r.bottom())), glow, Color32::TRANSPARENT);
                let w = foot.width() * 0.35;
                let x = foot.left() - w + phase * (foot.width() + w);
                let head = Rect::from_min_max(pos2(x, foot.top()), pos2(x + w, foot.bottom()))
                    .intersect(foot);
                if head.width() > 0.0 {
                    theme::ramp(&clip, head, Color32::TRANSPARENT, ACCENT);
                }
            }
            None => {
                clip.rect_filled(foot, 0.0, ACCENT.gamma_multiply(0.6));
            }
        }
    }
    focus_ring(ui, &response, rect, 3.0);
    match state {
        Launch::NotReady => response.on_hover_text("Pick the game folder first"),
        Launch::Ready | Launch::Stopped => response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Start the game  (F5 or Ctrl+Enter)"),
        Launch::Running => response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Stop the game (it closes without saving)"),
        Launch::Launching => response,
    }
}

/// The Play button for Ready, Not ready and Starting (`launch_button`).
/// `grads` and `animate` are kept for the signature: the button no longer
/// breathes while it waits.
pub fn play_button(ui: &mut Ui, grads: &Gradients, state: PlayState, animate: bool) -> Response {
    let _ = (grads, animate);
    launch_button(
        ui,
        match state {
            PlayState::Ready => Launch::Ready,
            PlayState::NotReady => Launch::NotReady,
            PlayState::Starting => Launch::Launching,
        },
    )
}


#[cfg(test)]
mod tests {
    use super::{cap_label_right, run_clock, split_unit};

    #[test]
    fn the_cap_label_moves_right_only_off_a_run_that_ends_at_its_cap() {
        // A 900 px meter, cap 80 on a scale of 84.8: the cap at x 849.
        let (cap, right, w) = (849.0, 900.0, 22.0);
        // 72 to 79.6 fps: the bar ends under the label's left place.
        assert!(cap_label_right(cap, 764.0, 845.0, right, w));
        // 30 to 45 fps: the bar is far left of the label; it stays left.
        assert!(!cap_label_right(cap, 318.0, 477.0, right, w));
        // No room at the right edge: it stays left even over the bar.
        assert!(!cap_label_right(cap, 764.0, 845.0, cap + 20.0, w));
    }

    #[test]
    fn the_running_button_shows_the_time_short() {
        assert_eq!(run_clock(0), "0:00");
        assert_eq!(run_clock(247), "4:07");
        assert_eq!(run_clock(3723), "1:02:03");
        assert_eq!(run_clock(36_000), "10:00:00");
    }

    #[test]
    fn a_unit_is_split_off_only_from_the_end() {
        assert_eq!(split_unit("104.2 fps"), ("104.2", "fps"));
        assert_eq!(split_unit("16 GB"), ("16", "GB"));
        assert_eq!(split_unit("12"), ("12", ""));
        assert_eq!(split_unit("24 h 00 min"), ("24 h 00 min", ""));
        assert_eq!(split_unit("Empty"), ("Empty", ""));
    }

    #[test]
    fn a_pages_line_under_its_title_is_one_line_whole_on_hover() {
        use crate::ui::guideui::testing;
        let ctx = eframe::egui::Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        let sub = "What this page is for, said at such length that it would run on to a second line and a third in a narrow window.";
        let painted = testing::frames(&ctx, 3, None, |ui| {
            ui.set_width(420.0);
            crate::ui::pages::header(ui, "Graphics", sub);
        });
        let line = painted.places.iter().find(|(w, _)| w.starts_with("What this page")).expect("the line").1;
        assert!(line.height() < 26.0, "one line: {line:?}");
    }

    #[test]
    fn a_classic_row_shows_its_sign_only_on_its_names_hover() {
        use crate::ui::guideui::testing;
        let ctx = eframe::egui::Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        testing::install(&ctx);
        let row = |ui: &mut eframe::egui::Ui| {
            ui.set_width(640.0);
            super::setting_row(ui, "Window", "Short.", |ui| {
                ui.label("Borderless");
            });
        };
        let away = testing::frames(&ctx, 3, None, row);
        assert!(away.says("Window"));
        assert!(!away.says("Recommended"), "{:?}", away.words);
        let ctx = eframe::egui::Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        testing::install(&ctx);
        let rested = testing::frames(&ctx, 5, Some(eframe::egui::pos2(24.0, 16.0)), row);
        assert!(rested.says("For this PC: Recommended"), "{:?}", rested.words);
    }
}
