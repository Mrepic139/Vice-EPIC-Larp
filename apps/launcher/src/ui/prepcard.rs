//! The Shaders card on the Play page: whether the cache is prepared for this
//! larp and this card's driver, a prep with its progress and a Cancel, Play
//! waiting for one when it is wanted, and older caches found on the PC.
//!
//! Nothing runs for a player who leaves the card alone: no check (it makes
//! the card's device), no search of the drives, and Play never waits. The
//! check runs when "Prepare automatically before Play" is on or after the
//! player pressed one of the card's buttons; the search only when asked.
//! One exception, on by default: after a driver or larp update, the prep
//! starts by itself once the PC has been left alone (`crate::idleprep`),
//! with a notice on the Play page, and Play never waits for it unless
//! "Prepare automatically before Play" asks so.
//!
//! The work is in `crate::prep` (the runs of `larp prep`, on threads) and
//! `crate::cachefind`; this is the window's side of it, built from `widgets`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use eframe::egui::{self, Align2, RichText, Sense, pos2, vec2};

use super::theme::*;
use super::updates::Pending;
use super::widgets::{
    self, Icon, NoticeTone, bad_line, button, callout, card_with, chip, icon_line, notice_with, ok_line, setting, toggle,
    warn_line,
};
use super::{App, Page};
use crate::cachefind::{Findings, Verdict};
#[cfg(feature = "preview")]
use crate::cachefind::Kind;
use crate::fmt;
use crate::idleprep::{self, Idle, Step};
#[cfg(any(test, feature = "preview"))]
use crate::prep::protocol::Identity;
use crate::prep::protocol::{Need, Stage};
use crate::prep::{BEFORE_FIRST_RUN, CHECK_LIMIT, Check, Outcome, PLAY_STOP_LIMIT, Prep, held_back, identity_key};

/// What Play is waiting for.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Waiting {
    #[default]
    No,
    /// The check (Play was pressed while it ran).
    Check,
    /// The prep's end; the game starts then.
    Prep,
}

/// What "Prepare after a driver update while I'm away" says before it
/// turns on (off by default; `askfirst`).
const AWAY_WARNING: &str =
    "This runs a full shader build when the PC is idle after a driver or ViceLarp update. \
     Play stops it.";

/// The card's state in the window, beside the shared `Prep`.
#[derive(Default)]
pub struct PrepCard {
    prep: Arc<Prep>,
    waiting: Waiting,
    /// Play began to wait with "Prepare automatically before Play" on, for
    /// what that started: turning it off lets Play go.
    waiting_auto: bool,
    /// The player pressed one of the card's buttons this session: from then
    /// on the check follows what it depends on, as with Prepare
    /// automatically on.
    engaged: bool,
    /// The search for older caches was asked for: it starts once the
    /// identity is known (and again after the game, if the game stopped it).
    want_find: bool,
    /// What the identity was last asked for (the game and the variables of
    /// a run), and a change not yet asked about, since when.
    checked_for: Option<String>,
    pending: Option<(String, f64)>,
    /// The last run's outcome, for what it left.
    last: Option<Outcome>,
    /// The last import's or deletion's result.
    moved: Option<String>,
    show_found: bool,
    confirm_free: bool,
    /// The prep going started by itself while the player was away, and
    /// what it prepares for ("the new driver").
    away_run: Option<&'static str>,
    /// How the last of those ended, for its notice until it is put away.
    away_last: Option<(&'static str, Outcome)>,
    /// What this PC has now (`idleprep::look`), with the mark of the time
    /// away it was looked at in, and the look going.
    away_seen: Option<(u64, String)>,
    away_looking: Option<(u64, Pending<String>)>,
    /// What the check started for a time away was asked for.
    away_checked: Option<String>,
    /// Preparing while away asks before it turns on.
    ask_away: crate::potato::Confirm,
    /// The preview's stand-in for the last input: the window's own.
    #[cfg(not(windows))]
    last_input: Option<f64>,
    #[cfg(feature = "preview")]
    previewed: bool,
}

impl PrepCard {
    /// Whether a run of `larp prep` is going: the cache is not to be cleared
    /// or the game started meanwhile.
    pub fn running(&self) -> bool {
        self.prep.is_running()
    }

    /// Whether the Shaders card has something under way to show: a prep
    /// (here or while away), Play waiting on one, or older shaders being
    /// imported or cleared.
    pub fn busy(&self) -> bool {
        self.prep.is_running()
            || self.waiting != Waiting::No
            || self.away_run.is_some()
            || self.prep.moving.load(Ordering::Relaxed)
    }

    /// The cache was cleared or copied in: what the check read of it is old.
    pub fn cache_changed(&mut self) {
        self.prep.forget_check();
        self.checked_for = None;
        self.pending = None;
    }

    /// The launcher is closing: nothing the card started outlives it.
    pub fn end(&self) {
        self.prep.end_now();
    }

    /// Whether Play waits (for the check, or for a prep).
    pub(super) fn waiting(&self) -> bool {
        self.waiting != Waiting::No
    }

    /// Whether Play waits for a prep: one ran for it.
    pub(super) fn waiting_for_prep(&self) -> bool {
        self.waiting == Waiting::Prep
    }

    /// The shared prep, for its progress.
    pub(super) fn prep_shared(&self) -> Arc<Prep> {
        Arc::clone(&self.prep)
    }

    /// Play stops waiting and the game does not start: a prep Play started
    /// is asked to stop (one the player started goes on).
    pub(super) fn stop_waiting(&mut self, wake: &crate::run::Wake) {
        if self.waiting == Waiting::Prep && self.waiting_auto {
            self.prep.cancel(wake);
        }
        self.waiting = Waiting::No;
        self.waiting_auto = false;
    }

    /// What the shaders are as a game starts now, in words for the PC
    /// test's report (`crate::testpc::shaders_words`). `prepared`: a prep
    /// ran for that start.
    pub(super) fn shaders_words(&self, prepared: bool, settings: &crate::config::Settings) -> String {
        let check = self.prep.check();
        let held = match &check {
            Some(Check::Known { identity, need, .. }) if need.wanted() && held_back(identity, &settings.prep_failed) => {
                Some(settings.prep_failed_why.as_str())
            }
            _ => None,
        };
        let ran = if prepared { self.last.as_ref() } else { None };
        crate::testpc::shaders_words(ran, check.as_ref(), held)
    }
}

impl Drop for PrepCard {
    fn drop(&mut self) {
        self.prep.end_now();
    }
}

/// What Play does at a press, by the card's state; pure, for its tests.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Gate {
    /// Start the game.
    Go,
    /// Ask for the check and wait for it.
    Check,
    /// Wait for the check going.
    WaitCheck,
    /// Start a prep and wait for it.
    Prepare,
    /// Wait for the prep going (the player's own).
    WaitPrep,
    /// Wait for the prep that started while the player was away, as the one
    /// "Prepare automatically before Play" would have started.
    TakeAway,
    /// Stop the prep that started while the player was away (at once), and
    /// start the game when it has stopped.
    StopAway,
    /// Already waiting: say where.
    Waiting,
}

/// Play's gate. `away`: the prep going started by itself while the player
/// was away; `auto`: "Prepare automatically before Play"; `failed`: the
/// identity whose last prep failed or left the cache unprepared
/// (`Settings::prep_failed`), which Play does not prepare again by itself.
fn gate(waiting: Waiting, running: bool, away: bool, auto: bool, check: Option<&Check>, failed: &str) -> Gate {
    if waiting != Waiting::No {
        return Gate::Waiting;
    }
    if running && away {
        // The player did not ask for it: Play waits only if he asked Play to
        // prepare first, which is what it is doing.
        return if auto { Gate::TakeAway } else { Gate::StopAway };
    }
    if running {
        // Never both at once: the game starts when the prep ends.
        return Gate::WaitPrep;
    }
    if !auto {
        return Gate::Go;
    }
    match check {
        None => Gate::Check,
        Some(Check::Checking) => Gate::WaitCheck,
        Some(Check::Known { identity, need, .. }) if need.wanted() && !held_back(identity, failed) => Gate::Prepare,
        _ => Gate::Go,
    }
}

