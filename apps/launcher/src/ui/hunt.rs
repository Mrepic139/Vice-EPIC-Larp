//! The mod hunt in the window (`crate::hunt`): its offer after a crash, its
//! notice on the Play page round by round, its button on the Mods card, and
//! the hold on switching mods while it goes. Everything it does happens on
//! a click or when a round's game has ended: nothing while the game runs.

use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::theme::*;
use super::widgets::{Icon, NoticeTone, button, icon_line, notice, notice_with};
use super::{App, Page, RunKind};
use crate::hunt::{self, Answer, AtStart, Outcome, Saved, Step};
use crate::modman;
use crate::run::{self, Phase};

/// Where the mods' switches are, in a sentence: the Mods card on the Play
/// page (Classic), or Your mods on the Mods page (Glass).
fn mods_card_place() -> &'static str {
    if super::glass::on() { "under Your mods on the Mods page" } else { "on the Mods card" }
}

/// Something that happened the player should know of, shown above the hunt.
#[derive(Clone, Debug)]
struct Note {
    tone: NoticeTone,
    title: String,
    body: String,
}

#[derive(Default)]
pub struct HuntView {
    /// The hunt going, as its notes keep it.
    saved: Option<Saved>,
    /// The last run crashed with two or more mods on: the hunt is offered.
    offer: bool,
    note: Option<Note>,
    /// The notes could not be read or kept aside: no hunt starts this
    /// session, so they are not written over.
    blocked: Option<String>,
    /// A preview's stand-in hunt (`LARPCITY_PREVIEW_HUNT`): nothing on the
    /// disk is touched.
    preview: bool,
}

/// What the notice's buttons do.
enum Act {
    Begin,
    NotNow,
    Round,
    Answer(Answer),
    TurnOff(String),
    Finish,
}

fn list(names: &[String]) -> String {
    names.join(", ")
}

impl App {
    fn hunt_file(&self) -> PathBuf {
        hunt::notes(&self.paths.root)
    }

    fn hunt_dirs(&self) -> Vec<PathBuf> {
        modman::mod_dirs(&self.paths.root)
    }

    fn hunt_note(&mut self, tone: NoticeTone, title: &str, body: impl Into<String>) {
        self.hunt.note = Some(Note { tone, title: title.to_owned(), body: body.into() });
    }

    /// Whether a hunt is going (its end not yet answered).
    pub(super) fn hunt_going(&self) -> bool {
        self.hunt.saved.is_some()
    }

    /// The round being played, for the play bar: its number, the mods on
    /// and how many the player has.
    pub(super) fn hunt_round_words(&self) -> Option<String> {
        let saved = self.hunt.saved.as_ref()?;
        let h = saved.hunt.current()?;
        Some(format!(
            "Round {}: {} of your {} mods on for this start. They all come back on when the game closes.",
            saved.hunt.round,
            saved.hunt.on_in(h).len(),
            saved.hunt.mine.len()
        ))
    }

    /// Whether the mods load in a normal start: the Mod Menu switch is on
    /// and no extra variable turns them all off.
    pub(super) fn mods_load(&self) -> bool {
        self.settings.mod_menu
            && self
                .settings
                .environment(&self.paths)
                .iter()
                .rev()
                .find(|(k, _)| k.eq_ignore_ascii_case("LARP_NO_MODS"))
                .is_none_or(|(_, v)| v.trim() != "1")
    }

    /// While a switch of mods must wait (an update, or the hunt): says so,
    /// and true.
    pub(super) fn mods_held(&mut self, ctx: &egui::Context) -> bool {
        if self.update_holds_mods(ctx) {
            return true;
        }
        if !self.hunt_going() {
            return false;
        }
        self.toast(
            ctx,
            Icon::Clock,
            WARN,
            "The mod hunt is going: your mods stay as they are until it ends (Play page)",
        );
        true
    }

