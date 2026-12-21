//! "Test my PC" in the window: the Runs page's card through the test's
//! states, the Play page's note while its game runs, and the steps that
//! start it, follow its game and put its report together
//! (`crate::testpc` does the work).
//!
//! Nothing here runs while the game does: the card is drawn when the page
//! is, and the report's thread starts once the game has closed.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, Label, RichText, Sense, vec2};

use super::theme::*;
use super::widgets::{self, Icon, NoticeTone, bad_line, button, card_with, chip, icon_line, stat, warn_line};
use super::{App, Page};
use crate::fmt;
use crate::run::{self, Phase};
use crate::testpc::collect::{self, Job};
use crate::testpc::strip::Private;
use crate::testpc::{self, AtStart, Done, End, Running, State};

/// The test as the window has it.
#[derive(Default)]
pub struct TestView {
    state: State,
    /// What the report's thread gave, once it has.
    result: Arc<Mutex<Option<Result<Done, String>>>>,
    /// The state before the button was pressed, back if the start is held.
    before: Option<State>,
    /// A stand-in state from `LARPCITY_PREVIEW_TESTPC`: nothing is started.
    #[cfg(feature = "preview")]
    preview: bool,
}

impl TestView {
    fn previewing(&self) -> bool {
        #[cfg(feature = "preview")]
        return self.preview;
        #[cfg(not(feature = "preview"))]
        false
    }
}

/// The words the card says the shaders are prepared first with.
const PREPARED_FIRST: &str = "If the shaders need preparing for this build and driver, they are prepared first: that \
                              does what a warm-up run would, so the test needs none.";

impl App {
    /// The test's state, and `launcher.ini`'s line for it.
    fn set_test(&mut self, state: State) {
        self.settings.pc_test = state.to_line();
        self.testpc.state = state;
    }

    /// Play is waiting for the shaders for the test.
    pub(super) fn test_starting(&self) -> bool {
        matches!(self.testpc.state, State::Starting { .. })
    }

    /// A test under way or just done: the card has more to say than its
    /// button.
    pub(super) fn test_active(&self) -> bool {
        !matches!(self.testpc.state, State::Idle | State::Stopped(_))
    }

    /// The test's game, started by this launcher, has not ended yet.
    fn test_running(&self) -> Option<&Running> {
        match &self.testpc.state {
            State::Running(r) if r.end.is_none() => Some(r),
            _ => None,
        }
    }

    /// The test's game was started by a launcher that has closed since: its
    /// end is not followed (nothing looks while the game runs).
    fn test_orphaned(&self) -> bool {
        self.test_running().is_some() && !self.game.phase().busy()
    }

    /// At the start: a test a closed launcher left. Its timing switch goes
    /// back to what the player had; its report is put together now when
    /// its game has ended, or on a click once it has.
    pub(super) fn testpc_at_start(&mut self) {
        #[cfg(feature = "preview")]
        if let Ok(kind) = std::env::var("LARPCITY_PREVIEW_TESTPC") {
            preview(self, &kind);
            return;
        }
        let logs = self.paths.logs();
        let (what, card_times) = testpc::at_start(&self.settings.pc_test, || {
            crate::live::read(&logs, 0, std::time::SystemTime::now()).is_some()
        });
        if let Some(before) = card_times {
            self.settings.card_times = before;
        }
        match what {
            AtStart::Wait(r) => self.set_test(State::Running(r)),
            AtStart::Collect(r) => self.collect_test(r),
            // What the line holds, or nothing for a line that cannot be read.
            AtStart::Keep(state) => self.set_test(state),
        }
    }

