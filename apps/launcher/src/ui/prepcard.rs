//! The Shaders card on the Play page: whether the cache is prepared for this
//! larp and this card's driver, a prep with its progress and a Cancel, Play
//! waiting for one when it is wanted, and older caches found on the PC.
//!
//! The work is in `crate::prep` (the runs of `larp prep`, on threads) and
//! `crate::cachefind`; this is the window's side of it, built from `widgets`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use eframe::egui::{self, Align2, RichText, Sense, pos2, vec2};

use super::theme::*;
use super::widgets::{self, Icon, bad_line, button, callout, card_with, chip, icon_line, ok_line, setting, toggle, warn_line};
use super::{App, Page};
use crate::cachefind::{Findings, Verdict};
#[cfg(feature = "preview")]
use crate::cachefind::Kind;
use crate::fmt;
use crate::prep::protocol::{Need, Stage};
use crate::prep::{Check, Outcome, Prep};

/// What Play is waiting for.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Waiting {
    #[default]
    No,
    /// The check (Play was pressed while it ran).
    Check,
    /// The prep's end; the game starts then.
    Prep,
}

/// The card's state in the window, beside the shared `Prep`.
#[derive(Default)]
pub struct PrepCard {
    prep: Arc<Prep>,
    waiting: Waiting,
    /// The next Play goes straight to the game (after "Skip this time", or
    /// after a prep it waited for, whatever that prep left).
    skip_once: bool,
    /// What the identity was last asked for (the game and the variables of
    /// a run), and a change not yet asked about, since when.
    checked_for: Option<String>,
    pending: Option<(String, f64)>,
    find_started: bool,
    /// The last run's outcome, for what it left.
    last: Option<Outcome>,
    /// The last import's or deletion's result.
    moved: Option<String>,
    show_found: bool,
    confirm_free: bool,
    #[cfg(feature = "preview")]
    previewed: bool,
}

impl PrepCard {
    /// Whether a run of `larp prep` is going: the cache is not to be cleared
    /// or the game started meanwhile.
    pub fn running(&self) -> bool {
        self.prep.is_running()
    }
}

