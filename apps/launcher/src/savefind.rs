//! Finding the player's saves: "Hey, we found your saves", or "Hey, we
//! couldn't find your saves".
//!
//! The runtime keeps a title's saves in `<data>\<TITLEID>\saves`
//! (`crate::saves`). A player who unzipped LarpCity somewhere new, started
//! larp.exe without the launchers, or keeps an old copy on another drive has
//! saves the launcher's own data folder does not show. This module looks for
//! them on every fixed drive and in larp.exe's own folder
//! (`%LOCALAPPDATA%\larp\data`), picks the newest set and keeps a few others,
//! and brings a set the player chooses in: this folder's saves backed up first
//! (`crate::saves::backup`), then the found title folders copied in with the
//! moving-in copier (`crate::migrate`). Copies only: the place they were found
//! is never changed.
//!
//! A save set is a folder (usually `data`) holding one or more title folders
//! (eight hex digits) whose `saves` folder has files; a title folder copied on
//! its own is one too (its parent is then the "data folder"). `save-backups`
//! never counts as saves.
//!
//! The search is read-only and bounded like the game search
//! (`crate::detect`): through a [`SaveFs`] (an in-memory tree in the tests),
//! breadth first so the shallow places are all looked at before the deep ones,
//! with a depth limit, a folder budget per drive and a time limit, skipping
//! the system, hidden and package folders `detect` skips and a few more. The
//! drives are swept at the same time; progress is a folder count, and it can
//! be cancelled.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::detect::{Entry, Fs};
use crate::fmt;
use crate::saves::{self, is_title_dir};

/// A directory lister that can also say when a file last changed.
pub trait SaveFs: Fs + Sync {
    /// When `file` last changed, in seconds since 1970 (`None`: unknown).
    fn modified(&self, file: &Path) -> Option<u64>;
}

/// Limits that keep a sweep of a full disk short.
#[derive(Debug, Clone, Copy)]
pub struct Opts {
    /// How deep below a drive root a data folder may be (the root is 0):
    /// `C:\Users\me\Desktop\Games\Larp\data` is 6.
    pub max_depth: usize,
    /// Folders looked at per drive before giving up on it.
    pub max_dirs: usize,
    /// The whole search stops after this long, whatever is left.
    pub max_time: Duration,
    /// Other places kept besides the newest.
    pub keep: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            max_depth: 10,
            max_dirs: 200_000,
            max_time: Duration::from_secs(240),
            keep: 10,
        }
    }
}

impl Opts {
    /// For one folder the player picked.
    fn one_folder() -> Self {
        Self {
            max_dirs: 20_000,
            max_time: Duration::from_secs(30),
            ..Self::default()
        }
    }
}

/// Folder names the save search never goes into, besides `detect`'s list and
/// any name starting with `.` or `$` (the recycle bin, Windows' setup and
/// reset folders): Windows' own folders under Program Files, the per-user and
/// shared application data (hidden on Windows; larp.exe's own folder there is
/// looked at directly), caches, and backups of saves.
const MORE_SKIP_DIRS: &[&str] = &[
    "appdata",
    "programdata",
    "windows.old",
    "windowsapps",
    "windows defender",
    "windows defender advanced threat protection",
    "windows mail",
    "windows media player",
    "windows multimedia platform",
    "windows nt",
    "windows photo viewer",
    "windows portable devices",
    "windows security",
    "windows sidebar",
    "windowspowershell",
    "common files",
    "internet explorer",
    "microsoft.net",
    "reference assemblies",
    "cache",
    "save-backups",
];

/// Whether the search leaves a folder of this name alone.
pub fn skipped(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with('.')
        || lower.starts_with('$')
        || crate::detect::SKIP_DIRS.contains(&lower.as_str())
        || MORE_SKIP_DIRS.contains(&lower.as_str())
}

/// How deep below a `saves` folder its files are counted.
const SAVES_DEPTH: usize = 6;

/// One title's saves in a set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    /// The title folder's name (eight hex digits).
    pub id: String,
    /// Files under its `saves` folder, and their bytes.
    pub files: u64,
    pub bytes: u64,
    /// The newest change time of those files (seconds since 1970, 0 unknown).
    pub newest: u64,
}

/// A place with saves: a data folder and the titles in it that have saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSet {
    /// The folder holding the title folders.
    pub data: PathBuf,
    /// Sorted by id, each with files in `saves`.
    pub titles: Vec<Title>,
}

impl SaveSet {
    pub fn files(&self) -> u64 {
        self.titles.iter().map(|t| t.files).sum()
    }

    pub fn bytes(&self) -> u64 {
        self.titles.iter().map(|t| t.bytes).sum()
    }

    /// When the newest save file in it changed: what "latest" means.
    pub fn newest(&self) -> u64 {
        self.titles.iter().map(|t| t.newest).max().unwrap_or(0)
    }

    /// The folder to show and open: the data folder, or the title folder
    /// itself when it was found on its own (its parent is no `data`).
    pub fn shown(&self) -> PathBuf {
        let named_data = key(&self.data).rsplit('\\').next() == Some("data");
        match self.titles.as_slice() {
            [one] if !named_data => self.data.join(&one.id),
            _ => self.data.clone(),
        }
    }

