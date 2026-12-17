//! The Play page's hero in Glass as the player's own dashboard: the living
//! skyline (`ui::skyline`) behind, and over it, on frosted glass panels
//! that float in front of the city, how long he has played (hours and
//! minutes, large, counting up as the page appears), his last seven days as
//! bars that grow in, the real facts of his game (`crate::playstats`) and
//! the buttons that start it.
//!
//! Every figure is the launcher's own; a fact whose data is missing is left
//! out, and an empty panel says what to do. The panels move with the
//! pointer in front of the city's layers and catch a glint as it passes;
//! at rest nothing moves and no frame is asked for. The words over the
//! scene and on the panels keep 4.5:1 against the brightest the scene can
//! be under them (the tests below).

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, Galley, Id, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::super::skyline::{self, SunLight};
use super::super::widgets::{self as classic, Icon, Launch};
use super::super::{App, Page, anim};
use super::tokens::*;
use super::{depth, fx, touch};
use crate::motion;
use crate::playstats::{self, Fact, Kind, ShaderState};
use crate::run::Phase;

/// The hero's height on the Play page, its panels side by side; and
/// stacked, where the page is narrow (a small window, or large text).
pub const HEIGHT: f32 = 500.0;
pub const STACKED_HEIGHT: f32 = 790.0;
/// Under this width (the hero's, in points) the panels stack.
pub const STACK_UNDER: f32 = 640.0;
const PANEL_H: f32 = HEIGHT - PANEL_TOP - PAD - ACTIONS_H - 18.0;

/// The hero's height at `width`.
pub fn height(width: f32) -> f32 {
    if width < STACK_UNDER { STACKED_HEIGHT } else { HEIGHT }
}

/// Its margin, and where the panels start under its top.
const PAD: f32 = 24.0;
pub const PANEL_TOP: f32 = 132.0;
/// The buttons' row at its foot.
const ACTIONS_H: f32 = 40.0;
const PANEL_R: f32 = 16.0;

/// The panels' glass: Bay Night this opaque over the scene, so that what
/// is on them reads over the brightest light behind.
pub const PANEL_ALPHA: f32 = 0.84;
/// Secondary words on the panels and over the scene: lighter than the
/// page's secondary text, for the scene's light behind.
pub const SOFT: Color32 = Color32::from_rgb(0xCB, 0xC6, 0xDD);
/// The shade under the words at the hero's top: its darkest.
pub const TOP_SHADE: f32 = 0.6;
/// The buttons' glass under their words (as opaque as the panels).
pub const BUTTON_ALPHA: f32 = 0.72;
/// How far the panels float with the pointer (points), in front of the
/// city's nearest layer, and how far their shadows go the other way.
pub const PANEL_SHIFT: [f32; 2] = [8.0, 3.0];
pub const SHADOW_SHIFT: f32 = 6.0;

/// Where each part goes in a hero at `rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slots {
    pub time: Rect,
    pub facts: Rect,
    pub actions: Rect,
}

/// The hero's parts: the time panel at the left, the facts at the right
/// (one over the other where the hero is narrow), the buttons along the
/// foot.
pub fn slots(rect: Rect) -> Slots {
    let inner = rect.shrink(PAD);
    let w = inner.width();
    let gap = 16.0;
    let top = rect.top() + PANEL_TOP;
    let actions = Rect::from_min_max(pos2(inner.left(), rect.bottom() - PAD - ACTIONS_H), pos2(inner.right(), rect.bottom() - PAD));
    if rect.width() < STACK_UNDER {
        let time = Rect::from_min_size(pos2(inner.left(), top), vec2(w, PANEL_H));
        let facts = Rect::from_min_max(pos2(inner.left(), time.bottom() + gap), pos2(inner.right(), actions.top() - 18.0));
        return Slots { time, facts, actions };
    }
    let (tw, fw) = if w >= 880.0 {
        ((w * 0.42).min(480.0), (w * 0.37).min(420.0))
    } else {
        ((w - gap) * 0.53, (w - gap) * 0.47)
    };
    let bottom = top + PANEL_H;
    Slots {
        time: Rect::from_min_max(pos2(inner.left(), top), pos2(inner.left() + tw, bottom)),
        facts: Rect::from_min_max(pos2(inner.right() - fw, top), pos2(inner.right(), bottom)),
        actions,
    }
}

/// How far the panels float for a pull (-1 to 1 each way, the pointer's):
/// away from it, as the city's layers do, but more (they are nearer).
pub fn float(pull: [f32; 2]) -> egui::Vec2 {
    let c = |v: f32| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
    vec2(-c(pull[0]) * PANEL_SHIFT[0], -c(pull[1]) * PANEL_SHIFT[1])
}

/// The count-up and the bars' growth `age` seconds after the page
/// appeared: the figure first, then each bar a little after the last.
pub fn count(age: f32) -> f32 {
    motion::ease_out_expo(motion::progress(age - 0.12, 1.25))
}

pub fn grow(age: f32, bar: usize) -> f32 {
    motion::spring(motion::progress(age - 0.4 - bar as f32 * 0.06, 0.55))
}

/// How long after the big figure the highlights' times count up.
pub const TILE_DELAY: f32 = 0.15;

/// How long the page's arrival moves: after it nothing is asked for. Every
/// count, bar and rise has landed by then (the tests).
pub const INTRO_SECS: f32 = 1.7;

/// How deep the big figure stands out of the glass at rest, and how far
/// the pointer turns it (points).
pub const FIGURE_DEPTH: Vec2 = vec2(2.0, 3.0);
pub const FIGURE_TURN: Vec2 = vec2(3.5, 2.0);

/// The big figure's depth for a pull: its sides seen from the pointer's
/// side, as the scene behind turns toward it.
pub fn figure_depth(pull: [f32; 2]) -> Vec2 {
    let c = |v: f32| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
    FIGURE_DEPTH + vec2(c(pull[0]) * FIGURE_TURN.x, c(pull[1]) * FIGURE_TURN.y)
}

/// A week bar's depth for a pull: its top always seen, its side on the
/// pointer's side (none straight ahead of it).
pub fn bar_depth(pull: [f32; 2]) -> Vec2 {
    let c = |v: f32| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
    vec2(1.5 + 4.0 * c(pull[0]), -(3.5 - 1.5 * c(pull[1])))
}

/// How far a panel's shadow falls away from the sun (points, at full
/// light), and how bright the sun catches its edge.
pub const SUN_SHADOW: f32 = 7.0;
pub const SUN_RIM: f32 = 0.55;

// --------------------------------------------------------------- glass ---

fn panel_fill(a: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        (f32::from(BAY_NIGHT.r()) * a).round() as u8,
        (f32::from(BAY_NIGHT.g()) * a).round() as u8,
        (f32::from(BAY_NIGHT.b()) * a).round() as u8,
        (255.0 * a).round() as u8,
    )
}

/// Light added (premultiplied, no alpha).
fn add(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let ch = |v: u8| (f32::from(v) * k).round() as u8;
    Color32::from_rgba_premultiplied(ch(c.r()), ch(c.g()), ch(c.b()), 0)
}

/// A rounded rect as rows of `cols` cells, each vertex coloured by
/// `colour`: a fill that keeps to the corners and can change across it.
fn rounded_grid(rect: Rect, radius: f32, cols: usize, colour: &dyn Fn(Pos2) -> Color32) -> Mesh {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let mut ys: Vec<f32> = Vec::with_capacity(24);
    const ARC: usize = 5;
    for i in 0..=ARC {
        let a = i as f32 / ARC as f32 * std::f32::consts::FRAC_PI_2;
        ys.push(rect.top() + r * (1.0 - a.sin()));
        ys.push(rect.bottom() - r * (1.0 - a.sin()));
    }
    for i in 1..6 {
        ys.push(rect.top() + r + (rect.height() - 2.0 * r) * i as f32 / 6.0);
    }
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let inset = |y: f32| {
        let into = if y < rect.top() + r {
            rect.top() + r - y
        } else if y > rect.bottom() - r {
            y - (rect.bottom() - r)
        } else {
            0.0
        };
        r - (r * r - into * into).max(0.0).sqrt()
    };
    let mut m = Mesh::default();
    let cols = cols.max(1);
    for (row, &y) in ys.iter().enumerate() {
        let x0 = rect.left() + inset(y);
        let x1 = rect.right() - inset(y);
        for c in 0..=cols {
            let p = pos2(x0 + (x1 - x0) * c as f32 / cols as f32, y);
            m.colored_vertex(p, colour(p));
        }
        if row > 0 {
            let (a, b) = (((row - 1) * (cols + 1)) as u32, (row * (cols + 1)) as u32);
            for c in 0..cols as u32 {
                m.add_triangle(a + c, a + c + 1, b + c + 1);
                m.add_triangle(a + c, b + c + 1, b + c);
            }
        }
    }
    m
}

