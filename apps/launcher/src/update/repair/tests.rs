//! The repair against real folders and zips, written into temporary folders
//! with the updater's own test helpers: the check, the zip chosen, and the
//! files put back, alone, or all put back when one cannot be.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::*;
use crate::update::github::Asset;
use crate::update::tests::{COMMIT, TIME, get, package_files, put, scratch, tree, write_zip};
use crate::update::{ASIDE, BUILD_FILE, Build, JOURNAL, STAGING, places, recover, sha256, sweep};

/// This build's files, as its zip has them.
fn build_files() -> Vec<(&'static str, &'static [u8])> {
    [
        (EXE, "launcher"),
        ("bin/larp.exe", "larp"),
        ("bin/shader-replace/a.bin", "shader table"),
        ("mods/Kerosene.asi", "kerosene"),
        ("mods/README.txt", "mods readme"),
        ("fonts/Amiri-Regular.ttf", "a font"),
        ("README-ViceLarp.txt", "readme"),
        ("gg-sdk/gg_engine.h", "// the header"),
    ]
    .into_iter()
    .map(|(name, text)| (name, text.as_bytes()))
    .collect()
}

/// The player's own files, beside the build's: never checked, never
/// written.
const PLAYERS: [(&str, &[u8]); 9] = [
    ("cache/shaders/0001.bin", b"compiled shader"),
    ("data/saves/slot1.sav", b"a save"),
    ("saves/slot2.sav", b"another save"),
    ("logs/launcher.log", b"a log"),
    ("launcher.ini", b"[launcher]\ngame_dir=D:\\Game\n"),
    ("controls.ini", b"controls"),
    ("game-dir.txt", b"D:\\Game"),
    ("mods/MyOwn.asi", b"the player's own mod"),
    ("extras/notes.txt", b"the player's notes"),
];

/// This build's package: its files, `build.txt` and `manifest.sha256`.
fn package() -> Vec<(String, Vec<u8>)> {
    package_files(&build_files(), COMMIT, TIME)
}

/// A Larp folder with this build installed whole, the player's files beside.
fn installed_whole(root: &Path) {
    for (name, data) in package() {
        put(root, &name, &data);
    }
    for (name, data) in PLAYERS {
        put(root, name, data);
    }
}

/// This build's zip, named as the releases name it, in `dir`.
fn this_zip(dir: &Path) -> PathBuf {
    let zip = dir.join(zip_name_of(COMMIT));
    std::fs::create_dir_all(dir).unwrap();
    write_zip(&zip, &package(), "");
    zip
}

fn check_now(root: &Path) -> Checked {
    check(root, None, &Progress::default(), &AtomicBool::new(false))
}

fn this_build() -> Stamp {
    Stamp {
        commit: COMMIT.to_owned(),
        time: TIME,
    }
}

/// A zip found of `commit`, at `path`.
fn found(path: &str, commit: &str) -> Candidate {
    Candidate {
        path: PathBuf::from(path),
        version: "2.0.0-amd".to_owned(),
        commit: commit.to_owned(),
        time: TIME,
        whats_new: None,
    }
}

/// GitHub's newest build: `commit`, made at `time`.
fn on_github(commit: &str, time: u64) -> Release {
    let name = zip_name_of(commit);
    Release {
        tag: format!("vicelarp-{}", short(commit)),
        page: "https://github.com/owner/releases/tree/main/latest".to_owned(),
        build: Build {
            version: "2.0.0-amd".to_owned(),
            commit: commit.to_owned(),
            time,
        },
        zip: Asset {
            url: format!("https://raw.githubusercontent.com/owner/releases/main/latest/{name}"),
            name,
            size: 1234,
        },
        sha256: "0".repeat(64),
        beta: false,
    }
}

/// The installed manifest, rewritten line by line by `edit` (none: the
/// line goes).
fn edit_manifest(root: &Path, edit: impl Fn(&str) -> Option<String>) {
    let text = std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap();
    let out: String = text.lines().filter_map(edit).map(|l| l + "\n").collect();
    std::fs::write(root.join(MANIFEST_FILE), out).unwrap();
}

// ------------------------------------------------------------ the check ---

