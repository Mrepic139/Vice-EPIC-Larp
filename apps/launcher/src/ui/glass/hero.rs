//! The Play page's hero in Glass: the skyline (`ui::skyline`), still
//! unless the window is in use, with the game's state over it (drawn by
//! `play::glass_hero`) and the buttons that start it: Play, large, with
//! Resume and Prepare shaders beside it when they apply and Safe mode,
//! quiet, last; Stop while the game runs. The Play page has no bar at its
//! foot, so these are its starts. The runs and the PC test are on the Runs
//! page.
//!
//! The words over the scene keep 4.5:1 against the brightest the scene can
//! be under them, and the buttons' words on their glass (the tests below).

use eframe::egui::{self, Color32, Id, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::super::widgets::{self as classic, Icon, Launch};
use super::super::{App, anim};
use super::tokens::*;
use super::{fx, touch};
use crate::playstats::ShaderState;
use crate::run::Phase;

/// The hero's height on the Play page: the skyline's own.
pub const HEIGHT: f32 = super::super::skyline::HEIGHT;

/// The space around the buttons.
const PAD: f32 = 24.0;
/// How far down the words' shade stays whole (and 16 points past it).
pub const WORDS_BOTTOM: f32 = 132.0;
/// A button's height: Play's, the page's main action, larger.
fn button_h(primary: bool) -> f32 {
    if primary { 52.0 } else { 40.0 }
}

/// A button's words' size.
fn button_font(primary: bool) -> f32 {
    if primary { 17.0 } else { 14.5 }
}

/// Secondary words over the scene: lighter than the page's, as the shade
/// under them is darker.
pub const SOFT: Color32 = Color32::from_rgb(0xCB, 0xC6, 0xDD);
/// The shade under the words at the hero's top: its darkest.
pub const TOP_SHADE: f32 = 0.62;
/// The buttons' glass under their words.
pub const BUTTON_ALPHA: f32 = 0.72;
/// The past-the-screen note's glass, and its quiet ink.
pub const NOTE_ALPHA: f32 = 0.8;
pub const NOTE_INK: Color32 = SOFT;

// --------------------------------------------------------------- glass ---

fn panel_fill(a: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        (f32::from(BAY_NIGHT.r()) * a).round() as u8,
        (f32::from(BAY_NIGHT.g()) * a).round() as u8,
        (f32::from(BAY_NIGHT.b()) * a).round() as u8,
        (255.0 * a).round() as u8,
    )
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

/// The shade under the words at the hero's top left: dark under them,
/// clear to the right.
fn top_shade(p: &egui::Painter, rect: Rect, warp: super::super::skyline::tilt::Warp, words_right: f32) {
    let area = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + WORDS_BOTTOM + 24.0));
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
/// the words, gone 40 points past them.
pub fn shade_at(y: f32) -> f32 {
    if y <= WORDS_BOTTOM - 16.0 {
        1.0
    } else {
        (1.0 - (y - (WORDS_BOTTOM - 16.0)) / 40.0).clamp(0.0, 1.0)
    }
}

// --------------------------------------------------------------- buttons ---

/// A button of the hero, lit as every Glass control is (`fx`): glass (or
/// Sodium for the primary) that lifts under the pointer and sinks when
/// pressed.
#[allow(clippy::too_many_arguments)]
fn hero_button(ui: &mut Ui, id: Id, rect: Rect, icon: Option<Icon>, text: &str, keys: Option<&str>, primary: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let t = touch::touch(ui, &response, enabled, 1.0);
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
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let font = strong(button_font(primary));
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
fn button_w(ui: &Ui, text: &str, icon: bool, keys: Option<&str>, primary: bool) -> f32 {
    let p = ui.painter();
    let g = p.layout_no_wrap(text.to_owned(), strong(button_font(primary)), TEXT);
    let k = keys.map_or(0.0, |k| p.layout_no_wrap(k.to_owned(), strong(CAPTION), TEXT).size().x + 10.0);
    let w = g.size().x + if icon { 22.0 } else { 0.0 } + k + 40.0;
    if primary { w.max(188.0) } else { w }
}

/// What the hero's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Resume,
    Prepare,
    Safe,
    Stop,
    Cancel,
}

/// The buttons the hero shows: Stop alone while the game runs; else Play,
/// with Cancel while it starts. Once a start can be made: Resume when
/// GG Extras has kept a spot (`resume`), Prepare shaders when the shaders
/// need it, and Safe mode last.
pub fn actions(launch: Launch, shaders: Option<ShaderState>, resume: bool) -> Vec<Action> {
    match launch {
        Launch::Running => return vec![Action::Stop],
        Launch::Launching => return vec![Action::Play, Action::Cancel],
        Launch::NotReady => return vec![Action::Play],
        Launch::Ready | Launch::Stopped => {}
    }
    let mut out = vec![Action::Play];
    if resume {
        out.push(Action::Resume);
    }
    if shaders.is_some_and(ShaderState::wants_prep) {
        out.push(Action::Prepare);
    }
    out.push(Action::Safe);
    out
}

