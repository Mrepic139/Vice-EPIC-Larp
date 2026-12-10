//! Smart game-folder auto-detection.
//!
//! The launcher can find the title itself instead of making the player paste a
//! path: it walks every drive looking for the title's master executable
//! ([`GAME_EXE`]), scores each place it finds one by how much it looks like a
//! real install, and offers the best. The walk is bounded (a depth limit and a
//! visited-directory budget per drive) and skips the big system and package
//! folders, so a whole machine is swept in seconds, and the drives are swept at
//! the same time.
//!
//! The scoring and the walk are a pure function over a [`Fs`] (a directory
//! lister), so the whole thing is exercised on any host against an in-memory
//! tree; only the drive list and the real lister are Windows-specific.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::config::GAME_EXE;

/// One entry in a directory listing: just what the walk needs.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// File length in bytes (0 for a directory).
    pub len: u64,
}

/// Something that can list a directory. The real one reads the disk; the tests
/// use a map. A path that cannot be listed (gone, no permission) returns empty.
pub trait Fs {
    fn list(&self, dir: &Path) -> Vec<Entry>;
}

/// Limits that keep a sweep quick on a full disk.
#[derive(Debug, Clone, Copy)]
pub struct ScanOpts {
    /// How deep below a drive root to descend (the root itself is depth 0).
    pub max_depth: usize,
    /// How many directories to visit per drive before giving up. A real
    /// install is found far below this; the budget only bounds a pathological
    /// tree.
    pub max_dirs: usize,
}

impl Default for ScanOpts {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_dirs: 60_000,
        }
    }
}

/// A place the title's executable was found, with a score: higher is a more
/// convincing install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The folder the executable sits in — what the player's `game_dir` becomes.
    pub dir: PathBuf,
    /// The executable itself.
    pub exe: PathBuf,
    pub score: i32,
    /// Short notes on what earned the score, for the UI ("4K install, on a
    /// games drive").
    pub markers: Vec<&'static str>,
}

/// Directory names never worth descending into: huge, or system, or caches
/// that cannot hold a game install. Matched case-insensitively. The save
/// search (`crate::savefind`) skips them too.
pub(crate) const SKIP_DIRS: &[&str] = &[
    "windows",
    "$recycle.bin",
    "$windows.~bt",
    "$windows.~ws",
    "system volume information",
    "winsxs",
    "recovery",
    "perflogs",
    "boot",
    "config.msi",
    "msocache",
    "drivers",
    "node_modules",
    ".git",
    ".svn",
    "__pycache__",
];

/// Parent-folder names that make an install more believable (a real library,
/// not a stray copy). Matched case-insensitively on any path component.
const LIBRARY_HINTS: &[&str] = &[
    "steamlibrary",
    "steamapps",
    "games",
    "game",
    "xboxgames",
    "program files",
    "program files (x86)",
    "epic games",
    "gog games",
    "gog galaxy",
    "riot games",
    "ea games",
    "ubisoft",
];