impl App {
    /// Every frame: the check at start and after a change of what it depends
    /// on, the search for older caches once, a run's end, and Play waiting.
    pub(super) fn poll_prep(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "preview")]
        if !self.prepcard.previewed {
            self.prepcard.previewed = true;
            if let Ok(kind) = std::env::var("LARPCITY_PREVIEW_PREP") {
                preview(&mut self.prepcard, &kind);
                return;
            }
        }
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_PREP").is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let busy = self.game.phase().busy();
        let prep = Arc::clone(&self.prepcard.prep);

        // The identity depends on the game and on the variables of a run: a
        // change is asked about once it has held a moment (typing in the
        // extra variables changes them at every key).
        let key = format!("{:?}{:?}", self.settings.game_exe(), self.settings.environment(&self.paths));
        if self.prepcard.checked_for.as_deref() != Some(key.as_str()) && !busy && !prep.is_running() {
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
        if busy && prep.finding.load(Ordering::Relaxed) {
            // The disk is the game's while it runs: searched again once it ends.
            prep.stop_find();
            self.prepcard.find_started = false;
        }
        if !self.prepcard.find_started && !busy && prep.identity().is_some() {
            self.prepcard.find_started = true;
            prep.start_find(&self.paths, &self.settings, &self.wake);
        }
        if let Some(text) = prep.moved_result.lock().ok().and_then(|mut m| m.take()) {
            self.toast(ctx, Icon::Check, GOOD, text.clone());
            self.prepcard.moved = Some(text);
        }

        if let Some(outcome) = prep.take_outcome() {
            prep.recheck_stamp(&self.paths, &self.settings, &self.wake);
            match &outcome {
                Outcome::Done { left, .. } if left.is_empty() => self.toast(ctx, Icon::Check, GOOD, "Shaders prepared"),
                Outcome::Done { .. } => self.toast(ctx, Icon::Check, GOOD, "Shaders prepared; what is left is on the Play page"),
                Outcome::Cancelled => self.toast(ctx, Icon::Stop, WEAK, "Preparing stopped; what was done is kept"),
                Outcome::Failed(e) => self.toast(ctx, Icon::Cross, BAD, format!("Preparing failed: {e}")),
            }
            self.prepcard.last = Some(outcome);
        }

        match self.prepcard.waiting {
            Waiting::Check if !matches!(prep.check(), Some(Check::Checking)) => {
                let wanted = matches!(prep.check(), Some(Check::Known { ref need, .. }) if need.wanted());
                if wanted && self.start_prep(ctx) {
                    self.prepcard.waiting = Waiting::Prep;
                } else {
                    self.play_now(ctx);
                }
            }
            Waiting::Prep if !prep.is_running() => self.play_now(ctx),
            _ => {}
        }
    }

    /// Play, past the gate.
    fn play_now(&mut self, ctx: &egui::Context) {
        self.prepcard.waiting = Waiting::No;
        self.prepcard.skip_once = true;
        self.start_game(ctx);
    }

    /// Starts a prep; false (and a toast) when it can't.
    fn start_prep(&mut self, ctx: &egui::Context) -> bool {
        if self.game.phase().busy() {
            return false;
        }
        let prep = Arc::clone(&self.prepcard.prep);
        match prep.start(&self.paths, &self.settings, self.settings.prep_low_priority, &self.wake) {
            Ok(()) => {
                self.prepcard.last = None;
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
        if std::mem::take(&mut self.prepcard.skip_once) {
            return false;
        }
        if self.prepcard.waiting != Waiting::No {
            return true;
        }
        let prep = Arc::clone(&self.prepcard.prep);
        if prep.is_running() {
            // Never both at once: the game starts when the prep ends.
            self.prepcard.waiting = Waiting::Prep;
            self.go(Page::Play, ctx);
            self.toast(ctx, Icon::Clock, ACCENT, "The game starts when the shaders are prepared");
            return true;
        }
        if !self.settings.prep_before_play || !self.ready() || self.game.phase().busy() {
            return false;
        }
        match prep.check() {
            Some(Check::Checking) => {
                self.prepcard.waiting = Waiting::Check;
                true
            }
            Some(Check::Known { need, .. }) if need.wanted() => {
                if !self.start_prep(ctx) {
                    return false;
                }
                self.prepcard.waiting = Waiting::Prep;
                self.go(Page::Play, ctx);
                self.toast(ctx, Icon::Clock, ACCENT, "Preparing shaders first; the game starts when they are done");
                true
            }
            _ => false,
        }
    }

    /// The Shaders card.
    pub(super) fn prep_card(&mut self, ui: &mut egui::Ui) {
        let prep = Arc::clone(&self.prepcard.prep);
        let check = prep.check();
        let running = prep.is_running();
        let game_busy = self.game.phase().busy();
        let now = ui.input(|i| i.time);
        card_with(
            ui,
            Icon::Bolt,
            "Shaders",
            |ui| match &check {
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
                match &check {
                    Some(Check::Known { need, stamp, .. }) => {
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
                    }
                    Some(Check::Checking) => icon_line(ui, Icon::Clock, "Checking this PC's card and driver", SOFT),
                    Some(Check::Failed(e)) => bad_line(ui, &format!("Could not check: {e}")),
                    Some(Check::Unknown) | None => {
                        icon_line(ui, Icon::Info, "Pick the game folder first.", SOFT);
                    }
                }

                if running {
                    ui.add_space(6.0);
                    self.prep_progress(ui, &prep);
                }
                if self.prepcard.waiting != Waiting::No {
                    ui.add_space(4.0);
                    callout(ui, Icon::Clock, ACCENT, "Play is waiting: the game starts when this is done.");
                }
                if !running && let Some(last) = &self.prepcard.last {
                    outcome_lines(ui, last);
                }

                ui.add_space(6.0);
                let can_prep = matches!(check, Some(Check::Known { .. })) && !game_busy && !self.tool.is_busy();
                let wanted = matches!(&check, Some(Check::Known { need, .. }) if need.wanted());
                let ctx = ui.ctx().clone();
                ui.horizontal_wrapped(|ui| {
                    if running {
                        if self.prepcard.waiting != Waiting::No
                            && button(ui, Some(Icon::Play), "Skip this time", true, true)
                                .on_hover_text("Stop preparing and start the game; what was done is kept")
                                .clicked()
                        {
                            self.prepcard.waiting = Waiting::Prep;
                            self.prepcard.skip_once = true;
                            prep.cancel();
                        }
                        if button(ui, Some(Icon::Stop), "Cancel", false, true)
                            .on_hover_text("Stop now; every file written so far is whole and kept")
                            .clicked()
                        {
                            self.prepcard.waiting = Waiting::No;
                            prep.cancel();
                        }
                    } else {
                        let label = if wanted { "Prepare now" } else { "Prepare again" };
                        let clicked = button(ui, None, label, wanted, can_prep)
                            .on_hover_text(if game_busy {
                                "Not while the game runs"
                            } else {
                                "Runs larp prep for this game with your settings"
                            })
                            .clicked();
                        if clicked {
                            self.start_prep(&ctx);
                        }
                    }
                });

                widgets::divider(ui);
                setting(
                    ui,
                    "Prepare automatically before Play",
                    "When this larp or the driver is new, Play prepares first and the game starts after; \
                     Skip this time starts it at once.",
                    |ui| {
                        toggle(ui, &mut self.settings.prep_before_play);
                    },
                );
                setting(
                    ui,
                    "Low priority",
                    "Preparing leaves the processor to whatever else you are doing. Takes effect at the next prep.",
                    |ui| {
                        toggle(ui, &mut self.settings.prep_low_priority);
                    },
                );

                self.older_caches(ui, &prep, running || game_busy);
            },
        );
    }

    /// The stage, its bar, how far and how long, while a prep runs.
    fn prep_progress(&self, ui: &mut egui::Ui, prep: &Prep) {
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
    /// the import, and stale pipelines that may be deleted.
    fn older_caches(&mut self, ui: &mut egui::Ui, prep: &Arc<Prep>, held: bool) {
        let finding = prep.finding.load(Ordering::Relaxed);
        let moving = prep.moving.load(Ordering::Relaxed);
        let found = prep.found.lock().ok().and_then(|f| f.clone());
        if !finding && found.is_none() && !moving {
            return;
        }
        widgets::divider(ui);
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
        if found.others() == 0 && stale_files == 0 {
            ui.label(RichText::new("No older caches on this PC.").size(12.5).color(WEAK));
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
                        "Not while the game runs or a prep goes"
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
                    if super::pages::danger_button(ui, "Delete them").clicked() {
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
}

/// What a finished run left, or why it stopped.
fn outcome_lines(ui: &mut egui::Ui, outcome: &Outcome) {
    match outcome {
        Outcome::Done { left, .. } if left.is_empty() => {}
        Outcome::Done { left, .. } => {
            ui.add_space(4.0);
            ui.label(RichText::new("Left for the game to make:").size(12.5).color(WEAK));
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
/// `never`, `stale`, `running`, `waiting`, `ready`, `found`.
#[cfg(feature = "preview")]
fn preview(card: &mut PrepCard, kind: &str) {
    use std::path::PathBuf;

    use crate::cachefind::{FoundCache, Part};
    use crate::prep::Progress;
    use crate::prep::protocol::{Identity, Stamp, Why};

    let identity = Identity {
        translator: "a".repeat(64),
        build: "b".repeat(64),
        card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 0x0020_0000_1234_0010u64),
        place: "d".repeat(16),
        gpu: "AMD Radeon RX 9070".into(),
    };
    let stamp = Stamp { identity: identity.clone(), finished: 1_796_800_000, translations: 41_203, pipelines: 3_120 };
    let known = |need: Need, stamp: Option<Stamp>| Check::Known { identity: identity.clone(), need, stamp: stamp.map(Box::new) };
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
    };
    let running = || {
        let mut p = Progress::default();
        p.take("prep: stage=translate done=0 total=41203", 0.0);
        p.take("prep: stage=translate done=9800 total=41203", 30.0);
        p.take("prep: stage=translate done=15240 total=41203", 46.0);
        p
    };
    card.checked_for = Some(String::new());
    card.find_started = true;
    match kind {
        "never" => card.prep.stand_in(known(Need::Never, None), None, None),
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
        _ => card.prep.stand_in(known(Need::Ready, Some(stamp)), None, None),
    }
}
