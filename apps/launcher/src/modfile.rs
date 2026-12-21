//! A mod file you downloaded yourself, in your own browser: added from the
//! Mods page ("Add a mod file you downloaded…", `ui/modfile.rs`).
//!
//! The file is copied into the quarantine folder, as a download from the
//! library is, and goes through the same look ([`crate::modget::prepare`]):
//! its SHA-256, a zip's listing screened, programs and stand-in DLLs left
//! out or refused, what its imports say it can do. Then the same install on
//! trial with its checkpoint ([`crate::trial::install`]). Nothing is run.
//!
//! It is kept under a key of its own, `local_file/<name>`: GitHub gives no
//! owner with `_`, so the key can never be a repository there, and GitHub is
//! never asked about it ([`crate::modlib::is_local`]). Its sign is always
//! Not tested.

use std::path::Path;

use crate::modget::{self, Prepared};
use crate::modlib::{self as lib, LOCAL_OWNER};

/// The longest file name taken, in bytes.
const MAX_NAME: usize = 120;
/// The longest a key's name part is.
const MAX_SLUG: usize = 60;

/// A file picked and looked at: what the confirmation sheet shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// Its shown name: the file's, without the browser's " (1)".
    pub name: String,
    pub prepared: Prepared,
}

/// Archives ViceLarp does not open: unpacked by you first.
const ARCHIVES: &[&str] = &[
    "7z", "rar", "tar", "gz", "xz", "bz2", "cab", "iso", "tgz", "zst",
];

/// Its sign: always Not tested. ViceLarp has no record (`crate::vetted`,
/// `crate::sandboxed`) under a key of this kind.
pub const SIGN: lib::Sign = lib::Sign::NotTested;

/// Why a picked file is refused before anything is copied, by its name and
/// size: a program or installer, an archive ViceLarp does not open, not a
/// mod file, an empty or oversized file, a name too long.
pub fn refusal(name: &str, size: u64) -> Option<String> {
    let shown = lib::plain(name);
    if name.len() > MAX_NAME {
        return Some("Its name is too long to keep: rename it shorter, then add it again.".into());
    }
    let ext = name
        .rsplit_once('.')
        .map_or_else(String::new, |(_, e)| e.to_ascii_lowercase());
    if modget::NEVER.contains(&ext.as_str()) {
        return Some(format!(
            "{shown} is a program or installer. ViceLarp never runs one: add the mod's .asi or .dll file instead."
        ));
    }
    if modget::asset_kind(name).is_none() {
        if ARCHIVES.contains(&ext.as_str()) {
            return Some(
                "ViceLarp opens .zip files only. Unpack it yourself, then add the .asi or .dll file from it."
                    .into(),
            );
        }
        return Some(format!(
            "{shown} is not a mod file: pick a .asi, .dll or .zip file."
        ));
    }
    if size == 0 {
        return Some(format!("{shown} is empty: is it still downloading?"));
    }
    if size > modget::MAX_ASSET {
        return Some(format!(
            "{shown} is {}, more than a mod is ({} at most).",
            crate::fmt::bytes(size),
            crate::fmt::bytes(modget::MAX_ASSET)
        ));
    }
    None
}

/// `stem` without a browser's copy number at its end (" (1)").
fn without_copy_number(stem: &str) -> &str {
    let Some(open) = stem.strip_suffix(')').and_then(|s| s.rfind('(')) else {
        return stem;
    };
    let (before, number) = (&stem[..open], &stem[open + 1..stem.len() - 1]);
    if !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
        && (before.is_empty() || before.ends_with(' '))
    {
        before.trim_end()
    } else {
        stem
    }
}

/// The file's name as it is installed: cleaned for showing, the browser's
/// " (1)" taken off its stem. `None`: not a name that can be kept.
pub fn file_name(name: &str) -> Option<String> {
    let clean = lib::plain(name);
    let (stem, ext) = clean.rsplit_once('.')?;
    let stem = without_copy_number(stem).trim();
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    let out = format!("{stem}.{ext}");
    crate::update::safe_path(&out).filter(|p| *p == out)
}