/// Sibling names (a file's extension, or a folder's name) that mark the folder
/// as a game install rather than a lone executable.
fn is_install_marker(e: &Entry) -> bool {
    let lower = e.name.to_ascii_lowercase();
    if e.is_dir {
        matches!(
            lower.as_str(),
            "data" | "content" | "paks" | "cache" | "bin" | "engine" | "fonts" | "sound" | "audio"
        )
    } else {
        lower.ends_with(".pak")
            || lower.ends_with(".forge")
            || lower.ends_with(".toc")
            || lower.ends_with(".archive")
            || lower.ends_with(".bundle")
            || lower.ends_with(".dat")
    }
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Score one folder that holds the executable, given its listing.
fn score_dir(dir: &Path, exe_len: u64, siblings: &[Entry]) -> Candidate {
    let mut score = 100; // Found the master executable at all.
    let mut markers = Vec::new();

    // A real master executable is tens of megabytes; a tiny file is a stub,
    // a shortcut target or a name collision.
    if exe_len >= 4 << 20 {
        score += 25;
        markers.push("full-size executable");
    } else if exe_len > 0 && exe_len < 256 << 10 {
        score -= 60;
        markers.push("suspiciously small");
    }

    let marker_hits = siblings.iter().filter(|e| is_install_marker(e)).count();
    if marker_hits > 0 {
        score += (marker_hits as i32 * 12).min(48);
        markers.push("game data alongside");
    }

    // Shallower installs are likelier the real one; deep copies (backups,
    // recycle, temp) are penalised gently.
    let depth = dir.components().count() as i32;
    score -= (depth.saturating_sub(2)) * 2;

    // Sitting inside a recognised library is a strong signal.
    if dir.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        LIBRARY_HINTS.iter().any(|h| eq_ignore_case(&s, h))
    }) {
        score += 20;
        markers.push("in a game library");
    }

    Candidate {
        dir: dir.to_path_buf(),
        exe: dir.join(GAME_EXE),
        score,
        markers,
    }
}

/// Walk one drive root and return every place the title's executable was found,
/// scored. Pure: all disk access is through `fs`.
pub fn scan_root(root: &Path, fs: &dyn Fs, opts: &ScanOpts) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    // A stack of (dir, depth); iterative so a deep tree cannot overflow.
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if visited >= opts.max_dirs {
            break;
        }
        visited += 1;
        let entries = fs.list(&dir);

        // The executable here?
        if let Some(exe) = entries
            .iter()
            .find(|e| !e.is_dir && eq_ignore_case(&e.name, GAME_EXE))
        {
            found.push(score_dir(&dir, exe.len, &entries));
            // No need to descend past an install's own folder.
            continue;
        }

        if depth >= opts.max_depth {
            continue;
        }
        for e in &entries {
            if !e.is_dir {
                continue;
            }
            let lower = e.name.to_ascii_lowercase();
            if SKIP_DIRS.iter().any(|s| *s == lower) || lower.starts_with('.') {
                continue;
            }
            stack.push((dir.join(&e.name), depth + 1));
        }
    }
    found
}

/// The best candidate among many (highest score; ties broken by the shallower
/// path, then by name, so the result is stable).
pub fn best(mut candidates: Vec<Candidate>) -> Option<Candidate> {
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.dir.components().count().cmp(&b.dir.components().count()))
            .then_with(|| a.dir.cmp(&b.dir))
    });
    candidates.into_iter().next()
}

/// Scan several roots at once and return all candidates, best-first.
pub fn scan_all(roots: &[PathBuf], fs: &(dyn Fs + Sync), opts: &ScanOpts) -> Vec<Candidate> {
    let mut all: Vec<Candidate> = std::thread::scope(|s| {
        let handles: Vec<_> = roots
            .iter()
            .map(|root| s.spawn(move || scan_root(root, fs, opts)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    all.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.dir.components().count().cmp(&b.dir.components().count()))
            .then_with(|| a.dir.cmp(&b.dir))
    });
    all
}

// ---- Real disk + drive list (Windows); a no-op elsewhere so tests build. ----

/// Lists directories off the real disk.
pub struct DiskFs;

impl Fs for DiskFs {
    fn list(&self, dir: &Path) -> Vec<Entry> {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let ty = e.file_type().ok()?;
                let len = if ty.is_file() {
                    e.metadata().map(|m| m.len()).unwrap_or(0)
                } else {
                    0
                };
                Some(Entry {
                    name,
                    is_dir: ty.is_dir(),
                    len,
                })
            })
            .collect()
    }
}

/// Wraps any lister and counts the directories read through it, so the UI can
/// show the sweep's progress ("scanned N folders") while it runs.
pub struct CountingFs<'a> {
    inner: &'a (dyn Fs + Sync),
    count: &'a AtomicUsize,
}

