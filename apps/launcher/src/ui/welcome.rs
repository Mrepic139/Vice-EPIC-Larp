//! The welcome's window side (`crate::welcome`): a layer over the pages
//! (never over the Play bar) that only paints, so every click and key goes
//! to what is under it, and any of them ends it at once. It plays once a
//! start, asks for frames only while it runs, and draws nothing after.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, Id, Rect, emath::TSTransform, pos2, vec2};

use super::markpaint::{self, Parts};
use super::theme::*;
use super::{App, PLAY_BAR, anim, widgets};
use crate::motion;
use crate::welcome::{self, Facts, Line, Shaders, Timeline, Tone};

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
    title: &'static str,
    lines: Option<Vec<Line>>,
    /// The mark's place in the bar, as the bar last drew it.
    pub(super) slot: Option<Rect>,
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
            title: "",
            lines: None,
            slot: None,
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

    /// The lines it showed, for the name's tooltip.
    pub(super) fn summary(&self) -> Option<String> {
        let lines = self.lines.as_ref().filter(|l| self.on && !l.is_empty())?;
        let rows: Vec<String> = lines.iter().map(|l| format!("{}: {}", l.label, l.text.replace("  ·  ", ", "))).collect();
        Some(format!("{}\n{}", self.title, rows.join("\n")))
    }
}