/// The holographic glint across a panel: a slanted band of Tide, Neon and
/// Sodium light at `at` (x where it crosses the panel's top), `k` strong.
pub fn glint_colour(p: Pos2, rect: Rect, at: f32, k: f32) -> Color32 {
    let d = p.x - (at - (p.y - rect.top()) * 0.55);
    let width = 46.0;
    let fall = (-(d / width).powi(2)).exp();
    let hue = if d < 0.0 {
        mix(TIDE, NEON, (1.0 + d / width).clamp(0.0, 1.0))
    } else {
        mix(NEON, SODIUM, (d / width).clamp(0.0, 1.0))
    };
    add(hue, 0.15 * k * fall)
}

/// Away from the sun, from `at` (none at the sun itself).
fn away_from(at: Pos2, sun: &SunLight) -> Vec2 {
    let d = at - sun.at;
    if d.length() > 0.5 { d.normalized() } else { Vec2::ZERO }
}

/// Points round a rounded rect, clockwise from its top, each with its
/// outward normal: the corners' arcs and the straight edges between them
/// split, so a light can change along them.
pub fn outline(rect: Rect, radius: f32) -> Vec<(Pos2, Vec2)> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -FRAC_PI_2),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
        (pos2(rect.left() + r, rect.top() + r), PI),
    ];
    const ARC: usize = 6;
    const EDGE: usize = 10;
    let mut out = Vec::with_capacity(4 * (ARC + 1 + EDGE));
    for (i, &(c, start)) in corners.iter().enumerate() {
        for k in 0..=ARC {
            let a = start + FRAC_PI_2 * k as f32 / ARC as f32;
            let n = vec2(a.cos(), a.sin());
            out.push((c + n * r, n));
        }
        // The straight edge to the next corner.
        let (next, next_start) = corners[(i + 1) % 4];
        let n = vec2((start + FRAC_PI_2).cos(), (start + FRAC_PI_2).sin());
        let (a, b) = (c + n * r, next + vec2(next_start.cos(), next_start.sin()) * r);
        for k in 1..EDGE {
            out.push((a.lerp(b, k as f32 / EDGE as f32), n));
        }
    }
    out
}

/// The sun's light caught along a rounded rect's edge: bright where the
/// edge faces the sun, gone on the side away from it, a thin line and a
/// soft band in from it, `k` strong. Light added (no alpha).
pub fn sun_rim(rect: Rect, radius: f32, sun: &SunLight, k: f32) -> Mesh {
    let mut m = Mesh::default();
    let pts = outline(rect, radius);
    if pts.len() < 3 || k <= 0.0 {
        return m;
    }
    for &(p, n) in &pts {
        let to = sun.at - p;
        let facing = if to.length() > 0.5 { n.dot(to.normalized()).max(0.0) } else { 1.0 };
        let a = (k * sun.strength * facing.powf(1.5)).clamp(0.0, 1.0);
        m.colored_vertex(p, add(sun.tint, a));
        m.colored_vertex(p - n * 1.5, add(sun.tint, a * 0.7));
        m.colored_vertex(p - n * 10.0, Color32::TRANSPARENT);
    }
    let len = pts.len() as u32;
    for i in 0..len {
        let (a, b) = (3 * i, 3 * ((i + 1) % len));
        m.add_triangle(a, a + 1, b + 1);
        m.add_triangle(a, b + 1, b);
        m.add_triangle(a + 1, a + 2, b + 2);
        m.add_triangle(a + 1, b + 2, b + 1);
    }
    m
}

/// A frosted panel floating in front of the scene: its tinted shadows
/// (shifted away from the pointer and from the sun), the glass (a little
/// lighter at its top), a sheen along its top in the sun's colour, its
/// light rim, the sun caught on the edge toward it, and the glint while
/// the pointer is on it.
fn panel(p: &egui::Painter, rect: Rect, shadow: egui::Vec2, glint: Option<(f32, f32)>, sun: &SunLight) {
    let mut out = Vec::with_capacity(8);
    let cast = away_from(rect.center(), sun) * SUN_SHADOW * sun.strength;
    depth::shadow(&mut out, rect, PANEL_R, &elevation(2.6), shadow + cast);
    let top = panel_fill(PANEL_ALPHA - 0.04);
    let foot = panel_fill(PANEL_ALPHA + 0.04);
    let h = rect.height().max(1.0);
    let fill = rounded_grid(rect, PANEL_R, 1, &|q| mix(top, foot, (q.y - rect.top()) / h));
    out.push(Shape::mesh(fill));
    // A sheen along the top: the sun's light caught by the glass's upper
    // edge.
    let tone = mix(Color32::WHITE, sun.tint, 0.4);
    let sheen = rounded_grid(rect, PANEL_R, 1, &|q| add(tone, 0.07 * (1.0 - ((q.y - rect.top()) / 42.0).clamp(0.0, 1.0))));
    out.push(Shape::mesh(sheen));
    if let Some((at, k)) = glint.filter(|g| g.1 > 0.002) {
        out.push(Shape::mesh(rounded_grid(rect, PANEL_R, 28, &|q| glint_colour(q, rect, at, k))));
    }
    depth::rim(&mut out, rect, PANEL_R, 0.2, 0.06, 0.18);
    out.push(Shape::mesh(sun_rim(rect, PANEL_R, sun, SUN_RIM)));
    p.add(Shape::Vec(out));
}

/// The shade under the words at the hero's top left: dark under them,
/// clear by the panels and to the right.
fn top_shade(p: &egui::Painter, rect: Rect, warp: super::super::skyline::tilt::Warp, words_right: f32) {
    let area = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + PANEL_TOP + 24.0));
    let mut mesh = rounded_grid(area, super::super::skyline::RADIUS, 16, &|q| {
        let down = shade_at(q.y - rect.top());
        // Whole under the words (and a margin), then gone over 160 points:
        // the sky past them (the sun by day) keeps its light.
        let across = 1.0 - ((q.x - words_right - SHADE_MARGIN) / 160.0).clamp(0.0, 1.0);
        Color32::from_rgba_premultiplied(0, 0, 0, (255.0 * TOP_SHADE * down * across) as u8)
    });
    // Tilted with the scene under it, so its corner stays the hero's.
    warp.mesh(&mut mesh);
    p.add(Shape::mesh(mesh));
}

/// How far past the words at the top the shade stays whole.
pub const SHADE_MARGIN: f32 = 32.0;

/// Where the words at the hero's top end: the wider of the title and the
/// line under it, or a progress bar's width while one shows (as
/// `play::glass_hero` lays them out, 28 points in).
fn words_right(ui: &Ui, rect: Rect, title: &str, detail: &str, bar: bool) -> f32 {
    let p = ui.painter();
    let t = p.layout_no_wrap(title.to_owned(), strong(TITLE), TEXT).size().x;
    let d = p.layout_no_wrap(detail.to_owned(), body(FOOTNOTE), TEXT).size().x;
    let wide = t.max(d).max(if bar { 420.0 } else { 0.0 }).max(160.0);
    (rect.left() + 28.0 + wide).min(rect.right() - 28.0)
}

/// The top shade's strength `y` points under the hero's top: whole under
/// the words, gone by the panels' middle.
pub fn shade_at(y: f32) -> f32 {
    if y <= PANEL_TOP - 16.0 {
        1.0
    } else {
        (1.0 - (y - (PANEL_TOP - 16.0)) / 40.0).clamp(0.0, 1.0)
    }
}