    /// "Game 5E1A2B3C", or "2 games (1A2B3C4D, 5E1A2B3C)".
    pub fn games(&self) -> String {
        match self.titles.as_slice() {
            [one] => format!("Game {}", one.id),
            many => format!(
                "{} games ({})",
                many.len(),
                many.iter()
                    .map(|t| t.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// One line on what is in it: "Game 5E1A2B3C · 14 save files (2.3 MB) ·
    /// last saved 3 Dec 2026, 7 days ago".
    pub fn summary(&self, now: u64) -> String {
        let files = self.files();
        format!(
            "{}  ·  {} save file{} ({})  ·  last saved {}",
            self.games(),
            fmt::count(files),
            if files == 1 { "" } else { "s" },
            fmt::bytes(self.bytes()),
            last_saved(self.newest(), now)
        )
    }
}

/// "3 Dec 2026, 7 days ago", or "at a time we could not read".
pub fn last_saved(when: u64, now: u64) -> String {
    if when == 0 {
        return "at a time we could not read".into();
    }
    format!("{}, {}", fmt::date(when), fmt::ago(when, now))
}

/// What one search came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The set with the newest save, not this launcher's own.
    pub latest: Option<SaveSet>,
    /// The other sets found, newest first.
    pub others: Vec<SaveSet>,
    /// This launcher's own data folder, when it has saves.
    pub here: Option<SaveSet>,
    /// The drives swept, and the folders looked at directly.
    pub roots: Vec<PathBuf>,
    pub extra: Vec<PathBuf>,
    /// Folders looked at.
    pub looked: usize,
    /// The player stopped it.
    pub cancelled: bool,
    /// A drive's folder budget or the time ran out before the end.
    pub cut_short: bool,
    /// The quick look beside this folder (`crate::saves::saves_elsewhere`),
    /// not the whole disk: only sets newer than the ones here.
    pub quick: bool,
}

impl Found {
    /// Whether the latest set is newer than this folder's own saves (`None`:
    /// nothing found, or no saves here to compare with). The notice words it
    /// with [`versus_here`].
    #[cfg(test)]
    pub fn newer_than_here(&self) -> Option<bool> {
        let (latest, here) = (self.latest.as_ref()?, self.here.as_ref()?);
        Some(latest.newest() > here.newest())
    }

    /// Every set, newest first.
    #[cfg(test)]
    pub fn all(&self) -> impl Iterator<Item = &SaveSet> {
        self.latest.iter().chain(&self.others)
    }

    /// Drops the set in `data` ("Not mine"); the next newest becomes the latest.
    pub fn dismiss(&mut self, data: &Path) {
        self.others.retain(|s| !same_place(&s.data, data));
        if self
            .latest
            .as_ref()
            .is_some_and(|s| same_place(&s.data, data))
        {
            self.latest = (!self.others.is_empty()).then(|| self.others.remove(0));
        }
    }

    /// Where it looked, in one sentence.
    pub fn where_looked(&self) -> String {
        let drives = and_list(
            &self
                .roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>(),
        );
        let n = fmt::count(self.looked as u64);
        let mut s = if self.cancelled {
            format!("You stopped the search after {n} folders")
        } else if drives.is_empty() {
            "We looked in larp's own folder (AppData\\Local\\larp\\data)".to_owned()
        } else {
            format!("We looked through {n} folders on {drives}")
        };
        if !self.cancelled && !drives.is_empty() && !self.extra.is_empty() {
            s.push_str(", and in larp's own folder (AppData\\Local\\larp\\data)");
        }
        s.push('.');
        if self.cut_short && !self.cancelled {
            s.push_str(" A few very full places were not looked through to the end.");
        }
        s
    }
}

/// "A", "A and B", "A, B and C".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// How the found set compares with this folder's own saves, for the notice.
pub fn versus_here(set: &SaveSet, here: Option<&SaveSet>, now: u64) -> Option<String> {
    let here = here?;
    let when = last_saved(here.newest(), now);
    Some(if set.newest() > here.newest() {
        format!("This folder has saves too (last saved {when}). The ones we found are newer.")
    } else if set.newest() < here.newest() {
        format!(
            "This folder has saves too (last saved {when}), and those are newer than the ones we found."
        )
    } else {
        format!("This folder has saves too (last saved {when}), from the same time.")
    })
}

/// A path as a key: case and the kind and end of separators ignored, as
/// Windows compares them.
fn key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// Whether two paths name the same folder (as typed: no links followed).
pub fn same_place(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// Where to look and what to leave out.
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// Drive roots to sweep.
    pub roots: Vec<PathBuf>,
    /// Data folders looked at directly (larp.exe's own).
    pub extra: Vec<PathBuf>,
    /// This launcher's data folder: never a result, compared with.
    pub here: PathBuf,
    /// Data folders the player said are not theirs.
    pub ignore: Vec<PathBuf>,
}

/// One walk's bookkeeping: the folders it may still read.
struct Walk<'a> {
    fs: &'a dyn SaveFs,
    opts: &'a Opts,
    progress: &'a AtomicUsize,
    cancel: &'a AtomicBool,
    deadline: Instant,
    visited: usize,
    cut: bool,
    cancelled: bool,
}

impl<'a> Walk<'a> {
    fn new(
        fs: &'a dyn SaveFs,
        opts: &'a Opts,
        progress: &'a AtomicUsize,
        cancel: &'a AtomicBool,
        deadline: Instant,
    ) -> Self {
        Self {
            fs,
            opts,
            progress,
            cancel,
            deadline,
            visited: 0,
            cut: false,
            cancelled: false,
        }
    }

    /// Lists `dir`, or `None` once cancelled or out of budget or time.
    fn list(&mut self, dir: &Path) -> Option<Vec<Entry>> {
        if self.cancel.load(Ordering::Relaxed) {
            self.cancelled = true;
            return None;
        }
        if self.visited >= self.opts.max_dirs || Instant::now() >= self.deadline {
            self.cut = true;
            return None;
        }
        self.visited += 1;
        self.progress.fetch_add(1, Ordering::Relaxed);
        Some(self.fs.list(dir))
    }

    fn stopped(&self) -> bool {
        self.cut || self.cancelled
    }

    /// The saves of the title folder `dir`, if its `saves` folder has files.
    fn title_in(&mut self, dir: &Path, id: &str) -> Option<Title> {
        let entries = self.list(dir)?;
        let saves = entries
            .iter()
            .find(|e| e.is_dir && e.name.eq_ignore_ascii_case("saves"))?;
        let mut title = Title {
            id: id.to_owned(),
            files: 0,
            bytes: 0,
            newest: 0,
        };
        let mut stack = vec![(dir.join(&saves.name), 0usize)];
        while let Some((d, depth)) = stack.pop() {
            let Some(entries) = self.list(&d) else { break };
            for e in entries {
                if e.is_dir {
                    if depth < SAVES_DEPTH {
                        stack.push((d.join(&e.name), depth + 1));
                    }
                } else {
                    title.files += 1;
                    title.bytes += e.len;
                    if let Some(t) = self.fs.modified(&d.join(&e.name)) {
                        title.newest = title.newest.max(t);
                    }
                }
            }
        }
        (title.files > 0).then_some(title)
    }

    /// The title folders with saves among `entries`, the listing of `dir`.
    fn titles_among(&mut self, dir: &Path, entries: &[Entry]) -> Vec<Title> {
        let mut titles = Vec::new();
        for e in entries.iter().filter(|e| e.is_dir && is_title_dir(&e.name)) {
            if let Some(t) = self.title_in(&dir.join(&e.name), &e.name) {
                titles.push(t);
            }
        }
        titles.sort_by(|a, b| a.id.cmp(&b.id));
        titles
    }

    /// `dir` as a data folder.
    fn data_in(&mut self, dir: &Path) -> Option<SaveSet> {
        let entries = self.list(dir)?;
        let titles = self.titles_among(dir, &entries);
        (!titles.is_empty()).then(|| SaveSet {
            data: dir.to_owned(),
            titles,
        })
    }

    /// Every save set under `root`, breadth first.
    fn sweep(&mut self, root: &Path, out: &mut Vec<SaveSet>) {
        let mut queue = VecDeque::from([(root.to_path_buf(), 0usize)]);
        while let Some((dir, depth)) = queue.pop_front() {
            let Some(entries) = self.list(&dir) else {
                return;
            };
            let mut titles = Vec::new();
            for e in entries.iter().filter(|e| e.is_dir) {
                let path = dir.join(&e.name);
                if is_title_dir(&e.name) {
                    if let Some(t) = self.title_in(&path, &e.name) {
                        // A title's own folder holds saves and backups, not more sets.
                        titles.push(t);
                        continue;
                    }
                    if self.stopped() {
                        break;
                    }
                }
                if depth < self.opts.max_depth && !skipped(&e.name) {
                    // Folders past what the budget could still read are not queued.
                    if self.visited + queue.len() < self.opts.max_dirs {
                        queue.push_back((path, depth + 1));
                    } else {
                        self.cut = true;
                    }
                }
            }
            if !titles.is_empty() {
                titles.sort_by(|a, b| a.id.cmp(&b.id));
                out.push(SaveSet { data: dir, titles });
            }
        }
    }
}

/// Newest first; then the bigger set; then by path, so the order is stable.
fn sort_newest_first(sets: &mut [SaveSet]) {
    sets.sort_by(|a, b| {
        b.newest()
            .cmp(&a.newest())
            .then_with(|| b.files().cmp(&a.files()))
            .then_with(|| key(&a.data).cmp(&key(&b.data)))
    });
}

/// Puts what was found in order: no duplicates, not this folder, not the
/// ones the player turned down, newest first, `keep` others at most.
fn settle(mut sets: Vec<SaveSet>, req: &Request, keep: usize) -> (Option<SaveSet>, Vec<SaveSet>) {
    let mut seen = std::collections::HashSet::new();
    sets.retain(|s| {
        seen.insert(key(&s.data))
            && !same_place(&s.data, &req.here)
            && !req.ignore.iter().any(|i| same_place(i, &s.data))
    });
    sort_newest_first(&mut sets);
    let mut it = sets.into_iter();
    let latest = it.next();
    (latest, it.take(keep).collect())
}

/// Searches `req.roots` (at the same time) and `req.extra` for save sets.
/// Read-only. `progress` counts the folders looked at; `cancel` stops it.
pub fn search(
    fs: &dyn SaveFs,
    req: &Request,
    opts: &Opts,
    progress: &AtomicUsize,
    cancel: &AtomicBool,
) -> Found {
    let deadline = Instant::now() + opts.max_time;
    let mut first = Walk::new(fs, opts, progress, cancel, deadline);
    let here = first.data_in(&req.here);
    let mut sets: Vec<SaveSet> = req.extra.iter().filter_map(|d| first.data_in(d)).collect();
    let (mut looked, mut cut, mut cancelled) = (first.visited, first.cut, first.cancelled);
    let swept: Vec<(Vec<SaveSet>, usize, bool, bool)> = std::thread::scope(|s| {
        let handles: Vec<_> = req
            .roots
            .iter()
            .map(|root| {
                s.spawn(move || {
                    let mut walk = Walk::new(fs, opts, progress, cancel, deadline);
                    let mut out = Vec::new();
                    walk.sweep(root, &mut out);
                    (out, walk.visited, walk.cut, walk.cancelled)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    for (out, visited, c, x) in swept {
        sets.extend(out);
        looked += visited;
        cut |= c;
        cancelled |= x;
    }
    let (latest, others) = settle(sets, req, opts.keep);
    Found {
        latest,
        others,
        here,
        roots: req.roots.clone(),
        extra: req.extra.clone(),
        looked,
        cancelled,
        cut_short: cut,
        quick: false,
    }
}

/// The quick look: `candidates` (data folders beside this one, from
/// `crate::saves::saves_elsewhere`) whose saves are newer than `here`'s.
pub fn quick_with(
    fs: &dyn SaveFs,
    here: &Path,
    candidates: &[PathBuf],
    ignore: &[PathBuf],
) -> Found {
    let (progress, cancel) = (AtomicUsize::new(0), AtomicBool::new(false));
    let opts = Opts::one_folder();
    let mut walk = Walk::new(
        fs,
        &opts,
        &progress,
        &cancel,
        Instant::now() + opts.max_time,
    );
    let here_set = walk.data_in(here);
    let newest_here = here_set.as_ref().map_or(0, SaveSet::newest);
    let sets: Vec<SaveSet> = candidates
        .iter()
        .filter_map(|d| walk.data_in(d))
        .filter(|s| s.newest() > newest_here)
        .collect();
    let req = Request {
        here: here.to_owned(),
        ignore: ignore.to_vec(),
        ..Request::default()
    };
    let (latest, others) = settle(sets, &req, opts.keep);
    Found {
        latest,
        others,
        here: here_set,
        extra: candidates.to_vec(),
        looked: walk.visited,
        quick: true,
        ..Found::default()
    }
}

/// The saves in the data folder `data`, if it has any.
pub fn saves_in(fs: &dyn SaveFs, data: &Path) -> Option<SaveSet> {
    let (progress, cancel) = (AtomicUsize::new(0), AtomicBool::new(false));
    let opts = Opts::one_folder();
    Walk::new(
        fs,
        &opts,
        &progress,
        &cancel,
        Instant::now() + opts.max_time,
    )
    .data_in(data)
}

/// What a folder the player picked holds: a data folder, a title folder, the
/// `saves` folder inside one, or a Larp folder (its `data`).
pub fn inspect_pick(fs: &dyn SaveFs, picked: &Path, here: &Path) -> Result<SaveSet, String> {
    let (progress, cancel) = (AtomicUsize::new(0), AtomicBool::new(false));
    let opts = Opts::one_folder();
    let mut walk = Walk::new(
        fs,
        &opts,
        &progress,
        &cancel,
        Instant::now() + opts.max_time,
    );
    let name_of = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let name = name_of(picked);
    let in_title = |dir: &Path, walk: &mut Walk| {
        let id = name_of(dir);
        let t = walk.title_in(dir, &id)?;
        Some(SaveSet {
            data: dir.parent().unwrap_or(dir).to_owned(),
            titles: vec![t],
        })
    };
    let set = match picked.parent() {
        Some(title) if name.eq_ignore_ascii_case("saves") && is_title_dir(&name_of(title)) => {
            in_title(title, &mut walk)
        }
        _ if is_title_dir(&name) => in_title(picked, &mut walk),
        _ => walk
            .data_in(picked)
            .or_else(|| walk.data_in(&picked.join("data"))),
    };
    match set {
        Some(s) if same_place(&s.data, here) => Err(format!(
            "{} is this folder's own data folder: those saves are the ones in use already.",
            picked.display()
        )),
        Some(s) => Ok(s),
        None => Err(format!(
            "No LarpCity saves in {}. Pick the data folder (it holds folders named like 5E1A2B3C), \
             one of those folders, or the saves folder inside one.",
            picked.display()
        )),
    }
}

/// What "Use these saves" did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BroughtIn {
    pub from: PathBuf,
    pub into: PathBuf,
    pub titles: usize,
    /// Files copied from `saves`, and their bytes.
    pub save_files: u64,
    pub bytes: u64,
    /// Other files of the title folders copied (settings, storage).
    pub other_files: u64,
    /// This folder's own settings and storage files left as they were.
    pub kept: u64,
    /// The backup of this folder's saves taken first.
    pub backup: saves::Done,
}

impl BroughtIn {
    pub fn describe(&self) -> String {
        let mut s = format!(
            "Copied {} save file{} ({}) from {} into {}.",
            fmt::count(self.save_files),
            if self.save_files == 1 { "" } else { "s" },
            fmt::bytes(self.bytes),
            self.from.display(),
            self.into.display()
        );
        if self.backup.folders.is_empty() {
            s.push_str(" This folder had no saves of its own, so there was nothing to back up.");
        } else {
            let folders: Vec<String> = self
                .backup
                .folders
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            s.push_str(&format!(
                " Your saves from before are backed up in {}.",
                folders.join(", ")
            ));
        }
        if self.kept > 0 {
            s.push_str(&format!(
                " This folder's own settings and storage were kept ({} file{}).",
                self.kept,
                if self.kept == 1 { "" } else { "s" }
            ));
        }
        s.push_str(" The originals stay where they were.");
        s
    }

    /// The error for a copy that stopped at `at`: what it had written by then
    /// (files in `saves` written over are in the backup), and where that is.
    fn stopped(&self, at: &Path, e: &io::Error) -> io::Error {
        let written = self.save_files + self.other_files;
        let mut s = format!("{e} (at {})", at.display());
        if written == 0 {
            s.push_str(". Nothing in this folder was changed.");
        } else {
            s.push_str(&format!(
                ". {} file{} had been copied in before it stopped, so this folder now holds some of the saves found and some of its own.",
                fmt::count(written),
                if written == 1 { "" } else { "s" }
            ));
            if !self.backup.folders.is_empty() {
                let folders: Vec<String> = self
                    .backup
                    .folders
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect();
                s.push_str(&format!(
                    " Your saves from before are backed up in {}: copy them back into saves to undo it.",
                    folders.join(", ")
                ));
            }
        }
        io::Error::new(e.kind(), s)
    }

    /// For a toast.
    pub fn short(&self) -> String {
        let backed = if self.backup.folders.is_empty() {
            ""
        } else {
            ", the ones from before backed up"
        };
        format!(
            "Your saves are in: {} save files copied{backed}",
            fmt::count(self.save_files)
        )
    }
}

/// Brings `set` into the data folder `data`: first a backup of every save
/// there (`crate::saves::backup`, nothing pruned), then each title folder of
/// the set copied in (not its `save-backups`), each file whole. Files in
/// `saves` are written over (they are in the backup); a title's other files
/// (its `settings.ini`, `storage`) only when that title has no saves here,
/// as when moving in, the one there kept beside it (`.before-bring-in`). Nothing is deleted, and `set` is only read. A failed
/// backup copies nothing; a copy that stops partway says what it had written.
pub fn bring_in(set: &SaveSet, data: &Path, stamp: &str) -> io::Result<BroughtIn> {
    if same_place(&set.data, data) {
        return Err(io::Error::other("these are this folder's own saves"));
    }
    let backup = saves::backup_as(data, stamp, usize::MAX, saves::Kind::BeforeBringIn).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("{e}: the backup of this folder's saves did not finish, so nothing was copied"),
        )
    })?;
    let with_saves: Vec<String> = saves::titles_with_saves(data)
        .into_iter()
        .map(|(id, _)| id.to_uppercase())
        .collect();
    let mut done = BroughtIn {
        from: set.shown(),
        into: data.to_owned(),
        backup,
        ..BroughtIn::default()
    };
    for title in &set.titles {
        let from = set.data.join(&title.id);
        // The runtime names title folders in capitals.
        let id = title.id.to_uppercase();
        let to = data.join(&id);
        let had_saves = with_saves.contains(&id);
        for rel in crate::migrate::files_under(&from, &["save-backups"]) {
            let in_saves = rel
                .components()
                .next()
                .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("saves"));
            let dest = to.join(&rel);
            if !in_saves && had_saves && dest.exists() {
                done.kept += 1;
                continue;
            }
            // Not a save, so not in the backup: the one here is kept beside
            // it as `<name>.before-bring-in`, or, when that name is taken,
            // kept as it is.
            if !in_saves && dest.is_file() {
                let aside = with_suffix(&dest, ".before-bring-in");
                if aside.exists() || std::fs::rename(&dest, &aside).is_err() {
                    done.kept += 1;
                    continue;
                }
            }
            let n = match crate::migrate::copy_whole(&from.join(&rel), &dest) {
                Ok(n) => n,
                Err(e) => return Err(done.stopped(&dest, &e)),
            };
            if in_saves {
                done.save_files += 1;
                done.bytes += n;
            } else {
                done.other_files += 1;
            }
        }
        done.titles += 1;
    }
    Ok(done)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Seconds in a day: a search that found nothing is not run again by itself
/// for this long.
pub const DAY: u64 = 86_400;

/// Whether to search the whole disk by itself at start: this data folder has
/// no saves, and no search for it found nothing in the last day.
pub fn search_at_start(
    saves_here: bool,
    last_search: u64,
    last_for: &str,
    last_found: &str,
    data: &Path,
    now: u64,
) -> bool {
    if saves_here {
        return false;
    }
    let recent_nothing = last_search > 0
        && last_found.trim().is_empty()
        && same_place(Path::new(last_for), data)
        && now.saturating_sub(last_search) < DAY;
    !recent_nothing
}

// ---- The real disk. ----

/// Lists folders off the real disk; on Windows, hidden and system folders
/// are left out (`AppData`, `ProgramData`, the recycle bin), and links and
/// junctions are never followed (they are not folders to `read_dir`).
pub struct Disk;

impl Fs for Disk {
    fn list(&self, dir: &Path) -> Vec<Entry> {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| {
                let ty = e.file_type().ok()?;
                if !ty.is_dir() && !ty.is_file() {
                    return None;
                }
                let meta = e.metadata().ok();
                #[cfg(windows)]
                if ty.is_dir() {
                    use std::os::windows::fs::MetadataExt;
                    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
                    if meta
                        .as_ref()
                        .is_some_and(|m| m.file_attributes() & HIDDEN_OR_SYSTEM != 0)
                    {
                        return None;
                    }
                }
                Some(Entry {
                    name: e.file_name().to_string_lossy().into_owned(),
                    is_dir: ty.is_dir(),
                    len: if ty.is_file() {
                        meta.map_or(0, |m| m.len())
                    } else {
                        0
                    },
                })
            })
            .collect()
    }
}

impl SaveFs for Disk {
    fn modified(&self, file: &Path) -> Option<u64> {
        let t = std::fs::metadata(file).and_then(|m| m.modified()).ok()?;
        t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
    }
}

/// The fixed drives (not network, optical or removable ones).
#[cfg(windows)]
pub fn fixed_drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::HSTRING;
    const DRIVE_FIXED: u32 = 3;
    crate::detect::drive_roots()
        .into_iter()
        // SAFETY: a terminated root path ("C:\") the call only reads.
        .filter(|r| unsafe { GetDriveTypeW(&HSTRING::from(r.as_os_str())) } == DRIVE_FIXED)
        .collect()
}

#[cfg(not(windows))]
pub fn fixed_drives() -> Vec<PathBuf> {
    crate::detect::drive_roots()
}

/// larp.exe's own data folder, `%LOCALAPPDATA%\larp\data`.
pub fn larp_default(local_app_data: Option<&Path>) -> Option<PathBuf> {
    local_app_data.map(|l| l.join("larp").join("data"))
}

// ---- The search and the copy on a thread, and what the notice shows. ----

/// What the Play page's notice shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Hidden,
    /// A whole-disk search is running.
    Searching,
    /// Saves found (by a search, or newer ones by the quick look).
    Found(Found),
    /// None found (or the search was stopped), with what a folder the player
    /// picked lacked.
    NotFound {
        found: Option<Found>,
        problem: Option<String>,
    },
    /// What the folder the player picked holds, and this folder's own saves.
    Picked {
        set: SaveSet,
        here: Option<SaveSet>,
    },
    /// "Use these saves" is copying.
    Using,
    /// It finished: what it did.
    Done(String),
    Failed(String),
}

/// A finished job, for the window to announce and remember.
#[derive(Debug, Clone)]
pub enum Event {
    Searched { found: Found, whole: bool },
    Used(Result<BroughtIn, String>),
}

#[derive(Default)]
struct Job {
    busy: AtomicBool,
    cancel: AtomicBool,
    progress: AtomicUsize,
    done: Mutex<Option<Event>>,
}

/// The notice and the one job (a search, or a copy) behind it.
pub struct Finder {
    pub notice: Notice,
    /// The other places are listed.
    pub show_others: bool,
    job: Arc<Job>,
    /// The running search sweeps the disk (not the quick look).
    whole: bool,
}

impl Default for Finder {
    fn default() -> Self {
        Self {
            notice: Notice::Hidden,
            show_others: false,
            job: Arc::default(),
            whole: false,
        }
    }
}

impl Finder {
    pub fn busy(&self) -> bool {
        self.job.busy.load(Ordering::Relaxed)
    }

