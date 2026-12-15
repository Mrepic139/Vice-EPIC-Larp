//! Save backups: a copy of the game's saves before every start, while playing
//! when the game has written a new save (`crate::timeline`), and on demand
//! from Tools; the newest [`KEEP`] kept.
//!
//! No script native can make the game save on command yet, so a copy taken
//! before each start is what keeps progress safe from a mod that misbehaves, a
//! crash mid-save or a change that can't be undone in game.
//!
//! The runtime keeps each title's saves in `<data>\<TITLEID>\saves` (eight hex
//! digits; `apps/larp/src/main.rs`). A backup goes beside them, in
//! `<data>\<TITLEID>\save-backups\<yyyymmdd-hhmmss>\`. Only folders named like
//! that are ever pruned, so nothing else in `save-backups` is touched.
//!
//! With a second folder chosen (`Settings::backup_mirror`, best on another
//! drive), each backup made is copied there too, whole, as
//! `<folder>\ViceLarp save backups\<TITLEID>\<yyyymmdd-hhmmss>\`, the newest
//! kept the same way ([`mirror_backup`]).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::Layout;

/// Backups kept per title; the oldest go first. Saves are small: forty is a
/// few sessions of saves made while playing.
pub const KEEP: usize = 40;

/// A file inside a backup folder that says why it was made ([`Kind`]); never
/// copied back into the saves.
pub const MARK: &str = ".larpcity-backup";

/// Why a backup was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Before the launcher started the game.
    BeforeStart,
    /// While playing, after the game wrote a new save.
    WhilePlaying,
    /// "Back up now".
    Manual,
    /// The saves as they were before a backup was restored over them.
    BeforeRestore,
    /// The saves as they were before saves found elsewhere were copied in.
    BeforeBringIn,
    /// The saves as they were before a mod from the library was installed
    /// (`crate::trial`): its checkpoint. The mod's name is in the mark too
    /// ([`note_of`]).
    BeforeMod,
    /// A backup without a mark: made by an older launcher.
    Older,
}

impl Kind {
    const ALL: [Kind; 7] = [
        Kind::BeforeStart,
        Kind::WhilePlaying,
        Kind::Manual,
        Kind::BeforeRestore,
        Kind::BeforeBringIn,
        Kind::BeforeMod,
        Kind::Older,
    ];

    /// Its word in [`MARK`].
    pub fn word(self) -> &'static str {
        match self {
            Kind::BeforeStart => "before-start",
            Kind::WhilePlaying => "while-playing",
            Kind::Manual => "manual",
            Kind::BeforeRestore => "before-restore",
            Kind::BeforeBringIn => "before-bring-in",
            Kind::BeforeMod => "before-mod",
            Kind::Older => "older",
        }
    }

    /// As the timeline names it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::BeforeStart => "Before start",
            Kind::WhilePlaying => "New save",
            Kind::Manual => "Backed up",
            Kind::BeforeRestore => "Before a restore",
            Kind::BeforeBringIn => "Before saves were brought in",
            Kind::BeforeMod => "Before installing a mod",
            Kind::Older => "Backup",
        }
    }

    /// The kind a backup folder's mark names; [`Kind::Older`] without one.
    pub fn of(backup: &Path) -> Kind {
        let Ok(text) = std::fs::read_to_string(backup.join(MARK)) else {
            return Kind::Older;
        };
        let word = text.lines().find_map(|l| l.strip_prefix("kind=")).unwrap_or("").trim();
        Kind::ALL.into_iter().find(|k| k.word() == word).unwrap_or(Kind::Older)
    }
}

/// Writes what a backup was made for into its mark, after its kind: the
/// name of the mod a [`Kind::BeforeMod`] checkpoint was taken for.
pub fn annotate(backup: &Path, note: &str) -> io::Result<()> {
    let kind = Kind::of(backup);
    let note: String = note.chars().filter(|c| !c.is_control()).take(80).collect();
    std::fs::write(backup.join(MARK), format!("kind={}\nfor={}\n", kind.word(), note.trim()))
}

