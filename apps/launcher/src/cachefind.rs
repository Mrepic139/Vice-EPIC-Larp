//! Caches larp made elsewhere: the default folder, folders the variables or
//! the title's settings point at, the `cache\` beside an older install, and
//! larp-like folders at the top of each drive and one level down, for half a
//! minute at most ([`FIND_TIME`]), only when the player asks. Each part
//! of each (its translations, each card's pipeline blobs) is weighed against
//! what this PC's larp would read, and only the parts it would read are
//! copied into the active cache.
//!
//! Nothing found is ever moved or changed: a file is copied under a
//! temporary name beside its place, checked, and renamed into place; one
//! already there is left as it is. Only the folders of pipeline blobs made
//! for this very card under an older driver, which this driver never reads,
//! may be deleted, and only when the player says so.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::prep::protocol::{self, Card, Found as StampFound};

/// What the active cache is, as `larp prep --identity` said.
#[derive(Debug, Clone)]
pub struct Ours {
    /// The active cache's root (`LARP_CACHE_DIR`).
    pub root: PathBuf,
    /// Its pipelines folder (`<root>\pipelines`, or `pipeline_cache_dir`).
    pub pipelines: PathBuf,
    pub translator: String,
    /// The blobs' folder name for this card and driver (`none`: unknown).
    pub card: String,
}

impl Ours {
    fn shaders(&self) -> PathBuf {
        self.root.join("shaders")
    }
}

/// What can be done with a part of a cache found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// This larp reads it: imported.
    Reusable,
    /// Made for something else; why.
    Other(String),
    /// Nothing says what made it: not imported.
    Unverified(String),
    /// Blobs of this card under an older driver: nothing on this PC reads
    /// them again unless the driver is rolled back. May be deleted.
    Stale(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Translations,
    /// A pipeline blobs' folder, by its name.
    Blobs(String),
}

#[derive(Debug, Clone)]
pub struct Part {
    pub kind: Kind,
    pub path: PathBuf,
    pub files: u64,
    pub bytes: u64,
    pub verdict: Verdict,
}

impl Part {
    pub fn what(&self) -> String {
        match &self.kind {
            Kind::Translations => "shader translations".to_owned(),
            Kind::Blobs(name) => match Card::parse(name) {
                Some(card) => format!("pipelines for driver {}", card.driver_text()),
                None => format!("pipelines ({name})"),
            },
        }
    }
}

/// A cache found, and its parts.
#[derive(Debug, Clone)]
pub struct FoundCache {
    pub root: PathBuf,
    /// The active cache itself: only its stale blobs count.
    pub active: bool,
    pub parts: Vec<Part>,
}

/// What a search found, summed.
#[derive(Debug, Clone, Default)]
pub struct Findings {
    pub caches: Vec<FoundCache>,
    /// The search stopped at its time limit ([`FIND_TIME`]): there may be
    /// more than this, and a count may be short.
    pub cut_short: bool,
}

impl Findings {
    /// Caches other than the active one with something reusable.
    pub fn with_reusable(&self) -> usize {
        self.caches.iter().filter(|c| !c.active && c.parts.iter().any(|p| p.verdict == Verdict::Reusable)).count()
    }

    pub fn others(&self) -> usize {
        self.caches.iter().filter(|c| !c.active).count()
    }

    /// Reusable files and their bytes (in other caches).
    pub fn reusable(&self) -> (u64, u64) {
        self.parts(|c, p| !c.active && p.verdict == Verdict::Reusable)
    }

    /// Stale folders' files and bytes (anywhere, the active cache's too).
    pub fn stale(&self) -> (u64, u64) {
        self.parts(|_, p| matches!(p.verdict, Verdict::Stale(_)))
    }

    fn parts(&self, keep: impl Fn(&FoundCache, &Part) -> bool) -> (u64, u64) {
        self.caches
            .iter()
            .flat_map(|c| c.parts.iter().map(move |p| (c, p)))
            .filter(|(c, p)| keep(c, p))
            .fold((0, 0), |(f, b), (_, p)| (f + p.files, b + p.bytes))
    }
}

