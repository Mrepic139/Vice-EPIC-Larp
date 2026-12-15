//! The welcome's window side (`crate::welcome`): a layer over the pages
//! (never over the Play bar, so Play can be pressed from the first frame)
//! that only paints. Any click, key or turn of the wheel ends it at once,
//! and the page under it is held still and out of reach (`holds_page`)
//! only until then, so a click that ends it presses nothing hidden. It
//! plays once a start, asks for frames only while it runs, and draws
//! nothing after.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, Id, Rect, emath::TSTransform, pos2, vec2};

use super::markpaint::{self, Parts};
use super::theme::*;
use super::{App, PLAY_BAR, anim, skyline, theme, widgets};
use crate::motion;
use crate::welcome::{self, Facts, Greeting, Line, Shaders, Timeline};

/// What a thread finds as the window opens: the driver, and the saves.
#[derive(Clone, Copy)]
struct Late {
    driver: Option<u64>,
    saves: usize,
}

pub struct WelcomeView {
    /// Plays this start (the switch was on as the window opened).
    on: bool,
    done: bool,
    started: bool,
    clock: f32,
    /// The preview's time to stand still at, for pictures.
    frozen: Option<f32>,
    skipped_at: Option<f32>,
    resolved: bool,
    first_start: bool,
    late: Arc<Mutex<Option<Late>>>,
    seen_kept: bool,
    /// What it says, settled once the facts are in (or it is time).
    greeting: Option<Greeting>,
    /// The longer list of what the launcher knows, for the name's tooltip.
    lines: Option<Vec<Line>>,
    /// The mark's place in the bar, as the bar last drew it.
    pub(super) slot: Option<Rect>,
    /// The Play page's skyline: the welcome opens on it and settles into it.
    pub(super) skyline: super::skyline::SkylineState,
}

impl Default for WelcomeView {
    fn default() -> Self {
        Self {
            on: false,
            done: true,
            started: false,
            clock: 0.0,
            frozen: None,
            skipped_at: None,
            resolved: false,
            first_start: false,
            late: Arc::new(Mutex::new(None)),
            seen_kept: false,
            greeting: None,
            lines: None,
            slot: None,
            skyline: super::skyline::SkylineState::default(),
        }
    }
}

impl WelcomeView {
    /// The welcome draws the mark and the name: the bar leaves them out.
    pub(super) fn owns_brand(&self, reduced: bool) -> bool {
        self.on && !self.done && !reduced && self.skipped_at.is_none()
    }

    /// It played (or plays) this start: the bar's own entrance is not wanted.
    pub(super) fn played(&self) -> bool {
        self.on
    }

    /// Still over the pages.
    pub(super) fn covering(&self) -> bool {
        self.on && !self.done
    }

    /// The page under it waits, unseen and out of reach, until the welcome
    /// lifts (or is skipped): then it comes in as the welcome leaves, and
    /// its figures count from there.
    pub(super) fn holds_page(&self) -> bool {
        self.covering() && !self.resolved
    }

    /// The lines it showed, for the name's tooltip.
    pub(super) fn summary(&self) -> Option<String> {
        let lines = self.lines.as_ref().filter(|l| self.on && !l.is_empty())?;
        let rows: Vec<String> = lines.iter().map(|l| format!("{}: {}", l.label, l.text.replace("  ·  ", ", "))).collect();
        let title = self.greeting.as_ref().map_or("Welcome", |g| g.title);
        Some(format!("{title}\n{}", rows.join("\n")))
    }
}

/// Any click, key or turn of the wheel: the welcome ends.
fn welcome_touched(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.pointer.any_pressed()
            || i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. } | egui::Event::Text(_)))
    })
}

/// The mark and the name as the bar draws them (`App::top_bar`).
const MARK: f32 = 30.0;
const NAME_GAP: f32 = 9.0;
const NAME_SIZE: f32 = 15.0;
/// The hairline under the lockup, at its widest.
const RULE_W: f32 = 132.0;
/// How far the words rise as they come in, and as they lift away.
const RISE: f32 = 10.0;
const LIFT_UP: f32 = 18.0;