    /// The button: the test starts as Play does, the shaders first when
    /// they need it.
    pub(super) fn start_test(&mut self, ctx: &egui::Context) {
        if self.testpc.previewing() {
            self.toast(ctx, Icon::Info, WEAK, "Preview build: nothing is started");
            return;
        }
        if !self.testpc.state.can_start() {
            return;
        }
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Info, WARN, "Close the game first: the test starts it itself");
            return;
        }
        if !self.ready() {
            self.toast(ctx, Icon::Warn, WARN, "Pick the game folder first (Play page)");
            return;
        }
        self.testpc.before = Some(self.testpc.state.clone());
        self.set_test(State::Starting { prepared: false });
        self.start_game(ctx);
        // Held before the gate (an update, a move, an import): the toast
        // said why, and the card is as it was. Not while the Safe Mode
        // question waits on the Play page: the test starts with its answer.
        if self.test_starting() && !self.prepcard.waiting() && !self.askfirst.asks_safe() && !self.game.phase().busy() {
            let before = self.testpc.before.take().unwrap_or_default();
            self.set_test(before);
        }
    }

    /// Before the test's game starts (`launch_game`): "Where frame time
    /// goes" on for this run. What the player had, and when Play went.
    pub(super) fn test_before_launch(&mut self) -> Option<(bool, u64)> {
        if !self.test_starting() {
            return None;
        }
        let before = std::mem::replace(&mut self.settings.card_times, true);
        Some((before, fmt::now()))
    }

    /// The test's game has been started (`launch_game`) with `switches`.
    pub(super) fn test_launched(
        &mut self,
        (card_times_before, launched): (bool, u64),
        switches: Vec<(String, String)>,
    ) {
        let State::Starting { prepared } = self.testpc.state else {
            return;
        };
        let env = self.settings.environment(&self.paths);
        let menu = !env
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("LARP_GG") && v.trim().eq_ignore_ascii_case("off"));
        let menu_file = crate::runs::title_folder_at_start(&self.settings, &self.paths)
            .map(|f| crate::runs::ini_values(&crate::runs::read_text(&f.join("menu_style.ini"))))
            .unwrap_or_default();
        let (key, chord) = testpc::gg_key(&menu_file);
        let prepared = prepared || self.prepcard.waiting_for_prep();
        let shaders = self.prepcard.shaders_words(prepared, &self.settings);
        self.testpc.before = None;
        self.set_test(State::Running(Running {
            launched,
            card_times_before,
            shaders,
            key,
            chord,
            menu,
            switches,
            end: None,
        }));
    }

    /// The test's game ended (`follow_phase`): its end kept, the timing
    /// switch put back as the player had it, the report put together.
    /// Whether it was the test's.
    pub(super) fn test_game_ended(&mut self, ctx: &egui::Context, phase: &Phase, played: u64) -> bool {
        let Some(r) = self.test_running() else {
            return false;
        };
        let mut r = r.clone();
        self.settings.card_times = r.card_times_before;
        let code = match phase {
            Phase::Ended { code, .. } => *code,
            _ => None,
        };
        r.end = Some(End {
            at: fmt::now(),
            code,
            seconds: played,
            stopped: self.game.stopped(),
        });
        self.collect_test(r);
        self.go(Page::Runs, ctx);
        true
    }

    /// The test's start ended before its game ran (`follow_phase`): the
    /// start was cancelled, or failed.
    pub(super) fn test_start_ended(&mut self, phase: &Phase) {
        let Some(r) = self.test_running() else {
            return;
        };
        self.settings.card_times = r.card_times_before;
        let why = match phase {
            Phase::Failed(e) => format!("The game could not start, so the test stopped: {e}"),
            _ => "The game's start was cancelled, so the test stopped.".to_owned(),
        };
        self.set_test(State::Stopped(why));
    }

    /// Play while the test's report is being put together, or while a test
    /// a closed launcher left waits: the report comes first (a new run
    /// would set its log aside). True when Play waits.
    pub(super) fn test_holds_play(&mut self, ctx: &egui::Context) -> bool {
        if matches!(self.testpc.state, State::Collecting(_)) {
            self.toast(ctx, Icon::Clock, ACCENT, "One moment: the PC test's report is being put together");
            return true;
        }
        if self.test_orphaned() && !self.testpc.previewing() {
            self.finish_test(ctx);
            return true;
        }
        false
    }

    /// Puts the report of `run` together on a thread of its own.
    fn collect_test(&mut self, run: Running) {
        let (logs, root) = (self.paths.logs(), self.paths.root.clone());
        let game_dir = self.settings.game_dir.clone();
        let (card, hz) = (self.card.clone(), self.refresh_hz);
        if let Ok(mut r) = self.testpc.result.lock() {
            *r = None;
        }
        let slot = Arc::clone(&self.testpc.result);
        let wake = self.wake.clone();
        let job_run = run.clone();
        let spawned = std::thread::Builder::new().name("pc-test".into()).spawn(move || {
            let job = Job {
                logs,
                run: job_run,
                now: fmt::now(),
                pc: collect::this_pc(card, hz),
                private: Private::of_this_pc(&game_dir, &root),
            };
            let result = collect::collect(&job);
            if let Ok(mut r) = slot.lock() {
                *r = Some(result);
            }
            wake();
        });
        match spawned {
            Ok(_) => self.set_test(State::Collecting(run)),
            Err(e) => {
                let why = format!("The launcher could not start the report ({e}). Press Try again.");
                self.set_test(State::Unwritten(run, why));
            }
        }
    }

    /// "Finish test" for a test a closed launcher left: the report once its
    /// game has closed.
    fn finish_test(&mut self, ctx: &egui::Context) {
        if crate::live::read(&self.paths.logs(), 0, std::time::SystemTime::now()).is_some() {
            self.toast(ctx, Icon::Info, WARN, "The test's game still runs: close it first, then Finish test");
            return;
        }
        if let Some(r) = self.test_running().cloned() {
            self.toast(ctx, Icon::Clock, ACCENT, "Putting your test report together");
            self.collect_test(r);
        }
    }

    /// Every frame: the start waiting on the shaders, and the report's end.
    pub(super) fn poll_test(&mut self, ctx: &egui::Context) {
        if self.testpc.previewing() {
            return;
        }
        match &self.testpc.state {
            State::Starting { prepared } => {
                let prepared = *prepared || self.prepcard.waiting_for_prep();
                if !self.prepcard.waiting() && !self.game.phase().busy() {
                    // Play stopped waiting without starting the game.
                    self.testpc.before = None;
                    self.set_test(State::Stopped(
                        "The test was cancelled before the game started.".to_owned(),
                    ));
                } else {
                    self.testpc.state = State::Starting { prepared };
                }
            }
            State::Collecting(run) => {
                let run = run.clone();
                let Some(result) = self.testpc.result.lock().ok().and_then(|mut r| r.take()) else {
                    return;
                };
                match result {
                    Ok(done) => {
                        let text = match done.bench {
                            Some(_) => format!("Test report written: logs\\{}", done.file),
                            None => format!("Test report written (no benchmark was run): logs\\{}", done.file),
                        };
                        self.toast(ctx, Icon::Check, GOOD, text);
                        self.set_test(State::Done(done));
                    }
                    Err(why) => {
                        self.toast(ctx, Icon::Cross, BAD, "The test report could not be written");
                        self.set_test(State::Unwritten(run, why));
                    }
                }
            }
            _ => {}
        }
    }

    /// The play bar's line while the test's game runs.
    pub(super) fn test_hint(&self, phase: &Phase) -> Option<String> {
        let r = self.test_running().filter(|_| matches!(phase, Phase::Running { .. }))?;
        Some(if r.menu {
            format!(
                "Test my PC: in free roam press {} for GG Mod, Benchmark, Run benchmark; drive until it says saved, then close the game.",
                r.key
            )
        } else {
            "Test my PC: play a few minutes, then close the game (the benchmark needs Mod Menu on).".to_owned()
        })
    }

    /// The Play page's note while the test's game starts or runs.
    pub(super) fn test_notice(&mut self, ui: &mut egui::Ui) {
        let Some(r) = self.test_running().cloned() else {
            return;
        };
        if self.test_orphaned() {
            return;
        }
        widgets::notice_with(ui, "pc-test", NoticeTone::Neutral, "Test my PC", "In the game", |ui| {
            if r.menu {
                steps(ui, &testpc::steps(&r.key, r.chord));
            } else {
                warn_line(ui, testpc::menu_off(super::glass::on()));
            }
        });
    }

    /// The Runs page's card.
    pub(super) fn test_card(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let state = self.testpc.state.clone();
        let orphaned = self.test_orphaned();
        let preview = self.testpc.previewing();
        let mut act = None;
        card_with(
            ui,
            Icon::Gauge,
            "Test my PC",
            |ui| {
                match &state {
                    State::Starting { .. } => chip(ui, "Preparing", WARN),
                    State::Running(_) if orphaned => chip(ui, "Waiting", WARN),
                    State::Running(_) => chip(ui, "Running", GOOD),
                    State::Collecting(_) => chip(ui, "Writing", WEAK),
                    State::Unwritten(..) => chip(ui, "Not written", BAD),
                    State::Done(_) => chip(ui, "Done", GOOD),
                    State::Idle | State::Stopped(_) => return,
                };
                if preview {
                    chip(ui, "Preview", WEAK);
                }
            },
            |ui| {
                if preview && !matches!(state, State::Idle | State::Stopped(_)) {
                    icon_line(ui, Icon::Info, "Preview build: stand-in figures, not a real run.", WEAK);
                    ui.add_space(2.0);
                }
                act = match &state {
                    State::Idle | State::Stopped(_) => self.test_idle(ui, &state),
                    State::Starting { .. } => self.test_preparing(ui),
                    State::Running(r) if orphaned => test_orphan(ui, r),
                    State::Running(r) => test_live(ui, r),
                    State::Collecting(_) => {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            widgets::spinner(ui.painter(), rect.center(), 7.0, ui.input(|i| i.time), ACCENT);
                            ui.label(
                                RichText::new("Putting the report together from this run's logs…")
                                    .size(13.5)
                                    .color(SOFT),
                            );
                        });
                        // The spinner asks for its own steps; the report's
                        // thread wakes the window when it is done.
                        None
                    }
                    State::Unwritten(_, why) => {
                        bad_line(ui, why);
                        ui.add_space(6.0);
                        buttons(ui, &[(Act::Retry, "Try again", true), (Act::Cancel, "Cancel test", false)])
                    }
                    State::Done(d) => test_done(ui, d, &self.paths.logs()),
                };
            },
        );
        match act {
            Some(Act::Start) => self.start_test(&ctx),
            Some(Act::Skip) => self.skip_wait(&ctx),
            Some(Act::Cancel) => self.cancel_test(&ctx),
            Some(Act::Finish) if !preview => self.finish_test(&ctx),
            Some(Act::Retry) if !preview => {
                if let Some(r) = self.testpc.state.running().cloned() {
                    self.collect_test(r);
                }
            }
            Some(Act::Copy) => self.copy_report(&ctx),
            Some(Act::Open) => {
                if let State::Done(d) = &self.testpc.state {
                    run::edit(&self.paths.logs().join(&d.file));
                }
            }
            Some(Act::Folder) => run::open(&self.paths.logs()),
            Some(Act::Finish | Act::Retry) | None => {}
        }
    }

    /// The card before a test in Glass: one row with the benchmark and its
    /// Sodium button, then how it works under a hairline.
    fn glass_test_idle(&self, ui: &mut egui::Ui) -> Option<Act> {
        use super::glass::{rows, tokens as g};
        let ready = self.ready() && !self.game.phase().busy();
        let mut clicked = false;
        rows::list_row(
            ui,
            "pc-test",
            Icon::Gauge,
            g::TIDE,
            "Run the in-game benchmark once",
            "Closing the game writes one report to send, personal details taken out.",
            false,
            |ui| {
                clicked = button(ui, Some(Icon::Play), "Test my PC", true, ready)
                    .on_hover_text(if ready {
                        "Prepares the shaders if they need it, then starts the game for the test"
                    } else if self.game.phase().busy() {
                        "Not while the game runs"
                    } else {
                        "Pick the game folder first (Play page)"
                    })
                    .clicked();
            },
        );
        let menu_on = self.test_menu_on();
        if !menu_on {
            warn_line(ui, testpc::menu_off(super::glass::on()));
        }
        rows::hairline(ui, rows::LEAD);
        ui.horizontal(|ui| {
            ui.add_space(rows::LEAD - 6.0);
            ui.vertical(|ui| {
                if widgets::disclosure(ui, egui::Id::unique("pc-test-how"), "How it works") {
                    ui.add_space(2.0);
                    icon_line(ui, Icon::Info, "The game starts with \"Where frame time goes\" on for this run alone.", SOFT);
                    icon_line(ui, Icon::Bolt, PREPARED_FIRST, SOFT);
                    if menu_on {
                        ui.add_space(4.0);
                        ui.label(RichText::new("In the game").font(g::strong(g::FOOTNOTE)).color(g::TEXT));
                        let (key, chord) = self.test_key();
                        steps(ui, &testpc::steps(&key, chord));
                    }
                }
            });
        });
        clicked.then_some(Act::Start)
    }

    /// The card before a test, or after one stopped: what it does, and the
    /// button.
    fn test_idle(&self, ui: &mut egui::Ui, state: &State) -> Option<Act> {
        if let State::Stopped(why) = state {
            warn_line(ui, why);
            ui.add_space(4.0);
        }
        if super::glass::on() {
            return self.glass_test_idle(ui);
        }
        ui.add(
            Label::new(
                RichText::new(
                    "Run the in-game benchmark once; closing the game writes one report to send, personal details taken out.",
                )
                .size(13.0)
                .color(SOFT),
            )
            .wrap(),
        );
        let menu_on = self.test_menu_on();
        if !menu_on {
            warn_line(ui, testpc::menu_off(super::glass::on()));
        }
        if widgets::disclosure(ui, egui::Id::unique("pc-test-how"), "How it works") {
            ui.add_space(2.0);
            icon_line(
                ui,
                Icon::Info,
                "The game starts with \"Where frame time goes\" on for this run alone.",
                SOFT,
            );
            icon_line(ui, Icon::Bolt, PREPARED_FIRST, SOFT);
            if menu_on {
                ui.add_space(4.0);
                ui.label(widgets::caps_job("In the game", display_strong(11.0), TEXT));
                let (key, chord) = self.test_key();
                steps(ui, &testpc::steps(&key, chord));
            }
        }
        ui.add_space(6.0);
        let ready = self.ready() && !self.game.phase().busy();
        let clicked = button(ui, Some(Icon::Play), "Test my PC", true, ready)
            .on_hover_text(if ready {
                "Prepares the shaders if they need it, then starts the game for the test"
            } else if self.game.phase().busy() {
                "Not while the game runs"
            } else {
                "Pick the game folder first (Play page)"
            })
            .clicked();
        clicked.then_some(Act::Start)
    }

    /// The card while Play waits for the shaders.
    fn test_preparing(&self, ui: &mut egui::Ui) -> Option<Act> {
        let prep = self.prepcard.prep_shared();
        if prep.is_running() {
            icon_line(ui, Icon::Bolt, "Preparing the shaders first; the game starts when they are done.", SOFT);
            ui.add_space(4.0);
            self.prep_progress(ui, &prep);
        } else {
            icon_line(ui, Icon::Clock, "Checking whether the shaders need preparing for this build and driver.", SOFT);
        }
        ui.add_space(2.0);
        icon_line(ui, Icon::Info, PREPARED_FIRST, WEAK);
        ui.add_space(6.0);
        buttons(ui, &[(Act::Skip, "Skip this time", false), (Act::Cancel, "Cancel test", false)])
    }

    /// Whether the in-game menus (and GG Mod, where the benchmark is) are on
    /// for the next start.
    pub(super) fn test_menu_on(&self) -> bool {
        !self
            .settings
            .environment(&self.paths)
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("LARP_GG") && v.trim().eq_ignore_ascii_case("off"))
    }

    /// GG Mod's key for the next start, as its menu's file has it.
    pub(super) fn test_key(&self) -> (String, bool) {
        if self.testpc.previewing() {
            return ("F9".to_owned(), true);
        }
        let values = crate::runs::title_folder_at_start(&self.settings, &self.paths)
            .map(|f| crate::runs::ini_values(&crate::runs::read_text(&f.join("menu_style.ini"))))
            .unwrap_or_default();
        testpc::gg_key(&values)
    }

    /// Cancel: a wait for the shaders stops, and the test with it; a test
    /// whose report is not written is let go.
    fn cancel_test(&mut self, ctx: &egui::Context) {
        if self.testpc.previewing() {
            return;
        }
        match &self.testpc.state {
            State::Starting { .. } => {
                self.prepcard.stop_waiting(&self.wake);
                self.testpc.before = None;
                self.set_test(State::Stopped("The test was cancelled before the game started.".to_owned()));
            }
            State::Running(r) | State::Unwritten(r, _) => {
                if r.end.is_none() {
                    self.settings.card_times = r.card_times_before;
                }
                self.set_test(State::Idle);
                self.toast(ctx, Icon::Stop, WEAK, "PC test cancelled");
            }
            _ => {}
        }
    }

    /// The report's text on the clipboard, as written.
    fn copy_report(&mut self, ctx: &egui::Context) {
        let State::Done(d) = &self.testpc.state else {
            return;
        };
        match std::fs::read_to_string(self.paths.logs().join(&d.file)) {
            Ok(text) => {
                ctx.copy_text(text.replace("\r\n", "\n"));
                self.toast(ctx, Icon::Check, GOOD, "Report copied: paste it in your message.");
            }
            Err(_) => self.toast(
                ctx,
                Icon::Warn,
                WARN,
                format!("logs\\{} is not there any more: Test again writes a new one", d.file),
            ),
        }
    }
}