    /// At the launcher's start: a hunt going, and a round cut short put
    /// back first (the launcher or the PC died during it).
    pub(super) fn hunt_at_start(&mut self) {
        #[cfg(feature = "preview")]
        if let Ok(kind) = std::env::var("LARPCITY_PREVIEW_HUNT") {
            preview(self, &kind);
            return;
        }
        let file = self.hunt_file();
        match hunt::at_start(&file, &self.hunt_dirs()) {
            AtStart::Nothing => {}
            AtStart::Going { saved, restored, problems } => {
                if restored {
                    let mut body = "The launcher closed during a round of the mod hunt. The mods that round turned off \
                                    are back on, and the round can be played again."
                        .to_owned();
                    for p in &problems {
                        body.push(' ');
                        body.push_str(p);
                    }
                    let tone = if problems.is_empty() { NoticeTone::Ok } else { NoticeTone::Warn };
                    self.hunt_note(tone, "Your mods are back", body);
                } else if !problems.is_empty() {
                    self.hunt_note(NoticeTone::Warn, "The mod hunt", problems.join(" "));
                }
                self.hunt.saved = Some(saved);
            }
            AtStart::Damaged { why, kept } => {
                let body = match kept {
                    Ok(to) => format!(
                        "They are kept as {}, and no mod was touched. What was wrong: {why}. Check your mods {}.",
                        to.display(),
                        mods_card_place()
                    ),
                    Err(e) => {
                        self.hunt.blocked = Some(format!("{} could not be moved aside ({e}).", file.display()));
                        format!(
                            "No mod was touched. What was wrong: {why}. They could not be moved aside ({e}): move \
                             or delete {} to start a new hunt.",
                            file.display()
                        )
                    }
                };
                self.hunt_note(NoticeTone::Warn, "The mod hunt's notes were damaged", body);
            }
            AtStart::Unreadable(e) => {
                self.hunt.blocked = Some(format!("{} could not be read ({e}).", file.display()));
                self.hunt_note(
                    NoticeTone::Warn,
                    "The mod hunt's notes could not be read",
                    format!(
                        "{} could not be read ({e}): no mod was touched, and no hunt starts this time. \
                         Close what holds it and start ViceLarp again.",
                        file.display()
                    ),
                );
            }
        }
    }

    /// After a normal run: a crash with two or more mods on offers the hunt.
    pub(super) fn hunt_offer_after(&mut self, phase: &Phase) {
        self.hunt.offer = false;
        let Phase::Ended { code, .. } = phase else {
            return;
        };
        if self.hunt_going() || self.hunt.blocked.is_some() || !self.mods_load() {
            return;
        }
        let lines: Vec<String> = self.game.lines.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default();
        if hunt::outcome(*code, self.game.stopped(), &lines) != Outcome::Crashed {
            return;
        }
        self.refresh_mods();
        self.hunt.offer = self.mods.iter().filter(|m| m.enabled).count() >= 2;
    }

    /// The crash was answered another way (a mod on trial was turned off):
    /// the hunt is not offered for it too.
    pub(super) fn hunt_offer_drop(&mut self) {
        self.hunt.offer = false;
    }

    /// The hunt begins (the offer taken, or the Mods card's button): its
    /// notes are written, and the first round waits for the player.
    pub(super) fn hunt_begin(&mut self, ctx: &egui::Context) {
        self.hunt.offer = false;
        if self.hunt.preview || self.hunt_going() {
            return;
        }
        if let Some(why) = self.hunt.blocked.clone() {
            self.hunt_note(NoticeTone::Warn, "The mod hunt cannot start", why);
            return;
        }
        if !self.mods_load() {
            self.hunt_note(
                NoticeTone::Warn,
                "The mod hunt cannot start",
                format!(
                    "Mods are off (the Mod Menu switch {}, or LARP_NO_MODS under Tools > Game variables), so no mod can \
                     be the one.",
                    mods_card_place()
                ),
            );
            return;
        }
        if self.update_holds_mods(ctx) {
            return;
        }
        self.refresh_mods();
        let on: Vec<String> = self.mods.iter().filter(|m| m.enabled).map(|m| m.display.clone()).collect();
        let Some(h) = hunt::Hunt::new(&on, &hunt::needs_of(&self.mods)) else {
            self.toast(ctx, Icon::Info, WEAK, "The mod hunt needs two or more mods on");
            return;
        };
        let saved = Saved { hunt: h, renamed: Vec::new() };
        if let Err(e) = hunt::save(&self.hunt_file(), &saved) {
            self.hunt_note(
                NoticeTone::Warn,
                "The mod hunt cannot start",
                format!("Its notes could not be written ({e}). No mod was touched."),
            );
            return;
        }
        self.hunt.note = None;
        self.hunt.saved = Some(saved);
        self.go(Page::Play, ctx);
    }