impl App {
    /// At start: whether it plays, and a thread for what takes a moment to
    /// ask (the driver, the saves folder), so the window never waits.
    pub(super) fn welcome_at_start(&mut self, first_start: bool) {
        #[allow(unused_mut)]
        let mut v = WelcomeView {
            on: self.settings.welcome,
            done: !self.settings.welcome,
            first_start,
            ..WelcomeView::default()
        };
        #[cfg(feature = "preview")]
        if let Some(ms) = std::env::var("LARPCITY_PREVIEW_WELCOME").ok().and_then(|v| v.parse::<f32>().ok()) {
            v.frozen = Some(ms / 1000.0);
        }
        let slot = Arc::clone(&v.late);
        let data = crate::saves::data_dir(&self.settings.environment(&self.paths), &self.paths);
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new().name("welcome".into()).spawn(move || {
            let late = Late {
                driver: crate::gpu::driver(),
                saves: crate::saves::titles_with_saves(&data).len(),
            };
            if let Ok(mut s) = slot.lock() {
                *s = Some(late);
            }
            wake();
        });
        self.welcome = v;
    }

    /// What every frame of either welcome does first: keeps what this
    /// start saw, steps the clock and settles the words. None once it is
    /// over (nothing to draw).
    fn welcome_clock(&mut self, ctx: &egui::Context) -> Option<f32> {
        let late = self.welcome.late.lock().ok().and_then(|l| *l);
        // What this start saw, for the next one's "new since last time";
        // after the greeting is made from what the last one saw.
        if let Some(l) = late
            && !self.welcome.seen_kept
            && (self.welcome.greeting.is_some() || !self.welcome.covering())
        {
            self.welcome.seen_kept = true;
            let build = crate::update::running().map(|b| b.commit);
            let seen = welcome::seen(l.driver, build.as_deref());
            if seen != "driver=- build=-" {
                self.settings.welcome_seen = seen;
            }
        }
        if !self.welcome.covering() {
            return None;
        }
        let t = match self.welcome.frozen {
            Some(t) => t,
            None => {
                // Frames' time, a 30th of a second at most each: a slow
                // first frame (fonts) does not eat the start of it.
                if self.welcome.started {
                    self.welcome.clock += ctx.input(|i| i.unstable_dt).min(1.0 / 30.0);
                }
                self.welcome.started = true;
                self.welcome.clock
            }
        };
        // The words are settled as they are about to show: with the
        // driver if it is known by then (it is asked on a thread).
        if self.welcome.greeting.is_none() && (late.is_some() || t > 0.45) {
            let facts = self.welcome_facts(late);
            self.welcome.greeting = Some(welcome::greeting(&facts));
            self.welcome.lines = Some(welcome::lines(&facts));
        }
        Some(t)
    }

    fn welcome_facts(&self, late: Option<Late>) -> Facts {
        let s = &self.settings;
        let shaders = match self.prepcard.prep_shared().check() {
            Some(crate::prep::Check::Known { need, .. }) if need.wanted() => Shaders::NeedsPreparing,
            Some(crate::prep::Check::Known { .. }) => Shaders::Ready,
            _ => Shaders::Unknown,
        };
        Facts {
            first_start: self.welcome.first_start,
            now: crate::fmt::now(),
            last_played: s.last_played,
            play_seconds: s.play_seconds,
            sessions: s.sessions,
            card: self.card.as_ref().map(|c| super::short_card(&c.name)),
            vram_gb: self.card.as_ref().map_or(0, |c| (c.vram_mb + 512) / 1024),
            refresh_hz: self.refresh_hz,
            driver: late.and_then(|l| l.driver),
            build: crate::update::running().map(|b| b.commit),
            seen: s.welcome_seen.clone(),
            last_run: s.runs.last().map(|r| (r.report.average_fps, r.report.low1_fps)),
            game_found: self.game_ok(),
            saves: late.map(|l| l.saves),
            shaders,
        }
    }

