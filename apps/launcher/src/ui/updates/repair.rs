//! Repair install, at the foot of the Updates card: every file of this
//! build checked against its `manifest.sha256` on a thread, and the missing
//! or damaged ones put back from this build's zip (`crate::update::repair`):
//! one on this PC where the updater looks for zips, else GitHub's when its
//! newest build is this one. A newer build on GitHub is offered as the
//! update instead, and with neither the zip to put in Downloads is named.
//!
//! Only a click checks: never while the game runs (a check going stops when
//! the game starts), and nothing is looked at again by itself. Putting the
//! files back holds Play, the tools, the mods and the window's close as an
//! update does; with the launcher among them, ViceLarp starts again as after
//! an update.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use eframe::egui::{self, RichText};

use super::Pending;
use crate::fmt;
use crate::ui::App;
use crate::ui::pages::progress;
use crate::ui::theme::*;
use crate::ui::widgets::{Icon, bad_line, button, icon_line, ok_line, setting, warn_line};
use crate::update::github::{self, Release};
use crate::update::repair::{self, Checked, Repaired, Source};
use crate::update::{self, Candidate, Stage};

/// How many broken files are named; the rest are counted.
const NAMED: usize = 6;

/// This build's files being checked.
struct Checking {
    progress: Arc<update::Progress>,
    stop: Arc<AtomicBool>,
    done: Pending<Checked>,
}

/// Files being put back: from a zip here, or from GitHub's once it is
/// downloaded (`fetch`).
struct Fixing {
    fetch: Option<Release>,
    progress: Arc<update::Progress>,
    done: Pending<Result<(PathBuf, Repaired), String>>,
}

/// Repair install's state in the Updates card.
#[derive(Default)]
pub(in crate::ui) struct RepairView {
    checking: Option<Checking>,
    /// The last check's answer, until the next check.
    checked: Option<Checked>,
    /// This build's zips on this PC, once looked for after a check.
    zips: Option<Vec<Candidate>>,
    finding: Option<Pending<Vec<Candidate>>>,
    /// GitHub was asked for this check's zip.
    asked_github: bool,
    job: Option<Fixing>,
    /// The last repair: what it put back, or why it did not.
    ended: Option<Result<String, String>>,
    #[cfg(feature = "preview")]
    previewed: bool,
}

/// `n` files, in words.
fn files(n: usize) -> String {
    match n {
        1 => "1 file".to_owned(),
        n => format!("{} files", fmt::count(n as u64)),
    }
}

