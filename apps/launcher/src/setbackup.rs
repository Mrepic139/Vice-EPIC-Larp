//! "Back up my settings": every `.ini` of the ViceLarp folder (the
//! launcher's, larp's in `bin\`, the F10 menu's and controls' beside them,
//! each mod's own settings) copied into `settings-backups\<date-time>\`,
//! and put back from there. Saves are never part of it: they have their
//! own backups. A restore backs up the settings as they are first, so it
//! can be undone the same way.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder the backups go in, beside ViceLarp.exe's folder's files.
pub const DIR: &str = "settings-backups";

/// How many backups are kept (the oldest go first), and how many the
/// Tools page lists.
pub const KEEP: usize = 20;
pub const LISTED: usize = 5;

/// The settings of the last run that played [`GOOD_RUN_SECS`] or more and
/// ended without a crash: a folder of its own in [`DIR`], never one of the
/// [`KEEP`] (not listed with them, not pruned with them).
pub const LAST_GOOD: &str = "last-good";
/// The settings the newest normal start began with, until its run ends:
/// they become [`LAST_GOOD`] if it is a good run.
const AT_START: &str = ".at-start";
/// When [`LAST_GOOD`]'s run ended, a stamp, in a file beside its copies
/// (not an `.ini`, so never put back).
const WHEN_FILE: &str = "when.txt";
/// The mods that were on when the start was kept, one name a line, beside
/// its copies (not an `.ini`: never put back, a restore leaves mods as
/// they are).
const MODS_FILE: &str = "mods-on.txt";
/// How long a run plays, at least, to count as a good one.
pub const GOOD_RUN_SECS: u64 = 5 * 60;

fn is_ini(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini")) && path.is_file()
}

fn inis_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| is_ini(p)).collect();
    out.sort();
    out
}

/// Every settings file under `root`, as paths relative to it: the `.ini`
/// files at the top, in `bin\`, and one folder down in `mods\` and
/// `extras\` (each mod's own). Nothing from the saves, the cache, the logs
/// or the backups.
pub fn settings_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut add = |files: Vec<PathBuf>| {
        for f in files {
            if let Ok(rel) = f.strip_prefix(root) {
                out.push(rel.to_path_buf());
            }
        }
    };
    add(inis_in(root));
    add(inis_in(&root.join("bin")));
    for mods in ["mods", "extras"] {
        let dir = root.join(mods);
        add(inis_in(&dir));
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                add(inis_in(&d));
            }
        }
    }
    out
}

/// A backup's name from a stamp (`yyyymmdd-hhmmss`), with `-2`, `-3`... when
/// one of that second is there already.
pub fn free_name(stamp: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(stamp) {
        return stamp.to_owned();
    }
    (2..).map(|n| format!("{stamp}-{n}")).find(|n| !taken(n)).unwrap_or_else(|| stamp.to_owned())
}

/// Whether a folder name is a backup's: a stamp, maybe with `-N`.
pub fn is_backup_name(name: &str) -> bool {
    let (stamp, n) = match name.get(15..) {
        Some(rest) if !rest.is_empty() => (&name[..15], rest.strip_prefix('-')),
        _ => (name, Some("1")),
    };
    let b = stamp.as_bytes();
    b.len() == 15
        && b[8] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit())
        && n.is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// One backup: its folder's name and how many files it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub name: String,
    pub files: usize,
}

impl Kept {
    /// When it was made, as the Tools page says it: "2026-12-15 09:41".
    pub fn when(&self) -> String {
        let s = &self.name;
        if s == LAST_GOOD {
            return "your last good run".to_owned();
        }
        if s.len() < 13 {
            return s.clone();
        }
        format!("{}-{}-{} {}:{}", &s[0..4], &s[4..6], &s[6..8], &s[9..11], &s[11..13])
    }
}

fn count_files(dir: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) => n += 1,
                Err(_) => {}
            }
        }
    }
    n
}