    /// Once a frame, after the pages: the welcome over them while it runs.
    /// `glass`: the Glass look's welcome (the skyline flying into the
    /// hero); else the one drawn in the launcher's own colours.
    pub(super) fn welcome_frame(&mut self, ctx: &egui::Context, glass: bool) {
        if glass {
            self.cinema_frame(ctx);
            return;
        }
        let Some(t) = self.welcome_clock(ctx) else {
            return;
        };
        let reduced = self.settings.reduce_motion;
        let touched = welcome_touched(ctx);
        if touched && self.welcome.frozen.is_none() && self.welcome.skipped_at.is_none() {
            self.welcome.skipped_at = Some(t);
            // The page is there at once, as it is.
            self.welcome.resolved = true;
            self.page_since = anim::now(ctx);
            self.page_travel = 0.0;
        }
        let tl = Timeline { reduced };
        let mut f = tl.at(t);
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("welcome"));
        let name_layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("welcome-name"));
        let mut over = t >= tl.total();
        if let Some(at) = self.welcome.skipped_at {
            let left = 1.0 - motion::progress(t - at, motion::duration(welcome::SKIP_FADE, reduced));
            f.veil *= left;
            f.text *= left;
            f.lockup *= left;
            over |= left <= 0.0;
        }
        // The page settles in under the lift (at once with motion reduced).
        if t >= tl.resolve_at() && (!self.welcome.resolved || self.welcome.frozen.is_some()) && self.welcome.skipped_at.is_none() {
            self.welcome.resolved = true;
            self.page_since = anim::now(ctx) - f64::from(t - tl.resolve_at());
            self.page_travel = 0.0;
        }
        if over {
            self.welcome.done = true;
            ctx.set_transform_layer(name_layer, TSTransform::IDENTITY);
            ctx.request_repaint();
            return;
        }

        let screen = ctx.content_rect();
        let area = Rect::from_min_max(screen.min, pos2(screen.right(), screen.bottom() - PLAY_BAR));
        let p = ctx.layer_painter(layer).with_clip_rect(area);
        p.rect_filled(area, 0.0, BG.gamma_multiply(f.veil));

        // The lockup: the mark alone in the middle, then moving aside as
        // the name comes out from behind it, so the two end up centred.
        let s = welcome::SCALE;
        let big = MARK * s;
        let size = NAME_SIZE * s;
        let caps_w = |text: &str| {
            let g = p.layout_job(widgets::caps_job(text, display_strong(size), TEXT));
            g.size().x - (size * 0.11).max(0.8)
        };
        let (vice_w, larp_w) = (caps_w("Vice"), caps_w("Larp"));
        let name_w = NAME_GAP * s + vice_w + s + larp_w;
        let cx = area.center().x;
        let cy = (area.top() + area.height() * 0.40).round();
        let alone = cx - big / 2.0;
        let paired = cx - (big + name_w) / 2.0;
        let from = Rect::from_min_size(pos2(motion::lerp(alone, paired, f.name), cy - big / 2.0), vec2(big, big));
        let to = self.welcome.slot.unwrap_or(Rect::from_min_size(pos2(23.0, 13.0), vec2(MARK, MARK)));
        let mark = Rect::from_min_max(from.min.lerp(to.min, f.travel), from.max.lerp(to.max, f.travel));
        let ppp = ctx.pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let mark = Rect::from_min_size(pos2(snap(mark.left()), snap(mark.top())), vec2(snap(mark.width()), snap(mark.width())));
        // The tile arrives as everything does: growing into place as it
        // fades in (`motion::arrive_scale`).
        let grown = scaled(mark, motion::lerp(motion::ARRIVE_SCALE, 1.0, f.tile));
        markpaint::paint(
            &ctx.layer_painter(layer),
            grown,
            &Parts {
                tile: f.tile,
                ring: f.ring,
                sun: f.sun,
                skyline: f.skyline,
                grid: f.grid,
                palms: f.palms,
                white: f.white,
                neon: f.neon,
            },
            f.lockup,
        );

        // The name: laid out big, and brought down to the bar's size by its
        // layer, so its letters are not laid out again at every size
        // between. It comes out from behind the mark: clipped at its edge.
        if f.name > 0.0 {
            let scale = mark.width() / big;
            ctx.set_transform_layer(name_layer, TSTransform::new(vec2(mark.left(), mark.center().y), scale));
            let mut np = ctx.layer_painter(name_layer);
            np.set_clip_rect(Rect::from_min_max(pos2(big + 1.0, -1e4), pos2(1e4, 1e4)));
            let x = (MARK + NAME_GAP) * s - (1.0 - f.name) * (name_w * 0.55);
            let alpha = f.name * f.lockup;
            let vice = widgets::paint_caps(&np, pos2(x, 0.0), Align2::LEFT_CENTER, "Vice", size, TEXT.gamma_multiply(alpha));
            widgets::paint_caps(&np, pos2(vice.right() + s, 0.0), Align2::LEFT_CENTER, "Larp", size, LOGO_PINK.gamma_multiply(alpha));
        }

        // Under it: a hairline drawn out from the middle, the title, and the
        // one line, each arriving in turn and lifting away first.
        let text = f.text;
        let greeting = self.welcome.greeting.as_ref();
        if text > 0.0
            && let Some(g) = greeting
        {
            let up = f.lift * LIFT_UP;
            let base = cy + big / 2.0 + 34.0 - up;
            let half = RULE_W / 2.0 * f.rule;
            if half > 0.5 {
                p.rect_filled(
                    Rect::from_min_max(pos2(cx - half, base), pos2(cx + half, base + 1.0)),
                    0.0,
                    EDGE.gamma_multiply(text),
                );
            }
            let y = base + 22.0;
            if f.title > 0.0 {
                p.text(
                    pos2(cx, y + (1.0 - f.title) * RISE),
                    Align2::CENTER_TOP,
                    g.title,
                    display_light(30.0),
                    TEXT.gamma_multiply(f.title * text),
                );
            }
            if let Some(line) = g.line.as_deref()
                && f.line > 0.0
            {
                p.text(
                    pos2(cx, y + 44.0 + (1.0 - f.line) * RISE * 0.8),
                    Align2::CENTER_TOP,
                    line,
                    regular(15.0),
                    SOFT.gamma_multiply(f.line * text),
                );
            }
        }
        if self.welcome.frozen.is_none() {
            ctx.request_repaint();
        }
    }
}