/// Where to look, besides the drives.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// `%LOCALAPPDATA%`, for larp's default `larp\cache`.
    pub local_app_data: Option<PathBuf>,
    /// The launcher's own root (`Larp\`): its siblings may be older installs.
    pub launcher_root: Option<PathBuf>,
    /// The game's folder: its siblings too.
    pub game_dir: Option<PathBuf>,
    /// Cache or pipeline folders named by variables (`LARP_CACHE_DIR`,
    /// `LARP_PIPELINE_CACHE_DIR`) in the launcher's or the player's settings.
    pub named: Vec<PathBuf>,
    /// Data folders whose titles' `settings.ini` may name a `pipeline_cache_dir`.
    pub data_dirs: Vec<PathBuf>,
    /// Drive roots to look over, top level and one down.
    pub drives: Vec<PathBuf>,
}

/// At most this many folders are looked at on the drives, and for this long.
const DRIVE_DIRS: usize = 6000;
const DRIVE_TIME: Duration = Duration::from_secs(12);

/// The longest a whole search takes, the drives and the counting of what
/// was found together (a slow disk, or many large caches): it stops there
/// with what it has.
pub const FIND_TIME: Duration = Duration::from_secs(30);

/// Every larp cache in `places`, the active one included (marked), each
/// part weighed against `ours`. Stops early once `cancel` is set, or after
/// [`FIND_TIME`]; `progress` counts the folders looked at.
pub fn find(places: &Places, ours: &Ours, cancel: &AtomicBool, progress: &AtomicU64) -> Findings {
    find_within(places, ours, cancel, progress, FIND_TIME)
}

fn find_within(places: &Places, ours: &Ours, cancel: &AtomicBool, progress: &AtomicU64, limit: Duration) -> Findings {
    let began = Instant::now();
    let late = || began.elapsed() >= limit;
    let stop = || cancel.load(Ordering::Relaxed) || late();
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if !roots.contains(&p) {
            roots.push(p);
        }
    };
    add(ours.root.clone());
    if ours.pipelines != ours.root.join("pipelines") {
        add(ours.pipelines.clone());
    }
    if let Some(local) = &places.local_app_data {
        add(local.join("larp").join("cache"));
    }
    for p in &places.named {
        add(p.clone());
    }
    for data in &places.data_dirs {
        for p in pipeline_dirs_in(data) {
            add(p);
        }
    }
    'siblings: for base in [&places.launcher_root, &places.game_dir].into_iter().flatten() {
        if let Some(parent) = base.parent() {
            for dir in subdirs(parent, 400) {
                if stop() {
                    break 'siblings;
                }
                for p in install_caches(&dir) {
                    add(p);
                }
            }
        }
    }
    let drives_began = Instant::now();
    let mut looked = 0usize;
    'drives: for drive in &places.drives {
        for top in subdirs(drive, 800) {
            for dir in std::iter::once(top.clone()).chain(subdirs(&top, 400)) {
                looked += 1;
                progress.fetch_add(1, Ordering::Relaxed);
                if stop() || looked > DRIVE_DIRS || drives_began.elapsed() > DRIVE_TIME {
                    break 'drives;
                }
                for p in install_caches(&dir) {
                    add(p);
                }
            }
        }
    }
    let active_shaders = canonical(&ours.shaders());
    let active_pipelines = canonical(&ours.pipelines);
    let mut seen_parts: HashSet<PathBuf> = HashSet::new();
    let mut caches = Vec::new();
    for root in roots {
        if stop() {
            break;
        }
        let active = canonical(&root) == canonical(&ours.root) || canonical(&root) == active_pipelines;
        let mut parts = Vec::new();
        let shaders = root.join("shaders");
        if shaders.is_dir() && seen_parts.insert(canonical(&shaders)) && canonical(&shaders) != active_shaders {
            let (files, bytes) = count(&shaders, &stop);
            if files > 0 {
                let verdict = translations_verdict(&protocol::read_stamp(&root), &ours.translator);
                parts.push(Part { kind: Kind::Translations, path: shaders, files, bytes, verdict });
            }
        }
        for folder in [root.join("pipelines"), root.clone()] {
            for dir in subdirs(&folder, 200) {
                let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
                if !name.starts_with("blobs") || !seen_parts.insert(canonical(&dir)) {
                    continue;
                }
                let verdict = blobs_verdict(&name, &ours.card);
                // The active folder of this card is where imports go.
                if canonical(&dir) == canonical(&ours.pipelines.join(&ours.card)) {
                    continue;
                }
                if active && !matches!(verdict, Verdict::Stale(_)) {
                    continue;
                }
                let (files, bytes) = count(&dir, &stop);
                if files > 0 {
                    parts.push(Part { kind: Kind::Blobs(name), path: dir, files, bytes, verdict });
                }
            }
        }
        if !parts.is_empty() {
            caches.push(FoundCache { root, active, parts });
        }
    }
    Findings { caches, cut_short: late() }
}

