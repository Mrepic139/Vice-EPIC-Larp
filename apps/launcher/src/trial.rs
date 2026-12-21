//! Installing a mod ViceLarp has not checked, on trial: a checkpoint of the
//! saves first, its files copied into `mods\` from the quarantine, and a
//! record of it kept in [`FILE`] beside `launcher.ini`. When the game then
//! ends in a crash with it on, the newest mod on trial is turned off (its
//! files renamed to `.off`, nothing lost) and the player is told. After
//! [`CLEAN_RUNS`] runs that ended well the trial ends quietly; the record
//! stays, for its tag (Update) and its files (Remove).
//!
//! The decisions ([`State::after_run`]) are pure. The disk side keeps one
//! order throughout: the notes are written before any file moves, so a
//! launcher (or a PC) that dies mid-way finds at its next start what it was
//! doing and finishes or undoes it ([`at_start`]). No file is deleted and
//! none is written over: a different file of the same name is kept beside
//! it as `<name>.before-install`, and Remove moves the mod's files into
//! [`REMOVED`] beside the launcher.
//!
//! Nothing here runs while the game does, and nothing here runs a mod.

use std::path::{Path, PathBuf};

use crate::modget::{Prepared, folder_name, leaf};
use crate::modman::{self, ModEntry};
use crate::saves;

/// The notes, beside `launcher.ini`.
pub const FILE: &str = "mod-trial.ini";
/// The notes' format: another is not read (it is kept aside as damaged).
const VERSION: &str = "1";
/// Runs that must end well for a trial to end.
pub const CLEAN_RUNS: u32 = 2;
/// A clean run shorter than this says little (`autopilot::MIN_SECONDS`).
pub const MIN_SECONDS: u64 = crate::autopilot::MIN_SECONDS;
/// What a file replaced by an install is kept as, beside it.
pub const SUFFIX: &str = ".before-install";
/// Where Remove moves a mod's files, beside the launcher.
pub const REMOVED: &str = "mods-removed";
/// Mods on record at most; past it the oldest kept (not on trial) go.
const KEPT: usize = 200;

/// Where a mod on record is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Its files are being copied in: a launcher that died here undoes it.
    Installing,
    /// On trial.
    Trial,
    /// It ran fine [`CLEAN_RUNS`] times: installed, no longer watched.
    Kept,
}

impl Stage {
    fn word(self) -> &'static str {
        match self {
            Stage::Installing => "installing",
            Stage::Trial => "trial",
            Stage::Kept => "kept",
        }
    }

    fn parse(word: &str) -> Option<Stage> {
        [Stage::Installing, Stage::Trial, Stage::Kept].into_iter().find(|s| s.word() == word)
    }
}

/// A mod installed from the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// GitHub `owner/name`.
    pub repo: String,
    pub id: u64,
    /// Its shown name.
    pub name: String,
    pub tag: String,
    pub asset: String,
    /// The download's SHA-256.
    pub sha256: String,
    /// When it went in, seconds since 1970.
    pub installed: u64,
    pub stage: Stage,
    /// Runs that ended well with it on, since it went in or came back on.
    pub clean: u32,
    /// The player turned it off after a crash ("Turn off") and has not
    /// answered the notice that follows yet.
    pub crashed_off: bool,
    /// Its files, as places under the mods folder (`/` between parts).
    pub files: Vec<String>,
    /// Files that were there under one of its names and differ: (the
    /// name, what it is kept as), both under the mods folder.
    pub replaced: Vec<(String, String)>,
    /// The saves kept before it went in: (title, backup folder name).
    pub checkpoint: Vec<(String, String)>,
    /// The mods that were on before it went in.
    pub were_on: Vec<String>,
    /// What the look inside found it can do (`modfacts::Facts::to_line`).
    pub can: String,
}

impl Record {
    /// Its `.asi` and `.dll` files: the ones the game loads, and the ones
    /// turned off and on.
    pub fn mod_files(&self) -> impl Iterator<Item = &String> {
        self.files.iter().filter(|f| modman::classify(leaf(f)).is_some_and(|(_, on)| on))
    }
}

/// Every mod on record, in the order they went in (the newest last).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    pub mods: Vec<Record>,
}

/// How a run ended, for the trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// As the mod hunt reads it (`hunt::outcome`).
    Crashed,
    /// It closed by itself with code 0 after this many seconds.
    Clean(u64),
    /// Stopped by the player, a start that failed: says nothing.
    Other,
}

/// What a run's end means for the mods on record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct After {
    /// The newest mod on trial that was on for a crash: its place in
    /// [`State::mods`]. Offered to be turned off; nothing is turned off
    /// here ([`State::turn_off_suspect`] is the player's "Turn off").
    pub suspect: Option<usize>,
    /// The mods whose trial ended, by name.
    pub ended: Vec<String>,
    /// The notes changed and are to be written.
    pub changed: bool,
}

impl State {
    pub fn find(&self, id: u64, repo: &str) -> Option<usize> {
        self.mods.iter().position(|r| (id != 0 && r.id == id) || r.repo.eq_ignore_ascii_case(repo))
    }

    /// Follows the end of a normal run. `on[i]`: whether `mods[i]` was on
    /// for it. A crash names the newest mod on trial that was on, and only
    /// that one, to offer to turn it off (its count starts over); a clean
    /// run of [`MIN_SECONDS`] or more counts for every mod on trial that
    /// was on, and ends the trial of one that has [`CLEAN_RUNS`].
    pub fn after_run(&mut self, on: &[bool], end: RunEnd) -> After {
        let mut after = After::default();
        let watched = |r: &Record, i: usize| r.stage == Stage::Trial && !r.crashed_off && on.get(i).copied().unwrap_or(false);
        match end {
            RunEnd::Crashed => {
                if let Some(i) = (0..self.mods.len()).rev().find(|&i| watched(&self.mods[i], i)) {
                    self.mods[i].clean = 0;
                    after.suspect = Some(i);
                    after.changed = true;
                }
            }
            RunEnd::Clean(seconds) if seconds >= MIN_SECONDS => {
                for i in 0..self.mods.len() {
                    if !watched(&self.mods[i], i) {
                        continue;
                    }
                    let r = &mut self.mods[i];
                    r.clean += 1;
                    after.changed = true;
                    if r.clean >= CLEAN_RUNS {
                        r.stage = Stage::Kept;
                        after.ended.push(r.name.clone());
                    }
                }
            }
            RunEnd::Clean(_) | RunEnd::Other => {}
        }
        after
    }

    /// "Turn off" to the mod a crash named: it waits for the answer to the
    /// notice that follows. The notes are written before its files are
    /// renamed, so a launcher closed in between finishes it at its start.
    pub fn turn_off_suspect(&mut self, i: usize) {
        if let Some(r) = self.mods.get_mut(i) {
            r.crashed_off = true;
            r.clean = 0;
        }
    }

    /// "Turn it on again": the trial starts over.
    pub fn turned_on_again(&mut self, i: usize) {
        if let Some(r) = self.mods.get_mut(i) {
            r.crashed_off = false;
            r.clean = 0;
            if r.stage != Stage::Installing {
                r.stage = Stage::Trial;
            }
        }
    }

    /// "Keep it off": the notice goes; the mod stays as it is.
    pub fn answered(&mut self, i: usize) {
        if let Some(r) = self.mods.get_mut(i) {
            r.crashed_off = false;
        }
    }

    /// The mod a crash turned off that the player has not answered yet.
    pub fn waiting(&self) -> Option<usize> {
        self.mods.iter().rposition(|r| r.crashed_off)
    }

    /// Past [`KEPT`] the oldest that are no longer on trial go from the
    /// record (their files stay where they are).
    fn trim(&mut self) {
        while self.mods.len() > KEPT {
            match self.mods.iter().position(|r| r.stage == Stage::Kept && !r.crashed_off) {
                Some(i) => {
                    self.mods.remove(i);
                }
                None => break,
            }
        }
    }
}

// ------------------------------------------------------------ the notes ---

/// A place under the mods folder as the notes may hold it.
fn rel_ok(value: &str) -> bool {
    !value.is_empty() && value.len() <= 260 && crate::update::safe_path(value).as_deref() == Some(value)
}

/// A name or tag as the notes may hold it: one line, no tabs.
fn text_ok(value: &str) -> bool {
    !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
}