// -------------------------------------------------------------- cinema ---

/// How high over the city the Glass welcome's camera starts, as a share of
/// the window's height.
const SKY_HIGH: f32 = 0.5;
/// How far each letter rises as it comes in, and how far its blur spreads.
const LETTER_RISE: f32 = 16.0;
const LETTER_BLUR: f32 = 6.0;

impl App {
    /// The Glass look's welcome (`welcome::Cinema`): the skyline seen from
    /// high in the sky, the camera coming down onto the city, the mark and
    /// the name, the greeting, then the scene settling into the Play page's
    /// hero. A click or a key jumps to its end: the hero, as it is.
    fn cinema_frame(&mut self, ctx: &egui::Context) {
        let Some(t) = self.welcome_clock(ctx) else {
            return;
        };
        let reduced = self.settings.reduce_motion;
        let cinema = welcome::Cinema { reduced };
        let name_layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("welcome-name"));
        let skipped = welcome_touched(ctx) && self.welcome.frozen.is_none();
        let over = skipped || t >= cinema.total();
        // The page under it comes in as the scene starts to settle.
        if (t >= cinema.resolve_at() || skipped) && (!self.welcome.resolved || self.welcome.frozen.is_some()) {
            self.welcome.resolved = true;
            // A skip shows the page whole at once; otherwise it comes in
            // under the settling scene.
            let since = if skipped { 1.0 } else { f64::from(t - cinema.resolve_at()) };
            self.page_since = anim::now(ctx) - since;
            self.page_travel = 0.0;
        }
        if over {
            self.welcome.done = true;
            if skipped {
                self.welcome.skipped_at = Some(t);
            }
            // The hero carries on from here, without a drift of its own.
            self.welcome.skyline.arrived();
            ctx.set_transform_layer(name_layer, TSTransform::IDENTITY);
            ctx.request_repaint();
            return;
        }
        let shot = cinema.at(t);
        let (title, detail) = self.hero_words();

