//! The Runs page's Find my best settings card (Glass): the render-size
//! ladder `crate::bestset` builds from the benchmarks on disk, the size to
//! try next with one button that sets it and starts the game, and, once
//! the ladder is settled, one button that keeps the sharpest size that held.
//! Classic has no card.

use eframe::egui;

use super::App;
use super::glass::{rows, tokens::*, widgets as gw};
use super::theme::{GOOD, WARN};
use super::widgets::Icon;
use crate::bestset::{self, LADDER, Mark, Sweep};
use crate::config::Choice;

/// The targets as the picker lists them.
const TARGET_CHOICES: &[Choice] = &[
    ("30", "30 fps"),
    ("40", "40 fps"),
    ("60", "60 fps"),
    ("70", "70 fps"),
    ("80", "80 fps"),
    ("90", "90 fps"),
    ("120", "120 fps"),
    ("144", "144 fps"),
    ("165", "165 fps"),
    ("240", "240 fps"),
];

#[derive(Default)]
pub(super) struct BestView {
    /// The target picked (a key of [`TARGET_CHOICES`]); empty until the
    /// card first shows, then the player's cap or 60.
    target: String,
    /// Upscaler, render size and cap as they were before the first try
    /// this session, for Put back.
    before: Option<(String, String, String)>,
}

enum Act {
    Try(usize),
    Use(usize),
    PutBack,
}

impl App {
    /// The frame rate to hold, set from the cap the first time.
    fn best_target(&mut self) -> u32 {
        if self.best.target.is_empty() {
            self.best.target = bestset::default_target(&self.settings.frame_rate).to_string();
        }
        self.best.target.parse::<u32>().unwrap_or(60)
    }

    /// The card has a ladder to show, or a try to put back.
    pub(super) fn best_shows(&mut self) -> bool {
        let target = self.best_target();
        self.best.before.is_some() || bestset::sweep(&self.share_benches(), target, super::fmt::now()).is_some()
    }