    /// Starts the next round: its mods off on the disk, then the game.
    fn hunt_round(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.hunt.saved.clone() else {
            return;
        };
        if self.hunt.preview || !self.can_start_now(ctx) {
            return;
        }
        if !self.mods_load() {
            self.hunt_note(
                NoticeTone::Warn,
                "The round did not start",
                format!(
                    "Mods are off (the Mod Menu switch {}, or LARP_NO_MODS under Tools > Game variables), so the round \
                     would tell nothing. Turn them on, or stop the hunt.",
                    mods_card_place()
                ),
            );
            return;
        }
        match hunt::begin_round(&self.hunt_file(), &self.hunt_dirs(), &saved) {
            Ok(running) => {
                self.hunt.note = None;
                self.hunt.saved = Some(running);
                // The player's settings, but a timing run stays for the
                // next normal start.
                // (The graphics rows as variables: a round writes nothing into the F10 menu's file.)
                let settings = crate::config::Settings { card_times: false, live_as_env: true, ..self.settings.clone() };
                self.run_switches = None;
                run::start_as(
                    std::sync::Arc::clone(&self.game),
                    self.paths.clone(),
                    settings,
                    run::Mode::Hunt,
                    self.wake.clone(),
                );
                self.run_kind = RunKind::Hunt;
                self.run_open = true;
                self.problems_at_launch(Some("mod hunt round"));
                self.toast(ctx, Icon::Play, GOOD, "Starting the game for this round of the mod hunt");
            }
            Err((back, why)) => {
                self.hunt.saved = Some(*back);
                self.hunt_note(NoticeTone::Warn, "The round did not start", why);
                self.refresh_mods();
            }
        }
    }

    /// A round's game ended (or did not start): its mods go back on, and
    /// the hunt takes what happened.
    pub(super) fn hunt_round_ended(&mut self, ctx: &egui::Context, phase: &Phase) {
        let Some(saved) = self.hunt.saved.clone() else {
            // Stopped during the round: everything went back then.
            self.refresh_mods();
            return;
        };
        if self.hunt.preview {
            return;
        }
        let outcome = match phase {
            Phase::Ended { code, .. } => {
                let lines: Vec<String> =
                    self.game.lines.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default();
                hunt::outcome(*code, self.game.stopped(), &lines)
            }
            _ => Outcome::NotRun,
        };
        let (next, problems) = hunt::end_round(&self.hunt_file(), &self.hunt_dirs(), &saved, outcome);
        self.hunt.saved = Some(next);
        self.refresh_mods();
        if !problems.is_empty() {
            self.hunt_note(NoticeTone::Warn, "Not every mod could be put back", problems.join(" "));
        } else {
            match outcome {
                Outcome::Crashed => self.toast(ctx, Icon::Check, GOOD, "Crash noted. Your mods are back as they were."),
                Outcome::Clean => self.toast(ctx, Icon::Check, GOOD, "Your mods are back as they were"),
                Outcome::NotRun => self.toast(
                    ctx,
                    Icon::Warn,
                    WARN,
                    "The game did not get as far as the mods: the round can be played again",
                ),
            }
        }
        self.go(Page::Play, ctx);
    }

