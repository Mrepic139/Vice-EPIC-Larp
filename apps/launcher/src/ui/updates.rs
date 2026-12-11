//! The Updates card on the Tools page: which build this is, the newest
//! ViceLarp zip in Downloads (or beside the launcher), and its install in
//! two clicks, the work on a thread (`crate::update`), then the new
//! launcher started and this one closed.
//!
//! At every start, what an update left is cleaned up on a thread (and one a
//! power cut stopped is undone first), and the zips are looked for once.
//! Another card can start an install of its own with [`App::start_update`]
//! (it is its own confirmation) and read [`App::newer_update`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, RichText, ViewportCommand};

use super::App;
use super::pages::progress;
use super::theme::*;
use super::widgets::{self, Icon, bad_line, button, card_with, chip, setting, warn_line};
use crate::fmt;
use crate::run::Wake;
use crate::update::{self, Candidate, Relation, Stamp};

/// How long the first click of Install waits for the second.
const ARM_SECS: f64 = 6.0;
/// After `--updated`: how often, and how many times, the old launcher's
/// file is tried again while that launcher is still closing.
const SWEEP_AGAIN: Duration = Duration::from_millis(250);
const SWEEP_TRIES: u32 = 40;

/// Work on a thread of its own; its result is picked up by the window.
struct Pending<T>(Arc<Mutex<Option<T>>>);

impl<T: Send + 'static> Pending<T> {
    fn spawn(name: &str, wake: Wake, work: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let result = work();
                if let Ok(mut s) = out.lock() {
                    *s = Some(result);
                }
                wake();
            })
            .ok()?;
        Some(Self(slot))
    }

    fn take(&self) -> Option<T> {
        self.0.lock().ok().and_then(|mut s| s.take())
    }
}

/// What a look for zips found, and the Downloads folder it looked in.
struct Look {
    downloads: Option<PathBuf>,
    found: Vec<Candidate>,
}

/// What the start's clean-up did.
struct Cleaned {
    /// An update a power cut stopped, undone: whether every file is back.
    undone: Option<Result<(), String>>,
    /// The build installed now, from `build.txt`.
    installed: Option<update::Build>,
}

/// An install going.
struct Job {
    candidate: Candidate,
    progress: Arc<update::Progress>,
    done: Pending<Result<update::Installed, update::Error>>,
}

/// The card's state in the window.
#[derive(Default)]
pub struct UpdatesView {
    look: Option<Look>,
    looking: Option<Pending<Look>>,
    /// The zip picked with "Choose a zip…", once its build.txt is read, or
    /// why it cannot be installed.
    chosen: Option<Result<Candidate, String>>,
    choosing: Option<Pending<Result<Candidate, String>>>,
    /// The first click of Install: for which zip, and when.
    armed: Option<(PathBuf, f64)>,
    job: Option<Job>,
    /// The last install's refusal or failure.
    failed: Option<String>,
    /// Installed, but the new launcher did not start: its short commit.
    installed_now: Option<String>,
    cleaning: Option<Pending<Cleaned>>,
    /// The clean-up is undoing an update a power cut stopped.
    recovering: Arc<AtomicBool>,
    /// Started with `--updated`, not said yet.
    updated: bool,
    /// The new launcher was started: this one writes no more settings.
    handed_over: bool,
}

impl UpdatesView {
    /// The new launcher has started: launcher.ini is its now.
    pub fn handed_over(&self) -> bool {
        self.handed_over
    }
}

/// The running build in a line: its version, commit and day.
fn this_build(running: Option<&Stamp>) -> String {
    match running {
        Some(s) => format!(
            "{}  ·  {}  ·  {}",
            crate::VERSION,
            update::short(&s.commit),
            fmt::date(s.time)
        ),
        None => format!("{}  ·  local build", crate::VERSION),
    }
}