impl State {
    pub fn to_text(&self) -> String {
        let mut text = String::from(
            "# Mods installed from the launcher's mod library, and the ones on trial. The\n\
             # launcher offers to turn a mod on trial off when the game crashes with it on. Not to be edited.\n",
        );
        text.push_str(&format!("version={VERSION}\n"));
        for r in &self.mods {
            text.push_str("\n[mod]\n");
            let mut put = |k: &str, v: &str| {
                text.push_str(k);
                text.push('=');
                text.push_str(v);
                text.push('\n');
            };
            put("repo", &r.repo);
            put("id", &r.id.to_string());
            put("name", &r.name);
            put("tag", &r.tag);
            put("asset", &r.asset);
            put("sha256", &r.sha256);
            put("installed", &r.installed.to_string());
            put("stage", r.stage.word());
            put("clean", &r.clean.to_string());
            put("crashed-off", if r.crashed_off { "1" } else { "0" });
            put("can", &r.can);
            for f in &r.files {
                put("file", f);
            }
            for (name, aside) in &r.replaced {
                put("replaced", &format!("{name}|{aside}"));
            }
            for (title, backup) in &r.checkpoint {
                put("checkpoint", &format!("{title}|{backup}"));
            }
            for m in &r.were_on {
                put("was-on", m);
            }
        }
        text
    }

    /// The notes read back; anything not as [`Self::to_text`] writes it is
    /// an error (the file is then kept aside, and nothing is done by it).
    pub fn parse(text: &str) -> Result<State, String> {
        let mut version = None;
        let mut mods: Vec<Record> = Vec::new();
        let mut current: Option<Record> = None;
        let finish = |r: Option<Record>, mods: &mut Vec<Record>| -> Result<(), String> {
            let Some(r) = r else { return Ok(()) };
            if r.repo.is_empty() || r.name.is_empty() || r.tag.is_empty() || r.sha256.is_empty() {
                return Err(format!("a mod's record is cut short ({})", if r.repo.is_empty() { "no repo" } else { r.repo.as_str() }));
            }
            if r.files.is_empty() {
                return Err(format!("{} has no files", r.repo));
            }
            if mods.iter().any(|m| m.repo.eq_ignore_ascii_case(&r.repo)) {
                return Err(format!("{} is there twice", r.repo));
            }
            if mods.len() >= KEPT * 2 {
                return Err("too many mods".into());
            }
            mods.push(r);
            Ok(())
        };
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim_end_matches('\r').trim_start_matches('\u{feff}');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[mod]" {
                finish(current.take(), &mut mods)?;
                current = Some(Record {
                    repo: String::new(),
                    id: 0,
                    name: String::new(),
                    tag: String::new(),
                    asset: String::new(),
                    sha256: String::new(),
                    installed: 0,
                    stage: Stage::Trial,
                    clean: 0,
                    crashed_off: false,
                    files: Vec::new(),
                    replaced: Vec::new(),
                    checkpoint: Vec::new(),
                    were_on: Vec::new(),
                    can: String::new(),
                });
                continue;
            }
            let bad = || format!("line {} is not one of its own", n + 1);
            let (key, value) = line.split_once('=').ok_or_else(bad)?;
            let Some(r) = current.as_mut() else {
                if key == "version" && version.is_none() {
                    version = Some(value.to_owned());
                    continue;
                }
                return Err(bad());
            };
            let pair = |value: &str| -> Option<(String, String)> {
                let (a, b) = value.split_once('|')?;
                Some((a.to_owned(), b.to_owned()))
            };
            match key {
                "repo" if crate::modlib::valid_full_name(value) => r.repo = value.to_owned(),
                "id" => r.id = value.parse().map_err(|_| bad())?,
                "name" if text_ok(value) => r.name = value.to_owned(),
                "tag" if text_ok(value) => r.tag = value.to_owned(),
                "asset" if text_ok(value) => r.asset = value.to_owned(),
                "sha256" if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) => r.sha256 = value.to_ascii_uppercase(),
                "installed" => r.installed = value.parse().map_err(|_| bad())?,
                "stage" => r.stage = Stage::parse(value).ok_or_else(bad)?,
                "clean" => r.clean = value.parse::<u32>().map_err(|_| bad())?.min(CLEAN_RUNS),
                "crashed-off" if matches!(value, "0" | "1") => r.crashed_off = value == "1",
                "can" if value.len() <= 200 && !value.chars().any(char::is_control) => r.can = value.to_owned(),
                "file" if rel_ok(value) && r.files.len() < crate::modget::MAX_FILES => r.files.push(value.to_owned()),
                "replaced" => {
                    let (a, b) = pair(value).filter(|(a, b)| rel_ok(a) && rel_ok(b) && b.contains(SUFFIX)).ok_or_else(bad)?;
                    r.replaced.push((a, b));
                }
                "checkpoint" => {
                    let (t, b) = pair(value).filter(|(t, b)| saves::is_title_dir(t) && saves::is_backup_name(b)).ok_or_else(bad)?;
                    r.checkpoint.push((t, b));
                }
                "was-on" if text_ok(value) && !value.contains(['/', '\\', ':']) => r.were_on.push(value.to_owned()),
                _ => return Err(bad()),
            }
        }
        finish(current.take(), &mut mods)?;
        if version.as_deref() != Some(VERSION) {
            return Err("not this launcher's format".into());
        }
        Ok(State { mods })
    }
}

/// The notes' place: beside `launcher.ini`.
pub fn notes(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// Writes the notes; with no mod on record they go.
pub fn save(file: &Path, state: &State) -> std::io::Result<()> {
    if state.mods.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    crate::config::write_replacing(file, state.to_text())
}

/// What the notes held when read.
#[derive(Debug)]
pub enum Loaded {
    State(State),
    /// Not as this launcher writes them: kept aside (where, or why not).
    Damaged { why: String, kept: Result<PathBuf, String> },
    /// There, but not readable now (another program holds them).
    Unreadable(String),
}

pub fn load(file: &Path) -> Loaded {
    match crate::config::read_ini(file) {
        crate::config::IniRead::Missing => Loaded::State(State::default()),
        crate::config::IniRead::Unreadable(e) => Loaded::Unreadable(e.to_string()),
        crate::config::IniRead::Text(text) => match State::parse(&text) {
            Ok(state) => Loaded::State(state),
            Err(why) => Loaded::Damaged { why, kept: set_aside(file) },
        },
    }
}

/// Damaged notes are kept under a name of their own beside them
/// (`mod-trial.ini.bad`, then `.bad2` and on), so they are not read again.
fn set_aside(file: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| FILE.into());
    for n in 1..100 {
        let aside = if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") };
        let to = file.with_file_name(aside);
        if exists(&to) {
            continue;
        }
        return std::fs::rename(file, &to).map(|()| to).map_err(|e| e.to_string());
    }
    Err("too many damaged copies beside it".into())
}

// ------------------------------------------------------------- the disk ---

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn under(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(dir.to_path_buf(), |p, part| p.join(part))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
        return false;
    };
    ma.is_file() && mb.is_file() && ma.len() == mb.len() && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

/// Whether a mod on record is in the mods folder, and on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    On,
    Off,
    /// None of its mod files is there any more.
    Gone,
}

/// A record's mod files as they are in `mods_dir` now: (on, off).
fn mod_files_now(mods_dir: &Path, r: &Record) -> (Vec<ModEntry>, Vec<ModEntry>) {
    let (mut on, mut off) = (Vec::new(), Vec::new());
    for rel in r.mod_files() {
        let path = under(mods_dir, rel);
        let display = leaf(rel).to_owned();
        if exists(&path) {
            on.push(ModEntry { display, path, enabled: true });
        } else {
            let off_path = with_suffix(&path, ".off");
            if exists(&off_path) {
                off.push(ModEntry { display, path: off_path, enabled: false });
            }
        }
    }
    (on, off)
}

pub fn presence(mods_dir: &Path, r: &Record) -> Presence {
    let (on, off) = mod_files_now(mods_dir, r);
    if !on.is_empty() {
        Presence::On
    } else if !off.is_empty() {
        Presence::Off
    } else {
        Presence::Gone
    }
}

/// Turns a mod's files on or off by renaming them (`.off`), all or none:
/// when one cannot be renamed the ones already done are put back.
pub fn set_on(mods_dir: &Path, r: &Record, on: bool) -> Result<(), String> {
    let (now_on, now_off) = mod_files_now(mods_dir, r);
    let todo = if on { now_off } else { now_on };
    let mut done: Vec<ModEntry> = Vec::new();
    for m in &todo {
        match modman::set_enabled(m, on) {
            Ok(path) => done.push(ModEntry { display: m.display.clone(), path, enabled: on }),
            Err(e) => {
                for d in &done {
                    let _ = modman::set_enabled(d, !on);
                }
                return Err(format!(
                    "{} could not be turned {} ({e}): another program may be using it.",
                    m.display,
                    if on { "on" } else { "off" }
                ));
            }
        }
    }
    Ok(())
}