/// The shown name: the stem of [`file_name`].
pub fn shown_name(file: &str) -> String {
    file.rsplit_once('.')
        .map_or(file, |(stem, _)| stem)
        .to_owned()
}

/// `v1`, `v1.2`, `1.2.3`: a version (a bare number is not: "Speedo 2").
fn is_version(t: &str) -> bool {
    let (v, rest) = match t.strip_prefix(['v', 'V']) {
        Some(rest) => (true, rest),
        None => (false, t),
    };
    !rest.is_empty()
        && rest
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && (v || rest.contains('.'))
}

/// `beta`, `rc1`, `alpha2`: what follows a version.
fn is_pre(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    ["alpha", "beta", "rc", "pre", "preview"].iter().any(|w| {
        lower
            .strip_prefix(w)
            .is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    })
}

/// The key's name part, from the file's stem: lower case letters, digits
/// and `-`, a version at its end left off (so a newer file of the same mod
/// is an update of it). Empty when nothing is left.
pub fn slug_of(file: &str) -> String {
    let stem = without_copy_number(file.rsplit_once('.').map_or(file, |(stem, _)| stem));
    let mut words: Vec<&str> = stem
        .split([' ', '_', '-'])
        .filter(|w| !w.is_empty())
        .collect();
    while let [.., before, last] = words[..] {
        if is_version(last) {
            words.pop();
        } else if is_pre(last) && words.len() > 2 && is_version(before) {
            words.truncate(words.len() - 2);
        } else {
            break;
        }
    }
    let mut out = String::new();
    for c in words.join("-").chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(MAX_SLUG);
    out.trim_end_matches('-').to_owned()
}

/// The start of a SHA-256, lower case.
fn sha_start(sha256: &str) -> String {
    sha256.get(..12).unwrap_or(sha256).to_ascii_lowercase()
}

/// The key a file is kept under: `local_file/<slug>`, or
/// `local_file/mod-<its SHA-256's start>` when its name gives no slug.
pub fn key(file: &str, sha256: &str) -> String {
    match slug_of(file) {
        slug if slug.is_empty() => format!("{LOCAL_OWNER}/mod-{}", sha_start(sha256)),
        slug => format!("{LOCAL_OWNER}/{slug}"),
    }
}

/// Its tag: the start of its SHA-256.
pub fn tag(sha256: &str) -> String {
    format!("file-{}", sha_start(sha256))
}

/// Copies `src` to a new `dst`, at most a byte more than a mod may be.
fn copy_capped(src: &Path, dst: &Path) -> std::io::Result<u64> {
    use std::io::Read as _;
    let mut from = std::fs::File::open(src)?.take(modget::MAX_ASSET + 1);
    let mut to = std::fs::File::create(dst)?;
    std::io::copy(&mut from, &mut to)
}

/// Copies `src` into its quarantine folder under `root` and looks at the
/// copy ([`modget::prepare`]). Refused (and the quarantine cleared) for what
/// [`refusal`] says, a file in the mods folder already, a stand-in DLL, a
/// zip with nothing to install, or a file that changed while it was copied.
/// Nothing is run, and your file is left where it is.
pub fn bring_in(root: &Path, src: &Path) -> Result<Picked, String> {
    let raw = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or("That is not a file.")?;
    let unreadable = |e: std::io::Error| format!("{} could not be read ({e}).", lib::plain(&raw));
    let meta = std::fs::metadata(src).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(format!("{} is not a file.", lib::plain(&raw)));
    }
    if let Some(why) = refusal(&raw, meta.len()) {
        return Err(why);
    }
    if src.starts_with(root.join("mods")) {
        return Err(
            "It is in your mods folder already: it loads as it is, and Your mods switches it."
                .into(),
        );
    }
    let name = file_name(&raw).ok_or_else(|| {
        "Its name is not one ViceLarp can keep: rename it, then add it again.".to_owned()
    })?;
    let sha = modget::file_sha256(src).map_err(unreadable)?;
    let (repo, tag) = (key(&name, &sha), tag(&sha));
    let dir = modget::quarantine_dir(root, &repo, &tag);
    let _ = std::fs::remove_dir_all(&dir);
    let fail = |why: String| -> Result<Picked, String> {
        modget::clear_quarantine(root, &repo, &tag);
        Err(why)
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return fail(format!("The quarantine folder could not be made ({e})."));
    }
    // Never under a name Windows would run or load by a double click.
    let file = dir.join(format!("{}.download", modget::folder_name(&name)));
    if let Err(e) = copy_capped(src, &file) {
        return fail(format!("{} could not be copied ({e}).", lib::plain(&raw)));
    }
    let asset = modget::Asset {
        name: name.clone(),
        size: meta.len(),
        url: String::new(),
        digest: None,
    };
    let prepared = match modget::prepare(&repo, 0, &tag, &asset, &file, &dir) {
        Ok(p) => p,
        Err(why) => return fail(why),
    };
    if !prepared.sha256.eq_ignore_ascii_case(&sha) {
        let why = "The file changed while it was copied: is it still downloading? Add it again once it is done.";
        return fail(why.into());
    }
    Ok(Picked {
        name: shown_name(&name),
        prepared,
    })
}