const MARK: f32 = 30.0;
const NAME_GAP: f32 = 9.0;
const NAME_SIZE: f32 = 15.0;
const LABELS: f32 = 148.0;
const ROW: f32 = 28.0;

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
    pub(super) fn welcome_frame(&mut self, ctx: &egui::Context) {
        let late = self.welcome.late.lock().ok().and_then(|l| *l);
        // What this start saw, for the next one's "new since last time";
        // after the lines are made from what the last one saw.
        if let Some(l) = late
            && !self.welcome.seen_kept
            && (self.welcome.lines.is_some() || !self.welcome.covering())
        {
            self.welcome.seen_kept = true;
            let build = crate::update::running().map(|b| b.commit);
            let seen = welcome::seen(l.driver, build.as_deref());
            if seen != "driver=- build=-" {
                self.settings.welcome_seen = seen;
            }
        }
        if !self.welcome.covering() {
            return;
        }
        let reduced = self.settings.reduce_motion;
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
        if self.welcome.lines.is_none() && (late.is_some() || t > 0.55) {
            let facts = self.welcome_facts(late);
            self.welcome.title = welcome::title(&facts);
            self.welcome.lines = Some(welcome::lines(&facts));
        }
        // Any click, key or turn of the wheel ends it; it took none of them.
        let touched = ctx.input(|i| {
            i.pointer.any_pressed()
                || i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. } | egui::Event::Text(_))
                })
        });
        if touched && self.welcome.frozen.is_none() && self.welcome.skipped_at.is_none() {
            self.welcome.skipped_at = Some(t);
        }
        let lines = self.welcome.lines.clone().unwrap_or_default();
        let tl = Timeline { lines: self.welcome.lines.as_ref().map_or(6, Vec::len), reduced };
        let mut f = tl.at(t);
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("welcome"));
        let name_layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("welcome-name"));
        let mut over = t >= tl.total();
        if let Some(at) = self.welcome.skipped_at {
            let left = 1.0 - motion::progress(t - at, welcome::SKIP_FADE);
            f.veil *= left;
            f.text *= left;
            f.lockup *= left;
            over |= left <= 0.0;
        }
        if over {
            self.welcome.done = true;
            ctx.set_transform_layer(name_layer, TSTransform::IDENTITY);
            ctx.request_repaint();
            return;
        }
        // The page comes in under the mark's travel.
        if !reduced && t >= tl.resolve_at() && self.welcome.skipped_at.is_none() && (!self.welcome.resolved || self.welcome.frozen.is_some()) {
            self.welcome.resolved = true;
            self.page_since = anim::now(ctx) - f64::from(t - tl.resolve_at());
            self.page_travel = 0.0;
        }

        let screen = ctx.content_rect();
        let area = Rect::from_min_max(screen.min, pos2(screen.right(), screen.bottom() - PLAY_BAR));
        let p = ctx.layer_painter(layer).with_clip_rect(area);
        p.rect_filled(area, 0.0, BG.gamma_multiply(f.veil));

        let width = (area.width() - 64.0).clamp(280.0, 640.0);
        let left = (area.center().x - width / 2.0).round();
        let big = MARK * welcome::SCALE;
        let height = big + 44.0 + 38.0 + 30.0 + lines.len() as f32 * ROW;
        let top = (area.top() + ((area.height() - height) * 0.42).max(24.0)).round();
        let from = Rect::from_min_size(pos2(left, top), vec2(big, big));
        let to = self.welcome.slot.unwrap_or(Rect::from_min_size(pos2(23.0, 13.0), vec2(MARK, MARK)));
        let mark = Rect::from_min_max(from.min.lerp(to.min, f.travel), from.max.lerp(to.max, f.travel));
        let ppp = ctx.pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let mark = Rect::from_min_size(pos2(snap(mark.left()), snap(mark.top())), vec2(snap(mark.width()), snap(mark.width())));
        let whole = ctx.layer_painter(layer);
        markpaint::paint(
            &whole,
            mark,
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
        // layer, so its letters are not drawn again at every size between.
        let scale = mark.width() / big;
        ctx.set_transform_layer(name_layer, TSTransform::new(vec2(mark.left(), mark.center().y), scale));
        let mut np = ctx.layer_painter(name_layer);
        np.set_clip_rect(Rect::from_min_max(pos2(-1e4, -1e4), pos2(1e4, 1e4)));
        let size = NAME_SIZE * welcome::SCALE;
        let spacing = size * 0.11;
        let mut x = (MARK + NAME_GAP) * welcome::SCALE;
        for (i, ch) in "ViceLarp".chars().enumerate() {
            if i == 4 {
                x += welcome::SCALE - spacing;
            }
            let colour = if i < 4 { TEXT } else { LOGO_PINK };
            let l = tl.letter(t, i);
            let g = np.layout_job(widgets::caps_job(&ch.to_string(), display_strong(size), colour));
            let w = g.size().x;
            if l > 0.0 {
                let at = pos2(x, -g.size().y / 2.0 + (1.0 - l) * 16.0);
                np.galley(at, g, colour.gamma_multiply(l * f.lockup));
            }
            x += w;
        }

        // The title, a hairline, and the lines, each arriving in turn.
        let text = f.text;
        if text > 0.0 && !self.welcome.title.is_empty() {
            let y = top + big + 44.0;
            p.text(
                pos2(left - 1.0, y + (1.0 - f.title) * 10.0),
                Align2::LEFT_TOP,
                self.welcome.title,
                display_light(30.0),
                TEXT.gamma_multiply(f.title * text),
            );
            let y = y + 38.0 + 14.0;
            rule(&p, left, left + width, y, f.rule, EDGE.gamma_multiply(text));
            let mut y = y + 16.0;
            for (i, line) in lines.iter().enumerate() {
                let l = tl.line(t, i) * text;
                if l > 0.0 {
                    let rise = (1.0 - tl.line(t, i)) * 8.0;
                    let cy = y + ROW / 2.0 + rise;
                    widgets::paint_caps(&p, pos2(left, cy), Align2::LEFT_CENTER, line.label, 10.5, WEAK.gamma_multiply(l));
                    let mut vx = left + LABELS.min(width * 0.3);
                    let lamp = match line.tone {
                        Tone::Plain => None,
                        Tone::Good => Some(GOOD),
                        Tone::Look => Some(WARN),
                    };
                    if let Some(c) = lamp {
                        widgets::lamp(&p, pos2(vx + 3.0, cy), c.gamma_multiply(l));
                        vx += 16.0;
                    }
                    p.text(pos2(vx, cy), Align2::LEFT_CENTER, &line.text, semibold(14.0), TEXT.gamma_multiply(l));
                }
                y += ROW;
            }
        }
        if self.welcome.frozen.is_none() {
            ctx.request_repaint();
        }
    }
}