/// The backups under `root`, newest first.
pub fn list(root: &Path) -> Vec<Kept> {
    let Ok(entries) = fs::read_dir(root.join(DIR)) else { return Vec::new() };
    let mut out: Vec<Kept> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| is_backup_name(n))
        .map(|name| Kept { files: count_files(&root.join(DIR).join(&name)), name })
        .collect();
    out.sort_by_key(|k| std::cmp::Reverse(order_key(&k.name)));
    out
}

/// Sorts `-10` after `-9` within one second.
fn order_key(name: &str) -> (String, u32) {
    match name.get(16..).and_then(|n| n.parse().ok()) {
        Some(n) => (name[..15].to_owned(), n),
        None => (name.to_owned(), 1),
    }
}

/// Copies every settings file of `root` into a new backup named after
/// `stamp`, keeps the newest [`KEEP`], and gives what it made.
pub fn back_up(root: &Path, stamp: &str) -> io::Result<Kept> {
    let files = settings_files(root);
    if files.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no settings files to back up yet"));
    }
    let base = root.join(DIR);
    fs::create_dir_all(&base)?;
    let name = free_name(stamp, |n| base.join(n).exists());
    copy_into(root, &files, &base.join(&name))?;
    for old in list(root).into_iter().skip(KEEP) {
        let _ = fs::remove_dir_all(base.join(&old.name));
    }
    Ok(Kept { name, files: files.len() })
}

/// Copies `files` (relative to `root`) into the new folder `into`, by way
/// of a folder of its own first, so a copy cut short is never taken for a
/// whole one.
fn copy_into(root: &Path, files: &[PathBuf], into: &Path) -> io::Result<()> {
    let name = into.file_name().and_then(|n| n.to_str()).unwrap_or("copy");
    let part = into.with_file_name(format!(".{name}.part"));
    let _ = fs::remove_dir_all(&part);
    let copied = (|| {
        for rel in files {
            let to = part.join(rel);
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::copy(root.join(rel), &to)?;
        }
        fs::rename(&part, into)
    })();
    if copied.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    copied
}

/// A normal start: the settings it begins with, kept aside (in place of
/// the last start's) until its run ends ([`run_was_good`]).
pub fn keep_at_start(root: &Path) -> io::Result<()> {
    let files = settings_files(root);
    if files.is_empty() {
        return Ok(());
    }
    let base = root.join(DIR);
    fs::create_dir_all(&base)?;
    let at = base.join(AT_START);
    let _ = fs::remove_dir_all(&at);
    copy_into(root, &files, &at)?;
    fs::write(at.join(MODS_FILE), mods_on(root).join("\n"))
}

/// The names of the mods that load now, as the Mods page lists them.
fn mods_on(root: &Path) -> Vec<String> {
    crate::modman::scan(root).into_iter().filter(|m| m.enabled).map(|m| m.display).collect()
}

/// The mods on `now` that were not on `then`, and the ones on then that
/// are not now (names compared without case, as the loader does).
pub fn mod_changes(then: &[String], now: &[String]) -> (Vec<String>, Vec<String>) {
    let missing = |from: &[String], other: &[String]| -> Vec<String> {
        from.iter().filter(|m| !other.iter().any(|o| o.eq_ignore_ascii_case(m))).cloned().collect()
    };
    (missing(now, then), missing(then, now))
}