// -------------------------------------------------------------- figures ---

/// The extruded sides' colour `t` of the way back (0 at the face, 1 at
/// the back): the nearest lit by the sun, darkening to the night.
pub fn side_colour(sun: &SunLight, t: f32) -> Color32 {
    let near = mix(BAY_NIGHT, sun.tint, 0.18 + 0.2 * sun.strength);
    mix(near, Color32::from_rgb(0x08, 0x06, 0x12), t.clamp(0.0, 1.0))
}

/// The lower half of the big figure's face: warmed by the sun, as chrome
/// catches a sunset.
pub fn face_low(sun: &SunLight) -> Color32 {
    mix(TEXT, sun.tint, 0.3)
}

/// The hours and minutes, large and standing out of the glass in depth,
/// the left of their baseline at `at`: a soft glow of the sun's colour
/// behind, the sides going back along `depth` (seen from the pointer's
/// side), the face over them in two tones, the units smaller beside.
/// Gives the figure's rect.
fn big_time(p: &egui::Painter, at: Pos2, secs: u64, depth: Vec2, sun: &SunLight) -> Rect {
    let (h, m) = playstats::hours_minutes(secs);
    let mut parts: Vec<(Pos2, Arc<Galley>, bool)> = Vec::with_capacity(4);
    let mut x = at.x;
    let mut part = |text: String, size: f32, unit: bool, gap: f32| {
        let g = p.layout_no_wrap(text, display(size), TEXT);
        // Baselines together: a galley's baseline is about 0.8 of its row.
        let pos = pos2(x, at.y - g.size().y * 0.8);
        x += g.size().x + gap;
        parts.push((pos, g, unit));
    };
    if h > 0 {
        part(h.to_string(), 58.0, false, 4.0);
        part("h".into(), 24.0, true, 14.0);
    }
    part(m.to_string(), 58.0, false, 4.0);
    part("m".into(), 24.0, true, 0.0);
    let bounds = parts.iter().fold(Rect::NOTHING, |r, (pos, g, _)| r.union(Rect::from_min_size(*pos, g.size())));
    // The glow behind, where the digits stand.
    let glow = Rect::from_min_max(pos2(bounds.left(), bounds.top() + bounds.height() * 0.2), pos2(bounds.right(), bounds.bottom() - bounds.height() * 0.1));
    p.add(egui::epaint::RectShape::filled(glow.expand2(vec2(10.0, 4.0)), corner(28.0), fade(sun.tint, 0.08 + 0.06 * sun.strength)).with_blur_width(46.0));
    // The sides, from the back to the face.
    const STEPS: usize = 6;
    for i in (1..=STEPS).rev() {
        let t = i as f32 / STEPS as f32;
        let colour = side_colour(sun, t);
        for (pos, g, unit) in &parts {
            let d = if *unit { depth * 0.45 } else { depth };
            p.galley_with_override_text_color(*pos + d * t, g.clone(), colour);
        }
    }
    // The face: the digits' lower half warmed by the sun.
    for (pos, g, unit) in &parts {
        p.galley_with_override_text_color(*pos, g.clone(), if *unit { SOFT } else { TEXT });
        if !*unit {
            let r = Rect::from_min_size(*pos, g.size());
            let split = r.top() + r.height() * 0.55;
            let low = p.with_clip_rect(Rect::from_min_max(pos2(r.left() - 2.0, split), pos2(r.right() + 2.0, r.bottom())).intersect(p.clip_rect()));
            low.galley_with_override_text_color(*pos, g.clone(), face_low(sun));
        }
    }
    bounds
}

// --------------------------------------------------------------- buttons ---

/// A button of the hero, lit as every Glass control is (`fx`): glass (or
/// Sodium for the primary) that lifts under the pointer with a spotlight
/// following it and a sheen crossing once, sinks when pressed with a
/// ripple from the point pressed, springs back past rest, and the sun's
/// light on its edge. One that starts something (`sparks`) flashes and
/// throws sparks as it is pressed. Every button of the hero is drawn here.
#[allow(clippy::too_many_arguments)]
fn hero_button(ui: &mut Ui, id: Id, rect: Rect, icon: Option<Icon>, text: &str, keys: Option<&str>, primary: bool, enabled: bool, sparks: bool, sun: &SunLight) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let t = touch::touch(ui, &response, enabled, 1.0);
    let ctx = ui.ctx().clone();
    let tint = if primary { accent() } else { TIDE };
    if sparks && enabled && response.clicked() {
        let at = response.interact_pointer_pos().unwrap_or(rect.center());
        fx::burst(&ctx, id, rect, at, 10.0, tint);
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let r = super::super::theme::scaled(rect, t.scale).translate(t.lift);
    let p = ui.painter();
    let light = t.light();
    let (fill, ink) = match (enabled, primary) {
        (false, _) => (panel_fill(BUTTON_ALPHA), TEXT_3),
        (true, true) => (mix(accent(), accent_hi(), light), SODIUM_INK),
        (true, false) => (mix(panel_fill(BUTTON_ALPHA), white(16), 0.4 + 0.4 * light), TEXT),
    };
    let flash = fx::flash(&ctx, id);
    p.add(fx::bloom(r, 12.0, tint, flash));
    let glow = match (enabled, primary) {
        (false, _) => 0.0,
        (true, true) => 0.3 + 0.7 * light,
        (true, false) => 0.35 * light,
    };
    let lit_tint = if primary { fill } else { Color32::WHITE };
    fx::surface(p, r, fx::Lit { radius: 12.0, level: t.level + 0.5, fill, tint: lit_tint, glow, hover: light }, &t.fx);
    if enabled && !primary {
        p.rect_stroke(r, corner(12.0), Stroke::new(1.0, white((8.0 + 14.0 * light) as u8)), egui::StrokeKind::Inside);
    }
    p.add(Shape::mesh(sun_rim(r, 12.0, sun, 0.35)));
    p.add(fx::flare(r, 12.0, tint, flash));
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let font = strong(14.5);
    let g = clip.layout_no_wrap(text.to_owned(), font, ink);
    let keys_g = keys.map(|k| clip.layout_no_wrap(k.to_owned(), strong(CAPTION), fade(ink, 0.6)));
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let words_w = icon_w + g.size().x;
    let left = r.center().x - words_w / 2.0 - keys_g.as_ref().map_or(0.0, |k| (k.size().x + 10.0) / 2.0);
    if let Some(icon) = icon {
        classic::paint_icon(&clip, icon, pos2(left + 7.0, r.center().y), 14.0, ink);
    }
    clip.galley(pos2(left + icon_w, r.center().y - g.size().y / 2.0), g, ink);
    if let Some(k) = keys_g {
        clip.galley(pos2(left + words_w + 10.0, r.center().y - k.size().y / 2.0), k, ink);
    }
    // The sparks fly past the button, over the hero.
    fx::sparks(p, &ctx, id, rect);
    super::widgets::focus_ring(ui, &response, rect, 12.0);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// A button's width for its words.
fn button_w(ui: &Ui, text: &str, icon: bool, keys: bool, primary: bool) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_owned(), strong(14.5), TEXT);
    let w = g.size().x + if icon { 22.0 } else { 0.0 } + if keys { 30.0 } else { 0.0 } + 36.0;
    if primary { w.max(148.0) } else { w }
}

/// What the hero's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Resume,
    Prepare,
    Runs,
    TestPc,
    Safe,
}

/// The buttons the hero shows, most wanted first (the row keeps those
/// that fit): Play always; Resume when a start can be made and GG Extras
/// has kept a spot (`resume`); Prepare only when the shaders need it; the
/// runs when some are kept (`runs`); the PC test and safe mode when a
/// start can be made.
pub fn actions(launch: Launch, shaders: Option<ShaderState>, resume: bool, runs: bool) -> Vec<Action> {
    let mut out = vec![Action::Play];
    let can_start = matches!(launch, Launch::Ready | Launch::Stopped);
    if resume && can_start {
        out.push(Action::Resume);
    }
    if shaders.is_some_and(ShaderState::wants_prep) && can_start {
        out.push(Action::Prepare);
    }
    if runs {
        out.push(Action::Runs);
    }
    if can_start {
        out.push(Action::TestPc);
        out.push(Action::Safe);
    }
    out
}

