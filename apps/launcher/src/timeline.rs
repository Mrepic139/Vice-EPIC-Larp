//! The save timeline: every backup of a title's saves, newest first, any of
//! which can be put back; and the watch that, while the game runs, takes a
//! backup each time the game has written a new save.
//!
//! The backups are the ones `crate::saves` makes (`save-backups\<stamp>`
//! beside each title's `saves`), so the timeline adds no second store: the
//! watch makes them with [`Kind::WhilePlaying`], and a restore first makes one
//! of the saves it replaces ([`Kind::BeforeRestore`]). Nothing a restore
//! replaces is lost.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::saves::{self, Kind};

/// A backup on the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The title's id (its folder's name).
    pub title: String,
    /// The backup folder.
    pub dir: PathBuf,
    /// Its name: `yyyymmdd-hhmmss` (UTC), maybe with `-N`.
    pub name: String,
    /// When it was made (Unix seconds), from its name.
    pub made: Option<u64>,
    pub kind: Kind,
    pub files: u64,
    pub bytes: u64,
}

/// Every backup of every title in `data`, newest first.
pub fn entries(data: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(data) else {
        return out;
    };
    for title in rd.flatten() {
        let id = title.file_name().to_string_lossy().into_owned();
        if !saves::is_title_dir(&id) {
            continue;
        }
        let Ok(backups) = std::fs::read_dir(title.path().join("save-backups")) else {
            continue;
        };
        for b in backups.flatten() {
            let name = b.file_name().to_string_lossy().into_owned();
            if !saves::is_backup_name(&name) || !b.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let dir = b.path();
            let (files, bytes) = size(&dir);
            out.push(Entry {
                title: id.clone(),
                made: stamp_secs(&name),
                kind: Kind::of(&dir),
                name,
                dir,
                files,
                bytes,
            });
        }
    }
    out.sort_by(|a, b| {
        saves::backup_order(&b.name)
            .cmp(&saves::backup_order(&a.name))
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}

/// Files and bytes in a folder, its [`saves::MARK`] left out.
fn size(dir: &Path) -> (u64, u64) {
    let mut files = 0;
    let mut bytes = 0;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for e in rd.flatten() {
        if e.file_name() == saves::MARK {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() => {
                let (f, b) = size(&e.path());
                files += f;
                bytes += b;
            }
            Ok(t) if t.is_file() => {
                files += 1;
                bytes += e.metadata().map_or(0, |m| m.len());
            }
            _ => {}
        }
    }
    (files, bytes)
}

/// The Unix seconds a backup name's `yyyymmdd-hhmmss` stands for (UTC, as
/// `crate::config::stamp` writes it).
pub fn stamp_secs(name: &str) -> Option<u64> {
    let digits = |r: std::ops::Range<usize>| name.get(r)?.parse::<i64>().ok();
    if !saves::is_backup_name(name) {
        return None;
    }
    let (y, m, d) = (digits(0..4)?, digits(4..6)?, digits(6..8)?);
    let (hh, mm, ss) = (digits(9..11)?, digits(11..13)?, digits(13..15)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Howard Hinnant's days_from_civil, the inverse of `config::stamp`.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss).ok()
}

/// What a restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub files: u64,
    /// The backup of the saves it replaced, if there were any.
    pub kept: Option<PathBuf>,
}

impl Restored {
    pub fn describe(&self, entry: &Entry) -> String {
        let mut s = format!(
            "Put back the {} save file{} from {}.",
            self.files,
            if self.files == 1 { "" } else { "s" },
            entry.name
        );
        if let Some(kept) = &self.kept {
            s.push_str(&format!(" The saves it replaced are backed up in {}.", kept.display()));
        }
        s
    }
}

/// Puts `entry` back as its title's saves (`<data>\<title>\saves`). The
/// backup is copied in beside them first; then the saves there now are backed
/// up ([`Kind::BeforeRestore`]); then the two are swapped by renames. If the
/// swap fails the saves are put back as they were. Old backups are pruned
/// only once the swap is done: before it, pruning could remove `entry`
/// itself, and a failed swap would then lose it. Only for a closed game.
pub fn restore(entry: &Entry, data: &Path, stamp: &str, keep: usize) -> io::Result<Restored> {
    let title = data.join(&entry.title);
    let saves_dir = title.join("saves");
    let incoming = title.join(format!(".restoring-{stamp}"));
    let _ = std::fs::remove_dir_all(&incoming);
    // Copied first, and the backup below does not prune: `entry` stays
    // until the swap is done.
    let (files, _) = match saves::copy_dir(&entry.dir, &incoming) {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&incoming);
            return Err(io::Error::new(e.kind(), format!("{e}: the backup could not be read, so nothing was changed")));
        }
    };
    let kept = if has_any(&saves_dir) {
        match saves::backup_title(&saves_dir, stamp, usize::MAX, Kind::BeforeRestore) {
            Ok(done) => done.folders.into_iter().next(),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&incoming);
                return Err(io::Error::new(
                    e.kind(),
                    format!("{e}: the saves there now could not be backed up, so nothing was changed"),
                ));
            }
        }
    } else {
        None
    };
    let replaced = title.join(format!(".replaced-{stamp}"));
    let _ = std::fs::remove_dir_all(&replaced);
    let moved_aside = saves_dir.exists();
    if moved_aside && let Err(e) = std::fs::rename(&saves_dir, &replaced) {
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(io::Error::new(
            e.kind(),
            format!("{e}: the saves folder is in use (is the game still running?), so nothing was changed"),
        ));
    }
    if let Err(e) = std::fs::rename(&incoming, &saves_dir) {
        if moved_aside {
            let _ = std::fs::rename(&replaced, &saves_dir);
        }
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(io::Error::new(e.kind(), format!("{e}: the saves were left as they were")));
    }
    // Its contents are in `kept`.
    let _ = std::fs::remove_dir_all(&replaced);
    // The oldest beyond `keep` go now; a failure here changes nothing restored.
    let _ = saves::prune(&title.join("save-backups"), keep);
    Ok(Restored { files, kept })
}