/// What a button of the card asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Start,
    Skip,
    Cancel,
    Finish,
    Retry,
    Copy,
    Open,
    Folder,
}

/// A row of buttons; the one clicked.
fn buttons(ui: &mut egui::Ui, list: &[(Act, &str, bool)]) -> Option<Act> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for (act, words, primary) in list {
            let icon = match act {
                Act::Open => Some(Icon::Log),
                Act::Folder => Some(Icon::Folder),
                _ => None,
            };
            let response = if *act == Act::Copy {
                widgets::copy_button(ui, words, *primary, true)
            } else {
                button(ui, icon, words, *primary, true)
            };
            if response.clicked() {
                clicked = Some(*act);
            }
        }
    });
    clicked
}

/// The in-game steps, numbered.
fn steps(ui: &mut egui::Ui, list: &[String; 4]) {
    for (i, step) in list.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 19.0), Sense::hover());
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                (i + 1).to_string(),
                semibold(13.0),
                ACCENT,
            );
            ui.add(Label::new(RichText::new(step).size(13.5).color(TEXT)).wrap());
        });
    }
}

/// The card while the test's game runs.
fn test_live(ui: &mut egui::Ui, r: &Running) -> Option<Act> {
    ui.label(widgets::caps_job("In the game", display_strong(11.0), TEXT));
    if r.menu {
        steps(ui, &testpc::steps(&r.key, r.chord));
    } else {
        warn_line(ui, testpc::menu_off(super::glass::on()));
    }
    ui.add_space(4.0);
    icon_line(
        ui,
        Icon::Info,
        "Nothing runs beside the game: the report is put together after you close it.",
        WEAK,
    );
    if let Some(first) = r.shaders.chars().next() {
        let rest = &r.shaders[first.len_utf8()..];
        icon_line(ui, Icon::Bolt, &format!("Shaders: {}{rest}", first.to_lowercase()), WEAK);
    }
    None
}