/// How a start stands now, for the buttons.
pub fn launch_of(phase: &Phase, ready: bool) -> Launch {
    match phase {
        Phase::Running { .. } => Launch::Running,
        Phase::Preparing => Launch::Launching,
        Phase::Ended { .. } if ready => Launch::Stopped,
        _ if ready => Launch::Ready,
        _ => Launch::NotReady,
    }
}

/// A button's words, icon, key, whether it is primary and can be pressed,
/// and its hover.
pub struct Look {
    pub icon: Icon,
    pub text: &'static str,
    pub keys: Option<String>,
    pub primary: bool,
    pub enabled: bool,
    pub tip: String,
}

// ------------------------------------------------------------------ page ---

/// When GG Extras last kept a spot, read once as the page appears.
#[derive(Clone)]
struct Seen {
    since: f64,
    kept: Option<u64>,
}

impl App {
    /// The hero's buttons as they are now, in order (both looks).
    pub(in crate::ui) fn hero_buttons(&mut self, ctx: &egui::Context) -> Vec<(Action, Look)> {
        let id = Id::unique("g-hero");
        let since = anim::shown_since(ctx, id);
        let phase = self.game.phase();
        // Read once as the page appears, never while the game runs.
        let seen: Option<Seen> = ctx.data(|d| d.get_temp(id.with("seen")));
        let kept = match seen {
            Some(s) if s.since == since || phase.busy() => s.kept,
            _ => {
                let kept = crate::quickresume::last_saved();
                ctx.data_mut(|d| d.insert_temp(id.with("seen"), Seen { since, kept }));
                kept
            }
        };
        let resume = kept.filter(|_| self.gg_extras_on());
        let shaders = ShaderState::of(&self.shader_state());
        let launch = launch_of(&phase, self.ready());
        let now = crate::fmt::now();
        actions(launch, shaders, resume.is_some())
            .into_iter()
            .map(|a| {
                let look = match a {
                    Action::Play => {
                        let (text, live) = match launch {
                            Launch::Ready => ("Play", true),
                            Launch::Stopped => ("Play again", true),
                            Launch::Running => ("Running", false),
                            Launch::Launching => ("Starting", false),
                            Launch::NotReady => ("Play", false),
                        };
                        let tip = if live {
                            "Start the game  (F5 or Ctrl+Enter)"
                        } else if launch == Launch::NotReady {
                            "See the Ready list below first"
                        } else {
                            "The game is starting"
                        };
                        Look { icon: Icon::Play, text, keys: live.then(|| "F5".to_owned()), primary: true, enabled: live, tip: tip.to_owned() }
                    }
                    Action::Stop => Look {
                        icon: Icon::Stop,
                        text: "Stop",
                        keys: match &phase {
                            Phase::Running { since, .. } => Some(classic::run_clock(since.elapsed().as_secs())),
                            _ => None,
                        },
                        primary: false,
                        enabled: true,
                        tip: "Close the game now: it does not save first".to_owned(),
                    },
                    Action::Cancel => Look {
                        icon: Icon::Cross,
                        text: "Cancel",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: "Stop starting the game".to_owned(),
                    },
                    Action::Safe => Look {
                        icon: Icon::Shield,
                        text: "Safe mode",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: "Start once with every mod off and plain graphics. Nothing is saved: the next Play is a normal one.".to_owned(),
                    },
                    Action::Resume => Look {
                        icon: Icon::Clock,
                        text: "Resume",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: format!(
                            "Start and offer the spot GG Extras kept {}: in free roam it asks first (F9, Teleport).",
                            crate::fmt::ago(resume.unwrap_or(now), now)
                        ),
                    },
                    Action::Prepare => Look {
                        icon: Icon::Bolt,
                        text: "Prepare shaders",
                        keys: None,
                        primary: false,
                        enabled: self.prep_blocked().is_none(),
                        tip: "Prepare them for this build and driver now, so play does not stutter".to_owned(),
                    },
                };
                (a, look)
            })
            .collect()
    }