// ------------------------------------------------------------------ page ---

/// What the hero read once as the page appeared.
#[derive(Clone)]
struct Seen {
    since: f64,
    save: Option<playstats::Save>,
    /// When GG Extras last kept a spot (Quick Resume).
    kept: Option<u64>,
}

impl App {
    /// The hero in Glass: the skyline and, in front of it, the player's
    /// time, his week, his game's facts and the buttons. Gives its rect.
    pub(in crate::ui) fn hero_dashboard(&mut self, ui: &mut Ui) -> Rect {
        #[cfg(feature = "preview")]
        let started = std::time::Instant::now();
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, height(w)), Sense::hover());
        let reduced = self.settings.reduce_motion;
        super::super::skyline::hero(ui, rect, &mut self.welcome.skyline, reduced);
        let ctx = ui.ctx().clone();
        // Under the welcome the page is held unseen: the count and the bars
        // start once it shows, not under the welcome.
        if !ui.is_visible() || !ui.is_rect_visible(rect) {
            return rect;
        }
        let id = Id::unique("g-hero");
        let since = anim::shown_since(&ctx, id);
        let age = if anim::reduced(&ctx) { 60.0 } else { (anim::now(&ctx) - since) as f32 };
        if age < INTRO_SECS {
            ctx.request_repaint();
        }
        let phase = self.game.phase();
        let running = phase.busy();
        // The newest save: read once as the page appears, never while the
        // game runs.
        let seen: Option<Seen> = ctx.data(|d| d.get_temp(id.with("seen")));
        let (save, kept) = match seen {
            Some(s) if s.since == since || running => (s.save, s.kept),
            _ => {
                let save = playstats::newest_save(&self.saves_data_dir());
                let kept = crate::quickresume::last_saved();
                ctx.data_mut(|d| d.insert_temp(id.with("seen"), Seen { since, save: save.clone(), kept }));
                (save, kept)
            }
        };
        let now = crate::fmt::now();
        let offset = crate::played::utc_offset();
        #[allow(unused_mut)]
        let (mut total, mut sessions, mut last, mut tally) = (self.settings.play_seconds, self.settings.sessions, self.settings.last_played, self.settings.tally.clone());
        #[cfg(feature = "preview")]
        if let Some(t) = playstats::preview_tally(now, offset) {
            (total, sessions, last, tally) = t;
        }
        let shaders = ShaderState::of(&self.shader_state());
        let upscaler = match self.settings.upscaler.as_str() {
            "" => "Upscaler from F10".to_owned(),
            u => crate::config::label(crate::config::UPSCALERS, u),
        };
        let setup = vec![
            super::super::short_console(&self.settings.console).to_owned(),
            upscaler,
            format!("Frame gen {}", self.fg_spec()),
        ];
        let facts = playstats::facts(&playstats::Facts {
            now,
            sessions,
            last_played: last,
            last_run: self.settings.runs.last(),
            setup,
            save,
            shaders,
            cache: self.cache_stats().map(|c| (c.bytes, c.files)),
        });
        let launch = match &phase {
            Phase::Running { .. } => Launch::Running,
            Phase::Preparing => Launch::Launching,
            Phase::Ended { .. } if self.ready() => Launch::Stopped,
            _ if self.ready() => Launch::Ready,
            _ => Launch::NotReady,
        };

        let p = ui.painter().clone();
        let (title, detail) = self.hero_words();
        let bar = self.moving_percent().is_some() || (self.detect_busy() && !self.game_ok());
        let warp = self.welcome.skyline.warp();
        top_shade(&p, rect, warp, words_right(ui, rect, &title, &detail, bar));
        let s = slots(rect);
        let pull = self.welcome.skyline.pull();
        // The scene's sun lights what floats in front of it, wherever the
        // hour has it.
        let mut sun = skyline::sun_light(self.welcome.skyline.sky(), rect, pull);
        sun.at = warp.at(sun.at);
        let lift = float(pull);
        let shadow = -lift / PANEL_SHIFT[0] * SHADOW_SHIFT;
        let pointer = ctx.pointer_hover_pos();
        let intro = |i: usize| if anim::reduced(&ctx) { 1.0 } else { motion::ease_out(motion::progress(age - i as f32 * 0.08, 0.45)) };

        // The time panel.
        let time = s.time.translate(lift + vec2(0.0, 10.0 * (1.0 - intro(0))));
        let glint = |r: Rect, key: &str| {
            let over = pointer.filter(|q| r.contains(*q) && !anim::reduced(&ctx));
            let k = classic::glide_with(&ctx, id.with(key), if over.is_some() { 1.0 } else { 0.0 }, HOVER * 2.0, motion::ease_out);
            let at = over.map(|q| q.x + (q.y - r.top()) * 0.55).unwrap_or_else(|| ctx.data(|d| d.get_temp(id.with((key, "at")))).unwrap_or(r.center().x));
            ctx.data_mut(|d| d.insert_temp(id.with((key, "at")), at));
            (k > 0.0).then_some((at, k))
        };
        let mut tp = p.with_clip_rect(rect);
        tp.multiply_opacity(intro(0));
        panel(&tp, time, shadow, glint(time, "time"), &sun);
        // Today's play and the days in a row (`crate::played`), from the
        // tally and the runs kept before it.
        let kept_runs = tally.as_runs(&self.settings.runs, offset);
        let played = crate::played::played(&kept_runs, now, offset);
        let notes = time_panel(&tp, time, (total, sessions, &tally, now, offset), (&played, &kept_runs, last), age, (pull, &sun));
        for (i, (r, note)) in notes.into_iter().enumerate() {
            ui.interact(r, id.with(("note", i)), Sense::hover()).on_hover_text(note);
        }
        if total > 0 {
            // Over the figure, its note shows above it: never on a button.
            let figure = Rect::from_min_max(pos2(time.left() + 16.0, time.top() + 44.0), pos2(time.right() - 16.0, time.top() + 150.0));
            let response = ui.interact(figure, id.with("time-hover"), Sense::hover());
            let mut tip = egui::Tooltip::for_enabled(&response);
            tip.popup = tip.popup.align(egui::RectAlign::TOP_START).align_alternatives(&[egui::RectAlign::TOP_END]);
            tip.show(|ui| ui.label(format!("{} played through ViceLarp, counted at the end of each run", playstats::hm(total))));
        }

        // The facts.
        let facts_rect = s.facts.translate(lift + vec2(0.0, 10.0 * (1.0 - intro(1))));
        let mut fp = p.with_clip_rect(rect);
        fp.multiply_opacity(intro(1));
        panel(&fp, facts_rect, shadow, glint(facts_rect, "facts"), &sun);
        facts_panel(&fp, facts_rect, &facts, age);

        // The buttons.
        let mut x = s.actions.left();
        let mut act = None;
        let resume = kept.filter(|_| self.gg_extras_on());
        let runs_kept = !self.settings.runs.is_empty();
        for (i, a) in actions(launch, shaders, resume.is_some(), runs_kept).into_iter().enumerate() {
            let resume_tip;
            let (icon, text, keys, primary, enabled, tip) = match a {
                Action::Play => {
                    let (words, live) = match launch {
                        Launch::Ready => ("Play", true),
                        Launch::Stopped => ("Play again", true),
                        Launch::Running => ("Running", false),
                        Launch::Launching => ("Starting", false),
                        Launch::NotReady => ("Play", false),
                    };
                    let tip = if live { "Start the game  (F5 or Ctrl+Enter)" } else if launch == Launch::NotReady { "Pick the game folder first" } else { "Stop it from the bar at the foot" };
                    (Some(Icon::Play), words, live.then_some("F5"), true, live, tip)
                }
                Action::Resume => {
                    resume_tip = format!(
                        "Start the game and offer the spot GG Extras kept {}: once you are in free roam it asks first (F9, Teleport). The switch on this page is left as it is.",
                        crate::fmt::ago(resume.unwrap_or(now), now)
                    );
                    (Some(Icon::Clock), "Resume", None, false, true, resume_tip.as_str())
                }
                Action::Runs => (Some(Icon::Bars), "Runs", None, false, true, "Your kept runs and their figures side by side  (Ctrl+3)"),
                Action::TestPc => (Some(Icon::Gauge), "Test my PC", None, false, !running, "One benchmark run and a report to send: prepares the shaders first if they need it"),
                Action::Prepare => (Some(Icon::Bolt), "Prepare shaders", None, false, self.prep_blocked().is_none(), "Prepare the shaders for this build and driver now, so the first minutes of play do not stutter"),
                Action::Safe => (Some(Icon::Shield), "Safe mode", None, false, true, "Start once with every mod off and plain graphics (no frame generation, no upscaler, 60 fps, no HDR). Nothing is saved: the next Play is a normal one."),
            };
            let bw = button_w(ui, text, icon.is_some(), keys.is_some(), primary);
            if x + bw > s.actions.right() {
                break;
            }
            let r = Rect::from_min_size(pos2(x, s.actions.top()), vec2(bw, ACTIONS_H)).translate(vec2(0.0, 8.0 * (1.0 - intro(2 + i))));
            let response = ui.scope(|ui| {
                ui.multiply_opacity(intro(2 + i));
                let sparks = matches!(a, Action::Play | Action::Resume | Action::Prepare);
                hero_button(ui, id.with(("button", a as usize)), r, icon, text, keys, primary, enabled, sparks, &sun)
            });
            if response.inner.on_hover_text(tip).clicked() {
                act = Some(a);
            }
            x += bw + 10.0;
        }
        match act {
            Some(Action::Play) => self.start_game(&ctx),
            Some(Action::Resume) => self.launch_resume(&ctx),
            Some(Action::Runs) => self.go(Page::Runs, &ctx),
            Some(Action::TestPc) => self.start_test(&ctx),
            Some(Action::Prepare) => self.prep_now(&ctx),
            Some(Action::Safe) => self.launch_safe(&ctx),
            None => {}
        }
        // PREVIEW ONLY: what the whole hero (scene, panels, buttons) took
        // this frame, with `LARPCITY_PREVIEW_FRAMES`.
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_FRAMES").is_some() {
            eprintln!("hero {:.3} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        rect
    }
}