/// A start whose settings are not to become the last good run's (the PC
/// test's): the last start's are dropped, so its run promotes nothing.
pub fn forget_start(root: &Path) -> io::Result<()> {
    match fs::remove_dir_all(root.join(DIR).join(AT_START)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A run played [`GOOD_RUN_SECS`] or more and ended without a crash: the
/// settings it started with become [`LAST_GOOD`], ended at `stamp`. Nothing
/// changes when no start was kept.
pub fn run_was_good(root: &Path, stamp: &str) -> io::Result<()> {
    let base = root.join(DIR);
    let at = base.join(AT_START);
    if !at.is_dir() {
        return Ok(());
    }
    fs::write(at.join(WHEN_FILE), stamp)?;
    let good = base.join(LAST_GOOD);
    let _ = fs::remove_dir_all(&good);
    fs::rename(&at, &good)
}

/// The settings of the last good run, if there are any: as a [`Kept`]
/// named [`LAST_GOOD`] (for [`restore`]), with when that run ended
/// (`2026-12-15 21:40`, empty if not known).
pub fn last_good(root: &Path) -> Option<(Kept, String)> {
    let dir = root.join(DIR).join(LAST_GOOD);
    let files = backup_files(&dir).len();
    if files == 0 {
        return None;
    }
    let stamp = fs::read_to_string(dir.join(WHEN_FILE)).unwrap_or_default();
    let stamp = stamp.trim();
    let when = if is_backup_name(stamp) { Kept { name: stamp.to_owned(), files }.when() } else { String::new() };
    Some((Kept { name: LAST_GOOD.to_owned(), files }, when))
}

/// The relative paths a backup holds, safe to put back: plain names
/// under the folder, nothing climbing out of it.
fn backup_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(t) if t.is_file() && is_ini(&p) => {
                    if let Ok(rel) = p.strip_prefix(dir)
                        && rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
                    {
                        out.push(rel.to_path_buf());
                    }
                }
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// What a restore did: the backup made of the settings first, and how
/// many files were put back.
#[derive(Debug, PartialEq, Eq)]
pub struct Restored {
    pub before: Kept,
    pub files: usize,
}

/// Puts the backup `name` (or [`LAST_GOOD`]) back over the settings,
/// after backing up the ones there now (named after `stamp`). A file the
/// backup does not hold is left as it is.
pub fn restore(root: &Path, name: &str, stamp: &str) -> io::Result<Restored> {
    if !is_backup_name(name) && name != LAST_GOOD {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a settings backup"));
    }
    let from = root.join(DIR).join(name);
    let files = backup_files(&from);
    if files.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "that backup holds no settings files"));
    }
    let before = back_up(root, stamp)?;
    for rel in &files {
        let to = root.join(rel);
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(from.join(rel), &to)?;
    }
    Ok(Restored { before, files: files.len() })
}

/// The launcher's settings that change how the game starts, by their key
/// in `launcher.ini`: each with its row's name on the pages and the
/// choices that give its values' words (none for a switch). The looks of
/// the launcher itself are not here: they cannot crash the game.
const GAME_KEYS: &[(&str, &str, Option<&[crate::config::Choice]>)] = {
    use crate::config::*;
    &[
        ("perf_profile", "Performance profile", None),
        ("potato", "Potato mode", None),
        ("display_mode", "Window", Some(DISPLAY_MODES)),
        ("resolution", "Resolution", Some(RESOLUTIONS)),
        ("hdr", "HDR10", None),
        ("motion_blur", "Motion blur", None),
        ("no_tearing", "No tearing", None),
        ("old_card", "Old graphics card", None),
        ("frame_rate", "Frame-rate cap", Some(FRAME_RATES)),
        ("even_pacing", "Even frame pacing", None),
        ("upscaler", "Upscaler", Some(UPSCALERS)),
        ("upscaler_scale", "Render size", Some(UPSCALER_SCALES)),
        ("frame_generation", "Frame generation", Some(FRAME_GENERATIONS)),
        ("frame_generator", "Frame generator", Some(FRAME_GENERATORS)),
        ("fsr_version", "FSR version", Some(FSR_VERSIONS)),
        ("fsr_fg_version", "FSR frame generation version", Some(FSR_FG_VERSIONS)),
        ("fsr_fg_pacing", "AMD frame pacing", Some(FSR_SWITCHES)),
        ("fg_async", "Frame generation on async compute", Some(FSR_SWITCHES)),
        ("compile_threads", "Shader compile threads", Some(COMPILE_THREADS)),
        ("console", "Console profile", Some(CONSOLES)),
        ("skip_intro", "Skip the intro movie", None),
        ("language", "Language", Some(LANGUAGES)),
        ("controls", "Controls", Some(CONTROLS)),
        ("direct_mouse", "Direct mouse camera", None),
        ("keyboard_driving", "Keyboard driving", None),
        ("vehicle_auto_center", "Vehicle camera re-centers", None),
        ("adaptive_triggers", "Adaptive triggers and light bar", None),
        ("mod_menu", "Mod Menu (GG Engine)", None),
        ("power_plan", "Power plan", Some(crate::pccheck::POWER_PLANS)),
        ("frametimes_csv", "Frame-time log", None),
        ("env", "Start variables", None),
    ]
};