fn has_any(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut rd| rd.next().is_some())
}

/// A folder's files as `(path inside it, length, modified)`, sorted: what
/// [`Watch`] compares between looks.
fn fingerprint(dir: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, u64, Option<SystemTime>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(base, &e.path(), out),
                Ok(t) if t.is_file() => {
                    let meta = e.metadata().ok();
                    let rel = e.path().strip_prefix(base).map(Path::to_path_buf).unwrap_or_default();
                    out.push((rel, meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok())));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Whether two folders hold the same files with the same bytes (a backup's
/// [`saves::MARK`] left out).
pub fn same_files(a: &Path, b: &Path) -> bool {
    fn names(dir: &Path) -> Option<Vec<(std::ffi::OsString, bool)>> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_name() != saves::MARK)
            .map(|e| (e.file_name(), e.file_type().is_ok_and(|t| t.is_dir())))
            .collect();
        v.sort();
        Some(v)
    }
    let (Some(x), Some(y)) = (names(a), names(b)) else {
        return false;
    };
    x == y
        && x.iter().all(|(name, is_dir)| {
            let (pa, pb) = (a.join(name), b.join(name));
            if *is_dir {
                same_files(&pa, &pb)
            } else {
                match (std::fs::metadata(&pa), std::fs::metadata(&pb)) {
                    (Ok(ma), Ok(mb)) if ma.len() == mb.len() => {
                        std::fs::read(&pa).ok().is_some_and(|da| std::fs::read(&pb).ok().is_some_and(|db| da == db))
                    }
                    _ => false,
                }
            }
        })
}

/// While the game runs: looks at each title's saves every few seconds, and
/// once they have changed and then stayed the same for one more look (the
/// game has finished writing), backs them up as [`Kind::WhilePlaying`],
/// unless they are the same as the newest backup.
pub struct Watch {
    data: PathBuf,
    titles: Vec<Seen>,
}

struct Seen {
    saves: PathBuf,
    /// The files when last backed up (or when the watch began).
    kept: Vec<(PathBuf, u64, Option<SystemTime>)>,
    /// A change seen at the last look, not yet seen to hold.
    pending: Option<Vec<(PathBuf, u64, Option<SystemTime>)>>,
}

impl Watch {
    /// Begins with the saves as they are now: only a change from here is kept.
    pub fn new(data: &Path) -> Watch {
        let titles = saves::titles_with_saves(data)
            .into_iter()
            .map(|(_, saves)| Seen { kept: fingerprint(&saves), saves, pending: None })
            .collect();
        Watch { data: data.to_owned(), titles }
    }