/// The time strip's cells for `n` figures: two rows of two, at most four;
/// a lone third figure takes the whole bottom row, so no cell stands empty.
fn strip_cells(strip: Rect, n: usize) -> Vec<Rect> {
    let (cw, ch) = (strip.width() / 2.0, strip.height() / 2.0);
    (0..n.min(4))
        .map(|i| {
            let at = pos2(strip.left() + cw * (i % 2) as f32, strip.top() + ch * (i / 2) as f32);
            let w = if n == 3 && i == 2 { strip.width() } else { cw };
            Rect::from_min_size(at, vec2(w, ch))
        })
        .collect()
}

/// Where the strip's middle divider ends: through both rows when four
/// figures fill them, at the top row otherwise.
fn divider_end(strip: Rect, n: usize) -> f32 {
    if n >= 4 { strip.bottom() - 8.0 } else { strip.center().y - 4.0 }
}

/// Text in `font` cut to `width` with an ellipsis.
fn fitted(p: &egui::Painter, text: &str, font: egui::FontId, colour: Color32, width: f32) -> Arc<Galley> {
    let mut job = super::widgets::label_job(text, font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(24.0));
    p.layout_job(job)
}

/// Whether a highlight's `label` and `value` fit whole side by side in a
/// cell `cw` wide (as `time_panel` sets them: 12 in from each side, 8
/// between).
fn label_fits(p: &egui::Painter, label: &str, value: &str, cw: f32) -> bool {
    let v = p.layout_job(super::widgets::label_job(value, strong(14.0), TEXT)).size().x;
    let l = p.layout_job(super::widgets::label_job(label, body(CAPTION), SOFT)).size().x;
    v <= cw * 0.55 && l <= cw - 24.0 - v - 8.0
}