/// One setting that is not what the last good run started with: its row's
/// name, and its value then and now in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub what: String,
    pub was: String,
    pub now: String,
}

/// What differs from the last good run's settings: the launcher's settings
/// that change how the game starts, in the pages' order, and every other
/// settings file that differs, came or went, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SinceGood {
    pub settings: Vec<Change>,
    /// Mods turned on (or added) since, and turned off (or taken away):
    /// none known for a last good run kept before the list was.
    pub mods_on: Vec<String>,
    pub mods_off: Vec<String>,
    pub files: Vec<String>,
}

impl SinceGood {
    pub fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.mods_on.is_empty() && self.mods_off.is_empty() && self.files.is_empty()
    }
}

/// The `[launcher]` lines of `launcher.ini` as `s` writes it. Both sides
/// go through the same writer, so a key a file left out reads as its
/// default on either side.
fn launcher_lines(s: &crate::config::Settings) -> Vec<(String, String)> {
    s.to_ini()
        .lines()
        .take_while(|l| !l.starts_with("[stats]"))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.to_owned()))
        .collect()
}

/// The values of `key` in those lines: one for most, one per line for the
/// start variables.
fn values_of(lines: &[(String, String)], key: &str) -> Vec<String> {
    lines.iter().filter(|(k, _)| k == key).map(|(_, v)| v.clone()).collect()
}

/// A value in the words its row shows.
fn value_words(key: &str, choices: Option<&[crate::config::Choice]>, values: &[String]) -> String {
    if key == "env" {
        return if values.is_empty() { "none".to_owned() } else { values.join(", ") };
    }
    let v = values.first().map_or("", String::as_str);
    match (key, choices) {
        ("perf_profile", _) if v.trim().is_empty() => "none".to_owned(),
        ("perf_profile", _) => crate::perfprofile::Profile::parse(v).map_or_else(|| v.to_owned(), |p| p.name().to_owned()),
        (_, Some(c)) => crate::config::label(c, v),
        (_, None) => match v {
            "1" => "On".to_owned(),
            "0" => "Off".to_owned(),
            _ => v.to_owned(),
        },
    }
}

/// The launcher's settings that differ between `then` (the last good run's
/// `launcher.ini`) and the ones `now`.
pub fn settings_changes(then: &str, now: &crate::config::Settings) -> Vec<Change> {
    let then = launcher_lines(&crate::config::Settings::parse(then));
    let now = launcher_lines(now);
    GAME_KEYS
        .iter()
        .filter_map(|&(key, what, choices)| {
            let (a, b) = (values_of(&then, key), values_of(&now, key));
            (a != b).then(|| Change {
                what: what.to_owned(),
                was: value_words(key, choices, &a),
                now: value_words(key, choices, &b),
            })
        })
        .collect()
}

/// A settings file's name as the Tools page says it: a mod's own by the
/// mod's folder, the rest by their path.
fn file_words(rel: &Path) -> String {
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.as_slice() {
        [top, name, _] if top == "mods" || top == "extras" => format!("{name}'s settings"),
        _ => parts.join("\\"),
    }
}

/// The text of a settings file, with Windows line ends read as plain ones.
fn file_text(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"))
}