impl App {
    /// Whether Play prepares first when the cache needs it: "Prepare
    /// automatically before Play", or the PC test starting (`testcard`).
    fn prep_first(&self) -> bool {
        self.settings.prep_before_play || self.test_starting()
    }

    /// What the check depends on: the game and the variables of a run.
    fn check_key(&self) -> String {
        format!("{:?}{:?}", self.settings.game_exe(), self.settings.prep_environment(&self.paths))
    }

    /// Every frame: the check when it is wanted and after a change of what
    /// it depends on, the search for older caches when asked, a run's end,
    /// and Play waiting.
    pub(super) fn poll_prep(&mut self, ctx: &egui::Context) {
        // `LARPCITY_PREVIEW_IDLEPREP=away` runs the real thing, the PC taken
        // as left alone since the window opened; its other states are shown.
        #[cfg(feature = "preview")]
        let away_shown = std::env::var("LARPCITY_PREVIEW_IDLEPREP").ok().filter(|k| k != "away");
        #[cfg(feature = "preview")]
        if !self.prepcard.previewed {
            self.prepcard.previewed = true;
            if let Ok(kind) = std::env::var("LARPCITY_PREVIEW_PREP") {
                preview(&mut self.prepcard, &kind);
                return;
            }
            if let Some(kind) = &away_shown {
                preview(&mut self.prepcard, &format!("away-{kind}"));
                return;
            }
        }
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_PREP").is_some() || away_shown.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let busy = self.game.phase().busy();
        // The game, a move copying the old cache in, or a tool (a clear of
        // the cache) has the cache: nothing is asked of it meanwhile.
        let held = busy || self.moving_percent().is_some() || self.tool.is_busy();
        let prep = Arc::clone(&self.prepcard.prep);

        // The identity depends on the game and on the variables of a run: a
        // change is asked about once it has held a moment (typing in the
        // extra variables changes them at every key). Asked only when Play
        // prepares first or the player used the card: the check makes the
        // card's device.
        // Never on a card known not to run the game: larp.exe only stops on
        // it, and what an earlier try left is no news.
        let asks = (self.prep_first() || self.prepcard.engaged) && self.card_cannot().is_none();
        let key = self.check_key();
        if self.prepcard.checked_for.as_deref() != Some(key.as_str()) && !held && !prep.is_running() {
            if !asks {
                // What was found is for other settings now.
                if self.prepcard.checked_for.take().is_some() {
                    prep.forget_check();
                }
                self.prepcard.pending = None;
            } else {
                let since = match &self.prepcard.pending {
                    Some((k, t)) if *k == key => *t,
                    _ => {
                        self.prepcard.pending = Some((key.clone(), now));
                        now
                    }
                };
                let settle = if self.prepcard.checked_for.is_none() { 0.0 } else { 1.5 };
                if now - since >= settle {
                    if prep.start_check(&self.paths, &self.settings, &self.wake) {
                        self.prepcard.checked_for = Some(key);
                        self.prepcard.pending = None;
                    }
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(settle - (now - since) + 0.05));
                }
            }
        }
        if busy && prep.finding.load(Ordering::Relaxed) {
            // The disk is the game's while it runs: searched again once it ends.
            prep.stop_find();
            self.prepcard.want_find = true;
        }
        if self.prepcard.want_find && !held && !prep.is_running() && !prep.finding.load(Ordering::Relaxed) {
            match prep.check() {
                Some(Check::Known { .. }) => {
                    self.prepcard.want_find = false;
                    prep.start_find(&self.paths, &self.settings, &self.wake);
                }
                // Nothing to weigh what is found against.
                Some(Check::Failed(_) | Check::Unknown) => self.prepcard.want_find = false,
                Some(Check::Checking) | None => {}
            }
        }
        if let Some(text) = prep.moved_result.lock().ok().and_then(|mut m| m.take()) {
            self.toast(ctx, Icon::Check, GOOD, text.clone());
            self.prepcard.moved = Some(text);
        }

        if let Some(outcome) = prep.take_outcome() {
            prep.recheck_stamp(&self.paths, &self.settings, &self.wake);
            // A failed prep, or one that left the cache unprepared, is not
            // run again by Play for the same build and driver: on AMD each
            // crash of the driver's compiler is a strike towards leaving a
            // pipeline out for good. A prepared one clears it.
            let not_ready = outcome.not_ready();
            if let Some(identity) = prep.progress().identity.or_else(|| prep.identity()) {
                let key = identity_key(&identity);
                match &not_ready {
                    Some(why) => {
                        self.settings.prep_failed = key;
                        self.settings.prep_failed_why.clone_from(why);
                    }
                    None if matches!(outcome, Outcome::Done { .. }) && self.settings.prep_failed == key => {
                        self.settings.prep_failed.clear();
                        self.settings.prep_failed_why.clear();
                    }
                    None => {}
                }
            }
            // One that started while the player was away says how it ended in
            // its notice, which waits for him: a note would fade unseen.
            let away = self.prepcard.away_run.take();
            match (&outcome, not_ready) {
                _ if away.is_some() => {}
                (Outcome::Done { .. }, Some(why)) => {
                    self.toast(ctx, Icon::Warn, WARN, format!("Shaders not all prepared: {why}"));
                }
                (Outcome::Done { left, .. }, None) if left.is_empty() => self.toast(ctx, Icon::Check, GOOD, "Shaders prepared"),
                (Outcome::Done { .. }, None) => {
                    self.toast(ctx, Icon::Check, GOOD, "Shaders prepared; what is left is on the Play page");
                }
                (Outcome::Cancelled, _) => self.toast(ctx, Icon::Stop, WEAK, "Preparing stopped; what was done is kept"),
                (Outcome::Failed(e), _) => self.toast(ctx, Icon::Cross, BAD, format!("Preparing failed: {e}")),
            }
            if let Some(what) = away {
                self.prepcard.away_last = Some((what, outcome.clone()));
            }
            self.prepcard.last = Some(outcome);
        }