    fn hunt_act(&mut self, ctx: &egui::Context, act: Act) {
        if self.hunt.preview {
            return;
        }
        match act {
            Act::Begin => self.hunt_begin(ctx),
            Act::NotNow => self.hunt.offer = false,
            Act::Round => self.hunt_round(ctx),
            Act::Answer(a) => {
                let Some(saved) = &self.hunt.saved else { return };
                let (next, problem) = hunt::answer(&self.hunt_file(), saved, a);
                self.hunt.saved = Some(next);
                if let Some(p) = problem {
                    self.hunt_note(NoticeTone::Warn, "The mod hunt", p);
                }
            }
            Act::TurnOff(name) => {
                if self.update_holds_mods(ctx) {
                    return;
                }
                match hunt::turn_off(&self.hunt_dirs(), &name) {
                    Ok(()) => {
                        self.hunt_finish(ctx);
                        let back = if super::glass::on() {
                            format!("{name} is off. Your mods, on the Mods page, turns it back on.")
                        } else {
                            format!("{name} is off. The Mods card turns it back on.")
                        };
                        self.toast(ctx, Icon::Check, GOOD, back);
                    }
                    Err(why) => self.hunt_note(NoticeTone::Warn, &format!("{name} could not be turned off"), why),
                }
                self.refresh_mods();
            }
            Act::Finish => self.hunt_finish(ctx),
        }
    }

    /// The hunt is stopped or over: every mod back as the player had it.
    fn hunt_finish(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.hunt.saved.clone() else {
            return;
        };
        let stopped = !saved.hunt.done();
        match hunt::finish(&self.hunt_file(), &self.hunt_dirs(), &saved) {
            Ok(problems) => {
                self.hunt.saved = None;
                if problems.is_empty() {
                    if stopped {
                        self.toast(ctx, Icon::Check, GOOD, "Mod hunt stopped: your mods are as you had them");
                    }
                } else {
                    self.hunt_note(NoticeTone::Warn, "The mod hunt", problems.join(" "));
                }
            }
            Err((back, problems)) => {
                self.hunt.saved = Some(*back);
                self.hunt_note(NoticeTone::Warn, "Not every mod could be put back", problems.join(" "));
            }
        }
        self.refresh_mods();
    }

    /// A hunt is under way: its step on the Play page is what comes next.
    pub(super) fn hunt_under_way(&self) -> bool {
        self.hunt.saved.is_some()
    }