/// The time panel: the hours and minutes played, large, in depth and
/// counting up; what they cover; today, the last seven days, the longest
/// session and the first day played; the last seven days as bars standing
/// in depth on a glass shelf. Gives the places that have a note on hover.
fn time_panel(
    p: &egui::Painter,
    r: Rect,
    (total, sessions, tally, now, offset): (u64, u32, &playstats::Tally, u64, i64),
    (played, kept, last): (&crate::played::Played, &[(u64, u64)], u64),
    age: f32,
    (pull, sun): ([f32; 2], &SunLight),
) -> Vec<(Rect, String)> {
    let mut notes = Vec::new();
    let pad = 20.0;
    let left = r.left() + pad;
    let inner_w = r.width() - 2.0 * pad;
    p.text(pos2(left, r.top() + 18.0), Align2::LEFT_TOP, "Time played", strong(FOOTNOTE), SOFT);
    let today = crate::played::day(now, offset);
    let empty = sessions == 0 && total == 0;
    let highlights = if empty { Vec::new() } else { playstats::highlights(tally, (played.today_secs, played.week_secs), last, today, offset) };
    if empty {
        // Nothing played yet: what will show, and the week's empty marks.
        p.text(pos2(left, r.top() + 44.0), Align2::LEFT_TOP, "No play yet", display(34.0), TEXT);
        let g = p.layout(playstats::total_caption(0, 0, offset), body(FOOTNOTE), SOFT, inner_w);
        p.galley(pos2(left, r.top() + 92.0), g, SOFT);
        let g = p.layout("Each day you play fills its bar here.".to_owned(), body(CAPTION), SOFT, inner_w);
        p.galley(pos2(left, r.top() + 140.0), g, SOFT);
    } else {
        let shown = (total as f64 * f64::from(count(age))).round() as u64;
        big_time(p, pos2(left - 2.0, r.top() + 98.0), shown, figure_depth(pull), sun);
        let mut caption = playstats::total_caption(sessions, tally.first_played, offset);
        if played.streak >= 2 && played.streak_today {
            caption.push_str(&format!(" · {} days in a row", played.streak));
        }
        let g = fitted(p, &caption, body(FOOTNOTE), SOFT, inner_w);
        p.galley(pos2(left, r.top() + 108.0), g, SOFT);
    }

    // Today, the week, the longest, the first day: a glass strip of two
    // rows of two, each its label at the left and its figure at the right.
    if !highlights.is_empty() {
        let strip = Rect::from_min_size(pos2(left, r.top() + 130.0), vec2(inner_w, 56.0));
        p.rect_filled(strip, corner(12.0), white(4));
        p.rect_stroke(strip, corner(12.0), Stroke::new(1.0, white(8)), egui::StrokeKind::Inside);
        let cells = strip_cells(strip, highlights.len());
        p.line_segment([pos2(strip.center().x, strip.top() + 8.0), pos2(strip.center().x, divider_end(strip, highlights.len()))], Stroke::new(1.0, white(9)));
        p.line_segment([pos2(strip.left() + 12.0, strip.center().y), pos2(strip.right() - 12.0, strip.center().y)], Stroke::new(1.0, white(7)));
        for (i, (h, cell)) in highlights.iter().zip(cells).enumerate() {
            let cw = cell.width();
            let t = if age >= INTRO_SECS { 1.0 } else { motion::ease_out(motion::progress(age - 0.35 - i as f32 * 0.07, 0.4)) };
            let rise = 4.0 * (1.0 - t);
            let mid = cell.center().y + rise;
            let value = match h.secs {
                Some(secs) => playstats::hm((secs as f64 * f64::from(count(age - TILE_DELAY))).round() as u64),
                None => h.value.clone(),
            };
            let tint = if i == 0 && h.secs.is_some() { accent() } else { TEXT };
            // A word for a value ("Unknown") gives way to a dash where the
            // label would be cut beside it; the note on hover says why.
            let value = if h.secs.is_none() && value == playstats::UNKNOWN && !label_fits(p, h.label, &value, cw) {
                "—".to_owned()
            } else {
                value
            };
            let g = fitted(p, &value, strong(14.0), TEXT, cw * 0.55);
            let vx = cell.right() - 12.0 - g.size().x;
            let label = fitted(p, h.label, body(CAPTION), SOFT, vx - cell.left() - 20.0);
            p.galley_with_override_text_color(pos2(cell.left() + 12.0, mid - label.size().y / 2.0), label, fade(SOFT, t));
            p.galley_with_override_text_color(pos2(vx, mid - g.size().y / 2.0), g, fade(tint, t));
            let note = match (h.label, h.secs) {
                ("Today", _) => crate::played::words(*played).unwrap_or_else(|| "Not played yet today".to_owned()),
                ("Last 7 days", Some(secs)) => format!("Played in the last seven days, today with them: {}", crate::fmt::play_time(secs)),
                ("Last 7 days", None) => "You played this week before the counting began, so how long is not known".to_owned(),
                ("Longest", Some(secs)) => format!("Your longest session: {}", crate::fmt::play_time(secs)),
                ("First run", _) => format!("Your first run through ViceLarp: {}", h.value),
                _ => format!("Days are counted since {}", h.value),
            };
            notes.push((cell, note));
        }
    }

    // The last seven days: bars standing in depth on a glass shelf.
    let strip = if empty { [None; playstats::STRIP_DAYS] } else { tally.strip_with(kept, today, offset) };
    let area = Rect::from_min_max(pos2(left, r.bottom() - pad - 76.0), pos2(r.right() - pad, r.bottom() - pad));
    let gap = 12.0;
    let bw = ((area.width() - 12.0 - gap * 6.0) / 7.0).clamp(8.0, 40.0);
    let span = bw * 7.0 + gap * 6.0;
    let x0 = area.left() + (area.width() - 8.0 - span) / 2.0;
    let chart = Rect::from_min_max(pos2(x0, area.top() + 8.0), pos2(x0 + span, area.bottom() - 20.0));
    let d = bar_depth(pull);
    // The shelf: a thin glass floor the bars stand on.
    let (fl, fr) = (chart.left() - 8.0, chart.right() + 8.0);
    let foot = chart.bottom() + 2.0;
    let mut shelf = Mesh::default();
    let back = d * 1.6;
    for (q, c) in [(pos2(fl, foot), white(7)), (pos2(fr, foot), white(7)), (pos2(fr, foot) + back, white(2)), (pos2(fl, foot) + back, white(2))] {
        shelf.colored_vertex(q, c);
    }
    shelf.add_triangle(0, 1, 2);
    shelf.add_triangle(0, 2, 3);
    p.add(Shape::mesh(shelf));
    p.line_segment([pos2(fl, foot), pos2(fr, foot)], Stroke::new(1.0, white(14)));
    let most = strip.iter().flatten().copied().max().unwrap_or(0).max(3600) as f32;
    for (i, day) in strip.iter().enumerate() {
        let x = chart.left() + i as f32 * (bw + gap);
        let dd = today - (playstats::STRIP_DAYS - 1 - i) as i64;
        let col = Rect::from_min_max(pos2(x, chart.top()), pos2(x + bw, chart.bottom()));
        p.text(pos2(col.center().x, area.bottom()), Align2::CENTER_BOTTOM, playstats::weekday_initial(dd), strong(CAPTION), if dd == today { TEXT } else { SOFT });
        notes.push((col.expand2(vec2(gap * 0.5, 4.0)), playstats::day_note(dd, today, *day)));
        match day {
            None => {
                // Not counted yet: a hollow mark, not a zero.
                let mark = Rect::from_min_max(pos2(col.left(), col.bottom() - 6.0), col.right_bottom());
                p.rect_stroke(mark, corner(3.0), Stroke::new(1.0, white(14)), egui::StrokeKind::Inside);
            }
            Some(secs) => {
                let h = (col.height() * (*secs as f32 / most)).max(if *secs > 0 { 4.0 } else { 2.0 }) * grow(age, i);
                let bar = Rect::from_min_max(pos2(col.left(), col.bottom() - h), col.right_bottom());
                let tint = if dd == today { accent() } else { TIDE };
                if *secs > 0 && h > 0.5 {
                    p.add(egui::epaint::RectShape::filled(bar.expand(3.0), corner(5.0), fade(tint, 0.16)).with_blur_width(10.0));
                    prism(p, bar, d, tint, sun);
                } else {
                    p.rect_filled(bar, corner(1.0), white(16));
                }
            }
        }
    }
    // Played before but not this week: the empty shelf says so, rather than
    // looking unfinished.
    if !empty && quiet_week(&strip) {
        let t = if age >= INTRO_SECS { 1.0 } else { motion::ease_out(motion::progress(age - 0.5, 0.5)) };
        p.text(pos2(chart.center().x, chart.bottom() - 14.0), Align2::CENTER_BOTTOM, "No play in the last seven days", body(CAPTION), fade(SOFT, t));
    }
    notes
}

/// Whether every day of the strip was counted and had no play (a day from
/// before counting began says nothing either way).
fn quiet_week(strip: &[Option<u64>]) -> bool {
    !strip.is_empty() && strip.iter().all(|d| *d == Some(0))
}

/// A bar standing in depth: its top and the side toward the pointer
/// going back along `d`, the top lit, the side in shade, the face a
/// gradient of `tint`, and the sun's light on its upper edge.
fn prism(p: &egui::Painter, bar: Rect, d: Vec2, tint: Color32, sun: &SunLight) {
    let mut m = Mesh::default();
    let quad = |m: &mut Mesh, q: [Pos2; 4], c: [Color32; 4]| {
        let base = m.vertices.len() as u32;
        for (v, c) in q.into_iter().zip(c) {
            m.colored_vertex(v, c);
        }
        m.add_triangle(base, base + 1, base + 2);
        m.add_triangle(base, base + 2, base + 3);
    };
    let dark = |c: Color32, k: f32| mix(c, Color32::from_rgb(0x06, 0x05, 0x10), k);
    let top = mix(tint, mix(Color32::WHITE, sun.tint, 0.4), 0.35 + 0.2 * sun.strength);
    // The side: on the right when the pointer is right of it, else left.
    let (edge_t, edge_b) = if d.x >= 0.0 { (bar.right_top(), bar.right_bottom()) } else { (bar.left_top(), bar.left_bottom()) };
    if d.x.abs() > 0.3 {
        let s = dark(tint, 0.5);
        quad(&mut m, [edge_t, edge_t + d, edge_b + d, edge_b], [s, dark(tint, 0.62), dark(tint, 0.75), dark(tint, 0.6)]);
    }
    quad(&mut m, [bar.left_top(), bar.right_top(), bar.right_top() + d, bar.left_top() + d], [top, top, dark(top, 0.2), dark(top, 0.2)]);
    let foot = fade(tint, 0.55);
    quad(&mut m, [bar.left_top(), bar.right_top(), bar.right_bottom(), bar.left_bottom()], [tint, tint, foot, foot]);
    p.add(Shape::mesh(m));
    // The face's upper edge catches the light.
    p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, add(mix(Color32::WHITE, sun.tint, 0.3), 0.5)));
}

/// `line`'s " · " parts from the first, as many as `fits` takes (the first
/// is the most telling); the first alone when none more fit.
fn keep_front(line: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut pieces: Vec<&str> = line.split(" · ").collect();
    while pieces.len() > 1 {
        let joined = pieces.join(" · ");
        if fits(&joined) {
            return joined;
        }
        pieces.pop();
    }
    pieces.first().map_or_else(String::new, |s| (*s).to_owned())
}

