//! Finding the mod that crashes the game: a hunt by halves. Each round
//! starts the game once with half of the suspects on (with what they need)
//! and the player's other mods off. A crash keeps the half that was on as
//! the suspects; a run that went well (the player says so: quitting early
//! proves nothing) tries the other half. When both halves run well, it
//! takes mods together; when one mod is left, that is the one.
//!
//! The hunt itself ([`Hunt`]) is pure: planning a round, splitting the
//! suspects without parting a mod from what it needs, and the steps on a
//! crash, a clean end and the player's answer. The disk side is small: a
//! round turns mods off with `modman::set_enabled` and puts them back after
//! it, and the hunt's notes ([`FILE`], beside `launcher.ini`) are written
//! before any rename, so a launcher (or a PC) that dies mid-round puts the
//! mods back at its next start. No mod file is deleted or written over,
//! and nothing runs while the game does.

use std::path::{Path, PathBuf};

use crate::autopilot::{self, Cause};
use crate::modman::{self, ModEntry};
use crate::ready::Fetch;
use crate::vetted::{self, Needs, Source};

/// The hunt's notes, beside `launcher.ini`.
pub const FILE: &str = "mod-hunt.ini";

/// The notes' format: another is not read (it is kept aside as damaged).
const VERSION: &str = "1";

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn has(list: &[String], name: &str) -> bool {
    list.iter().any(|n| same(n, name))
}

/// Which half of the suspects a round tries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    First,
    Second,
}

/// Where the hunt is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The next round tries this half.
    Ready(Half),
    /// The game was started for this half's round.
    Running(Half),
    /// It closed without a crash: did it run long enough to tell?
    Asking(Half),
    /// One mod left: this one.
    Found(String),
    /// Each half ran well on its own: it takes two or more mods together.
    TakesTwo,
}

/// How a round's game ended ([`outcome`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Crashed,
    /// It closed (or was stopped) without a crash.
    Clean,
    /// It did not get as far as the mods: a start that failed, or was
    /// called off. The round is to be played again.
    NotRun,
}

/// The player's answer after a clean end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    RanFine,
    /// "I quit before it crashed": the same half again.
    QuitEarly,
}

/// A hunt: the mods it began with, the suspects left, and its step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunt {
    /// The mods that were on when it began (their names when on), in the
    /// order the Mods card lists them: what every round puts back.
    pub mine: Vec<String>,
    /// What needs what among them: (a mod, a mod it needs).
    pub needs: Vec<(String, String)>,
    /// The mods one of which crashes the game, as far as the rounds tell.
    pub suspects: Vec<String>,
    /// The round to play, or being played, from 1.
    pub round: u32,
    pub step: Step,
}

/// Whether `from` needs `to`, near or far.
fn reaches(needs: &[(String, String)], from: &str, to: &str) -> bool {
    let mut seen: Vec<String> = vec![from.to_owned()];
    let mut i = 0;
    while i < seen.len() {
        let x = seen[i].clone();
        for (a, b) in needs {
            if same(a, &x) {
                if same(b, to) {
                    return true;
                }
                if !has(&seen, b) {
                    seen.push(b.clone());
                }
            }
        }
        i += 1;
    }
    false
}

impl Hunt {
    /// A hunt among the mods `on`, with what needs what among them; none
    /// with fewer than two mods. A need on a mod that is not on, or one
    /// that would close a circle, is left out.
    pub fn new(on: &[String], needs: &[(String, String)]) -> Option<Hunt> {
        let mut mine: Vec<String> = Vec::new();
        for n in on {
            if !has(&mine, n) {
                mine.push(n.clone());
            }
        }
        if mine.len() < 2 {
            return None;
        }
        let named = |n: &str| mine.iter().find(|m| same(m, n)).cloned();
        let mut kept: Vec<(String, String)> = Vec::new();
        for (a, b) in needs {
            let (Some(a), Some(b)) = (named(a), named(b)) else {
                continue;
            };
            if same(&a, &b) || kept.iter().any(|(x, y)| same(x, &a) && same(y, &b)) || reaches(&kept, &b, &a) {
                continue;
            }
            kept.push((a, b));
        }
        Some(Hunt {
            suspects: mine.clone(),
            mine,
            needs: kept,
            round: 1,
            step: Step::Ready(Half::First),
        })
    }

    /// `set` and every mod it needs, near or far, in `mine`'s order.
    pub fn with_needs(&self, set: &[String]) -> Vec<String> {
        let mut all: Vec<String> = set.to_vec();
        let mut i = 0;
        while i < all.len() {
            let x = all[i].clone();
            for (a, b) in &self.needs {
                if same(a, &x) && !has(&all, b) {
                    all.push(b.clone());
                }
            }
            i += 1;
        }
        self.mine.iter().filter(|m| has(&all, m)).cloned().collect()
    }

    /// The suspects in two halves, as even as they go without parting a mod
    /// from what it needs: mods tied by a need stay in one half when there
    /// are mods apart from them; else the first half holds what the second
    /// needs. Both in `mine`'s order; neither empty while two or more are
    /// left.
    pub fn halves(&self) -> (Vec<String>, Vec<String>) {
        let s = &self.suspects;
        // What each suspect needs among the suspects.
        let req: Vec<Vec<String>> = s
            .iter()
            .map(|x| {
                self.with_needs(std::slice::from_ref(x))
                    .into_iter()
                    .filter(|m| has(s, m) && !same(m, x))
                    .collect()
            })
            .collect();
        // Groups: suspects tied by a need, either way.
        let mut group: Vec<usize> = (0..s.len()).collect();
        for (i, needed) in req.iter().enumerate() {
            for n in needed {
                if let Some(j) = s.iter().position(|m| same(m, n)) {
                    let (keep, gone) = (group[i], group[j]);
                    for g in group.iter_mut() {
                        if *g == gone {
                            *g = keep;
                        }
                    }
                }
            }
        }
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut ids: Vec<usize> = Vec::new();
        for (i, m) in s.iter().enumerate() {
            match ids.iter().position(|&g| g == group[i]) {
                Some(k) => groups[k].push(m.clone()),
                None => {
                    ids.push(group[i]);
                    groups.push(vec![m.clone()]);
                }
            }
        }
        let (mut first, mut second): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        if groups.len() >= 2 {
            // Largest first, each to the smaller half (a stable sort keeps
            // the list's order between groups of one size).
            groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
            for g in groups {
                if first.len() <= second.len() {
                    first.extend(g);
                } else {
                    second.extend(g);
                }
            }
        } else {
            // One group: in an order where a mod comes after what it needs,
            // the first half is the front of it.
            let mut order: Vec<String> = Vec::new();
            while order.len() < s.len() {
                let next = s
                    .iter()
                    .enumerate()
                    .find(|(i, m)| !has(&order, m) && req[*i].iter().all(|n| has(&order, n)))
                    .map(|(_, m)| m.clone())
                    .or_else(|| s.iter().find(|m| !has(&order, m)).cloned());
                let Some(next) = next else { break };
                order.push(next);
            }
            let cut = s.len().div_ceil(2);
            first = order[..cut].to_vec();
            second = order[cut..].to_vec();
        }
        let ordered = |half: Vec<String>| -> Vec<String> {
            self.mine.iter().filter(|m| has(&half, m)).cloned().collect()
        };
        (ordered(first), ordered(second))
    }