/// What an install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub files: usize,
    /// Files of the same name that were there and differ: kept beside.
    pub kept_aside: Vec<String>,
    /// What the checkpoint kept, in words.
    pub checkpoint: String,
}

/// What an install needs besides the download.
pub struct Request<'a> {
    /// The notes ([`notes`]).
    pub file: &'a Path,
    /// `<root>\mods`.
    pub mods_dir: &'a Path,
    /// The Larp folder: [`REMOVED`] is made in it for an update's old files.
    pub root: &'a Path,
    /// The saves' data folder (`saves::data_dir`).
    pub data: &'a Path,
    /// The mod's shown name.
    pub name: &'a str,
    pub now: u64,
    /// `config::stamp(now)`.
    pub stamp: &'a str,
    /// The mods on now, by name.
    pub on_now: Vec<String>,
}

/// A name not taken in `dir` for keeping `path` aside: `<name>.before-install`,
/// then `.before-install2` and on.
fn aside_for(path: &Path) -> Option<PathBuf> {
    (1..100)
        .map(|n| if n == 1 { with_suffix(path, SUFFIX) } else { with_suffix(path, &format!("{SUFFIX}{n}")) })
        .find(|p| !exists(p))
}

fn rel_of(mods_dir: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(mods_dir).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(parts.join("/"))
}

/// Installs a prepared download on trial: the checkpoint first (a backup
/// of the saves, marked for this mod, and the mods that are on), then the
/// record written with its stage `installing`, then the files (a different
/// file of the same name kept beside as `.before-install`), then the record
/// again as `trial`. A failure on the way takes out what went in and
/// leaves the record as it was before.
///
/// A mod already on record (an update) has its old files moved to
/// [`REMOVED`] first; the files it had replaced stay kept aside.
pub fn install(req: &Request, p: &Prepared) -> Result<Installed, String> {
    if p.files.is_empty() || !p.files.iter().any(crate::modget::PreparedFile::is_mod) {
        return Err("There is nothing in the download the game could load.".into());
    }
    for f in &p.files {
        if !rel_ok(&f.rel) || f.rel.to_ascii_lowercase().ends_with(".off") || f.rel.contains(SUFFIX) {
            return Err(format!("{} is not a name a mod's file can have here.", crate::modlib::plain(&f.rel)));
        }
    }
    if !text_ok(req.name) || !text_ok(&p.tag) || !crate::modlib::valid_full_name(&p.repo) {
        return Err("The mod's name or tag cannot be kept on record.".into());
    }
    let mut state = match load(req.file) {
        Loaded::State(s) => s,
        Loaded::Damaged { .. } => State::default(),
        Loaded::Unreadable(e) => return Err(format!("The trial notes ({FILE}) could not be read ({e}): nothing was installed.")),
    };
    // The checkpoint, before anything goes in.
    let backup = saves::backup_as(req.data, req.stamp, saves::KEEP, saves::Kind::BeforeMod)
        .map_err(|e| format!("Your saves could not be backed up ({e}), so nothing was installed."))?;
    let mut checkpoint = Vec::new();
    for folder in &backup.folders {
        let _ = saves::annotate(folder, req.name);
        let title = folder.parent().and_then(Path::parent).and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
        if let (Some(t), Some(n)) = (title, name)
            && saves::is_title_dir(&t)
            && saves::is_backup_name(&n)
        {
            checkpoint.push((t, n));
        }
    }
    let checkpoint_words = if backup.titles == 0 {
        "No saves yet: nothing to keep.".to_owned()
    } else {
        format!(
            "{} save file{} kept ({}), as \"Before installing {}\" on the save timeline.",
            backup.files,
            if backup.files == 1 { "" } else { "s" },
            crate::fmt::bytes(backup.bytes),
            req.name
        )
    };

    // An update: the old version's files go to the removed folder first,
    // and come back if the new one does not go in.
    let Some(i) = state.find(p.repo_id, &p.repo) else {
        return put_in(req, p, &mut state, Vec::new(), checkpoint, checkpoint_words);
    };
    let old = state.mods.remove(i);
    let bare = Record { replaced: Vec::new(), ..old.clone() };
    let (dir, problems) = move_out(req.mods_dir, req.root, &bare, req.stamp, false);
    let done = if problems.is_empty() {
        put_in(req, p, &mut state, old.replaced.clone(), checkpoint, checkpoint_words)
    } else {
        Err(format!("The version installed now could not be moved away: {}", could_not(&problems)))
    };
    done.map_err(|why| {
        let back = move_back(req.mods_dir, &dir, &old);
        state.mods.insert(i.min(state.mods.len()), old);
        let noted = save(req.file, &state);
        match (back, noted) {
            (Ok(()), Ok(())) => format!("{why} The version you had is back in place."),
            (Ok(()), Err(e)) => format!("{why} The version you had is back in place, but the trial notes could not be written ({e})."),
            (Err(left), _) => format!("{why} The version you had could not all be put back ({left}): it is in {}.", dir.display()),
        }
    })
}

/// The new files in, on trial: the rest of [`install`], after what it takes
/// the place of is out of the way. A failure takes out what went in and
/// leaves `state` without its record.
fn put_in(
    req: &Request,
    p: &Prepared,
    state: &mut State,
    carried: Vec<(String, String)>,
    checkpoint: Vec<(String, String)>,
    checkpoint_words: String,
) -> Result<Installed, String> {
    // What goes where, and what is in the way.
    std::fs::create_dir_all(req.mods_dir).map_err(|e| format!("The mods folder could not be made ({e})."))?;
    let mut files: Vec<(String, &Path)> = Vec::new();
    let mut replaced: Vec<(String, String)> = Vec::new();
    for f in &p.files {
        let dest = under(req.mods_dir, &f.rel);
        if exists(&dest) && same_bytes(&dest, &f.from) && !f.is_mod() {
            // The same data file is there already (another mod's, or an
            // earlier copy): left as it is, and not this mod's to remove.
            continue;
        }
        let mut in_the_way = vec![dest.clone()];
        if f.is_mod() {
            in_the_way.push(with_suffix(&dest, ".off"));
        }
        for path in in_the_way {
            if !exists(&path) {
                continue;
            }
            let aside = aside_for(&path).ok_or_else(|| format!("{} has too many kept copies beside it.", leaf(&f.rel)))?;
            let (Some(a), Some(b)) = (rel_of(req.mods_dir, &path), rel_of(req.mods_dir, &aside)) else {
                return Err(format!("{} is not under the mods folder.", leaf(&f.rel)));
            };
            replaced.push((a, b));
        }
        files.push((f.rel.clone(), f.from.as_path()));
    }
    if files.is_empty() {
        return Err("Every file of this mod is in your mods folder already.".into());
    }
    let mut record = Record {
        repo: p.repo.clone(),
        id: p.repo_id,
        name: req.name.to_owned(),
        tag: p.tag.clone(),
        asset: p.asset.clone(),
        sha256: p.sha256.clone(),
        installed: req.now,
        stage: Stage::Installing,
        clean: 0,
        crashed_off: false,
        files: files.iter().map(|(rel, _)| rel.clone()).collect(),
        replaced: replaced.clone(),
        checkpoint,
        were_on: req.on_now.iter().filter(|m| text_ok(m) && !m.contains(['/', '\\', ':'])).cloned().collect(),
        can: {
            let mut can = p.can().iter().map(|c| modfacts_key(*c)).collect::<Vec<_>>();
            if p.files.iter().filter_map(|f| f.facts.as_ref()).any(|f| !f.packed.is_empty()) {
                can.push("packed".into());
            }
            can.join(",")
        },
    };
    // The notes first: a launcher that dies from here on undoes it at its next start.
    state.mods.push(record.clone());
    if let Err(e) = save(req.file, state) {
        state.mods.pop();
        return Err(format!("The trial notes ({FILE}) could not be written ({e}): nothing was installed."));
    }

    let copied = (|| -> Result<(), String> {
        for (name, aside) in &replaced {
            std::fs::rename(under(req.mods_dir, name), under(req.mods_dir, aside))
                .map_err(|e| format!("{} is in the way and could not be kept aside ({e}).", leaf(name)))?;
        }
        for (rel, from) in &files {
            let dest = under(req.mods_dir, rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("A folder for {} could not be made ({e}).", leaf(rel)))?;
            }
            let part = with_suffix(&dest, ".part");
            let size = saves::copy_file(from, &part).map_err(|e| format!("{} could not be copied ({e}).", leaf(rel)))?;
            if size != std::fs::metadata(from).map(|m| m.len()).unwrap_or(u64::MAX) {
                return Err(format!("{} was not copied whole (is the disk full?).", leaf(rel)));
            }
            std::fs::rename(&part, &dest).map_err(|e| format!("{} could not be put in place ({e}).", leaf(rel)))?;
        }
        Ok(())
    })();
    if let Err(why) = copied {
        let undone = take_out(req.mods_dir, req.root, &record, req.stamp, true);
        state.mods.pop();
        let _ = save(req.file, state);
        return Err(match undone {
            Ok(_) => format!("{why} Nothing was installed: what had been copied was taken out again."),
            Err(e) => format!("{why} Taking out what had been copied also failed: {e}"),
        });
    }
    record.stage = Stage::Trial;
    record.replaced.extend(carried);
    if let Some(last) = state.mods.last_mut() {
        *last = record.clone();
    }
    state.trim();
    if let Err(e) = save(req.file, state) {
        let _ = take_out(req.mods_dir, req.root, &record, req.stamp, true);
        state.mods.retain(|r| !r.repo.eq_ignore_ascii_case(&record.repo));
        let _ = save(req.file, state);
        return Err(format!("The trial notes ({FILE}) could not be written ({e}): what had been copied was taken out again."));
    }
    Ok(Installed {
        name: record.name,
        files: files.len(),
        kept_aside: replaced.into_iter().map(|(_, aside)| aside).collect(),
        checkpoint: checkpoint_words,
    })
}