        let screen = ctx.content_rect();
        let area = Rect::from_min_max(screen.min, pos2(screen.right(), screen.bottom() - PLAY_BAR));
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("welcome"));
        let p = ctx.layer_painter(layer).with_clip_rect(area);
        // Where it lands: the hero, if the page has one this frame; if not,
        // it fades where it is.
        let hero = self.welcome.skyline.hero_rect(ctx);
        let size = hero.map_or(vec2((area.width() - 64.0).clamp(320.0, 1060.0), skyline::HEIGHT), |r| r.size());
        // The same sky as the hero's: the time of day, and the day's rain.
        self.welcome.skyline.read_clock(ctx);
        let g = self.welcome.skyline.geometry(size, ctx.pixels_per_point());
        let cover = skyline::cover(area, size);
        let high = cover.translate(vec2(0.0, (1.0 - shot.fly) * area.height() * SKY_HIGH));
        let target = hero.unwrap_or_else(|| theme::scaled(area, 0.92));
        let settle = shot.settle;
        let pull = self.welcome.skyline.pull();
        let cam = skyline::Camera {
            frame: skyline::lerp_rect(area, target, settle),
            radius: skyline::RADIUS * settle,
            view: skyline::lerp_rect(high, target, settle),
            dolly: shot.dolly,
            pull: [pull[0] * settle, pull[1] * settle],
            lights: shot.lights,
            clock: self.welcome.skyline.clock(),
            opacity: shot.opacity * if hero.is_some() { 1.0 } else { 1.0 - settle },
        };
        skyline::SkylineState::draw(&p, &g, &mut self.welcome.skyline.intro, &cam);
        if hero.is_some() {
            skyline::caption(&p, cam.frame, &title, &detail, shot.caption * shot.opacity, self.welcome.skyline.sky());
        }

        // The lockup in the sky over the city: the mark, and the name
        // beside it, the pair in the middle.
        let s = welcome::SCALE;
        let big = MARK * s;
        let size = NAME_SIZE * s;
        let letters: Vec<(char, f32)> = "VICELARP"
            .chars()
            .map(|c| {
                let g = p.layout_job(widgets::caps_job(&c.to_string(), display_strong(size), TEXT));
                (c, g.size().x)
            })
            .collect();
        let name_w = NAME_GAP * s + letters.iter().map(|l| l.1).sum::<f32>() + s - (size * 0.11).max(0.8);
        let cx = area.center().x;
        let cy = (area.top() + area.height() * 0.24).round();
        let from = Rect::from_min_size(pos2(cx - (big + name_w) / 2.0, cy - big / 2.0), vec2(big, big));
        let to = self.welcome.slot.unwrap_or(Rect::from_min_size(pos2(23.0, 13.0), vec2(MARK, MARK)));
        let mark = Rect::from_min_max(from.min.lerp(to.min, shot.travel), from.max.lerp(to.max, shot.travel));
        let ppp = ctx.pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let mark = Rect::from_min_size(pos2(snap(mark.left()), snap(mark.top())), vec2(snap(mark.width()), snap(mark.width())));
        let grown = scaled(mark, motion::arrive_scale(shot.tile.min(1.0)));
        let lp = ctx.layer_painter(layer);
        markpaint::paint(
            &lp,
            grown,
            &Parts {
                tile: shot.tile,
                ring: shot.ring,
                sun: shot.sun,
                skyline: shot.skyline,
                grid: shot.grid,
                palms: shot.palms,
                white: shot.white,
                neon: shot.neon,
            },
            shot.opacity,
        );
        markpaint::paint_shine(&lp, grown, shot.shine, shot.opacity);

        // The name, laid out big and brought to the bar's size by its layer;
        // each letter rises in turn, from soft to sharp.
        let scale = mark.width() / big;
        ctx.set_transform_layer(name_layer, TSTransform::new(vec2(mark.left(), mark.center().y), scale));
        let mut np = ctx.layer_painter(name_layer);
        np.set_clip_rect(Rect::from_min_max(pos2(-1e4, -1e4), pos2(1e4, 1e4)));
        let mut x = (MARK + NAME_GAP) * s;
        for (i, &(c, w)) in letters.iter().enumerate() {
            if i == 4 {
                x += s;
            }
            let a = shot.letters[i].clamp(0.0, 1.0) * shot.opacity;
            if a > 0.0 {
                let colour = if i < 4 { TEXT } else { LOGO_PINK };
                let rise = (1.0 - shot.letters[i]) * LETTER_RISE;
                let letter = c.to_string();
                let blur = (1.0 - shot.letters[i].min(1.0)) * LETTER_BLUR;
                if blur > 0.2 {
                    for dx in [-blur, blur] {
                        widgets::paint_caps(&np, pos2(x + dx, rise), Align2::LEFT_CENTER, &letter, size, colour.gamma_multiply(a * 0.3));
                    }
                }
                widgets::paint_caps(&np, pos2(x, rise), Align2::LEFT_CENTER, &letter, size, colour.gamma_multiply(a));
            }
            x += w;
        }

        // Under it the greeting: "Welcome back" and the one thing it knows.
        let text = shot.text * shot.opacity;
        if text > 0.0
            && let Some(g) = self.welcome.greeting.as_ref()
        {
            let y = cy + big / 2.0 + 40.0;
            if shot.title > 0.0 {
                p.text(
                    pos2(cx, y + (1.0 - shot.title) * RISE),
                    Align2::CENTER_TOP,
                    g.title,
                    display_light(30.0),
                    TEXT.gamma_multiply(shot.title.min(1.0) * text),
                );
            }
            if let Some(line) = g.line.as_deref()
                && shot.line > 0.0
            {
                p.text(
                    pos2(cx, y + 44.0 + (1.0 - shot.line) * RISE * 0.8),
                    Align2::CENTER_TOP,
                    line,
                    regular(15.0),
                    SOFT.gamma_multiply(shot.line.min(1.0) * text),
                );
            }
        }
        if self.welcome.frozen.is_none() {
            ctx.request_repaint();
        }
    }
}
