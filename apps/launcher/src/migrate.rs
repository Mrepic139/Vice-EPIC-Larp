//! Moving in: `ViceLarp.exe` started in a Larp folder whose data folder has no
//! saves, with saves elsewhere (`crate::saves::saves_elsewhere`: the Larp folder
//! played from, this one a copy unzipped beside it or inside it, or larp.exe's own
//! default folder), brings what that place holds over by itself, once:
//!
//! - first, before the window reads anything ([`quick`]): each title's folder
//!   (saves, the layer's `settings.ini`, persistent storage; not `save-backups`),
//!   and `launcher.ini`, `controls.ini` and `game-dir.txt` where this folder has
//!   none;
//! - then, on a thread ([`slow`]): the compiled shaders and pipelines (`cache\`)
//!   and the mods (`mods\`), only the files this folder does not have, each copied
//!   under a temporary name and renamed, so a stop halfway leaves no torn file.
//!
//! Copies only: the other folder is never changed. A title folder here is
//! written over (this data folder has no saves: what is here is a first start's),
//! nothing else is. [`MARK`] records where it moved in from, and that it finished:
//! a launcher closed during the copy goes on at its next start.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use crate::config::{Layout, Settings};
use crate::saves::{self, Elsewhere};

/// Beside `ViceLarp.exe`: where this folder moved in from, then `done`.
pub const MARK: &str = "moved-in.txt";

/// The files of a Larp folder's root brought over where this folder has none.
const ROOT_FILES: [&str; 3] = ["launcher.ini", "controls.ini", "game-dir.txt"];

/// A place to move in from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// What the player is shown: the Larp folder, or larp.exe's data folder.
    pub shown: PathBuf,
    /// Its data folder (one folder per title).
    pub data: PathBuf,
    /// Its shader and pipeline cache.
    pub cache: PathBuf,
    /// Its mods folder, for a Larp folder.
    pub mods: Option<PathBuf>,
    /// Its root, whose [`ROOT_FILES`] come along, for a Larp folder.
    pub root: Option<PathBuf>,
}

impl Source {
    fn of(e: &Elsewhere) -> Self {
        match e {
            Elsewhere::LarpFolder(folder) => Source {
                shown: folder.clone(),
                data: folder.join("data"),
                cache: folder.join("cache"),
                mods: Some(folder.join("mods")),
                root: Some(folder.clone()),
            },
            Elsewhere::LarpDefault(data) => Source {
                shown: data.clone(),
                data: data.clone(),
                cache: data.parent().map_or_else(|| data.join("cache"), |p| p.join("cache")),
                mods: None,
                root: None,
            },
        }
    }
}

/// Where this folder's data and cache are (`LARP_DATA_DIR` / `LARP_CACHE_DIR`,
/// the last of each in the launcher's environment, else beside it).
pub fn targets(layout: &Layout) -> (PathBuf, PathBuf) {
    let settings = std::fs::read_to_string(layout.settings_file())
        .map(|t| Settings::parse(&t))
        .unwrap_or_default();
    let env = settings.environment(layout);
    (saves::data_dir(&env, layout), cache_dir(&env, layout))
}

/// The cache folder `larp.exe` uses with `env` (the last `LARP_CACHE_DIR`,
/// else beside the launcher).
pub fn cache_dir(env: &[(String, String)], layout: &Layout) -> PathBuf {
    crate::config::env_path(env, "LARP_CACHE_DIR", &layout.root).unwrap_or_else(|| layout.root.join("cache"))
}

/// The newest change time of any save file under `data`.
fn newest_save(data: &Path) -> SystemTime {
    fn walk(dir: &Path, best: &mut SystemTime) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                walk(&e.path(), best);
            } else if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                *best = (*best).max(m);
            }
        }
    }
    let mut best = SystemTime::UNIX_EPOCH;
    for (_, dir) in saves::titles_with_saves(data) {
        walk(&dir, &mut best);
    }
    best
}

/// What [`MARK`] says: the folder moved in from, and whether it finished.
fn read_mark(root: &Path) -> Option<(PathBuf, bool)> {
    let text = std::fs::read_to_string(root.join(MARK)).ok()?;
    let from = text.lines().find_map(|l| l.strip_prefix("from="))?.trim();
    let done = text.lines().any(|l| l.trim() == "done");
    Some((PathBuf::from(from), done))
}