    /// The card, under Test my PC in Glass.
    pub(super) fn best_card(&mut self, ui: &mut egui::Ui) {
        if !super::glass::on() {
            return;
        }
        let target = self.best_target();
        let benches = self.share_benches();
        let sweep = bestset::sweep(&benches, target, super::fmt::now());
        let busy = self.game.phase().busy();
        let can_play = self.ready() && !busy;
        let menu_on = self.test_menu_on();
        let mut act = None;
        let mut picked = self.best.target.clone();
        gw::card_with(
            ui,
            "Find my best settings",
            |ui| {
                gw::combo(ui, "best-target", &mut picked, TARGET_CHOICES, 104.0)
                    .on_hover_text("The frame rate to hold: the sharpest render size that holds it is the pick");
                ui.label(egui::RichText::new("Hold").font(body(FOOTNOTE)).color(TEXT_2));
            },
            |ui| {
                if !menu_on {
                    gw::callout(ui, ALERT, crate::testpc::menu_off(true));
                }
                match &sweep {
                    None => {
                        let first = self.first_rung();
                        let label = format!("Play at {}", bestset::size_name(first));
                        // The title short enough for a small window; the
                        // first step under it.
                        if rows::empty_state(
                            ui,
                            Icon::Gauge,
                            "No benchmark with a render size yet",
                            &format!(
                                "One run at {} starts the ladder. Each run is one in-game benchmark (60 s, you drive); \
                                 three runs at most settle it.",
                                bestset::size_name(first)
                            ),
                            Some((&label, true, can_play)),
                        ) {
                            act = Some(Act::Try(first));
                        }
                    }
                    Some(s) => {
                        if bestset::frame_generation_differs(&s.setup, &self.settings.frame_generation) {
                            gw::callout(
                                ui,
                                SODIUM,
                                &format!(
                                    "These results ran with frame generation {}; yours is {} now. A try runs with yours \
                                     and starts a new ladder.",
                                    s.setup.frame_generation, self.settings.frame_generation
                                ),
                            );
                        }
                        act = ladder(ui, s, &self.settings, can_play);
                    }
                }
                if self.best.before.is_some()
                    && sweep.as_ref().is_none_or(|s| !s.settled())
                {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add_space(rows::LEAD - 6.0);
                        if gw::button(ui, None, "Put back my settings", false, !busy, false, 0.0)
                            .on_hover_text("The upscaler, render size and cap as they were before the first try")
                            .clicked()
                        {
                            act = Some(Act::PutBack);
                        }
                    });
                }
                rows::hairline(ui, rows::LEAD);
                ui.horizontal(|ui| {
                    ui.add_space(rows::LEAD - 6.0);
                    ui.vertical(|ui| {
                        if gw::disclosure(ui, egui::Id::unique("best-how"), "How a try works") {
                            // In line with the rows' text above, not the chevron.
                            ui.horizontal(|ui| {
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    for (n, step) in steps(&self.test_key().0).iter().enumerate() {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!("{}. {step}", n + 1)).font(body(FOOTNOTE)).color(TEXT_2),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "A size holds {target} fps when the game's own frames a second reach it, the 1% low \
                                                 stays over {} fps and it freezes (a frame over 50 ms) once at most. With frame \
                                                 generation on, more frames are shown than counted here. Drive the same streets each \
                                                 try: a busy junction costs more than an empty road.",
                                                (f64::from(target) * 2.0 / 3.0).ceil()
                                            ))
                                            .font(body(CAPTION))
                                            .color(TEXT_3),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        }
                    });
                });
            },
        );
        if picked != self.best.target {
            self.best.target = picked;
        }
        let ctx = ui.ctx().clone();
        match act {
            Some(Act::Try(rung)) => self.best_try(&ctx, sweep.as_ref(), rung, target),
            Some(Act::Use(rung)) => self.best_use(&ctx, sweep.as_ref(), rung, target),
            Some(Act::PutBack) => self.best_put_back(&ctx),
            None => {}
        }
    }

    /// The size a ladder with no result starts at: the player's own size
    /// when it is on the ladder, else the middle.
    fn first_rung(&self) -> usize {
        LADDER.iter().position(|s| *s == self.settings.upscaler_scale).unwrap_or(2)
    }

    /// The upscaler a try sets: the one the results used; with none, the
    /// player's own when it is one, else the card's.
    fn best_upscaler(&self, sweep: Option<&Sweep>) -> String {
        if let Some(key) = sweep.and_then(|s| bestset::upscaler_key(&s.setup.upscaler)) {
            return key.to_owned();
        }
        match self.settings.upscaler.as_str() {
            "" | "off" => self.tune_machine().0.upscaler().to_owned(),
            own => own.to_owned(),
        }
    }

    fn best_try(&mut self, ctx: &egui::Context, sweep: Option<&Sweep>, rung: usize, target: u32) {
        if cfg!(feature = "preview") {
            self.toast(ctx, Icon::Info, TEXT_2, "Preview build: nothing is started");
            return;
        }
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Clock, WARN, "Close the game first: the try starts it itself");
            return;
        }
        if !self.ready() {
            self.toast(ctx, Icon::Warn, WARN, "Pick the game folder first (Play page)");
            return;
        }
        if self.best.before.is_none() {
            let s = &self.settings;
            self.best.before = Some((s.upscaler.clone(), s.upscaler_scale.clone(), s.frame_rate.clone()));
        }
        self.settings.upscaler = self.best_upscaler(sweep);
        self.settings.upscaler_scale = LADDER[rung].to_owned();
        // A cap under the target would hide whether the size holds it.
        if self.settings.frame_rate.parse::<u32>().is_ok_and(|cap| cap < target)
            && let Some(key) = bestset::cap_key(target)
        {
            self.settings.frame_rate = key.to_owned();
        }
        self.toast(
            ctx,
            Icon::Gauge,
            TIDE,
            format!("Render size {}: run the benchmark in GG Mod, then close the game", bestset::size_name(rung)),
        );
        self.start_game(ctx);
    }

    fn best_use(&mut self, ctx: &egui::Context, sweep: Option<&Sweep>, rung: usize, target: u32) {
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Clock, WARN, "Close the game first: the game takes it at the next start");
            return;
        }
        self.settings.upscaler = self.best_upscaler(sweep);
        self.settings.upscaler_scale = LADDER[rung].to_owned();
        let cap = bestset::cap_key(target);
        if let Some(key) = cap {
            self.settings.frame_rate = key.to_owned();
        }
        self.best.before = None;
        let words = match cap {
            Some(_) => format!("Render size {} and a {target} fps cap set", bestset::size_name(rung)),
            None => format!("Render size {} set", bestset::size_name(rung)),
        };
        self.toast(ctx, Icon::Check, GOOD, words);
    }

    fn best_put_back(&mut self, ctx: &egui::Context) {
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Clock, WARN, "Close the game first");
            return;
        }
        if let Some((upscaler, scale, cap)) = self.best.before.take() {
            self.settings.upscaler = upscaler;
            self.settings.upscaler_scale = scale;
            self.settings.frame_rate = cap;
            self.toast(ctx, Icon::Check, GOOD, "Your upscaler, render size and cap are as they were");
        }
    }
}