        // "Prepare automatically" turned off while Play waits for what it
        // started: Play goes ahead (a prep is asked to stop first).
        if self.prepcard.waiting != Waiting::No && self.prepcard.waiting_auto && !self.prep_first() {
            self.skip_wait(ctx);
        }
        match self.prepcard.waiting {
            Waiting::Check if !matches!(prep.check(), Some(Check::Checking)) => {
                let wanted =
                    matches!(gate(Waiting::No, false, false, true, prep.check().as_ref(), &self.settings.prep_failed), Gate::Prepare);
                if wanted && self.prep_first() && self.start_prep(ctx) {
                    self.prepcard.waiting = Waiting::Prep;
                } else {
                    self.play_now(ctx);
                }
            }
            Waiting::Prep if !prep.is_running() => self.play_now(ctx),
            _ => {}
        }
        self.poll_away(ctx);
    }

    /// The prep while the player is away (`crate::idleprep`): its switch
    /// turned off stops one going; otherwise the next step, once the PC has
    /// been left alone after a driver or larp update.
    fn poll_away(&mut self, ctx: &egui::Context) {
        let prep = Arc::clone(&self.prepcard.prep);
        let running = prep.is_running();
        if self.prepcard.away_run.is_some() && running && !self.settings.prep_when_away && !prep.cancelling() {
            prep.cancel(&self.wake);
        }
        if let Some((mark, seen)) = self.prepcard.away_looking.as_ref().and_then(|(m, p)| p.take().map(|s| (*m, s))) {
            self.prepcard.away_looking = None;
            self.prepcard.away_seen = Some((mark, seen));
        }
        let idle = self.idle_now(ctx);
        // A look made in another time away is old: a driver may have come since.
        let seen = match (&self.prepcard.away_seen, idle) {
            (Some((mark, seen)), Some(idle)) if *mark == idle.mark => Some(seen.clone()),
            _ => None,
        };
        let check = match (&self.prepcard.away_checked, &seen) {
            (Some(asked), Some(seen)) if asked == seen => prep.check(),
            _ => None,
        };
        let held = self.moving_percent().is_some()
            || self.tool.is_busy()
            || self.updating()
            || self.repair_busy()
            || prep.moving.load(Ordering::Relaxed)
            || prep.finding.load(Ordering::Relaxed)
            || self.prepcard.waiting != Waiting::No;
        let step = idleprep::step(&idleprep::Inputs {
            enabled: self.settings.prep_when_away,
            ready: self.ready() && self.card_cannot().is_none(),
            game: self.game.phase().busy(),
            prepping: running,
            held,
            idle,
            seen: seen.as_deref(),
            looking: self.prepcard.away_looking.is_some(),
            decided: &self.settings.prep_away_seen,
            check: check.as_ref(),
            failed: &self.settings.prep_failed,
        });
        // A game this launcher did not start (outside it, or by one that
        // ended mid-run) keeps it away too: read only when about to act.
        if matches!(step, Step::Look | Step::Check | Step::Start)
            && idleprep::game_on(false, &self.paths.logs(), std::time::SystemTime::now())
        {
            ctx.request_repaint_after(idleprep::AWAY);
            return;
        }
        match step {
            Step::Rest => {}
            Step::LookIn(after) => ctx.request_repaint_after(after),
            Step::Look => {
                let (layout, mark) = (self.paths.clone(), idle.map_or(0, |i| i.mark));
                self.prepcard.away_looking =
                    Pending::spawn("prep-away-look", self.wake.clone(), move || idleprep::look(&layout)).map(|p| (mark, p));
            }
            Step::Check => {
                if prep.start_check(&self.paths, &self.settings, &self.wake) {
                    self.prepcard.away_checked = seen;
                    self.prepcard.checked_for = Some(self.check_key());
                    self.prepcard.pending = None;
                }
            }
            Step::Start => {
                let what = match &check {
                    Some(Check::Known { need, .. }) => idleprep::what_is_new(need),
                    _ => "the new driver",
                };
                // Once for this change, however it ends.
                self.settings.prep_away_seen = seen.unwrap_or_default();
                if prep.start(&self.paths, &self.settings, true, &self.wake).is_ok() {
                    self.prepcard.away_run = Some(what);
                    self.prepcard.away_last = None;
                    self.prepcard.last = None;
                    self.prepcard.checked_for = Some(self.check_key());
                    self.prepcard.pending = None;
                }
            }
            Step::Decided => self.settings.prep_away_seen = seen.unwrap_or_default(),
        }
    }

    /// How long the PC has had no keyboard or mouse input.
    #[cfg(windows)]
    fn idle_now(&mut self, _ctx: &egui::Context) -> Option<Idle> {
        idleprep::since_input()
    }

    /// The preview's stand-in: the window's own input (with
    /// `LARPCITY_PREVIEW_IDLEPREP=away`, none since long before it opened).
    #[cfg(not(windows))]
    fn idle_now(&mut self, ctx: &egui::Context) -> Option<Idle> {
        let (now, touched) = ctx.input(|i| {
            let touched = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                )
            });
            (i.time, touched)
        });
        let away = std::env::var("LARPCITY_PREVIEW_IDLEPREP").as_deref() == Ok("away");
        let last = self.prepcard.last_input.get_or_insert(if away { now - idleprep::AWAY.as_secs_f64() } else { now });
        if touched {
            *last = now;
        }
        let since = std::time::Duration::from_secs_f64((now - *last).max(0.0));
        Some(Idle { since_input: since, mark: last.to_bits() })
    }

    /// The play bar's line while a prep that started by itself runs.
    pub(super) fn away_line(&self) -> Option<String> {
        let what = self.prepcard.away_run?;
        let prep = &self.prepcard.prep;
        if !prep.is_running() {
            return None;
        }
        if prep.cancelling() {
            return Some("Stopping the shader prep; what was done is kept".to_owned());
        }
        let p = prep.progress();
        Some(match p.stage {
            Some(stage) => format!(
                "Preparing shaders for {what} while you're away  ·  {}  ·  {:.0}%",
                stage.label(),
                f64::from(p.fraction()) * 100.0
            ),
            None => format!("Preparing shaders for {what} while you're away"),
        })
    }

    /// The Play page's notice while a prep that started by itself runs,
    /// and how it ended until it is put away.
    pub(super) fn away_notice(&mut self, ui: &mut egui::Ui) {
        let prep = Arc::clone(&self.prepcard.prep);
        if let Some(what) = self.prepcard.away_run
            && prep.is_running()
        {
            let stopping = prep.cancelling();
            let play = if self.settings.prep_before_play {
                "Play waits for it, as Prepare automatically before Play is on."
            } else {
                "Play stops it and starts the game at once."
            };
            let mut stop = false;
            notice_with(
                ui,
                "away-prep",
                NoticeTone::Neutral,
                "Shaders",
                &format!("Preparing shaders for {what} while you're away"),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "So the first session after the update does not stutter. It runs at low priority. {play}"
                            ))
                            .size(13.0)
                            .color(SOFT),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    self.prep_progress(ui, &prep);
                    ui.add_space(4.0);
                    if stopping {
                        icon_line(ui, Icon::Clock, "Stopping; what was done is kept.", SOFT);
                    } else if button(ui, Some(Icon::Stop), "Stop", false, true)
                        .on_hover_text("Stops now; what was done is kept. It does not start by itself again until the next update")
                        .clicked()
                    {
                        stop = true;
                    }
                },
            );
            if stop {
                prep.cancel(&self.wake);
            }
            return;
        }
        let Some((what, outcome)) = &self.prepcard.away_last else { return };
        let again = "It does not start by itself again for this driver and build; Prepare now on the Shaders card \
                     below tries again.";
        let (tone, title, body) = match (outcome, outcome.not_ready()) {
            (Outcome::Done { left, .. }, None) => (
                NoticeTone::Ok,
                format!("Shaders prepared for {what} while you were away"),
                if left.is_empty() {
                    "The game makes none of them mid-game now.".to_owned()
                } else {
                    "A few are left for the game to make; the Shaders card below lists them.".to_owned()
                },
            ),
            (Outcome::Cancelled, _) => (
                NoticeTone::Neutral,
                format!("Preparing shaders for {what} was stopped"),
                format!("What was done is kept. {again}"),
            ),
            (_, Some(why)) => (
                NoticeTone::Warn,
                format!("Shaders for {what} are not all prepared"),
                format!("{}: {why}. {again}", if matches!(outcome, Outcome::Failed(_)) { "It failed" } else { "It stopped short" }),
            ),
            (Outcome::Failed(_), None) => return,
        };
        if widgets::notice(ui, "away-prep-done", tone, &title, &body, &["OK"]).is_some() {
            self.prepcard.away_last = None;
        }
    }

    /// Play, past the gate.
    fn play_now(&mut self, ctx: &egui::Context) {
        self.prepcard.waiting = Waiting::No;
        self.prepcard.waiting_auto = false;
        self.launch_game(ctx);
    }

    /// Play stops waiting: at once when it waits for the check (which ends
    /// by itself), when the prep it waits for has stopped (asked to now).
    pub(super) fn skip_wait(&mut self, ctx: &egui::Context) {
        match self.prepcard.waiting {
            Waiting::No => {}
            Waiting::Check => self.play_now(ctx),
            Waiting::Prep => {
                self.prepcard.waiting_auto = false;
                self.prepcard.prep.cancel(&self.wake);
            }
        }
    }

    /// While older caches found here are imported or cleared: says so,
    /// and true. The game does not start under that copying, as the
    /// Import button does not start under the game.
    pub(super) fn import_holds_play(&mut self, ctx: &egui::Context) -> bool {
        if !self.prepcard.prep.moving.load(Ordering::Relaxed) {
            return false;
        }
        self.toast(
            ctx,
            Icon::Disk,
            WARN,
            "One moment: older shaders are still being imported or cleared (Play page, Shaders)",
        );
        true
    }

    /// Starts a prep; false (and a toast) when it can't.
    fn start_prep(&mut self, ctx: &egui::Context) -> bool {
        if self.game.phase().busy() || self.update_holds_play(ctx) || self.import_holds_play(ctx) {
            return false;
        }
        if let Some(c) = self.card_cannot() {
            self.toast(ctx, Icon::Info, WARN, c.shaders());
            return false;
        }
        if let Some(pct) = self.moving_percent() {
            self.toast(ctx, Icon::Disk, WARN, format!("Not while your old cache is copied in ({pct}%)"));
            return false;
        }
        let key = self.check_key();
        let prep = Arc::clone(&self.prepcard.prep);
        match prep.start(&self.paths, &self.settings, self.settings.prep_low_priority, &self.wake) {
            Ok(()) => {
                self.prepcard.last = None;
                // The run says what it prepares for: no check of its own after it.
                self.prepcard.checked_for = Some(key);
                self.prepcard.pending = None;
                true
            }
            Err(e) => {
                self.toast(ctx, Icon::Warn, WARN, e);
                false
            }
        }
    }

    /// Play's gate: true when Play waits (for the check, or for a prep that
    /// it starts or that is going), false to start the game now.
    pub(super) fn prep_holds_play(&mut self, ctx: &egui::Context) -> bool {
        let prep = Arc::clone(&self.prepcard.prep);
        let auto = self.prep_first() && self.ready() && !self.game.phase().busy() && self.card_cannot().is_none();
        // The PC test waits on the Runs page, where its card shows the wait.
        let page = if self.test_starting() { self.page } else { Page::Play };
        let check = prep.check();
        let away = self.prepcard.away_run.is_some();
        match gate(self.prepcard.waiting, prep.is_running(), away, auto, check.as_ref(), &self.settings.prep_failed) {
            Gate::Go => false,
            Gate::TakeAway => {
                // Play's own now: its wait, Skip this time, and no notice.
                self.prepcard.away_run = None;
                self.prepcard.waiting = Waiting::Prep;
                self.prepcard.waiting_auto = true;
                self.go(Page::Play, ctx);
                self.toast(ctx, Icon::Clock, ACCENT, "Preparing shaders first; the game starts when they are done");
                true
            }
            Gate::StopAway => {
                // Stopped at once (what it wrote is whole), and the game starts
                // as soon as it is gone.
                self.prepcard.away_run = None;
                self.prepcard.waiting = Waiting::Prep;
                self.prepcard.waiting_auto = false;
                prep.cancel_within(PLAY_STOP_LIMIT, &self.wake);
                self.toast(ctx, Icon::Play, ACCENT, "Stopping the shader prep; the game starts in a moment");
                true
            }
            Gate::Waiting => {
                self.go(page, ctx);
                self.toast(ctx, Icon::Clock, ACCENT, "Play is waiting for the shaders; Skip this time starts the game now");
                true
            }
            Gate::WaitPrep => {
                self.prepcard.waiting = Waiting::Prep;
                self.prepcard.waiting_auto = false;
                self.go(page, ctx);
                self.toast(ctx, Icon::Clock, ACCENT, "The game starts when the shaders are prepared; Skip this time starts it now");
                true
            }
            Gate::Check | Gate::WaitCheck => {
                if check.is_none() {
                    // Not asked yet (Prepare automatically was just turned on).
                    if !prep.start_check(&self.paths, &self.settings, &self.wake) {
                        return false;
                    }
                    self.prepcard.checked_for = Some(self.check_key());
                    self.prepcard.pending = None;
                }
                self.prepcard.waiting = Waiting::Check;
                self.prepcard.waiting_auto = true;
                self.go(page, ctx);
                true
            }
            Gate::Prepare => {
                if !self.start_prep(ctx) {
                    return false;
                }
                self.prepcard.waiting = Waiting::Prep;
                self.prepcard.waiting_auto = true;
                self.go(page, ctx);
                self.toast(ctx, Icon::Clock, ACCENT, "Preparing shaders first; the game starts when they are done");
                true
            }
        }
    }

    /// A start past Play's gate (safe mode, a round of the mod hunt) does not
    /// prepare, but never runs beside a prep or while Play waits for one:
    /// true, and says so, then.
    pub(super) fn prep_holds_start(&mut self, ctx: &egui::Context) -> bool {
        if self.prepcard.waiting == Waiting::No && !self.prepcard.prep.is_running() {
            return false;
        }
        self.go(Page::Play, ctx);
        self.toast(ctx, Icon::Clock, ACCENT, "Shaders are being prepared: start again when that is done, or stop it on the Play page");
        true
    }

    /// Where the shaders stand, for the Play page's summary and figure.
    pub(super) fn shader_state(&self) -> crate::readysum::Shaders {
        use crate::readysum::Shaders;
        let prep = &self.prepcard.prep;
        if prep.is_running() {
            return Shaders::Preparing;
        }
        if self.card_cannot().is_some() {
            return Shaders::Unknown;
        }
        match prep.check() {
            Some(Check::Known { need: Need::Ready, .. }) => Shaders::Ready,
            Some(Check::Known { need: Need::Never, .. }) => Shaders::Never,
            Some(Check::Known { need: Need::Stale(why), .. }) => Shaders::Stale(crate::prep::protocol::reasons(&why)),
            Some(Check::Checking) => Shaders::Checking,
            Some(Check::Failed(e)) => Shaders::Failed(e),
            None if self.ready() => Shaders::NotChecked,
            Some(Check::Unknown) | None => Shaders::Unknown,
        }
    }

    /// The prep going was told to stop.
    pub(super) fn prep_stopping(&self) -> bool {
        self.prepcard.prep.is_running() && self.prepcard.prep.cancelling()
    }

    /// Whether Play waits for the shaders with no game starting yet: the
    /// top of the Play page says so and has the ways out.
    pub(super) fn play_waits(&self) -> bool {
        self.prepcard.waiting() && !self.game.phase().busy()
    }

    /// The Play page's words while Play waits: what for, and how far it is.
    pub(super) fn wait_words(&self) -> Option<(String, String)> {
        if !self.play_waits() {
            return None;
        }
        let prep = &self.prepcard.prep;
        let (title, detail) = if self.prepcard.waiting == Waiting::Check {
            ("Checking shaders", "The game starts when this is done".to_owned())
        } else if prep.cancelling() {
            ("Starting soon", "The game starts as soon as the shader prep has stopped".to_owned())
        } else {
            let step = prep.progress().stage.map_or_else(|| "Starting".to_owned(), |s| s.label().to_owned());
            ("Preparing shaders", format!("The game starts when this is done. {step}"))
        };
        Some((title.to_owned(), detail))
    }

    /// How far the prep Play waits for is in its step, in percent.
    pub(super) fn wait_percent(&self) -> Option<u32> {
        let p = self.prepcard.waiting_for_prep().then(|| self.prepcard.prep.progress())?;
        (self.play_waits() && p.stage.is_some()).then(|| (p.fraction() * 100.0) as u32)
    }

    /// Cancel at the top of the Play page: Play stops waiting, and so does
    /// the prep, as its own Cancel does.
    pub(super) fn cancel_wait(&mut self) {
        self.prepcard.waiting = Waiting::No;
        self.prepcard.waiting_auto = false;
        if self.prepcard.prep.is_running() {
            self.prepcard.prep.cancel(&self.wake);
        }
    }

    /// Why Prepare can't be pressed now, if it can't.
    pub(super) fn prep_blocked(&self) -> Option<&'static str> {
        if !self.ready() {
            Some("Pick the game folder first")
        } else if let Some(c) = self.card_cannot() {
            Some(c.shaders())
        } else if self.game.phase().busy() {
            Some("Not while the game runs")
        } else if self.moving_percent().is_some() {
            Some("Not while your old cache is copied in")
        } else if matches!(self.prepcard.prep.check(), Some(Check::Checking)) {
            Some("Wait for the check of this PC's card and driver")
        } else if self.tool.is_busy() {
            Some("Wait for the download or tool under way")
        } else {
            None
        }
    }

    /// Prepare now, as the player's own press.
    pub(super) fn prep_now(&mut self, ctx: &egui::Context) {
        // The player's own try: Play may prepare this one again too.
        self.prepcard.engaged = true;
        self.settings.prep_failed.clear();
        self.settings.prep_failed_why.clear();
        self.start_prep(ctx);
    }

    /// Check (again), as the player's own press.
    pub(super) fn check_shaders_now(&mut self) {
        self.prepcard.engaged = true;
        self.prepcard.checked_for = None;
        self.prepcard.pending = None;
    }

    /// The Shaders card.
    pub(super) fn prep_card(&mut self, ui: &mut egui::Ui) {
        let prep = Arc::clone(&self.prepcard.prep);
        let check = prep.check();
        let running = prep.is_running();
        let stopping = running && prep.cancelling();
        let game_busy = self.game.phase().busy();
        let moving = self.moving_percent().is_some();
        let ready = self.ready();
        let now = ui.input(|i| i.time);
        // One plain line in place of a check that can only fail.
        let cannot = if running || self.prepcard.waiting != Waiting::No { None } else { self.card_cannot() };
        card_with(
            ui,
            Icon::Bolt,
            "Shaders",
            |ui| match &check {
                _ if cannot.is_some() => {}
                _ if stopping => {
                    chip(ui, "Stopping", WEAK);
                }
                _ if running => {
                    chip(ui, "Preparing", WARN);
                }
                Some(Check::Checking) => {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    widgets::spinner(ui.painter(), r.center(), 7.0, now, ACCENT);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                }
                Some(Check::Known { need: Need::Ready, .. }) => {
                    chip(ui, "Ready", GOOD);
                }
                Some(Check::Known { need: Need::Never, .. }) => {
                    chip(ui, "Never prepared", WARN);
                }
                Some(Check::Known { need: Need::Stale(_), .. }) => {
                    chip(ui, "Needs preparing", WARN);
                }
                Some(Check::Failed(_)) => {
                    chip(ui, "Unknown", BAD);
                }
                None if ready => {
                    chip(ui, "Not checked", WEAK);
                }
                Some(Check::Unknown) | None => {}
            },
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Translates every shader the game has used and builds its pipelines for this card's \
                             driver before you play, so none is made mid-game.",
                        )
                        .size(13.0)
                        .color(SOFT),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
                if let Some(c) = &cannot {
                    icon_line(ui, Icon::Info, c.shaders(), SOFT);
                    return;
                }
                match &check {
                    Some(Check::Known { identity, need, stamp }) => {
                        match need {
                            Need::Ready => ok_line(ui, &need.text()),
                            _ => warn_line(ui, &need.text()),
                        }
                        let detail = match (need, stamp) {
                            (Need::Ready, Some(s)) => Some(format!(
                                "Prepared {}: {} translations, {} pipelines",
                                fmt::date(s.finished),
                                fmt::count(s.translations),
                                fmt::count(s.pipelines)
                            )),
                            (_, Some(s)) => Some(format!("Last prepared {}", fmt::date(s.finished))),
                            (Need::Never, None) => Some(
                                "The first start after an update or a driver change makes them as the game asks, \
                                 which stutters."
                                    .to_owned(),
                            ),
                            _ => None,
                        };
                        if let Some(text) = detail {
                            ui.label(RichText::new(text).size(12.5).color(WEAK));
                        }
                        if need.wanted() && held_back(identity, &self.settings.prep_failed) && !running {
                            let why = &self.settings.prep_failed_why;
                            let text = if why == BEFORE_FIRST_RUN {
                                "Translations are prepared; the game's first start lists its pipelines, and \
                                 Prepare after it makes them. Play does not prepare this build and driver again \
                                 by itself."
                                    .to_owned()
                            } else {
                                let why = if why.is_empty() { String::new() } else { format!(" ({why})") };
                                format!(
                                    "The last prep for this build and driver did not finish{why}. Play does not \
                                     prepare it again by itself; Prepare tries again."
                                )
                            };
                            icon_line(ui, Icon::Info, &text, SOFT);
                        }
                    }
                    Some(Check::Checking) => icon_line(ui, Icon::Clock, "Checking this PC's card and driver", SOFT),
                    Some(Check::Failed(e)) => bad_line(ui, &format!("Could not check: {e}")),
                    None if ready => icon_line(
                        ui,
                        Icon::Info,
                        "Not checked yet. Nothing is checked or prepared until you press a button here, or turn on \
                         Prepare automatically before Play.",
                        SOFT,
                    ),
                    Some(Check::Unknown) | None => {
                        icon_line(ui, Icon::Info, "Pick the game folder first.", SOFT);
                    }
                }

                if running {
                    ui.add_space(6.0);
                    self.prep_progress(ui, &prep);
                }
                match self.prepcard.waiting {
                    Waiting::No => {}
                    Waiting::Check => {
                        ui.add_space(4.0);
                        callout(
                            ui,
                            Icon::Clock,
                            ACCENT,
                            &format!(
                                "Play is waiting for the check of this PC's card and driver ({} s at most).",
                                CHECK_LIMIT.as_secs()
                            ),
                        );
                    }
                    Waiting::Prep if stopping => {
                        ui.add_space(4.0);
                        callout(ui, Icon::Clock, ACCENT, "Stopping larp prep; the game starts as soon as it has stopped.");
                    }
                    Waiting::Prep => {
                        ui.add_space(4.0);
                        callout(ui, Icon::Clock, ACCENT, "Play is waiting: the game starts when this is done.");
                    }
                }
                if !running && let Some(last) = &self.prepcard.last {
                    outcome_lines(ui, last);
                }

                ui.add_space(6.0);
                let checking = matches!(check, Some(Check::Checking));
                let can_prep = ready && !game_busy && !moving && !checking && !self.tool.is_busy();
                let wanted = matches!(&check, Some(Check::Known { need, .. }) if need.wanted());
                let ctx = ui.ctx().clone();
                ui.horizontal_wrapped(|ui| {
                    // Whenever Play waits, for anything.
                    if self.prepcard.waiting != Waiting::No
                        && button(ui, Some(Icon::Play), "Skip this time", true, !stopping)
                            .on_hover_text("Start the game without waiting; what was prepared is kept")
                            .clicked()
                    {
                        self.skip_wait(&ctx);
                    }
                    if running {
                        if button(ui, Some(Icon::Stop), if stopping { "Stopping..." } else { "Cancel" }, false, !stopping)
                            .on_hover_text("Stop now; every file written so far is whole and kept")
                            .clicked()
                        {
                            self.prepcard.waiting = Waiting::No;
                            self.prepcard.waiting_auto = false;
                            prep.cancel(&self.wake);
                        }
                    } else {
                        let label = match &check {
                            Some(Check::Known { need: Need::Ready, .. }) => "Prepare again",
                            _ => "Prepare now",
                        };
                        let clicked = button(ui, None, label, wanted, can_prep)
                            .on_hover_text(if game_busy {
                                "Not while the game runs"
                            } else if moving {
                                "Not while your old cache is copied in"
                            } else {
                                "Runs larp prep for this game with your settings"
                            })
                            .clicked();
                        if clicked {
                            self.prep_now(&ctx);
                        }
                        let again = matches!(check, Some(Check::Known { .. } | Check::Failed(_)));
                        if button(ui, None, if again { "Check again" } else { "Check" }, false, ready && !game_busy && !checking)
                            .on_hover_text("Asks larp.exe what this PC's card and driver need; it makes the card's device for a moment")
                            .clicked()
                        {
                            self.check_shaders_now();
                        }
                    }
                });

                widgets::divider(ui);
                setting(
                    ui,
                    "Prepare automatically before Play",
                    "Play prepares first after a larp or driver update.",
                    |ui| {
                        toggle(ui, &mut self.settings.prep_before_play);
                    },
                );
                // Glass parts its rows as its other lists do.
                if super::glass::on() {
                    widgets::divider(ui);
                }
                setting(
                    ui,
                    "Low priority",
                    "Leaves the processor to you. From the next prep.",
                    |ui| {
                        toggle(ui, &mut self.settings.prep_low_priority);
                    },
                );
                if super::glass::on() {
                    widgets::divider(ui);
                }
                let mut shown =
                    super::askfirst::shown_on(self.settings.prep_when_away, self.prepcard.ask_away);
                setting(
                    ui,
                    "Prepare after a driver update while I'm away",
                    "Builds shaders when the PC is idle after an update.",
                    |ui| {
                        if toggle(ui, &mut shown).clicked() {
                            super::askfirst::ask_click(
                                &mut self.settings.prep_when_away,
                                &mut self.prepcard.ask_away,
                            );
                        }
                    },
                );
                super::askfirst::asked(
                    ui,
                    &mut self.settings.prep_when_away,
                    &mut self.prepcard.ask_away,
                    AWAY_WARNING,
                    "Turn on",
                );

                self.older_caches(ui, &prep, running || game_busy || moving);
            },
        );
    }

    /// The stage, its bar, how far and how long, while a prep runs.
    pub(super) fn prep_progress(&self, ui: &mut egui::Ui, prep: &Prep) {
        let p = prep.progress();
        let Some(stage) = p.stage else {
            icon_line(ui, Icon::Clock, "Starting larp prep", SOFT);
            return;
        };
        ui.label(RichText::new(stage.label()).font(semibold(14.0)).color(TEXT));
        bar(ui, ui.available_width(), p.fraction());
        let amount = match stage {
            Stage::Scan => format!("{} of {} MB read", fmt::count(p.done), fmt::count(p.total)),
            Stage::Translate => format!("{} of {} shaders", fmt::count(p.done), fmt::count(p.total)),
            Stage::Pipelines | Stage::Fill => format!("{} of {} pipelines", fmt::count(p.done), fmt::count(p.total)),
            Stage::Write => format!("{} of {} written", fmt::count(p.done), fmt::count(p.total)),
        };
        let eta = match p.eta() {
            Some(secs) => format!("about {} left in this step", duration(secs)),
            None => "measuring the rate".to_owned(),
        };
        ui.label(
            RichText::new(format!("{amount}  ·  {eta}  ·  {} so far", duration(prep.running_for())))
                .size(12.5)
                .color(WEAK),
        );
    }

    /// Older caches found on the PC: what they hold that this larp reads,
    /// the import, and stale pipelines that may be deleted. Looked for only
    /// when the player asks.
    fn older_caches(&mut self, ui: &mut egui::Ui, prep: &Arc<Prep>, held: bool) {
        let finding = prep.finding.load(Ordering::Relaxed);
        let moving = prep.moving.load(Ordering::Relaxed);
        let found = prep.found.lock().ok().and_then(|f| f.clone());
        widgets::divider(ui);
        if !finding && found.is_none() && !moving {
            if self.prepcard.want_find {
                icon_line(ui, Icon::Clock, "Checking this PC's card first, then looking for older caches", SOFT);
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Older larp caches on this PC can be imported, so less is made again.")
                        .size(13.0)
                        .color(SOFT),
                );
                let can = self.ready() && !held && !matches!(prep.check(), Some(Check::Failed(_)));
                if button(ui, None, "Find older caches", false, can)
                    .on_hover_text("Looks in the usual places and the top two levels of each drive, half a minute at most")
                    .clicked()
                {
                    self.find_older_caches();
                }
            });
            return;
        }
        if finding {
            ui.label(
                RichText::new(format!(
                    "Looking for older caches ({} folders so far)",
                    fmt::count(prep.looked.load(Ordering::Relaxed))
                ))
                .size(13.0)
                .color(SOFT),
            );
            widgets::scan_line(ui, ui.available_width());
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        if moving {
            ui.label(
                RichText::new(format!("Copying: {} files so far", fmt::count(prep.moved.load(Ordering::Relaxed))))
                    .size(13.0)
                    .color(SOFT),
            );
            widgets::scan_line(ui, ui.available_width());
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        let Some(found) = found else { return };
        if let Some(text) = &self.prepcard.moved {
            ok_line(ui, text);
        }
        let (files, bytes) = found.reusable();
        let (stale_files, stale_bytes) = found.stale();
        let wake = self.wake.clone();
        let again = |me: &mut Self, ui: &mut egui::Ui| {
            if button(ui, None, "Find again", false, !held).clicked() {
                me.find_older_caches();
            }
        };
        if found.cut_short {
            ui.label(
                RichText::new("The search stopped after half a minute; there may be more.").size(12.5).color(WEAK),
            );
        }
        if found.others() == 0 && stale_files == 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("No older caches on this PC.").size(12.5).color(WEAK));
                again(self, ui);
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let n = found.others();
            let text = match found.with_reusable() {
                0 => format!("Found {n} older {}, nothing in them this larp reads", caches(n)),
                _ => format!("Found {n} older {}: {} reusable files ({})", caches(n), fmt::count(files), fmt::bytes(bytes)),
            };
            if found.others() > 0 {
                ui.label(RichText::new(text).size(13.5).color(TEXT));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if files > 0
                && button(ui, None, "Import", true, !held)
                    .on_hover_text(if held {
                        "Not while the game runs, a prep goes or your old cache is copied in"
                    } else {
                        "Copies them into this cache; nothing found is moved or changed"
                    })
                    .clicked()
            {
                prep.start_import(&self.paths, &self.settings, &wake);
            }
            let label = if self.prepcard.show_found { "Hide details" } else { "Details" };
            if (found.others() > 0 || stale_files > 0) && button(ui, None, label, false, true).clicked() {
                self.prepcard.show_found = !self.prepcard.show_found;
            }
            again(self, ui);
        });
        if stale_files > 0 {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} of pipelines built for older drivers of this card, which nothing reads now",
                        fmt::bytes(stale_bytes)
                    ))
                    .size(13.0)
                    .color(SOFT),
                );
                if !self.prepcard.confirm_free
                    && button(ui, None, &format!("Free {}...", fmt::bytes(stale_bytes)), false, !held).clicked()
                {
                    self.prepcard.confirm_free = true;
                }
            });
            if self.prepcard.confirm_free {
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    &format!(
                        "This deletes {} files in {} folders of pipelines made for this card under older drivers. \
                         Nothing else is touched; a driver rolled back would make them again.",
                        fmt::count(stale_files),
                        found.caches.iter().flat_map(|c| &c.parts).filter(|p| matches!(p.verdict, Verdict::Stale(_))).count()
                    ),
                );
                ui.horizontal(|ui| {
                    if super::pages::danger_button(ui, "Delete them").clicked() && !held {
                        self.prepcard.confirm_free = false;
                        prep.start_free(&self.paths, &self.settings, &wake);
                    }
                    if button(ui, None, "Keep them", false, true).clicked() {
                        self.prepcard.confirm_free = false;
                    }
                });
            }
        }
        if self.prepcard.show_found {
            ui.add_space(4.0);
            found_details(ui, &found);
        }
    }

    /// The player asked for the search: it starts once the identity is
    /// known, checked first if it is not.
    fn find_older_caches(&mut self) {
        self.prepcard.engaged = true;
        self.prepcard.want_find = true;
        if !matches!(self.prepcard.prep.check(), Some(Check::Known { .. } | Check::Checking)) {
            self.prepcard.checked_for = None;
            self.prepcard.pending = None;
        }
    }
}