    /// The Play page's notices: a note, the offer, or the hunt's step.
    pub(super) fn hunt_notice(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(note) = self.hunt.note.clone()
            && notice(ui, "mod-hunt-note", note.tone, &note.title, &note.body, &["OK"]).is_some()
        {
            self.hunt.note = None;
        }
        let can_play = self.ready() && !self.game.phase().busy();
        let busy = self.game.phase().busy();
        let mut act = None;
        let plain = |ui: &mut egui::Ui, text: &str, colour: egui::Color32| {
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(colour)).wrap());
        };
        let Some(saved) = &self.hunt.saved else {
            if self.hunt.offer {
                let n = self.mods.iter().filter(|m| m.enabled).count();
                notice_with(ui, "mod-hunt", NoticeTone::Warn, "Mod hunt", "Find the mod that crashes?", |ui| {
                    plain(
                        ui,
                        &format!(
                            "The game crashed with {n} mods on. The launcher can find the one to blame: each round \
                             starts the game once with half of them off, and puts them all back when it closes."
                        ),
                        SOFT,
                    );
                    plain(ui, "Nothing is saved or deleted; you can stop at any time.", WEAK);
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, Some(Icon::Spark), "Find the mod", true, true).clicked() {
                            act = Some(Act::Begin);
                        }
                        if button(ui, None, "Not now", false, true).clicked() {
                            act = Some(Act::NotNow);
                        }
                    });
                });
            }
            if let Some(act) = act {
                self.hunt_act(&ctx, act);
            }
            return;
        };
        let h = &saved.hunt;
        let (tone, title) = match &h.step {
            Step::Ready(_) => (NoticeTone::Neutral, format!("Round {}: ready", h.round)),
            Step::Running(_) => (NoticeTone::Neutral, format!("Round {} is being played", h.round)),
            Step::Asking(_) => (NoticeTone::Neutral, "Did the game run long enough?".to_owned()),
            Step::Found(name) => (NoticeTone::Ok, format!("Found it: {name}")),
            Step::TakesTwo => (NoticeTone::Warn, "It takes two or more mods together".to_owned()),
        };
        notice_with(ui, "mod-hunt", tone, "Mod hunt", &title, |ui| {
            if let Some(half) = h.current() {
                let (on, off) = (h.on_in(half), h.off_in(half));
                match h.step {
                    Step::Ready(_) => plain(
                        ui,
                        &format!(
                            "For this start only, {} of your {} mods are on and the rest are off. They all come back \
                             on when the game closes. Play until it crashes, or as long as it usually takes to.",
                            on.len(),
                            h.mine.len()
                        ),
                        SOFT,
                    ),
                    Step::Running(_) => plain(
                        ui,
                        "When the game closes, your mods are put back and the launcher asks how it went.",
                        SOFT,
                    ),
                    _ => plain(
                        ui,
                        "It closed without a crash. If you played as long as it usually takes to crash, these mods \
                         are fine. Quitting early proves nothing: then try this half again.",
                        SOFT,
                    ),
                }
                ui.add_space(2.0);
                icon_line(ui, Icon::Check, &format!("On: {}", list(&on)), GOOD);
                icon_line(ui, Icon::Cross, &format!("Off for this start: {}", list(&off)), WEAK);
                let left = h.suspects.len();
                plain(ui, &format!("{left} mods could still be the one."), WEAK);
            } else if let Step::Found(name) = &h.step {
                plain(
                    ui,
                    &format!(
                        "The game crashed with {name} on and ran without it. Your mods are back as you had them. \
                         Turn {name} off to play without it, or keep it on (a newer version of it may be fixed)."
                    ),
                    SOFT,
                );
            } else {
                plain(
                    ui,
                    &format!(
                        "Each half of your mods ran well on its own, so no single mod is to blame: the crash comes \
                         with mods together, or not every time. Your mods are back as you had them. Turning a few \
                         off at a time {} finds them; safe mode shows whether it crashes with none.",
                        mods_card_place()
                    ),
                    SOFT,
                );
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                match &h.step {
                    Step::Ready(_) => {
                        let start = button(ui, Some(Icon::Play), &format!("Start round {}", h.round), true, can_play);
                        let start = if can_play {
                            start.on_hover_text("Turns the mods listed off, starts the game, and puts them back when it closes")
                        } else {
                            start.on_disabled_hover_text("Close the game first, or pick the game folder")
                        };
                        if start.clicked() {
                            act = Some(Act::Round);
                        }
                    }
                    Step::Asking(_) => {
                        if button(ui, Some(Icon::Check), "It ran fine", true, true).clicked() {
                            act = Some(Act::Answer(Answer::RanFine));
                        }
                        if button(ui, None, "I quit before it crashed: try this half again", false, true).clicked() {
                            act = Some(Act::Answer(Answer::QuitEarly));
                        }
                    }
                    Step::Found(name) => {
                        if button(ui, None, "Turn it off", true, !busy)
                            .on_hover_text(format!("Turns {name} off, and only it"))
                            .clicked()
                        {
                            act = Some(Act::TurnOff(name.clone()));
                        }
                        if button(ui, None, "Keep it on", false, true).clicked() {
                            act = Some(Act::Finish);
                        }
                    }
                    Step::TakesTwo => {
                        if button(ui, Some(Icon::Check), "Done", true, true).clicked() {
                            act = Some(Act::Finish);
                        }
                    }
                    Step::Running(_) => {}
                }
                if !h.done()
                    && button(ui, Some(Icon::Stop), "Stop the hunt", false, true)
                        .on_hover_text("Puts every mod back as you had it now")
                        .clicked()
                {
                    act = Some(Act::Finish);
                }
            });
        });
        if let Some(act) = act {
            self.hunt_act(&ctx, act);
        }
    }

    /// The Mods card's line: start a hunt by hand, or where the one going is.
    pub(super) fn hunt_mods_row(&mut self, ui: &mut egui::Ui, on: usize) {
        if self.hunt_going() {
            ui.add_space(8.0);
            icon_line(ui, Icon::Spark, "The mod hunt is going: it is at the top of this page.", ACCENT);
            return;
        }
        if on < 2 {
            return;
        }
        ui.add_space(8.0);
        let can = self.hunt.blocked.is_none() && !self.game.phase().busy();
        let find = button(ui, Some(Icon::Spark), "Find the mod that crashes", false, can);
        let find = if can {
            find.on_hover_text(
                "Starts the game a few times, each time with half of your mods off, and puts them all back after \
                 each start, to find the one that crashes it",
            )
        } else {
            find.on_disabled_hover_text(self.hunt.blocked.clone().unwrap_or_else(|| "Close the game first".into()))
        };
        if find.clicked() {
            let ctx = ui.ctx().clone();
            self.hunt_begin(&ctx);
        }
    }
}