/// A zip in a line: its file, commit, day, and how it compares.
fn zip_line(c: &Candidate, relation: Relation) -> String {
    let words = match relation {
        Relation::Newer => "newer",
        Relation::Older => "older than this build",
        Relation::Same => "this build",
        Relation::Unknown => "not compared: this is a local build",
    };
    format!(
        "{}  ·  {}  ·  {}  ·  {words}",
        c.file_name(),
        c.short(),
        fmt::date(c.time)
    )
}

impl App {
    /// At the start: the clean-up on a thread, the look for zips, and after
    /// an update ("--updated") its note.
    pub(super) fn updates_at_start(&mut self, ctx: &egui::Context) {
        let updated = std::env::args_os()
            .skip(1)
            .any(|a| a == update::UPDATED_ARG);
        let root = self.paths.root.clone();
        let recovering = Arc::clone(&self.updates.recovering);
        recovering.store(true, Ordering::Relaxed);
        self.updates.cleaning = Pending::spawn("update-cleanup", self.wake.clone(), move || {
            let undone = update::recover(&root);
            recovering.store(false, Ordering::Relaxed);
            // Just updated: the old launcher's file goes once it has closed.
            let mut tries = 0;
            while !update::sweep(&root).is_empty() && updated && tries < SWEEP_TRIES {
                std::thread::sleep(SWEEP_AGAIN);
                tries += 1;
            }
            Cleaned {
                undone,
                installed: update::installed(&root),
            }
        });
        if self.updates.cleaning.is_none() {
            self.updates.recovering.store(false, Ordering::Relaxed);
        }
        match update::running() {
            Some(s) if updated => {
                self.toast(
                    ctx,
                    Icon::Check,
                    GOOD,
                    format!("Updated to {}", update::short(&s.commit)),
                );
            }
            _ => self.updates.updated = updated,
        }
        self.look_for_updates();
    }

    /// Looks for ViceLarp zips in Downloads and the launcher's folder.
    fn look_for_updates(&mut self) {
        if self.updates.looking.is_some() {
            return;
        }
        let root = self.paths.root.clone();
        self.updates.looking = Pending::spawn("update-look", self.wake.clone(), move || {
            let downloads = update::downloads();
            let dirs: Vec<PathBuf> = downloads.iter().cloned().chain([root]).collect();
            Look {
                found: update::candidates(&dirs),
                downloads,
            }
        });
    }