fn write_mark(root: &Path, from: &Path, done: bool) -> io::Result<()> {
    let mut text = format!(
        "; ViceLarp.exe brought this folder's saves, settings, shaders and mods over from\r\n\
         ; the folder below (copies; that folder was not changed). Delete this file to let\r\n\
         ; it look again the next time this folder's data folder has no saves.\r\nfrom={}\r\n",
        from.display()
    );
    if done {
        text.push_str("done\r\n");
    }
    std::fs::write(root.join(MARK), text)
}

/// Where to move in from: the place with the newest saves, when this folder's
/// data folder has none and it has not moved in yet, or the place of a move that
/// did not finish. `None` otherwise (a first start with no saves anywhere included).
pub fn source(layout: &Layout, local_app_data: Option<&Path>) -> Option<Source> {
    let (data, _) = targets(layout);
    match read_mark(&layout.root) {
        Some((_, true)) => return None,
        Some((from, false)) => {
            let found = saves::saves_elsewhere(&data, &layout.root, local_app_data);
            if let Some(e) = found.iter().find(|e| Source::of(e).shown == from) {
                return Some(Source::of(e));
            }
            // A Larp folder whose saves are gone (or larp's own one): its cache
            // and mods may still be worth the rest of the copy.
            return from.is_dir().then(|| Source::of(&Elsewhere::LarpFolder(from)));
        }
        None => {}
    }
    if !saves::titles_with_saves(&data).is_empty() {
        return None;
    }
    saves::saves_elsewhere(&data, &layout.root, local_app_data)
        .iter()
        .map(Source::of)
        .max_by_key(|s| newest_save(&s.data))
}

/// What a move brought over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brought {
    pub titles: usize,
    pub title_files: u64,
    pub root_files: Vec<&'static str>,
    pub cache_files: u64,
    pub cache_bytes: u64,
    pub mod_files: u64,
}

impl Brought {
    pub fn describe(&self, from: &Path) -> String {
        let mut parts = Vec::new();
        if self.titles > 0 {
            parts.push(format!("saves and settings of {} game{}", self.titles, if self.titles == 1 { "" } else { "s" }));
        }
        if !self.root_files.is_empty() {
            parts.push(self.root_files.join(", "));
        }
        if self.cache_files > 0 {
            parts.push(format!("compiled shaders ({})", crate::fmt::bytes(self.cache_bytes)));
        }
        if self.mod_files > 0 {
            parts.push(format!("{} mod file{}", self.mod_files, if self.mod_files == 1 { "" } else { "s" }));
        }
        if parts.is_empty() {
            return format!("Nothing new to bring over from {}", from.display());
        }
        format!("Brought over from {}: {}", from.display(), parts.join(", "))
    }
}

/// Copies `src` to `dst` through a temporary name beside it, so `dst` is
/// either absent or whole. Also what "Use these saves" (`crate::savefind`)
/// copies with.
pub(crate) fn copy_whole(src: &Path, dst: &Path) -> io::Result<u64> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = dst.as_os_str().to_owned();
    tmp.push(".moving");
    let tmp = PathBuf::from(tmp);
    let n = crate::saves::copy_file(src, &tmp)?;
    std::fs::rename(&tmp, dst).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(n)
}

/// Each file under `src`, as its path relative to it; `skip` names folders left out.
pub(crate) fn files_under(src: &Path, skip: &[&str]) -> Vec<PathBuf> {
    fn walk(base: &Path, rel: &Path, skip: &[&str], out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(base.join(rel)) else { return };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name();
            let r = rel.join(&name);
            if t.is_dir() {
                if !skip.iter().any(|s| name.eq_ignore_ascii_case(s)) {
                    walk(base, &r, skip, out);
                }
            } else if t.is_file() && !name.to_string_lossy().ends_with(".moving") {
                out.push(r);
            }
        }
    }
    let mut out = Vec::new();
    walk(src, Path::new(""), skip, &mut out);
    out
}