/// The hunt's states for screenshots, with mods by name only: nothing on
/// the disk is read or touched. `offer`, `ready`, `running`, `asking`,
/// `found`, `takes-two`, `restored`.
#[cfg(feature = "preview")]
fn preview(app: &mut App, kind: &str) {
    use crate::hunt::{Half, Hunt};
    use std::time::{Duration, Instant};
    app.hunt.preview = true;
    let mods = ["Achievements.dll", "GG-Extras.asi", "Kerosene.asi", "nocrashcam.asi", "ViceHook.dll"];
    let on: Vec<String> = mods.iter().map(|m| (*m).to_owned()).collect();
    let needs = vec![
        ("GG-Extras.asi".to_owned(), "Kerosene.asi".to_owned()),
        ("Kerosene.asi".to_owned(), "ViceHook.dll".to_owned()),
    ];
    let Some(mut h) = Hunt::new(&on, &needs) else { return };
    // Round 1 crashed: Kerosene, GG Extras and ViceHook are left.
    h.start();
    h.ended(Outcome::Crashed);
    let mut phase = None;
    match kind {
        "offer" => {
            app.hunt.offer = true;
            app.mods = on
                .iter()
                .map(|m| modman::ModEntry { display: m.clone(), path: PathBuf::from("mods").join(m), enabled: true })
                .collect();
            app.mods_scanned = true;
            phase = Some(Phase::Ended { code: Some(0xC000_0005_u32 as i32), zip: None, after: Duration::from_secs(842) });
        }
        "ready" | "restored" => {}
        "running" => {
            h.start();
            phase = Some(Phase::Running {
                pid: 4242,
                since: Instant::now().checked_sub(Duration::from_secs(312)).unwrap_or_else(Instant::now),
            });
            app.run_kind = RunKind::Hunt;
        }
        "asking" => {
            h.start();
            h.ended(Outcome::Clean);
            phase = Some(Phase::Ended { code: Some(0), zip: None, after: Duration::from_secs(1260) });
            app.run_kind = RunKind::Hunt;
        }
        "found" => {
            h.start();
            h.ended(Outcome::Clean);
            h.answer(Answer::RanFine);
            app.run_kind = RunKind::Hunt;
        }
        "takes-two" => {
            h.step = Step::Asking(Half::Second);
            h.answer(Answer::RanFine);
            app.run_kind = RunKind::Hunt;
        }
        _ => return,
    }
    if kind == "restored" {
        app.hunt_note(
            NoticeTone::Ok,
            "Your mods are back",
            "The launcher closed during a round of the mod hunt. The mods that round turned off are back on, and \
             the round can be played again.",
        );
    }
    if kind != "offer" {
        app.hunt.saved = Some(Saved { hunt: h, renamed: Vec::new() });
    }
    if let Some(phase) = phase {
        if let Ok(mut p) = app.game.phase.lock() {
            *p = phase.clone();
        }
        app.last_phase = phase;
    }
}