/// A translations folder's verdict, by the stamp in its cache's root.
pub fn translations_verdict(stamp: &StampFound, translator: &str) -> Verdict {
    match stamp {
        StampFound::Stamp(s) if s.identity.translator == translator => Verdict::Reusable,
        StampFound::Stamp(_) => Verdict::Other("made by another version of the translator".into()),
        StampFound::Missing => Verdict::Unverified("no record of the translator that made it: can't verify, not imported".into()),
        StampFound::Damaged => Verdict::Unverified("its record is unreadable: can't verify, not imported".into()),
    }
}

/// A blobs folder's verdict, by its name against this card's (`ours`).
pub fn blobs_verdict(name: &str, ours: &str) -> Verdict {
    if name == ours {
        return Verdict::Reusable;
    }
    let Some(now) = Card::parse(ours) else {
        return Verdict::Unverified("this PC's card or driver could not be identified".into());
    };
    let Some(then) = Card::parse(name) else {
        return Verdict::Other("made under Wine or by an older larp, which this one does not read".into());
    };
    if then.adapter != now.adapter {
        return Verdict::Other("made for another graphics card".into());
    }
    if then.mode != now.mode {
        return Verdict::Other("made while capturing frames (PIX)".into());
    }
    if then.driver < now.driver {
        Verdict::Stale(format!("this card now runs driver {}, which never reads them", now.driver_text()))
    } else {
        Verdict::Other(format!("newer than driver {}, which this card runs", now.driver_text()))
    }
}

/// The cache folders of a larp-like folder `dir`: `cache\` beside `larp.exe`
/// (in it or in its `bin\`), or any `cache\` with larp's own folders in it.
fn install_caches(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for cache in [dir.join("cache"), dir.join("bin").join("cache")] {
        if cache.join("shaders").is_dir() || cache.join("pipelines").is_dir() {
            out.push(cache);
        }
    }
    out
}

/// `pipeline_cache_dir` of every title's settings in `data`.
fn pipeline_dirs_in(data: &Path) -> Vec<PathBuf> {
    subdirs(data, 64)
        .into_iter()
        .filter_map(|title| std::fs::read(title.join("settings.ini")).ok())
        .filter_map(|bytes| setting_value(&String::from_utf8_lossy(&bytes), "pipeline_cache_dir"))
        .map(PathBuf::from)
        .collect()
}

/// The value of `key = value` in an ini text, the last one; quotes and
/// spaces off, `default` and empty as none.
pub fn setting_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().trim_matches('"').trim().to_owned())
        .next_back()
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"))
}

fn subdirs(dir: &Path, most: usize) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    read.filter_map(Result::ok)
        .take(most * 4)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('$')))
        .take(most)
        .collect()
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned())
}

/// The entries of a cache part: files `xx\rest` whose names are hex digits.
/// Stops as soon as `stop` says so.
fn entries(dir: &Path, stop: &dyn Fn() -> bool, mut each: impl FnMut(&Path, &str, u64)) {
    for sub in subdirs(dir, 256) {
        if stop() {
            return;
        }
        let Some(head) = sub.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !is_hex(&head) || head.len() != 2 {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&sub) else { continue };
        for e in read.filter_map(Result::ok) {
            if stop() {
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_hex(&name) {
                continue;
            }
            if let Ok(meta) = e.metadata()
                && meta.is_file()
            {
                each(&e.path(), &format!("{head}{name}"), meta.len());
            }
        }
    }
}

fn count(dir: &Path, stop: &dyn Fn() -> bool) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    entries(dir, stop, |_, _, len| {
        files += 1;
        bytes += len;
    });
    (files, bytes)
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `bytes` is a whole translation entry: `VSH1`, the stage, the
/// length of the code and at least that much code.
pub fn translation_ok(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && &bytes[..4] == b"VSH1"
        && u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize <= bytes.len() - 12
}

/// Whether `bytes` is a whole blob entry: `VICBLOB1`, the blob's length,
/// which the file holds exactly after its 32-byte header. (The header's
/// hash of the blob is checked by larp when it reads it.)
pub fn blob_ok(bytes: &[u8]) -> bool {
    bytes.len() > 32
        && &bytes[..8] == b"VICBLOB1"
        && u64::from_le_bytes(bytes[8..16].try_into().unwrap_or([0; 8])) == (bytes.len() - 32) as u64
}

/// The most a single entry may be: anything larger is no entry.
const ENTRY_MAX: u64 = 256 << 20;

/// What an import did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Imported {
    pub copied: u64,
    pub bytes: u64,
    /// Already in the active cache: left as they are.
    pub present: u64,
    /// Not whole entries (a torn or foreign file): not copied.
    pub rejected: u64,
    /// Could not be read or written.
    pub failed: u64,
}

