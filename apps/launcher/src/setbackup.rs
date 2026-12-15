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
    out.sort_by(|a, b| order_key(&b.name).cmp(&order_key(&a.name)));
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
    let into = base.join(&name);
    // Into a folder of its own first, so a backup cut short is never listed
    // as a whole one.
    let part = base.join(format!(".{name}.part"));
    let _ = fs::remove_dir_all(&part);
    let copied = (|| {
        for rel in &files {
            let to = part.join(rel);
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::copy(root.join(rel), &to)?;
        }
        fs::rename(&part, &into)
    })();
    if let Err(e) = copied {
        let _ = fs::remove_dir_all(&part);
        return Err(e);
    }
    for old in list(root).into_iter().skip(KEEP) {
        let _ = fs::remove_dir_all(base.join(&old.name));
    }
    Ok(Kept { name, files: files.len() })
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

/// Puts the backup `name` back over the settings, after backing up the
/// ones there now (named after `stamp`). A file the backup does not hold
/// is left as it is.
pub fn restore(root: &Path, name: &str, stamp: &str) -> io::Result<Restored> {
    if !is_backup_name(name) {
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