/// The first part, before the window reads its settings: the title folders and
/// the root files. Writes [`MARK`] (not finished yet).
pub fn quick(src: &Source, layout: &Layout) -> io::Result<Brought> {
    let (data, _) = targets(layout);
    let mut brought = Brought::default();
    if let Some(root) = &src.root {
        for name in ROOT_FILES {
            let (from, to) = (root.join(name), layout.root.join(name));
            if from.is_file() && !to.exists() {
                copy_whole(&from, &to)?;
                brought.root_files.push(name);
            }
        }
    }
    // Only while this data folder has no saves: a move that is going on again
    // after a stop has brought them already.
    if saves::titles_with_saves(&data).is_empty() {
        for (title, _) in saves::titles_with_saves(&src.data) {
            let from = src.data.join(&title);
            for rel in files_under(&from, &["save-backups"]) {
                copy_whole(&from.join(&rel), &data.join(&title).join(&rel))?;
                brought.title_files += 1;
            }
            brought.titles += 1;
        }
    }
    write_mark(&layout.root, &src.shown, false)?;
    Ok(brought)
}

/// How far [`slow`] is, for the window.
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done_bytes: AtomicU64,
    pub finished: AtomicBool,
}

impl Progress {
    pub fn busy(&self) -> bool {
        !self.finished.load(Ordering::Acquire)
    }

    /// Done so far, 0 to 100.
    pub fn percent(&self) -> u32 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        ((self.done_bytes.load(Ordering::Relaxed).min(total) * 100) / total) as u32
    }
}