/// What a finished run left, or why it stopped.
fn outcome_lines(ui: &mut egui::Ui, outcome: &Outcome) {
    match outcome {
        Outcome::Done { left, .. } => {
            let not_ready = outcome.not_ready();
            if left.is_empty() && not_ready.is_none() {
                return;
            }
            ui.add_space(4.0);
            match not_ready {
                Some(why) => warn_line(ui, &format!("Not all prepared: {why}")),
                None => {
                    ui.label(RichText::new("Left for the game to make:").size(12.5).color(WEAK));
                }
            }
            for line in left {
                icon_line(ui, Icon::Info, line, SOFT);
            }
        }
        Outcome::Cancelled => icon_line(ui, Icon::Stop, "Stopped; what was done is kept.", SOFT),
        Outcome::Failed(e) => bad_line(ui, &format!("The last prep failed: {e}")),
    }
}

/// Every cache found and its parts, each with its verdict.
fn found_details(ui: &mut egui::Ui, found: &Findings) {
    for cache in &found.caches {
        ui.add_space(2.0);
        let title = if cache.active {
            format!("{} (this cache)", cache.root.display())
        } else {
            cache.root.display().to_string()
        };
        ui.add(egui::Label::new(RichText::new(title).font(mono(12.0)).color(SOFT)).truncate());
        for part in &cache.parts {
            let size = format!("{}, {} files, {}", part.what(), fmt::count(part.files), fmt::bytes(part.bytes));
            let (icon, colour, why) = match &part.verdict {
                Verdict::Reusable => (Icon::Check, GOOD, "reusable".to_owned()),
                Verdict::Other(why) => (Icon::Cross, WEAK, why.clone()),
                Verdict::Unverified(why) => (Icon::Warn, WARN, why.clone()),
                Verdict::Stale(why) => (Icon::Disk, WARN, why.clone()),
            };
            let label = format!("{size}: {why}");
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.vertical(|ui| icon_line(ui, icon, &label, colour));
            });
        }
    }
}

