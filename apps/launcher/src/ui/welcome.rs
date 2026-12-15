//! The welcome's window side (`crate::welcome`): a layer over the pages
//! (never over the Play bar, so Play can be pressed from the first frame)
//! that only paints. Any click, key or turn of the wheel ends it at once,
//! and the page under it is held still and out of reach (`holds_page`)
//! only until then, so a click that ends it presses nothing hidden. It
//! plays once a start, asks for frames only while it runs, and draws
//! nothing after.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, Id, Rect, Vec2, emath::TSTransform, pos2, vec2};

use super::markpaint::{self, Parts};
use super::theme::*;
use super::glass::fx;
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
    /// Glass's reel: what it says this start, and where its tip is drawn
    /// (a press there goes where the tip shows).
    words: Option<Words>,
    tip_rect: Option<Rect>,
    /// The tip kept in the sidebar after the reel, on the page the reel
    /// left open; `None` once it is followed, closed or that page left.
    tip_page: Option<super::Page>,
    tip_kept: bool,
    /// The newest "What's new" entry not seen yet, as this start found it.
    news: Option<String>,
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
            words: None,
            tip_rect: None,
            tip_page: None,
            tip_kept: true,
            news: None,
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
        // What this build brings that was not seen yet (the card shows it
        // after the welcome; the reel names it).
        let entries = crate::whatsnew::parse(crate::whatsnew::BUILT_IN);
        if crate::whatsnew::at_start(&entries, &self.settings.whats_new_seen, first_start) == crate::whatsnew::Show::WhatsNew {
            v.news = crate::whatsnew::newer_than(&entries, &self.settings.whats_new_seen).first().map(|e| e.title.clone());
        }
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
            utc_offset: crate::played::utc_offset(),
            played: (!s.runs.is_empty()).then(|| {
                let runs: Vec<(u64, u64)> = s.runs.iter().map(|r| (r.ended, r.seconds)).collect();
                crate::played::played(&runs, crate::fmt::now(), crate::played::utc_offset())
            }),
            last_session: s.runs.last().map_or(0, |r| r.seconds),
            previous_run: s.runs.len().checked_sub(2).map(|i| s.runs[i].report.average_fps),
            ready: self.ready(),
            news: self.welcome.news.clone(),
            // The newest normal run as Autopilot for mods kept it: a crash
            // only when it is the last session counted.
            crashed: s.mod_runs.last().filter(|r| r.crashed && r.number == s.sessions).map(|r| r.seconds),
        }
    }

    /// Once a frame, after the pages: the welcome over them while it runs.
    /// `glass`: the Glass look's welcome (the skyline flying into the
    /// hero); else the one drawn in the launcher's own colours.
    pub(super) fn welcome_frame(&mut self, ctx: &egui::Context, glass: bool) {
        if glass {
            self.reel_frame(ctx);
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

// ---------------------------------------------------------------- reel ---

/// How high over the city the reel's camera starts, as a share of the
/// window's height.
const SKY_HIGH: f32 = 0.5;

/// How many light streaks run in at the start.
const STREAKS: usize = 10;
/// The name's size and its gap from the mark, of the mark's size: the
/// sidebar's (17 pt and 10 pt beside a 30 pt mark), so the pair lands
/// there as one.
const NAME_OF_MARK: f32 = 17.0 / 30.0;
const GAP_OF_MARK: f32 = 10.0 / 30.0;
/// The name's letters, and the colours "Larp" runs through (neon into
/// the sun's orange), as the sidebar has it at rest: "Vice" in text,
/// "Larp" in neon.
const NAME: &str = "ViceLarp";
/// How far behind each ghost of a rising letter is (seconds), and how
/// strong it is.
const TRAIL: [(f32, f32); 2] = [(0.028, 0.3), (0.056, 0.14)];
/// The light passing over the name: its strips and its half-width (of the
/// name's size).
const GLINT_STRIPS: usize = 9;
const GLINT_HALF: f32 = 0.85;

/// What the reel says this start, settled once.
#[derive(Clone, Debug)]
pub(super) struct Words {
    said: welcome::greetings::Said,
    tip: &'static welcome::tips::Tip,
    /// The status chip: its words and its dot.
    status: (String, egui::Color32),
    /// Up to two chips beside it.
    chips: Vec<(String, egui::Color32)>,
}

/// The colour of the `i`th letter of [`NAME`] at rest in the reel, and as
/// the sidebar has it (`landed` 1).
fn letter_colour(i: usize, landed: f32) -> egui::Color32 {
    use super::glass::tokens::{NEON, SODIUM, TEXT, mix};
    if i < 4 {
        return TEXT;
    }
    let run = mix(NEON, SODIUM, (i - 4) as f32 / 3.0 * 0.62);
    mix(run, NEON, landed)
}

/// The mark's mesh turned in depth: `tilt` 1 is tipped back and turned
/// aside, 0 flat; `scale` about its middle.
fn turned(mut mesh: egui::Mesh, centre: egui::Pos2, size: f32, tilt: f32, scale: f32) -> egui::Mesh {
    let (ax, ay, az) = (tilt * 1.05, tilt * -0.55, tilt * -0.3);
    let (sx, cx) = ax.sin_cos();
    let (sy, cy) = ay.sin_cos();
    let (sz, cz) = az.sin_cos();
    let focal = size * 2.6;
    for v in &mut mesh.vertices {
        let d = v.pos - centre;
        // In the plane, then tipped back about x, then turned about y.
        let (x, y) = (d.x * cz - d.y * sz, d.x * sz + d.y * cz);
        let (y, z) = (y * cx, y * sx);
        let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
        let k = focal / (focal + z).max(focal * 0.2);
        v.pos = centre + vec2(x, y) * k * scale;
    }
    mesh
}

/// A soft light: a rounded rect blurred to a glow.
fn glow(p: &egui::Painter, rect: Rect, colour: egui::Color32, blur: f32) {
    if colour.a() == 0 {
        return;
    }
    let r = (rect.width().min(rect.height()) / 2.0).min(255.0);
    p.add(egui::Shape::Rect(
        egui::epaint::RectShape::filled(rect, super::glass::tokens::corner(r), colour).with_blur_width(blur),
    ));
}

/// A lens's line of light through `centre`: `half` long each way and
/// `thick` high, white in the middle and Neon toward its clear ends,
/// `strength` 0 to 1.
fn flare_line(p: &egui::Painter, centre: egui::Pos2, half: f32, thick: f32, strength: f32) {
    use super::glass::tokens::{NEON, fade, mix};
    if strength <= 0.01 || half < 1.0 {
        return;
    }
    let core = fade(egui::Color32::WHITE, 0.9 * strength);
    let tint = fade(mix(NEON, egui::Color32::WHITE, 0.35), 0.5 * strength);
    let mut m = egui::Mesh::default();
    // Along it: clear, Neon, white, Neon, clear; thinner toward the ends.
    let stops = [(-1.0, 0.0, egui::Color32::TRANSPARENT), (-0.45, 0.55, tint), (0.0, 1.0, core), (0.45, 0.55, tint), (1.0, 0.0, egui::Color32::TRANSPARENT)];
    for (x, h, c) in stops {
        m.colored_vertex(centre + vec2(x * half, -thick * (0.25 + h)), c);
        m.colored_vertex(centre + vec2(x * half, thick * (0.25 + h)), c);
    }
    for i in 0..4u32 {
        let k = i * 2;
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(egui::Shape::mesh(m));
    glow(p, Rect::from_center_size(centre, vec2(half * 1.1, thick * 6.0)), fade(NEON, 0.22 * strength), thick * 10.0);
}

/// The streaks of light running in to `centre` from far out, `t` 0 to 1.
fn streaks(p: &egui::Painter, centre: egui::Pos2, far: f32, near: f32, t: f32, opacity: f32) {
    use super::glass::tokens::{NEON, SODIUM, TIDE};
    let violet = egui::Color32::from_rgb(0x8C, 0x2B, 0xFF);
    let colours = [NEON, violet, SODIUM, NEON, violet, TIDE];
    let mut mesh = egui::Mesh::default();
    for i in 0..STREAKS {
        let delay = (i % 5) as f32 * 0.07;
        let u = ((t - delay) / (1.0 - 0.28)).clamp(0.0, 1.0);
        if u <= 0.0 || u >= 1.0 {
            continue;
        }
        let a = i as f32 * 2.399_963 + 0.4;
        let dir = vec2(a.cos(), a.sin());
        let reach = far * (0.82 + 0.18 * ((i * 7) % 5) as f32 / 4.0);
        let head = motion::lerp(reach, near, motion::ease_in(u));
        let tail = head + reach * 0.32 * (1.0 - 0.55 * u);
        let side = vec2(-dir.y, dir.x) * (0.8 + (i % 3) as f32 * 0.35);
        let alpha = (std::f32::consts::PI * u).sin() * opacity;
        let c = colours[i % colours.len()].gamma_multiply(alpha);
        let base = mesh.vertices.len() as u32;
        let (h, tl) = (centre + dir * head, centre + dir * tail);
        mesh.colored_vertex(h + side, c);
        mesh.colored_vertex(h - side, c);
        mesh.colored_vertex(tl - side * 0.2, egui::Color32::TRANSPARENT);
        mesh.colored_vertex(tl + side * 0.2, egui::Color32::TRANSPARENT);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    if !mesh.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }
}

/// A chip of the reel: a dot and its words, on glass; its rect.
fn reel_chip(p: &egui::Painter, left: egui::Pos2, text: &str, dot: egui::Color32, alpha: f32) -> Rect {
    use super::glass::tokens::{TEXT_2, body, corner, fade, white};
    let g = p.layout_no_wrap(text.to_owned(), body(13.0), fade(TEXT_2, alpha));
    let rect = Rect::from_min_size(left, vec2(g.size().x + 34.0, 28.0));
    p.rect(rect, corner(14.0), fade(white(7), alpha), egui::Stroke::new(1.0, fade(white(11), alpha)), egui::StrokeKind::Inside);
    p.circle_filled(pos2(rect.left() + 14.0, rect.center().y), 3.5, fade(dot, alpha));
    p.galley(pos2(rect.left() + 24.0, rect.center().y - g.size().y / 2.0), g, fade(TEXT_2, alpha));
    rect
}

impl App {
    /// The words of this start's reel: a greeting, a tip and the chips,
    /// picked from what the launcher knows and kept as shown
    /// (`welcome_recent`).
    fn reel_words(&mut self, late: Option<Late>) -> Words {
        use super::glass::tokens::{ALERT, NEON, SIGNAL, SODIUM};
        let facts = self.welcome_facts(late);
        let mut recent = welcome::Recent::parse(&self.settings.welcome_recent);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        #[allow(unused_mut)]
        let mut seed = welcome::seed(now.as_secs(), now.subsec_nanos());
        #[cfg(feature = "preview")]
        if let Some(s) = std::env::var("LARPCITY_PREVIEW_WELCOME_SEED").ok().and_then(|v| v.parse::<u64>().ok()) {
            seed = welcome::seed(s, 0);
        }
        let said = welcome::greetings::pick(&facts, &recent.lines, seed);
        let tip_facts = welcome::tips::TipFacts {
            mod_menu: self.settings.mod_menu,
            radeon: facts.card.as_deref().is_some_and(|c| c.contains("Radeon")),
            rdna4: self.card.as_ref().and_then(crate::gpu::Card::amd_generation) == Some("RDNA 4"),
            runs: self.settings.runs.len(),
            backups: self.settings.backup_saves,
        };
        let tip = welcome::tips::pick(&tip_facts, &recent.tips, seed.rotate_left(17));
        recent.note(Some(said.id), Some(tip.id));
        self.settings.welcome_recent = recent.value();
        // The card once: not in the chip when the greeting names it.
        let card = facts.card.clone().filter(|_| !said.id.starts_with("card-")).map(|c| match facts.refresh_hz {
            Some(hz) => format!("{c}  ·  {hz} Hz"),
            None => c,
        });
        let status = match (facts.ready, facts.shaders, card) {
            (false, ..) => ("Not ready yet: see Play".to_owned(), ALERT),
            (true, Shaders::NeedsPreparing, _) => ("Shaders need preparing".to_owned(), SODIUM),
            (true, _, Some(card)) => (format!("Ready  ·  {card}"), SIGNAL),
            (true, _, None) => ("Ready".to_owned(), SIGNAL),
        };
        let mut chips = Vec::new();
        if facts.news.is_some() && !said.id.starts_with("new-") {
            chips.push(("New in this build".to_owned(), NEON));
        }
        if let Some(p) = facts.played.filter(|p| p.streak >= 2)
            && !said.id.starts_with("streak")
        {
            let to = if p.streak_today { "" } else { " up to yesterday" };
            chips.push((format!("{} days in a row{to}", p.streak), SODIUM));
        }
        Words { said, tip, status, chips }
    }

    /// Where a tip's "Show me" goes: the page, and the row lit on it.
    fn reel_show(&mut self, ctx: &egui::Context, show: welcome::tips::Show) {
        use super::cmdpal::Target;
        use welcome::tips::Show;
        match show {
            Show::Page(key) => self.palette_run(ctx, Target::Page(super::qol::page_of_key(key))),
            Show::Row(key, title) => self.palette_run(ctx, Target::Row(super::qol::page_of_key(key), title.to_owned())),
            Show::Shortcuts => self.qol.pal.shortcuts = true,
        }
    }

    /// The reel's tip, kept in the sidebar's free `room` once the reel is
    /// over, so it can be read: "Tip", its words, "Show me" (the whole card
    /// goes there) and a close button. Gone once followed, closed or the
    /// page is left; not drawn when the room is too small for it.
    pub(super) fn sidebar_tip(&mut self, ui: &mut egui::Ui, room: Rect) {
        use super::glass::tokens::{CAPTION, FOOTNOTE, NEON, R_CONTROL, TEXT, TEXT_2, TEXT_3, TIDE, body, corner, fade, strong, white};
        let ctx = ui.ctx().clone();
        let Some(tip) = self.welcome.words.as_ref().map(|w| w.tip) else { return };
        if !self.welcome.tip_kept {
            return;
        }
        let shown = ctx.animate_bool_with_time(Id::unique("welcome-tip-kept"), self.welcome.done, if anim::reduced(&ctx) { 0.0 } else { 0.3 });
        if !self.welcome.done {
            return;
        }
        let page = *self.welcome.tip_page.get_or_insert(self.page);
        if page != self.page {
            self.welcome.tip_kept = false;
            return;
        }
        let pad = 12.0;
        let width = room.width();
        let p = ui.painter();
        let words = p.layout(tip.text.to_owned(), body(FOOTNOTE), fade(TEXT_2, shown), width - 2.0 * pad);
        let show = tip.show.map(|_| p.layout_no_wrap("Show me".to_owned(), strong(FOOTNOTE), fade(TIDE, shown)));
        let head = 20.0;
        let height = pad + head + 8.0 + words.size().y + show.as_ref().map_or(0.0, |g| 8.0 + g.size().y) + pad;
        if height > room.height() || shown <= 0.0 {
            return;
        }
        let card = Rect::from_min_size(pos2(room.left(), room.bottom() - height), vec2(width, height));
        let close = Rect::from_center_size(pos2(card.right() - pad - 6.0, card.top() + pad + head / 2.0), vec2(22.0, 22.0));
        let whole = ui.interact(card, Id::unique("welcome-tip-card"), if tip.show.is_some() { egui::Sense::click() } else { egui::Sense::hover() });
        let shut = ui.interact(close, Id::unique("welcome-tip-close"), egui::Sense::click()).on_hover_text("Close the tip");
        let hot = whole.hovered() && !shut.hovered() && tip.show.is_some();
        p.rect_filled(card, corner(R_CONTROL + 2.0), fade(white(if hot { 9 } else { 6 }), shown));
        p.rect_stroke(card, corner(R_CONTROL + 2.0), egui::Stroke::new(1.0, fade(white(8), shown)), egui::StrokeKind::Inside);
        let chip_g = p.layout_no_wrap("Tip".to_owned(), strong(CAPTION), fade(NEON, shown));
        let chip = Rect::from_min_size(pos2(card.left() + pad, card.top() + pad), vec2(chip_g.size().x + 14.0, head));
        p.rect_filled(chip, corner(head / 2.0), fade(NEON, 0.16 * shown));
        p.galley(pos2(chip.left() + 7.0, chip.center().y - chip_g.size().y / 2.0), chip_g, fade(NEON, shown));
        let ink = fade(if shut.hovered() { TEXT } else { TEXT_3 }, shown);
        let (c, r) = (close.center(), 3.5);
        p.line_segment([c + vec2(-r, -r), c + vec2(r, r)], egui::Stroke::new(1.4, ink));
        p.line_segment([c + vec2(-r, r), c + vec2(r, -r)], egui::Stroke::new(1.4, ink));
        let wy = chip.bottom() + 8.0;
        let words_h = words.size().y;
        p.galley(pos2(card.left() + pad, wy), words, fade(TEXT_2, shown));
        if let Some(g) = show {
            let at = pos2(card.left() + pad, wy + words_h + 8.0);
            let (gw, gh) = (g.size().x, g.size().y);
            p.galley(at, g, fade(TIDE, shown));
            let c = pos2(at.x + gw + 8.0, at.y + gh / 2.0);
            let s = egui::Stroke::new(1.5, fade(TIDE, shown));
            p.line_segment([c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0)], s);
            p.line_segment([c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)], s);
        }
        if shut.clicked() {
            self.welcome.tip_kept = false;
        } else if hot {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if whole.clicked()
                && let Some(to) = tip.show
            {
                self.welcome.tip_kept = false;
                self.reel_show(&ctx, to);
            }
        }
    }

    /// The Glass look's welcome (`welcome::Reel`): a launch reel over the
    /// night that settles into the Play page's hero, the mark and the name
    /// going to their place in the sidebar. A click or a key jumps to its
    /// end (a click on the tip goes where the tip shows).
    fn reel_frame(&mut self, ctx: &egui::Context) {
        use super::glass::tokens::{self as tk, BAY_NIGHT, NEON, TEXT, TEXT_2, TIDE, fade};
        let Some(t) = self.welcome_clock(ctx) else {
            return;
        };
        let pace = if self.settings.reduce_motion {
            welcome::Pace::Still
        } else if self.settings.welcome_short {
            welcome::Pace::Short
        } else {
            welcome::Pace::Full
        };
        let reel = welcome::Reel { pace };
        if self.welcome.words.is_none() && self.welcome.greeting.is_some() {
            let late = self.welcome.late.lock().ok().and_then(|l| *l);
            self.welcome.words = Some(self.reel_words(late));
        }
        let name_layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("welcome-name"));
        let touched = welcome_touched(ctx) && self.welcome.frozen.is_none();
        let skipped = touched || !reel.playing(t);
        // A press on the tip: where it shows, as the reel ends.
        let on_tip = ctx.input(|i| i.pointer.press_origin()).zip(self.welcome.tip_rect).is_some_and(|(at, r)| r.contains(at));
        let go = (touched && on_tip).then(|| self.welcome.words.as_ref().and_then(|w| w.tip.show)).flatten();
        // The page under it comes in as the scene starts to settle.
        if (t >= reel.resolve_at() || skipped) && (!self.welcome.resolved || self.welcome.frozen.is_some()) {
            self.welcome.resolved = true;
            let since = if touched { 1.0 } else { f64::from(t - reel.resolve_at()) };
            self.page_since = anim::now(ctx) - since;
            self.page_travel = 0.0;
        }
        if skipped {
            self.welcome.done = true;
            if touched {
                self.welcome.skipped_at = Some(t);
            }
            self.welcome.skyline.arrived();
            ctx.set_transform_layer(name_layer, TSTransform::IDENTITY);
            if let Some(show) = go {
                self.reel_show(ctx, show);
            }
            ctx.request_repaint();
            return;
        }
        let b = reel.at(t);
        let o = b.opacity;
        let (hero_title, hero_detail) = self.hero_words();
        let screen = ctx.content_rect();
        let area = Rect::from_min_max(screen.min, pos2(screen.right(), screen.bottom() - PLAY_BAR));
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("welcome"));
        let p = ctx.layer_painter(layer).with_clip_rect(area);
        let ppp = ctx.pixels_per_point();

        // The city under the night: the camera coming down onto it, then
        // the scene settling into the hero.
        let hero = self.welcome.skyline.hero_rect(ctx);
        let size = hero.map_or(vec2((area.width() - 64.0).clamp(320.0, 1060.0), skyline::HEIGHT), |r| r.size());
        self.welcome.skyline.read_clock(ctx);
        let g = self.welcome.skyline.geometry(size, ppp);
        let cover = skyline::cover(area, size);
        let high = cover.translate(vec2(0.0, (1.0 - b.fly) * area.height() * SKY_HIGH));
        let target = hero.unwrap_or_else(|| theme::scaled(area, 0.92));
        let pull = self.welcome.skyline.pull();
        let cam = skyline::Camera {
            frame: skyline::lerp_rect(area, target, b.settle),
            radius: skyline::RADIUS * b.settle,
            view: skyline::lerp_rect(high, target, b.settle),
            dolly: b.dolly,
            pull: [pull[0] * b.settle, pull[1] * b.settle],
            lights: b.lights,
            clock: self.welcome.skyline.clock(),
            opacity: o * if hero.is_some() { 1.0 } else { 1.0 - b.settle },
        };
        skyline::SkylineState::draw(&p, &g, &mut self.welcome.skyline.intro, &cam);
        if hero.is_some() {
            skyline::caption(&p, cam.frame, &hero_title, &hero_detail, b.caption * o, self.welcome.skyline.sky());
        }
        // The night over it, a little deeper at the top.
        let veil = b.veil * o;
        if veil > 0.0 {
            let frame = cam.frame;
            let mut m = egui::Mesh::default();
            let (top, foot) = (fade(BAY_NIGHT, veil.min(1.0)), fade(BAY_NIGHT, (veil * 0.86).min(1.0)));
            m.colored_vertex(frame.left_top(), top);
            m.colored_vertex(frame.right_top(), top);
            m.colored_vertex(frame.right_bottom(), foot);
            m.colored_vertex(frame.left_bottom(), foot);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(m));
        }

        // The lockup: the mark and the name, big, a little above the middle.
        let big = (area.height() * 0.24).min(area.width() * 0.15).clamp(84.0, 300.0).round();
        let name_px = (big * NAME_OF_MARK).round();
        let gap = big * GAP_OF_MARK;
        let font = tk::display(name_px);
        let word = p.layout_no_wrap(NAME.to_owned(), font.clone(), TEXT);
        let name_w = word.size().x;
        let lockup_w = big + gap + name_w;
        let cx = area.center().x;
        let cy = (area.top() + area.height() * 0.33).round();
        let home = Rect::from_min_size(pos2((cx - lockup_w / 2.0).round(), (cy - big / 2.0).round()), vec2(big, big));
        let alone = Rect::from_center_size(pos2(cx, cy), vec2(big, big));
        let placed = Rect::from_min_max(alone.min.lerp(home.min, b.slide), alone.max.lerp(home.max, b.slide));
        let slot = self.welcome.slot.unwrap_or(Rect::from_min_size(pos2(19.0, 19.0), vec2(MARK, MARK)));
        // On its way its size comes down ahead of its place (`shrink`), so
        // it is small before it crosses the page coming in.
        let side = motion::lerp(placed.width(), slot.width(), b.shrink);
        let mark = Rect::from_center_size(placed.center().lerp(slot.center(), b.travel), Vec2::splat(side));
        let snap = |v: f32| (v * ppp).round() / ppp;
        let mark = Rect::from_min_size(pos2(snap(mark.left()), snap(mark.top())), vec2(snap(mark.width()), snap(mark.width())));
        let stay = 1.0 - b.settle;

        // A glow of the night's own colours behind it.
        let violet = egui::Color32::from_rgb(0x8C, 0x2B, 0xFF);
        glow(&p, Rect::from_center_size(pos2(cx, cy), vec2(lockup_w * 1.1, big * 1.6)), fade(violet, 0.14 * o * stay * b.tile), big * 1.2);
        // Streaks running in, and the spark they make.
        if pace != welcome::Pace::Still {
            let far = (area.width().hypot(area.height())) * 0.6;
            streaks(&p, alone.center(), far, big * 0.2, b.streaks, o);
            if b.spark > 0.0 {
                let r = big * 0.05 * (0.4 + b.spark);
                let c = alone.center();
                // A lens's line of light through the spark, drawn out wide.
                flare_line(&p, c, area.width() * 0.46 * b.spark.sqrt(), (big * 0.012).max(1.2), b.spark);
                glow(&p, Rect::from_center_size(c, Vec2::splat(r * 9.0)), fade(NEON, 0.55 * b.spark), r * 6.0);
                p.circle_filled(c, r, fade(egui::Color32::WHITE, b.spark));
            }
        }
        // The glow under the mark: its pulse as it lands, then a little.
        glow(&p, mark.expand(big * 0.1), fade(NEON, 0.42 * b.glow * o * stay), big * 0.55);
        // As it lands: the bloom of a choice (`fx`), spreading under it.
        let radius = mark.width() * crate::icon_art::RADIUS;
        let flash = if pace == welcome::Pace::Still { 0.0 } else { fx::flash_at(b.landed) * o };
        p.add(fx::bloom(mark, radius, NEON, flash));
        // The ring going out from it as it lands.
        if (0.0..1.0).contains(&b.shock) {
            let s = b.shock;
            let e = motion::ease_out(s) * big * 0.85;
            let width = motion::lerp(2.4, 0.5, s) * (big / 170.0).max(0.7);
            p.rect_stroke(
                mark.expand(e),
                tk::corner(radius + e),
                egui::Stroke::new(width, fade(NEON, 0.8 * (1.0 - s).powf(1.6) * o)),
                egui::StrokeKind::Middle,
            );
        }
        // The mark, tipped back as it assembles.
        let parts = Parts {
            tile: b.tile,
            ring: b.ring,
            sun: b.sun,
            skyline: b.skyline,
            grid: b.grid,
            palms: b.palms,
            white: b.white,
            neon: b.neon,
        };
        let lp = ctx.layer_painter(layer);
        let mesh = markpaint::mesh(mark, &parts, o, ppp);
        if !mesh.is_empty() {
            let scale = motion::lerp(0.42, 1.0, b.grow);
            lp.add(egui::Shape::mesh(turned(mesh, mark.center(), mark.width(), b.tilt, scale)));
        }
        // Landed: its face flashes and sparks fly clear of it (`fx`), the
        // same light a choice makes on Glass's controls.
        if flash > 0.0 {
            lp.add(fx::flare(mark, radius, NEON, flash));
        }
        if pace != welcome::Pace::Still && (0.0..fx::SPARK_LIFE).contains(&b.landed) {
            let burst = fx::Burst::new(mark.size() / 2.0, mark.width() * 0.5, 0.0, NEON, fx::MAX_SPARKS, 0x5EED);
            let mut sparks = fx::burst_mesh(&burst, b.landed, mark);
            if o < 1.0 {
                sparks.vertices.iter_mut().for_each(|v| v.color = v.color.gamma_multiply(o));
            }
            lp.add(egui::Shape::mesh(sparks));
        }
        // The light over the mark, as it crosses the lockup.
        let band = name_px * GLINT_HALF;
        let glint_x = motion::lerp(-band, lockup_w + band, b.glint);
        if b.glint >= 0.0 {
            let at = (glint_x + band) / (big + 2.0 * band);
            markpaint::paint_shine(&lp, mark, at, o);
        }

        // The name: laid out big, in its own layer, brought to the
        // sidebar's size by the layer as it travels. Each letter rises
        // from behind a line, a little past its place and back, with a
        // short trail, its edges split cyan and pink while it moves; it
        // is never drawn over the mark while the mark moves aside.
        let scale = mark.width() / big;
        // The name keeps to the mark: from beside it at rest, along with it.
        let origin = if b.travel > 0.0 { mark.min } else { home.min };
        let to_screen = TSTransform::new(vec2(origin.x, origin.y + mark.height() / 2.0), scale);
        ctx.set_transform_layer(name_layer, to_screen);
        // A layer painter clips to the screen in the layer's own space,
        // which the transform moves: its clip is the area, brought back.
        let mut np = ctx.layer_painter(name_layer);
        np.set_clip_rect(to_screen.inverse().mul_rect(area));
        let behind = (placed.right() - home.left()) + big * 0.04;
        let x0 = big + gap;
        let h = word.size().y;
        let landed = b.travel;
        let glyphs: Vec<(f32, f32)> = word
            .rows
            .first()
            .map(|r| r.glyphs.iter().map(|g| (g.pos.x, g.advance_width)).collect())
            .unwrap_or_default();
        // Where the sidebar sets each letter ("Vice" and "Larp" apart, in
        // its own face), in this layer's units: the letters slide there as
        // they travel, so the hand-off lands on the sidebar's own name.
        let ends: Vec<f32> = {
            let (vice, larp) = NAME.split_at(4);
            let (a, z) = (p.layout_no_wrap(vice.to_owned(), tk::strong(tk::HEADLINE), TEXT), p.layout_no_wrap(larp.to_owned(), tk::strong(tk::HEADLINE), TEXT));
            let at = |g: &Arc<egui::Galley>, from: f32| -> Vec<f32> { g.rows.first().map(|r| r.glyphs.iter().map(|q| (from + q.pos.x) * big / slot.width()).collect()).unwrap_or_default() };
            let mut ends = at(&a, 0.0);
            ends.extend(at(&z, a.size().x));
            ends
        };
        let earlier: Vec<[f32; welcome::LETTERS]> = TRAIL.iter().map(|(dt, _)| reel.at((t - dt).max(0.0)).letters).collect();
        for (i, c) in NAME.chars().enumerate().take(welcome::LETTERS) {
            let Some(&(gx, adv)) = glyphs.get(i) else { break };
            let gx = motion::lerp(gx, ends.get(i).copied().unwrap_or(gx), b.travel);
            let l = b.letters[i];
            if l <= 0.0 {
                continue;
            }
            let letter = c.to_string();
            let x = x0 + gx;
            let mask = Rect::from_min_max(pos2((x - name_px * 0.3).max(behind), -1e4), pos2(x + adv + name_px * 0.3, h / 2.0));
            if mask.width() <= 0.0 {
                continue;
            }
            let lp = np.with_clip_rect(mask);
            let colour = letter_colour(i, landed);
            let a = o * l.clamp(0.0, 1.0).powf(0.6);
            let y = |v: f32| -h / 2.0 + (1.0 - v) * h * 1.05;
            let moving = (1.0 - l).abs();
            if moving > 0.004 && pace != welcome::Pace::Still {
                for ((_, strength), e) in TRAIL.iter().zip(&earlier) {
                    lp.text(pos2(x, y(e[i])), Align2::LEFT_TOP, &letter, font.clone(), fade(colour, a * strength));
                }
                let dx = moving.min(1.0) * name_px * 0.07;
                lp.text(pos2(x + dx, y(l)), Align2::LEFT_TOP, &letter, font.clone(), fade(TIDE, a * 0.5));
                lp.text(pos2(x - dx, y(l)), Align2::LEFT_TOP, &letter, font.clone(), fade(NEON, a * 0.5));
            }
            lp.text(pos2(x, y(l)), Align2::LEFT_TOP, &letter, font.clone(), fade(colour, a));
            // The light passing over it: white, in strips across the band.
            if b.glint >= 0.0 && (glint_x - (x + adv / 2.0)).abs() < band + adv {
                let w = 2.0 * band / GLINT_STRIPS as f32;
                for s in 0..GLINT_STRIPS {
                    let left = glint_x - band + s as f32 * w;
                    let d = ((left + w / 2.0 - glint_x) / band).abs();
                    let strength = (1.0 - d).max(0.0).powf(1.5) * 0.85 * (std::f32::consts::PI * b.glint).sin();
                    let strip = Rect::from_min_max(pos2(left.max(mask.left()), mask.top()), pos2((left + w).min(mask.right()), mask.bottom()));
                    if strength > 0.01 && strip.width() > 0.0 {
                        np.with_clip_rect(strip).text(pos2(x, y(l)), Align2::LEFT_TOP, &letter, font.clone(), fade(egui::Color32::WHITE, strength * o));
                    }
                }
            }
        }

        // Under it: the greeting, the status and the tip.
        let text = b.text * o;
        if text > 0.0
            && let Some(w) = self.welcome.words.clone()
        {
            let title_px = (area.height() * 0.054).clamp(28.0, 52.0).round();
            let line_px = (area.height() * 0.024).clamp(15.0, 19.0).round();
            let rise = |v: f32| (1.0 - v) * 14.0;
            let mut y = home.bottom() + area.height() * 0.07;
            if b.title > 0.0 {
                p.text(pos2(cx, y + rise(b.title)), Align2::CENTER_TOP, &w.said.title, tk::display(title_px), fade(TEXT, b.title.min(1.0) * text));
            }
            y += title_px * 1.42;
            if let Some(line) = w.said.line.as_deref()
                && b.line > 0.0
            {
                p.text(pos2(cx, y + rise(b.line)), Align2::CENTER_TOP, line, tk::body(line_px), fade(TEXT_2, b.line.min(1.0) * text));
            }
            y += line_px * 2.3;
            if b.chips > 0.0 {
                let a = b.chips.min(1.0) * text;
                let mut all = vec![w.status.clone()];
                all.extend(w.chips.iter().cloned());
                let widths: Vec<f32> = all.iter().map(|(s, _)| p.layout_no_wrap(s.clone(), tk::body(13.0), TEXT).size().x + 34.0).collect();
                let total = widths.iter().sum::<f32>() + 8.0 * (all.len() as f32 - 1.0);
                let mut x = cx - total / 2.0;
                for ((s, dot), cw) in all.iter().zip(&widths) {
                    reel_chip(&p, pos2(x, y + rise(b.chips)), s, *dot, a);
                    x += cw + 8.0;
                }
            }
            // The tip, at the foot: "Tip", its words, and "Show me".
            if b.tip > 0.0 {
                let a = b.tip.min(1.0) * text;
                let max_w = (area.width() - 96.0).min(760.0);
                let show = if w.tip.show.is_some() { "Show me" } else { "" };
                let show_g = p.layout_no_wrap(show.to_owned(), tk::strong(14.0), fade(TIDE, a));
                let chip_g = p.layout_no_wrap("Tip".to_owned(), tk::strong(12.0), fade(NEON, a));
                let fixed = 16.0 + chip_g.size().x + 16.0 + 14.0 + if show.is_empty() { 0.0 } else { show_g.size().x + 26.0 } + 18.0;
                let words = p.layout(w.tip.text.to_owned(), tk::body(15.0), fade(TEXT, a), (max_w - fixed).max(160.0));
                let card_h = (words.size().y + 22.0).max(48.0);
                let card_w = fixed + words.size().x;
                let top = area.bottom() - area.height() * 0.06 - card_h + rise(b.tip);
                let card = Rect::from_min_size(pos2((cx - card_w / 2.0).round(), top.round()), vec2(card_w.round(), card_h));
                super::glass::depth::surface(&p, card, tk::R_GROUP, 2.0, fade(egui::Color32::from_rgb(0x1B, 0x16, 0x30), a * 0.92), super::glass::depth::Tilt::NONE);
                // Lit as Glass's controls are (`fx`): the light from above,
                // the lip, and one sheen across it as it arrives.
                let live = fx::Live { sheen: (b.tip < 1.0).then_some(b.tip), ..fx::Live::NONE };
                let mut lit = fx::over(card, tk::R_GROUP, 0.0, &live, NEON, 1.0);
                lit.vertices.iter_mut().for_each(|v| v.color = v.color.gamma_multiply(a));
                p.add(egui::Shape::mesh(lit));
                let chip = Rect::from_min_size(pos2(card.left() + 14.0, card.center().y - 11.0), vec2(chip_g.size().x + 16.0, 22.0));
                p.rect_filled(chip, tk::corner(11.0), fade(NEON, 0.16 * a));
                p.galley(pos2(chip.left() + 8.0, chip.center().y - chip_g.size().y / 2.0), chip_g, fade(NEON, a));
                let wx = chip.right() + 14.0;
                p.galley(pos2(wx, card.center().y - words.size().y / 2.0), words.clone(), fade(TEXT, a));
                if !show.is_empty() {
                    let sx = wx + words.size().x + 18.0;
                    p.galley(pos2(sx, card.center().y - show_g.size().y / 2.0), show_g.clone(), fade(TIDE, a));
                    // The chevron after it.
                    let c = pos2(sx + show_g.size().x + 9.0, card.center().y);
                    let s = egui::Stroke::new(1.6, fade(TIDE, a));
                    p.line_segment([c + vec2(-2.5, -4.5), c + vec2(2.0, 0.0)], s);
                    p.line_segment([c + vec2(2.0, 0.0), c + vec2(-2.5, 4.5)], s);
                }
                self.welcome.tip_rect = (w.tip.show.is_some() && a > 0.5).then_some(card);
                if self.welcome.tip_rect.is_some() && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|h| card.contains(h)) {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        }
        if self.welcome.frozen.is_none() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{cmdpal, qol};
    use crate::welcome::tips::{Show, TIPS};

    #[test]
    fn every_tip_shows_a_page_or_a_row_that_is_there() {
        let mut rows = 0;
        for tip in TIPS {
            match tip.show {
                Some(Show::Page(key)) => assert!(crate::prefs::PAGES.contains(&key), "{}: {key}", tip.id),
                Some(Show::Row(key, title)) => {
                    assert!(crate::prefs::PAGES.contains(&key), "{}: {key}", tip.id);
                    let page = qol::page_of_key(key);
                    assert!(cmdpal::rows().iter().any(|r| r.page == page && r.title == title), "{}: no row {title:?} on {key}", tip.id);
                    rows += 1;
                }
                Some(Show::Shortcuts) | None => {}
            }
        }
        assert!(rows > 0);
    }
}