/// The steps of one try, with GG Mod's `key`.
fn steps(key: &str) -> [String; 4] {
    [
        "The game starts at the size to try. Get to free roam, on the street.".to_owned(),
        format!("Press {key} to open GG Mod, go to Benchmark and choose Run benchmark (60 s, you drive)."),
        "Drive until it says Benchmark saved.".to_owned(),
        "Close the game: this card reads the result and says what to try next.".to_owned(),
    ]
}

/// What a row of the ladder is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Measured,
    Next,
    /// Not tried; a lighter size missed.
    WouldMiss,
    /// Not tried; a sharper size held.
    WouldHold,
    Open,
}

/// The sizes of `span` in words: "Balanced, Performance and Ultra
/// performance".
fn names(span: std::ops::Range<usize>) -> String {
    let all: Vec<&str> = span.map(bestset::size_name).collect();
    match all.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The ladder's headline and its rows: one a size measured or next, one a
/// run of sizes not tried; the action picked.
fn ladder(ui: &mut egui::Ui, s: &Sweep, settings: &crate::config::Settings, can_play: bool) -> Option<Act> {
    let mut act = None;
    let tone = match (s.pick, s.next) {
        (Some(_), None) => SIGNAL,
        (None, None) => ALERT,
        _ => TIDE,
    };
    gw::callout(ui, tone, &bestset::words(s));
    let ceiling = s.tried.iter().flatten().filter(|t| t.mark == Mark::Misses && s.pick.is_none_or(|p| t.rung < p)).map(|t| t.rung).max();
    let kind = |rung: usize| match s.tried[rung].as_ref() {
        Some(_) => Kind::Measured,
        None if s.next == Some(rung) => Kind::Next,
        None if ceiling.is_some_and(|c| rung < c) => Kind::WouldMiss,
        None if s.pick.is_some_and(|p| rung > p) => Kind::WouldHold,
        None => Kind::Open,
    };
    let mut rung = 0;
    while rung < LADDER.len() {
        if rung > 0 {
            rows::hairline(ui, rows::inset(ui.ctx()));
        }
        let k = kind(rung);
        // Sizes not tried are one row a kind, so the card stays on what
        // was measured.
        let mut end = rung + 1;
        if !matches!(k, Kind::Measured | Kind::Next) {
            while end < LADDER.len() && kind(end) == k {
                end += 1;
            }
        }
        let span = rung..end;
        let in_use = span.clone().any(|r| settings.upscaler_scale == LADDER[r]);
        let these = if span.len() > 1 { "these would too" } else { "this one would too" };
        let (icon, tint, detail) = match (k, s.tried[rung].as_ref()) {
            (_, Some(t)) if t.mark == Mark::Holds => (Icon::Check, SIGNAL, format!("Holds: {}", bestset::tried_line(t))),
            (_, Some(t)) if t.mark == Mark::Misses => (Icon::Cross, ALERT, format!("Misses: {}", bestset::tried_line(t))),
            (_, Some(t)) => (Icon::Info, SODIUM, format!("Capped under {} fps: {} (try again)", s.target, bestset::tried_line(t))),
            (Kind::Next, _) => (Icon::Play, TIDE, "Next to try".to_owned()),
            (Kind::WouldMiss, _) => (Icon::Cross, TEXT_3, format!("Not tried: a lighter size misses, so {these}")),
            (Kind::WouldHold, _) => (Icon::Check, TEXT_3, format!("Not tried: a sharper size holds, so {these}")),
            _ => (Icon::Clock, TEXT_3, "Not tried yet".to_owned()),
        };
        let pick = s.pick == Some(rung) && s.settled();
        rows::list_row(ui, ("best-rung", rung), icon, tint, &names(span), &detail, false, |ui| {
            if k == Kind::Next {
                if gw::button(ui, Some(Icon::Play), "Play at this size", true, can_play, false, 0.0)
                    .on_hover_text("Sets this render size and starts the game for one benchmark")
                    .clicked()
                {
                    act = Some(Act::Try(rung));
                }
            } else if pick {
                let cap_ok = bestset::cap_key(s.target).is_none_or(|k| settings.frame_rate == k);
                if in_use && cap_ok {
                    gw::chip(ui, "In use", SIGNAL, true);
                } else if gw::button(ui, None, "Use this size", true, true, false, 0.0)
                    .on_hover_text(format!("Sets this render size and a {} fps cap for the next start", s.target))
                    .clicked()
                {
                    act = Some(Act::Use(rung));
                }
            } else if in_use {
                gw::chip(ui, "Yours now", TEXT_2, false);
            }
        });
        rung = end;
    }
    act
}