/// How one file went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copy {
    Copied(u64),
    Present,
    Rejected,
    Failed,
}

/// Copies every reusable part of `findings` (not of the active cache) into
/// the active one; `done` counts the files gone through.
pub fn import(findings: &Findings, ours: &Ours, cancel: &AtomicBool, done: &AtomicU64) -> Imported {
    let mut out = Imported::default();
    for cache in findings.caches.iter().filter(|c| !c.active) {
        for part in cache.parts.iter().filter(|p| p.verdict == Verdict::Reusable) {
            let (dest, check): (PathBuf, fn(&[u8]) -> bool) = match &part.kind {
                Kind::Translations => (ours.shaders(), translation_ok),
                Kind::Blobs(name) if *name == ours.card => (ours.pipelines.join(name), blob_ok),
                Kind::Blobs(_) => continue,
            };
            entries(&part.path, &|| cancel.load(Ordering::Relaxed), |src, name, _| {
                let target = dest.join(&name[..2]).join(&name[2..]);
                match copy_entry(src, &target, check) {
                    Copy::Copied(n) => {
                        out.copied += 1;
                        out.bytes += n;
                    }
                    Copy::Present => out.present += 1,
                    Copy::Rejected => out.rejected += 1,
                    Copy::Failed => out.failed += 1,
                }
                done.fetch_add(1, Ordering::Relaxed);
            });
            if cancel.load(Ordering::Relaxed) {
                return out;
            }
        }
    }
    out
}

/// Copies the entry `src` to `dest` unless one is there: read whole and
/// checked (`check`), written to a temporary name beside `dest`, read back
/// and compared, then renamed into place. The source is only read.
pub fn copy_entry(src: &Path, dest: &Path, check: fn(&[u8]) -> bool) -> Copy {
    use std::io::Write;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if present(dest) {
        return Copy::Present;
    }
    let Ok(meta) = std::fs::metadata(src) else { return Copy::Failed };
    if !meta.is_file() || meta.len() > ENTRY_MAX {
        return Copy::Rejected;
    }
    let Ok(bytes) = std::fs::read(src) else { return Copy::Failed };
    if !check(&bytes) {
        return Copy::Rejected;
    }
    let Some(dir) = dest.parent() else { return Copy::Failed };
    if std::fs::create_dir_all(dir).is_err() {
        return Copy::Failed;
    }
    let tmp = dir.join(format!(".import-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).and_then(|mut f| {
        f.write_all(&bytes)?;
        f.sync_all()
    });
    let same = written.is_ok() && std::fs::read(&tmp).is_ok_and(|back| back == bytes && check(&back));
    // Not over an entry that appeared meanwhile: the one there stays.
    if !same || present(dest) {
        let _ = std::fs::remove_file(&tmp);
        return if same { Copy::Present } else { Copy::Failed };
    }
    match std::fs::rename(&tmp, dest) {
        Ok(()) => Copy::Copied(bytes.len() as u64),
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            Copy::Failed
        }
    }
}

fn present(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() > 0)
}

