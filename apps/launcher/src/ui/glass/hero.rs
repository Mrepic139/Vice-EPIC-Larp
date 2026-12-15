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

use eframe::egui::{self, Align2, Color32, Id, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::super::widgets::{self as classic, Icon, Launch};
use super::super::{App, anim};
use super::depth;
use super::tokens::*;
use super::touch;
use crate::motion;
use crate::playstats::{self, Fact, Kind, ShaderState};
use crate::run::Phase;

/// The hero's height on the Play page, its panels side by side; and
/// stacked, where the page is narrow (a small window, or large text).
pub const HEIGHT: f32 = 476.0;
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

/// How long the page's arrival moves: after it nothing is asked for.
pub const INTRO_SECS: f32 = 1.5;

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

/// A frosted panel floating in front of the scene: its tinted shadows
/// (shifted away from the pointer), the glass (a little lighter at its
/// top), its light rim, and the glint while the pointer is on it.
fn panel(p: &egui::Painter, rect: Rect, shadow: egui::Vec2, glint: Option<(f32, f32)>) {
    let mut out = Vec::with_capacity(6);
    depth::shadow(&mut out, rect, PANEL_R, &elevation(2.6), shadow);
    let top = panel_fill(PANEL_ALPHA - 0.04);
    let foot = panel_fill(PANEL_ALPHA + 0.04);
    let h = rect.height().max(1.0);
    let fill = rounded_grid(rect, PANEL_R, 1, &|q| mix(top, foot, (q.y - rect.top()) / h));
    out.push(Shape::mesh(fill));
    // A sheen along the top: light caught by the glass's upper edge.
    let sheen = rounded_grid(rect, PANEL_R, 1, &|q| add(Color32::WHITE, 0.07 * (1.0 - ((q.y - rect.top()) / 42.0).clamp(0.0, 1.0))));
    out.push(Shape::mesh(sheen));
    if let Some((at, k)) = glint.filter(|g| g.1 > 0.002) {
        out.push(Shape::mesh(rounded_grid(rect, PANEL_R, 28, &|q| glint_colour(q, rect, at, k))));
    }
    depth::rim(&mut out, rect, PANEL_R, 0.2, 0.06, 0.18);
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

/// The hours and minutes, large, with their units smaller beside them, the
/// left of their baseline at `at`. Gives the right edge.
fn big_time(p: &egui::Painter, at: Pos2, secs: u64, alpha: f32) -> f32 {
    let (h, m) = playstats::hours_minutes(secs);
    let mut x = at.x;
    let mut part = |text: String, size: f32, colour: Color32, gap: f32| {
        let g = p.layout_no_wrap(text, display(size), fade(colour, alpha));
        // Baselines together: a galley's baseline is about 0.8 of its row.
        let y = at.y - g.size().y * 0.8;
        let w = g.size().x;
        p.galley(pos2(x, y), g, colour);
        x += w + gap;
    };
    if h > 0 {
        part(h.to_string(), 58.0, TEXT, 4.0);
        part("h".into(), 24.0, SOFT, 14.0);
    }
    part(m.to_string(), 58.0, TEXT, 4.0);
    part("m".into(), 24.0, SOFT, 0.0);
    x
}

// --------------------------------------------------------------- buttons ---

#[derive(Clone, Copy)]
struct Ripple {
    at: Pos2,
    since: f64,
}

/// How a ripple has spread `age` seconds after the click: its reach (0
/// to 1) and its light; none once it is over.
pub fn ripple_at(age: f32) -> Option<(f32, f32)> {
    let t = motion::progress(age, 0.55);
    (t < 1.0 && age >= 0.0).then(|| (motion::ease_out(t), 1.0 - t))
}

/// A button of the hero: glass (or Sodium for the primary) that lifts and
/// glows under the pointer, sinks when pressed and sends a ripple out from
/// where it was clicked. Every button of the hero is drawn here.
#[allow(clippy::too_many_arguments)]
fn hero_button(ui: &mut Ui, id: Id, rect: Rect, icon: Option<Icon>, text: &str, keys: Option<&str>, primary: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let t = touch::touch(ui, &response, enabled, 1.0);
    let ctx = ui.ctx().clone();
    let now = anim::now(&ctx);
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
        && !anim::reduced(&ctx)
    {
        ctx.data_mut(|d| d.insert_temp(id.with("ripple"), Ripple { at, since: now }));
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let r = super::super::theme::scaled(rect, t.scale);
    let p = ui.painter();
    let light = t.light();
    let tint = if primary { accent() } else { TIDE };
    if enabled && light > 0.0 {
        // The glow under it.
        p.add(egui::epaint::RectShape::filled(r.translate(vec2(0.0, 5.0)).shrink(6.0), corner(12.0), fade(tint, 0.22 * light)).with_blur_width(22.0));
    }
    let (fill, ink) = match (enabled, primary) {
        (false, _) => (panel_fill(BUTTON_ALPHA), TEXT_3),
        (true, true) => (mix(accent(), accent_hi(), light), SODIUM_INK),
        (true, false) => (panel_fill(BUTTON_ALPHA), TEXT),
    };
    depth::surface(p, r, 12.0, t.level + 0.5, fill, depth::Tilt::NONE);
    if enabled && !primary {
        p.rect_filled(r, corner(12.0), white((8.0 + 8.0 * light) as u8));
        p.rect_stroke(r, corner(12.0), Stroke::new(1.0, white((8.0 + 14.0 * light) as u8)), egui::StrokeKind::Inside);
    }
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    if let Some(rp) = ctx.data(|d| d.get_temp::<Ripple>(id.with("ripple"))) {
        match ripple_at((now - rp.since) as f32) {
            Some((reach, k)) => {
                let far = [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].iter().map(|c| c.distance(rp.at)).fold(0.0, f32::max);
                clip.circle_filled(rp.at, 4.0 + far * reach, fade(if primary { Color32::WHITE } else { TIDE }, 0.28 * k));
                ctx.request_repaint();
            }
            None => ctx.data_mut(|d| d.remove::<Ripple>(id.with("ripple"))),
        }
    }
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
    TestPc,
    Prepare,
    Safe,
}

/// The buttons the hero shows: Play always; the PC test and safe mode
/// when a start can be made; Prepare only when the shaders need it.
pub fn actions(launch: Launch, shaders: Option<ShaderState>) -> Vec<Action> {
    let mut out = vec![Action::Play];
    let can_start = matches!(launch, Launch::Ready | Launch::Stopped);
    if shaders.is_some_and(ShaderState::wants_prep) && can_start {
        out.push(Action::Prepare);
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
        let save = match seen {
            Some(s) if s.since == since || running => s.save,
            _ => {
                let save = playstats::newest_save(&self.saves_data_dir());
                ctx.data_mut(|d| d.insert_temp(id.with("seen"), Seen { since, save: save.clone() }));
                save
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
            longest: tally.longest,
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
        top_shade(&p, rect, self.welcome.skyline.warp(), words_right(ui, rect, &title, &detail, bar));
        let s = slots(rect);
        let lift = float(self.welcome.skyline.pull());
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
        panel(&tp, time, shadow, glint(time, "time"));
        // "Played today" and the days in a row (`crate::played`), from the
        // tally and the runs kept before it.
        let today = crate::played::words(crate::played::played(&tally.as_runs(&self.settings.runs, offset), now, offset));
        time_panel(&tp, time, (total, sessions, &tally, now, offset), today.as_deref(), age);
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
        panel(&fp, facts_rect, shadow, glint(facts_rect, "facts"));
        facts_panel(&fp, facts_rect, &facts, age);

        // The buttons.
        let mut x = s.actions.left();
        let mut act = None;
        for (i, a) in actions(launch, shaders).into_iter().enumerate() {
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
                hero_button(ui, id.with(("button", i)), r, icon, text, keys, primary, enabled)
            });
            if response.inner.on_hover_text(tip).clicked() {
                act = Some(a);
            }
            x += bw + 10.0;
        }
        match act {
            Some(Action::Play) => self.start_game(&ctx),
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

/// The time panel: the hours and minutes played, large, counting up; what
/// they cover; the last seven days as bars.
fn time_panel(p: &egui::Painter, r: Rect, (total, sessions, tally, now, offset): (u64, u32, &playstats::Tally, u64, i64), today_words: Option<&str>, age: f32) {
    let pad = 20.0;
    let left = r.left() + pad;
    p.text(pos2(left, r.top() + 18.0), Align2::LEFT_TOP, "Time played", strong(FOOTNOTE), SOFT);
    let today = crate::played::day(now, offset);
    let empty = sessions == 0 && total == 0;
    if empty {
        // Nothing played yet: what will show, and the week's empty marks.
        p.text(pos2(left, r.top() + 44.0), Align2::LEFT_TOP, "No play yet", display(34.0), TEXT);
        let g = p.layout(playstats::total_caption(0, 0, offset), body(FOOTNOTE), SOFT, r.width() - 2.0 * pad);
        p.galley(pos2(left, r.top() + 92.0), g, SOFT);
    } else {
        let shown = (total as f64 * f64::from(count(age))).round() as u64;
        big_time(p, pos2(left - 2.0, r.top() + 102.0), shown, 1.0);
        p.text(pos2(left, r.top() + 112.0), Align2::LEFT_TOP, playstats::total_caption(sessions, tally.first_played, offset), body(FOOTNOTE), SOFT);
        if let Some(words) = today_words {
            classic::paint_icon(p, Icon::Clock, pos2(left + 6.0, r.top() + 140.0), 12.0, SOFT);
            p.text(pos2(left + 18.0, r.top() + 140.0), Align2::LEFT_CENTER, words, body(CAPTION), SOFT);
        }
    }

    // The last seven days.
    let strip = if empty { [None; playstats::STRIP_DAYS] } else { tally.strip(today, offset) };
    let area = Rect::from_min_max(pos2(left, r.bottom() - pad - 84.0), pos2(r.right() - pad, r.bottom() - pad));
    p.line_segment([pos2(area.left(), area.top() - 12.0), pos2(area.right(), area.top() - 12.0)], Stroke::new(1.0, white(9)));
    let week_w = 120.0;
    let bars = Rect::from_min_max(area.min, pos2(area.right() - week_w, area.bottom()));
    let gap = 8.0;
    let bw = ((bars.width() - gap * 6.0) / 7.0).clamp(6.0, 26.0);
    let chart = Rect::from_min_max(pos2(bars.left(), bars.top() + 4.0), pos2(bars.right(), bars.bottom() - 20.0));
    let most = strip.iter().flatten().copied().max().unwrap_or(0).max(3600) as f32;
    for (i, day) in strip.iter().enumerate() {
        let x = chart.left() + i as f32 * (bw + gap);
        let d = today - (playstats::STRIP_DAYS - 1 - i) as i64;
        let col = Rect::from_min_max(pos2(x, chart.top()), pos2(x + bw, chart.bottom()));
        p.text(pos2(col.center().x, bars.bottom()), Align2::CENTER_BOTTOM, playstats::weekday_initial(d), strong(CAPTION), if d == today { TEXT } else { SOFT });
        match day {
            None => {
                // Not counted yet: a hollow mark, not a zero.
                let mark = Rect::from_min_max(pos2(col.left(), col.bottom() - 6.0), col.right_bottom());
                p.rect_stroke(mark, corner(3.0), Stroke::new(1.0, white(14)), egui::StrokeKind::Inside);
            }
            Some(secs) => {
                p.rect_filled(col, corner(4.0), white(5));
                let h = (col.height() * (*secs as f32 / most)).max(if *secs > 0 { 4.0 } else { 2.0 }) * grow(age, i);
                let bar = Rect::from_min_max(pos2(col.left(), col.bottom() - h), col.right_bottom());
                let tint = if d == today { accent() } else { TIDE };
                if *secs > 0 {
                    let mut m = Mesh::default();
                    let (top_c, foot_c) = (tint, fade(tint, 0.55));
                    m.colored_vertex(bar.left_top(), top_c);
                    m.colored_vertex(bar.right_top(), top_c);
                    m.colored_vertex(bar.right_bottom(), foot_c);
                    m.colored_vertex(bar.left_bottom(), foot_c);
                    m.add_triangle(0, 1, 2);
                    m.add_triangle(0, 2, 3);
                    p.add(egui::epaint::RectShape::filled(bar.expand(3.0), corner(5.0), fade(tint, 0.18)).with_blur_width(8.0));
                    p.add(Shape::mesh(m));
                } else {
                    p.rect_filled(bar, corner(1.0), white(16));
                }
            }
        }
    }
    let wx = area.right();
    if empty {
        let g = p.layout("Each day you play fills its bar here.".to_owned(), body(CAPTION), SOFT, week_w - 8.0);
        p.galley(pos2(wx - g.size().x, area.top() + 4.0), g, SOFT);
        return;
    }
    let week = tally.week(today);
    p.text(pos2(wx, area.top() + 4.0), Align2::RIGHT_TOP, "Last 7 days", strong(CAPTION), SOFT);
    let shown = (week as f64 * f64::from(count(age - 0.2))).round() as u64;
    p.text(pos2(wx, area.top() + 22.0), Align2::RIGHT_TOP, playstats::hm(shown), display(24.0), TEXT);
    if tally.young(today, offset) {
        p.text(pos2(wx, area.top() + 56.0), Align2::RIGHT_TOP, format!("Counted since {}", playstats::short_date(tally.since, offset)), body(CAPTION), SOFT);
    }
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
            Kind::Longest => Icon::Spark,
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
            let mut job = super::widgets::label_job(&f.detail, body(CAPTION), SOFT);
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
        assert!(PANEL_SHIFT[0] <= 10.0 && PANEL_SHIFT[1] <= 4.0);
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
        assert_eq!(ripple_at(0.6), None);
        assert_eq!(ripple_at(-0.1), None);
        let (reach, light) = ripple_at(0.2).expect("spreading");
        assert!(reach > 0.0 && reach < 1.0 && light > 0.0 && light < 1.0);
        // The shade covers the words whole and is gone under the panels.
        assert_eq!(shade_at(PANEL_TOP - 16.0), 1.0);
        assert_eq!(shade_at(PANEL_TOP + 30.0), 0.0);
    }

    #[test]
    fn the_buttons_offer_only_what_can_be_done() {
        let all = actions(Launch::Ready, Some(ShaderState::OutOfDate));
        assert_eq!(all, [Action::Play, Action::Prepare, Action::TestPc, Action::Safe]);
        assert_eq!(actions(Launch::Ready, Some(ShaderState::Ready)), [Action::Play, Action::TestPc, Action::Safe]);
        assert_eq!(actions(Launch::Ready, None), [Action::Play, Action::TestPc, Action::Safe]);
        assert_eq!(actions(Launch::Running, Some(ShaderState::Never)), [Action::Play]);
        assert_eq!(actions(Launch::NotReady, None), [Action::Play]);
        assert_eq!(actions(Launch::Stopped, Some(ShaderState::Never))[1], Action::Prepare);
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