/// What a backup's mark says it was made for ([`annotate`]); `None`
/// without one.
pub fn note_of(backup: &Path) -> Option<String> {
    let text = std::fs::read_to_string(backup.join(MARK)).ok()?;
    let note = text.lines().find_map(|l| l.strip_prefix("for="))?.trim();
    let note: String = note.chars().filter(|c| !c.is_control()).take(80).collect();
    (!note.is_empty()).then_some(note)
}

/// The data folder `larp.exe` will use: the last `LARP_DATA_DIR` in its
/// environment (a value under Tools → Advanced wins), else `Larp\data`.
pub fn data_dir(env: &[(String, String)], layout: &Layout) -> PathBuf {
    crate::config::env_path(env, "LARP_DATA_DIR", &layout.root).unwrap_or_else(|| layout.data())
}

/// A title's folder name: eight hex digits.
pub fn is_title_dir(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A backup folder's name, as [`crate::config::stamp`] writes it
/// (`yyyymmdd-hhmmss`), with an optional `-N` when two land in one second.
pub fn is_backup_name(name: &str) -> bool {
    let b = name.as_bytes();
    let stamp = b.len() >= 15
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'-'
        && b[9..15].iter().all(u8::is_ascii_digit);
    stamp
        && (b.len() == 15
            || (b.len() > 16 && b[15] == b'-' && b[16..].iter().all(u8::is_ascii_digit)))
}

/// Each title in `data` that has saves: `(title id, its saves folder)`.
pub fn titles_with_saves(data: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(data) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let saves = e.path().join("saves");
            (is_title_dir(&name) && has_files(&saves)).then_some((name, saves))
        })
        .collect();
    out.sort();
    out
}

/// Saves found outside the data folder in use, for when it has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    /// larp.exe's own data folder (`%LOCALAPPDATA%\larp\data`), which it uses
    /// when it is started without the launchers.
    LarpDefault(PathBuf),
    /// Another Larp folder (the one holding `data\`): the folder played from,
    /// when this one is a copy unzipped beside it or inside it.
    LarpFolder(PathBuf),
}

/// The most folders beside this Larp folder looked into for saves.
const SIBLINGS_MAX: usize = 256;

/// Where else this player's saves may be, for when `data` has none: larp.exe's
/// own default under `local_app_data`, the folder above `root` (a copy unzipped
/// inside the folder played from) and the folders beside `root` (unzipped next
/// to it). Only folders with saves, never `data` itself. Read-only.
pub fn saves_elsewhere(data: &Path, root: &Path, local_app_data: Option<&Path>) -> Vec<Elsewhere> {
    let mut out = Vec::new();
    if let Some(local) = local_app_data {
        let dir = local.join("larp").join("data");
        if dir != data && !titles_with_saves(&dir).is_empty() {
            out.push(Elsewhere::LarpDefault(dir));
        }
    }
    let Some(parent) = root.parent() else {
        return out;
    };
    let mut folders = vec![parent.to_owned()];
    if let Ok(rd) = std::fs::read_dir(parent) {
        let mut beside: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|p| p != root)
            .take(SIBLINGS_MAX)
            .collect();
        beside.sort();
        folders.extend(beside);
    }
    for folder in folders {
        let dir = folder.join("data");
        if dir != data && !titles_with_saves(&dir).is_empty() {
            out.push(Elsewhere::LarpFolder(folder));
        }
    }
    out
}

fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            e.file_type()
                .is_ok_and(|t| t.is_file() || (t.is_dir() && has_files(&e.path())))
        })
    })
}

/// What a backup did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Done {
    pub titles: usize,
    pub files: u64,
    pub bytes: u64,
    pub pruned: usize,
    /// Each new backup folder.
    pub folders: Vec<PathBuf>,
    /// Titles whose saves the newest backup holds already: not copied again.
    pub unchanged: usize,
    /// Each copy made in the second folder, and why one could not be.
    pub mirrored: Vec<PathBuf>,
    pub mirror_failed: Option<String>,
}