impl<'a> CountingFs<'a> {
    pub fn new(inner: &'a (dyn Fs + Sync), count: &'a AtomicUsize) -> Self {
        Self { inner, count }
    }
}

impl Fs for CountingFs<'_> {
    fn list(&self, dir: &Path) -> Vec<Entry> {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.inner.list(dir)
    }
}

/// The drive roots to sweep.
#[cfg(windows)]
pub fn drive_roots() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i as u8) as char)))
        .collect()
}

#[cfg(not(windows))]
pub fn drive_roots() -> Vec<PathBuf> {
    Vec::new()
}

/// Find the title on the real machine, best match first. Blocking; the UI runs
/// it on a worker thread. `progress` is bumped once per directory read, for a
/// live "scanned N folders" count.
pub fn find_on_disk(opts: &ScanOpts, progress: &AtomicUsize) -> Vec<Candidate> {
    let counting = CountingFs::new(&DiskFs, progress);
    scan_all(&drive_roots(), &counting, opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An in-memory tree: a map from a directory path to its listing.
    struct MapFs(HashMap<PathBuf, Vec<Entry>>);

    impl MapFs {
        fn new() -> Self {
            Self(HashMap::new())
        }
        /// Add a file of `len` bytes at `path`, making its parent dirs exist.
        fn file(&mut self, path: &str, len: u64) -> &mut Self {
            let p = PathBuf::from(path);
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let parent = p.parent().unwrap().to_path_buf();
            self.touch_dirs(&parent);
            self.0.entry(parent).or_default().push(Entry {
                name,
                is_dir: false,
                len,
            });
            self
        }
        /// Make a directory (and its parents) exist, even if empty.
        fn dir(&mut self, path: &str) -> &mut Self {
            self.touch_dirs(&PathBuf::from(path));
            self
        }
        fn touch_dirs(&mut self, dir: &Path) {
            let mut cur = dir.to_path_buf();
            let mut chain = vec![cur.clone()];
            while let Some(p) = cur.parent() {
                chain.push(p.to_path_buf());
                cur = p.to_path_buf();
            }
            for i in 0..chain.len() {
                let d = &chain[i];
                self.0.entry(d.clone()).or_default();
                if i > 0 {
                    let child = &chain[i - 1];
                    let name = child.file_name().unwrap().to_string_lossy().into_owned();
                    let listing = self.0.get_mut(d).unwrap();
                    if !listing.iter().any(|e| e.name == name && e.is_dir) {
                        listing.push(Entry {
                            name,
                            is_dir: true,
                            len: 0,
                        });
                    }
                }
            }
        }
    }

    impl Fs for MapFs {
        fn list(&self, dir: &Path) -> Vec<Entry> {
            self.0.get(dir).cloned().unwrap_or_default()
        }
    }

    const BIG: u64 = 40 << 20;

    #[test]
    fn finds_a_plain_install() {
        let mut fs = MapFs::new();
        fs.file(&format!("C:/Games/LarpCity/{GAME_EXE}"), BIG)
            .dir("C:/Games/LarpCity/data");
        let got = scan_root(Path::new("C:/"), &fs, &ScanOpts::default());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].dir, PathBuf::from("C:/Games/LarpCity"));
        assert_eq!(got[0].exe, PathBuf::from("C:/Games/LarpCity").join(GAME_EXE));
    }

    #[test]
    fn a_real_install_outranks_a_tiny_stub_copy() {
        let mut fs = MapFs::new();
        // The real one: big, in a library, with data beside it.
        fs.file(&format!("D:/SteamLibrary/steamapps/common/City/{GAME_EXE}"), BIG)
            .dir("D:/SteamLibrary/steamapps/common/City/data")
            .file("D:/SteamLibrary/steamapps/common/City/world.pak", BIG);
        // A stub copy: tiny, buried deep under a temp folder.
        fs.file(&format!("D:/temp/old/backup/copy/deep/City/{GAME_EXE}"), 12_000);
        let all = scan_all(&[PathBuf::from("D:/")], &fs, &ScanOpts::default());
        assert!(all.len() >= 2, "both copies found");
        let pick = best(all).unwrap();
        assert_eq!(
            pick.dir,
            PathBuf::from("D:/SteamLibrary/steamapps/common/City")
        );
        assert!(pick.score > 120, "score {} too low", pick.score);
    }

    #[test]
    fn system_and_hidden_folders_are_not_descended() {
        let mut fs = MapFs::new();
        // A trap: the exe name sits deep inside Windows\ — must be skipped.
        fs.file(&format!("C:/Windows/WinSxS/junk/{GAME_EXE}"), BIG)
            .file(&format!("C:/$Recycle.Bin/S-1-5/{GAME_EXE}"), BIG)
            .file(&format!("C:/.hidden/{GAME_EXE}"), BIG);
        let got = scan_root(Path::new("C:/"), &fs, &ScanOpts::default());
        assert!(got.is_empty(), "found {got:?} inside skipped trees");
    }

    #[test]
    fn the_depth_limit_stops_a_too_deep_install() {
        let mut fs = MapFs::new();
        let deep = format!("C:/a/b/c/d/e/f/g/h/i/j/k/{GAME_EXE}");
        fs.file(&deep, BIG);
        let shallow = ScanOpts {
            max_depth: 3,
            ..ScanOpts::default()
        };
        assert!(scan_root(Path::new("C:/"), &fs, &shallow).is_empty());
        let deep_ok = ScanOpts {
            max_depth: 20,
            ..ScanOpts::default()
        };
        assert_eq!(scan_root(Path::new("C:/"), &fs, &deep_ok).len(), 1);
    }

    #[test]
    fn the_directory_budget_is_honoured() {
        let mut fs = MapFs::new();
        // A wide tree with no game: 500 sibling dirs, each empty.
        for i in 0..500 {
            fs.dir(&format!("C:/wide/dir{i}"));
        }
        let tight = ScanOpts {
            max_dirs: 10,
            ..ScanOpts::default()
        };
        // Must return (empty) without walking all 500 — we assert it simply
        // terminates and finds nothing.
        assert!(scan_root(Path::new("C:/"), &fs, &tight).is_empty());
    }

    #[test]
    fn best_is_stable_on_ties() {
        let a = Candidate {
            dir: PathBuf::from("C:/x/City"),
            exe: PathBuf::from("C:/x/City").join(GAME_EXE),
            score: 100,
            markers: vec![],
        };
        let b = Candidate {
            dir: PathBuf::from("C:/aaa/City"),
            exe: PathBuf::from("C:/aaa/City").join(GAME_EXE),
            score: 100,
            markers: vec![],
        };
        // Same score, same depth: lexicographically smaller path wins.
        let pick = best(vec![a, b]).unwrap();
        assert_eq!(pick.dir, PathBuf::from("C:/aaa/City"));
    }

    #[test]
    fn counting_fs_counts_every_directory_read() {
        let mut fs = MapFs::new();
        fs.file(&format!("C:/Games/City/{GAME_EXE}"), BIG)
            .dir("C:/Games/City/data")
            .dir("C:/Games/Other");
        let count = AtomicUsize::new(0);
        let counting = CountingFs::new(&fs, &count);
        let _ = scan_root(Path::new("C:/"), &counting, &ScanOpts::default());
        // At least the roots we descended (C:/, C:/Games, C:/Games/City, …).
        assert!(count.load(Ordering::Relaxed) >= 3, "counted {count:?}");
    }

    #[test]
    fn case_insensitive_executable_match() {
        let mut fs = MapFs::new();
        let upper = GAME_EXE.to_ascii_uppercase();
        fs.file(&format!("C:/Games/City/{upper}"), BIG);
        let got = scan_root(Path::new("C:/"), &fs, &ScanOpts::default());
        assert_eq!(got.len(), 1, "match must ignore case");
    }
}