    /// Every frame: the threads' results, an install's end, the first
    /// click's time running out.
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        let u = &mut self.updates;
        let mut looked = false;
        if let Some(look) = u.looking.as_ref().and_then(Pending::take) {
            u.look = Some(look);
            u.looking = None;
            looked = true;
        }
        // The first look's newer zip comes up in the What's new card.
        if looked {
            self.offer_update(ctx);
        }
        let u = &mut self.updates;
        if let Some(chosen) = u.choosing.as_ref().and_then(Pending::take) {
            u.chosen = Some(chosen);
            u.choosing = None;
        }
        if let Some(cleaned) = u.cleaning.as_ref().and_then(Pending::take) {
            u.cleaning = None;
            self.after_cleanup(ctx, cleaned);
        }
        if let Some(job) = &self.updates.job {
            match job.done.take() {
                Some(Ok(installed)) => {
                    self.updates.job = None;
                    self.hand_over(ctx, &installed);
                }
                Some(Err(e)) => {
                    self.updates.job = None;
                    let text = e.to_string();
                    self.toast(ctx, Icon::Cross, BAD, format!("Not updated: {text}"));
                    self.updates.failed = Some(text);
                }
                None => ctx.request_repaint_after(Duration::from_millis(150)),
            }
        }
        if let Some((_, at)) = self.updates.armed {
            let left = ARM_SECS - (ctx.input(|i| i.time) - at);
            if left <= 0.0 {
                self.updates.armed = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            }
        }
    }

    fn after_cleanup(&mut self, ctx: &egui::Context, cleaned: Cleaned) {
        match cleaned.undone {
            Some(Ok(())) => self.toast(
                ctx,
                Icon::Warn,
                WARN,
                "An update did not finish: the files from before it were put back",
            ),
            Some(Err(e)) => self.toast(
                ctx,
                Icon::Cross,
                BAD,
                format!("An update did not finish, and some files could not be put back: {e}"),
            ),
            None => {}
        }
        if std::mem::take(&mut self.updates.updated) {
            let text = match cleaned.installed {
                Some(b) => format!("Updated to {}", update::short(&b.commit)),
                None => "Updated".to_owned(),
            };
            self.toast(ctx, Icon::Check, GOOD, text);
        }
    }

    /// The update is in place: launcher.ini is written now, with the
    /// window's place, then the new launcher starts and this one closes,
    /// writing nothing more.
    fn hand_over(&mut self, ctx: &egui::Context, installed: &update::Installed) {
        let short = update::short(&installed.build.commit).to_owned();
        self.keep_window();
        self.save_if_changed(ctx);
        self.updates.handed_over = true;
        match update::restart(&self.paths.root) {
            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => {
                self.updates.handed_over = false;
                let text = format!(
                    "Updated to {short}, but the new ViceLarp.exe did not start ({e}). Close this window and start ViceLarp.exe again."
                );
                self.toast(ctx, Icon::Warn, WARN, text.clone());
                self.updates.failed = Some(text);
                self.updates.installed_now = Some(short);
            }
        }
    }

    /// Why an update cannot be installed now: the game and a shader prep
    /// use the files it replaces (as for Autopilot), a tool runs larp.exe,
    /// or the start's clean-up is still going.
    fn update_blocked(&self) -> Option<&'static str> {
        if self.autopilot_busy() {
            return Some(if self.game.phase().busy() {
                "Close the game first: it uses the files an update replaces."
            } else {
                "Wait for the shader prep to finish: it uses the files an update replaces."
            });
        }
        if self.tool.is_busy() {
            return Some("Wait for the tool that is running to finish.");
        }
        if self.updates.cleaning.is_some() {
            return Some("One moment: ViceLarp is still tidying up after the last update.");
        }
        None
    }

    /// An install going, or an update a power cut stopped being undone:
    /// the game and a prep wait.
    pub(super) fn updating(&self) -> bool {
        self.updates.job.is_some() || self.updates.recovering.load(Ordering::Relaxed)
    }

    /// While [`Self::updating`]: says so, and true.
    pub(super) fn update_holds_play(&mut self, ctx: &egui::Context) -> bool {
        if !self.updating() {
            return false;
        }
        self.toast(
            ctx,
            Icon::Clock,
            WARN,
            "One moment: ViceLarp is installing an update",
        );
        true
    }

    /// While files are being swapped: the window stays until it is done.
    pub(super) fn update_holds_close(&self) -> bool {
        self.updates
            .job
            .as_ref()
            .is_some_and(|j| j.progress.now().0 == update::Stage::Replacing)
    }

    /// Starts installing `candidate` now, with no confirmation of its own:
    /// the caller is it. Err: why not now (the game or a shader prep runs,
    /// an install is going).
    pub(crate) fn start_update(
        &mut self,
        ctx: &egui::Context,
        candidate: Candidate,
    ) -> Result<(), String> {
        if let Some(why) = self.update_blocked() {
            return Err(why.to_owned());
        }
        if self.updates.job.is_some() {
            return Err("An update is being installed already.".to_owned());
        }
        let progress = Arc::new(update::Progress::default());
        let (root, zip, p) = (
            self.paths.root.clone(),
            candidate.path.clone(),
            Arc::clone(&progress),
        );
        let done = Pending::spawn("update-install", self.wake.clone(), move || {
            update::install(&zip, &root, &p)
        })
        .ok_or_else(|| "The update could not be started.".to_owned())?;
        self.updates.failed = None;
        self.updates.armed = None;
        self.updates.job = Some(Job {
            candidate,
            progress,
            done,
        });
        ctx.request_repaint();
        Ok(())
    }

    /// The newest zip found that is newer than this build, skipped or
    /// not (none for a local build, or before the first look has ended).
    fn newest_found(&self) -> Option<&Candidate> {
        let look = self.updates.look.as_ref()?;
        update::newest_newer(&look.found, update::running().as_ref())
    }

    /// The newest zip found that is newer than this build and not the one
    /// the player skipped (`Settings::update_skipped`): what a card offers.
    pub(crate) fn newer_update(&self) -> Option<Candidate> {
        self.newest_found()
            .filter(|c| {
                !c.commit
                    .eq_ignore_ascii_case(self.settings.update_skipped.trim())
            })
            .cloned()
    }

    /// What Install installs: the zip chosen, else the newest newer one.
    fn update_target(&self, running: Option<&Stamp>) -> Option<(Candidate, Relation)> {
        if let Some(Ok(c)) = &self.updates.chosen {
            return Some((c.clone(), c.relation(running)));
        }
        self.newest_found().map(|c| (c.clone(), Relation::Newer))
    }

    /// "Choose a zip…": the picker, then the zip's build.txt read on a thread.
    fn choose_zip(&mut self) {
        let start = self.updates.look.as_ref().and_then(|l| l.downloads.clone());
        let Some(path) = pick_zip(start.as_deref()) else {
            return;
        };
        self.updates.chosen = None;
        self.updates.failed = None;
        self.updates.armed = None;
        self.updates.choosing = Pending::spawn("update-read", self.wake.clone(), move || {
            update::candidate(&path).map_err(|e| e.to_string())
        });
    }

    /// The Updates card.
    pub(super) fn updates_card(&mut self, ui: &mut egui::Ui) {
        let running = update::running();
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx().clone();
        let job = self
            .updates
            .job
            .as_ref()
            .map(|j| (j.candidate.short().to_owned(), j.progress.now()));
        let target = self.update_target(running.as_ref());
        // A newer zip not skipped, or a newer one chosen.
        let ready = self.newer_update().is_some()
            || matches!(&self.updates.chosen, Some(Ok(c)) if c.relation(running.as_ref()) == Relation::Newer);
        let blocked = self.update_blocked();
        let installed_now = self.updates.installed_now.clone();
        card_with(
            ui,
            Icon::Disk,
            "Updates",
            |ui| {
                if job.is_some() {
                    chip(ui, "Installing", WARN);
                } else if installed_now.is_some() {
                    chip(ui, "Restart", WARN);
                } else if ready {
                    chip(ui, "Update ready", WARN);
                } else if running.is_none() {
                    chip(ui, "Local build", WEAK);
                }
            },
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Installs a newer ViceLarp from the zip you downloaded. Every file is checked against \
                             the zip's list first and swapped in with the game closed; if one cannot be replaced, \
                             every file is put back. Your cache, saves and settings are never touched.",
                        )
                        .size(13.0)
                        .color(SOFT),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
                setting(ui, "This build", &this_build(running.as_ref()), |_| {});
                let (title, line) = self.found_row(running.as_ref());
                setting(ui, title, &line, |_| {});

                if let Some((short, (stage, done, total))) = &job {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("{}: {short}", stage.label()))
                            .font(semibold(14.0))
                            .color(TEXT),
                    );
                    if *total > 0 {
                        progress(ui, ui.available_width(), (done * 100 / total) as u32);
                        ui.label(
                            RichText::new(format!(
                                "{} of {} files",
                                fmt::count(*done as u64),
                                fmt::count(*total as u64)
                            ))
                            .size(12.5)
                            .color(WEAK),
                        );
                    } else {
                        widgets::scan_line(ui, ui.available_width());
                    }
                }
                if let Some(Err(why)) = &self.updates.chosen {
                    bad_line(ui, why);
                }
                if let Some(why) = &self.updates.failed {
                    bad_line(ui, why);
                }
                if let Some(short) = &installed_now {
                    warn_line(
                        ui,
                        &format!("{short} is installed: start ViceLarp.exe again to use it."),
                    );
                } else if let (Some(why), Some(_), None) = (blocked, &target, &job) {
                    warn_line(ui, why);
                }

                ui.add_space(4.0);
                let idle = job.is_none() && installed_now.is_none();
                ui.horizontal_wrapped(|ui| {
                    match &target {
                        Some((c, relation)) => {
                            let armed = self
                                .updates
                                .armed
                                .as_ref()
                                .is_some_and(|(path, at)| *path == c.path && now - at < ARM_SECS);
                            let label = if armed {
                                format!("Install {} now? This closes ViceLarp and restarts it", c.short())
                            } else {
                                "Install update…".to_owned()
                            };
                            let primary = armed || *relation == Relation::Newer;
                            let clicked = button(ui, None, &label, primary, idle && blocked.is_none())
                                .on_hover_text(if armed {
                                    "Click again to install it now"
                                } else {
                                    "Checks every file, swaps them in, and restarts ViceLarp"
                                })
                                .clicked();
                            if clicked && armed {
                                if let Err(why) = self.start_update(&ctx, c.clone()) {
                                    self.updates.failed = Some(why);
                                }
                            } else if clicked {
                                self.updates.armed = Some((c.path.clone(), now));
                                ctx.request_repaint_after(Duration::from_secs_f64(ARM_SECS));
                            }
                        }
                        None => {
                            button(ui, None, "Install update…", false, false).on_hover_text(if running.is_none() {
                                "This build has no commit stamp to compare with: Choose a zip… to install one"
                            } else {
                                "No newer zip found: download one, then Look again"
                            });
                        }
                    }
                    if button(ui, None, "Choose a zip…", false, idle && self.updates.choosing.is_none())
                        .on_hover_text("Pick a ViceLarp zip anywhere on this PC")
                        .clicked()
                    {
                        self.choose_zip();
                    }
                    if button(ui, None, "Look again", false, idle && self.updates.looking.is_none())
                        .on_hover_text("Looks in Downloads and the Larp folder again")
                        .clicked()
                    {
                        self.updates.chosen = None;
                        self.updates.failed = None;
                        self.updates.armed = None;
                        self.look_for_updates();
                    }
                });
            },
        );
    }

    /// The card's second row: the zip chosen, or the newest found.
    fn found_row(&self, running: Option<&Stamp>) -> (&'static str, String) {
        let u = &self.updates;
        if u.choosing.is_some() {
            return ("Chosen zip", "Reading it…".to_owned());
        }
        if let Some(Ok(c)) = &u.chosen {
            return ("Chosen zip", zip_line(c, c.relation(running)));
        }
        let Some(look) = &u.look else {
            return ("Newest zip", "Looking in Downloads…".to_owned());
        };
        let newest = match running {
            Some(_) => update::newest_newer(&look.found, running),
            None => look.found.first(),
        };
        match newest {
            Some(c) => {
                let beside = look
                    .downloads
                    .as_deref()
                    .is_none_or(|d| c.path.parent() != Some(d));
                let title = if beside {
                    "In the Larp folder"
                } else {
                    "In Downloads"
                };
                (title, zip_line(c, c.relation(running)))
            }
            None if running.is_some() => (
                "Newest zip",
                "No newer ViceLarp zip in Downloads".to_owned(),
            ),
            None => ("Newest zip", "No ViceLarp zip in Downloads".to_owned()),
        }
    }
}

/// The file picker, for a zip, opening in Downloads.
#[cfg(windows)]
fn pick_zip(start: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Choose a ViceLarp zip")
        .add_filter("ViceLarp zip", &["zip"]);
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

#[cfg(not(windows))]
fn pick_zip(_start: Option<&Path>) -> Option<PathBuf> {
    None
}