/// What differs now from the settings the last good run started with
/// (nothing when there is no last good run).
pub fn since_good(root: &Path, now: &crate::config::Settings) -> SinceGood {
    let good = root.join(DIR).join(LAST_GOOD);
    let kept = backup_files(&good);
    if kept.is_empty() {
        return SinceGood::default();
    }
    let launcher = Path::new("launcher.ini");
    let settings = if kept.iter().any(|p| p == launcher) {
        settings_changes(&file_text(&good.join(launcher)).unwrap_or_default(), now)
    } else {
        Vec::new()
    };
    let mut all: Vec<PathBuf> = kept.into_iter().chain(settings_files(root)).filter(|p| p != launcher).collect();
    all.sort();
    all.dedup();
    let files = all
        .iter()
        .filter(|rel| file_text(&good.join(rel)) != file_text(&root.join(rel)))
        .map(|rel| file_words(rel))
        .collect();
    let (mods_on, mods_off) = match fs::read_to_string(good.join(MODS_FILE)) {
        Ok(text) => {
            let then: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
            mod_changes(&then, &mods_on(root))
        }
        Err(_) => (Vec::new(), Vec::new()),
    };
    SinceGood { settings, mods_on, mods_off, files }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("setbackup-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap_or_default()
    }

    fn larp_folder(tag: &str) -> PathBuf {
        let root = temp(tag);
        put(&root, "launcher.ini", "hdr=1\n");
        put(&root, "options.ini", "fps=144\n");
        put(&root, "controls.ini", "jump=space\n");
        put(&root, "mod-queue.ini", "\n");
        put(&root, "bin/larp.ini", "[f10]\n");
        put(&root, "mods/Kerosene/settings.ini", "key=F3\n");
        put(&root, "mods/Kerosene/teleports.json", "[]");
        put(&root, "data/saves/SaveGame1.sav", "progress");
        put(&root, "saves/settings.ini", "a save's, not ours");
        put(&root, "logs/play.ini", "not ours");
        root
    }

    #[test]
    fn every_ini_is_found_and_nothing_of_the_saves() {
        let root = larp_folder("find");
        let found: Vec<String> = settings_files(&root).iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(
            found,
            ["controls.ini", "launcher.ini", "mod-queue.ini", "options.ini", "bin/larp.ini", "mods/Kerosene/settings.ini"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_backup_copies_them_and_a_restore_puts_them_back_after_a_backup_of_its_own() {
        let root = larp_folder("restore");
        let first = back_up(&root, "20261215-094100").unwrap();
        assert_eq!(first, Kept { name: "20261215-094100".into(), files: 6 });
        assert_eq!(read(&root, "settings-backups/20261215-094100/mods/Kerosene/settings.ini"), "key=F3\n");
        assert!(!root.join("settings-backups/20261215-094100/mods/Kerosene/teleports.json").exists());
        assert!(!root.join("settings-backups/20261215-094100/data").exists());
        // Changed since, then put back.
        put(&root, "launcher.ini", "hdr=0\n");
        put(&root, "mods/Kerosene/settings.ini", "key=F4\n");
        let done = restore(&root, "20261215-094100", "20261215-100000").unwrap();
        assert_eq!(done.files, 6);
        assert_eq!(done.before.name, "20261215-100000");
        assert_eq!(read(&root, "launcher.ini"), "hdr=1\n");
        assert_eq!(read(&root, "mods/Kerosene/settings.ini"), "key=F3\n");
        // The settings as they were before the restore are a backup too.
        assert_eq!(read(&root, "settings-backups/20261215-100000/launcher.ini"), "hdr=0\n");
        // The saves were not touched.
        assert_eq!(read(&root, "data/saves/SaveGame1.sav"), "progress");
        let names: Vec<String> = list(&root).into_iter().map(|k| k.name).collect();
        assert_eq!(names, ["20261215-100000", "20261215-094100"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_backups_in_one_second_and_the_oldest_go_past_the_limit() {
        let root = larp_folder("keep");
        assert_eq!(back_up(&root, "20261215-094100").unwrap().name, "20261215-094100");
        assert_eq!(back_up(&root, "20261215-094100").unwrap().name, "20261215-094100-2");
        for i in 0..KEEP {
            back_up(&root, &format!("20261216-0000{i:02}")).unwrap();
        }
        let kept = list(&root);
        assert_eq!(kept.len(), KEEP);
        assert!(kept.iter().all(|k| k.name.starts_with("20261216")));
        assert_eq!(kept[0].name, format!("20261216-0000{:02}", KEEP - 1));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_to_back_up_and_a_bad_name_are_errors_that_change_nothing() {
        let root = temp("empty");
        assert!(back_up(&root, "20261215-094100").is_err());
        assert!(!root.join(DIR).exists() || list(&root).is_empty());
        assert!(restore(&root, "../launcher", "20261215-094100").is_err());
        assert!(restore(&root, "20261215-094100", "20261215-094101").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_good_run_keeps_the_settings_it_started_with_apart_from_the_backups() {
        let root = larp_folder("good");
        // Nothing kept before a start, and a run with no start kept changes nothing.
        assert!(last_good(&root).is_none());
        run_was_good(&root, "20261215-200000").unwrap();
        assert!(last_good(&root).is_none());
        // A start keeps its settings; a change during the run is not part of them.
        keep_at_start(&root).unwrap();
        put(&root, "options.ini", "fps=240\n");
        run_was_good(&root, "20261215-210500").unwrap();
        let (kept, when) = last_good(&root).unwrap();
        assert_eq!(kept, Kept { name: LAST_GOOD.into(), files: 6 });
        assert_eq!(when, "2026-12-15 21:05");
        assert_eq!(kept.when(), "your last good run");
        assert_eq!(read(&root, "settings-backups/last-good/options.ini"), "fps=144\n");
        // A crashed run's start is not promoted: the next start replaces it.
        keep_at_start(&root).unwrap();
        assert_eq!(read(&root, "settings-backups/.at-start/options.ini"), "fps=240\n");
        assert_eq!(read(&root, "settings-backups/last-good/options.ini"), "fps=144\n");
        // Neither is one of the listed (and pruned) backups.
        assert!(list(&root).is_empty());
        for i in 0..KEEP + 2 {
            back_up(&root, &format!("20261216-0000{i:02}")).unwrap();
        }
        assert!(root.join("settings-backups/last-good/options.ini").is_file());
        // Put back, it is the run's settings, after a backup of the ones now;
        // its time file is never copied out.
        let done = restore(&root, LAST_GOOD, "20261216-120000").unwrap();
        assert_eq!(done.files, 6);
        assert_eq!(read(&root, "options.ini"), "fps=144\n");
        assert_eq!(read(&root, "settings-backups/20261216-120000/options.ini"), "fps=240\n");
        assert!(!root.join(WHEN_FILE).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn what_changed_since_the_last_good_run_is_named_in_the_rows_words() {
        use crate::config::Settings;
        let root = larp_folder("since");
        let now = |root: &Path| Settings::parse(&read(root, "launcher.ini"));
        // No good run yet: nothing to name.
        assert!(since_good(&root, &now(&root)).is_empty());
        put(&root, "launcher.ini", "frame_generation=2x\nframe_rate=144\nhdr=1\nplay_seconds=10\nlook=glass\n");
        put(&root, "mods/Kerosene.asi", "mod");
        put(&root, "mods/ViceHook.dll", "mod");
        put(&root, "mods/Old.asi.off", "mod");
        keep_at_start(&root).unwrap();
        run_was_good(&root, "20261215-210500").unwrap();
        assert!(since_good(&root, &now(&root)).is_empty());
        // Records, the launcher's looks and Windows line ends are no change.
        put(&root, "launcher.ini", "frame_generation=2x\r\nframe_rate=144\r\nhdr=1\r\nplay_seconds=9000\r\nlook=classic\r\n");
        put(&root, "options.ini", "fps=144\r\n");
        assert!(since_good(&root, &now(&root)).is_empty());
        // A setting of the game's start, a start variable, a mod's own file,
        // a file that went and one that came.
        put(&root, "launcher.ini", "frame_generation=off\nframe_rate=uncap\nhdr=1\nenv=LARP_FG_ASYNC=1\npotato=1\n");
        put(&root, "mods/Kerosene/settings.ini", "key=F4\n");
        fs::remove_file(root.join("controls.ini")).unwrap();
        put(&root, "mods/Meritline/settings.ini", "on=1\n");
        fs::rename(root.join("mods/Kerosene.asi"), root.join("mods/Kerosene.asi.off")).unwrap();
        put(&root, "bin/mods/NewTrainer.dll", "mod");
        let since = since_good(&root, &now(&root));
        assert_eq!(since.mods_on, ["NewTrainer.dll"]);
        assert_eq!(since.mods_off, ["Kerosene.asi"]);
        let words: Vec<String> = since.settings.iter().map(|c| format!("{}: {} -> {}", c.what, c.was, c.now)).collect();
        assert_eq!(
            words,
            [
                "Potato mode: Off -> On",
                "Frame-rate cap: 144 fps -> Uncapped",
                "Frame generation: 2x -> Off",
                "Start variables: none -> LARP_FG_ASYNC=1",
            ]
        );
        assert_eq!(since.files, ["controls.ini", "Kerosene's settings", "Meritline's settings"]);
        // Put back, nothing differs.
        restore(&root, LAST_GOOD, "20261216-120000").unwrap();
        fs::remove_dir_all(root.join("mods/Meritline")).unwrap();
        // A restore leaves the mods as they are: turned back by hand here.
        assert_eq!(since_good(&root, &now(&root)).mods_off, ["Kerosene.asi"]);
        fs::rename(root.join("mods/Kerosene.asi.off"), root.join("mods/Kerosene.asi")).unwrap();
        fs::remove_file(root.join("bin/mods/NewTrainer.dll")).unwrap();
        assert!(since_good(&root, &now(&root)).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mods_turned_on_and_off_are_told_apart_without_case() {
        let v = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let (on, off) = mod_changes(&v(&["Kerosene.asi", "ViceHook.dll"]), &v(&["kerosene.ASI", "GG-Extras.asi"]));
        assert_eq!((on, off), (v(&["GG-Extras.asi"]), v(&["ViceHook.dll"])));
        assert_eq!(mod_changes(&[], &[]), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_last_good_run_kept_before_the_mods_list_names_no_mods() {
        let root = larp_folder("nomods");
        put(&root, "mods/Kerosene.asi", "mod");
        keep_at_start(&root).unwrap();
        run_was_good(&root, "20261215-210500").unwrap();
        fs::remove_file(root.join(DIR).join(LAST_GOOD).join(MODS_FILE)).unwrap();
        fs::remove_file(root.join("mods/Kerosene.asi")).unwrap();
        assert!(since_good(&root, &crate::config::Settings::parse(&read(&root, "launcher.ini"))).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_game_key_is_one_launcher_ini_writes_with_a_name() {
        let lines = crate::config::Settings::default().to_ini();
        for (key, what, _) in GAME_KEYS {
            assert!(!what.is_empty());
            // The start variables and the profile are written only when set.
            if !matches!(*key, "env" | "perf_profile") {
                assert!(lines.lines().any(|l| l.split_once('=').is_some_and(|(k, _)| k == *key)), "{key}");
            }
        }
    }

    #[test]
    fn backup_names_and_times() {
        assert!(is_backup_name("20261215-094100"));
        assert!(is_backup_name("20261215-094100-12"));
        assert!(!is_backup_name("20261215-094100-"));
        assert!(!is_backup_name("2026121-0941000"));
        assert!(!is_backup_name(".20261215-094100.part"));
        assert!(!is_backup_name("notes"));
        assert_eq!(Kept { name: "20261215-094100".into(), files: 1 }.when(), "2026-12-15 09:41");
        assert_eq!(free_name("a", |n| n == "a" || n == "a-2"), "a-3");
    }
}