/// The second part: the cache and mods files this folder does not have, then
/// [`MARK`] finished. The caller sets [`Progress::finished`] once it has
/// kept the result, so the window never sees it finished without one. A file that cannot be copied is passed over (the game
/// compiles again what the cache lacks); a missing source folder is no error.
pub fn slow(src: &Source, layout: &Layout, progress: &Arc<Progress>) -> io::Result<Brought> {
    let (_, cache) = targets(layout);
    let mut brought = Brought::default();
    let mut jobs: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    for rel in files_under(&src.cache, &[]) {
        let to = cache.join(&rel);
        if !to.exists() {
            jobs.push((src.cache.join(&rel), to, true));
        }
    }
    if let Some(mods) = &src.mods {
        let here = layout.root.join("mods");
        for rel in files_under(mods, &[]) {
            let to = here.join(&rel);
            if !to.exists() {
                jobs.push((mods.join(&rel), to, false));
            }
        }
    }
    let total: u64 = jobs.iter().filter_map(|(f, _, _)| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    progress.total.store(total, Ordering::Relaxed);
    for (from, to, is_cache) in jobs {
        let Ok(n) = copy_whole(&from, &to) else { continue };
        progress.done_bytes.fetch_add(n, Ordering::Relaxed);
        if is_cache {
            brought.cache_files += 1;
            brought.cache_bytes += n;
        } else {
            brought.mod_files += 1;
        }
    }
    write_mark(&layout.root, &src.shown, true)?;
    Ok(brought)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("larpcity-move-{tag}-{}", std::process::id()));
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

    fn layout(root: &Path) -> Layout {
        Layout { root: root.to_owned(), larp_exe: root.join("bin").join("larp.exe") }
    }

    #[test]
    fn an_unzipped_copy_moves_in_the_saves_settings_shaders_and_mods_of_the_folder_played_from() {
        let t = Temp::new("in");
        let (old, new) = (t.0.join("Larp"), t.0.join("LarpCity-V2"));
        let title = |root: &Path| root.join("data").join("5E1A2B3C");
        put(&title(&old).join("saves").join("slot0.sav"), "3%");
        put(&title(&old).join("storage").join("profile.bin"), "storage");
        put(&title(&old).join("settings.ini"), "frame_rate=120");
        put(&title(&old).join("save-backups").join("20261210-101010").join("slot0.sav"), "old backup");
        put(&old.join("cache").join("pipelines").join("a.blob"), "compiled");
        put(&old.join("mods").join("MyMod.asi"), "my mod");
        put(&old.join("mods").join("Kerosene.asi"), "old kerosene");
        put(&old.join("launcher.ini"), "[launcher]\r\nresolution=2560x1440\r\n");
        put(&old.join("controls.ini"), "jump = B");
        put(&old.join("game-dir.txt"), "C:\\Game");
        // The new folder as the zip and a first start left it.
        put(&new.join("bin").join("larp.exe"), "exe");
        put(&new.join("mods").join("Kerosene.asi"), "new kerosene");
        put(&title(&new).join("settings.ini"), "first start");
        let l = layout(&new);

        let src = source(&l, None).expect("the folder played from is found");
        assert_eq!(src.shown, old);
        let first = quick(&src, &l).unwrap();
        assert_eq!(first.titles, 1);
        assert_eq!(first.root_files, ["launcher.ini", "controls.ini", "game-dir.txt"]);
        assert_eq!(read(&title(&new).join("saves").join("slot0.sav")), "3%");
        assert_eq!(read(&title(&new).join("storage").join("profile.bin")), "storage");
        assert_eq!(read(&title(&new).join("settings.ini")), "frame_rate=120");
        assert!(!title(&new).join("save-backups").exists(), "backups stay where they are");

        let progress = Arc::new(Progress::default());
        let rest = slow(&src, &l, &progress).unwrap();
        assert_eq!((rest.cache_files, rest.mod_files), (1, 1));
        // Finished is the caller's to say, once it has kept the result.
        assert!(progress.busy());
        assert_eq!(progress.percent(), 100);
        assert_eq!(read(&new.join("cache").join("pipelines").join("a.blob")), "compiled");
        assert_eq!(read(&new.join("mods").join("MyMod.asi")), "my mod");
        assert_eq!(read(&new.join("mods").join("Kerosene.asi")), "new kerosene", "a file here is kept");

        // The folder played from is as it was.
        assert_eq!(read(&title(&old).join("saves").join("slot0.sav")), "3%");
        assert_eq!(read(&old.join("mods").join("Kerosene.asi")), "old kerosene");
        // Once moved in, never again.
        assert_eq!(source(&l, None), None);
        assert!(read(&new.join(MARK)).contains("done"));
    }

    #[test]
    fn a_folder_with_saves_or_nothing_anywhere_does_not_move() {
        let t = Temp::new("stay");
        let (old, new) = (t.0.join("Larp"), t.0.join("LarpCity-V2"));
        put(&old.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"), "3%");
        put(&new.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"), "new game");
        assert_eq!(source(&layout(&new), None), None, "saves here are never written over");
        let lone = t.0.join("Elsewhere").join("Larp");
        std::fs::create_dir_all(&lone).unwrap();
        assert_eq!(source(&layout(&lone), None), None, "a first start with no saves anywhere");
    }

    #[test]
    fn a_move_stopped_halfway_goes_on_at_the_next_start() {
        let t = Temp::new("again");
        let (old, new) = (t.0.join("Larp"), t.0.join("LarpCity-V2"));
        put(&old.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"), "3%");
        put(&old.join("cache").join("pipelines").join("a.blob"), "compiled");
        std::fs::create_dir_all(&new).unwrap();
        let l = layout(&new);
        let src = source(&l, None).unwrap();
        quick(&src, &l).unwrap();
        // Closed before the cache: the saves are here now, the mark says not done.
        let again = source(&l, None).expect("the move goes on");
        assert_eq!(again.shown, old);
        assert_eq!(quick(&again, &l).unwrap().titles, 0, "the saves are not copied twice");
        slow(&again, &l, &Arc::new(Progress::default())).unwrap();
        assert_eq!(read(&new.join("cache").join("pipelines").join("a.blob")), "compiled");
        assert_eq!(source(&l, None), None);
    }

    #[test]
    fn the_newest_saves_are_the_ones_moved_in() {
        let t = Temp::new("newest");
        let new = t.0.join("LarpCity-V2");
        std::fs::create_dir_all(&new).unwrap();
        let older = t.0.join("Larp-old");
        let newer = t.0.join("Larp");
        put(&older.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"), "1%");
        let past = SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(older.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"))
            .unwrap()
            .set_modified(past)
            .unwrap();
        put(&newer.join("data").join("5E1A2B3C").join("saves").join("slot0.sav"), "3%");
        assert_eq!(source(&layout(&new), None).unwrap().shown, newer);
    }
}