    /// A whole-disk search is running.
    pub fn searching(&self) -> bool {
        self.busy() && self.whole
    }

    /// Folders the running search has looked at.
    pub fn looked(&self) -> usize {
        self.job.progress.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.job.cancel.store(true, Ordering::Relaxed);
    }

    fn run(
        &mut self,
        whole: bool,
        wake: crate::run::Wake,
        work: impl FnOnce(&Job) -> Event + Send + 'static,
    ) -> bool {
        if self.job.busy.swap(true, Ordering::Relaxed) {
            return false;
        }
        self.whole = whole;
        self.job.cancel.store(false, Ordering::Relaxed);
        self.job.progress.store(0, Ordering::Relaxed);
        let job = Arc::clone(&self.job);
        let spawned = std::thread::Builder::new()
            .name("save-find".into())
            .spawn(move || {
                let event = work(&job);
                if let Ok(mut d) = job.done.lock() {
                    *d = Some(event);
                }
                job.busy.store(false, Ordering::Relaxed);
                wake();
            });
        if spawned.is_err() {
            self.job.busy.store(false, Ordering::Relaxed);
        }
        spawned.is_ok()
    }

    /// Sweeps the disk for saves on a thread; the notice shows its progress.
    pub fn start_search(&mut self, req: Request, wake: crate::run::Wake) {
        if self.run(true, wake, move |job| Event::Searched {
            found: search(&Disk, &req, &Opts::default(), &job.progress, &job.cancel),
            whole: true,
        }) {
            self.notice = Notice::Searching;
            self.show_others = false;
        }
    }

