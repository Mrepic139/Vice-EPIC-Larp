//! Autopilot's side of the window (`crate::autopilot`): what it reads when a
//! run ends, the Play page's notice that names the cause and offers one
//! change (made by Apply, with Undo), and the Tools page's card with its
//! switch (off by default), the switch to make changes without asking (off,
//! and asked before it turns on) and the last changes. Off, Autopilot only
//! reads how a run ended, for the problem log: nothing is decided, offered
//! or changed.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{
    self, Icon, NoticeTone, bad_line, button, card, chip, icon_line, notice_with, ok_line, setting,
    toggle,
};
use super::askfirst;
use crate::autopilot::{self, AfterRun, Cause, Ended, Fix, Knob, Outcome, Pc, Reading};
use crate::fmt;
use crate::gpu;
use crate::run::Phase;

/// Changes the Tools page lists, newest first.
const LISTED: usize = 5;

/// Seconds a look for the cache's copy aside is trusted while a page shows
/// it (the game and the shader prep never touch it; only Autopilot, or the
/// player by hand).
const ASIDE_EVERY: f64 = 5.0;

/// The notice after the last run.
#[derive(Default)]
pub(super) struct AutopilotView {
    shown: Option<Shown>,
    /// How the last run ended, read while Autopilot is off: only for the
    /// problem log.
    read_only: Option<Reading>,
    /// "Make changes without asking" asks before it turns on.
    ask_apply: crate::potato::Confirm,
    /// Whether the cache has a copy aside, and when that was looked for
    /// (`App::autopilot_aside`); none: look again.
    aside: Option<(bool, f64)>,
    #[cfg(feature = "preview")]
    previewed: bool,
}

struct Shown {
    reading: Reading,
    outcome: Outcome,
    state: State,
    /// What the rungs read when the run ended, for Apply: the switches it
    /// started with, and its larp build and driver.
    switches: Vec<(String, String)>,
    versions: Option<String>,
    /// The F10 menu's Texture detail for the next start, as read then.
    f10_texture: Option<String>,
    /// Potato mode held back a change for this ([`autopilot::held_by_potato`]).
    potato_held: bool,
}

/// Where an offered change stands.
enum State {
    /// Offered: Apply makes it.
    Offered,
    /// Made, as kept.
    Made(Fix),
    /// Apply found it no longer applies to the settings as they are.
    Stale,
    /// It could not be made, and why.
    Failed(String),
    /// What Undo did, or why it could not.
    Undone(Result<String, String>),
}

/// What a click asks for, done once the notice or the card is drawn.
enum Act {
    Apply,
    Undo(usize),
    NotNow,
    Hide,
}

/// The processors and the PC's memory, read once: they do not change while
/// the launcher runs.
fn machine() -> (usize, Option<u64>) {
    static MACHINE: OnceLock<(usize, Option<u64>)> = OnceLock::new();
    *MACHINE.get_or_init(|| {
        (
            std::thread::available_parallelism().map_or(4, |n| n.get()),
            gpu::ram_gib(),
        )
    })
}

impl App {
    /// The PC, as the rungs need it.
    fn autopilot_pc(&self) -> Pc {
        let (logical, ram_gib) = machine();
        Pc {
            amd: self.card.as_ref().is_some_and(|c| c.vendor == gpu::AMD),
            vendor: self.card.as_ref().map(|c| c.vendor),
            vram_mb: self.card.as_ref().map(|c| c.vram_mb),
            logical,
            ram_gib,
        }
    }