    /// One look. Returns a line for the log for each backup made (or failed).
    pub fn look(&mut self, stamp: &str, keep: usize) -> Vec<String> {
        // A title whose first save appears while playing.
        for (_, saves) in saves::titles_with_saves(&self.data) {
            if !self.titles.iter().any(|s| s.saves == saves) {
                self.titles.push(Seen { saves, kept: Vec::new(), pending: None });
            }
        }
        let mut lines = Vec::new();
        for seen in &mut self.titles {
            let now = fingerprint(&seen.saves);
            if now == seen.kept || now.is_empty() {
                seen.pending = None;
                continue;
            }
            if seen.pending.as_ref() != Some(&now) {
                // Changed since the last look: wait for it to hold.
                seen.pending = Some(now);
                continue;
            }
            seen.pending = None;
            let newest = newest_backup(&seen.saves);
            if newest.as_deref().is_some_and(|b| same_files(&seen.saves, b)) {
                seen.kept = now;
                continue;
            }
            match saves::backup_title(&seen.saves, stamp, keep, Kind::WhilePlaying) {
                Ok(done) => {
                    seen.kept = now;
                    lines.push(format!(
                        "[launcher] new save backed up ({} file{}, {}) to {}",
                        done.files,
                        if done.files == 1 { "" } else { "s" },
                        crate::fmt::bytes(done.bytes),
                        done.folders.first().map_or_else(String::new, |p| p.display().to_string())
                    ));
                }
                Err(e) => {
                    // Not retried until the saves change again.
                    seen.kept = now;
                    lines.push(format!("[launcher] a new save could not be backed up: {e}"));
                }
            }
        }
        lines
    }
}