fn caches(n: usize) -> &'static str {
    if n == 1 { "cache" } else { "caches" }
}

/// A hairline track filled in the accent to `fraction`, gliding, and the
/// share as a figure at its end (as the Tools page's copies).
fn bar(ui: &mut egui::Ui, width: f32, fraction: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let t = widgets::glide(ui.ctx(), response.id.with("share"), fraction.clamp(0.0, 1.0), crate::motion::SLOW);
    let p = ui.painter();
    let y = rect.center().y;
    let track_w = width - 48.0;
    p.rect_filled(egui::Rect::from_min_size(pos2(rect.left(), y), vec2(track_w, 1.0)), 0.0, HAIRLINE);
    p.rect_filled(egui::Rect::from_min_size(pos2(rect.left(), y - 1.0), vec2(track_w * t, 3.0)), 0.0, ACCENT);
    widgets::paint_figure(
        p,
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        &format!("{:.0}%", f64::from(fraction) * 100.0),
        semibold(13.0),
        TEXT,
    );
}

/// Seconds as "40 s", "3 min", "1 h 05 min".
fn duration(secs: f64) -> String {
    let secs = secs.max(0.0).round() as u64;
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs.div_ceil(60)),
        _ => format!("{} h {:02} min", secs / 3600, (secs % 3600) / 60),
    }
}