    /// At the launcher's start: older copies of the cache that were being
    /// deleted when it closed ([`autopilot::leftovers`]) are deleted on a
    /// thread of their own; with none, no thread starts.
    pub(super) fn autopilot_at_start(&self) {
        let old = autopilot::leftovers(&self.autopilot_cache());
        if old.is_empty() {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("cache-aside-old".into())
            .spawn(move || {
                for old in old {
                    let _ = std::fs::remove_dir_all(old);
                }
            });
    }

    /// Whether the cache has a copy aside, as last looked for: again when
    /// the page was opened since, after Autopilot moved the cache (made or
    /// undone), and every few seconds besides; never on each frame.
    fn autopilot_aside(&mut self, now: f64) -> bool {
        match self.autopilot.aside {
            Some((there, at)) if at >= self.page_since && now - at < ASIDE_EVERY => there,
            _ => {
                let there = autopilot::aside_of(&self.autopilot_cache()).is_dir();
                self.autopilot.aside = Some((there, now));
                there
            }
        }
    }

    /// The game or a shader prep runs: both use the cache and the settings
    /// (and the files an update replaces, `updates`).
    pub(super) fn autopilot_busy(&self) -> bool {
        self.game.phase().busy() || self.prepcard.running()
    }

    /// The cache folder larp.exe uses.
    fn autopilot_cache(&self) -> PathBuf {
        crate::migrate::cache_dir(&self.settings.environment(&self.paths), &self.paths)
    }

    /// When a run ended: reads how and, with Autopilot on, decides on at
    /// most one change, offered on the Play page; made at once only when
    /// the player turned on making changes without asking. Off, the reading
    /// is kept for the problem log and nothing else happens. `kept`: the
    /// run was kept with its figures (the newest of `settings.runs`);
    /// `switches`: what it started with.
    pub(super) fn autopilot_after_run(
        &mut self,
        ctx: &egui::Context,
        phase: &Phase,
        played: u64,
        kept: bool,
        switches: &[(String, String)],
    ) {
        self.autopilot.shown = None;
        self.autopilot.read_only = None;
        let Phase::Ended { code, .. } = phase else {
            return;
        };
        let lines: Vec<String> = self
            .game
            .lines
            .lock()
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default();
        // The header (build and driver) is at the top of play.log; the
        // window keeps only the run's last lines.
        let head = read_head(&self.paths.logs().join("play.log"));
        let versions = autopilot::versions(head.lines().chain(lines.iter().map(String::as_str)));
        let stopped = self.game.stopped();
        let reading = {
            let runs = &self.settings.runs;
            let (latest, previous) = if kept {
                (
                    runs.last(),
                    runs.len().checked_sub(2).and_then(|i| runs.get(i)),
                )
            } else {
                (None, None)
            };
            autopilot::read(&Ended {
                code: *code,
                stopped,
                lines: &lines,
                seconds: played,
                latest,
                previous,
                versions: versions.clone(),
                clean: &self.settings.autopilot_clean,
                fixes: &self.settings.autopilot_fixes,
            })
        };
        // A run that ended well: the cache fits its build and driver.
        if (*code == Some(0) || stopped)
            && let Some(v) = &versions
        {
            self.settings.autopilot_clean = v.clone();
        }
        let Some(reading) = reading else {
            return;
        };
        let mode = autopilot::after_run(self.settings.autopilot, self.settings.autopilot_apply);
        if mode == AfterRun::ReadOnly {
            self.autopilot.read_only = Some(reading);
            return;
        }
        let cache = self.autopilot_cache();
        let f10_texture = crate::runs::f10_value(&self.settings, &self.paths, "texture_detail");
        let cx = autopilot::Context {
            settings: &self.settings,
            switches,
            pc: self.autopilot_pc(),
            cache_present: has_entries(&cache),
            versions: versions.as_deref(),
            f10_texture: f10_texture.as_deref(),
        };
        let fixes = &self.settings.autopilot_fixes;
        let outcome = autopilot::decide(&reading, fixes, &cx, fmt::now());
        let potato_held = autopilot::held_by_potato(&reading, fixes, &cx);
        if outcome == Outcome::Quiet {
            return;
        }
        // "Not now" stays said, for each cause and change.
        if let Outcome::Change(fix) = &outcome
            && autopilot::declined(&self.settings.autopilot_declined, fix)
        {
            return;
        }
        let change = matches!(outcome, Outcome::Change(_));
        self.autopilot.shown = Some(Shown {
            reading,
            outcome,
            state: State::Offered,
            switches: switches.to_vec(),
            versions,
            f10_texture,
            potato_held,
        });
        if change && mode == AfterRun::Make {
            self.autopilot_apply(ctx);
        }
    }

    /// Makes the change the notice offers, planned again against the
    /// settings as they are now, so Undo puts back the exact value before.
    fn autopilot_apply(&mut self, ctx: &egui::Context) {
        let Some(shown) = &self.autopilot.shown else {
            return;
        };
        let Outcome::Change(offered) = &shown.outcome else {
            return;
        };
        let cache = self.autopilot_cache();
        let fix = autopilot::ready(
            offered,
            &self.settings.autopilot_fixes,
            &autopilot::Context {
                settings: &self.settings,
                switches: &shown.switches,
                pc: self.autopilot_pc(),
                cache_present: has_entries(&cache),
                versions: shown.versions.as_deref(),
                f10_texture: shown.f10_texture.as_deref(),
            },
            fmt::now(),
        );
        let state = match fix {
            None => State::Stale,
            Some(fix) => match self.autopilot_make(&fix, &cache) {
                Ok(()) => {
                    autopilot::keep(&mut self.settings.autopilot_fixes, fix.clone());
                    self.toast(
                        ctx,
                        Icon::Spark,
                        GOOD,
                        format!("Autopilot: {}", fix.change().trim_end_matches('.')),
                    );
                    State::Made(fix)
                }
                Err(e) => State::Failed(e),
            },
        };
        if let Some(shown) = &mut self.autopilot.shown {
            shown.state = state;
        }
    }

    /// Makes `fix`: a setting, or the cache renamed aside (the older copy
    /// aside, if any, deleted on a thread of its own).
    fn autopilot_make(&mut self, fix: &Fix, cache: &Path) -> Result<(), String> {
        if fix.knob != Knob::Cache {
            fix.apply(&mut self.settings);
            return Ok(());
        }
        if self.autopilot_busy() {
            return Err("The game or a shader prep is using the cache, so nothing changed.".into());
        }
        let set = autopilot::set_aside(cache, fix.at);
        self.autopilot.aside = None;
        let old = set.map_err(|e| {
            format!("The shader cache could not be set aside ({e}), so nothing changed.")
        })?;
        if let Some(old) = old {
            let _ = std::thread::Builder::new()
                .name("cache-aside-old".into())
                .spawn(move || {
                    let _ = std::fs::remove_dir_all(old);
                });
        }
        Ok(())
    }

    /// Undoes the fix at `i` of the kept ones: the exact value before it.
    /// For the cache, what it says is what is where afterwards.
    fn autopilot_undo(&mut self, i: usize) -> Result<String, String> {
        let fix = self
            .settings
            .autopilot_fixes
            .get(i)
            .cloned()
            .ok_or("That change is no longer kept.")?;
        let mut words = fix.undone_words();
        if fix.knob == Knob::Cache {
            if self.autopilot_busy() {
                return Err("Close the game, or wait for the shader prep: they use the cache.".into());
            }
            let back = autopilot::put_back(&self.autopilot_cache(), fmt::now());
            self.autopilot.aside = None;
            // The copy from before is in place: the undo is made, whatever
            // became of the cache made since.
            if let Some(note) = back.map_err(|e| e.words())?.note() {
                words = format!("{words} {note}");
            }
        } else {
            fix.undo(&mut self.settings);
        }
        if let Some(kept) = self.settings.autopilot_fixes.get_mut(i) {
            kept.undone = true;
        }
        Ok(words)
    }

    /// Whether the kept fix at `i` has an Undo now.
    fn autopilot_undoable(&self, i: usize, aside: bool) -> bool {
        !self.autopilot_busy() && autopilot::undoable(&self.settings.autopilot_fixes, i, aside)
    }

    /// What the notice after the last run says, for its problem entry
    /// (none: Autopilot said nothing).
    pub(super) fn autopilot_said(&self) -> Option<crate::problems::entry::Autopilot> {
        let (reading, suggested) = match (&self.autopilot.shown, &self.autopilot.read_only) {
            (Some(shown), _) => (
                &shown.reading,
                match &shown.outcome {
                    Outcome::Change(fix) => fix.change(),
                    _ => autopilot::help(&shown.reading, &self.autopilot_pc()),
                },
            ),
            (None, Some(reading)) => (reading, autopilot::help(reading, &self.autopilot_pc())),
            (None, None) => return None,
        };
        Some(crate::problems::entry::Autopilot {
            cause: reading.cause.title().to_owned(),
            what: reading.what.clone(),
            suggested,
            crash: reading.cause.is_crash(),
            start: matches!(reading.cause, Cause::StartFailed | Cause::MissingFile),
        })
    }

    /// The notice on the Play page after a run Autopilot read.
    pub(super) fn autopilot_notice(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "preview")]
        self.autopilot_preview(&ui.ctx().clone());
        if !self.settings.autopilot {
            return;
        }
        let Some(shown) = &self.autopilot.shown else {
            return;
        };
        let pc = self.autopilot_pc();
        let help = autopilot::help(&shown.reading, &pc);
        let crash = shown.reading.cause.is_crash();
        let busy = self.autopilot_busy();
        // The kept fix this notice made, for its Undo.
        let made = match &shown.state {
            State::Made(fix) => self
                .settings
                .autopilot_fixes
                .iter()
                .rposition(|f| f.at == fix.at && f.step == fix.step && f.cause == fix.cause),
            _ => None,
        };
        // Looked for only when this notice's Undo depends on it.
        let cache_made =
            made.is_some() && matches!(&shown.state, State::Made(f) if f.knob == Knob::Cache);
        let aside = cache_made && self.autopilot_aside(ui.ctx().input(|i| i.time));
        let Some(shown) = &self.autopilot.shown else {
            return;
        };
        let can_undo = made.is_some_and(|i| self.autopilot_undoable(i, aside));
        let offered = match (&shown.outcome, &shown.state) {
            (Outcome::Change(fix), State::Offered) => Some(fix),
            _ => None,
        };
        let mut act = None;