/// The newest backup folder beside a title's `saves`.
pub(crate) fn newest_backup(saves_dir: &Path) -> Option<PathBuf> {
    let root = saves_dir.parent()?.join("save-backups");
    std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| saves::is_backup_name(n))
        .max_by(|a, b| saves::backup_order(a).cmp(&saves::backup_order(b)))
        .map(|n| root.join(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("larpcity-timeline-{tag}-{}", std::process::id()));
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

    const T: &str = "1A2B3C4D";

    fn write_save(data: &Path, slot: &str, bytes: &[u8]) -> PathBuf {
        let saves = data.join(T).join("saves");
        std::fs::create_dir_all(saves.join("slots")).unwrap();
        std::fs::write(saves.join("slots").join(slot), bytes).unwrap();
        saves
    }

    #[test]
    fn stamps_read_back_as_the_seconds_they_were_written_from() {
        for secs in [0u64, 951_782_400, 1_765_461_600, 1_796_000_123, 4_102_444_799] {
            let name = crate::config::stamp(secs);
            assert_eq!(stamp_secs(&name), Some(secs), "{name}");
            assert_eq!(stamp_secs(&format!("{name}-3")), Some(secs));
        }
        assert_eq!(stamp_secs("20261399-000000"), None);
        assert_eq!(stamp_secs("before boss"), None);
    }

    #[test]
    fn the_timeline_lists_backups_newest_first_with_why_they_were_made() {
        let t = Temp::new("list");
        let saves = write_save(&t.0, "a.sav", b"one");
        saves::backup_title(&saves, "20261210-100000", 40, Kind::BeforeStart).unwrap();
        write_save(&t.0, "a.sav", b"two!");
        saves::backup_title(&saves, "20261210-110000", 40, Kind::WhilePlaying).unwrap();
        // A backup an older launcher made has no mark.
        let older = t.0.join(T).join("save-backups").join("20261201-090000");
        std::fs::create_dir_all(&older).unwrap();
        std::fs::write(older.join("a.sav"), b"x").unwrap();
        // A folder of the player's own is not a backup.
        std::fs::create_dir_all(t.0.join(T).join("save-backups").join("mine")).unwrap();

        let list = entries(&t.0);
        let names: Vec<_> = list.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(
            names,
            [
                ("20261210-110000", Kind::WhilePlaying),
                ("20261210-100000", Kind::BeforeStart),
                ("20261201-090000", Kind::Older)
            ]
        );
        // The mark is not counted as a save file.
        assert_eq!((list[0].files, list[0].bytes), (1, 4));
        assert_eq!(list[0].made, stamp_secs("20261210-110000"));
    }

    #[test]
    fn a_restore_puts_a_backup_back_and_keeps_the_saves_it_replaced() {
        let t = Temp::new("restore");
        let saves = write_save(&t.0, "a.sav", b"early");
        saves::backup_title(&saves, "20261210-100000", 40, Kind::BeforeStart).unwrap();
        write_save(&t.0, "a.sav", b"later");
        write_save(&t.0, "b.sav", b"new slot");

        let early = entries(&t.0).into_iter().find(|e| e.name == "20261210-100000").unwrap();
        let done = restore(&early, &t.0, "20261210-120000", 40).unwrap();
        assert_eq!(done.files, 1);
        assert_eq!(std::fs::read(saves.join("slots").join("a.sav")).unwrap(), b"early");
        assert!(!saves.join("slots").join("b.sav").exists(), "the restored saves are exactly the backup");
        assert!(!saves.join(saves::MARK).exists(), "the mark is not copied back");

        let kept = done.kept.clone().unwrap();
        assert_eq!(Kind::of(&kept), Kind::BeforeRestore);
        assert_eq!(std::fs::read(kept.join("slots").join("b.sav")).unwrap(), b"new slot");
        assert!(done.describe(&early).contains("backed up in"));
        // Nothing is left beside the saves.
        let leftovers: Vec<_> = std::fs::read_dir(t.0.join(T))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn restoring_the_oldest_backup_works_even_when_the_new_backup_prunes_it() {
        let t = Temp::new("prune");
        let saves = write_save(&t.0, "a.sav", b"first");
        saves::backup_title(&saves, "20261210-100000", 1, Kind::Manual).unwrap();
        write_save(&t.0, "a.sav", b"second");
        let first = entries(&t.0).remove(0);
        // keep = 1: the backup of the current saves removes `first`.
        let done = restore(&first, &t.0, "20261210-110000", 1).unwrap();
        assert!(!first.dir.exists());
        assert_eq!(std::fs::read(saves.join("slots").join("a.sav")).unwrap(), b"first");
        assert!(done.kept.is_some());
    }

    #[test]
    fn a_restore_with_no_saves_there_just_puts_the_backup_in() {
        let t = Temp::new("empty");
        let saves = write_save(&t.0, "a.sav", b"x");
        saves::backup_title(&saves, "20261210-100000", 40, Kind::Manual).unwrap();
        std::fs::remove_dir_all(&saves).unwrap();
        let e = entries(&t.0).remove(0);
        let done = restore(&e, &t.0, "20261210-110000", 40).unwrap();
        assert_eq!(done.kept, None);
        assert_eq!(std::fs::read(saves.join("slots").join("a.sav")).unwrap(), b"x");
    }

    #[test]
    fn the_watch_backs_up_a_new_save_once_it_stops_changing() {
        let t = Temp::new("watch");
        let saves = write_save(&t.0, "a.sav", b"start");
        saves::backup_title(&saves, "20261210-100000", 40, Kind::BeforeStart).unwrap();
        let mut w = Watch::new(&t.0);
        // Nothing changed: nothing made.
        assert!(w.look("20261210-100005", 40).is_empty());
        // The game writes: the first look sees it change, the next sees it hold.
        write_save(&t.0, "a.sav", b"after mission");
        assert!(w.look("20261210-100010", 40).is_empty());
        let lines = w.look("20261210-100015", 40);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let list = entries(&t.0);
        assert_eq!((list[0].name.as_str(), list[0].kind), ("20261210-100015", Kind::WhilePlaying));
        // Still the same: no second copy.
        assert!(w.look("20261210-100020", 40).is_empty());
        assert!(w.look("20261210-100025", 40).is_empty());
        assert_eq!(entries(&t.0).len(), 2);
    }

    #[test]
    fn the_watch_skips_a_change_back_to_what_the_newest_backup_holds() {
        let t = Temp::new("same");
        let saves = write_save(&t.0, "a.sav", b"v1");
        let mut w = Watch::new(&t.0);
        saves::backup_title(&saves, "20261210-100000", 40, Kind::BeforeStart).unwrap();
        // Rewritten with the same bytes (a new modified time).
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_save(&t.0, "a.sav", b"v1");
        w.look("20261210-100005", 40);
        w.look("20261210-100010", 40);
        assert_eq!(entries(&t.0).len(), 1, "identical to the newest backup: not kept twice");
    }

    #[test]
    fn same_files_compares_bytes_and_ignores_the_mark() {
        let t = Temp::new("same-files");
        let a = t.0.join("a");
        let b = t.0.join("b");
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
            std::fs::write(d.join("sub").join("x"), b"123").unwrap();
        }
        std::fs::write(b.join(saves::MARK), b"kind=manual\n").unwrap();
        assert!(same_files(&a, &b));
        std::fs::write(b.join("sub").join("x"), b"124").unwrap();
        assert!(!same_files(&a, &b));
        assert!(!same_files(&a, &t.0.join("missing")));
    }
}