    fn half(&self, h: Half) -> Vec<String> {
        let (first, second) = self.halves();
        match h {
            Half::First => first,
            Half::Second => second,
        }
    }

    /// The suspects a round of `h` has on: its half, and the suspects that
    /// half needs.
    pub fn tried(&self, h: Half) -> Vec<String> {
        self.with_needs(&self.half(h))
            .into_iter()
            .filter(|m| has(&self.suspects, m))
            .collect()
    }

    /// The mods a round of `h` has on: its half and what that needs.
    pub fn on_in(&self, h: Half) -> Vec<String> {
        self.with_needs(&self.half(h))
    }

    /// The mods a round of `h` turns off for its start.
    pub fn off_in(&self, h: Half) -> Vec<String> {
        let on = self.on_in(h);
        self.mine.iter().filter(|m| !has(&on, m)).cloned().collect()
    }

    /// Whether a round of `h` tells anything: some suspect is off in it.
    fn tells(&self, h: Half) -> bool {
        self.tried(h).len() < self.suspects.len()
    }

    /// The half the hunt's step is about, if any.
    pub fn current(&self) -> Option<Half> {
        match self.step {
            Step::Ready(h) | Step::Running(h) | Step::Asking(h) => Some(h),
            Step::Found(_) | Step::TakesTwo => None,
        }
    }

    pub fn done(&self) -> bool {
        matches!(self.step, Step::Found(_) | Step::TakesTwo)
    }

    /// The round starts: true when one was due.
    pub fn start(&mut self) -> bool {
        match self.step {
            Step::Ready(h) => {
                self.step = Step::Running(h);
                true
            }
            _ => false,
        }
    }

    /// The round's game ended.
    pub fn ended(&mut self, outcome: Outcome) {
        let Step::Running(h) = self.step else {
            return;
        };
        match outcome {
            Outcome::Crashed => {
                let tried = self.tried(h);
                self.narrow(tried);
            }
            Outcome::Clean => self.step = Step::Asking(h),
            Outcome::NotRun => self.step = Step::Ready(h),
        }
    }

    /// The player's answer after a clean end.
    pub fn answer(&mut self, answer: Answer) {
        let Step::Asking(h) = self.step else {
            return;
        };
        match (answer, h) {
            (Answer::QuitEarly, _) => self.step = Step::Ready(h),
            (Answer::RanFine, Half::First) if self.tells(Half::Second) => {
                self.round += 1;
                self.step = Step::Ready(Half::Second);
            }
            // The other half cannot start without this one: having run
            // well, this one is cleared, and the rest are the suspects.
            (Answer::RanFine, Half::First) => {
                let rest = self.half(Half::Second);
                self.narrow(rest);
            }
            (Answer::RanFine, Half::Second) => self.step = Step::TakesTwo,
        }
    }

    fn narrow(&mut self, to: Vec<String>) {
        if to.is_empty() {
            self.step = Step::TakesTwo;
            return;
        }
        self.suspects = to;
        if let [one] = self.suspects.as_slice() {
            self.step = Step::Found(one.clone());
        } else {
            self.round += 1;
            self.step = Step::Ready(Half::First);
        }
    }
}

/// How a round's run ended, read the way Autopilot reads a run
/// (`autopilot::read`): an end it puts down to a crash is a crash. A start
/// that stopped before any mod loaded (a DLL Windows could not find,
/// larp's own stop at its start) tells nothing.
pub fn outcome(code: Option<i32>, stopped: bool, lines: &[String]) -> Outcome {
    if code == Some(0) || stopped {
        return Outcome::Clean;
    }
    let reading = autopilot::read(&autopilot::Ended {
        code,
        stopped,
        lines,
        seconds: 0,
        latest: None,
        previous: None,
        versions: None,
        clean: "",
        fixes: &[],
    });
    match reading.map(|r| r.cause) {
        Some(Cause::MissingFile | Cause::StartFailed) => Outcome::NotRun,
        _ => Outcome::Crashed,
    }
}