fn modfacts_key(c: crate::modfacts::Capability) -> String {
    let mut f = crate::modfacts::look(&[]);
    f.can = vec![c];
    f.to_line()
}

/// Takes a mod's files out of `mods_dir`: each (on or off) moved into
/// `<root>\mods-removed\<stamp>-<name>\`, never deleted, then the files it
/// had replaced put back under their names. `half`: an install that did
/// not finish, where a file whose kept-aside copy is not there yet is
/// still the player's own and stays. Gives where the files went (`None`:
/// there were none), or what could not be moved.
pub fn take_out(mods_dir: &Path, root: &Path, r: &Record, stamp: &str, half: bool) -> Result<Option<PathBuf>, String> {
    let (to_dir, problems) = move_out(mods_dir, root, r, stamp, half);
    if problems.is_empty() { Ok(exists(&to_dir).then_some(to_dir)) } else { Err(could_not(&problems)) }
}

fn could_not(problems: &[String]) -> String {
    format!("these could not be moved: {}. Close the game and anything using them, then try again.", problems.join(", "))
}

/// The files of `r` that [`move_out`] put in `dir`, back where they were in
/// `mods_dir` (on or off, as they were); what could not be.
fn move_back(mods_dir: &Path, dir: &Path, r: &Record) -> Result<(), String> {
    let mut left = Vec::new();
    for name in r.files.iter().flat_map(|rel| [rel.clone(), format!("{rel}.off")]) {
        let (from, to) = (under(dir, &name), under(mods_dir, &name));
        if !exists(&from) {
            continue;
        }
        let done = if exists(&to) {
            Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
        } else {
            to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&from, &to))
        };
        if let Err(e) = done {
            left.push(format!("{} ({e})", leaf(&name)));
        }
        // The removed folder's own folders, when they are empty now.
        let mut parent = from.parent();
        while let Some(d) = parent {
            if !d.starts_with(dir) || std::fs::remove_dir(d).is_err() {
                break;
            }
            parent = d.parent();
        }
    }
    if left.is_empty() { Ok(()) } else { Err(left.join(", ")) }
}

/// [`take_out`]'s work: the folder the files went to (there only if any
/// did), and what could not be moved.
fn move_out(mods_dir: &Path, root: &Path, r: &Record, stamp: &str, half: bool) -> (PathBuf, Vec<String>) {
    let base = root.join(REMOVED);
    let mut to_dir = base.join(format!("{stamp}-{}", folder_name(&r.name)));
    let mut n = 2;
    while exists(&to_dir) {
        to_dir = base.join(format!("{stamp}-{}-{n}", folder_name(&r.name)));
        n += 1;
    }
    let mut moved = 0usize;
    let mut problems: Vec<String> = Vec::new();
    for rel in &r.files {
        let dest = under(mods_dir, rel);
        // A copy cut short is only ever the launcher's own.
        let _ = std::fs::remove_file(with_suffix(&dest, ".part"));
        let is_mod = modman::classify(leaf(rel)).is_some();
        let mut places = vec![(dest.clone(), rel.clone())];
        if is_mod {
            places.push((with_suffix(&dest, ".off"), format!("{rel}.off")));
        }
        for (path, name) in places {
            if !exists(&path) {
                continue;
            }
            if half && r.replaced.iter().any(|(was, aside)| *was == name && !exists(&under(mods_dir, aside))) {
                continue;
            }
            let to = under(&to_dir, &name);
            let done = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&path, &to));
            match done {
                Ok(()) => moved += 1,
                Err(e) => problems.push(format!("{} ({e})", leaf(&name))),
            }
        }
        // Folders the install made, when they are empty now.
        let mut parent = dest.parent();
        while let Some(dir) = parent {
            if dir == mods_dir || std::fs::remove_dir(dir).is_err() {
                break;
            }
            parent = dir.parent();
        }
    }
    for (name, aside) in &r.replaced {
        let (was, kept) = (under(mods_dir, name), under(mods_dir, aside));
        if exists(&kept) && !exists(&was) && let Err(e) = std::fs::rename(&kept, &was) {
            problems.push(format!("{} could not be put back ({e})", leaf(name)));
        }
    }
    if moved == 0 {
        let _ = std::fs::remove_dir(&to_dir);
        let _ = std::fs::remove_dir(&base);
    }
    (to_dir, problems)
}

/// "Remove": the mod's files moved to [`REMOVED`], what it replaced put
/// back, and its record gone. The record goes only once the files have.
pub fn remove(file: &Path, mods_dir: &Path, root: &Path, state: &mut State, i: usize, stamp: &str) -> Result<Option<PathBuf>, String> {
    let Some(r) = state.mods.get(i).cloned() else {
        return Ok(None);
    };
    let to = take_out(mods_dir, root, &r, stamp, false).map_err(|e| format!("{} was not removed: {e}", r.name))?;
    state.mods.remove(i);
    save(file, state).map_err(|e| format!("{} was removed, but the trial notes could not be written ({e}).", r.name))?;
    Ok(to)
}

/// What the launcher's start found.
#[derive(Debug, Default)]
pub struct AtStart {
    pub state: State,
    /// What was done, or could not be, for the player to read.
    pub notes: Vec<String>,
    /// The notes cannot be used this session: nothing installs on trial,
    /// so they are not written over.
    pub blocked: Option<String>,
}