/// The card for a test a closed launcher left while its game ran.
fn test_orphan(ui: &mut egui::Ui, r: &Running) -> Option<Act> {
    warn_line(
        ui,
        "The launcher was closed during the test. Once the test's game has closed too, Finish test puts the \
         report together from what the run left.",
    );
    ui.add_space(4.0);
    if r.menu {
        ui.label(widgets::caps_job("In the game", display_strong(11.0), TEXT));
        steps(ui, &testpc::steps(&r.key, r.chord));
    }
    ui.add_space(6.0);
    buttons(ui, &[(Act::Finish, "Finish test", true), (Act::Cancel, "Cancel test", false)])
}

/// The card with the test's result: the benchmark's figures large (or that
/// none was run), the report's file and what can be done with it.
fn test_done(ui: &mut egui::Ui, d: &Done, logs: &std::path::Path) -> Option<Act> {
    let figure = |v: Option<f64>, unit: &str, places: usize| {
        v.map_or_else(|| "–".to_owned(), |v| format!("{v:.places$} {unit}"))
    };
    let row = |ui: &mut egui::Ui, items: &[(String, &str)]| {
        let gap = 12.0;
        let n = items.len() as f32;
        let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(120.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for (value, caption) in items {
                stat(ui, w, Icon::Gauge, TEXT, value, caption);
            }
        });
    };
    match &d.bench {
        Some(h) => {
            ui.label(widgets::caps_job("In-game benchmark", display_strong(11.0), TEXT));
            row(
                ui,
                &[
                    (figure(h.avg_fps, "fps", 1), if h.frame_generation { "Average shown" } else { "Average" }),
                    (figure(h.low1_fps, "fps", 1), "1% low"),
                    (figure(h.p99_ms, "ms", 2), "99th percentile"),
                    (figure(h.longest_ms, "ms", 1), "Longest freeze"),
                    (h.over_50ms.map_or_else(|| "–".to_owned(), |n| format!("{n} frames")), "Over 50 ms"),
                ],
            );
            if let Some(game) = h.game_fps.filter(|_| h.frame_generation) {
                icon_line(ui, Icon::Info, &format!("Frame generation on: {game:.1} game frames a second."), WEAK);
            }
        }
        None => {
            warn_line(
                ui,
                "No benchmark was run, so the report has no benchmark figures. It has everything else: the whole \
                 run, where the frame time went, the settings that ran and this PC.",
            );
            if !d.menu {
                icon_line(ui, Icon::Info, testpc::menu_off(super::glass::on()), WEAK);
            }
            if let Some((avg, p99, low)) = d.run {
                ui.add_space(4.0);
                ui.label(widgets::caps_job("Whole run", display_strong(11.0), TEXT));
                row(
                    ui,
                    &[
                        (format!("{avg:.1} fps"), "Average"),
                        (format!("{low:.1} fps"), "1% low"),
                        (format!("{p99:.2} ms"), "99th percentile"),
                    ],
                );
            }
        }
    }
    ui.add_space(4.0);
    let mut about = format!("Report: logs\\{}", d.file);
    if d.written > 0 {
        about.push_str(&format!(", written {}", fmt::ago(d.written, fmt::now())));
    }
    about.push_str(". User name, computer name, folders and e-mail addresses are taken out.");
    ui.add(Label::new(RichText::new(about).size(12.5).color(WEAK)).wrap())
        .on_hover_text(logs.join(&d.file).display().to_string());
    ui.add_space(6.0);
    buttons(
        ui,
        &[
            (Act::Copy, "Copy report", true),
            (Act::Open, "Open report", false),
            (Act::Folder, "Open logs folder", false),
            (Act::Start, "Test again", false),
        ],
    )
}