    /// The quick look beside this folder, for newer saves than its own: the
    /// notice stays as it is unless some are found.
    pub fn start_quick(
        &mut self,
        here: PathBuf,
        root: PathBuf,
        local: Option<PathBuf>,
        ignore: Vec<PathBuf>,
        wake: crate::run::Wake,
    ) {
        self.run(false, wake, move |_| {
            let candidates: Vec<PathBuf> = saves::saves_elsewhere(&here, &root, local.as_deref())
                .into_iter()
                .map(|e| match e {
                    saves::Elsewhere::LarpDefault(d) => d,
                    saves::Elsewhere::LarpFolder(f) => f.join("data"),
                })
                .collect();
            Event::Searched {
                found: quick_with(&Disk, &here, &candidates, &ignore),
                whole: false,
            }
        });
    }

    /// Brings `set` into `data` on a thread (`bring_in`).
    pub fn start_use(
        &mut self,
        set: SaveSet,
        data: PathBuf,
        stamp: String,
        wake: crate::run::Wake,
    ) {
        if self.run(false, wake, move |_| {
            Event::Used(bring_in(&set, &data, &stamp).map_err(|e| e.to_string()))
        }) {
            self.notice = Notice::Using;
        }
    }

    /// What the folder the player picked holds, into the notice.
    pub fn pick(&mut self, dir: &Path, here: &Path) {
        self.notice = match inspect_pick(&Disk, dir, here) {
            Ok(set) => Notice::Picked {
                set,
                here: saves_in(&Disk, here),
            },
            Err(problem) => {
                let found = match &self.notice {
                    Notice::NotFound { found, .. } => found.clone(),
                    _ => None,
                };
                Notice::NotFound {
                    found,
                    problem: Some(problem),
                }
            }
        };
    }

