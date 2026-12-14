//! Repair install: every file of the installed build checked against its
//! own `manifest.sha256`, and the missing or damaged ones put back from that
//! same build's zip, through the updater's checks and swap.
//!
//! 1. [`check`]: `build.txt` and `manifest.sha256` read, every listed file
//!    hashed (on the caller's thread, with progress), what is missing or
//!    damaged listed. Files the manifest does not list are not looked at,
//!    and the player's own (cache, data, saves, logs, `*.ini`) are passed
//!    over even when a manifest lists them.
//! 2. [`source`]: where the files come back from. The build's zip where the
//!    updater looks for zips ([`zips_of`]: `ViceLarp-<commit>.zip` first);
//!    else GitHub's, when GitHub's newest build is this one (downloaded the
//!    updater's way, checked by size and SHA-256); a newer build there is
//!    offered as an update instead (it replaces every file); else the zip
//!    to put in Downloads, by name.
//! 3. [`repair`]: the zip opened and verified as an update's is, its build
//!    held against the installed one, and the installed manifest trusted
//!    only when it lists what the zip's lists; then only the broken files
//!    staged ([`Package::stage_only`]) and swapped in under the updater's
//!    journal, every one put back if one cannot be replaced. The launcher
//!    among them is replaced as an update replaces it, and started again
//!    the same way (`UPDATED_ARG`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::github::{self, Release};
use super::{
    Candidate, EXE, Error, Installed, MANIFEST_FILE, Manifest, Package, Progress, Relation, Stage,
    Stamp, every_zip, file_sha, installed, is_file, open, players, relation, short, swap, target_of,
    under,
};

/// What a check of the installed files found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    /// The build checked: `build.txt`'s, else the running launcher's own
    /// stamp; none when neither says.
    pub build: Option<Stamp>,
    /// Files the manifest lists that were checked.
    pub listed: usize,
    /// Listed and not there (or a folder in their place).
    pub missing: Vec<String>,
    /// There, and not what the manifest says (or unreadable).
    pub damaged: Vec<String>,
    /// Why the manifest could not be used: then nothing was checked, and
    /// the build's zip has the list.
    pub no_list: Option<String>,
    /// Stopped before the end (the game started).
    pub stopped: bool,
}

impl Checked {
    /// Every file the manifest lists is as it says.
    pub fn whole(&self) -> bool {
        self.no_list.is_none()
            && !self.stopped
            && self.missing.is_empty()
            && self.damaged.is_empty()
    }

    /// What a repair puts back: the missing and damaged files.
    pub fn broken(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .missing
            .iter()
            .chain(&self.damaged)
            .cloned()
            .collect();
        all.sort();
        all
    }

    /// Files a repair puts back, as far as the check knows (none when the
    /// manifest could not be read: the zip's list says).
    pub fn count(&self) -> usize {
        self.missing.len() + self.damaged.len()
    }
}

/// Checks every file the installed `manifest.sha256` under `root` lists
/// against it; `running` is the launcher's own build, for a folder whose
/// `build.txt` is gone. Stops between two files when `stop` is set.
pub fn check(
    root: &Path,
    running: Option<&Stamp>,
    progress: &Progress,
    stop: &AtomicBool,
) -> Checked {
    let build = installed(root)
        .map(|b| Stamp {
            commit: b.commit,
            time: b.time,
        })
        .or_else(|| running.cloned());
    let mut checked = Checked {
        build,
        ..Checked::default()
    };
    let manifest = match installed_manifest(root) {
        Ok(m) => m,
        Err(why) => {
            checked.no_list = Some(why);
            return checked;
        }
    };
    let files: Vec<&(String, [u8; 32])> = manifest
        .files
        .iter()
        .filter(|(rel, _)| !players(rel))
        .collect();
    progress.begin(Stage::Checking, files.len());
    for (rel, sha) in files {
        if stop.load(Ordering::Relaxed) {
            checked.stopped = true;
            break;
        }
        let path = under(root, &target_of(root, rel));
        if !is_file(&path) {
            checked.missing.push(rel.clone());
        } else if file_sha(&path) != Some(*sha) {
            checked.damaged.push(rel.clone());
        }
        checked.listed += 1;
        progress.step();
    }
    checked
}

/// The installed `manifest.sha256`, or why it cannot be used.
fn installed_manifest(root: &Path) -> Result<Manifest, String> {
    let text = match std::fs::read(root.join(MANIFEST_FILE)) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| format!("{MANIFEST_FILE} is damaged"))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{MANIFEST_FILE} is missing"));
        }
        Err(e) => return Err(format!("{MANIFEST_FILE} could not be read ({e})")),
    };
    match Manifest::parse(&text) {
        Ok(m) if !m.files.is_empty() => Ok(m),
        _ => Err(format!("{MANIFEST_FILE} is damaged")),
    }
}

/// The name of build `commit`'s zip, as the releases name it.
pub fn zip_name_of(commit: &str) -> String {
    format!("ViceLarp-{}.zip", short(commit))
}

/// The zips of build `commit` in `dirs` (where the updater looks), in the
/// order a repair tries them ([`rank`]): one found damaged is passed over
/// for the next.
pub fn zips_of(dirs: &[PathBuf], root: &Path, commit: &str) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = every_zip(dirs)
        .into_iter()
        .filter(|c| c.commit.eq_ignore_ascii_case(commit))
        .collect();
    found.sort_by_cached_key(|c| rank(c, root, commit));
    found
}