/// The card as `LARPCITY_PREVIEW_TESTPC` asks (preview builds only):
/// `idle`, `preparing` (with `LARPCITY_PREVIEW_PREP=waiting`), `running`
/// (with `LARPCITY_PREVIEW_PHASE=running`), `waiting` (a closed launcher's
/// test), `writing`, `unwritten`, `done`, `done-nobench`, `stopped`. The
/// done ones write their stand-in report into `logs\` if it is not there.
#[cfg(feature = "preview")]
fn preview(app: &mut App, kind: &str) {
    use crate::testpc::Headline;
    use crate::testpc::report::{self, Facts, Pc};

    app.testpc.preview = true;
    let now = fmt::now();
    let run = Running {
        launched: now - 900,
        card_times_before: false,
        shaders: "Prepared just before the test: every pipeline was built before play, as a warm-up run would have done."
            .into(),
        key: "F9".into(),
        chord: true,
        menu: true,
        switches: vec![
            ("frame_rate".into(), "uncap".into()),
            ("resolution".into(), "2560x1440".into()),
            ("upscaler".into(), "fsr".into()),
            ("upscaler_scale".into(), "quality".into()),
            ("frame_generation".into(), "2x".into()),
            ("card_times".into(), "on".into()),
        ],
        end: None,
    };
    let bench = Headline {
        avg_fps: Some(142.6),
        game_fps: Some(71.3),
        low1_fps: Some(98.4),
        p99_ms: Some(11.42),
        longest_ms: Some(38.7),
        over_50ms: Some(0),
        frame_generation: true,
    };
    let done = |bench: Option<Headline>| Done {
        file: testpc::report_name(now - 60),
        written: now - 60,
        bench,
        run: Some((118.2, 14.8, 76.3)),
        menu: true,
    };
    let state = match kind {
        "preparing" => State::Starting { prepared: true },
        "running" | "waiting" => State::Running(run.clone()),
        "writing" => State::Collecting(run.clone()),
        "unwritten" => State::Unwritten(
            run.clone(),
            "The report could not be written in logs\\ (There is not enough space on the disk. (os error 112)). \
             Free some disk space or close what holds the folder, then press Try again."
                .into(),
        ),
        "done" => State::Done(done(Some(bench))),
        "done-nobench" => State::Done(done(None)),
        "stopped" => State::Stopped("The game's start was cancelled, so the test stopped.".into()),
        _ => State::Idle,
    };
    if let State::Done(d) = &state {
        let path = app.paths.logs().join(&d.file);
        if !path.exists() {
            let ended = Running {
                end: Some(End { at: now - 120, code: Some(0), seconds: 780, stopped: false }),
                ..run
            };
            let lines = collect::read_log(std::io::Cursor::new(PREVIEW_LOG)).unwrap_or_default();
            let benches = match d.bench {
                Some(_) => vec![crate::bench::Bench {
                    file: format!("benchmark-{}.txt", crate::config::stamp(now - 400)).into(),
                    started: Some(now - 460),
                    resolution: Some("2560x1440".into()),
                    upscaler: Some("FSR quality".into()),
                    frame_generation: Some("2x".into()),
                    frame_cap: Some(crate::bench::Cap::Uncapped),
                    scene: Some("free roam".into()),
                    seconds: Some(60.0),
                    game_frames: Some(4278),
                    shown_frames: Some(8556),
                    avg_fps: bench.avg_fps,
                    game_fps: bench.game_fps,
                    low1_fps: bench.low1_fps,
                    p99_ms: bench.p99_ms,
                    longest_ms: bench.longest_ms,
                    over_50ms: bench.over_50ms,
                    ..crate::bench::Bench::default()
                }],
                None => Vec::new(),
            };
            let facts = Facts {
                written: d.written,
                run: &ended,
                log: Some("logs\\play.log".into()),
                lines,
                benches,
                pc: Pc {
                    card: app.card.clone(),
                    refresh_hz: app.refresh_hz,
                    windows: crate::pccheck::windows_version(),
                    launcher: format!("{} (preview build)", crate::VERSION),
                    ..Pc::default()
                },
            };
            let text = format!(
                "PREVIEW STAND-IN: made by the preview build, not by a real run.\n\n{}",
                report::text(&facts, &Private::default())
            );
            let _ = std::fs::create_dir_all(app.paths.logs());
            let _ = crate::config::write_replacing(&path, text.replace('\n', "\r\n"));
        }
    }
    app.testpc.state = state;
}