/// Deletes the stale parts of `findings` (blobs of this card under an older
/// driver) and nothing else; the bytes freed.
pub fn free(findings: &Findings, ours: &Ours) -> u64 {
    let mut freed = 0;
    for part in findings.caches.iter().flat_map(|c| &c.parts) {
        let Verdict::Stale(_) = part.verdict else { continue };
        // Never this driver's own folder, whatever the verdict says.
        let Kind::Blobs(name) = &part.kind else { continue };
        if *name == ours.card || !matches!(blobs_verdict(name, &ours.card), Verdict::Stale(_)) {
            continue;
        }
        if std::fs::remove_dir_all(&part.path).is_ok() {
            freed += part.bytes;
        }
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prep::protocol::{Identity, Stamp};

    fn card(adapter: &str, driver: u64) -> String {
        format!("blobs-windows-v1-{}-{driver:016x}-plain", adapter.repeat(64))
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-cachefind-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn translation(code: &[u8]) -> Vec<u8> {
        let mut v = b"VSH1".to_vec();
        v.extend(4u32.to_le_bytes());
        v.extend((code.len() as u32).to_le_bytes());
        v.extend(code);
        v.extend([0u8; 8]);
        v
    }

    fn blob(body: &[u8]) -> Vec<u8> {
        let mut v = b"VICBLOB1".to_vec();
        v.extend((body.len() as u64).to_le_bytes());
        v.extend([7u8; 16]);
        v.extend(body);
        v
    }

    fn stamp(translator: &str) -> Stamp {
        Stamp {
            identity: Identity {
                translator: translator.into(),
                build: "b".repeat(64),
                card: card("c", 5),
                place: "0".repeat(16),
                gpu: String::new(),
            },
            finished: 1,
            translations: 0,
            pipelines: 0,
        }
    }

    #[test]
    fn translations_are_reusable_only_with_the_same_translator() {
        let t = "a".repeat(64);
        assert_eq!(translations_verdict(&StampFound::Stamp(stamp(&t)), &t), Verdict::Reusable);
        assert!(matches!(translations_verdict(&StampFound::Stamp(stamp(&"d".repeat(64))), &t), Verdict::Other(_)));
        assert!(matches!(translations_verdict(&StampFound::Missing, &t), Verdict::Unverified(_)));
        assert!(matches!(translations_verdict(&StampFound::Damaged, &t), Verdict::Unverified(_)));
    }

    #[test]
    fn blob_folders_are_weighed_by_card_and_driver() {
        let ours = card("c", 0x0020_0000_0010_0000);
        assert_eq!(blobs_verdict(&ours, &ours), Verdict::Reusable);
        assert!(matches!(blobs_verdict(&card("c", 0x0020_0000_000f_0000), &ours), Verdict::Stale(_)));
        assert!(matches!(blobs_verdict(&card("c", 0x0020_0000_0011_0000), &ours), Verdict::Other(_)));
        assert!(matches!(blobs_verdict(&card("e", 0x0020_0000_000f_0000), &ours), Verdict::Other(_)));
        assert!(matches!(blobs_verdict("blobs-pix", &ours), Verdict::Other(_)));
        assert!(matches!(blobs_verdict(&ours.replace("plain", "pix"), &ours), Verdict::Other(_)));
        assert!(matches!(blobs_verdict(&ours, "none"), Verdict::Unverified(_)));
    }

    #[test]
    fn entries_are_checked_before_and_after_the_copy() {
        assert!(translation_ok(&translation(b"code")));
        assert!(blob_ok(&blob(b"pipeline")));
        let torn = translation(b"code");
        for bad in [&b""[..], b"VSH1", &torn[..11], b"XSH1\0\0\0\0\0\0\0\0", &b"VSH1\0\0\0\0\xff\xff\xff\xff"[..]] {
            assert!(!translation_ok(bad), "{bad:?}");
        }
        let whole = blob(b"pipeline");
        for bad in [&b""[..], &whole[..32], &whole[..whole.len() - 1], b"VICBLOB2\x08\0\0\0\0\0\0\0................pipeline"] {
            assert!(!blob_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_copy_never_replaces_and_leaves_no_temporary_file() {
        let dir = scratch("copy");
        let (src, dest) = (dir.join("src"), dir.join("dest").join("ab").join("cdef"));
        std::fs::write(&src, translation(b"new")).unwrap();
        assert_eq!(copy_entry(&src, &dest, translation_ok), Copy::Copied(translation(b"new").len() as u64));
        assert_eq!(std::fs::read(&dest).unwrap(), translation(b"new"));
        // Present: kept as it is, even if it differs.
        std::fs::write(&src, translation(b"other")).unwrap();
        assert_eq!(copy_entry(&src, &dest, translation_ok), Copy::Present);
        assert_eq!(std::fs::read(&dest).unwrap(), translation(b"new"));
        // A torn source is not copied.
        let fresh = dir.join("dest").join("ab").join("0000");
        std::fs::write(&src, &translation(b"torn")[..10]).unwrap();
        assert_eq!(copy_entry(&src, &fresh, translation_ok), Copy::Rejected);
        assert!(!fresh.exists());
        assert_eq!(copy_entry(&dir.join("missing"), &fresh, translation_ok), Copy::Failed);
        let left: Vec<_> = std::fs::read_dir(dest.parent().unwrap()).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
        assert_eq!(left, [std::ffi::OsString::from("cdef")], "no temporary file is left");
        // The source is only read.
        assert_eq!(std::fs::read(&src).unwrap(), &translation(b"torn")[..10]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An older install beside the launcher's folder, with translations of
    /// this translator, a blobs folder of this card's driver, one of an older
    /// driver and one of another card; and an install with no stamp.
    #[test]
    fn caches_are_found_weighed_and_only_their_reusable_parts_imported() {
        let dir = scratch("find");
        let ours_card = card("c", 0x0020_0000_0010_0000);
        let old_card = card("c", 0x0020_0000_000f_0000);
        let other_card = card("e", 0x0020_0000_0010_0000);
        let translator = "a".repeat(64);
        let active = dir.join("Larp");
        let old = dir.join("Larp-old").join("cache");
        let unstamped = dir.join("Larp-older").join("bin").join("cache");
        let ours = Ours {
            root: active.join("cache"),
            pipelines: active.join("cache").join("pipelines"),
            translator: translator.clone(),
            card: ours_card.clone(),
        };
        let put = |path: PathBuf, bytes: &[u8]| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        // The active cache: one translation already there, a stale folder.
        put(ours.shaders().join("11").join("aaaa"), &translation(b"mine"));
        put(ours.pipelines.join(&old_card).join("22").join("bbbb"), &blob(b"old here"));
        // The older install.
        std::fs::create_dir_all(&old).unwrap();
        protocol::write_stamp(&old, &stamp(&translator)).unwrap();
        put(old.join("shaders").join("11").join("aaaa"), &translation(b"theirs"));
        put(old.join("shaders").join("11").join("cccc"), &translation(b"new one"));
        put(old.join("shaders").join("12").join("dddd"), b"VSH1 torn");
        put(old.join("shaders").join("12").join(".tmp-1-0"), &translation(b"half"));
        put(old.join("pipelines").join(&ours_card).join("33").join("eeee"), &blob(b"reuse me"));
        put(old.join("pipelines").join(&ours_card).join("warm-manifest-v1.bin"), b"VICMAN01");
        put(old.join("pipelines").join(&old_card).join("44").join("ffff"), &blob(b"old there"));
        put(old.join("pipelines").join(&other_card).join("55").join("0000"), &blob(b"other card"));
        // An install with no stamp: its translations can't be verified.
        put(unstamped.join("shaders").join("66").join("1111"), &translation(b"unknown"));
        let places = Places { launcher_root: Some(active.clone()), ..Places::default() };
        let (cancel, progress) = (AtomicBool::new(false), AtomicU64::new(0));
        let found = find(&places, &ours, &cancel, &progress);
        let verdict = |root: &Path, kind: Kind| {
            found
                .caches
                .iter()
                .filter(|c| c.root == root)
                .flat_map(|c| &c.parts)
                .find(|p| p.kind == kind)
                .map(|p| p.verdict.clone())
        };
        assert_eq!(verdict(&old, Kind::Translations), Some(Verdict::Reusable));
        assert_eq!(verdict(&old, Kind::Blobs(ours_card.clone())), Some(Verdict::Reusable));
        assert!(matches!(verdict(&old, Kind::Blobs(old_card.clone())), Some(Verdict::Stale(_))));
        assert!(matches!(verdict(&old, Kind::Blobs(other_card.clone())), Some(Verdict::Other(_))));
        assert!(matches!(verdict(&unstamped, Kind::Translations), Some(Verdict::Unverified(_))));
        assert!(matches!(verdict(&ours.root, Kind::Blobs(old_card.clone())), Some(Verdict::Stale(_))));
        assert_eq!(found.with_reusable(), 1);
        // 3 translation entries (the torn one counts, it is checked at the copy) and 1 blob.
        assert_eq!(found.reusable().0, 4);

        let done = AtomicU64::new(0);
        let imported = import(&found, &ours, &cancel, &done);
        assert_eq!(imported, Imported { copied: 2, bytes: imported.bytes, present: 1, rejected: 1, failed: 0 });
        assert_eq!(std::fs::read(ours.shaders().join("11").join("aaaa")).unwrap(), translation(b"mine"), "not replaced");
        assert_eq!(std::fs::read(ours.shaders().join("11").join("cccc")).unwrap(), translation(b"new one"));
        assert!(!ours.shaders().join("12").join("dddd").exists());
        assert!(!ours.shaders().join("66").exists(), "unverified translations are not imported");
        assert_eq!(std::fs::read(ours.pipelines.join(&ours_card).join("33").join("eeee")).unwrap(), blob(b"reuse me"));
        assert!(!ours.pipelines.join(&ours_card).join("warm-manifest-v1.bin").exists());
        assert!(!ours.pipelines.join(&other_card).exists(), "another card's blobs are not imported");
        // The sources are all still there.
        assert!(old.join("shaders").join("11").join("cccc").exists());
        assert!(old.join("pipelines").join(&ours_card).join("33").join("eeee").exists());

        // Freeing deletes the stale folders only.
        free(&found, &ours);
        assert!(!ours.pipelines.join(&old_card).exists());
        assert!(!old.join("pipelines").join(&old_card).exists());
        assert!(old.join("pipelines").join(&other_card).exists());
        assert!(old.join("pipelines").join(&ours_card).exists());
        assert!(old.join("shaders").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_cache_is_weighed_without_failing() {
        let dir = scratch("damaged");
        let root = dir.join("x").join("cache");
        std::fs::create_dir_all(root.join("shaders").join("zz")).unwrap();
        std::fs::write(root.join("shaders").join("not-a-folder"), b"\0").unwrap();
        std::fs::write(root.join(protocol::STAMP_FILE), [0xff, 0x00, 0x13]).unwrap();
        std::fs::create_dir_all(root.join("pipelines").join("blobs-windows-v1-garbage")).unwrap();
        std::fs::write(root.join("pipelines").join("blobs-windows-v1-garbage").join("00"), b"file, not folder").unwrap();
        let ours = Ours { root: dir.join("active"), pipelines: dir.join("active").join("pipelines"), translator: "a".repeat(64), card: card("c", 1) };
        let places = Places { named: vec![root.clone(), dir.join("missing")], ..Places::default() };
        let found = find(&places, &ours, &AtomicBool::new(false), &AtomicU64::new(0));
        assert_eq!(found.others(), 0, "nothing with entries");
        assert_eq!(found.reusable(), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A search has a time limit: past it, it stops with what it has and
    /// says it was cut short.
    #[test]
    fn a_search_stops_at_its_time_limit() {
        let dir = scratch("limit");
        let old = dir.join("Larp-old").join("cache");
        std::fs::create_dir_all(old.join("shaders").join("11")).unwrap();
        std::fs::write(old.join("shaders").join("11").join("aaaa"), translation(b"x")).unwrap();
        let ours = Ours {
            root: dir.join("Larp").join("cache"),
            pipelines: dir.join("Larp").join("cache").join("pipelines"),
            translator: "a".repeat(64),
            card: card("c", 1),
        };
        let places = Places { launcher_root: Some(dir.join("Larp")), drives: vec![dir.clone()], ..Places::default() };
        let (cancel, progress) = (AtomicBool::new(false), AtomicU64::new(0));
        let began = Instant::now();
        let found = find_within(&places, &ours, &cancel, &progress, Duration::ZERO);
        assert!(found.cut_short);
        assert!(found.caches.is_empty(), "nothing weighed past the limit");
        assert!(began.elapsed() < Duration::from_secs(5));
        let found = find_within(&places, &ours, &cancel, &progress, FIND_TIME);
        assert!(!found.cut_short);
        assert_eq!(found.others(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_name_their_pipeline_folder() {
        assert_eq!(setting_value("a=1\npipeline_cache_dir = \"D:\\pso\"\n", "pipeline_cache_dir"), Some("D:\\pso".into()));
        assert_eq!(setting_value("pipeline_cache_dir=default", "pipeline_cache_dir"), None);
        assert_eq!(setting_value("pipeline_cache_dir=", "pipeline_cache_dir"), None);
        assert_eq!(setting_value("nothing", "pipeline_cache_dir"), None);
    }
}