/// A zip's place among those of one build: the build's own name first, then
/// one GitHub's download put in `updates\`, then any other name; by path
/// within each.
fn rank(c: &Candidate, root: &Path, commit: &str) -> (u8, PathBuf) {
    let named = c.file_name().eq_ignore_ascii_case(&zip_name_of(commit));
    let fetched = c.path.parent() == Some(root.join(github::FOLDER).as_path());
    let first = match (named, fetched) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => 2,
    };
    (first, c.path.clone())
}

/// Where a repair of build `build` gets its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Its zips on this PC, the best first.
    Zips(Vec<Candidate>),
    /// GitHub's newest build is this one: its zip, to download first.
    Download(Release),
    /// GitHub has a newer build: an update replaces every file instead.
    Update(Release),
    /// None here, and GitHub has neither (or was not reached): the zip to
    /// put in Downloads, by name.
    Missing(String),
}

/// Where a repair of `build` gets its files, from the zips of it found here
/// and GitHub's newest build (none: not asked, or not answered).
pub fn source(zips: Vec<Candidate>, github: Option<&Release>, build: &Stamp) -> Source {
    if !zips.is_empty() {
        return Source::Zips(zips);
    }
    match github.map(|r| (r, relation(Some(build), &r.build.commit, r.build.time))) {
        Some((r, Relation::Same)) => Source::Download(r.clone()),
        Some((r, Relation::Newer)) => Source::Update(r.clone()),
        _ => Source::Missing(zip_name_of(&build.commit)),
    }
}

/// What a repair put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repaired {
    pub installed: Installed,
    /// The files put back, from the root, the launcher last.
    pub files: Vec<String>,
}

impl Repaired {
    /// The launcher was among them: it starts again, as after an update.
    pub fn launcher(&self) -> bool {
        self.files.iter().any(|f| f.eq_ignore_ascii_case(EXE))
    }
}

/// Whether `package`'s manifest lists what `installed` lists: the same
/// files (whatever their case) with the same SHA-256.
fn same_list(installed: &Manifest, package: &Package) -> bool {
    let ours: HashMap<String, [u8; 32]> = installed
        .files
        .iter()
        .map(|(p, sha)| (p.to_ascii_lowercase(), *sha))
        .collect();
    let theirs: HashMap<String, [u8; 32]> = package
        .files
        .iter()
        .filter_map(|f| Some((f.path.to_ascii_lowercase(), f.sha?)))
        .collect();
    ours == theirs
}

/// Puts back the installed build `commit`'s files `broken` (paths as the
/// installed manifest lists them) from `zip`, a zip of that same build:
/// opened and verified as an update's, staged for those files alone, and
/// swapped in under the updater's journal. When the installed manifest
/// cannot be read or does not list what the zip's lists, it is not trusted:
/// every file that differs from the zip's list is put back, the manifest
/// with them.
pub fn repair(
    zip: &Path,
    root: &Path,
    commit: &str,
    broken: &[String],
    progress: &Progress,
) -> Result<Repaired, Error> {
    progress.begin(Stage::Reading, 0);
    let mut package = open(zip)?;
    if !package.build.commit.eq_ignore_ascii_case(commit) {
        return Err(Error::Incomplete(format!(
            "{} is build {}, not this build {}",
            zip.file_name()
                .map_or_else(|| zip.display().to_string(), |n| n.to_string_lossy().into_owned()),
            short(&package.build.commit),
            short(commit)
        )));
    }
    let trusted = installed_manifest(root).is_ok_and(|m| same_list(&m, &package));
    package.verify(progress)?;
    let only: HashSet<String> = if trusted {
        broken.iter().map(|p| p.to_ascii_lowercase()).collect()
    } else {
        package
            .files
            .iter()
            .map(|f| f.path.to_ascii_lowercase())
            .collect()
    };
    let staged = package.stage_only(root, &only, progress)?;
    drop(package);
    let files = staged.targets();
    let installed = if files.is_empty() {
        Installed {
            build: staged.build.clone(),
            replaced: 0,
        }
    } else {
        swap(staged, progress)?
    };
    Ok(Repaired { installed, files })
}

/// Whether a repair from a zip failed for the zip's sake (not a zip of
/// this build, not whole, not readable): the next zip of the build may do.
fn zip_fault(e: &Error) -> bool {
    matches!(
        e,
        Error::BeforeUpdater
            | Error::Unreadable(_)
            | Error::UnsafeName(_)
            | Error::Damaged(_)
            | Error::Incomplete(_)
    )
}

/// [`repair`] from the first of `zips` that is whole: the zip used and what
/// it put back, or the last zip's refusal. A failure to replace a file (all
/// put back) stops there.
pub fn repair_from(
    zips: &[PathBuf],
    root: &Path,
    commit: &str,
    broken: &[String],
    progress: &Progress,
) -> Result<(PathBuf, Repaired), Error> {
    let mut last = Error::Incomplete(format!("no zip of build {} was found", short(commit)));
    for zip in zips {
        match repair(zip, root, commit, broken, progress) {
            Ok(done) => return Ok((zip.clone(), done)),
            Err(e) if zip_fault(&e) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// Downloads `release` (GitHub's newest build, this same one) into
/// `updates\` the updater's way, then repairs from it.
pub fn download_and_repair(
    release: &Release,
    root: &Path,
    commit: &str,
    broken: &[String],
    progress: &Progress,
) -> Result<(PathBuf, Repaired), String> {
    let zip = github::download(release, root)?;
    repair_from(&[zip], root, commit, broken, progress).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