/// The stand-in report's play.log (preview builds only): larp's lines as
/// it writes them, with made-up figures.
#[cfg(feature = "preview")]
const PREVIEW_LOG: &str = "[launcher] ViceLarp launcher (preview build)\n\
larp           build v1.3.0-amd (AMD build), commit 0123456789ab (preview stand-in)\n\
os             Windows 10.0 build 26100\n\
cpu            AMD Ryzen 7 9700X 8-Core Processor, 16 logical processors\n\
memory         32768 MB of RAM; commit limit 40960 MB (RAM and page file)\n\
gpu            AMD Radeon RX 9070 XT (vendor 0x1002, device 0x7550), driver 32.0.21001.9005, \
16304 MB of its own memory, the system's budget for this process 15600 MB\n\
INFO larp_gpu::fsr: FSR: the title's upscaler context made max_upscale=\"2560x1440\" runs=\"4.0.2\"\n\
INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), per frame over 10234 frames: \
graphics queue 6.12 ms in 41 kinds, compute queue 1.05 ms in 3 kinds; the heaviest as ms a frame \
(stretches a frame, the longest stretch in ms): draws 2.410 (310.0, 0.90); layer: upscaling 1.203 (1.0, 1.30); \
shadows 0.874 (12.0, 0.31); post 0.512 (4.0, 0.22)\n\
INFO larp: frame times over the whole run (the title's frames, from 10 s after the first): 52011 frames in \
440.0 s; average 118.2 fps (8.46 ms); median 8.30 ms, 95th percentile 11.20, 99th 14.80, 99.9th 22.10, \
longest 41.00; 1% low 76.3 fps, 0.1% low 51.3 fps; frames of 50 ms or more 0, of 100 ms or more 0\n";