/// At the launcher's start: an install that was cut short is undone, and a
/// mod a crash was turning off when the launcher died is turned off. With
/// a mod hunt going (`hunt_going`) the mods folder is the hunt's: nothing
/// is renamed, and the turning off waits for the hunt to end.
pub fn at_start(file: &Path, mods_dir: &Path, root: &Path, stamp: &str, hunt_going: bool) -> AtStart {
    let mut out = AtStart::default();
    let mut state = match load(file) {
        Loaded::State(s) => s,
        Loaded::Unreadable(e) => {
            out.blocked = Some(format!("The trial notes ({FILE}) cannot be read now ({e}). No mod installs from the library until they can."));
            return out;
        }
        Loaded::Damaged { why, kept } => {
            match kept {
                Ok(to) => out.notes.push(format!(
                    "The trial notes ({FILE}) were damaged ({why}) and are kept as {}. Mods installed from the library stay in your mods folder; the launcher no longer knows which were on trial.",
                    to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                )),
                Err(e) => out.blocked = Some(format!("The trial notes ({FILE}) are damaged ({why}) and could not be kept aside ({e}).")),
            }
            return out;
        }
    };
    let mut changed = false;
    let mut i = 0;
    while i < state.mods.len() {
        if state.mods[i].stage != Stage::Installing {
            i += 1;
            continue;
        }
        let r = state.mods[i].clone();
        match take_out(mods_dir, root, &r, stamp, true) {
            Ok(_) => {
                out.notes.push(format!(
                    "The install of {} was cut short. What it had copied was taken out again; download it again from the Mods page.",
                    r.name
                ));
                state.mods.remove(i);
                changed = true;
            }
            Err(e) => {
                out.notes.push(format!("The install of {} was cut short, and {e}", r.name));
                i += 1;
            }
        }
    }
    if !hunt_going {
        for r in &state.mods {
            if r.crashed_off && presence(mods_dir, r) == Presence::On {
                match set_on(mods_dir, r, false) {
                    Ok(()) => out.notes.push(format!("{} was turned off: the game crashed with it on, just before the launcher closed.", r.name)),
                    Err(e) => out.notes.push(e),
                }
            }
        }
    }
    if changed && let Err(e) = save(file, &state) {
        out.notes.push(format!("The trial notes ({FILE}) could not be written ({e})."));
    }
    out.state = state;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modfacts::tests::Pe;
    use crate::modget::tests::{temp, zip_of};
    use crate::modget::{Asset, PreparedFile, prepare};

    fn record(name: &str, files: &[&str]) -> Record {
        Record {
            repo: format!("maker/{name}"),
            id: 0,
            name: name.to_owned(),
            tag: "v1".into(),
            asset: format!("{name}.zip"),
            sha256: "AB".repeat(32),
            installed: 1_800_000_000,
            stage: Stage::Trial,
            clean: 0,
            crashed_off: false,
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            replaced: Vec::new(),
            checkpoint: Vec::new(),
            were_on: Vec::new(),
            can: String::new(),
        }
    }

    // ------------------------------------------------- the state machine ---

    #[test]
    fn a_crash_names_the_newest_mod_on_trial_that_was_on_and_turns_nothing_off_by_itself() {
        let mut s = State { mods: vec![record("A", &["A.asi"]), record("B", &["B.asi"]), record("C", &["C.asi"])] };
        s.mods[0].clean = 1;
        // C was off for this run: B is the newest that was on.
        let after = s.after_run(&[true, true, false], RunEnd::Crashed);
        assert_eq!(after, After { suspect: Some(1), ended: vec![], changed: true });
        assert!(!s.mods.iter().any(|r| r.crashed_off), "nothing is turned off by itself");
        // The others' clean runs stay as they were.
        assert_eq!(s.mods[0].clean, 1);
        assert_eq!(s.waiting(), None);
        // "Keep it": B stays on and is named again at its next crash.
        assert_eq!(s.after_run(&[true, true, false], RunEnd::Crashed).suspect, Some(1));
        // "Turn off": as before, B is off and waits for its answer.
        s.turn_off_suspect(1);
        assert!(s.mods[1].crashed_off);
        assert_eq!(s.waiting(), Some(1));
        // The next crash, B still unanswered and off: A is next.
        let after = s.after_run(&[true, false, false], RunEnd::Crashed);
        assert_eq!(after.suspect, Some(0));
        // No mod on trial was on: nothing to do.
        let after = s.after_run(&[false, false, false], RunEnd::Crashed);
        assert_eq!(after, After::default());
    }

    #[test]
    fn two_clean_runs_end_a_trial_and_short_or_stopped_runs_do_not_count() {
        let mut s = State { mods: vec![record("A", &["A.asi"]), record("B", &["B.asi"])] };
        assert_eq!(s.after_run(&[true, true], RunEnd::Clean(MIN_SECONDS - 1)), After::default());
        assert_eq!(s.after_run(&[true, true], RunEnd::Other), After::default());
        let after = s.after_run(&[true, false], RunEnd::Clean(MIN_SECONDS));
        assert_eq!(after, After { suspect: None, ended: vec![], changed: true });
        assert_eq!((s.mods[0].clean, s.mods[1].clean), (1, 0));
        let after = s.after_run(&[true, true], RunEnd::Clean(4000));
        assert_eq!(after.ended, ["A"]);
        assert_eq!((s.mods[0].stage, s.mods[1].stage), (Stage::Kept, Stage::Trial));
        // A kept mod is no longer watched: a crash turns off B, then nothing.
        assert_eq!(s.after_run(&[true, true], RunEnd::Crashed).suspect, Some(1));
        assert_eq!(s.after_run(&[true, false], RunEnd::Crashed), After::default());
        assert_eq!(s.mods[0].stage, Stage::Kept);
    }

    #[test]
    fn a_crash_starts_the_count_over_and_turning_on_again_starts_the_trial_over() {
        let mut s = State { mods: vec![record("A", &["A.asi"])] };
        s.after_run(&[true], RunEnd::Clean(MIN_SECONDS));
        assert_eq!(s.mods[0].clean, 1);
        assert_eq!(s.after_run(&[true], RunEnd::Crashed).suspect, Some(0));
        assert_eq!((s.mods[0].clean, s.mods[0].crashed_off), (0, false));
        s.turn_off_suspect(0);
        assert!(s.mods[0].crashed_off);
        // Unanswered, it is not counted even if the player turned it on by hand.
        assert_eq!(s.after_run(&[true], RunEnd::Clean(MIN_SECONDS)), After::default());
        s.turned_on_again(0);
        assert_eq!((s.mods[0].stage, s.mods[0].clean, s.mods[0].crashed_off), (Stage::Trial, 0, false));
        assert_eq!(s.waiting(), None);
        s.after_run(&[true], RunEnd::Clean(MIN_SECONDS));
        let after = s.after_run(&[true], RunEnd::Clean(MIN_SECONDS));
        assert_eq!(after.ended, ["A"]);
        // "Keep it off" only takes the notice away.
        s.mods[0].crashed_off = true;
        s.answered(0);
        assert_eq!((s.mods[0].stage, s.mods[0].crashed_off), (Stage::Kept, false));
        // A kept mod turned on again after a later crash is on trial again.
        s.turned_on_again(0);
        assert_eq!(s.mods[0].stage, Stage::Trial);
        // Places that are not there do nothing.
        s.turned_on_again(9);
        s.answered(9);
        assert_eq!(s.after_run(&[], RunEnd::Crashed), After::default());
    }

    // ----------------------------------------------------------- notes ---

    fn full() -> State {
        let mut a = record("Palm-Menu", &["Palm.asi", "Palm/settings.ini"]);
        a.id = 42;
        a.clean = 1;
        a.replaced = vec![("Palm.asi".into(), "Palm.asi.before-install".into())];
        a.checkpoint = vec![("5E1A2B3C".into(), "20261201-100000".into())];
        a.were_on = vec!["Kerosene.asi".into(), "ViceHook.dll".into()];
        a.can = "internet,packed".into();
        let mut b = record("Drift", &["Drift.dll"]);
        b.stage = Stage::Kept;
        b.crashed_off = true;
        State { mods: vec![a, b] }
    }

    #[test]
    fn the_notes_read_back_as_they_were_written() {
        let s = full();
        let text = s.to_text();
        assert_eq!(State::parse(&text).unwrap(), s);
        // As Notepad may save them: a BOM, CRLF.
        let crlf = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        assert_eq!(State::parse(&crlf).unwrap(), s);
        assert_eq!(State::parse(&State::default().to_text()).unwrap(), State::default());
    }

    #[test]
    fn notes_that_are_not_the_launchers_are_damaged() {
        let good = full().to_text();
        let cases: Vec<(String, &str)> = vec![
            (String::new(), "empty"),
            ("hello".into(), "not notes"),
            (good.replace("version=1", "version=2"), "another version"),
            (good.replace("repo=maker/Palm-Menu", "repo=..\\..\\x"), "a repo that is a path"),
            (good.replace("file=Palm.asi\n", "file=..\\Palm.asi\n"), "a file that climbs"),
            (good.replace("file=Palm.asi\n", "file=C:\\Windows\\x.dll\n"), "an absolute file"),
            (good.replace("file=Palm/settings.ini", "file=Palm\\settings.ini"), "a backslash"),
            (good.replace("replaced=Palm.asi|Palm.asi.before-install", "replaced=Palm.asi|Other.dll"), "an aside that is a mod"),
            (good.replace("replaced=Palm.asi|", "replaced=Palm.asi"), "no pair"),
            (good.replace("checkpoint=5E1A2B3C|20261201-100000", "checkpoint=..|20261201-100000"), "a title that is a path"),
            (good.replace("checkpoint=5E1A2B3C|20261201-100000", "checkpoint=5E1A2B3C|..\\saves"), "a backup that is a path"),
            (good.replace("stage=trial", "stage=perhaps"), "a stage"),
            (good.replace("clean=1", "clean=many"), "a count"),
            (good.replace("crashed-off=0", "crashed-off=yes"), "a flag"),
            (good.replace(&format!("sha256={}", "AB".repeat(32)), "sha256=short"), "a hash"),
            (good.replace("was-on=Kerosene.asi", "was-on=..\\Kerosene.asi"), "a mod that is a path"),
            (good.replace("[mod]\nrepo=maker/Drift", "[mod]\nrepo=maker/Palm-Menu"), "twice"),
            (good.replace("file=Drift.dll\n", ""), "no files"),
            (good.replace("name=Drift\n", ""), "no name"),
            (format!("{good}surprise=1\n"), "an unknown key"),
            (format!("{good}[other]\n"), "an unknown section"),
            (good.replace("version=1\n", ""), "no version"),
        ];
        for (text, what) in cases {
            assert!(State::parse(&text).is_err(), "{what}");
        }
        // A count past the trial's end is the end, not an error.
        let s = State::parse(&good.replace("clean=1", "clean=999")).unwrap();
        assert_eq!(s.mods[0].clean, CLEAN_RUNS);
    }

    #[test]
    fn damaged_notes_are_kept_aside_and_missing_ones_are_no_mods() {
        let dir = temp("trial-notes");
        let file = notes(&dir);
        assert!(matches!(load(&file), Loaded::State(s) if s.mods.is_empty()));
        std::fs::write(&file, "version=1\n[mod]\nrepo=???\n").unwrap();
        let Loaded::Damaged { kept, .. } = load(&file) else { panic!("damaged") };
        assert_eq!(kept.unwrap(), dir.join("mod-trial.ini.bad"));
        assert!(!file.exists());
        // A second damaged copy gets a name of its own.
        std::fs::write(&file, "nonsense").unwrap();
        let Loaded::Damaged { kept, .. } = load(&file) else { panic!("damaged") };
        assert_eq!(kept.unwrap(), dir.join("mod-trial.ini.bad2"));
        // Good notes read back; with no mod they go.
        save(&file, &full()).unwrap();
        assert!(matches!(load(&file), Loaded::State(s) if s == full()));
        save(&file, &State::default()).unwrap();
        assert!(!file.exists());
        save(&file, &State::default()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------- disk ---

    struct World {
        root: PathBuf,
        mods: PathBuf,
        data: PathBuf,
        file: PathBuf,
    }

    const TITLE: &str = "5E1A2B3C";

    impl World {
        fn new(tag: &str) -> World {
            let root = temp(tag);
            let mods = root.join("mods");
            let data = root.join("data");
            std::fs::create_dir_all(&mods).unwrap();
            let saves = data.join(TITLE).join("saves");
            std::fs::create_dir_all(&saves).unwrap();
            std::fs::write(saves.join("slot0.sav"), b"before the mod").unwrap();
            World { file: notes(&root), root, mods, data }
        }

        fn req<'a>(&'a self, name: &'a str, stamp: &'a str) -> Request<'a> {
            Request {
                file: &self.file,
                mods_dir: &self.mods,
                root: &self.root,
                data: &self.data,
                name,
                now: 1_800_000_000,
                stamp,
                on_now: vec!["Kerosene.asi".into()],
            }
        }

        /// A download of `files` laid out in the quarantine, as `prepare` does.
        fn prepared(&self, repo: &str, tag: &str, files: &[(&str, &[u8])]) -> Prepared {
            let dir = crate::modget::quarantine_dir(&self.root, repo, tag);
            std::fs::create_dir_all(&dir).unwrap();
            let zip = zip_of(files);
            let file = dir.join("mod.zip.download");
            std::fs::write(&file, &zip).unwrap();
            let asset = Asset { name: "mod.zip".into(), size: zip.len() as u64, url: String::new(), digest: None };
            prepare(repo, 7, tag, &asset, &file, &dir).unwrap()
        }

        fn state(&self) -> State {
            match load(&self.file) {
                Loaded::State(s) => s,
                other => panic!("{other:?}"),
            }
        }

        fn read(&self, rel: &str) -> Option<Vec<u8>> {
            std::fs::read(under(&self.mods, rel)).ok()
        }

        fn save_now(&self) -> Vec<u8> {
            std::fs::read(self.data.join(TITLE).join("saves").join("slot0.sav")).unwrap()
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn dll() -> Vec<u8> {
        Pe { imports: vec![("WS2_32.dll", vec!["#1"])], ..Pe::default() }.build()
    }

    #[test]
    fn an_install_keeps_a_checkpoint_and_copies_the_files_on_trial() {
        let w = World::new("trial-install");
        let dll = dll();
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll), ("Palm/settings.ini", b"key=F4")]);
        let done = install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        assert_eq!((done.files, done.kept_aside.len()), (2, 0));
        assert_eq!(done.checkpoint, "1 save file kept (14 B), as \"Before installing Palm Menu\" on the save timeline.");
        assert_eq!(w.read("Palm.asi").unwrap(), dll);
        assert_eq!(w.read("Palm/settings.ini").unwrap(), b"key=F4");
        let s = w.state();
        let r = &s.mods[0];
        assert_eq!((r.stage, r.clean, r.crashed_off), (Stage::Trial, 0, false));
        assert_eq!(r.files, ["Palm.asi", "Palm/settings.ini"]);
        assert_eq!(r.checkpoint, [(TITLE.to_owned(), "20261201-100000".to_owned())]);
        assert_eq!(r.were_on, ["Kerosene.asi"]);
        assert_eq!((r.can.as_str(), r.sha256.as_str()), ("internet", p.sha256.as_str()));
        assert_eq!(presence(&w.mods, r), Presence::On);
        // The checkpoint is on the save timeline, named for the mod.
        let entries = crate::timeline::entries(&w.data);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label(), "Before installing Palm Menu");
        assert_eq!(entries[0].kind, saves::Kind::BeforeMod);
    }

    #[test]
    fn a_different_file_of_the_same_name_is_kept_beside_and_comes_back_on_remove() {
        let w = World::new("trial-aside");
        std::fs::write(w.mods.join("Palm.asi"), b"the player's own").unwrap();
        std::fs::write(w.mods.join("Palm.asi.before-install"), b"an older kept copy").unwrap();
        std::fs::write(w.mods.join("shared.ini"), b"same").unwrap();
        let dll = dll();
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll), ("shared.ini", b"same")]);
        let done = install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        assert_eq!(done.kept_aside, ["Palm.asi.before-install2"]);
        assert_eq!(w.read("Palm.asi").unwrap(), dll);
        assert_eq!(w.read("Palm.asi.before-install2").unwrap(), b"the player's own");
        assert_eq!(w.read("Palm.asi.before-install").unwrap(), b"an older kept copy");
        // The same data file was there: left, and not this mod's.
        let mut s = w.state();
        assert_eq!(s.mods[0].files, ["Palm.asi"]);
        assert_eq!(s.mods[0].replaced, [("Palm.asi".to_owned(), "Palm.asi.before-install2".to_owned())]);

        let to = remove(&w.file, &w.mods, &w.root, &mut s, 0, "20261202-090000").unwrap().unwrap();
        assert_eq!(to, w.root.join(REMOVED).join("20261202-090000-Palm_Menu"));
        assert_eq!(std::fs::read(to.join("Palm.asi")).unwrap(), dll);
        assert_eq!(w.read("Palm.asi").unwrap(), b"the player's own");
        assert_eq!(w.read("shared.ini").unwrap(), b"same");
        assert!(w.read("Palm.asi.before-install2").is_none());
        assert!(s.mods.is_empty() && !w.file.exists());
    }

    #[test]
    fn crash_then_off_then_on_again_or_saves_back_or_remove() {
        let w = World::new("trial-crash");
        let dll = dll();
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll), ("Palm/data.bin", b"data")]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        // The game writes a save with the mod on, then crashes.
        std::fs::write(w.data.join(TITLE).join("saves").join("slot0.sav"), b"after the mod").unwrap();
        let mut s = w.state();
        let on: Vec<bool> = s.mods.iter().map(|r| presence(&w.mods, r) == Presence::On).collect();
        let after = s.after_run(&on, RunEnd::Crashed);
        assert_eq!(after.suspect, Some(0));
        // "Turn off": the notes first, then the rename.
        s.turn_off_suspect(0);
        save(&w.file, &s).unwrap();
        set_on(&w.mods, &s.mods[0], false).unwrap();
        assert_eq!(presence(&w.mods, &s.mods[0]), Presence::Off);
        assert_eq!(w.read("Palm.asi.off").unwrap(), dll);
        assert!(w.read("Palm.asi").is_none());
        // Its data stays where it is.
        assert_eq!(w.read("Palm/data.bin").unwrap(), b"data");
        // Off: the mod manager sees it as a mod turned off, lossless.
        let seen = modman::scan(&w.root);
        assert_eq!((seen[0].display.as_str(), seen[0].enabled), ("Palm.asi", false));

        // "Put my saves back from before it": through the timeline's restore.
        let (title, backup) = s.mods[0].checkpoint[0].clone();
        let entry = crate::timeline::entries(&w.data).into_iter().find(|e| e.title == title && e.name == backup).unwrap();
        let restored = crate::timeline::restore(&entry, &w.data, "20261201-120000", saves::KEEP).unwrap();
        assert_eq!(w.save_now(), b"before the mod");
        // What it replaced is itself on the timeline.
        assert!(restored.kept.is_some());

        // "Turn it on again": the trial starts over.
        s.turned_on_again(0);
        save(&w.file, &s).unwrap();
        set_on(&w.mods, &s.mods[0], true).unwrap();
        assert_eq!(presence(&w.mods, &s.mods[0]), Presence::On);
        assert_eq!(w.state().mods[0].clean, 0);

        // It crashes again; this time "Remove it", from off.
        let after = s.after_run(&[true], RunEnd::Crashed);
        assert_eq!(after.suspect, Some(0));
        s.turn_off_suspect(0);
        save(&w.file, &s).unwrap();
        set_on(&w.mods, &s.mods[0], false).unwrap();
        let to = remove(&w.file, &w.mods, &w.root, &mut s, 0, "20261203-090000").unwrap().unwrap();
        assert_eq!(std::fs::read(to.join("Palm.asi.off")).unwrap(), dll);
        assert_eq!(std::fs::read(to.join("Palm").join("data.bin")).unwrap(), b"data");
        // Nothing of it is left in mods\, not even its folder.
        assert_eq!(std::fs::read_dir(&w.mods).unwrap().count(), 0);
        assert!(!w.file.exists());
    }

    #[test]
    fn two_clean_runs_end_the_trial_and_the_mod_stays_installed() {
        let w = World::new("trial-clean");
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        let mut s = w.state();
        for run in 0..2 {
            let on: Vec<bool> = s.mods.iter().map(|r| presence(&w.mods, r) == Presence::On).collect();
            let after = s.after_run(&on, RunEnd::Clean(900));
            save(&w.file, &s).unwrap();
            assert_eq!(after.ended.len(), run, "run {run}");
        }
        let s = w.state();
        assert_eq!((s.mods[0].stage, s.mods[0].clean), (Stage::Kept, 2));
        assert_eq!(presence(&w.mods, &s.mods[0]), Presence::On);
    }

    #[test]
    fn an_update_moves_the_old_version_away_and_goes_on_trial_again() {
        let w = World::new("trial-update");
        std::fs::write(w.mods.join("Palm.asi"), b"the player's own").unwrap();
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", b"version one"), ("old-only.ini", b"1")]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        let mut s = w.state();
        s.mods[0].stage = Stage::Kept;
        s.mods[0].clean = 2;
        save(&w.file, &s).unwrap();
        // Off when the update comes: the new version goes in on.
        set_on(&w.mods, &s.mods[0], false).unwrap();

        let p2 = w.prepared("maker/Palm-Menu", "v2", &[("Palm.asi", b"version two"), ("new-only.ini", b"2")]);
        let done = install(&w.req("Palm Menu", "20261205-100000"), &p2).unwrap();
        assert!(done.kept_aside.is_empty());
        assert_eq!(w.read("Palm.asi").unwrap(), b"version two");
        assert!(w.read("Palm.asi.off").is_none() && w.read("old-only.ini").is_none());
        let old = w.root.join(REMOVED).join("20261205-100000-Palm_Menu");
        assert_eq!(std::fs::read(old.join("Palm.asi.off")).unwrap(), b"version one");
        assert_eq!(std::fs::read(old.join("old-only.ini")).unwrap(), b"1");
        let s = w.state();
        assert_eq!(s.mods.len(), 1);
        let r = &s.mods[0];
        assert_eq!((r.tag.as_str(), r.stage, r.clean), ("v2", Stage::Trial, 0));
        assert_eq!(r.files, ["Palm.asi", "new-only.ini"]);
        // What version one had replaced is still kept, and comes back on Remove.
        assert_eq!(r.replaced, [("Palm.asi".to_owned(), "Palm.asi.before-install".to_owned())]);
        assert_eq!(r.checkpoint[0].1, "20261205-100000");
        let mut s = s;
        remove(&w.file, &w.mods, &w.root, &mut s, 0, "20261206-100000").unwrap();
        assert_eq!(w.read("Palm.asi").unwrap(), b"the player's own");
    }

    #[test]
    fn an_update_that_fails_puts_the_version_you_had_back() {
        for off in [false, true] {
            let w = World::new(if off { "trial-update-fail-off" } else { "trial-update-fail" });
            std::fs::write(w.mods.join("Palm.asi"), b"the player's own").unwrap();
            let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", b"version one"), ("data/old.ini", b"1")]);
            install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
            let mut other = w.prepared("maker/Other", "v1", &[("Other.asi", b"other")]);
            other.repo_id = 8;
            install(&w.req("Other", "20261201-110000"), &other).unwrap();
            let before = w.state();
            if off {
                set_on(&w.mods, &before.mods[0], false).unwrap();
            }
            // The second file's copy is gone when the install comes to it.
            let p2 = w.prepared("maker/Palm-Menu", "v2", &[("Palm.asi", b"version two"), ("new.ini", b"2")]);
            std::fs::remove_file(&p2.files[1].from).unwrap();
            let e = install(&w.req("Palm Menu", "20261205-100000"), &p2).unwrap_err();
            assert!(e.contains("Nothing was installed") && e.contains("The version you had is back in place"), "{e}");
            let (there, not) = if off { ("Palm.asi.off", "Palm.asi") } else { ("Palm.asi", "Palm.asi.off") };
            assert_eq!(w.read(there).unwrap(), b"version one");
            assert!(w.read(not).is_none() && w.read("new.ini").is_none());
            assert_eq!(w.read("data/old.ini").unwrap(), b"1");
            assert_eq!(w.read("Palm.asi.before-install").unwrap(), b"the player's own");
            // Its record too, where it was, with what it had set aside.
            let after = w.state();
            assert_eq!(after.mods.len(), 2);
            assert_eq!((after.mods[0].tag.as_str(), after.mods[0].name.as_str()), ("v1", "Palm Menu"));
            assert_eq!((&after.mods[0].files, &after.mods[0].replaced), (&before.mods[0].files, &before.mods[0].replaced));
            let mut s = after;
            remove(&w.file, &w.mods, &w.root, &mut s, 0, "20261206-100000").unwrap();
            assert_eq!(w.read("Palm.asi").unwrap(), b"the player's own");
        }
    }

    #[test]
    fn an_install_that_fails_takes_out_what_it_copied() {
        let w = World::new("trial-fail");
        std::fs::write(w.mods.join("Palm.asi"), b"the player's own").unwrap();
        let mut p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll()), ("b.ini", b"b")]);
        // The second file's quarantine copy is gone when the install comes to it.
        std::fs::remove_file(&p.files[1].from).unwrap();
        let e = install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap_err();
        assert!(e.contains("b.ini could not be copied") && e.contains("Nothing was installed"), "{e}");
        assert_eq!(w.read("Palm.asi").unwrap(), b"the player's own");
        assert!(w.read("Palm.asi.before-install").is_none() && w.read("b.ini").is_none() && w.read("b.ini.part").is_none());
        assert!(w.state().mods.is_empty());
        // What had been copied is kept, not deleted.
        assert!(w.root.join(REMOVED).join("20261201-100000-Palm_Menu").join("Palm.asi").is_file());

        // Names that cannot be installed are refused before anything is touched.
        for bad in ["../x.asi", "Palm.asi.off", "x.asi.before-install", "C:/x.asi", ""] {
            p.files = vec![PreparedFile { rel: bad.into(), size: 1, from: w.root.join("nowhere"), facts: None }];
            assert!(install(&w.req("Palm Menu", "20261201-100001"), &p).is_err(), "{bad}");
        }
        p.files = vec![PreparedFile { rel: "notes.txt".into(), size: 1, from: w.root.join("nowhere"), facts: None }];
        assert_eq!(install(&w.req("Palm Menu", "20261201-100002"), &p).unwrap_err(), "There is nothing in the download the game could load.");
        // Notes that cannot be written: nothing goes in.
        std::fs::create_dir_all(w.file.with_file_name("mod-trial.ini.new")).unwrap();
        let p = w.prepared("maker/Other", "v1", &[("Other.asi", b"x")]);
        let e = install(&w.req("Other", "20261201-100003"), &p).unwrap_err();
        assert!(e.contains("could not be written") && e.contains("nothing was installed"), "{e}");
        assert!(w.read("Other.asi").is_none());
    }

    /// The launcher killed at every step of an install: the notes at that
    /// step and the files as far as they got; then its next start.
    #[test]
    fn a_launcher_killed_at_any_step_of_an_install_undoes_it_at_its_next_start() {
        let dll = dll();
        for step in 0..=5 {
            let w = World::new(&format!("trial-kill-{step}"));
            std::fs::write(w.mods.join("Palm.asi"), b"the player's own").unwrap();
            let mut r = record("Palm-Menu", &["Palm.asi", "Palm/data.bin"]);
            r.stage = Stage::Installing;
            r.replaced = vec![("Palm.asi".into(), "Palm.asi.before-install".into())];
            // 0: the notes are written, nothing moved yet.
            save(&w.file, &State { mods: vec![r] }).unwrap();
            if step >= 1 {
                std::fs::rename(w.mods.join("Palm.asi"), w.mods.join("Palm.asi.before-install")).unwrap();
            }
            if step >= 2 {
                std::fs::write(w.mods.join("Palm.asi.part"), &dll[..10]).unwrap();
            }
            if step >= 3 {
                std::fs::remove_file(w.mods.join("Palm.asi.part")).unwrap();
                std::fs::write(w.mods.join("Palm.asi"), &dll).unwrap();
            }
            if step >= 4 {
                std::fs::create_dir_all(w.mods.join("Palm")).unwrap();
                std::fs::write(w.mods.join("Palm").join("data.bin.part"), b"da").unwrap();
            }
            if step >= 5 {
                std::fs::rename(w.mods.join("Palm").join("data.bin.part"), w.mods.join("Palm").join("data.bin")).unwrap();
            }
            let start = at_start(&w.file, &w.mods, &w.root, "20261201-110000", false);
            assert!(start.blocked.is_none(), "step {step}");
            assert_eq!(start.notes.len(), 1, "step {step}: {:?}", start.notes);
            assert!(start.notes[0].starts_with("The install of Palm-Menu was cut short."), "step {step}");
            assert!(start.state.mods.is_empty() && !w.file.exists(), "step {step}");
            // The player's own file is back under its name, and nothing else is left.
            assert_eq!(w.read("Palm.asi").unwrap(), b"the player's own", "step {step}");
            let left: Vec<String> = std::fs::read_dir(&w.mods).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert_eq!(left, ["Palm.asi"], "step {step}");
            // What the install had put in is kept, not deleted.
            let kept = w.root.join(REMOVED).join("20261201-110000-Palm-Menu");
            assert_eq!(kept.join("Palm.asi").is_file(), step >= 3, "step {step}");
            assert_eq!(kept.join("Palm").join("data.bin").is_file(), step >= 5, "step {step}");
            // A second start finds nothing to do.
            let again = at_start(&w.file, &w.mods, &w.root, "20261201-110001", false);
            assert!(again.notes.is_empty() && again.state.mods.is_empty(), "step {step}");
        }
    }

    #[test]
    fn a_launcher_killed_while_turning_a_mod_off_finishes_at_its_next_start() {
        let w = World::new("trial-kill-off");
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        let mut s = w.state();
        assert_eq!(s.after_run(&[true], RunEnd::Crashed).suspect, Some(0));
        s.turn_off_suspect(0);
        // Killed after the notes were written, before the rename.
        save(&w.file, &s).unwrap();
        let start = at_start(&w.file, &w.mods, &w.root, "20261201-110000", false);
        assert_eq!(start.notes, ["Palm Menu was turned off: the game crashed with it on, just before the launcher closed."]);
        assert_eq!(presence(&w.mods, &start.state.mods[0]), Presence::Off);
        assert_eq!(start.state.waiting(), Some(0));
        // Killed after the rename: the next start has nothing to do but show the notice.
        let again = at_start(&w.file, &w.mods, &w.root, "20261201-110001", false);
        assert!(again.notes.is_empty());
        assert_eq!(again.state.waiting(), Some(0));
        // Killed before the notes were written: the mod is still on trial and on; nothing is lost.
        let w2 = World::new("trial-kill-before");
        let p = w2.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        install(&w2.req("Palm Menu", "20261201-100000"), &p).unwrap();
        let start = at_start(&w2.file, &w2.mods, &w2.root, "20261201-110000", false);
        assert!(start.notes.is_empty());
        assert_eq!((start.state.mods[0].stage, presence(&w2.mods, &start.state.mods[0])), (Stage::Trial, Presence::On));
    }

    #[test]
    fn a_hunt_going_owns_the_mods_folder() {
        let w = World::new("trial-hunt");
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        let mut s = w.state();
        let after = s.after_run(&[true], RunEnd::Crashed);
        // The player answered the offer: Turn off (the file waits for the start).
        s.turn_off_suspect(after.suspect.unwrap());
        save(&w.file, &s).unwrap();
        // The hunt's notes are there and its round has the mod on: the start leaves it.
        let start = at_start(&w.file, &w.mods, &w.root, "20261201-110000", true);
        assert!(start.notes.is_empty());
        assert_eq!(presence(&w.mods, &start.state.mods[0]), Presence::On);
        // A round of the hunt turns the trial mod off and on by its name, as any mod.
        let dirs = vec![w.mods.clone()];
        crate::hunt::turn_off(&dirs, "Palm.asi").unwrap();
        assert_eq!(presence(&w.mods, &start.state.mods[0]), Presence::Off);
        assert_eq!(crate::hunt::on_now(&dirs), Vec::<String>::new());
        // The trial's own switch turns the same file back on.
        set_on(&w.mods, &start.state.mods[0], true).unwrap();
        assert_eq!(crate::hunt::on_now(&dirs), ["Palm.asi"]);
        // Once the hunt is over, the start finishes what the crash asked for.
        let start = at_start(&w.file, &w.mods, &w.root, "20261201-120000", false);
        assert_eq!(start.notes.len(), 1);
        assert_eq!(presence(&w.mods, &start.state.mods[0]), Presence::Off);
    }

    #[test]
    fn a_mod_whose_files_are_gone_is_gone_and_can_be_forgotten() {
        let w = World::new("trial-gone");
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        std::fs::remove_file(w.mods.join("Palm.asi")).unwrap();
        let mut s = w.state();
        assert_eq!(presence(&w.mods, &s.mods[0]), Presence::Gone);
        // Nothing to turn on or off; a crash is not put down to it.
        set_on(&w.mods, &s.mods[0], false).unwrap();
        assert_eq!(s.after_run(&[false], RunEnd::Crashed), After::default());
        assert_eq!(remove(&w.file, &w.mods, &w.root, &mut s, 0, "20261202-090000").unwrap(), None);
        assert!(s.mods.is_empty() && !w.root.join(REMOVED).exists());
    }

    #[test]
    fn with_no_saves_yet_the_install_still_goes_in_and_says_so() {
        let w = World::new("trial-nosaves");
        std::fs::remove_dir_all(&w.data).unwrap();
        let p = w.prepared("maker/Palm-Menu", "v1", &[("Palm.asi", &dll())]);
        let done = install(&w.req("Palm Menu", "20261201-100000"), &p).unwrap();
        assert_eq!(done.checkpoint, "No saves yet: nothing to keep.");
        assert!(w.state().mods[0].checkpoint.is_empty());
    }

    #[test]
    fn the_record_is_trimmed_of_the_oldest_kept_mods_only() {
        let mut s = State::default();
        for i in 0..KEPT + 3 {
            let mut r = record(&format!("m{i}"), &["x.asi"]);
            r.stage = if i < 2 { Stage::Trial } else { Stage::Kept };
            s.mods.push(r);
        }
        s.trim();
        assert_eq!(s.mods.len(), KEPT);
        assert_eq!((s.mods[0].name.as_str(), s.mods[1].name.as_str(), s.mods[2].name.as_str()), ("m0", "m1", "m5"));
    }
}