    /// Does what a hero button says.
    pub(in crate::ui) fn hero_act(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::Play => self.start_game(ctx),
            Action::Resume => self.launch_resume(ctx),
            Action::Prepare => self.prep_now(ctx),
            Action::Safe => self.launch_safe(ctx),
            Action::Stop | Action::Cancel => self.game.stop(),
        }
    }

    /// The hero in Glass: the skyline and, at its foot, the buttons. Gives
    /// its rect; the words over it are `play::glass_hero`'s.
    pub(in crate::ui) fn hero_dashboard(&mut self, ui: &mut Ui, title: &str, detail: &str) -> Rect {
        #[cfg(feature = "preview")]
        let started = std::time::Instant::now();
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
        let reduced = self.settings.reduce_motion;
        super::super::skyline::hero(ui, rect, &mut self.welcome.skyline, reduced);
        let ctx = ui.ctx().clone();
        // Under the welcome the page is held unseen.
        if !ui.is_visible() || !ui.is_rect_visible(rect) {
            return rect;
        }
        let p = ui.painter().clone();
        let bar = self.moving_percent().is_some() || (self.detect_busy() && !self.game_ok());
        let warp = self.welcome.skyline.warp();
        top_shade(&p, rect, warp, words_right(ui, rect, title, detail, bar));

        let id = Id::unique("g-hero");
        let mut x = rect.left() + 28.0;
        let bottom = rect.bottom() - PAD;
        let mut act = None;
        for (a, look) in self.hero_buttons(&ctx) {
            let bw = button_w(ui, look.text, true, look.keys.as_deref(), look.primary);
            if x + bw > rect.right() - PAD {
                break;
            }
            let h = button_h(look.primary);
            let r = Rect::from_min_size(pos2(x, bottom - h), vec2(bw, h));
            let response = hero_button(ui, id.with(("button", a as usize)), r, Some(look.icon), look.text, look.keys.as_deref(), look.primary, look.enabled);
            if response.on_hover_text(look.tip).clicked() {
                act = Some(a);
            }
            x += bw + 10.0;
        }
        if let Some(a) = act {
            self.hero_act(&ctx, a);
        }
        // PREVIEW ONLY: what the whole hero (scene and buttons) took this
        // frame, with `LARPCITY_PREVIEW_FRAMES`.
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_FRAMES").is_some() {
            eprintln!("hero {:.3} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        rect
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
    fn the_buttons_words_read_on_their_glass() {
        // Whatever is behind (white, the most the scene's light can add up
        // to), the buttons' words on their glass, lit by hover (16% white).
        let white = [255.0; 3];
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
                while y <= WORDS_BOTTOM - 16.0 {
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
    fn the_shade_covers_the_words_and_keeps_to_the_corners() {
        assert_eq!(shade_at(WORDS_BOTTOM - 16.0), 1.0);
        assert_eq!(shade_at(WORDS_BOTTOM + 30.0), 0.0);
        // The words and the buttons both fit: the shade is gone before the
        // buttons' row.
        assert!(WORDS_BOTTOM + 24.0 < HEIGHT - PAD - button_h(true), "{HEIGHT}");
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 260.0));
        let m = rounded_grid(r, 16.0, 8, &|_| Color32::WHITE);
        assert!(m.is_valid());
        assert!(r.expand(0.01).contains_rect(m.calc_bounds()));
    }

    #[test]
    fn the_buttons_offer_only_what_can_be_done() {
        // Play, Resume and Prepare shaders, then Safe mode, quiet, last:
        // with no bar on the Play page, the hero has the page's starts.
        let all = actions(Launch::Ready, Some(ShaderState::OutOfDate), true);
        assert_eq!(all, [Action::Play, Action::Resume, Action::Prepare, Action::Safe]);
        assert_eq!(actions(Launch::Ready, Some(ShaderState::Ready), false), [Action::Play, Action::Safe]);
        assert_eq!(actions(Launch::Ready, None, false), [Action::Play, Action::Safe]);
        // While the game runs: Stop only; no second start, no Resume.
        assert_eq!(actions(Launch::Running, Some(ShaderState::Never), true), [Action::Stop]);
        // While it starts: its state, and a way to call it off.
        assert_eq!(actions(Launch::Launching, None, true), [Action::Play, Action::Cancel]);
        assert_eq!(actions(Launch::NotReady, None, true), [Action::Play]);
        assert_eq!(actions(Launch::Stopped, Some(ShaderState::Never), false), [Action::Play, Action::Prepare, Action::Safe]);
        assert_eq!(actions(Launch::Stopped, None, true)[1], Action::Resume);
        assert_eq!(launch_of(&Phase::Preparing, true), Launch::Launching);
        assert_eq!(launch_of(&Phase::Idle, false), Launch::NotReady);
        assert_eq!(launch_of(&Phase::Failed("x".into()), true), Launch::Ready);
    }

    #[test]
    fn play_is_the_largest_button_on_the_page() {
        // Taller than the others and than the bar's (40), its words larger.
        assert!(button_h(true) >= 52.0 && button_h(false) < button_h(true));
        assert!(button_font(true) > button_font(false));
        assert!(WORDS_BOTTOM + 24.0 < HEIGHT - PAD - button_h(true), "the words' shade ends above it");
    }

    #[test]
    fn the_past_the_screen_note_reads_on_its_own_ground() {
        // Its glass over the brightest the scene can be (white), in the
        // quiet ink: no amber over the trees.
        let ground = over([255.0; 3], rgb(BAY_NIGHT), NOTE_ALPHA);
        let k = contrast(rgb(SOFT), ground);
        assert!(k >= 4.5, "{k:.2}");
        assert_eq!(NOTE_INK, SOFT);
    }
}