/// Where the sheet says it came from: a file of yours, or a GitHub
/// repository's release.
pub fn source_words(repo: &str) -> String {
    if lib::is_local(repo) {
        "From a file you chose on this PC. ViceLarp has not read its code and cannot say where it came from."
            .into()
    } else {
        format!(
            "From github.com/{repo}, as its author published it. ViceLarp has not read its code and did not build it."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modfacts::tests::Pe;
    use crate::modget::tests::{temp, zip_of};

    fn asi() -> Vec<u8> {
        Pe {
            imports: vec![("KERNEL32.dll", vec!["GetModuleHandleW"])],
            ..Pe::default()
        }
        .build()
    }

    fn quarantine(root: &Path) -> std::path::PathBuf {
        root.join(modget::QUARANTINE)
    }

    /// The sign a library row with this key would show.
    fn row_sign(p: &Prepared) -> lib::Sign {
        let repo = lib::Repo {
            id: p.repo_id,
            full_name: p.repo.clone(),
            description: String::new(),
            stars: 0,
            license: String::new(),
            pushed: 0,
            fork: false,
            topics: Vec::new(),
            archived: false,
            created: 0,
        };
        let live = crate::sandboxed::Live {
            release: None,
            downloaded: Some(&p.sha256),
        };
        lib::sign(&lib::Entry::of(repo), live)
    }

    #[test]
    fn a_mod_file_you_downloaded_is_copied_looked_at_and_not_tested() {
        let root = temp("modfile-asi");
        let downloads = root.join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let src = downloads.join("PoliceMod-v1.2 (1).asi");
        std::fs::write(&src, asi()).unwrap();
        let picked = bring_in(&root, &src).expect("a .asi is taken");
        let p = &picked.prepared;
        assert_eq!(picked.name, "PoliceMod-v1.2");
        assert_eq!(p.repo, "local_file/policemod");
        assert_eq!(
            p.repo_id, 0,
            "no GitHub id: the update watch never asks about it"
        );
        assert!(lib::valid_full_name(&p.repo) && lib::is_local(&p.repo));
        let sha = modget::file_sha256(&src).unwrap();
        assert_eq!(p.sha256, sha);
        assert_eq!(p.tag, format!("file-{}", sha[..12].to_ascii_lowercase()));
        assert_eq!(p.digest_matches, None, "no published SHA-256 to match");
        assert_eq!(p.asset, "PoliceMod-v1.2.asi");
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0].rel, "PoliceMod-v1.2.asi");
        assert!(p.files[0].facts.is_some(), "it was looked at");
        // The copy waits in the quarantine, as a download does; yours is kept.
        let dir = modget::quarantine_dir(&root, &p.repo, &p.tag);
        assert!(p.files[0].from.starts_with(&dir));
        assert!(p.files[0].from.to_string_lossy().ends_with(".download"));
        assert!(src.is_file());
        assert!(p.strong().is_empty());
        assert_eq!(
            (SIGN, row_sign(p)),
            (lib::Sign::NotTested, lib::Sign::NotTested)
        );
        modget::clear_quarantine(&root, &p.repo, &p.tag);
        assert!(!quarantine(&root).exists());
    }

    #[test]
    fn programs_installers_and_other_files_are_refused_before_a_copy() {
        let root = temp("modfile-refused");
        for (name, says) in [
            ("PoliceMod-Setup.exe", "program or installer"),
            ("installer.msi", "program or installer"),
            ("run.bat", "program or installer"),
            ("install.ps1", "program or installer"),
            ("go.cmd", "program or installer"),
            ("PoliceMod.7z", "Unpack it yourself"),
            ("PoliceMod.rar", "Unpack it yourself"),
            ("readme.txt", "not a mod file"),
            ("noextension", "not a mod file"),
        ] {
            let src = root.join(name);
            std::fs::write(&src, b"MZ not really").unwrap();
            let why = bring_in(&root, &src).expect_err(name);
            assert!(why.contains(says), "{name}: {why}");
            assert!(!quarantine(&root).exists(), "{name}: nothing was copied");
        }
        // By size: empty, and more than a mod is (a sparse file).
        let empty = root.join("empty.asi");
        std::fs::write(&empty, b"").unwrap();
        assert!(bring_in(&root, &empty).unwrap_err().contains("empty"));
        let huge = root.join("huge.zip");
        std::fs::File::create(&huge)
            .unwrap()
            .set_len(modget::MAX_ASSET + 1)
            .unwrap();
        assert!(
            bring_in(&root, &huge)
                .unwrap_err()
                .contains("more than a mod is")
        );
        // A name too long to keep.
        let long = format!("{}.asi", "a".repeat(MAX_NAME));
        assert!(refusal(&long, 10).unwrap().contains("rename it"));
        // One in the mods folder already.
        let mods = root.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("Speedo.asi"), asi()).unwrap();
        assert!(
            bring_in(&root, &mods.join("Speedo.asi"))
                .unwrap_err()
                .contains("mods folder already")
        );
        assert!(!quarantine(&root).exists());
        // A file that is not there.
        assert!(bring_in(&root, &root.join("gone.asi")).is_err());
        assert_eq!(refusal("Police.asi", 10), None);
        assert_eq!(refusal("Police.DLL", 10), None);
        assert_eq!(refusal("Police.zip", 10), None);
    }

    #[test]
    fn a_stand_in_dll_alone_is_refused_with_a_plain_reason() {
        let root = temp("modfile-proxy");
        // Loose: prepare's own rule, and the copy is cleared.
        let src = root.join("dinput8.dll");
        std::fs::write(&src, asi()).unwrap();
        let why = bring_in(&root, &src).unwrap_err();
        assert!(why.contains("stands in for a Windows DLL"), "{why}");
        assert!(!quarantine(&root).exists());
        // In a zip with nothing else to load: named.
        let zip = root.join("Loader.zip");
        std::fs::write(
            &zip,
            zip_of(&[("Loader/dinput8.dll", &asi()), ("Loader/readme.txt", b"hi")]),
        )
        .unwrap();
        let why = bring_in(&root, &zip).unwrap_err();
        assert!(
            why.starts_with("Its only DLL, dinput8.dll, stands in for a Windows DLL"),
            "{why}"
        );
        assert!(!quarantine(&root).exists());
        // Beside a mod: left out, the mod taken.
        let zip = root.join("PoliceMod.zip");
        std::fs::write(
            &zip,
            zip_of(&[
                ("PoliceMod/dinput8.dll", &asi()),
                ("PoliceMod/Police.asi", &asi()),
            ]),
        )
        .unwrap();
        let p = bring_in(&root, &zip).unwrap().prepared;
        assert_eq!(
            p.files.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(),
            ["Police.asi"]
        );
        assert!(
            p.left_out
                .iter()
                .any(|(n, why)| n.ends_with("dinput8.dll") && why.contains("stands in"))
        );
        modget::clear_quarantine(&root, &p.repo, &p.tag);
    }

    #[test]
    fn a_zip_with_a_program_in_it_asks_for_a_second_click() {
        let root = temp("modfile-zipexe");
        let zip = root.join("Police Pack.zip");
        std::fs::write(
            &zip,
            zip_of(&[
                ("Police.asi", &asi()),
                ("Setup.exe", b"MZ"),
                ("Police.ini", b"[x]"),
            ]),
        )
        .unwrap();
        let picked = bring_in(&root, &zip).unwrap();
        let p = &picked.prepared;
        assert_eq!(picked.name, "Police Pack");
        assert_eq!(p.repo, "local_file/police-pack");
        assert_eq!(p.programs, ["Setup.exe"]);
        assert!(
            !p.files.iter().any(|f| f.rel.ends_with(".exe")),
            "a program is never unpacked"
        );
        assert!(p.strong().iter().any(|s| s.contains("Setup.exe")));
        assert_eq!(
            (SIGN, row_sign(p)),
            (lib::Sign::NotTested, lib::Sign::NotTested)
        );
        modget::clear_quarantine(&root, &p.repo, &p.tag);
    }

    #[test]
    fn the_key_comes_from_the_name_without_its_version() {
        let sha = "3FA9C2E1B7D04A55".repeat(4);
        for (file, slug) in [
            ("PoliceMod.asi", "policemod"),
            ("PoliceMod-v1.2.asi", "policemod"),
            ("police_mod_1.0.3.asi", "police-mod"),
            ("Police Mod v2 beta.zip", "police-mod"),
            ("Police Mod 1.2-rc1.zip", "police-mod"),
            ("Speedo 2.asi", "speedo-2"),
            ("Trainer 2024.dll", "trainer-2024"),
            ("v1.2.asi", "v1-2"),
            ("--Cool__Cars!!.asi", "cool-cars"),
        ] {
            assert_eq!(slug_of(file), slug, "{file}");
            let k = key(file, &sha);
            assert_eq!(k, format!("local_file/{slug}"));
            assert!(lib::valid_full_name(&k) && lib::is_local(&k), "{k}");
        }
        // Nothing usable in the name: the SHA-256 names it.
        for file in ["شرطة.asi", "!!!.asi"] {
            assert_eq!(slug_of(file), "");
            assert_eq!(key(file, &sha), "local_file/mod-3fa9c2e1b7d0");
        }
        let long = format!("{}.asi", "x".repeat(200));
        assert_eq!(slug_of(&long).len(), MAX_SLUG);
        assert!(lib::valid_full_name(&key(&long, &sha)));
        assert_eq!(tag(&sha), "file-3fa9c2e1b7d0");
    }

    #[test]
    fn the_installed_name_loses_the_browsers_copy_number_only() {
        assert_eq!(
            file_name("PoliceMod (1).asi").as_deref(),
            Some("PoliceMod.asi")
        );
        assert_eq!(
            file_name("PoliceMod (12).zip").as_deref(),
            Some("PoliceMod.zip")
        );
        assert_eq!(
            file_name("Police (Mod).asi").as_deref(),
            Some("Police (Mod).asi")
        );
        assert_eq!(file_name("شرطة.asi").as_deref(), Some("شرطة.asi"));
        assert_eq!(
            file_name("\u{1F693} Police.asi").as_deref(),
            Some("Police.asi")
        );
        assert_eq!(file_name(" (1).asi"), None);
        assert_eq!(file_name("a:b.asi"), None);
        assert_eq!(shown_name("PoliceMod-v1.2.asi"), "PoliceMod-v1.2");
        assert_eq!(shown_name("Police Pack.zip"), "Police Pack");
    }

    #[test]
    fn the_sheet_never_names_github_for_a_file_you_added() {
        let words = source_words("local_file/police-mod");
        assert!(!words.to_ascii_lowercase().contains("github"), "{words}");
        assert!(words.contains("a file you chose"), "{words}");
        // A library mod's sheet still says where it is from.
        assert!(source_words("maker/Palm-Menu").contains("github.com/maker/Palm-Menu"));
    }
}