/// The card as `LARPCITY_PREVIEW_PREP` asks (preview builds only):
/// `unchecked`, `never`, `stale`, `running`, `waiting`, `ready`, `found`;
/// and the prep while the player is away as `LARPCITY_PREVIEW_IDLEPREP`
/// asks (`away-` before it here): `running`, `stopping`, `play-auto` (Play
/// waits for it), `play-stop` (Play stops it), `done`, `stopped`, `failed`.
#[cfg(feature = "preview")]
fn preview(card: &mut PrepCard, kind: &str) {
    use std::path::PathBuf;

    use crate::cachefind::{FoundCache, Part};
    use crate::prep::Progress;
    use crate::prep::protocol::{Stamp, Why};

    let identity = Identity {
        translator: "a".repeat(64),
        build: "b".repeat(64),
        card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 0x0020_0000_1234_0010u64),
        place: "d".repeat(16),
        gpu: "AMD Radeon RX 9070".into(),
    };
    let stamp = Stamp { identity: identity.clone(), finished: 1_796_800_000, translations: 41_203, pipelines: 3_120 };
    let known = |need: Need, stamp: Option<Stamp>| Some(Check::Known { identity: identity.clone(), need, stamp: stamp.map(Box::new) });
    let found = Findings {
        caches: vec![
            FoundCache {
                root: PathBuf::from(r"D:\Games\LarpCity-1.4\cache"),
                active: false,
                parts: vec![
                    Part {
                        kind: Kind::Translations,
                        path: PathBuf::from(r"D:\Games\LarpCity-1.4\cache\shaders"),
                        files: 38_412,
                        bytes: 912 << 20,
                        verdict: Verdict::Reusable,
                    },
                    Part {
                        kind: Kind::Blobs(identity.card.clone()),
                        path: PathBuf::new(),
                        files: 2_918,
                        bytes: 1_310 << 20,
                        verdict: Verdict::Reusable,
                    },
                ],
            },
            FoundCache {
                root: PathBuf::from(r"E:\larp-old\cache"),
                active: false,
                parts: vec![Part {
                    kind: Kind::Translations,
                    path: PathBuf::new(),
                    files: 20_114,
                    bytes: 401 << 20,
                    verdict: Verdict::Unverified(
                        "no record of the translator that made it: can't verify, not imported".into(),
                    ),
                }],
            },
            FoundCache {
                root: PathBuf::from(r"C:\Larp\cache"),
                active: true,
                parts: vec![Part {
                    kind: Kind::Blobs(format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 0x0020_0000_1200_0004u64)),
                    path: PathBuf::new(),
                    files: 3_002,
                    bytes: 1_402 << 20,
                    verdict: Verdict::Stale(
                        "this card now runs driver 32.0.4660.16, which never reads them".into(),
                    ),
                }],
            },
        ],
        cut_short: false,
    };
    let running = || {
        let mut p = Progress::default();
        p.take("prep: stage=translate done=0 total=41203", 0.0);
        p.take("prep: stage=translate done=9800 total=41203", 30.0);
        p.take("prep: stage=translate done=15240 total=41203", 46.0);
        p
    };
    card.checked_for = Some(String::new());
    match kind {
        "unchecked" => card.prep.stand_in(None, None, None),
        "never" => card.prep.stand_in(known(Need::Never, None), None, None),
        // A card larp.exe stops on: the check and a prep, both ended by it.
        "refused" => {
            let why = "this graphics card or its driver lacks something the game needs";
            card.prep.stand_in(Some(Check::Failed(why.into())), None, None);
            card.last = Some(Outcome::Failed(format!("{why}; see logs\\prep.log")));
        }
        "stale" => card.prep.stand_in(known(Need::Stale(vec![Why::Version, Why::Driver]), Some(stamp)), None, None),
        "running" => card.prep.stand_in(known(Need::Stale(vec![Why::Driver]), Some(stamp)), Some(running()), None),
        "waiting" => {
            card.prep.stand_in(known(Need::Never, None), Some(running()), None);
            card.waiting = Waiting::Prep;
        }
        "found" => {
            card.prep.stand_in(known(Need::Ready, Some(stamp)), None, Some(found));
            card.show_found = true;
        }
        "away-running" | "away-stopping" => {
            card.prep.stand_in(known(Need::Stale(vec![Why::Driver]), Some(stamp)), Some(running()), None);
            card.away_run = Some("the new driver");
            if kind == "away-stopping" {
                card.prep.stand_in_stopping();
            }
        }
        "away-play-auto" | "away-play-stop" => {
            card.prep.stand_in(known(Need::Stale(vec![Why::Driver]), Some(stamp)), Some(running()), None);
            card.waiting = Waiting::Prep;
            card.waiting_auto = kind == "away-play-auto";
            if kind == "away-play-stop" {
                card.prep.stand_in_stopping();
            }
        }
        "away-done" | "away-stopped" | "away-failed" => {
            let fresh = Stamp { finished: 1_797_010_000, ..stamp.clone() };
            let (need, kept, outcome) = match kind {
                "away-done" => (
                    Need::Ready,
                    fresh,
                    Outcome::Done {
                        summary: vec![("translations".into(), "41203".into()), ("pipelines".into(), "3120".into())],
                        left: Vec::new(),
                    },
                ),
                "away-stopped" => (Need::Stale(vec![Why::Driver]), stamp, Outcome::Cancelled),
                _ => (
                    Need::Stale(vec![Why::Driver]),
                    stamp,
                    Outcome::Failed("larp.exe ended with code 3; see logs\\prep.log".into()),
                ),
            };
            card.prep.stand_in(known(need, Some(kept)), None, None);
            card.last = Some(outcome.clone());
            card.away_last = Some(("the new driver", outcome));
        }
        _ => card.prep.stand_in(known(Need::Ready, Some(stamp)), None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prep::protocol::Why;

    fn identity() -> Identity {
        Identity {
            translator: "a".repeat(64),
            build: "b".repeat(64),
            card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 7),
            place: "d".repeat(16),
            gpu: String::new(),
        }
    }

    fn known(need: Need) -> Check {
        Check::Known { identity: identity(), need, stamp: None }
    }

    #[test]
    fn preparing_while_away_says_what_it_runs_before_it_turns_on() {
        let row = super::super::cmdpal::rows()
            .iter()
            .find(|r| r.title == "Prepare after a driver update while I'm away")
            .expect("the row is there");
        assert!(!row.about.is_empty() && row.about.len() <= 60, "{}", row.about);
        assert!(AWAY_WARNING.len() <= 120, "{AWAY_WARNING}");
        assert!(AWAY_WARNING.contains("full shader build"), "{AWAY_WARNING}");
        assert!(AWAY_WARNING.contains("idle"), "{AWAY_WARNING}");
        assert!(!crate::config::Settings::default().prep_when_away, "off by default");
    }

    /// With "Prepare automatically" off (the default), Play never waits for
    /// anything but a prep the player started.
    #[test]
    fn play_does_not_wait_unless_asked() {
        for check in [None, Some(Check::Checking), Some(known(Need::Never)), Some(Check::Failed("x".into()))] {
            assert_eq!(gate(Waiting::No, false, false, false, check.as_ref(), ""), Gate::Go, "{check:?}");
        }
        assert_eq!(gate(Waiting::No, true, false, false, None, ""), Gate::WaitPrep);
    }

    /// A prep that started while the player was away is stopped by Play,
    /// unless Play was asked to prepare first: then Play waits for it as for
    /// its own.
    #[test]
    fn play_stops_a_prep_it_did_not_ask_for_or_takes_it_over() {
        let stale = known(Need::Stale(vec![Why::Driver]));
        for check in [None, Some(&stale), Some(&Check::Checking)] {
            assert_eq!(gate(Waiting::No, true, true, false, check, ""), Gate::StopAway, "{check:?}");
            assert_eq!(gate(Waiting::No, true, true, true, check, ""), Gate::TakeAway, "{check:?}");
        }
        // Held back or not, it is the run going that counts.
        let failed = identity_key(&identity());
        assert_eq!(gate(Waiting::No, true, true, true, Some(&stale), &failed), Gate::TakeAway);
        // Play pressed again while it waits: it says where.
        assert_eq!(gate(Waiting::Prep, true, true, false, Some(&stale), ""), Gate::Waiting);
        // Not running any more (it ended as Play was pressed): Play's own gate.
        assert_eq!(gate(Waiting::No, false, true, false, Some(&stale), ""), Gate::Go);
        assert_eq!(gate(Waiting::No, false, true, true, Some(&stale), ""), Gate::Prepare);
    }

    #[test]
    fn play_prepares_first_when_asked_and_wanted() {
        let gate = |check: Option<Check>, failed: &str| gate(Waiting::No, false, false, true, check.as_ref(), failed);
        assert_eq!(gate(None, ""), Gate::Check);
        assert_eq!(gate(Some(Check::Checking), ""), Gate::WaitCheck);
        assert_eq!(gate(Some(known(Need::Never)), ""), Gate::Prepare);
        assert_eq!(gate(Some(known(Need::Stale(vec![Why::Driver]))), ""), Gate::Prepare);
        assert_eq!(gate(Some(known(Need::Ready)), ""), Gate::Go);
        // A check that failed or did not answer: Play goes ahead.
        assert_eq!(gate(Some(Check::Failed("did not answer".into())), ""), Gate::Go);
        assert_eq!(gate(Some(Check::Unknown), ""), Gate::Go);
    }

    /// A prep that failed for this build and driver is not run again by
    /// Play; another build or driver is.
    #[test]
    fn a_failed_identity_is_not_prepared_again_by_play() {
        let failed = identity_key(&identity());
        assert_eq!(gate(Waiting::No, false, false, true, Some(&known(Need::Never)), &failed), Gate::Go);
        let newer = Check::Known {
            identity: Identity { card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 8), ..identity() },
            need: Need::Stale(vec![Why::Driver]),
            stamp: None,
        };
        assert_eq!(gate(Waiting::No, false, false, true, Some(&newer), &failed), Gate::Prepare);
    }

    #[test]
    fn play_pressed_again_while_waiting_says_where() {
        for waiting in [Waiting::Check, Waiting::Prep] {
            assert_eq!(gate(waiting, true, false, true, Some(&Check::Checking), ""), Gate::Waiting);
        }
    }
}