/// What needs what among the mods that are on, from what the launcher
/// knows of the tested mods (`vetted::Needs`): GG Extras needs Kerosene,
/// and Kerosene's menu needs ViceHook, which it brings and imports.
pub fn needs_of(mods: &[ModEntry]) -> Vec<(String, String)> {
    let on: Vec<ModEntry> = mods.iter().filter(|m| m.enabled).cloned().collect();
    let names = |v: &vetted::Vetted| -> Vec<String> {
        crate::modlib::files_of(v, &on).into_iter().map(|m| m.display).collect()
    };
    let kerosene = |v: &vetted::Vetted| v.source == Source::Fetch(Fetch::Kerosene);
    let vicehook: Vec<String> = modman::find(&on, modman::VICEHOOK)
        .map(|m| vec![m.display.clone()])
        .unwrap_or_default();
    let mut out: Vec<(String, String)> = Vec::new();
    for v in vetted::VETTED {
        let wanted: Vec<String> = match v.needs {
            Needs::Nothing if kerosene(v) => vicehook.clone(),
            Needs::Nothing => Vec::new(),
            Needs::ViceHook => vicehook.clone(),
            Needs::Kerosene => vetted::VETTED.iter().filter(|k| kerosene(k)).flat_map(names).collect(),
        };
        for f in names(v) {
            for w in &wanted {
                if !same(&f, w) {
                    out.push((f.clone(), w.clone()));
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------ the notes ---

/// A file a round turned off: its folder (its place in the mods folders'
/// list, `modman::mod_dirs`) and its name when on. Kept by place, not by
/// path, so the notes hold no folder of the player's.
pub type Renamed = (usize, String);

/// The hunt as its notes keep it, with the files a round turned off that
/// are not back on yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub hunt: Hunt,
    pub renamed: Vec<Renamed>,
}

fn step_key(step: &Step) -> String {
    let half = |h: Half| match h {
        Half::First => "first",
        Half::Second => "second",
    };
    match step {
        Step::Ready(h) => format!("ready-{}", half(*h)),
        Step::Running(h) => format!("running-{}", half(*h)),
        Step::Asking(h) => format!("asking-{}", half(*h)),
        Step::Found(name) => format!("found:{name}"),
        Step::TakesTwo => "takes-two".into(),
    }
}

fn parse_step(value: &str) -> Option<Step> {
    if let Some(name) = value.strip_prefix("found:") {
        return mod_name(name).map(Step::Found);
    }
    if value == "takes-two" {
        return Some(Step::TakesTwo);
    }
    let (kind, half) = value.split_once('-')?;
    let half = match half {
        "first" => Half::First,
        "second" => Half::Second,
        _ => return None,
    };
    match kind {
        "ready" => Some(Step::Ready(half)),
        "running" => Some(Step::Running(half)),
        "asking" => Some(Step::Asking(half)),
        _ => None,
    }
}

/// A mod's name when on, as the notes may hold it: a `.dll` or `.asi`
/// file name, nothing of a folder.
fn mod_name(value: &str) -> Option<String> {
    let ok = !value.is_empty()
        && !value.contains(['/', '\\', ':', '>'])
        && modman::classify(value).is_some_and(|(name, on)| on && name == value);
    ok.then(|| value.to_owned())
}

impl Saved {
    pub fn to_text(&self) -> String {
        let h = &self.hunt;
        let mut text = String::from(
            "# The launcher's mod hunt (\"Find the mod that crashes\"). At its next start the\n\
             # launcher turns the mods under renamed= back on. Not to be edited.\n",
        );
        text.push_str(&format!("version={VERSION}\nround={}\nstep={}\n", h.round, step_key(&h.step)));
        for m in &h.mine {
            text.push_str(&format!("mine={m}\n"));
        }
        for (a, b) in &h.needs {
            text.push_str(&format!("need={a}>{b}\n"));
        }
        for s in &h.suspects {
            text.push_str(&format!("suspect={s}\n"));
        }
        for (folder, name) in &self.renamed {
            text.push_str(&format!("renamed={folder}:{name}\n"));
        }
        text
    }

    /// The notes back, strictly: anything this launcher would not have
    /// written makes them damaged (`Err`, why), and nothing is renamed by
    /// them. `folders`: how many mods folders there are.
    pub fn parse(text: &str, folders: usize) -> Result<Saved, String> {
        let (mut version, mut round, mut step) = (None::<String>, None::<u32>, None::<Step>);
        let (mut mine, mut needs, mut suspects, mut renamed) =
            (Vec::<String>::new(), Vec::<(String, String)>::new(), Vec::<String>::new(), Vec::<Renamed>::new());
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = |what: &str| format!("line {}: {what}", i + 1);
            let Some((key, value)) = line.split_once('=') else {
                return Err(bad("not a key=value line"));
            };
            let (key, value) = (key.trim(), value.trim());
            let twice = match key {
                "version" => version.is_some(),
                "round" => round.is_some(),
                "step" => step.is_some(),
                _ => false,
            };
            if twice {
                return Err(bad(&format!("{key} twice")));
            }
            match key {
                "version" => version = Some(value.to_owned()),
                "round" => {
                    round = Some(value.parse::<u32>().ok().filter(|r| *r >= 1).ok_or_else(|| bad("the round is not a number from 1"))?);
                }
                "step" => step = Some(parse_step(value).ok_or_else(|| bad("the step is not one the launcher writes"))?),
                "mine" | "suspect" => {
                    let name = mod_name(value).ok_or_else(|| bad("not a mod's file name"))?;
                    let list = if key == "mine" { &mut mine } else { &mut suspects };
                    if has(list, &name) {
                        return Err(bad("a mod listed twice"));
                    }
                    list.push(name);
                }
                "need" => {
                    let (a, b) = value.split_once('>').ok_or_else(|| bad("a need without >"))?;
                    let (Some(a), Some(b)) = (mod_name(a.trim()), mod_name(b.trim())) else {
                        return Err(bad("not a mod's file name"));
                    };
                    needs.push((a, b));
                }
                "renamed" => {
                    let (folder, name) = value.split_once(':').ok_or_else(|| bad("a renamed file without its folder"))?;
                    let folder = folder.parse::<usize>().ok().filter(|f| *f < folders).ok_or_else(|| bad("a folder number the launcher does not have"))?;
                    let name = mod_name(name).ok_or_else(|| bad("not a mod's file name"))?;
                    renamed.push((folder, name));
                }
                _ => return Err(bad(&format!("unknown key {key}"))),
            }
        }
        if version.as_deref() != Some(VERSION) {
            return Err(format!("not version {VERSION} of the notes"));
        }
        let (Some(round), Some(step)) = (round, step) else {
            return Err("no round or step".into());
        };
        if mine.len() < 2 || suspects.is_empty() {
            return Err("fewer than two mods, or no suspect".into());
        }
        if let Some(s) = suspects.iter().find(|s| !has(&mine, s)) {
            return Err(format!("suspect {s} is not one of the mods"));
        }
        if let Step::Found(name) = &step
            && !has(&mine, name)
        {
            return Err(format!("found {name} is not one of the mods"));
        }
        if let Some((a, b)) = needs.iter().find(|(a, b)| !has(&mine, a) || !has(&mine, b) || same(a, b)) {
            return Err(format!("need {a}>{b} is not between two of the mods"));
        }
        if needs.iter().any(|(a, b)| reaches(&needs, b, a)) {
            return Err("the needs go round in a circle".into());
        }
        if let Some((_, name)) = renamed.iter().find(|(_, n)| !has(&mine, n)) {
            return Err(format!("renamed {name} is not one of the mods"));
        }
        Ok(Saved {
            hunt: Hunt { mine, needs, suspects, round, step },
            renamed,
        })
    }
}

/// The notes' place: beside `launcher.ini`.
pub fn notes(root: &Path) -> PathBuf {
    root.join(FILE)
}

pub fn save(file: &Path, saved: &Saved) -> std::io::Result<()> {
    crate::config::write_replacing(file, saved.to_text())
}

/// What the notes held when read.
#[derive(Debug)]
pub enum Loaded {
    Nothing,
    Saved(Saved),
    /// Not as this launcher writes them: kept aside (where, or why not),
    /// and nothing renamed by them.
    Damaged { why: String, kept: Result<PathBuf, String> },
    /// There, but not readable now (another program holds them).
    Unreadable(String),
}

pub fn load(file: &Path, folders: usize) -> Loaded {
    match crate::config::read_ini(file) {
        crate::config::IniRead::Missing => Loaded::Nothing,
        crate::config::IniRead::Unreadable(e) => Loaded::Unreadable(e.to_string()),
        crate::config::IniRead::Text(text) => match Saved::parse(&text, folders) {
            Ok(saved) => Loaded::Saved(saved),
            Err(why) => Loaded::Damaged { why, kept: set_aside(file) },
        },
    }
}

/// Damaged notes are kept, under a name of their own beside them
/// (`mod-hunt.ini.bad`, then `.bad2` and on), so they are not read again.
fn set_aside(file: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| FILE.into());
    for n in 1..100 {
        let aside = if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") };
        let to = file.with_file_name(aside);
        if std::fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        return std::fs::rename(file, &to).map(|()| to).map_err(|e| e.to_string());
    }
    Err("too many damaged copies beside it".into())
}

/// The hunt is over: its notes go.
fn clear(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// ------------------------------------------------------------- the disk ---

/// The mods on in `dirs` now, as the runtime would load them (each name
/// once).
pub fn on_now(dirs: &[PathBuf]) -> Vec<String> {
    modman::collect(&modman::listings(dirs))
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| m.display)
        .collect()
}

/// Every copy of `names` that is on, in every folder: a later folder's
/// copy would load in the place of one turned off.
fn copies_on(dirs: &[PathBuf], names: &[String]) -> Vec<(usize, ModEntry)> {
    let mut out = Vec::new();
    for (i, (dir, files)) in modman::listings(dirs).into_iter().enumerate() {
        for f in files {
            if let Some((display, true)) = modman::classify(&f)
                && has(names, &display)
            {
                out.push((i, ModEntry { display, path: dir.join(&f), enabled: true }));
            }
        }
    }
    out
}

fn same_set(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|n| has(b, n))
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Turns the files a round turned off back on. Returns the ones still off
/// (another program held them: they are tried again) and what went wrong,
/// in words. A file found on already is left as it is; one there both on
/// and off is left as it is too, and said (no copy is removed here); one
/// gone from its folder is said, and not looked for again.
pub fn put_back(dirs: &[PathBuf], renamed: &[Renamed]) -> (Vec<Renamed>, Vec<String>) {
    let (mut still, mut problems) = (Vec::new(), Vec::new());
    for (folder, name) in renamed {
        let Some(dir) = dirs.get(*folder) else {
            problems.push(format!("{name} was not put back: its folder is not known any more."));
            continue;
        };
        let (on, off) = (dir.join(name), dir.join(modman::disabled_name(name)));
        match (exists(&on), exists(&off)) {
            (true, false) => {}
            (false, true) => {
                let entry = ModEntry { display: name.clone(), path: off, enabled: false };
                if let Err(e) = modman::set_enabled(&entry, true) {
                    still.push((*folder, name.clone()));
                    problems.push(format!(
                        "{name} could not be turned back on ({e}): another program may be using it. \
                         The launcher tries again at its next start."
                    ));
                }
            }
            (true, true) => problems.push(format!(
                "{name} is in {} both on and off: the one that is on stays, and so does the .off copy.",
                dir.display()
            )),
            (false, false) => problems.push(format!("{name} is no longer in {}: it could not be put back.", dir.display())),
        }
    }
    (still, problems)
}

/// Starts the next round on the disk: the mods must be as the hunt found
/// them; the notes (the round, and each file it turns off) are written
/// before any rename; then those files are turned off. When one cannot be
/// (another program holds it, or a `.off` copy is in its way), the ones
/// already turned off go back on and the round does not start. Err: the
/// hunt as it is then (files that could not go back stay in its notes),
/// and why, in words.
pub fn begin_round(file: &Path, dirs: &[PathBuf], saved: &Saved) -> Result<Saved, (Box<Saved>, String)> {
    begin_round_with(file, dirs, saved, modman::set_enabled)
}

/// [`begin_round`], turning each file off with `switch`: the tests' way to
/// have one refused halfway.
fn begin_round_with(
    file: &Path,
    dirs: &[PathBuf],
    saved: &Saved,
    mut switch: impl FnMut(&ModEntry, bool) -> std::io::Result<PathBuf>,
) -> Result<Saved, (Box<Saved>, String)> {
    let mut idle = saved.clone();
    let Step::Ready(h) = idle.hunt.step else {
        return Err((Box::new(idle), "No round is due.".into()));
    };
    // Files an earlier round could not put back go first.
    if !idle.renamed.is_empty() {
        let (still, problems) = put_back(dirs, &idle.renamed);
        idle.renamed = still;
        let _ = save(file, &idle);
        if !idle.renamed.is_empty() {
            return Err((Box::new(idle), problems.join(" ")));
        }
    }
    if !same_set(&on_now(dirs), &idle.hunt.mine) {
        return Err((
            Box::new(idle),
            "Your mods changed since the hunt began, so it cannot go on: stop the hunt, and start it again if you like."
                .into(),
        ));
    }
    let off = copies_on(dirs, &idle.hunt.off_in(h));
    for (_, m) in &off {
        let to = m.path.with_file_name(modman::disabled_name(&m.display));
        if exists(&to) {
            return Err((
                Box::new(idle),
                format!(
                    "{} is in {} both on and off: remove the copy you do not want, then start the round again. No mod was turned off.",
                    m.display,
                    to.parent().map_or_else(String::new, |p| p.display().to_string())
                ),
            ));
        }
    }
    let mut running = idle.clone();
    running.hunt.start();
    running.renamed = off.iter().map(|(i, m)| (*i, m.display.clone())).collect();
    if let Err(e) = save(file, &running) {
        return Err((Box::new(idle), format!("The hunt's notes could not be written ({e}), so no mod was turned off.")));
    }
    for (n, (_, m)) in off.iter().enumerate() {
        if let Err(e) = switch(m, false) {
            let (still, problems) = put_back(dirs, &running.renamed[..n]);
            let mut back = idle.clone();
            back.renamed = still;
            let mut why = format!(
                "{} could not be turned off ({e}): another program may be using it. The round did not start.",
                m.path.display()
            );
            if back.renamed.is_empty() {
                why.push_str(" Every mod is as it was.");
            } else {
                why.push(' ');
                why.push_str(&problems.join(" "));
            }
            if let Err(e) = save(file, &back) {
                why.push_str(&format!(" The hunt's notes could not be written ({e})."));
            }
            return Err((Box::new(back), why));
        }
    }
    Ok(running)
}

/// A round's game ended: its mods go back on, the hunt takes the outcome,
/// and the notes say so. Returns the hunt as it is now, and what went
/// wrong putting the mods back (a file still off stays in the notes).
pub fn end_round(file: &Path, dirs: &[PathBuf], saved: &Saved, outcome: Outcome) -> (Saved, Vec<String>) {
    let (still, mut problems) = put_back(dirs, &saved.renamed);
    let mut next = Saved { hunt: saved.hunt.clone(), renamed: still };
    next.hunt.ended(outcome);
    if let Err(e) = save(file, &next) {
        problems.push(format!("The hunt's notes could not be written ({e})."));
    }
    (next, problems)
}

/// The player answered the question after a clean end.
pub fn answer(file: &Path, saved: &Saved, answer: Answer) -> (Saved, Option<String>) {
    let mut next = saved.clone();
    next.hunt.answer(answer);
    let problem = save(file, &next).err().map(|e| format!("The hunt's notes could not be written ({e})."));
    (next, problem)
}

/// The hunt is stopped, or over: every mod it turned off goes back on and
/// its notes go. Ok: what went wrong that leaves nothing to try again
/// (a file gone). Err: files still off (the notes keep them, and the next
/// start tries again), and what went wrong.
pub fn finish(file: &Path, dirs: &[PathBuf], saved: &Saved) -> Result<Vec<String>, (Box<Saved>, Vec<String>)> {
    let (still, mut problems) = put_back(dirs, &saved.renamed);
    if !still.is_empty() {
        let next = Saved { hunt: saved.hunt.clone(), renamed: still };
        if let Err(e) = save(file, &next) {
            problems.push(format!("The hunt's notes could not be written ({e})."));
        }
        return Err((Box::new(next), problems));
    }
    if let Err(e) = clear(file) {
        problems.push(format!("The hunt's notes ({}) could not be removed ({e}).", file.display()));
    }
    Ok(problems)
}

/// "Turn it off": every copy of `name` that is on goes off, or none does.
pub fn turn_off(dirs: &[PathBuf], name: &str) -> Result<(), String> {
    let copies = copies_on(dirs, &[name.to_owned()]);
    for (_, m) in &copies {
        let to = m.path.with_file_name(modman::disabled_name(&m.display));
        if exists(&to) {
            return Err(format!(
                "{} is in {} both on and off: remove the copy you do not want, then turn it off on the Mods card.",
                m.display,
                to.parent().map_or_else(String::new, |p| p.display().to_string())
            ));
        }
    }
    let mut done: Vec<Renamed> = Vec::new();
    for (i, m) in &copies {
        if let Err(e) = modman::set_enabled(m, false) {
            let (still, problems) = put_back(dirs, &done);
            let mut why = format!("{} could not be turned off ({e}): another program may be using it.", m.path.display());
            if !still.is_empty() {
                why.push(' ');
                why.push_str(&problems.join(" "));
            }
            return Err(why);
        }
        done.push((*i, m.display.clone()));
    }
    Ok(())
}

/// What the launcher's start found of a hunt.
#[derive(Debug)]
pub enum AtStart {
    Nothing,
    /// A hunt going. `restored`: a round the launcher did not see the end
    /// of was put back (it is to be played again); `problems`: what could
    /// not be.
    Going { saved: Saved, restored: bool, problems: Vec<String> },
    Damaged { why: String, kept: Result<PathBuf, String> },
    Unreadable(String),
}

/// At the launcher's start: the hunt's notes, and the mods of a round
/// that was cut short (the launcher or the PC died) put back first.
pub fn at_start(file: &Path, dirs: &[PathBuf]) -> AtStart {
    match load(file, dirs.len()) {
        Loaded::Nothing => AtStart::Nothing,
        Loaded::Unreadable(e) => AtStart::Unreadable(e),
        Loaded::Damaged { why, kept } => AtStart::Damaged { why, kept },
        Loaded::Saved(mut saved) => {
            let cut = matches!(saved.hunt.step, Step::Running(_));
            let restored = cut || !saved.renamed.is_empty();
            let mut problems = Vec::new();
            if restored {
                let (still, p) = put_back(dirs, &saved.renamed);
                saved.renamed = still;
                problems = p;
                if let Step::Running(h) = saved.hunt.step {
                    saved.hunt.step = Step::Ready(h);
                }
                if let Err(e) = save(file, &saved) {
                    problems.push(format!("The hunt's notes could not be written ({e})."));
                }
            }
            AtStart::Going { saved, restored, problems }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn need(a: &str, b: &str) -> (String, String) {
        (a.to_owned(), b.to_owned())
    }

    const VH: &str = "ViceHook.dll";
    const K: &str = "Kerosene.asi";
    const GG: &str = "GG-Extras.asi";
    const ACH: &str = "Achievements.dll";
    const NCC: &str = "nocrashcam.asi";

    /// The tested mods all on, as the Mods card lists them (by name).
    fn tested() -> Hunt {
        Hunt::new(&names(&[ACH, GG, K, NCC, VH]), &[need(GG, K), need(K, VH)]).unwrap()
    }

    /// Plays a hunt to its end: the game crashes when every mod of
    /// `culprits` is on, and the player says a clean run ran fine. Returns
    /// the end and the rounds played.
    fn play(mut hunt: Hunt, culprits: &[&str]) -> (Step, u32) {
        let mut starts = 0;
        while !hunt.done() {
            let h = hunt.current().unwrap();
            assert!(hunt.start(), "a round is due at {:?}", hunt.step);
            starts += 1;
            assert!(starts < 50, "the hunt goes on and on");
            let on = hunt.on_in(h);
            assert!(!hunt.off_in(h).is_empty(), "every round turns some mod off");
            let crashed = culprits.iter().all(|c| has(&on, c));
            hunt.ended(if crashed { Outcome::Crashed } else { Outcome::Clean });
            if !crashed {
                assert_eq!(hunt.step, Step::Asking(h));
                hunt.answer(Answer::RanFine);
            }
        }
        (hunt.step, starts)
    }

    #[test]
    fn a_hunt_needs_two_mods_and_keeps_the_needs_among_them() {
        assert_eq!(Hunt::new(&names(&[K]), &[]), None);
        assert_eq!(Hunt::new(&names(&[K, "kerosene.ASI"]), &[]), None, "one mod, in two cases");
        let h = Hunt::new(
            &names(&[GG, K, "Other.dll"]),
            // On a mod that is not on, on itself, twice, and one closing a circle.
            &[need(GG, K), need(K, VH), need(K, K), need("gg-extras.asi", "KEROSENE.asi"), need(K, GG)],
        )
        .unwrap();
        assert_eq!(h.mine, names(&[GG, K, "Other.dll"]));
        assert_eq!(h.needs, vec![need(GG, K)]);
        assert_eq!(h.suspects, h.mine);
        assert_eq!((h.round, h.step.clone()), (1, Step::Ready(Half::First)));
    }

    #[test]
    fn a_mod_stays_in_the_half_of_what_it_needs() {
        let h = tested();
        let (first, second) = h.halves();
        assert_eq!(first, names(&[GG, K, VH]));
        assert_eq!(second, names(&[ACH, NCC]));
        assert_eq!(h.on_in(Half::First), names(&[GG, K, VH]));
        assert_eq!(h.off_in(Half::First), names(&[ACH, NCC]));
        assert_eq!(h.on_in(Half::Second), names(&[ACH, NCC]));
        assert_eq!(h.off_in(Half::Second), names(&[GG, K, VH]));
    }

    #[test]
    fn mods_with_no_needs_split_evenly() {
        let four = Hunt::new(&names(&["a.dll", "b.dll", "c.dll", "d.dll"]), &[]).unwrap();
        assert_eq!(four.halves(), (names(&["a.dll", "c.dll"]), names(&["b.dll", "d.dll"])));
        let five = Hunt::new(&names(&["a.dll", "b.dll", "c.dll", "d.dll", "e.dll"]), &[]).unwrap();
        assert_eq!(five.halves(), (names(&["a.dll", "c.dll", "e.dll"]), names(&["b.dll", "d.dll"])));
        let two = Hunt::new(&names(&["a.dll", "b.dll"]), &[]).unwrap();
        assert_eq!(two.halves(), (names(&["a.dll"]), names(&["b.dll"])));
    }

    #[test]
    fn a_chain_is_cut_after_what_the_rest_needs() {
        let mut h = Hunt::new(&names(&[GG, K, VH]), &[need(GG, K), need(K, VH)]).unwrap();
        assert_eq!(h.halves(), (names(&[K, VH]), names(&[GG])));
        // GG Extras cannot start without the other two: its round would try
        // them all, and tells nothing.
        assert_eq!(h.tried(Half::Second), names(&[GG, K, VH]));
        assert_eq!(h.on_in(Half::Second), names(&[GG, K, VH]));
        // So when the first half runs well, the rest is the one.
        assert!(h.start());
        h.ended(Outcome::Clean);
        h.answer(Answer::RanFine);
        assert_eq!(h.step, Step::Found(GG.into()));
        // A need far off counts: GG Extras' round has ViceHook on too.
        let far = Hunt::new(&names(&[ACH, GG, K, VH]), &[need(GG, K), need(K, VH)]).unwrap();
        assert_eq!(far.with_needs(&names(&[GG])), names(&[GG, K, VH]));
    }

    #[test]
    fn a_suspect_cleared_stays_on_when_a_suspect_needs_it() {
        // ViceHook ran well alone; Kerosene and nocrashcam are left.
        let mut h = Hunt::new(&names(&[K, NCC, VH]), &[need(K, VH)]).unwrap();
        h.suspects = names(&[K, NCC]);
        assert_eq!(h.halves(), (names(&[K]), names(&[NCC])));
        assert_eq!(h.on_in(Half::First), names(&[K, VH]));
        assert_eq!(h.tried(Half::First), names(&[K]));
        assert_eq!(h.off_in(Half::First), names(&[NCC]));
    }

    #[test]
    fn every_single_culprit_is_found() {
        for culprit in [ACH, GG, K, NCC, VH] {
            let (end, starts) = play(tested(), &[culprit]);
            assert_eq!(end, Step::Found(culprit.into()), "{culprit}");
            assert!(starts <= 4, "{culprit}: {starts} starts");
        }
        let many: Vec<String> = (0..9).map(|i| format!("mod{i}.dll")).collect();
        for culprit in &many {
            let (end, starts) = play(Hunt::new(&many, &[]).unwrap(), &[culprit]);
            assert_eq!(end, Step::Found(culprit.clone()));
            assert!(starts <= 8, "{culprit}: {starts} starts");
        }
    }

    #[test]
    fn two_mods_together_end_in_takes_two() {
        let four = Hunt::new(&names(&["a.dll", "b.dll", "c.dll", "d.dll"]), &[]).unwrap();
        // Apart at once, and together in one half at first.
        for pair in [["a.dll", "b.dll"], ["a.dll", "c.dll"], ["b.dll", "d.dll"]] {
            assert_eq!(play(four.clone(), &pair).0, Step::TakesTwo, "{pair:?}");
        }
        // No mod at all: each half runs well.
        assert_eq!(play(tested(), &["not-a-mod.dll"]).0, Step::TakesTwo);
    }

    #[test]
    fn a_crash_keeps_the_half_that_was_on() {
        let mut h = tested();
        assert!(h.start());
        assert_eq!(h.step, Step::Running(Half::First));
        h.ended(Outcome::Crashed);
        assert_eq!(h.suspects, names(&[GG, K, VH]));
        assert_eq!((h.round, h.step.clone()), (2, Step::Ready(Half::First)));
    }

    #[test]
    fn a_clean_end_asks_and_the_answer_decides() {
        let mut h = tested();
        assert!(h.start());
        h.ended(Outcome::Clean);
        assert_eq!(h.step, Step::Asking(Half::First));
        // Quit early: the same half again, as the same round.
        h.answer(Answer::QuitEarly);
        assert_eq!((h.round, h.step.clone()), (1, Step::Ready(Half::First)));
        assert_eq!(h.suspects, tested().suspects);
        // Ran fine: the other half, as the next round.
        assert!(h.start());
        h.ended(Outcome::Clean);
        h.answer(Answer::RanFine);
        assert_eq!((h.round, h.step.clone()), (2, Step::Ready(Half::Second)));
        assert_eq!(h.suspects, tested().suspects, "a clean run alone clears nobody yet");
        // The second half runs fine too: it takes mods together.
        assert!(h.start());
        h.ended(Outcome::Clean);
        h.answer(Answer::RanFine);
        assert_eq!(h.step, Step::TakesTwo);
        assert!(h.done());
    }

    #[test]
    fn a_start_that_did_not_run_is_played_again() {
        let mut h = tested();
        assert!(h.start());
        h.ended(Outcome::NotRun);
        assert_eq!((h.round, h.step.clone()), (1, Step::Ready(Half::First)));
    }

    #[test]
    fn steps_out_of_turn_change_nothing() {
        let mut h = tested();
        let before = h.clone();
        h.ended(Outcome::Crashed);
        h.answer(Answer::RanFine);
        assert_eq!(h, before, "not running, not asking");
        assert!(h.start());
        assert!(!h.start(), "running already");
        let running = h.clone();
        h.answer(Answer::QuitEarly);
        assert_eq!(h, running);
        let mut found = tested();
        found.step = Step::Found(K.into());
        assert!(!found.start());
        assert_eq!(found.current(), None);
    }

    #[test]
    fn a_crash_is_read_as_autopilot_reads_it() {
        let none: Vec<String> = Vec::new();
        assert_eq!(outcome(Some(0), false, &none), Outcome::Clean);
        assert_eq!(outcome(Some(1), true, &none), Outcome::Clean, "Stop ends no crash");
        assert_eq!(outcome(Some(0xC000_0005_u32 as i32), false, &none), Outcome::Crashed);
        assert_eq!(outcome(None, false, &none), Outcome::Crashed);
        let panic = names(&["larp: panic on thread main"]);
        assert_eq!(outcome(Some(101), false, &panic), Outcome::Crashed);
        // Before any mod loads: a DLL Windows could not find, larp's own stop.
        assert_eq!(outcome(Some(0xC000_0135_u32 as i32), false, &none), Outcome::NotRun);
        assert_eq!(outcome(Some(78), false, &none), Outcome::NotRun);
    }

    fn entry(name: &str, on: bool) -> ModEntry {
        let file = if on { name.to_owned() } else { modman::disabled_name(name) };
        ModEntry { display: name.into(), path: PathBuf::from("mods").join(file), enabled: on }
    }

    #[test]
    fn the_needs_come_from_the_tested_mods() {
        let all = [entry(ACH, true), entry(GG, true), entry(K, true), entry(NCC, true), entry(VH, true), entry("Other.asi", true)];
        let mut got = needs_of(&all);
        got.sort();
        assert_eq!(got, vec![need(GG, K), need(K, VH)]);
        // Kerosene off: GG Extras' need on it is not among the mods on.
        let k_off = [entry(GG, true), entry(K, false), entry(VH, true)];
        assert_eq!(needs_of(&k_off), Vec::<(String, String)>::new());
    }

    fn saved_sample() -> Saved {
        let mut hunt = tested();
        hunt.round = 3;
        hunt.suspects = names(&[GG, K, VH]);
        hunt.step = Step::Running(Half::Second);
        Saved { hunt, renamed: vec![(0, ACH.into()), (1, NCC.into()), (0, VH.into())] }
    }

    #[test]
    fn the_notes_read_back_as_written() {
        let s = saved_sample();
        assert_eq!(Saved::parse(&s.to_text(), 3), Ok(s.clone()));
        for step in [
            Step::Ready(Half::First),
            Step::Asking(Half::Second),
            Step::Found(NCC.into()),
            Step::TakesTwo,
        ] {
            let mut t = s.clone();
            t.hunt.step = step;
            t.renamed.clear();
            assert_eq!(Saved::parse(&t.to_text(), 3), Ok(t.clone()));
        }
        // As Notepad may save them: CRLF line ends.
        assert_eq!(Saved::parse(&s.to_text().replace('\n', "\r\n"), 3), Ok(s.clone()));
        // No folder of the player's is in them.
        assert!(!s.to_text().contains('\\') && !s.to_text().contains('/'));
    }

    #[test]
    fn notes_not_as_written_are_damaged() {
        let good = saved_sample().to_text();
        let with = |from: &str, to: &str| {
            assert!(good.contains(from), "{from}");
            good.replace(from, to)
        };
        for (what, text) in [
            ("unknown key", format!("{good}colour=red\n")),
            ("no =", format!("{good}just words\n")),
            ("no version", with("version=1\n", "")),
            ("another version", with("version=1", "version=2")),
            ("round 0", with("round=3", "round=0")),
            ("round twice", format!("{good}round=4\n")),
            ("unknown step", with("step=running-second", "step=walking-second")),
            ("found, not a mod", with("step=running-second", "step=found:Other.asi")),
            ("found, a path", with("step=running-second", "step=found:..\\x.dll")),
            ("suspect, not a mod", with("suspect=GG-Extras.asi", "suspect=Other.asi")),
            ("mine twice", with("mine=Achievements.dll", "mine=Achievements.dll\nmine=achievements.DLL")),
            ("mine, not a mod's name", with("mine=Achievements.dll", "mine=readme.txt")),
            ("mine, a path", with("mine=Achievements.dll", "mine=C:\\Achievements.dll")),
            ("one mod", "version=1\nround=1\nstep=ready-first\nmine=a.dll\nsuspect=a.dll\n".to_owned()),
            ("need to no mod", with("need=GG-Extras.asi>Kerosene.asi", "need=GG-Extras.asi>Other.asi")),
            ("need in a circle", format!("{good}need=ViceHook.dll>GG-Extras.asi\n")),
            ("renamed, no folder", with("renamed=1:nocrashcam.asi", "renamed=nocrashcam.asi")),
            ("renamed, folder unknown", with("renamed=1:nocrashcam.asi", "renamed=7:nocrashcam.asi")),
            ("renamed, not one of the mods", with("renamed=1:nocrashcam.asi", "renamed=1:Other.asi")),
            ("renamed, a path", with("renamed=1:nocrashcam.asi", "renamed=1:..\\nocrashcam.asi")),
            ("renamed, off name", with("renamed=1:nocrashcam.asi", "renamed=1:nocrashcam.asi.off")),
            ("empty", String::new()),
            ("binary", "\u{0}\u{1}PK\u{3}".to_owned()),
        ] {
            assert!(Saved::parse(&text, 3).is_err(), "{what}");
        }
    }

    // ------------------------------------------------------- on the disk ---

    /// A Larp folder of its own for a test, with fake mods: two folders,
    /// one mod in both, one already off, a file that is no mod, and the
    /// profiles file.
    struct Larp {
        root: PathBuf,
        dirs: Vec<PathBuf>,
    }

    impl Larp {
        fn new(test: &str) -> Larp {
            let root = std::env::temp_dir().join(format!("larp-hunt-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let dirs = vec![root.join("mods"), root.join("bin").join("mods")];
            for d in &dirs {
                std::fs::create_dir_all(d).unwrap();
            }
            for (dir, name) in [
                (0, VH),
                (0, K),
                (0, GG),
                (0, ACH),
                (1, ACH),
                (1, NCC),
                (0, "Old.asi.off"),
                (0, "readme.txt"),
            ] {
                std::fs::write(dirs[dir].join(name), format!("bytes of {name} in {dir}")).unwrap();
            }
            std::fs::write(root.join("mod-profiles.ini"), "active=My setup\n").unwrap();
            std::fs::write(root.join("launcher.ini"), "game_dir=\n").unwrap();
            Larp { root, dirs }
        }

        fn file(&self) -> PathBuf {
            notes(&self.root)
        }

        /// Every file under the folder and its bytes, the hunt's notes left out.
        fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
            fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
                for e in std::fs::read_dir(dir).unwrap().flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        walk(&p, base, out);
                    } else {
                        let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                        if !rel.starts_with(FILE) {
                            out.push((rel, std::fs::read(&p).unwrap()));
                        }
                    }
                }
            }
            let mut out = Vec::new();
            walk(&self.root, &self.root, &mut out);
            out.sort();
            out
        }

        fn mods(&self) -> Vec<ModEntry> {
            modman::collect(&modman::listings(&self.dirs))
        }

        fn hunt(&self) -> Saved {
            let mods = self.mods();
            let on: Vec<String> = mods.iter().filter(|m| m.enabled).map(|m| m.display.clone()).collect();
            Saved { hunt: Hunt::new(&on, &needs_of(&mods)).unwrap(), renamed: Vec::new() }
        }
    }

    impl Drop for Larp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Plays a whole hunt on the disk: the game crashes when `culprit` is
    /// on. After every round the files are exactly as before.
    fn hunt_on_disk(larp: &Larp, culprit: &str) -> Saved {
        let before = larp.snapshot();
        let mut saved = larp.hunt();
        assert_eq!(saved.hunt.mine, names(&[ACH, GG, K, NCC, VH]));
        let mut rounds = 0;
        while !saved.hunt.done() {
            rounds += 1;
            assert!(rounds < 20);
            let h = saved.hunt.current().unwrap();
            saved = begin_round(&larp.file(), &larp.dirs, &saved).expect("the round starts");
            // The notes say what is off, and the folders have what the round wants on.
            let written = Saved::parse(&std::fs::read_to_string(larp.file()).unwrap(), 2).unwrap();
            assert_eq!(written, saved);
            let mut on = on_now(&larp.dirs);
            on.sort();
            let mut want = saved.hunt.on_in(h);
            want.sort();
            assert_eq!(on, want);
            // Achievements is on in both folders: both copies go off together.
            if saved.hunt.off_in(h).contains(&ACH.to_owned()) {
                assert!(larp.dirs[0].join("Achievements.dll.off").is_file());
                assert!(larp.dirs[1].join("Achievements.dll.off").is_file());
            }
            let crashed = on.iter().any(|m| same(m, culprit));
            let (next, problems) = end_round(
                &larp.file(),
                &larp.dirs,
                &saved,
                if crashed { Outcome::Crashed } else { Outcome::Clean },
            );
            assert_eq!(problems, Vec::<String>::new());
            assert!(next.renamed.is_empty());
            assert_eq!(larp.snapshot(), before, "round {rounds}: every file as it was");
            saved = next;
            if let Step::Asking(_) = saved.hunt.step {
                let (next, problem) = answer(&larp.file(), &saved, Answer::RanFine);
                assert_eq!(problem, None);
                saved = next;
            }
        }
        saved
    }

    #[test]
    fn a_whole_hunt_on_the_disk_finds_the_mod_and_leaves_every_file_as_it_was() {
        let larp = Larp::new("whole");
        let before = larp.snapshot();
        let mods_before = larp.mods();
        let saved = hunt_on_disk(&larp, NCC);
        assert_eq!(saved.hunt.step, Step::Found(NCC.into()));
        // The notes keep the end until the player answers.
        assert!(larp.file().is_file());
        // "Keep it on": everything stays, the notes go.
        assert_eq!(finish(&larp.file(), &larp.dirs, &saved), Ok(Vec::new()));
        assert!(!larp.file().exists());
        assert_eq!(larp.snapshot(), before);
        // The profiles read the mods as before: the very same list.
        assert_eq!(larp.mods(), mods_before);
    }

    #[test]
    fn turn_it_off_turns_off_that_mod_only() {
        let larp = Larp::new("turnoff");
        let before = larp.snapshot();
        let saved = hunt_on_disk(&larp, ACH);
        assert_eq!(saved.hunt.step, Step::Found(ACH.into()));
        turn_off(&larp.dirs, ACH).unwrap();
        assert_eq!(finish(&larp.file(), &larp.dirs, &saved), Ok(Vec::new()));
        let renamed = |s: &str| s.replace("Achievements.dll", "Achievements.dll.off");
        let mut want: Vec<(String, Vec<u8>)> = before.iter().map(|(n, b)| (renamed(n), b.clone())).collect();
        want.sort();
        assert_eq!(larp.snapshot(), want, "both copies off, nothing else changed");
    }

    #[test]
    fn mods_that_crash_together_end_with_every_file_as_it_was() {
        let larp = Larp::new("together");
        let before = larp.snapshot();
        let saved = hunt_on_disk(&larp, "none of them");
        assert_eq!(saved.hunt.step, Step::TakesTwo);
        assert_eq!(finish(&larp.file(), &larp.dirs, &saved), Ok(Vec::new()));
        assert_eq!(larp.snapshot(), before);
    }

    #[test]
    fn a_round_cut_short_is_put_back_at_the_next_start() {
        let larp = Larp::new("cut");
        let before = larp.snapshot();
        let saved = begin_round(&larp.file(), &larp.dirs, &larp.hunt()).unwrap();
        assert_ne!(larp.snapshot(), before, "the round turned mods off");
        // The launcher dies here; the next one starts.
        drop(saved);
        let AtStart::Going { saved, restored, problems } = at_start(&larp.file(), &larp.dirs) else {
            panic!("the hunt goes on");
        };
        assert!(restored);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(larp.snapshot(), before);
        assert_eq!((saved.hunt.round, saved.hunt.step.clone()), (1, Step::Ready(Half::First)));
        assert!(saved.renamed.is_empty());
        // As its notes now say.
        let AtStart::Going { restored, .. } = at_start(&larp.file(), &larp.dirs) else {
            panic!("the hunt goes on");
        };
        assert!(!restored, "nothing more to put back");
    }

    #[test]
    fn a_round_cut_short_halfway_through_its_renames_is_put_back_too() {
        let larp = Larp::new("halfway");
        let before = larp.snapshot();
        let mut saved = larp.hunt();
        // The notes were written, then only the first file was renamed.
        assert!(saved.hunt.start());
        saved.renamed = vec![(0, ACH.into()), (1, ACH.into()), (1, NCC.into())];
        save(&larp.file(), &saved).unwrap();
        std::fs::rename(larp.dirs[0].join(ACH), larp.dirs[0].join("Achievements.dll.off")).unwrap();
        let AtStart::Going { restored, problems, .. } = at_start(&larp.file(), &larp.dirs) else {
            panic!("the hunt goes on");
        };
        assert!(restored);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(larp.snapshot(), before);
    }

    #[test]
    fn a_file_in_the_way_stops_the_round_before_any_rename() {
        let larp = Larp::new("inway");
        // A .off copy beside a mod the first round turns off: different
        // bytes, and the same bytes. Neither is lost, nothing is renamed.
        for bytes in ["other bytes".to_owned(), "bytes of nocrashcam.asi in 1".to_owned()] {
            std::fs::write(larp.dirs[1].join("nocrashcam.asi.off"), &bytes).unwrap();
            let before = larp.snapshot();
            let saved = larp.hunt();
            let Err((back, why)) = begin_round(&larp.file(), &larp.dirs, &saved) else {
                panic!("refused");
            };
            assert!(why.contains("nocrashcam.asi") && why.contains("No mod was turned off"), "{why}");
            assert_eq!(*back, saved);
            assert_eq!(larp.snapshot(), before);
        }
    }

    #[test]
    fn a_file_refused_halfway_puts_back_the_ones_already_off() {
        let larp = Larp::new("locked");
        let before = larp.snapshot();
        let saved = larp.hunt();
        // The third file of the round is held: a different .off copy turns
        // up just before its turn, and set_enabled refuses it.
        let mut n = 0;
        let held = larp.dirs[1].join("nocrashcam.asi.off");
        let result = begin_round_with(&larp.file(), &larp.dirs, &saved, |m, on| {
            n += 1;
            if n == 3 {
                std::fs::write(&held, b"another program's").unwrap();
            }
            modman::set_enabled(m, on)
        });
        let Err((back, why)) = result else { panic!("refused") };
        assert_eq!(n, 3);
        assert!(why.contains("nocrashcam.asi") && why.contains("Every mod is as it was"), "{why}");
        assert_eq!(*back, saved);
        // The notes say no round runs and nothing is off.
        assert_eq!(Saved::parse(&std::fs::read_to_string(larp.file()).unwrap(), 2), Ok(saved.clone()));
        let mut want = before.clone();
        want.push(("bin/mods/nocrashcam.asi.off".into(), b"another program's".to_vec()));
        want.sort();
        assert_eq!(larp.snapshot(), want, "the mods as they were, and the other file kept");
    }

    #[test]
    fn a_file_that_cannot_go_back_stays_in_the_notes_and_nothing_is_lost() {
        let larp = Larp::new("stuck");
        let before = larp.snapshot();
        let saved = begin_round(&larp.file(), &larp.dirs, &larp.hunt()).unwrap();
        // While the game ran, a different copy took the name of a file the
        // round turned off: it cannot go back on.
        let first = &saved.renamed[0];
        let dir = &larp.dirs[first.0];
        std::fs::write(dir.join(&first.1), b"a new copy").unwrap();
        let (next, problems) = end_round(&larp.file(), &larp.dirs, &saved, Outcome::Crashed);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("both on and off"), "{problems:?}");
        assert!(next.renamed.is_empty(), "the name is on: nothing to try again");
        assert!(dir.join(modman::disabled_name(&first.1)).is_file(), "the .off copy is kept");
        // The rest is back as it was.
        let changed = format!("{}/{}", if first.0 == 0 { "mods" } else { "bin/mods" }, first.1);
        let mut want: Vec<(String, Vec<u8>)> = before.into_iter().filter(|(n, _)| *n != changed).collect();
        want.push((changed.clone(), b"a new copy".to_vec()));
        want.push((format!("{changed}.off"), format!("bytes of {} in {}", first.1, first.0).into_bytes()));
        want.sort();
        assert_eq!(larp.snapshot(), want);
    }

    #[test]
    fn mods_changed_between_rounds_stop_the_round() {
        let larp = Larp::new("changed");
        let saved = larp.hunt();
        std::fs::write(larp.dirs[0].join("New.asi"), b"new").unwrap();
        let before = larp.snapshot();
        let Err((_, why)) = begin_round(&larp.file(), &larp.dirs, &saved) else { panic!("refused") };
        assert!(why.contains("changed"), "{why}");
        assert_eq!(larp.snapshot(), before);
        assert!(!larp.file().exists(), "nothing written");
    }

    #[test]
    fn stopping_mid_round_puts_everything_back() {
        let larp = Larp::new("stop");
        let before = larp.snapshot();
        let saved = begin_round(&larp.file(), &larp.dirs, &larp.hunt()).unwrap();
        assert_eq!(finish(&larp.file(), &larp.dirs, &saved), Ok(Vec::new()));
        assert_eq!(larp.snapshot(), before);
        assert!(!larp.file().exists());
    }

    #[test]
    fn damaged_notes_are_kept_aside_and_rename_nothing() {
        let larp = Larp::new("damaged");
        // A mod off by the player's own hand, and notes that would turn it
        // back on but are damaged (an unknown key).
        std::fs::rename(larp.dirs[0].join(K), larp.dirs[0].join("Kerosene.asi.off")).unwrap();
        let mut saved = larp.hunt();
        saved.renamed = vec![(0, K.into())];
        saved.hunt.mine.push(K.into());
        let text = format!("{}colour=red\n", saved.to_text());
        std::fs::write(larp.file(), &text).unwrap();
        let before = larp.snapshot();
        let AtStart::Damaged { why, kept } = at_start(&larp.file(), &larp.dirs) else {
            panic!("damaged");
        };
        assert!(why.contains("colour"), "{why}");
        let kept = kept.unwrap();
        assert_eq!(kept, larp.root.join("mod-hunt.ini.bad"));
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
        assert!(!larp.file().exists());
        assert_eq!(larp.snapshot(), before, "Kerosene stays off");
        // A second damaged copy does not take the first one's place.
        std::fs::write(larp.file(), "garbage").unwrap();
        let AtStart::Damaged { kept, .. } = at_start(&larp.file(), &larp.dirs) else {
            panic!("damaged");
        };
        assert_eq!(kept.unwrap(), larp.root.join("mod-hunt.ini.bad2"));
        assert_eq!(std::fs::read_to_string(kept_first(&larp)).unwrap(), text);
    }

    fn kept_first(larp: &Larp) -> PathBuf {
        larp.root.join("mod-hunt.ini.bad")
    }

    #[test]
    fn no_notes_no_hunt() {
        let larp = Larp::new("none");
        assert!(matches!(at_start(&larp.file(), &larp.dirs), AtStart::Nothing));
    }
}