        let plain = |ui: &mut egui::Ui, text: &str, colour: egui::Color32| {
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(colour)).wrap());
        };
        let tone = match &shown.state {
            State::Made(_) | State::Undone(Ok(_)) => NoticeTone::Ok,
            _ if crash => NoticeTone::Warn,
            _ => NoticeTone::Neutral,
        };
        notice_with(
            ui,
            "autopilot",
            tone,
            "Autopilot",
            shown.reading.cause.title(),
            |ui| {
                plain(ui, &shown.reading.what, SOFT);
                ui.add_space(2.0);
                match (&shown.outcome, &shown.state) {
                    (_, State::Undone(Ok(words))) => ok_line(ui, &format!("Undone. {words}")),
                    (_, State::Undone(Err(e))) => bad_line(ui, e),
                    (_, State::Failed(e)) => {
                        bad_line(ui, e);
                        plain(ui, &format!("What helps: {help}"), WEAK);
                    }
                    (_, State::Stale) => plain(
                        ui,
                        "Nothing changed: the settings changed since, and this no longer applies to them.",
                        SOFT,
                    ),
                    (_, State::Made(fix)) => {
                        icon_line(
                            ui,
                            Icon::Spark,
                            &format!("Changed for the next start: {}", fix.change()),
                            ACCENT,
                        );
                        plain(ui, fix.step.why(), WEAK);
                    }
                    (Outcome::Change(fix), State::Offered) => {
                        icon_line(
                            ui,
                            Icon::Spark,
                            &format!("Suggested for the next start: {}", fix.change()),
                            ACCENT,
                        );
                        plain(ui, fix.step.why(), WEAK);
                    }
                    (Outcome::LadderEnd(tried), _) => {
                        plain(
                            ui,
                            "Autopilot already made every change it has for this, one per run:",
                            SOFT,
                        );
                        for fix in tried {
                            let when = fmt::date(fix.at);
                            let undone = if fix.undone { ", undone since" } else { "" };
                            icon_line(
                                ui,
                                Icon::Check,
                                &format!("{} ({when}{undone})", fix.change().trim_end_matches('.')),
                                WEAK,
                            );
                        }
                        let more = if shown.potato_held {
                            "Nothing more to change while potato mode is on: the next change would take \
                             back what it lowered."
                        } else {
                            "Nothing more to change."
                        };
                        plain(ui, &format!("{more} What helps next: {help}"), TEXT);
                    }
                    _ if shown.potato_held => plain(
                        ui,
                        &format!(
                            "Potato mode is on, and the change Autopilot has for this would take back \
                             what it lowered, so it is not offered. {help}"
                        ),
                        TEXT,
                    ),
                    _ if crash => plain(
                        ui,
                        &format!("No setting is known to fix this. {help}"),
                        TEXT,
                    ),
                    _ => plain(ui, &help, SOFT),
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(fix) = offered {
                        let apply = button(ui, Some(Icon::Check), "Apply", true, !busy);
                        let apply = if busy {
                            apply.on_disabled_hover_text("Close the game, or wait for the shader prep, first.")
                        } else if fix.knob == Knob::Cache {
                            apply.on_hover_text(
                                "Renames the cache aside; nothing is deleted. Undo puts it back.",
                            )
                        } else {
                            apply.on_hover_text(format!(
                                "Sets {} to {}. Undo puts back {}.",
                                fix.knob.label().to_lowercase(),
                                fix.knob.words(&fix.to),
                                fix.knob.words(&fix.from)
                            ))
                        };
                        if apply.clicked() {
                            act = Some(Act::Apply);
                        }
                        if button(ui, None, "Not now", false, true).clicked() {
                            act = Some(Act::NotNow);
                        }
                    } else if made.is_some() {
                        if button(ui, Some(Icon::Check), "Keep it", true, true).clicked() {
                            act = Some(Act::Hide);
                        }
                        let undo = button(ui, None, "Undo", false, can_undo).on_hover_text(
                            match &shown.state {
                                State::Made(fix) if fix.knob == Knob::Cache => {
                                    "Puts the cache from before back in place".to_owned()
                                }
                                State::Made(fix) => {
                                    format!("Puts back {}", fix.knob.words(&fix.from))
                                }
                                _ => String::new(),
                            },
                        );
                        if undo.clicked()
                            && let Some(i) = made
                        {
                            act = Some(Act::Undo(i));
                        }
                    } else if button(ui, None, "OK", false, true).clicked() {
                        act = Some(Act::Hide);
                    }
                });
                if offered.is_some() {
                    let words = "Nothing changes until you click Apply. Not now: not offered again.";
                    plain(ui, words, FAINT);
                } else if made.is_some() {
                    plain(ui, "One change a run at most. Its last changes are on Tools.", FAINT);
                }
            },
        );

        match act {
            Some(Act::Apply) => self.autopilot_apply(&ui.ctx().clone()),
            Some(Act::Undo(i)) => {
                let result = self.autopilot_undo(i);
                if let Some(shown) = &mut self.autopilot.shown {
                    shown.state = State::Undone(result);
                }
            }
            Some(Act::NotNow) => {
                if let Some(Shown {
                    outcome: Outcome::Change(fix),
                    ..
                }) = self.autopilot.shown.take()
                {
                    autopilot::decline(&mut self.settings.autopilot_declined, &fix);
                }
            }
            Some(Act::Hide) => self.autopilot.shown = None,
            None => {}
        }
    }

    /// The Tools page's card: the switch, making changes without asking
    /// while it is on, the offers said "Not now" to, and the last changes
    /// with Undo.
    pub(super) fn autopilot_card(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "preview")]
        self.autopilot_preview(&ui.ctx().clone());
        // Looked for only when a cache fix's Undo depends on it.
        let aside = self
            .settings
            .autopilot_fixes
            .iter()
            .any(|f| f.knob == Knob::Cache && !f.undone)
            && self.autopilot_aside(ui.ctx().input(|i| i.time));
        let now = fmt::now();
        let mut act = None;
        card(ui, Icon::Spark, "Automatic help", |ui| {
            setting(ui, "Autopilot", "Offers one fix after a crash or a slow run.", |ui| {
                if toggle(ui, &mut self.settings.autopilot).changed() && !self.settings.autopilot {
                    // Off takes its changes without asking, and its notice, with it.
                    self.settings.autopilot_apply = false;
                    self.autopilot.ask_apply.cancel();
                    self.autopilot.shown = None;
                }
            });
            if self.settings.autopilot {
                let mut shown =
                    askfirst::shown_on(self.settings.autopilot_apply, self.autopilot.ask_apply);
                setting(
                    ui,
                    "Make changes without asking",
                    "Makes its one fix at once. Every change has Undo.",
                    |ui| {
                        if toggle(ui, &mut shown).clicked() {
                            askfirst::ask_click(
                                &mut self.settings.autopilot_apply,
                                &mut self.autopilot.ask_apply,
                            );
                        }
                    },
                );
                askfirst::asked(
                    ui,
                    &mut self.settings.autopilot_apply,
                    &mut self.autopilot.ask_apply,
                    "After a crash or a slow run, Autopilot will change a setting or the shader \
                     cache by itself. Every change has Undo.",
                    "Let it change",
                );
            }
            let declined = self.settings.autopilot_declined.len();
            if declined > 0 {
                ui.horizontal_wrapped(|ui| {
                    let words = if declined == 1 {
                        "1 offer you said Not now to is not shown again.".to_owned()
                    } else {
                        format!("{declined} offers you said Not now to are not shown again.")
                    };
                    ui.label(RichText::new(words).size(12.5).color(WEAK));
                    if button(ui, None, "Show them again", false, true).clicked() {
                        self.settings.autopilot_declined.clear();
                    }
                });
            }
            widgets::divider(ui);
            let fixes = &self.settings.autopilot_fixes;
            if fixes.is_empty() {
                ui.label(RichText::new("No changes yet.").size(12.5).color(FAINT));
                return;
            }
            ui.label(widgets::caps_job(
                "Last changes, newest first",
                display_strong(10.5),
                WEAK,
            ));
            ui.add_space(2.0);
            for (i, fix) in fixes.iter().enumerate().rev().take(LISTED) {
                let undoable = !self.autopilot_busy() && autopilot::undoable(fixes, i, aside);
                egui::Frame::new()
                    .fill(WELL)
                    .stroke(egui::Stroke::new(1.0, HAIRLINE))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let room = (ui.available_width() - 110.0).max(200.0);
                            ui.vertical(|ui| {
                                ui.set_width(room);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(fix.change().trim_end_matches('.'))
                                            .size(13.0)
                                            .color(if fix.undone { WEAK } else { TEXT })
                                            .strong(),
                                    );
                                    if fix.undone {
                                        chip(ui, "Undone", WEAK);
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}",
                                        fix.cause.title(),
                                        fmt::ago(fix.at, now)
                                    ))
                                    .size(12.0)
                                    .color(WEAK),
                                )
                                .on_hover_text(fmt::date(fix.at));
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !fix.undone
                                        && button(ui, None, "Undo", false, undoable)
                                            .on_hover_text(if fix.knob == Knob::Cache {
                                                "Puts the cache from before back in place"
                                                    .to_owned()
                                            } else {
                                                format!("Puts back {}", fix.knob.words(&fix.from))
                                            })
                                            .clicked()
                                    {
                                        act = Some(Act::Undo(i));
                                    }
                                },
                            );
                        });
                    });
            }
        });
        if let Some(Act::Undo(i)) = act {
            let result = self.autopilot_undo(i);
            // The Play page's notice follows, when it is about this fix.
            if let Some(shown) = &mut self.autopilot.shown
                && let State::Made(fix) = &shown.state
                && self
                    .settings
                    .autopilot_fixes
                    .get(i)
                    .is_some_and(|f| f.at == fix.at && f.step == fix.step)
            {
                shown.state = State::Undone(result.clone());
            }
            let ctx = ui.ctx().clone();
            match result {
                Ok(words) => self.toast(&ctx, Icon::Check, GOOD, format!("Undone. {words}")),
                Err(e) => self.toast(&ctx, Icon::Warn, BAD, e),
            }
        }
    }

    /// `LARPCITY_PREVIEW_AUTOPILOT=offer|change|end|nothing`: the notice
    /// after a run that ended with a device removal on the stand-in AMD card,
    /// with Series S offered (the default) or made without asking (`change`),
    /// with that cause's ladder used up, or a crash with nothing to change;
    /// and a few changes in the Tools page's list. Read by the real reader
    /// from a log tail written here.
    #[cfg(feature = "preview")]
    fn autopilot_preview(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.autopilot.previewed, true) {
            return;
        }
        use crate::autopilot::Step;
        let Ok(kind) = std::env::var("LARPCITY_PREVIEW_AUTOPILOT") else {
            return;
        };
        let now = fmt::now();
        let fix = |at: u64, cause, step, knob, from: &str, to: &str, undone| Fix {
            at,
            cause,
            step,
            knob,
            from: from.into(),
            to: to.into(),
            undone,
        };
        self.settings.autopilot_fixes = vec![
            fix(
                now - 9 * 86_400,
                Cause::CompilerCrash,
                Step::FewerThreads,
                Knob::CompileThreads,
                "high",
                "low",
                false,
            ),
            fix(
                now - 4 * 86_400,
                Cause::CardLimit,
                Step::RenderSize,
                Knob::RenderSize,
                "",
                "performance",
                true,
            ),
            fix(
                now - 2 * 3_600,
                Cause::Pacing,
                Step::EvenPacing,
                Knob::EvenPacing,
                "off",
                "on",
                false,
            ),
        ];
        // Settings that match the seeded history, so its Undo buttons put something back.
        self.settings.compile_threads = "low".into();
        self.settings.even_pacing = true;
        let (code, tail) = match kind.as_str() {
            "nothing" => (
                0x8000_0003_u32 as i32,
                "larp: unhandled exception 0x80000003 at larp-image-1.0.2.1.dll+0x2215c35\n  known cause: the \
                 title's 30-second watchdog ended the run because its main loop stood still (usually pipelines \
                 compiling for the first time, or a slow disk)\n  what helps: start again: the pipelines compiled \
                 so far are kept (docs/troubleshooting-and-crashes.md, +0x2215c35)",
            ),
            _ => (
                0x887A_0005_u32 as i32,
                "larp           build v1.3.0-amd (AMD build), commit 0123456789ab\ngpu            AMD Radeon RX \
                 9070 XT (vendor 0x1002, device 0x7550), driver 32.0.21001.9005, 16304 MB of its own memory\n\
                 2026-12-11T20:41:07.112Z ERROR larp_gpu::host: host GPU device removed after a submission of 3 \
                 lists\nlarp: host GPU failure: host GPU device removed after a submission of 3 lists; device \
                 removed: The GPU will not respond to more commands. (0x887A0006)",
            ),
        };
        self.settings.autopilot = true;
        self.settings.autopilot_apply = kind == "change";
        if kind == "end" {
            self.settings.console = "series-s".into();
            self.settings.extra_env = "LARP_TEXTURE_DETAIL=1".into();
            let mut end = vec![
                fix(
                    now - 3 * 86_400,
                    Cause::DeviceRemoved,
                    Step::SeriesS,
                    Knob::Console,
                    "",
                    "series-s",
                    false,
                ),
                fix(
                    now - 86_400,
                    Cause::DeviceRemoved,
                    Step::TextureDetail,
                    Knob::Var("LARP_TEXTURE_DETAIL"),
                    "",
                    "1",
                    false,
                ),
            ];
            self.settings.autopilot_fixes.append(&mut end);
        }
        if let Ok(mut lines) = self.game.lines.lock() {
            lines.clear();
            lines.extend(tail.lines().map(str::to_owned));
        }
        self.autopilot_after_run(
            ctx,
            &Phase::Ended {
                code: Some(code),
                zip: None,
                after: std::time::Duration::from_secs(1520),
            },
            1520,
            false,
            &[
                ("console".into(), "auto".into()),
                ("upscaler_scale".into(), "balanced".into()),
            ],
        );
    }
}

/// The first 64 KiB of `path` (empty when it cannot be read).
fn read_head(path: &Path) -> String {
    use std::io::Read;
    let mut head = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(64 * 1024).read_to_end(&mut head);
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// Whether `dir` is a folder with anything in it.
fn has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}
