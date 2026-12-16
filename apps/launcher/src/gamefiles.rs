//! Game file check: the game folder's files as they were after your last
//! good run (each one's path, size and the time it was written), and what
//! differs now: files missing or cut to nothing (a broken install: the
//! Ready check says how to repair it), files changed (a game update),
//! files added.
//!
//! No file is read, only listed, so a look at a game of 100 GB takes a
//! moment. What it cannot see: a change inside a file that kept its size
//! and its time. The list is kept beside the settings backups
//! (`settings-backups\game-files.tsv`), on this PC only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The list, under the Larp folder.
pub const FILE: &str = "game-files.tsv";
/// The most files listed; past it, no check (a folder that big is not one
/// game's).
const MAX_FILES: usize = 200_000;
/// How long a check is kept before the folder is listed again.
const KEEP_FOR: Duration = Duration::from_secs(600);
const HEADER: &str = "# ViceLarp game files 1";

/// A file of the game's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// From the folder, with `/` between parts.
    pub path: String,
    pub size: u64,
    /// When it was last written, in seconds.
    pub written: u64,
}

/// Where the list is kept.
pub fn file(root: &Path) -> PathBuf {
    root.join(crate::setbackup::DIR).join(FILE)
}

/// The files under `dir`, sorted by path; none when the folder cannot be
/// read or holds more than [`MAX_FILES`]. Links are not followed.
pub fn list(dir: &Path) -> Option<Vec<Entry>> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    std::fs::read_dir(dir).ok()?;
    while let Some((at, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&at) else { continue };
        for e in rd.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if name.contains(['\t', '\n', '\r']) {
                continue;
            }
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if kind.is_dir() {
                stack.push((e.path(), path));
            } else if kind.is_file() {
                let Ok(meta) = e.metadata() else { continue };
                let written = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                out.push(Entry { path, size: meta.len(), written });
                if out.len() > MAX_FILES {
                    return None;
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Some(out)
}

/// The list as kept: a header naming the folder, then a line a file.
pub fn to_text(folder: &Path, entries: &[Entry]) -> String {
    let mut s = format!("{HEADER}\t{}\n", folder.display());
    for e in entries {
        s.push_str(&format!("{}\t{}\t{}\n", e.size, e.written, e.path));
    }
    s
}

/// A kept list: the folder it is of, and its files. None for a file that
/// is not one.
pub fn parse(text: &str) -> Option<(String, Vec<Entry>)> {
    let mut lines = text.lines();
    let folder = lines.next()?.strip_prefix(HEADER)?.strip_prefix('\t')?.to_owned();
    let mut out = Vec::new();
    for line in lines {
        let mut parts = line.splitn(3, '\t');
        let (Some(size), Some(written), Some(path)) = (parts.next(), parts.next(), parts.next()) else { return None };
        out.push(Entry { path: path.to_owned(), size: size.parse().ok()?, written: written.parse().ok()? });
    }
    Some((folder, out))
}

/// What differs between the list then and the files now. Paths compare
/// case aside, as Windows names files.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Diff {
    pub missing: Vec<String>,
    /// Files that had bytes and have none now.
    pub emptied: Vec<String>,
    /// Files whose size or time changed.
    pub changed: usize,
    pub added: usize,
    /// How many files the list has.
    pub kept: usize,
}

pub fn diff(then: &[Entry], now: &[Entry]) -> Diff {
    let key = |p: &str| p.to_lowercase();
    let now_by: HashMap<String, &Entry> = now.iter().map(|e| (key(&e.path), e)).collect();
    let mut d = Diff { kept: then.len(), ..Diff::default() };
    for t in then {
        match now_by.get(&key(&t.path)) {
            None => d.missing.push(t.path.clone()),
            Some(n) if n.size == 0 && t.size > 0 => d.emptied.push(t.path.clone()),
            Some(n) if n.size != t.size || n.written != t.written => d.changed += 1,
            Some(_) => {}
        }
    }
    let then_keys: std::collections::HashSet<String> = then.iter().map(|e| key(&e.path)).collect();
    d.added = now.iter().filter(|e| !then_keys.contains(&key(&e.path))).count();
    d
}

/// What the Ready check says: a warning (files missing or emptied) or a
/// note, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub warn: bool,
    pub text: String,
}

fn files(n: usize) -> String {
    if n == 1 { "1 file".to_owned() } else { format!("{n} files") }
}

pub fn verdict(d: &Diff) -> Verdict {
    let broken = d.missing.len() + d.emptied.len();
    if broken > 0 {
        let first = d.missing.first().or(d.emptied.first()).cloned().unwrap_or_default();
        let game_files = |n: usize| if n == 1 { "1 game file is".to_owned() } else { format!("{n} game files are") };
        let what = match (d.missing.len(), d.emptied.len()) {
            (m, 0) => format!("{} missing", game_files(m)),
            (0, e) => format!("{} empty", game_files(e)),
            (m, e) => format!("{} missing and {e} empty", game_files(m)),
        };
        return Verdict {
            warn: true,
            text: format!(
                "{what} since your last good run (first: {first}). Repair the game in the Xbox app: \
                 the game's menu, Manage, Files, Verify and repair."
            ),
        };
    }
    if d.changed > 0 {
        return Verdict {
            warn: false,
            text: format!(
                "The game was updated since your last good run ({} changed): the first start compiles \
                 shaders again, and a mod made for the old version may need its own update.",
                files(d.changed)
            ),
        };
    }
    Verdict { warn: false, text: format!("As they were at your last good run ({}).", files(d.kept)) }
}