/// The second folder backups are copied to (`Settings::backup_mirror`),
/// none when off: set by the window as it reads or changes the setting.
static MIRROR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The folder the copies go in, inside the one chosen.
pub const MIRROR_DIR: &str = "ViceLarp save backups";

/// The second folder from now on (none: off). An empty or relative path
/// is off.
pub fn set_mirror(folder: Option<PathBuf>) {
    let folder = folder.filter(|f| f.is_absolute());
    *MIRROR.lock().unwrap_or_else(|e| e.into_inner()) = folder;
}

fn mirror_root() -> Option<PathBuf> {
    MIRROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Why `folder` cannot hold the second copy of the backups of the saves
/// in `data`: inside it (each backup would copy the copies), or the same
/// folder. None when it can.
pub fn mirror_refused(folder: &Path, data: &Path) -> Option<&'static str> {
    if !folder.is_absolute() {
        return Some("Choose a whole folder path, such as D:\\Backups");
    }
    let lower = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (f, d) = (lower(folder), lower(data));
    if f == d || f.starts_with(&format!("{d}\\")) {
        return Some("That folder is inside the game's saves: choose one outside them, best on another drive");
    }
    None
}

/// The backup `made` (of the title `title`) copied into `<folder>\`[`MIRROR_DIR`]`\<title>\`
/// under the same name (a `-N` one when that is taken), through a
/// `.partial-` folder, marked as `kind`; then the newest `keep` there kept.
/// The copy's folder.
pub fn mirror_backup(folder: &Path, title: &str, made: &Path, kind: Kind, keep: usize) -> io::Result<PathBuf> {
    let name = made
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| is_backup_name(n))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a backup folder"))?;
    if !is_title_dir(title) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a title folder"));
    }
    let root = folder.join(MIRROR_DIR).join(title);
    let mut dest = root.join(&name);
    let mut n = 2;
    while dest.exists() {
        dest = root.join(format!("{name}-{n}"));
        n += 1;
    }
    let tmp = root.join(format!(".partial-{name}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = copy_dir(made, &tmp)
        .and_then(|_| std::fs::write(tmp.join(MARK), format!("kind={}\n", kind.word())))
        .and_then(|()| std::fs::rename(&tmp, &dest));
    if let Err(e) = copied {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let kept = dest.file_name().map(|n| n.to_string_lossy().into_owned());
    let _ = prune_keeping(&root, keep, kept.as_deref());
    Ok(dest)
}

impl Done {
    pub fn describe(&self) -> String {
        if self.titles == 0 && self.unchanged > 0 {
            return "Saves unchanged since the newest backup: not copied again.".into();
        }
        if self.titles == 0 {
            return "No saves yet: nothing to back up.".into();
        }
        let mut s = format!(
            "Backed up {} save file{} ({}) to {}",
            self.files,
            if self.files == 1 { "" } else { "s" },
            crate::fmt::bytes(self.bytes),
            self.folders
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        if self.pruned > 0 {
            s.push_str(&format!(
                " ({} older backup{} removed, newest {KEEP} kept)",
                self.pruned,
                if self.pruned == 1 { "" } else { "s" }
            ));
        }
        if let Some(first) = self.mirrored.first().and_then(|p| p.parent()).and_then(Path::parent) {
            s.push_str(&format!(". A second copy is in {}", first.display()));
        }
        if let Some(why) = &self.mirror_failed {
            s.push_str(&format!(". The second copy could not be made: {why}"));
        }
        s
    }
}

/// Copy every title's saves into `save-backups\<stamp>` beside them, then keep
/// only the newest `keep` backups of each. Marked [`Kind::Manual`].
pub fn backup(data: &Path, stamp: &str, keep: usize) -> io::Result<Done> {
    backup_as(data, stamp, keep, Kind::Manual)
}

/// [`backup`], marked as `kind`.
pub fn backup_as(data: &Path, stamp: &str, keep: usize, kind: Kind) -> io::Result<Done> {
    let mut done = Done::default();
    for (_, saves) in titles_with_saves(data) {
        // Before a start, saves the newest backup holds already are not
        // copied again: each Play would add one more copy of the same.
        if kind == Kind::BeforeStart
            && crate::timeline::newest_backup(&saves).is_some_and(|b| crate::timeline::same_files(&saves, &b))
        {
            done.unchanged += 1;
            continue;
        }
        let one = backup_title(&saves, stamp, keep, kind)?;
        done.titles += 1;
        done.files += one.files;
        done.bytes += one.bytes;
        done.pruned += one.pruned;
        done.folders.extend(one.folders);
        done.mirrored.extend(one.mirrored);
        if one.mirror_failed.is_some() {
            done.mirror_failed = one.mirror_failed;
        }
    }
    Ok(done)
}

/// One title's `saves` folder into `save-backups\<stamp>` beside it (a `-N`
/// name when that one is taken), marked as `kind`, then the newest `keep`
/// kept. Copied to a `.partial-` folder first and renamed once whole.
pub fn backup_title(saves: &Path, stamp: &str, keep: usize, kind: Kind) -> io::Result<Done> {
    backup_title_to(saves, stamp, keep, kind, mirror_root().as_deref())
}

/// [`backup_title`], with `mirror` as the second folder (none: no copy).
fn backup_title_to(saves: &Path, stamp: &str, keep: usize, kind: Kind, mirror: Option<&Path>) -> io::Result<Done> {
    let parent = saves.parent().unwrap_or(saves);
    let root = parent.join("save-backups");
    let mut dest = root.join(stamp);
    let mut n = 2;
    while dest.exists() {
        dest = root.join(format!("{stamp}-{n}"));
        n += 1;
    }
    let tmp = root.join(format!(".partial-{stamp}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = copy_dir(saves, &tmp)
        .and_then(|n| std::fs::write(tmp.join(MARK), format!("kind={}\n", kind.word())).map(|()| n))
        .and_then(|n| std::fs::rename(&tmp, &dest).map(|()| n));
    let (files, bytes) = match copied {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    // The backup is made: one older that cannot be removed now does not
    // undo that, and the one just made is never the one to go (a clock set
    // back gives it the oldest name).
    let made = dest.file_name().map(|n| n.to_string_lossy().into_owned());
    let pruned = prune_keeping(&root, keep, made.as_deref()).unwrap_or(0);
    // The second copy: the backup stands whether or not it can be made.
    let (mut mirrored, mut mirror_failed) = (Vec::new(), None);
    let title = parent.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(folder) = mirror
        && mirror_refused(folder, parent).is_none()
    {
        match mirror_backup(folder, &title, &dest, kind, keep) {
            Ok(copy) => mirrored.push(copy),
            Err(e) => mirror_failed = Some(format!("{} ({e})", folder.display())),
        }
    }
    Ok(Done { titles: 1, files, bytes, pruned, folders: vec![dest], unchanged: 0, mirrored, mirror_failed })
}

/// Copies one file and returns its size as the copy has it.
///
/// `std::fs::copy`'s own count on Windows comes from the system's copy
/// progress callback, which not every Windows-compatible system calls (Wine
/// does not, and then it reads 0): the copy's size is taken from the file.
pub(crate) fn copy_file(src: &Path, dst: &Path) -> io::Result<u64> {
    std::fs::copy(src, dst)?;
    Ok(std::fs::metadata(dst)?.len())
}

/// Copy `src` into a new `dst`, recursively: `(files, bytes)`. A backup's
/// [`MARK`] is never copied.
pub(crate) fn copy_dir(src: &Path, dst: &Path) -> io::Result<(u64, u64)> {
    std::fs::create_dir_all(dst)?;
    let (mut files, mut bytes) = (0, 0);
    for e in std::fs::read_dir(src)? {
        let e = e?;
        if e.file_name() == MARK {
            continue;
        }
        let t = e.file_type()?;
        let to = dst.join(e.file_name());
        if t.is_dir() {
            let (f, b) = copy_dir(&e.path(), &to)?;
            files += f;
            bytes += b;
        } else if t.is_file() {
            bytes += copy_file(&e.path(), &to)?;
            files += 1;
        }
    }
    Ok((files, bytes))
}

/// Remove the oldest backup folders in `root` beyond `keep`; returns how many
/// went. Only names [`is_backup_name`] accepts are counted or removed.
///
/// Backups made while playing ([`Kind::WhilePlaying`]) are counted among
/// themselves, those made before a start ([`Kind::BeforeStart`]) among
/// themselves, the rest among themselves: a long session's many new saves,
/// or many starts, never push out the copies from before a restore or from
/// "Back up now", which are the ones to go back to when a save went bad.
pub fn prune(root: &Path, keep: usize) -> io::Result<usize> {
    prune_keeping(root, keep, None)
}

/// [`prune`], never removing `spare` (the backup just made). One that
/// cannot be removed is passed over; the rest are still tried.
pub fn prune_keeping(root: &Path, keep: usize, spare: Option<&str>) -> io::Result<usize> {
    let mut names: Vec<String> = std::fs::read_dir(root)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_backup_name(n))
        .collect();
    names.sort_by(|a, b| backup_order(a).cmp(&backup_order(b)));
    let (mut playing, mut starts, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for n in names {
        match Kind::of(&root.join(&n)) {
            Kind::WhilePlaying => playing.push(n),
            Kind::BeforeStart => starts.push(n),
            _ => rest.push(n),
        }
    }
    let mut gone = 0;
    for group in [playing, starts, rest] {
        let extra = group.len().saturating_sub(keep);
        for n in group.iter().filter(|n| Some(n.as_str()) != spare).take(extra) {
            if std::fs::remove_dir_all(root.join(n)).is_ok() {
                gone += 1;
            }
        }
    }
    Ok(gone)
}

/// Sort key: the stamp, then the `-N` suffix as a number (`…-10` after `…-9`).
pub(crate) fn backup_order(name: &str) -> (&str, u32) {
    let n = name.get(16..).and_then(|s| s.parse().ok()).unwrap_or(1);
    (&name[..15], n)
}

#[cfg(test)]
mod mirror_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vicelarp-mirror-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_inside_the_saves_is_refused() {
        let data = Path::new(if cfg!(windows) { r"C:\Larp\data" } else { "/larp/data" });
        let inside = data.join("00000001").join("x");
        assert!(mirror_refused(&inside, data).is_some());
        assert!(mirror_refused(data, data).is_some());
        assert!(mirror_refused(Path::new("relative"), data).is_some());
        let beside = data.parent().unwrap().join("data-copies");
        assert_eq!(mirror_refused(&beside, data), None, "a name that only starts the same");
        let other = Path::new(if cfg!(windows) { r"D:\Backups" } else { "/mnt/d/Backups" });
        assert_eq!(mirror_refused(other, data), None);
    }

    #[test]
    fn each_backup_is_copied_whole_to_the_second_folder_and_the_newest_kept() {
        let base = scratch("copy");
        let saves = base.join("data").join("4D5307E6").join("saves");
        std::fs::create_dir_all(saves.join("slot")).unwrap();
        std::fs::write(saves.join("slot").join("a.sav"), b"progress").unwrap();
        let second = base.join("other-drive");
        let stamps = ["20261215-100000", "20261215-110000", "20261215-120000"];
        for stamp in stamps {
            let done = backup_title_to(&saves, stamp, 2, Kind::Manual, Some(&second)).unwrap();
            assert_eq!(done.mirror_failed, None);
            assert_eq!(done.mirrored.len(), 1);
            assert!(done.describe().contains("A second copy is in"), "{}", done.describe());
        }
        let root = second.join(MIRROR_DIR).join("4D5307E6");
        let mut kept: Vec<String> =
            std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        kept.sort();
        assert_eq!(kept, ["20261215-110000", "20261215-120000"], "the newest two, no partial left");
        let copy = root.join("20261215-120000");
        assert_eq!(std::fs::read(copy.join("slot").join("a.sav")).unwrap(), b"progress");
        assert_eq!(std::fs::read_to_string(copy.join(MARK)).unwrap(), "kind=manual\n");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_second_folder_that_fails_leaves_the_backup_made() {
        let base = scratch("fail");
        let saves = base.join("data").join("4D5307E6").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("a.sav"), b"x").unwrap();
        // A file where the folder should be: nothing can be made under it.
        let blocked = base.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let done = mirror_backup(&blocked, "4D5307E6", &saves, Kind::Manual, 40);
        assert!(done.is_err(), "not a backup folder's name");
        let made = backup_title_to(&saves, "20261215-130000", 40, Kind::Manual, Some(&blocked)).unwrap();
        assert!(made.folders[0].join("a.sav").is_file(), "the backup stands");
        assert!(made.mirrored.is_empty());
        assert!(made.describe().contains("The second copy could not be made"), "{}", made.describe());
        let failed = mirror_backup(&blocked, "4D5307E6", &made.folders[0], Kind::Manual, 40);
        assert!(failed.is_err());
        assert!(mirror_backup(&base, "not-hex", &made.folders[0], Kind::Manual, 40).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("larpcity-saves-{tag}-{}", std::process::id()));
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

    fn save_in(data: &Path) {
        let saves = data.join("5E1A2B3C").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("slot0.sav"), b"3%").unwrap();
    }

    #[test]
    fn saves_left_in_the_folder_played_from_are_found_from_an_unzipped_copy() {
        let t = Temp::new("elsewhere");
        let old = t.0.join("Larp");
        let fresh = t.0.join("LarpCity-V2");
        let inside = old.join("LarpCity-V2");
        let local = t.0.join("AppData").join("Local");
        save_in(&old.join("data"));
        std::fs::create_dir_all(fresh.join("data")).unwrap();
        std::fs::create_dir_all(inside.join("data")).unwrap();
        // Unzipped beside the folder played from.
        assert_eq!(
            saves_elsewhere(&fresh.join("data"), &fresh, Some(&local)),
            vec![Elsewhere::LarpFolder(old.clone())]
        );
        // Unzipped inside it.
        assert_eq!(
            saves_elsewhere(&inside.join("data"), &inside, Some(&local)),
            vec![Elsewhere::LarpFolder(old.clone())]
        );
        // larp.exe started without the launchers kept them in its own folder.
        save_in(&local.join("larp").join("data"));
        assert_eq!(
            saves_elsewhere(&fresh.join("data"), &fresh, Some(&local))[0],
            Elsewhere::LarpDefault(local.join("larp").join("data"))
        );
        // The folder in use is never reported as elsewhere, nor one without saves.
        assert!(saves_elsewhere(&old.join("data"), &old, None).is_empty());
    }

    #[test]
    fn names_are_recognised() {
        assert!(is_title_dir("5E1A2B3C"));
        assert!(is_title_dir("abcdef01"));
        assert!(!is_title_dir("5E1A2B3"));
        assert!(!is_title_dir("5E1A2B3G"));
        assert!(is_backup_name("20261210-141500"));
        assert!(is_backup_name("20261210-141500-2"));
        assert!(is_backup_name("20261210-141500-12"));
        assert!(!is_backup_name("20261210-141500-"));
        assert!(!is_backup_name("20261210_141500"));
        assert!(!is_backup_name("my saves"));
        assert!(!is_backup_name(".partial-20261210-141500"));
    }

    #[test]
    fn the_data_folder_follows_the_last_environment_value() {
        let layout = Layout {
            root: PathBuf::from("L"),
            larp_exe: PathBuf::from("L").join("bin").join("larp.exe"),
        };
        assert_eq!(data_dir(&[], &layout), PathBuf::from("L").join("data"));
        let abs = if cfg!(windows) { "D:\\Saves" } else { "/saves" };
        let mut env = vec![
            ("LARP_DATA_DIR".to_owned(), "first".to_owned()),
            ("larp_data_dir".to_owned(), format!(" \"{abs}\" ")),
        ];
        assert_eq!(data_dir(&env, &layout), PathBuf::from(abs));
        // A blank one last is what the game gets: none, so its own folder.
        env.push(("LARP_DATA_DIR".to_owned(), "  ".to_owned()));
        assert_eq!(data_dir(&env, &layout), PathBuf::from("L").join("data"));
    }

    #[test]
    fn backups_made_while_playing_never_push_out_the_others() {
        let t = Temp::new("prune-kinds");
        let saves = t.0.join("T").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("a.sav"), b"x").unwrap();
        backup_title(&saves, "20261210-090000", 2, Kind::BeforeStart).unwrap();
        backup_title(&saves, "20261210-091000", 2, Kind::Manual).unwrap();
        // A long session: many new saves, each backed up while playing.
        for m in 0..5 {
            backup_title(&saves, &format!("20261210-10{m}000"), 2, Kind::WhilePlaying).unwrap();
        }
        let root = t.0.join("T").join("save-backups");
        let mut left: Vec<(String, Kind)> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), Kind::of(&e.path())))
            .collect();
        left.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            left,
            vec![
                ("20261210-090000".to_owned(), Kind::BeforeStart),
                ("20261210-091000".to_owned(), Kind::Manual),
                ("20261210-103000".to_owned(), Kind::WhilePlaying),
                ("20261210-104000".to_owned(), Kind::WhilePlaying),
            ]
        );
        // Starts are pruned among themselves: a manual backup never goes
        // for them.
        backup_title(&saves, "20261210-110000", 2, Kind::BeforeStart).unwrap();
        backup_title(&saves, "20261210-120000", 2, Kind::BeforeStart).unwrap();
        assert!(!root.join("20261210-090000").exists());
        for kept in ["20261210-091000", "20261210-110000", "20261210-120000"] {
            assert!(root.join(kept).exists(), "{kept}");
        }
    }

    #[test]
    fn the_backup_just_made_stays_when_the_clock_went_back() {
        let t = Temp::new("prune-clock");
        let saves = t.0.join("T").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("a.sav"), b"x").unwrap();
        backup_title(&saves, "20261210-100000", 2, Kind::Manual).unwrap();
        backup_title(&saves, "20261210-110000", 2, Kind::Manual).unwrap();
        // The PC's clock set back a day: the new one has the oldest name.
        let done = backup_title(&saves, "20261209-090000", 2, Kind::Manual).unwrap();
        let root = t.0.join("T").join("save-backups");
        assert!(root.join("20261209-090000").exists(), "the one just made stays");
        assert_eq!(done.pruned, 1);
        assert!(!root.join("20261210-100000").exists());
        assert!(root.join("20261210-110000").exists());
    }

    #[test]
    fn a_start_with_the_saves_unchanged_adds_no_copy() {
        let t = Temp::new("unchanged");
        let data = &t.0;
        let saves = data.join("1A2B3C4D").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("slot0.sav"), b"day one").unwrap();
        let first = backup_as(data, "20261210-100000", KEEP, Kind::BeforeStart).unwrap();
        assert_eq!((first.titles, first.unchanged), (1, 0));
        let again = backup_as(data, "20261210-110000", KEEP, Kind::BeforeStart).unwrap();
        assert_eq!((again.titles, again.unchanged), (0, 1));
        assert!(again.describe().contains("unchanged"), "{}", again.describe());
        let root = data.join("1A2B3C4D").join("save-backups");
        assert!(!root.join("20261210-110000").exists());
        // "Back up now" always copies.
        let manual = backup(data, "20261210-111500", KEEP).unwrap();
        assert_eq!(manual.titles, 1);
        // A new save: the next start copies it.
        std::fs::write(saves.join("slot0.sav"), b"day two").unwrap();
        let next = backup_as(data, "20261210-120000", KEEP, Kind::BeforeStart).unwrap();
        assert_eq!((next.titles, next.unchanged), (1, 0));
        assert!(root.join("20261210-120000").exists());
    }

    #[test]
    fn a_backup_copies_each_titles_saves_and_keeps_the_newest() {
        let t = Temp::new("backup");
        let data = &t.0;
        let saves = data.join("1A2B3C4D").join("saves");
        std::fs::create_dir_all(saves.join("slot1")).unwrap();
        std::fs::write(saves.join("profile.bin"), b"12345").unwrap();
        std::fs::write(saves.join("slot1").join("data.sav"), b"abc").unwrap();
        // A title with no saves and a folder that isn't a title are skipped.
        std::fs::create_dir_all(data.join("00000001").join("saves")).unwrap();
        std::fs::create_dir_all(data.join("notatitle").join("saves")).unwrap();
        std::fs::write(data.join("notatitle").join("saves").join("x"), b"x").unwrap();

        let done = backup(data, "20261210-100000", 2).unwrap();
        assert_eq!(done.titles, 1);
        assert_eq!((done.files, done.bytes), (2, 8));
        let first = data.join("1A2B3C4D").join("save-backups").join("20261210-100000");
        assert_eq!(done.folders, vec![first.clone()]);
        assert_eq!(std::fs::read(first.join("slot1").join("data.sav")).unwrap(), b"abc");

        // Same second again: a -2 folder, not an overwrite.
        let again = backup(data, "20261210-100000", 2).unwrap();
        assert_eq!(again.folders[0].file_name().unwrap(), "20261210-100000-2");

        // A third backup prunes the oldest; a folder of the player's own stays.
        let mine = data.join("1A2B3C4D").join("save-backups").join("before boss");
        std::fs::create_dir_all(&mine).unwrap();
        let third = backup(data, "20261211-090000", 2).unwrap();
        assert_eq!(third.pruned, 1);
        assert!(!first.exists(), "the oldest went");
        assert!(mine.exists(), "not a backup name: left alone");
        let root = data.join("1A2B3C4D").join("save-backups");
        assert!(root.join("20261210-100000-2").exists());
        assert!(root.join("20261211-090000").exists());
        assert!(third.describe().contains("1 older backup removed"));
    }

    #[test]
    fn no_saves_means_nothing_to_do() {
        let t = Temp::new("empty");
        let done = backup(&t.0, "20261210-100000", KEEP).unwrap();
        assert_eq!(done, Done::default());
        assert_eq!(done.describe(), "No saves yet: nothing to back up.");
        assert!(backup(&t.0.join("missing"), "20261210-100000", KEEP).unwrap().folders.is_empty());
    }

    #[test]
    fn suffixes_sort_as_numbers() {
        let mut v = vec!["20261210-100000-10", "20261210-100000-9", "20261210-100000", "20261209-235959"];
        v.sort_by(|a, b| backup_order(a).cmp(&backup_order(b)));
        assert_eq!(v, ["20261209-235959", "20261210-100000", "20261210-100000-9", "20261210-100000-10"]);
    }

    #[test]
    fn a_mod_checkpoint_is_marked_with_its_mod_and_not_pruned_by_starts() {
        let t = Temp::new("before-mod");
        let saves = t.0.join("AAAAAAAA").join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("slot0.sav"), b"one").unwrap();
        let done = backup_as(&t.0, "20261201-100000", KEEP, Kind::BeforeMod).unwrap();
        let folder = done.folders[0].clone();
        assert_eq!(Kind::of(&folder), Kind::BeforeMod);
        assert_eq!(note_of(&folder), None);
        annotate(&folder, "Palm\tMenu\n").unwrap();
        assert_eq!(Kind::of(&folder), Kind::BeforeMod);
        assert_eq!(note_of(&folder).as_deref(), Some("PalmMenu"));
        assert_eq!(Kind::BeforeMod.label(), "Before installing a mod");
        // The mark is never copied back into the saves, and many starts do not push it out.
        for i in 0..5 {
            std::fs::write(saves.join("slot0.sav"), format!("start {i}")).unwrap();
            backup_as(&t.0, &format!("2026120{}-110000", i + 2), 2, Kind::BeforeStart).unwrap();
        }
        assert!(folder.is_dir());
        assert_eq!(note_of(&folder).as_deref(), Some("PalmMenu"));
    }
}