    /// "Not mine": the latest set is turned down and the next one shown; the
    /// folder to remember.
    pub fn not_mine(&mut self) -> Option<PathBuf> {
        let Notice::Found(found) = &mut self.notice else {
            return None;
        };
        let data = found.latest.as_ref()?.data.clone();
        found.dismiss(&data);
        if found.latest.is_none() {
            let quick = found.quick;
            self.notice = if quick {
                Notice::Hidden
            } else {
                Notice::NotFound {
                    found: Some(found.clone()),
                    problem: None,
                }
            };
        }
        Some(data)
    }

    /// A finished job, once; the notice follows it.
    pub fn poll(&mut self) -> Option<Event> {
        if self.busy() {
            return None;
        }
        let event = self.job.done.lock().ok()?.take()?;
        match &event {
            Event::Searched { found, whole: true } => {
                self.notice = if found.latest.is_some() {
                    Notice::Found(found.clone())
                } else {
                    Notice::NotFound {
                        found: Some(found.clone()),
                        problem: None,
                    }
                };
            }
            Event::Searched {
                found,
                whole: false,
            } => {
                if found.latest.is_some() && self.notice == Notice::Hidden {
                    self.notice = Notice::Found(found.clone());
                }
            }
            Event::Used(Ok(b)) => self.notice = Notice::Done(b.describe()),
            Event::Used(Err(e)) => self.notice = Notice::Failed(e.clone()),
        }
        Some(event)
    }