#[test]
fn a_whole_install_checks_whole() {
    let base = scratch("repair-whole");
    let root = base.join("Larp");
    installed_whole(&root);

    let progress = Progress::default();
    let checked = check(&root, None, &progress, &AtomicBool::new(false));
    let listed = build_files().len() + 1;
    assert!(checked.whole(), "{checked:?}");
    assert_eq!(checked.listed, listed);
    assert_eq!(checked.count(), 0);
    assert_eq!(checked.build, Some(this_build()));
    assert_eq!(progress.now(), (Stage::Checking, listed, listed));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn missing_and_damaged_files_are_found_and_others_are_not_looked_at() {
    let base = scratch("repair-found");
    let root = base.join("Larp");
    installed_whole(&root);
    std::fs::remove_file(root.join("bin/larp.exe")).unwrap();
    put(&root, "mods/README.txt", b"changed by hand");
    put(&root, "fonts/Amiri-Regular.ttf", b"");
    // A folder where a file goes is a file missing.
    std::fs::remove_file(root.join("gg-sdk/gg_engine.h")).unwrap();
    put(&root, "gg-sdk/gg_engine.h/inside.txt", b"in the way");
    // The player's own files, changed or gone, are none of the check's.
    std::fs::remove_file(root.join("mods/MyOwn.asi")).unwrap();
    put(&root, "extras/notes.txt", b"other notes");
    put(&root, "cache/shaders/0002.bin", b"another shader");

    let checked = check_now(&root);
    assert!(!checked.whole());
    assert_eq!(checked.missing, ["bin/larp.exe", "gg-sdk/gg_engine.h"]);
    assert_eq!(checked.damaged, ["fonts/Amiri-Regular.ttf", "mods/README.txt"]);
    assert_eq!(checked.count(), 4);
    assert_eq!(
        checked.broken(),
        [
            "bin/larp.exe",
            "fonts/Amiri-Regular.ttf",
            "gg-sdk/gg_engine.h",
            "mods/README.txt"
        ]
    );
    assert_eq!(checked.listed, build_files().len() + 1);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_manifest_is_read_as_windows_reads_paths() {
    let base = scratch("repair-case");
    let root = base.join("Larp");
    installed_whole(&root);
    // Backslashes, uppercase digits and CRLF, as a hand-made list may have.
    edit_manifest(&root, |line| {
        let (sha, path) = line.split_at(64);
        Some(format!("{}{}\r", sha.to_ascii_uppercase(), path.replace('/', "\\")))
    });
    // A folder and a file whose case differs are the same ones on Windows.
    std::fs::rename(root.join("bin"), root.join("Bin")).unwrap();
    std::fs::rename(root.join("mods/Kerosene.asi"), root.join("mods/KEROSENE.ASI")).unwrap();
    assert!(check_now(&root).whole(), "{:?}", check_now(&root));

    put(&root, "Bin/larp.exe", b"damaged");
    let checked = check_now(&root);
    assert_eq!(checked.damaged, ["bin/larp.exe"]);
    assert!(checked.missing.is_empty());

    // Put back where it is, in the folder as it is spelled (Wine may keep
    // a folder's case through a rename that changes only that).
    let bins = || -> Vec<String> {
        std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.eq_ignore_ascii_case("bin"))
            .collect()
    };
    let spelled = bins();
    assert_eq!(spelled.len(), 1);
    let zip = this_zip(&base.join("Downloads"));
    let done = repair(&zip, &root, COMMIT, &checked.broken(), &Progress::default()).unwrap();
    // Windows finds it as bin\larp.exe; elsewhere it is looked for.
    assert_eq!(done.files.len(), 1);
    assert!(done.files[0].eq_ignore_ascii_case("bin/larp.exe"), "{:?}", done.files);
    assert_eq!(get(&root, "Bin/larp.exe").as_deref(), Some(b"larp".as_slice()));
    assert_eq!(bins(), spelled);
    assert!(check_now(&root).whole());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_players_files_are_passed_over_even_when_a_manifest_lists_them() {
    let base = scratch("repair-players");
    let root = base.join("Larp");
    put(&root, "bin/larp.exe", b"larp");
    for (name, data) in PLAYERS {
        put(&root, name, data);
    }
    let wrong = "0".repeat(64);
    let larp = sha256::hex(&sha256::digest(b"larp"));
    let manifest = format!(
        "{larp} *bin/larp.exe\n{wrong} *cache/shaders/0001.bin\n{wrong} *data/saves/slot1.sav\n\
         {wrong} *saves/gone.sav\n{wrong} *logs/launcher.log\n{wrong} *launcher.ini\n\
         {wrong} *game-dir.txt\n{wrong} *bin/settings.ini\n"
    );
    put(&root, MANIFEST_FILE, manifest.as_bytes());

    let checked = check_now(&root);
    assert!(checked.whole(), "{checked:?}");
    assert_eq!(checked.listed, 1);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn no_manifest_or_a_damaged_one_is_said_and_nothing_is_checked() {
    let base = scratch("repair-nolist");
    let root = base.join("Larp");
    installed_whole(&root);
    std::fs::remove_file(root.join(MANIFEST_FILE)).unwrap();
    let checked = check_now(&root);
    assert_eq!(checked.no_list.as_deref(), Some("manifest.sha256 is missing"));
    assert!(!checked.whole());
    assert_eq!((checked.listed, checked.count()), (0, 0));
    assert_eq!(checked.build, Some(this_build()));

    for bad in [&b"not a manifest\n"[..], b"", &[0xff, 0xfe, 0x00]] {
        put(&root, MANIFEST_FILE, bad);
        let checked = check_now(&root);
        assert_eq!(checked.no_list.as_deref(), Some("manifest.sha256 is damaged"));
        assert!(!checked.whole());
    }

    // No build.txt: the running launcher's own build is the one checked.
    std::fs::remove_file(root.join(BUILD_FILE)).unwrap();
    let running = Stamp {
        commit: "f".repeat(40),
        time: 7,
    };
    let checked = check(&root, Some(&running), &Progress::default(), &AtomicBool::new(false));
    assert_eq!(checked.build, Some(running));
    assert_eq!(check_now(&root).build, None);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_check_stops_when_it_is_told_to() {
    let base = scratch("repair-stop");
    let root = base.join("Larp");
    installed_whole(&root);
    let checked = check(&root, None, &Progress::default(), &AtomicBool::new(true));
    assert!(checked.stopped);
    assert!(!checked.whole());
    assert_eq!(checked.listed, 0);
    let _ = std::fs::remove_dir_all(&base);
}

// ----------------------------------------------------- the zip and source ---

#[test]
fn this_builds_zips_are_found_its_own_name_first_and_others_left_out() {
    let base = scratch("repair-zips");
    let root = base.join("Larp");
    let (downloads, desktop) = (base.join("Downloads"), base.join("Desktop"));
    let own = this_zip(&downloads);
    let fetched = root.join(github::FOLDER).join(format!("vicelarp-{COMMIT}.zip"));
    let renamed = desktop.join("ViceLarp copy.zip");
    for path in [&fetched, &renamed] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::copy(&own, path).unwrap();
    }
    let other = "9".repeat(40);
    write_zip(
        &downloads.join("ViceLarp-99999999.zip"),
        &package_files(&build_files(), &other, TIME + 10),
        "",
    );
    std::fs::write(downloads.join("ViceLarp-12345678.zip"), b"not a zip").unwrap();

    let dirs = places(Some(downloads.clone()), Some(desktop.clone()), &root);
    let paths = |commit: &str| -> Vec<PathBuf> {
        zips_of(&dirs, &root, commit).into_iter().map(|c| c.path).collect()
    };
    assert_eq!(paths(COMMIT), [own.clone(), fetched.clone(), renamed.clone()]);
    assert_eq!(paths(&COMMIT.to_ascii_uppercase()), [own, fetched, renamed]);
    assert_eq!(paths(&other), [downloads.join("ViceLarp-99999999.zip")]);
    assert!(paths(&"0".repeat(40)).is_empty());
    assert_eq!(zip_name_of(COMMIT), "ViceLarp-1a2b3c4d.zip");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_files_come_from_a_zip_here_else_github_s_same_build_else_by_name() {
    let build = this_build();
    let zip = found("Downloads/ViceLarp-1a2b3c4d.zip", COMMIT);
    let same = on_github(COMMIT, TIME);
    let newer = on_github(&"9".repeat(40), TIME + 100);
    let older = on_github(&"8".repeat(40), TIME - 100);
    let missing = Source::Missing("ViceLarp-1a2b3c4d.zip".to_owned());

    // A zip here comes first, whatever GitHub has.
    for github in [None, Some(&same), Some(&newer), Some(&older)] {
        assert_eq!(source(vec![zip.clone()], github, &build), Source::Zips(vec![zip.clone()]));
    }
    assert_eq!(source(Vec::new(), Some(&same), &build), Source::Download(same.clone()));
    assert_eq!(source(Vec::new(), Some(&newer), &build), Source::Update(newer.clone()));
    assert_eq!(source(Vec::new(), Some(&older), &build), missing);
    assert_eq!(source(Vec::new(), None, &build), missing);
}

// --------------------------------------------------------- the repair ---

#[test]
fn a_repair_puts_back_the_broken_files_alone_the_launcher_last() {
    let base = scratch("repair-put-back");
    let root = base.join("Larp");
    installed_whole(&root);
    let whole = tree(&root);
    let untouched = root.join("gg-sdk/gg_engine.h");
    let when = std::fs::metadata(&untouched).unwrap().modified().unwrap();
    std::fs::remove_file(root.join("bin/larp.exe")).unwrap();
    put(&root, "mods/README.txt", b"changed by hand");
    put(&root, EXE, b"a damaged launcher");
    let checked = check_now(&root);
    assert_eq!(checked.count(), 3);

    let zip = this_zip(&base.join("Downloads"));
    let progress = Progress::default();
    let done = repair(&zip, &root, COMMIT, &checked.broken(), &progress).unwrap();
    assert_eq!(done.files, ["bin/larp.exe", "mods/README.txt", EXE]);
    assert!(done.launcher());
    assert_eq!(done.installed.replaced, 3);
    assert_eq!(done.installed.build.commit, COMMIT);
    assert_eq!(progress.now(), (Stage::Replacing, 3, 3));
    // The damaged ones wait beside, as after an update, until the next start.
    assert_eq!(
        get(&root, &format!("{EXE}{ASIDE}")).as_deref(),
        Some(b"a damaged launcher".as_slice())
    );
    assert!(!root.join(STAGING).exists() && !root.join(JOURNAL).exists());
    assert_eq!(std::fs::metadata(&untouched).unwrap().modified().unwrap(), when);

    assert_eq!(recover(&root), None);
    assert!(sweep(&root).is_empty());
    assert_eq!(tree(&root), whole);
    assert!(check_now(&root).whole());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_repair_with_nothing_broken_changes_nothing() {
    let base = scratch("repair-nothing");
    let root = base.join("Larp");
    installed_whole(&root);
    let whole = tree(&root);
    let zip = this_zip(&base.join("Downloads"));
    let done = repair(&zip, &root, COMMIT, &[], &Progress::default()).unwrap();
    assert!(done.files.is_empty() && !done.launcher());
    assert_eq!(done.installed.replaced, 0);
    assert_eq!(tree(&root), whole);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_zip_of_another_build_is_refused_and_nothing_changes() {
    let base = scratch("repair-other");
    let root = base.join("Larp");
    installed_whole(&root);
    std::fs::remove_file(root.join("bin/larp.exe")).unwrap();
    let before = tree(&root);
    // Named as this build's, made from another.
    let zip = base.join(zip_name_of(COMMIT));
    write_zip(&zip, &package_files(&build_files(), &"9".repeat(40), TIME + 10), "");

    let broken = check_now(&root).broken();
    let err = repair(&zip, &root, COMMIT, &broken, &Progress::default()).unwrap_err();
    assert_eq!(
        err,
        Error::Incomplete("ViceLarp-1a2b3c4d.zip is build 99999999, not this build 1a2b3c4d".into())
    );
    assert!(err.to_string().ends_with("Nothing was changed."));
    assert_eq!(tree(&root), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_that_cannot_be_replaced_puts_every_file_back() {
    let base = scratch("repair-blocked");
    let root = base.join("Larp");
    installed_whole(&root);
    // By path: bin\larp.exe goes in, gg-sdk\gg_engine.h cannot (a folder of
    // the player's is in its way), mods\README.txt is never reached.
    put(&root, "bin/larp.exe", b"damaged larp");
    std::fs::remove_file(root.join("gg-sdk/gg_engine.h")).unwrap();
    put(&root, "gg-sdk/gg_engine.h/inside.txt", b"in the way");
    put(&root, "mods/README.txt", b"changed by hand");
    let before = tree(&root);
    let broken = check_now(&root).broken();
    assert_eq!(broken.len(), 3);

    let (one, two) = (this_zip(&base.join("Downloads")), this_zip(&base.join("Desktop")));
    let err = repair_from(&[one, two], &root, COMMIT, &broken, &Progress::default()).unwrap_err();
    match &err {
        Error::Swap { file, undo, .. } => {
            assert_eq!(file, "gg-sdk/gg_engine.h");
            assert_eq!(undo, &Ok(()));
        }
        other => panic!("{other:?}"),
    }
    assert!(err.to_string().contains("Every file was put back"));
    assert_eq!(tree(&root), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_installed_manifest_unlike_the_zips_is_not_trusted() {
    let base = scratch("repair-untrusted");
    let root = base.join("Larp");
    installed_whole(&root);
    let whole = tree(&root);
    // The installed list leaves a file out and has another wrong: the check
    // can only go by it, the repair goes by the zip's.
    edit_manifest(&root, |line| {
        if line.ends_with("README-ViceLarp.txt") {
            None
        } else if line.ends_with("gg-sdk/gg_engine.h") {
            Some(format!("{} *gg-sdk/gg_engine.h", "0".repeat(64)))
        } else {
            Some(line.to_owned())
        }
    });
    std::fs::remove_file(root.join("README-ViceLarp.txt")).unwrap();
    let checked = check_now(&root);
    assert!(checked.missing.is_empty());
    assert_eq!(checked.damaged, ["gg-sdk/gg_engine.h"]);

    let zip = this_zip(&base.join("Downloads"));
    let done = repair(&zip, &root, COMMIT, &checked.broken(), &Progress::default()).unwrap();
    // gg_engine.h is as the zip has it: left be.
    assert_eq!(done.files, ["README-ViceLarp.txt", MANIFEST_FILE]);
    assert!(sweep(&root).is_empty());
    assert_eq!(tree(&root), whole);
    assert!(check_now(&root).whole());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn with_no_manifest_the_zips_list_is_used() {
    let base = scratch("repair-nomanifest");
    let root = base.join("Larp");
    installed_whole(&root);
    let whole = tree(&root);
    std::fs::remove_file(root.join(MANIFEST_FILE)).unwrap();
    std::fs::remove_file(root.join("bin/larp.exe")).unwrap();
    assert!(check_now(&root).no_list.is_some());

    let zip = this_zip(&base.join("Downloads"));
    let done = repair(&zip, &root, COMMIT, &[], &Progress::default()).unwrap();
    assert_eq!(done.files, ["bin/larp.exe", MANIFEST_FILE]);
    assert_eq!(tree(&root), whole);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_damaged_zip_is_passed_over_for_the_next() {
    let base = scratch("repair-next");
    let root = base.join("Larp");
    installed_whole(&root);
    let whole = tree(&root);
    std::fs::remove_file(root.join("bin/larp.exe")).unwrap();
    let broken = check_now(&root).broken();
    let before = tree(&root);

    // A file of the first zip is not what its manifest says.
    let mut files = package();
    let larp = files.iter_mut().find(|(n, _)| n == "bin/larp.exe").unwrap();
    larp.1 = b"larq".to_vec();
    let bad = base.join("Downloads").join(zip_name_of(COMMIT));
    std::fs::create_dir_all(bad.parent().unwrap()).unwrap();
    write_zip(&bad, &files, "");
    let good = this_zip(&base.join("Desktop"));

    let err = repair_from(std::slice::from_ref(&bad), &root, COMMIT, &broken, &Progress::default());
    assert!(matches!(err, Err(Error::Damaged(_))), "{err:?}");
    assert_eq!(tree(&root), before);
    let none = repair_from(&[], &root, COMMIT, &broken, &Progress::default());
    assert!(matches!(none, Err(Error::Incomplete(_))), "{none:?}");

    let zips = [bad, good.clone()];
    let (used, done) = repair_from(&zips, &root, COMMIT, &broken, &Progress::default()).unwrap();
    assert_eq!(used, good);
    assert_eq!(done.files, ["bin/larp.exe"]);
    assert_eq!(tree(&root), whole);
    let _ = std::fs::remove_dir_all(&base);
}