/// The facts panel: each fact a row, its label at the left, its value and
/// a line under it at the right; an empty panel says what will show.
fn facts_panel(p: &egui::Painter, r: Rect, facts: &[Fact], age: f32) {
    let pad = 18.0;
    p.text(pos2(r.left() + pad, r.top() + 18.0), Align2::LEFT_TOP, "Your game", strong(FOOTNOTE), SOFT);
    if facts.is_empty() {
        let g = p.layout(
            "Your last run, your longest session and your newest save show here once you have played.".to_owned(),
            body(FOOTNOTE),
            SOFT,
            r.width() - 2.0 * pad,
        );
        p.galley(pos2(r.left() + pad, r.top() + 46.0), g, SOFT);
        return;
    }
    let top = r.top() + 44.0;
    let room = r.bottom() - pad + 4.0 - top;
    let row_h = (room / facts.len().max(1) as f32).min(44.0);
    for (i, f) in facts.iter().enumerate() {
        let t = motion::ease_out(motion::progress(age - 0.2 - i as f32 * 0.05, 0.4));
        let y = top + i as f32 * row_h + 6.0 * (1.0 - t);
        let a = t;
        if i > 0 {
            p.line_segment([pos2(r.left() + pad, y - 1.0), pos2(r.right() - pad, y - 1.0)], Stroke::new(1.0, white(7)));
        }
        let icon = match f.kind {
            Kind::LastPlayed => Icon::Clock,
            Kind::LastRun => Icon::Gauge,
            Kind::Setup => Icon::Display,
            Kind::Save => Icon::Disk,
            Kind::Shaders => Icon::Chip,
        };
        let tint = if f.warn { SODIUM } else { TIDE };
        let mid = y + row_h / 2.0;
        classic::paint_icon(p, icon, pos2(r.left() + pad + 7.0, mid), 14.0, fade(tint, a));
        let label = p.text(pos2(r.left() + pad + 24.0, mid), Align2::LEFT_CENTER, f.label, body(FOOTNOTE), fade(SOFT, a));
        let right = r.right() - pad;
        // The value and its line take what the label leaves.
        let room = right - label.right() - 12.0;
        let value = {
            let mut job = super::widgets::label_job(&f.value, strong(14.0), TEXT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(60.0));
            p.layout_job(job)
        };
        let detail = (!f.detail.is_empty()).then(|| {
            // Its first parts as they fit ("1% low 72 fps", not "1% low
            // 72 fps · 40 mi…"); one part too long is still cut.
            let width = room.max(60.0);
            let fits = |s: &str| p.layout_job(super::widgets::label_job(s, body(CAPTION), SOFT)).size().x <= width;
            let shown = keep_front(&f.detail, fits);
            let mut job = super::widgets::label_job(&shown, body(CAPTION), SOFT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(60.0));
            p.layout_job(job)
        });
        let stack = value.size().y + detail.as_ref().map_or(0.0, |d| d.size().y);
        let vy = mid - stack / 2.0;
        p.galley_with_override_text_color(pos2(right - value.size().x, vy), value.clone(), fade(if f.warn { SODIUM } else { TEXT }, a));
        if let Some(d) = detail {
            p.galley_with_override_text_color(pos2(right - d.size().x, vy + value.size().y), d, fade(SOFT, a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_of_three_figures_has_no_empty_cell() {
        let strip = Rect::from_min_size(pos2(0.0, 0.0), vec2(376.0, 56.0));
        // Four: two rows of two, the divider down both.
        let four = strip_cells(strip, 4);
        assert_eq!(four.len(), 4);
        assert_eq!(four[3], Rect::from_min_size(pos2(188.0, 28.0), vec2(188.0, 28.0)));
        assert_eq!(divider_end(strip, 4), strip.bottom() - 8.0);
        // Three: the last takes the whole bottom row, and the divider stops
        // at the top row instead of running through an empty cell.
        let three = strip_cells(strip, 3);
        assert_eq!(three.len(), 3);
        assert_eq!(three[0], Rect::from_min_size(pos2(0.0, 0.0), vec2(188.0, 28.0)));
        assert_eq!(three[2], Rect::from_min_size(pos2(0.0, 28.0), vec2(376.0, 28.0)));
        assert_eq!(divider_end(strip, 3), strip.center().y - 4.0);
        // More than four: four shown.
        assert_eq!(strip_cells(strip, 6).len(), 4);
    }

    #[test]
    fn a_facts_line_keeps_its_first_parts_as_they_fit() {
        let under = |n: usize| move |s: &str| s.chars().count() <= n;
        let line = "1% low 72 fps · 40 min played";
        assert_eq!(keep_front(line, under(40)), line);
        assert_eq!(keep_front(line, under(20)), "1% low 72 fps");
        // The first part alone, even past the room: the row cuts it.
        assert_eq!(keep_front(line, under(5)), "1% low 72 fps");
        assert_eq!(keep_front("AMD FSR · 2x · FSR", under(12)), "AMD FSR · 2x");
        assert_eq!(keep_front("23 sessions", under(3)), "23 sessions");
    }

    #[test]
    fn a_week_is_quiet_only_when_every_day_was_counted_without_play() {
        assert!(quiet_week(&[Some(0); 7]));
        assert!(!quiet_week(&[Some(0), Some(0), Some(0), Some(0), Some(0), Some(0), Some(60)]));
        // Counting began three days ago: the days before say nothing.
        assert!(!quiet_week(&[None, None, None, None, Some(0), Some(0), Some(0)]));
        assert!(!quiet_week(&[]));
    }

    /// Relative luminance (WCAG) of an opaque colour.
    fn luminance(c: [f32; 3]) -> f32 {
        let lin = |v: f32| {
            let v = v / 255.0;
            if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn rgb(c: Color32) -> [f32; 3] {
        [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())]
    }

    /// `alpha` of `over` on `under`.
    fn over(under: [f32; 3], over: [f32; 3], alpha: f32) -> [f32; 3] {
        [0, 1, 2].map(|i| under[i] * (1.0 - alpha) + over[i] * alpha)
    }

    #[test]
    fn the_panels_words_read_over_the_brightest_scene() {
        // Whatever is behind (white, the most the scene's light can add up
        // to), the panel's glass at its lightest (its top) leaves the words
        // on it at 4.5:1 or more; the glint is added only where the pointer
        // is, at most 15% of light.
        let white = [255.0; 3];
        let glass = over(white, rgb(BAY_NIGHT), PANEL_ALPHA - 0.04);
        let sheen = glass.map(|v| (v + 255.0 * 0.07).min(255.0));
        let glinted = sheen.map(|v| (v + 255.0 * 0.15 * 0.55).min(255.0));
        for ink in [TEXT, SOFT, SODIUM] {
            let k = contrast(rgb(ink), sheen);
            assert!(k >= 4.5, "{ink:?} on the panel: {k:.2}");
        }
        // Under the glint (where the pointer is), the main figures still read.
        assert!(contrast(rgb(TEXT), glinted) >= 4.5, "{:.2}", contrast(rgb(TEXT), glinted));
        // The buttons' words on their glass, lit by hover (16% white).
        let button = over(white, rgb(BAY_NIGHT), BUTTON_ALPHA).map(|v| v * 0.84 + 255.0 * 0.16);
        assert!(contrast(rgb(TEXT), button) >= 4.5, "{:.2}", contrast(rgb(TEXT), button));
        // The figure's warmed lower half, in every sky's light, on the
        // panel's glass at its lightest with the sun's sheen.
        for phase in [crate::skyline_scene::Phase::Night, crate::skyline_scene::Phase::Dawn, crate::skyline_scene::Phase::Day, crate::skyline_scene::Phase::Dusk] {
            for rain in [false, true] {
                let sun = skyline::sun_light(crate::skyline_scene::Sky { phase, rain }, Rect::from_min_size(Pos2::ZERO, vec2(984.0, HEIGHT)), [0.0, 0.0]);
                let k = contrast(rgb(face_low(&sun)), sheen);
                assert!(k >= 4.5, "{phase:?}: {k:.2}");
            }
        }
        // The primary button: its ink on Sodium, at rest and lit.
        assert!(contrast(rgb(SODIUM_INK), rgb(SODIUM)) >= 4.5);
        assert!(contrast(rgb(SODIUM_INK), rgb(SODIUM_HI)) >= 4.5);
    }

    #[test]
    fn the_words_at_the_top_read_in_every_sky() {
        use crate::skyline_scene::{Phase, Sky};
        // The title and the line under it sit over the sky at the hero's
        // top left, on the shade: check the sky there in every phase, wet
        // and dry, with the high clouds' light added, against both inks.
        for phase in [Phase::Night, Phase::Dawn, Phase::Day, Phase::Dusk] {
            for rain in [false, true] {
                let sky = Sky { phase, rain };
                let mut y = PAD;
                while y <= PANEL_TOP - 16.0 {
                    let bg = super::super::super::skyline::sky_at(sky, y / HEIGHT);
                    let lit = super::super::super::skyline::cloud_light(sky);
                    let bg = [0, 1, 2].map(|i| (bg[i] + lit[i]).min(255.0));
                    let under = over(bg, [0.0; 3], TOP_SHADE * shade_at(y));
                    for ink in [TEXT, SOFT] {
                        let k = contrast(rgb(ink), under);
                        assert!(k >= 4.5, "{sky:?} at {y}: {k:.2} on {under:?}");
                    }
                    y += 4.0;
                }
            }
        }
    }

    #[test]
    fn the_panels_float_a_few_points_and_keep_inside_the_hero() {
        assert_eq!(float([0.0, 0.0]), vec2(0.0, 0.0));
        assert_eq!(float([1.0, -1.0]), vec2(-PANEL_SHIFT[0], PANEL_SHIFT[1]));
        assert_eq!(float([9.0, f32::NAN]), vec2(-PANEL_SHIFT[0], 0.0));
        // Nearer than the palms in front, but only a little.
        const _: () = assert!(PANEL_SHIFT[0] <= 10.0 && PANEL_SHIFT[1] <= 4.0);
        for w in [664.0f32, 760.0, 984.0, 1400.0] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(w, HEIGHT));
            let s = slots(rect);
            for r in [s.time, s.facts, s.actions] {
                // Moved as far as they go, still inside the hero.
                for d in [float([1.0, 1.0]), float([-1.0, -1.0])] {
                    assert!(rect.contains_rect(r.translate(d)), "{w}: {r:?}");
                }
            }
            assert!(s.time.right() + 12.0 <= s.facts.left(), "{w}");
            assert!(s.time.bottom() < s.actions.top() && s.time.height() >= 240.0, "{w}: {:?}", s.time);
        }
    }

    #[test]
    fn the_count_and_the_bars_arrive_once_and_then_rest() {
        assert_eq!(count(0.0), 0.0);
        assert_eq!(count(INTRO_SECS), 1.0);
        // The highlights' times have landed too when the frames stop.
        assert_eq!(count(INTRO_SECS - TILE_DELAY), 1.0);
        let mut last = 0.0;
        for i in 0..=150 {
            let c = count(i as f32 * 0.01);
            assert!(c >= last && c <= 1.0);
            last = c;
        }
        for bar in 0..playstats::STRIP_DAYS {
            assert_eq!(grow(0.0, bar), 0.0);
            assert_eq!(grow(INTRO_SECS, bar), 1.0, "{bar}");
            assert!(grow(0.7, bar) >= grow(0.7, bar + 1));
        }
        // The shade covers the words whole and is gone under the panels.
        assert_eq!(shade_at(PANEL_TOP - 16.0), 1.0);
        assert_eq!(shade_at(PANEL_TOP + 30.0), 0.0);
    }

    #[test]
    fn the_buttons_offer_only_what_can_be_done() {
        let all = actions(Launch::Ready, Some(ShaderState::OutOfDate), true, true);
        assert_eq!(all, [Action::Play, Action::Resume, Action::Prepare, Action::Runs, Action::TestPc, Action::Safe]);
        assert_eq!(actions(Launch::Ready, Some(ShaderState::Ready), false, false), [Action::Play, Action::TestPc, Action::Safe]);
        assert_eq!(actions(Launch::Ready, None, false, true), [Action::Play, Action::Runs, Action::TestPc, Action::Safe]);
        // While the game runs: Play (as its state) and the runs only; no
        // second start, no Resume.
        assert_eq!(actions(Launch::Running, Some(ShaderState::Never), true, true), [Action::Play, Action::Runs]);
        assert_eq!(actions(Launch::Launching, None, true, false), [Action::Play]);
        assert_eq!(actions(Launch::NotReady, None, true, false), [Action::Play]);
        assert_eq!(actions(Launch::Stopped, Some(ShaderState::Never), false, false)[1], Action::Prepare);
        assert_eq!(actions(Launch::Stopped, None, true, false)[1], Action::Resume);
    }

    #[test]
    fn the_light_comes_from_the_sun_and_the_figure_turns_with_the_pointer() {
        use crate::skyline_scene::{Phase, Sky};
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(984.0, HEIGHT));
        let at = |phase, rain| skyline::sun_light(Sky { phase, rain }, rect, [0.0, 0.0]);
        // High by day, low at the water line otherwise; inside the hero.
        for phase in [Phase::Night, Phase::Dawn, Phase::Day, Phase::Dusk] {
            let s = at(phase, false);
            assert!(rect.contains(s.at), "{phase:?}: {:?}", s.at);
            assert!(s.strength > 0.8, "{phase:?}");
            assert!(at(phase, true).strength < 0.5, "{phase:?} in the rain");
        }
        assert!(at(Phase::Day, false).at.y < at(Phase::Dusk, false).at.y - 100.0);
        // Its colour changes with the hour.
        assert_ne!(at(Phase::Day, false).tint, at(Phase::Night, false).tint);
        // The rim: lit on the edge toward the sun, dark on the far side.
        let sun = SunLight { at: pos2(600.0, 100.0), tint: Color32::WHITE, strength: 1.0 };
        let panel = Rect::from_min_size(pos2(100.0, 150.0), vec2(300.0, 200.0));
        let m = sun_rim(panel, PANEL_R, &sun, 1.0);
        assert!(m.is_valid());
        let lit = |p: Pos2| m.vertices.iter().filter(|v| v.pos.distance(p) < 1.0).map(|v| v.color.r()).max().unwrap_or(0);
        assert!(lit(pos2(400.0, 250.0)) > 100, "the side toward the sun");
        assert_eq!(lit(pos2(100.0, 250.0)), 0, "the side away from it");
        assert!(outline(panel, PANEL_R).iter().all(|(p, n)| panel.expand(0.01).contains(*p) && (n.length() - 1.0).abs() < 1e-3));
        // The figure and the bars: depth at rest, turned toward the pointer,
        // never far.
        assert_eq!(figure_depth([0.0, 0.0]), FIGURE_DEPTH);
        assert!(figure_depth([1.0, 0.0]).x > FIGURE_DEPTH.x && figure_depth([-1.0, 0.0]).x < FIGURE_DEPTH.x);
        assert_eq!(figure_depth([f32::NAN, 9.0]), FIGURE_DEPTH + vec2(0.0, FIGURE_TURN.y));
        for pull in [[-1.0, -1.0], [1.0, 1.0], [0.0, 0.0]] {
            assert!(figure_depth(pull).length() <= 8.0);
            let d = bar_depth(pull);
            assert!(d.y < 0.0 && d.length() <= 7.0, "{pull:?}: {d:?}");
        }
        assert!(bar_depth([1.0, 0.0]).x > 0.0 && bar_depth([-1.0, 0.0]).x < 0.0);
    }

    #[test]
    fn the_glint_is_light_in_the_brand_colours_and_only_near_its_band() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 260.0));
        let on = glint_colour(pos2(200.0, 0.0), r, 200.0, 1.0);
        let off = glint_colour(pos2(390.0, 0.0), r, 40.0, 1.0);
        assert_eq!(on.a(), 0, "light added, not painted over");
        assert!(on.r() > 0 && off == Color32::from_rgba_premultiplied(0, 0, 0, 0));
        assert_eq!(glint_colour(pos2(200.0, 0.0), r, 200.0, 0.0), Color32::from_rgba_premultiplied(0, 0, 0, 0));
        let m = rounded_grid(r, PANEL_R, 8, &|_| Color32::WHITE);
        assert!(m.is_valid());
        assert!(r.expand(0.01).contains_rect(m.calc_bounds()));
    }
}