/// Keeps the game folder's list now (after a good run): written whole,
/// then put in place in one step.
pub fn keep(root: &Path, folder: &Path) -> std::io::Result<()> {
    let entries = list(folder).ok_or_else(|| std::io::Error::other("the game folder could not be listed"))?;
    let path = file(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("tsv.part");
    std::fs::write(&part, to_text(folder, &entries))?;
    std::fs::rename(&part, &path)?;
    forget();
    Ok(())
}

/// The last check: the folder and the list's file it was of, and when.
type Last = (PathBuf, Option<std::time::SystemTime>, Instant, Option<Verdict>);
static LAST: Mutex<Option<Last>> = Mutex::new(None);

fn forget() {
    if let Ok(mut l) = LAST.lock() {
        *l = None;
    }
}

/// The check for `folder` against the kept list, none without a list (no
/// good run yet), for another folder, or when a folder cannot be listed.
/// Kept [`KEEP_FOR`] (the Ready check asks every 20 s), and done again at
/// once when the list is kept anew.
pub fn check(root: &Path, folder: &Path) -> Option<Verdict> {
    let path = file(root);
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if let Ok(l) = LAST.lock()
        && let Some((f, s, at, v)) = l.as_ref()
        && f == folder
        && *s == stamp
        && at.elapsed() < KEEP_FOR
    {
        return v.clone();
    }
    let v = (|| {
        let (kept_for, then) = parse(&crate::runs::read_text(&path))?;
        if Path::new(&kept_for) != folder {
            return None;
        }
        let now = list(folder)?;
        Some(verdict(&diff(&then, &now)))
    })();
    if let Ok(mut l) = LAST.lock() {
        *l = Some((folder.to_path_buf(), stamp, Instant::now(), v.clone()));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(path: &str, size: u64, written: u64) -> Entry {
        Entry { path: path.into(), size, written }
    }

    #[test]
    fn the_list_reads_back_and_a_stranger_file_is_not_one() {
        let list = vec![e("Content/a.pak", 10, 100), e("game.exe", 5, 7)];
        let text = to_text(Path::new("D:/Game/Content"), &list);
        assert_eq!(parse(&text), Some(("D:/Game/Content".to_owned(), list)));
        assert_eq!(parse("fps=144\n"), None);
        assert_eq!(parse(&format!("{HEADER}\tD:/G\nnot\ta number\tx\n")), None);
    }

    #[test]
    fn what_differs_is_counted_case_aside() {
        let then = vec![e("a.pak", 10, 1), e("B.pak", 20, 1), e("c.pak", 30, 1), e("d.pak", 40, 1), e("e.pak", 0, 1)];
        let now = vec![e("a.pak", 10, 1), e("b.PAK", 21, 2), e("d.pak", 0, 3), e("e.pak", 0, 1), e("new.pak", 1, 1)];
        let d = diff(&then, &now);
        assert_eq!(d, Diff { missing: vec!["c.pak".into()], emptied: vec!["d.pak".into()], changed: 1, added: 1, kept: 5 });
        let v = verdict(&d);
        assert!(v.warn);
        assert_eq!(
            v.text,
            "1 game file is missing and 1 empty since your last good run (first: c.pak). \
             Repair the game in the Xbox app: the game's menu, Manage, Files, Verify and repair."
        );
    }

    #[test]
    fn an_update_is_a_note_and_nothing_changed_says_so() {
        let then = vec![e("a.pak", 10, 1), e("b.pak", 20, 1)];
        let updated = vec![e("a.pak", 11, 2), e("b.pak", 20, 1), e("c.pak", 5, 2)];
        let v = verdict(&diff(&then, &updated));
        assert!(!v.warn);
        assert!(v.text.starts_with("The game was updated since your last good run (1 file changed)"), "{}", v.text);
        let same = verdict(&diff(&then, &then));
        assert_eq!(same, Verdict { warn: false, text: "As they were at your last good run (2 files).".into() });
        let gone = verdict(&diff(&then, &then[..1]));
        assert!(gone.text.starts_with("1 game file is missing since"), "{}", gone.text);
    }

    #[test]
    fn a_kept_list_is_checked_against_its_own_folder_only() {
        let base = std::env::temp_dir().join(format!("vicelarp-gamefiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, game) = (base.join("larp"), base.join("game"));
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(game.join("game.exe"), b"exe").unwrap();
        std::fs::write(game.join("data").join("a.pak"), b"pak").unwrap();
        assert_eq!(check(&root, &game), None, "no good run yet");
        keep(&root, &game).unwrap();
        assert!(!file(&root).with_extension("tsv.part").exists());
        assert_eq!(check(&root, &game).map(|v| v.warn), Some(false));
        let listed = parse(&std::fs::read_to_string(file(&root)).unwrap()).unwrap().1;
        assert_eq!(listed.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["data/a.pak", "game.exe"]);
        std::fs::remove_file(game.join("data").join("a.pak")).unwrap();
        // Kept a while: the change shows once the list is kept anew or
        // the check is forgotten.
        forget();
        let v = check(&root, &game).unwrap();
        assert!(v.warn && v.text.contains("data/a.pak"), "{}", v.text);
        assert_eq!(check(&root, &base.join("other")), None, "another folder: no check");
        let _ = std::fs::remove_dir_all(&base);
    }
}