/// `text` with its first letter small: "In Downloads" in a line.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A zip's file name.
fn name_of(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl App {
    /// A check, a look for this build's zip or a repair going: no shader
    /// prep starts by itself meanwhile.
    pub(in crate::ui) fn repair_busy(&self) -> bool {
        let r = &self.updates.repair;
        r.checking.is_some() || r.finding.is_some() || r.job.is_some()
    }

    /// A check or a repair was started since the launcher opened: its rows
    /// stay in sight, with or without "Show advanced options".
    pub(super) fn repair_started(&self) -> bool {
        let r = &self.updates.repair;
        self.repair_busy() || r.checked.is_some() || r.ended.is_some()
    }

    /// Files being put back: Play, the tools and the mods wait.
    pub(super) fn repairing(&self) -> bool {
        self.updates.repair.job.is_some()
    }

    /// While files are being swapped in.
    pub(super) fn repair_holds_close(&self) -> bool {
        self.updates
            .repair
            .job
            .as_ref()
            .is_some_and(|j| j.progress.now().0 == Stage::Replacing)
    }

    /// Why no check or repair can start now: as for an update, or an update
    /// being installed.
    fn repair_blocked(&self) -> Option<&'static str> {
        if self.updates.job.is_some() {
            return Some("Wait for the update to finish.");
        }
        self.update_blocked()
    }

    /// Checks every file of this build on a thread.
    fn start_repair_check(&mut self) {
        if self.repair_blocked().is_some() || self.repair_busy() {
            return;
        }
        let progress = Arc::new(update::Progress::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (root, p, s) = (self.paths.root.clone(), Arc::clone(&progress), Arc::clone(&stop));
        let done = Pending::spawn("repair-check", self.wake.clone(), move || {
            repair::check(&root, update::running().as_ref(), &p, &s)
        });
        let r = &mut self.updates.repair;
        r.checked = None;
        r.zips = None;
        r.asked_github = false;
        r.checking = done.map(|done| Checking {
            progress,
            stop,
            done,
        });
    }

    /// Looks for build `commit`'s zips where the updater looks, on a thread.
    fn find_repair_zips(&mut self, commit: String) {
        let root = self.paths.root.clone();
        self.updates.repair.zips = None;
        self.updates.repair.finding = Pending::spawn("repair-zips", self.wake.clone(), move || {
            let dirs = update::places(update::downloads(), update::desktop(), &root);
            repair::zips_of(&dirs, &root, &commit)
        });
    }

    /// Puts the broken files back on a thread: from this build's zips here
    /// (the first whole one), or from `fetch`, GitHub's, downloaded first.
    fn start_repair(&mut self, ctx: &egui::Context, zips: Vec<PathBuf>, fetch: Option<Release>) {
        if self.repair_blocked().is_some() || self.repair_busy() {
            return;
        }
        let Some(checked) = &self.updates.repair.checked else {
            return;
        };
        let Some(build) = &checked.build else {
            return;
        };
        let (commit, broken) = (build.commit.clone(), checked.broken());
        let progress = Arc::new(update::Progress::default());
        let (root, p, release) = (self.paths.root.clone(), Arc::clone(&progress), fetch.clone());
        let done = Pending::spawn("repair", self.wake.clone(), move || match release {
            Some(r) => repair::download_and_repair(&r, &root, &commit, &broken, &p),
            None => repair::repair_from(&zips, &root, &commit, &broken, &p)
                .map_err(|e| e.to_string()),
        });
        let r = &mut self.updates.repair;
        r.ended = None;
        r.job = done.map(|done| Fixing {
            fetch,
            progress,
            done,
        });
        if r.job.is_none() {
            r.ended = Some(Err("The repair could not be started.".to_owned()));
        }
        ctx.request_repaint();
    }

    /// Every frame, from [`App::poll_updates`]: the check's answer, the look
    /// for this build's zip, a repair's end.
    pub(super) fn poll_repair(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "preview")]
        if self.repair_preview() {
            return;
        }
        let game = self.game.phase().busy();
        if let Some(c) = &self.updates.repair.checking {
            if game {
                c.stop.store(true, Ordering::Relaxed);
            }
            match c.done.take() {
                Some(checked) => {
                    self.updates.repair.checking = None;
                    let commit = checked
                        .build
                        .as_ref()
                        .filter(|_| !checked.whole() && !checked.stopped)
                        .map(|b| b.commit.clone());
                    self.updates.repair.checked = Some(checked);
                    if let Some(commit) = commit {
                        self.find_repair_zips(commit);
                    }
                }
                None => ctx.request_repaint_after(Duration::from_millis(150)),
            }
        }
        if let Some(found) = self.updates.repair.finding.as_ref().and_then(Pending::take) {
            let r = &mut self.updates.repair;
            r.finding = None;
            // None here: GitHub may have it, unless the player turned it off
            // or its answer is in already.
            let ask = found.is_empty()
                && !std::mem::replace(&mut r.asked_github, true)
                && self.settings.github_updates != "off"
                && !matches!(self.updates.github, Some(Ok(_)));
            self.updates.repair.zips = Some(found);
            if ask {
                self.check_github(false);
            }
        }
        if let Some(job) = &self.updates.repair.job {
            match job.done.take() {
                Some(Ok((zip, repaired))) => {
                    self.updates.repair.job = None;
                    self.after_repair(ctx, &zip, &repaired);
                }
                Some(Err(e)) => {
                    self.updates.repair.job = None;
                    self.toast(ctx, Icon::Cross, BAD, format!("Not repaired: {e}"));
                    self.updates.repair.ended = Some(Err(e));
                }
                None => ctx.request_repaint_after(Duration::from_millis(150)),
            }
        }
    }

    /// The files are back: with the launcher among them ViceLarp starts
    /// again, as after an update; else the files are checked once more.
    fn after_repair(&mut self, ctx: &egui::Context, zip: &std::path::Path, repaired: &Repaired) {
        if repaired.launcher() {
            self.hand_over(ctx, &repaired.installed);
            return;
        }
        let words = match repaired.files.len() {
            0 => format!("Nothing to put back: every file is as {} has it", name_of(zip)),
            n => format!("Put back {} from {}", files(n), name_of(zip)),
        };
        self.toast(ctx, Icon::Check, GOOD, words.clone());
        self.updates.repair.ended = Some(Ok(words));
        self.start_repair_check();
    }

    /// Repair install's rows in the Updates card.
    /// `accent`: no other button of the Updates section has the accent.
    pub(super) fn repair_rows(&mut self, ui: &mut egui::Ui, accent: bool) {
        let ctx = ui.ctx().clone();
        let blocked = self.repair_blocked();
        let free = blocked.is_none() && !self.repair_busy();
        let again = self.updates.repair.checked.is_some();
        let mut check = false;
        setting(
            ui,
            "Repair install",
            "Puts back missing or damaged files. Saves stay as they are.",
            |ui| {
                let label = if again { "Check again" } else { "Check files" };
                check = button(ui, None, label, false, free)
                    .on_hover_text(match blocked {
                        Some(why) => why,
                        None if !free => "Wait for the repair under way",
                        None => "Reads every file of this build against its list; nothing is changed without your click",
                    })
                    .clicked();
            },
        );
        if check {
            self.updates.repair.ended = None;
            self.start_repair_check();
        }
        let r = &self.updates.repair;
        if let Some(c) = &r.checking {
            let (_, done, total) = c.progress.now();
            let line = format!(
                "Checking every file: {} of {}",
                fmt::count(done as u64),
                files(total)
            );
            progress_rows(ui, &line, done, total);
            return;
        }
        if let Some(job) = &r.job {
            self.repair_job_rows(ui, job);
            return;
        }
        // What was put back, then the check after it; a failure under the
        // button that tries again.
        let ended = r.ended.clone();
        if let Some(Ok(words)) = &ended {
            ok_line(ui, words);
        }
        if let Some(checked) = r.checked.clone() {
            self.repair_answer(ui, &ctx, &checked, free, accent);
        }
        if let Some(Err(why)) = &ended {
            bad_line(ui, why);
        }
        if let (Some(why), Some(_)) = (blocked, &self.updates.repair.checked) {
            warn_line(ui, why);
        }
    }

    /// A repair going: GitHub's zip coming down, then the updater's stages.
    fn repair_job_rows(&self, ui: &mut egui::Ui, job: &Fixing) {
        let (stage, done, total) = job.progress.now();
        match &job.fetch {
            Some(r)
                if stage == Stage::Reading
                    && total == 0
                    && !r.path(&self.paths.root).is_file() =>
            {
                let size = r.zip.size;
                let got = github::downloaded(r, &self.paths.root).min(size);
                let line = format!(
                    "Downloading {} from GitHub: {} of {}",
                    r.zip.name,
                    fmt::bytes(got),
                    fmt::bytes(size)
                );
                progress_rows(ui, &line, got as usize, size as usize);
            }
            _ => {
                let line = match stage {
                    Stage::Reading => "Reading this build's zip".to_owned(),
                    Stage::Checking => "Checking the zip's files".to_owned(),
                    Stage::Unpacking => "Unpacking the files to put back".to_owned(),
                    Stage::Replacing => format!("Putting back {}", files(total)),
                };
                progress_rows(ui, &line, done, total);
            }
        }
    }

    /// What the check found, and where the files come back from.
    fn repair_answer(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        checked: &Checked,
        free: bool,
        accent: bool,
    ) {
        let short = checked.build.as_ref().map(|b| update::short(&b.commit).to_owned());
        if checked.stopped {
            warn_line(
                ui,
                "The check stopped when the game started. Check again once it is closed.",
            );
            return;
        }
        if checked.whole() {
            ok_line(
                ui,
                &match &short {
                    Some(s) => format!("All {} match build {s}.", files(checked.listed)),
                    None => format!("All {} match the list.", files(checked.listed)),
                },
            );
            return;
        }
        match &checked.no_list {
            Some(why) => warn_line(
                ui,
                &format!(
                    "{why}, so the files cannot be checked against it. This build's zip has the \
                     list: putting its files back puts it back too."
                ),
            ),
            None => {
                let what = match (checked.missing.len(), checked.damaged.len()) {
                    (m, 0) => format!("{} missing:", files(m)),
                    (0, d) => format!("{} damaged:", files(d)),
                    (m, d) => format!("{} missing and {d} damaged:", files(m)),
                };
                warn_line(ui, &what);
                let named: Vec<(&String, &str)> = checked
                    .missing
                    .iter()
                    .map(|f| (f, "missing"))
                    .chain(checked.damaged.iter().map(|f| (f, "damaged")))
                    .take(NAMED)
                    .collect();
                ui.indent("repair-files", |ui| {
                    for (file, how) in named {
                        ui.label(
                            RichText::new(format!("{}  ·  {how}", update::shown(file)))
                                .size(12.5)
                                .color(SOFT),
                        );
                    }
                    if checked.count() > NAMED {
                        let more = fmt::count((checked.count() - NAMED) as u64);
                        ui.label(
                            RichText::new(format!("and {more} more"))
                                .size(12.5)
                                .color(WEAK),
                        );
                    }
                });
            }
        }
        let Some(build) = &checked.build else {
            warn_line(
                ui,
                "Which build this is is not known: build.txt is gone and this launcher has no \
                 commit stamp. Choose a zip… above installs one over it.",
            );
            return;
        };
        let u = &self.updates;
        let Some(zips) = u.repair.zips.clone() else {
            icon_line(ui, Icon::Clock, "Looking for this build's zip on this PC…", WEAK);
            return;
        };
        let github = match &u.github {
            Some(Ok(r)) => Some(r),
            _ => None,
        };
        let what = match checked.count() {
            0 => "Put back from the zip".to_owned(),
            n => format!("Put back {}", files(n)),
        };
        let launcher_too = checked.broken().iter().any(|f| f.eq_ignore_ascii_case(update::EXE));
        ui.add_space(4.0);
        match repair::source(zips, github, build) {
            Source::Zips(found) => {
                let first = &found[0];
                let look = self.updates.look.as_ref();
                let place = update::place_of(
                    &first.path,
                    look.and_then(|l| l.downloads.as_deref()),
                    look.and_then(|l| l.desktop.as_deref()),
                    &self.paths.root,
                );
                icon_line(
                    ui,
                    Icon::Disk,
                    &format!(
                        "{}  ·  {}  ·  this build's zip",
                        first.file_name(),
                        lower_first(place)
                    ),
                    SOFT,
                );
                if launcher_too {
                    icon_line(
                        ui,
                        Icon::Info,
                        "ViceLarp.exe is one of them: ViceLarp starts again once they are back.",
                        WEAK,
                    );
                }
                let mut go = false;
                ui.horizontal_wrapped(|ui| {
                    go = button(ui, None, &what, accent, free)
                        .on_hover_text(
                            "Checks the zip first, then swaps in those files alone; if one cannot \
                             be replaced, every file is put back",
                        )
                        .clicked();
                });
                if go {
                    let paths = found.into_iter().map(|c| c.path).collect();
                    self.start_repair(ctx, paths, None);
                }
            }
            Source::Download(r) => {
                icon_line(
                    ui,
                    Icon::Globe,
                    &format!(
                        "{} is not on this PC; GitHub has it ({}), checked by size and \
                         SHA-256 before it is used.",
                        r.zip.name,
                        r.megabytes()
                    ),
                    SOFT,
                );
                let mut go = false;
                ui.horizontal_wrapped(|ui| {
                    let label = format!("Download and {}", what.to_lowercase());
                    go = button(ui, None, &label, accent, free)
                        .on_hover_text(format!(
                            "Downloads it into the Larp folder's {} folder from {}",
                            github::FOLDER,
                            r.page
                        ))
                        .clicked();
                });
                if go {
                    self.start_repair(ctx, Vec::new(), Some(r));
                }
            }
            Source::Update(r) => {
                let short = update::short(&r.build.commit).to_owned();
                icon_line(
                    ui,
                    Icon::Globe,
                    &format!(
                        "{} is not on this PC, and GitHub has a newer build, {short}: \
                         updating replaces every file.",
                        repair::zip_name_of(&build.commit)
                    ),
                    SOFT,
                );
                if self.have_zip(&r.build.commit) {
                    let line = "Its zip is here already: Install update… above.";
                    icon_line(ui, Icon::Info, line, WEAK);
                } else if self.updates.fetching.is_none() {
                    let mut get = false;
                    ui.horizontal_wrapped(|ui| {
                        get = button(ui, None, &format!("Download {short}"), accent, free)
                            .on_hover_text(format!(
                                "{} from {}, checked by size and SHA-256",
                                r.megabytes(),
                                r.page
                            ))
                            .clicked();
                    });
                    if get {
                        self.fetch_release(r);
                    }
                }
            }
            Source::Missing(name) => {
                warn_line(
                    ui,
                    &format!("Put {name}, this build's zip, in Downloads, then Check again."),
                );
                let github_line = if self.updates.checking.is_some() {
                    Some("Asking GitHub for it…".to_owned())
                } else if self.settings.github_updates == "off" {
                    Some("GitHub is not asked: New builds on GitHub is off above.".to_owned())
                } else {
                    match &self.updates.github {
                        Some(Err(_)) => Some(
                            "Couldn't reach GitHub, so it could not be fetched from there."
                                .to_owned(),
                        ),
                        Some(Ok(r)) => Some(format!(
                            "GitHub's newest build is {}, not this one.",
                            update::short(&r.build.commit)
                        )),
                        None => None,
                    }
                };
                if let Some(line) = github_line {
                    icon_line(ui, Icon::Globe, &line, WEAK);
                }
            }
        }
    }

    /// `LARPCITY_PREVIEW_REPAIR` (preview builds only): checking, good,
    /// found, launcher, github, downloading, newer, nozip, nolist,
    /// repairing, repaired, failed, stopped. The rows as in that state, on
    /// a stand-in build; nothing runs.
    #[cfg(feature = "preview")]
    fn repair_preview(&mut self) -> bool {
        let Ok(kind) = std::env::var("LARPCITY_PREVIEW_REPAIR") else {
            return false;
        };
        if !std::mem::replace(&mut self.updates.repair.previewed, true) {
            self.repair_stand_in(&kind);
        }
        true
    }

    #[cfg(feature = "preview")]
    fn repair_stand_in(&mut self, kind: &str) {
        use std::sync::Mutex;
        const COMMIT: &str = "030a6b3944f13e926340e8397b6d8d8007361501";
        const TIME: u64 = 1_797_004_755;
        fn never<T>() -> Pending<T> {
            Pending(Arc::new(Mutex::new(None)))
        }
        let build = update::Stamp {
            commit: COMMIT.to_owned(),
            time: TIME,
        };
        let release = |commit: &str, time: u64| {
            let name = repair::zip_name_of(commit);
            Release {
                tag: format!("vicelarp-{}", update::short(commit)),
                page: format!("https://github.com/{}/tree/main/latest", github::REPO),
                build: update::Build {
                    version: "2.0.0-amd".to_owned(),
                    commit: commit.to_owned(),
                    time,
                },
                zip: github::Asset {
                    url: format!(
                        "https://raw.githubusercontent.com/{}/main/latest/{name}",
                        github::REPO
                    ),
                    name,
                    size: 27_688_011,
                },
                sha256: "0".repeat(64),
                beta: false,
            }
        };
        let zip = Candidate {
            path: update::downloads()
                .unwrap_or_default()
                .join(repair::zip_name_of(COMMIT)),
            version: "2.0.0-amd".to_owned(),
            commit: COMMIT.to_owned(),
            time: TIME,
            whats_new: None,
        };
        let broken = Checked {
            build: Some(build.clone()),
            listed: 313,
            missing: vec!["bin/larp.exe".to_owned()],
            damaged: vec!["mods/README.txt".to_owned()],
            ..Checked::default()
        };
        let whole = Checked {
            build: Some(build.clone()),
            listed: 313,
            ..Checked::default()
        };
        let r = &mut self.updates.repair;
        match kind {
            "checking" => {
                r.checking = Some(Checking {
                    progress: Arc::new(update::Progress::stand_in(Stage::Checking, 120, 313)),
                    stop: Arc::default(),
                    done: never(),
                });
            }
            "good" => r.checked = Some(whole),
            "repaired" => {
                r.checked = Some(whole);
                let words = format!("Put back 2 files from {}", repair::zip_name_of(COMMIT));
                r.ended = Some(Ok(words));
            }
            "found" | "failed" => {
                r.checked = Some(broken);
                r.zips = Some(vec![zip]);
                if kind == "failed" {
                    let e = update::Error::Swap {
                        file: "mods/README.txt".to_owned(),
                        why: "Access is denied. (os error 5)".to_owned(),
                        undo: Ok(()),
                    };
                    r.ended = Some(Err(e.to_string()));
                }
            }
            "launcher" => {
                let mut checked = broken;
                checked.damaged.push(update::EXE.to_owned());
                r.checked = Some(checked);
                r.zips = Some(vec![zip]);
            }
            "nolist" => {
                r.checked = Some(Checked {
                    build: Some(build.clone()),
                    no_list: Some("manifest.sha256 is missing".to_owned()),
                    ..Checked::default()
                });
                r.zips = Some(vec![zip]);
            }
            "stopped" => {
                r.checked = Some(Checked {
                    stopped: true,
                    ..broken
                });
            }
            "github" | "newer" | "nozip" => {
                r.checked = Some(broken);
                r.zips = Some(Vec::new());
                // The start's own check would answer over it.
                self.updates.checking = None;
                self.updates.github = Some(match kind {
                    "github" => Ok(release(COMMIT, TIME)),
                    "newer" => Ok(release(
                        "0a1b2c3d4e5f60718293a4b5c6d7e8f901a2b3c4",
                        TIME + 86_400,
                    )),
                    _ => Err("PowerShell could not reach api.github.com".to_owned()),
                });
            }
            "downloading" | "repairing" => {
                r.checked = Some(broken);
                r.zips = Some(Vec::new());
                let (fetch, progress) = if kind == "downloading" {
                    (Some(release(COMMIT, TIME)), update::Progress::default())
                } else {
                    (None, update::Progress::stand_in(Stage::Replacing, 1, 2))
                };
                r.job = Some(Fixing {
                    fetch,
                    progress: Arc::new(progress),
                    done: never(),
                });
            }
            _ => {}
        }
    }
}

/// A line of what is going and its bar: `done` of `total` (a scan line
/// while the total is not known).
fn progress_rows(ui: &mut egui::Ui, line: &str, done: usize, total: usize) {
    ui.add_space(4.0);
    ui.label(RichText::new(line).font(semibold(14.0)).color(TEXT));
    match (done.min(total) * 100).checked_div(total) {
        Some(pct) => progress(ui, ui.available_width(), pct as u32),
        None => {
            crate::ui::widgets::scan_line(ui, ui.available_width());
        }
    }
}