    /// The preview build's stand-in notices, for screenshots.
    #[cfg(feature = "preview")]
    pub fn preview(&mut self, kind: &str, now: u64) {
        let title = |id: &str, files, bytes, age: u64| Title {
            id: id.into(),
            files,
            bytes,
            newest: now - age,
        };
        let latest = SaveSet {
            data: PathBuf::from(r"D:\Games\Larp\data"),
            titles: vec![title("5E1A2B3C", 14, 2_400_000, 3 * DAY)],
        };
        let others = vec![
            SaveSet {
                data: PathBuf::from(r"E:\Backup\Larp-old\data"),
                titles: vec![title("5E1A2B3C", 9, 1_300_000, 40 * DAY)],
            },
            SaveSet {
                data: PathBuf::from(r"F:\Old PC\Larp\data"),
                titles: vec![title("5E1A2B3C", 3, 400_000, 90 * DAY)],
            },
        ];
        let base = Found {
            roots: vec![
                PathBuf::from(r"C:\"),
                PathBuf::from(r"D:\"),
                PathBuf::from(r"E:\"),
            ],
            extra: vec![PathBuf::from(r"C:\Users\Player\AppData\Local\larp\data")],
            looked: 184_302,
            ..Found::default()
        };
        self.notice = match kind {
            "found" => Notice::Found(Found {
                latest: Some(latest),
                others,
                here: Some(SaveSet {
                    data: PathBuf::from(r"C:\Larp\data"),
                    titles: vec![title("5E1A2B3C", 2, 90_000, 12 * DAY)],
                }),
                ..base
            }),
            "notfound" => Notice::NotFound {
                found: Some(base),
                problem: None,
            },
            "searching" => {
                self.whole = true;
                self.job.busy.store(true, Ordering::Relaxed);
                self.job.progress.store(12_345, Ordering::Relaxed);
                Notice::Searching
            }
            "newer" => Notice::Found(Found {
                latest: Some(latest),
                here: Some(SaveSet {
                    data: PathBuf::from(r"C:\Larp\data"),
                    titles: vec![title("5E1A2B3C", 2, 90_000, 12 * DAY)],
                }),
                quick: true,
                ..Found::default()
            }),
            "done" => Notice::Done(
                BroughtIn {
                    from: PathBuf::from(r"D:\Games\Larp\data"),
                    into: PathBuf::from(r"C:\Larp\data"),
                    titles: 1,
                    save_files: 14,
                    bytes: 2_400_000,
                    backup: saves::Done {
                        titles: 1,
                        files: 2,
                        bytes: 90_000,
                        pruned: 0,
                        folders: vec![PathBuf::from(
                            r"C:\Larp\data\5E1A2B3C\save-backups\20261210-101500",
                        )],
                        unchanged: 0,
                        ..saves::Done::default()
                    },
                    ..BroughtIn::default()
                }
                .describe(),
            ),
            _ => Notice::Hidden,
        };
        self.show_others = kind == "found";
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An in-memory tree: each folder's listing, and each file's change time.
    #[derive(Default)]
    struct MapFs {
        dirs: HashMap<PathBuf, Vec<Entry>>,
        times: HashMap<PathBuf, u64>,
        listed: Mutex<Vec<PathBuf>>,
    }

    impl MapFs {
        fn file(&mut self, path: &str, len: u64, time: u64) -> &mut Self {
            let p = PathBuf::from(path);
            let parent = p.parent().unwrap().to_path_buf();
            self.touch(&parent);
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            self.dirs.entry(parent).or_default().push(Entry {
                name,
                is_dir: false,
                len,
            });
            self.times.insert(p, time);
            self
        }

        fn dir(&mut self, path: &str) -> &mut Self {
            self.touch(Path::new(path));
            self
        }

        fn touch(&mut self, dir: &Path) {
            self.dirs.entry(dir.to_owned()).or_default();
            let mut cur = dir.to_owned();
            while let Some(parent) = cur.parent() {
                let name = cur.file_name().unwrap().to_string_lossy().into_owned();
                let listing = self.dirs.entry(parent.to_owned()).or_default();
                if !listing.iter().any(|e| e.name == name && e.is_dir) {
                    listing.push(Entry {
                        name,
                        is_dir: true,
                        len: 0,
                    });
                }
                cur = parent.to_owned();
            }
        }

        fn was_listed(&self, part: &str) -> bool {
            self.listed
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.to_string_lossy().contains(part))
        }
    }

    impl Fs for MapFs {
        fn list(&self, dir: &Path) -> Vec<Entry> {
            self.listed.lock().unwrap().push(dir.to_owned());
            self.dirs.get(dir).cloned().unwrap_or_default()
        }
    }

    impl SaveFs for MapFs {
        fn modified(&self, file: &Path) -> Option<u64> {
            self.times.get(file).copied()
        }
    }

    const T: &str = "5E1A2B3C";
    const NOW: u64 = 1_796_774_400;

    fn request(roots: &[&str], here: &str) -> Request {
        Request {
            roots: roots.iter().map(PathBuf::from).collect(),
            here: PathBuf::from(here),
            ..Request::default()
        }
    }

    fn run(fs: &MapFs, req: &Request, opts: &Opts) -> Found {
        search(fs, req, opts, &AtomicUsize::new(0), &AtomicBool::new(false))
    }

    #[test]
    fn finds_a_set_under_a_games_folder() {
        let mut fs = MapFs::default();
        fs.file(
            &format!("D:/Games/Larp/data/{T}/saves/slot0.sav"),
            1000,
            NOW - 100,
        )
        .file(
            &format!("D:/Games/Larp/data/{T}/saves/profile/p.bin"),
            24,
            NOW - 50,
        )
        .file(&format!("D:/Games/Larp/data/{T}/settings.ini"), 10, NOW)
        .dir("D:/Games/Other/stuff")
        .dir("C:/Larp/data");
        let progress = AtomicUsize::new(0);
        let found = search(
            &fs,
            &request(&["C:/", "D:/"], "C:/Larp/data"),
            &Opts::default(),
            &progress,
            &AtomicBool::new(false),
        );
        let set = found.latest.clone().expect("found");
        assert_eq!(set.data, PathBuf::from("D:/Games/Larp/data"));
        assert_eq!(set.titles.len(), 1);
        assert_eq!(set.titles[0].id, T);
        assert_eq!(
            (set.files(), set.bytes()),
            (2, 1024),
            "settings.ini is not a save"
        );
        assert_eq!(set.newest(), NOW - 50);
        assert_eq!(set.shown(), PathBuf::from("D:/Games/Larp/data"));
        assert!(found.others.is_empty() && found.here.is_none());
        assert!(!found.cancelled && !found.cut_short);
        assert!(found.looked > 3);
        assert_eq!(progress.load(Ordering::Relaxed), found.looked);
        let summary = set.summary(NOW);
        assert!(
            summary.contains("2 save files")
                && summary.contains("last saved")
                && summary.contains("just now"),
            "{summary}"
        );
        assert!(
            found.where_looked().contains("C:/ and D:/"),
            "{}",
            found.where_looked()
        );
    }

    #[test]
    fn the_newest_of_several_is_the_latest_and_the_rest_are_kept_newest_first() {
        let mut fs = MapFs::default();
        fs.file(
            &format!("C:/Old/Larp/data/{T}/saves/a.sav"),
            5,
            NOW - 90 * DAY,
        )
        .file(&format!("D:/Larp/data/{T}/saves/a.sav"), 5, NOW - DAY)
        .file("D:/Larp/data/1A2B3C4D/saves/b.sav", 5, NOW - 2 * DAY)
        .file(&format!("E:/Copy/data/{T}/saves/a.sav"), 5, NOW - 10 * DAY);
        let found = run(
            &fs,
            &request(&["C:/", "D:/", "E:/"], "C:/Larp/data"),
            &Opts::default(),
        );
        let latest = found.latest.as_ref().unwrap();
        assert_eq!(latest.data, PathBuf::from("D:/Larp/data"));
        assert_eq!(
            latest
                .titles
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["1A2B3C4D", T]
        );
        assert_eq!(latest.games(), format!("2 games (1A2B3C4D, {T})"));
        let others: Vec<_> = found.others.iter().map(|s| s.data.clone()).collect();
        assert_eq!(
            others,
            [
                PathBuf::from("E:/Copy/data"),
                PathBuf::from("C:/Old/Larp/data")
            ]
        );
        // At most `keep` others.
        let few = run(
            &fs,
            &request(&["C:/", "D:/", "E:/"], "C:/Larp/data"),
            &Opts {
                keep: 1,
                ..Opts::default()
            },
        );
        assert_eq!(few.others.len(), 1);
    }

    #[test]
    fn save_backups_are_not_saves() {
        let mut fs = MapFs::default();
        // Only backups: not a set.
        fs.file(
            &format!("D:/A/data/{T}/save-backups/20261210-101010/slot0.sav"),
            5,
            NOW,
        );
        fs.dir(&format!("D:/A/data/{T}/saves"));
        // Saves and newer backups: only the saves count, and only their time.
        fs.file(&format!("D:/B/data/{T}/saves/slot0.sav"), 7, NOW - DAY)
            .file(
                &format!("D:/B/data/{T}/save-backups/20261210-101010/slot0.sav"),
                7,
                NOW,
            );
        // A stray backups folder elsewhere is never gone into.
        fs.file(
            &format!("D:/C/save-backups/x/data/{T}/saves/slot0.sav"),
            7,
            NOW,
        );
        let found = run(&fs, &request(&["D:/"], "C:/Larp/data"), &Opts::default());
        let all: Vec<_> = found.all().collect();
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0].data, PathBuf::from("D:/B/data"));
        assert_eq!((all[0].files(), all[0].newest()), (1, NOW - DAY));
    }

    #[test]
    fn this_folder_is_never_elsewhere_but_its_newest_is_reported() {
        let mut fs = MapFs::default();
        fs.file(
            &format!("C:/Larp/data/{T}/saves/slot0.sav"),
            5,
            NOW - 5 * DAY,
        )
        .file(&format!("D:/Larp/data/{T}/saves/slot0.sav"), 5, NOW - DAY);
        // Spelled another way, as Windows would match it.
        let found = run(
            &fs,
            &request(&["C:/", "D:/"], "c:/larp/DATA/"),
            &Opts::default(),
        );
        assert_eq!(
            found.latest.as_ref().unwrap().data,
            PathBuf::from("D:/Larp/data")
        );
        assert!(found.others.is_empty(), "{:?}", found.others);
        // Read directly: the request's spelling of it.
        let found = run(
            &fs,
            &request(&["C:/", "D:/"], "C:/Larp/data"),
            &Opts::default(),
        );
        assert_eq!(found.here.as_ref().unwrap().newest(), NOW - 5 * DAY);
        assert_eq!(found.newer_than_here(), Some(true));
        let words = versus_here(found.latest.as_ref().unwrap(), found.here.as_ref(), NOW).unwrap();
        assert!(
            words.contains("newer") && words.contains("5 days ago"),
            "{words}"
        );
        // Only saves here: nothing found elsewhere.
        let mut alone = MapFs::default();
        alone.file(&format!("C:/Larp/data/{T}/saves/slot0.sav"), 5, NOW);
        let found = run(&alone, &request(&["C:/"], "C:/Larp/data"), &Opts::default());
        assert!(found.latest.is_none() && found.here.is_some());
        assert_eq!(found.newer_than_here(), None);
    }

    #[test]
    fn the_folder_budget_and_the_depth_limit_hold() {
        let mut fs = MapFs::default();
        fs.file(&format!("C:/a/b/c/d/e/data/{T}/saves/slot0.sav"), 5, NOW);
        let shallow = Opts {
            max_depth: 3,
            ..Opts::default()
        };
        let found = run(&fs, &request(&["C:/"], "X:/data"), &shallow);
        assert!(found.latest.is_none());
        assert!(
            !fs.was_listed("C:/a/b/c/d"),
            "nothing listed below the limit"
        );
        let deep = Opts {
            max_depth: 6,
            ..Opts::default()
        };
        assert!(
            run(&fs, &request(&["C:/"], "X:/data"), &deep)
                .latest
                .is_some()
        );

        let mut wide = MapFs::default();
        for i in 0..500 {
            wide.dir(&format!("C:/wide/dir{i}/inner"))
                .dir(&format!("D:/wide/dir{i}/inner"));
        }
        wide.file(
            &format!("C:/wide/dir499/inner/data/{T}/saves/s.sav"),
            5,
            NOW,
        );
        let tight = Opts {
            max_dirs: 40,
            ..Opts::default()
        };
        let found = run(&wide, &request(&["C:/"], "X:/data"), &tight);
        assert!(found.cut_short);
        assert!(found.looked <= 40 + 1, "looked at {}", found.looked);
        assert!(
            found
                .where_looked()
                .contains("not looked through to the end")
        );
        // Each drive has its own budget.
        let two = run(&wide, &request(&["C:/", "D:/"], "X:/data"), &tight);
        assert!(
            two.looked > 70 && two.looked <= 2 * 40 + 1,
            "looked at {}",
            two.looked
        );
    }

    #[test]
    fn system_hidden_and_package_folders_are_left_alone() {
        let mut fs = MapFs::default();
        for trap in [
            "C:/Windows/System32",
            "C:/$Recycle.Bin/S-1-5-21",
            "C:/System Volume Information",
            "C:/.hidden",
            "C:/ProgramData/Thing",
            "C:/Program Files/WindowsApps/Game",
            "C:/Program Files/Common Files/x",
            "C:/Users/me/AppData/Roaming",
            "C:/Larp/cache/pipelines",
            "C:/src/node_modules/pkg",
        ] {
            fs.file(&format!("{trap}/data/{T}/saves/slot0.sav"), 5, NOW);
        }
        fs.file(
            &format!("C:/Program Files/Larp/data/{T}/saves/slot0.sav"),
            5,
            NOW - DAY,
        );
        let found = run(&fs, &request(&["C:/"], "X:/data"), &Opts::default());
        let all: Vec<_> = found.all().map(|s| s.data.clone()).collect();
        assert_eq!(all, [PathBuf::from("C:/Program Files/Larp/data")]);
        for name in [
            "Windows",
            "$Recycle.Bin",
            ".hidden",
            "AppData",
            "WindowsApps",
            "save-backups",
            "node_modules",
        ] {
            assert!(skipped(name), "{name}");
        }
        assert!(!skipped("Games") && !skipped("Program Files") && !skipped("Larp"));
    }

    #[test]
    fn a_title_folder_copied_on_its_own_is_found() {
        let mut fs = MapFs::default();
        fs.file(&format!("E:/My stuff/{T}/saves/slot0.sav"), 5, NOW - DAY)
            .file(&format!("E:/My stuff/{T}/storage/x.bin"), 5, NOW);
        let found = run(&fs, &request(&["E:/"], "C:/Larp/data"), &Opts::default());
        let set = found.latest.unwrap();
        assert_eq!(set.data, PathBuf::from("E:/My stuff"));
        assert_eq!(set.shown(), PathBuf::from(format!("E:/My stuff/{T}")));
        assert_eq!(set.newest(), NOW - DAY, "storage is not saves");
    }

    #[test]
    fn an_empty_saves_folder_is_no_set_and_a_date_named_folder_is_still_gone_into() {
        let mut fs = MapFs::default();
        fs.dir(&format!("D:/Larp/data/{T}/saves/empty-subfolder"))
            .file(&format!("D:/Larp/data/{T}/settings.ini"), 5, NOW);
        // Eight digits are hex too: a folder named by date that is no title.
        fs.file(&format!("D:/20261210/Larp/data/{T}/saves/s.sav"), 5, NOW);
        let found = run(&fs, &request(&["D:/"], "C:/Larp/data"), &Opts::default());
        let all: Vec<_> = found.all().map(|s| s.data.clone()).collect();
        assert_eq!(all, [PathBuf::from("D:/20261210/Larp/data")]);
    }

    #[test]
    fn larps_own_folder_is_looked_at_directly_and_turned_down_ones_stay_out() {
        let mut fs = MapFs::default();
        let local = format!("C:/Users/me/AppData/Local/larp/data/{T}/saves/s.sav");
        fs.file(&local, 5, NOW)
            .file(&format!("D:/Larp/data/{T}/saves/s.sav"), 5, NOW - DAY);
        let mut req = request(&["C:/", "D:/"], "C:/Larp/data");
        req.extra = vec![larp_default(Some(Path::new("C:/Users/me/AppData/Local"))).unwrap()];
        let found = run(&fs, &req, &Opts::default());
        assert_eq!(
            found.latest.as_ref().unwrap().data,
            PathBuf::from("C:/Users/me/AppData/Local/larp/data")
        );
        assert_eq!(found.others.len(), 1);
        assert!(found.where_looked().contains("larp's own folder"));
        req.ignore = vec![PathBuf::from("c:/users/me/appdata/local/larp/data")];
        let found = run(&fs, &req, &Opts::default());
        assert_eq!(
            found.latest.as_ref().unwrap().data,
            PathBuf::from("D:/Larp/data")
        );
        assert!(found.others.is_empty());
    }

    #[test]
    fn not_mine_brings_the_next_one_up_and_then_says_none_were_found() {
        let mut fs = MapFs::default();
        fs.file(&format!("D:/A/data/{T}/saves/s.sav"), 5, NOW).file(
            &format!("D:/B/data/{T}/saves/s.sav"),
            5,
            NOW - DAY,
        );
        let found = run(&fs, &request(&["D:/"], "C:/Larp/data"), &Opts::default());
        let mut finder = Finder {
            notice: Notice::Found(found),
            ..Finder::default()
        };
        assert_eq!(finder.not_mine(), Some(PathBuf::from("D:/A/data")));
        let Notice::Found(f) = &finder.notice else {
            panic!("{:?}", finder.notice)
        };
        assert_eq!(f.latest.as_ref().unwrap().data, PathBuf::from("D:/B/data"));
        assert_eq!(finder.not_mine(), Some(PathBuf::from("D:/B/data")));
        assert!(
            matches!(
                finder.notice,
                Notice::NotFound {
                    found: Some(_),
                    problem: None
                }
            ),
            "{:?}",
            finder.notice
        );
        assert_eq!(finder.not_mine(), None);
    }

    #[test]
    fn a_cancelled_search_stops_and_says_so() {
        let mut fs = MapFs::default();
        fs.file(&format!("D:/Larp/data/{T}/saves/s.sav"), 5, NOW);
        let found = search(
            &fs,
            &request(&["D:/"], "C:/Larp/data"),
            &Opts::default(),
            &AtomicUsize::new(0),
            &AtomicBool::new(true),
        );
        assert!(found.cancelled && found.latest.is_none());
        assert_eq!(found.looked, 0);
        assert!(found.where_looked().starts_with("You stopped the search"));
    }

    #[test]
    fn a_picked_folder_may_be_the_data_folder_a_title_folder_its_saves_or_a_larp_folder() {
        let mut fs = MapFs::default();
        fs.file(&format!("F:/Stick/Larp/data/{T}/saves/slot0.sav"), 5, NOW)
            .file("F:/Stick/Larp/data/notatitle/saves/x.sav", 5, NOW)
            .file("F:/Other/saves/x.sav", 5, NOW)
            .file("F:/Stick/readme.txt", 5, NOW)
            .file(&format!("C:/Larp/data/{T}/saves/slot0.sav"), 5, NOW)
            .dir(&format!("F:/Empty/{T}/saves"));
        let here = Path::new("C:/Larp/data");
        let data = PathBuf::from("F:/Stick/Larp/data");
        for picked in [
            "F:/Stick/Larp/data".to_owned(),
            format!("F:/Stick/Larp/data/{T}"),
            format!("F:/Stick/Larp/data/{T}/saves"),
            "F:/Stick/Larp".to_owned(),
        ] {
            let set = inspect_pick(&fs, Path::new(&picked), here)
                .unwrap_or_else(|e| panic!("{picked}: {e}"));
            assert_eq!(set.data, data, "{picked}");
            assert_eq!(set.titles.len(), 1, "{picked}");
        }
        for wrong in [
            "F:/Stick",
            "F:/Other",
            "F:/Other/saves",
            "F:/Stick/Larp/data/notatitle",
            "F:/Nowhere",
        ] {
            let e = inspect_pick(&fs, Path::new(wrong), here).unwrap_err();
            assert!(e.contains("No LarpCity saves"), "{wrong}: {e}");
        }
        assert!(
            inspect_pick(&fs, Path::new(&format!("F:/Empty/{T}")), here).is_err(),
            "an empty saves folder"
        );
        let own = inspect_pick(&fs, here, here).unwrap_err();
        assert!(own.contains("own data folder"), "{own}");
    }

    #[test]
    fn the_quick_look_offers_only_newer_saves() {
        let mut fs = MapFs::default();
        fs.file(&format!("C:/Larp/data/{T}/saves/s.sav"), 5, NOW - 5 * DAY)
            .file(
                &format!("C:/Larp-old/data/{T}/saves/s.sav"),
                5,
                NOW - 9 * DAY,
            )
            .file(&format!("C:/Larp-new/data/{T}/saves/s.sav"), 5, NOW - DAY);
        let candidates = [
            PathBuf::from("C:/Larp-old/data"),
            PathBuf::from("C:/Larp-new/data"),
        ];
        let found = quick_with(&fs, Path::new("C:/Larp/data"), &candidates, &[]);
        assert!(found.quick);
        assert_eq!(
            found.latest.as_ref().unwrap().data,
            PathBuf::from("C:/Larp-new/data")
        );
        assert!(found.others.is_empty(), "older than here: not offered");
        assert_eq!(found.newer_than_here(), Some(true));
        let turned_down = quick_with(
            &fs,
            Path::new("C:/Larp/data"),
            &candidates,
            &[PathBuf::from("C:/Larp-new/data")],
        );
        assert!(turned_down.latest.is_none());
    }

    #[test]
    fn the_search_at_start_runs_without_saves_unless_one_found_nothing_today() {
        let data = Path::new(r"C:\Larp\data");
        assert!(!search_at_start(true, 0, "", "", data, NOW), "saves here");
        assert!(
            search_at_start(false, 0, "", "", data, NOW),
            "never searched"
        );
        assert!(
            !search_at_start(false, NOW - 3600, r"c:\larp\data\", "", data, NOW),
            "nothing, an hour ago"
        );
        assert!(
            search_at_start(false, NOW - DAY - 1, r"C:\Larp\data", "", data, NOW),
            "nothing, yesterday"
        );
        assert!(
            search_at_start(false, NOW - 3600, r"D:\Other\data", "", data, NOW),
            "for another folder"
        );
        assert!(
            search_at_start(
                false,
                NOW - 3600,
                r"C:\Larp\data",
                r"D:\Larp\data",
                data,
                NOW
            ),
            "found some, not used"
        );
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("larpcity-savefind-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// Every file under `dir`, with its text.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, String)> {
        let mut out: Vec<_> = crate::migrate::files_under(dir, &[])
            .into_iter()
            .map(|r| (r.clone(), read(&dir.join(r))))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn use_these_saves_backs_up_first_copies_in_and_leaves_the_source_alone() {
        let t = Temp::new("use");
        let (src, data) = (t.0.join("Old").join("data"), t.0.join("Larp").join("data"));
        let lower = T.to_lowercase();
        put(
            &src.join(&lower).join("saves").join("slot0.sav"),
            "found 80%",
        );
        put(
            &src.join(&lower).join("saves").join("slot1").join("s.sav"),
            "found slot 1",
        );
        put(&src.join(&lower).join("settings.ini"), "found settings");
        put(
            &src.join(&lower).join("storage").join("new.bin"),
            "found storage",
        );
        put(
            &src.join(&lower)
                .join("save-backups")
                .join("20261201-101010")
                .join("slot0.sav"),
            "old backup",
        );
        put(
            &src.join("1A2B3C4D").join("saves").join("a.sav"),
            "other game",
        );
        // This folder: a save, its settings, and a stray save the found set lacks.
        put(&data.join(T).join("saves").join("slot0.sav"), "mine 3%");
        put(&data.join(T).join("saves").join("slot9.sav"), "mine slot 9");
        put(&data.join(T).join("settings.ini"), "my settings");
        let before = snapshot(&src);

        let set = inspect_pick(&Disk, &src, &data).unwrap();
        let done = bring_in(&set, &data, "20261210-101500").unwrap();

        // The backup came first and holds this folder's saves as they were.
        let backup = data.join(T).join("save-backups").join("20261210-101500");
        assert_eq!(done.backup.folders, vec![backup.clone()]);
        assert_eq!(read(&backup.join("slot0.sav")), "mine 3%");
        assert_eq!(read(&backup.join("slot9.sav")), "mine slot 9");
        // The found saves are in, in capitals as the runtime names them.
        assert_eq!(
            read(&data.join(T).join("saves").join("slot0.sav")),
            "found 80%"
        );
        assert_eq!(
            read(&data.join(T).join("saves").join("slot1").join("s.sav")),
            "found slot 1"
        );
        assert_eq!(
            read(&data.join("1A2B3C4D").join("saves").join("a.sav")),
            "other game"
        );
        // Nothing deleted; this folder's own settings kept, new storage added.
        assert_eq!(
            read(&data.join(T).join("saves").join("slot9.sav")),
            "mine slot 9"
        );
        assert_eq!(read(&data.join(T).join("settings.ini")), "my settings");
        assert_eq!(
            read(&data.join(T).join("storage").join("new.bin")),
            "found storage"
        );
        assert!(
            !data
                .join(T)
                .join("save-backups")
                .join("20261201-101010")
                .exists(),
            "backups not copied"
        );
        assert_eq!(
            (done.titles, done.save_files, done.other_files, done.kept),
            (2, 3, 1, 1)
        );
        let words = done.describe();
        assert!(
            words.contains("backed up in") && words.contains("originals stay"),
            "{words}"
        );
        assert!(done.short().contains("3 save files"));
        // The place they were found is exactly as it was.
        assert_eq!(snapshot(&src), before);
        // Its own folder cannot be brought into itself.
        assert!(bring_in(&set, &src, "20261210-101600").is_err());
    }

    #[test]
    fn use_these_saves_into_a_folder_without_saves_has_nothing_to_back_up() {
        let t = Temp::new("fresh");
        let (src, data) = (t.0.join("Old").join("data"), t.0.join("Larp").join("data"));
        put(&src.join(T).join("saves").join("slot0.sav"), "found");
        put(&src.join(T).join("settings.ini"), "found settings");
        put(&data.join(T).join("settings.ini"), "first start");
        let set = inspect_pick(&Disk, &src.join(T).join("saves"), &data).unwrap();
        let done = bring_in(&set, &data, "20261210-101500").unwrap();
        assert!(done.backup.folders.is_empty());
        assert!(done.describe().contains("nothing to back up"));
        // As when moving in: a first start's settings give way, kept beside.
        assert_eq!(read(&data.join(T).join("settings.ini")), "found settings");
        assert_eq!(read(&data.join(T).join("settings.ini.before-bring-in")), "first start");
        assert_eq!(read(&data.join(T).join("saves").join("slot0.sav")), "found");
    }

    #[test]
    fn a_copy_that_stops_says_what_it_wrote_and_where_the_backup_is() {
        let t = Temp::new("stops");
        let (src, data) = (t.0.join("Old").join("data"), t.0.join("Larp").join("data"));
        put(&src.join("1A2B3C4D").join("saves").join("a.sav"), "other game");
        put(&src.join(T).join("saves").join("slot0.sav"), "found");
        // A folder where the found slot0.sav goes: its copy cannot land.
        put(
            &data.join(T).join("saves").join("slot0.sav").join("x"),
            "in the way",
        );
        let title = |id: &str| Title {
            id: id.into(),
            files: 1,
            bytes: 5,
            newest: 0,
        };
        let backup = data.join(T).join("save-backups");

        // Stopped at the first file: nothing written, and it says so.
        let set = SaveSet {
            data: src.clone(),
            titles: vec![title(T)],
        };
        let e = bring_in(&set, &data, "20261210-101500").unwrap_err().to_string();
        assert!(
            e.contains("slot0.sav") && e.contains("Nothing in this folder was changed"),
            "{e}"
        );

        // Stopped after one file: says how many, and where the backup is.
        let set = SaveSet {
            data: src.clone(),
            titles: vec![title("1A2B3C4D"), title(T)],
        };
        let e = bring_in(&set, &data, "20261210-101600").unwrap_err().to_string();
        let taken = backup.join("20261210-101600");
        assert!(
            e.contains("1 file had been copied") && e.contains(&taken.display().to_string()),
            "{e}"
        );
        assert_eq!(read(&taken.join("slot0.sav").join("x")), "in the way");
        assert_eq!(read(&data.join("1A2B3C4D").join("saves").join("a.sav")), "other game");
        // No half-copied file is left beside the one in the way.
        assert!(!data.join(T).join("saves").join("slot0.sav.moving").exists());
    }
}
