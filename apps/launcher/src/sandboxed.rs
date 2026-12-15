//! The mods ViceLarp looked at in a copy sandbox: the signs between
//! "Tested" ([`crate::vetted`]) and "Not tested" in the mod library.
//!
//! Each row is one scan, statically, of what GitHub held for a library mod
//! on the day: its default branch's head commit read from git (its files
//! hashed, every Windows file's headers, imports and strings read, its
//! words searched), any file larp could load placed in a copy of a game
//! folder and a ViceLarp folder, larp's loader rules run over that copy,
//! and the file taken out again with the copy hashed. Nothing from it was
//! run, nothing was played, and its source was not read in full: none of
//! these signs is "Tested", and none offers an install.
//!
//! A sign holds for what was looked at and nothing else ([`holds`]): a
//! push to the repository after the scan, a release file the scan did not
//! see, or a download whose SHA-256 is not the one checked, and the row is
//! "Not tested" again.

use crate::modlib::Needs;

/// What the scan found a mod to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A `.asi` or `.dll` larp's `mods\` loader loads.
    Native,
    /// A plugin for ViceHook, or an addon for Kerosene.
    ViceHook,
    /// A plugin for VISE or Script Hook VI.
    PluginHost,
    /// Scripts or data files.
    Pack,
    /// A program of its own.
    Tool,
    /// Source code only: nothing a player installs.
    SourceOnly,
}

impl Kind {
    pub fn words(self) -> &'static str {
        match self {
            Kind::Native => "A mod file larp's mods loader loads",
            Kind::ViceHook => "A ViceHook plugin or Kerosene addon",
            Kind::PluginHost => "A VISE or Script Hook plugin",
            Kind::Pack => "Scripts or data files",
            Kind::Tool => "A program of its own",
            Kind::SourceOnly => "Source code only",
        }
    }
}

/// The sign a scan gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The file was looked at and nothing below was found.
    Checked,
    /// Something to know first, in words ("starts other programs").
    Warning(&'static str),
    /// No release, and nothing in its source larp could load.
    NothingToInstall,
    /// A program, not a mod.
    Tool,
    /// It loads only with a file of the player's own that ViceLarp cannot
    /// bring: `result` says which, and the steps.
    NeedsFile,
    /// Looked at, but no sign could be given, and why ("its release files
    /// could not be fetched"): the row stays Not tested.
    NotTested(&'static str),
}

/// One scan.
#[derive(Debug, Clone, Copy)]
pub struct Sandboxed {
    /// The GitHub repository id: what a row is matched by.
    pub github_id: u64,
    /// `owner/name` on the day: rows are matched by id, so this is for
    /// the eye and the table's tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub repo: &'static str,
    /// The default branch's head commit that was scanned.
    pub commit: &'static str,
    /// The repository's last push as GitHub's search gave it on the day,
    /// seconds since 1970: a later one, and the sign no longer holds.
    pub pushed: u64,
    /// The release file checked: its tag, its name and its SHA-256 (hex,
    /// upper case). `None`: no release file was looked at.
    pub release: Option<(&'static str, &'static str, &'static str)>,
    /// The file larp would load, in its source at `commit`: its path and
    /// SHA-256 (hex, upper case), when there is one.
    pub file: Option<(&'static str, &'static str)>,
    /// When, `YYYY-MM-DD`.
    pub date: &'static str,
    pub kind: Kind,
    pub verdict: Verdict,
    /// What it needs, when the scan could tell.
    pub needs: Option<Needs>,
    /// What was found, in plain words.
    pub result: &'static str,
}

/// What the launcher knows of a mod now, besides the cache: GitHub's
/// newest release file for it (`ui/modtrial.rs` asks when Info or
/// Download is pressed) and a download's SHA-256.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Live<'a> {
    /// GitHub was asked: the file a download would take (tag, name, the
    /// SHA-256 GitHub lists if it does), or `None` for none at all.
    pub release: Option<Option<(&'a str, &'a str, Option<&'a str>)>>,
    /// A download's SHA-256, hex.
    pub downloaded: Option<&'a str>,
}

/// The scan of the repository with this id, if there is one.
pub fn find(github_id: u64) -> Option<&'static Sandboxed> {
    SANDBOXED.iter().find(|s| s.github_id == github_id)
}

/// Whether `s`'s sign still holds, for a repository last pushed at `pushed`
/// (the cache's time, 0 when unknown) and what is known of it now.
pub fn holds(s: &Sandboxed, pushed: u64, live: Live) -> bool {
    if matches!(s.verdict, Verdict::NotTested(_)) {
        return false;
    }
    // A push after the scan: its head is not the commit scanned.
    if pushed > s.pushed {
        return false;
    }
    if let Some(now) = live.release {
        let same = match (now, s.release) {
            (None, None) => true,
            (Some((tag, name, digest)), Some((t, n, sha))) => {
                tag == t && name == n && digest.is_none_or(|d| d.eq_ignore_ascii_case(sha))
            }
            // A release file the scan never saw, or one gone.
            _ => false,
        };
        if !same {
            return false;
        }
    }
    match (live.downloaded, s.release) {
        (Some(got), Some((_, _, sha))) => got.eq_ignore_ascii_case(sha),
        (Some(_), None) => false,
        (None, _) => true,
    }
}

/// The words of the sign, as the row shows it.
pub fn label(v: Verdict) -> String {
    match v {
        Verdict::Checked => "Checked".into(),
        Verdict::Warning(why) => format!("Warning: {why}"),
        Verdict::NothingToInstall => "Nothing to install".into(),
        Verdict::Tool => "Tool, not a mod".into(),
        Verdict::NeedsFile => "Needs your file".into(),
        Verdict::NotTested(_) => "Not tested".into(),
    }
}

/// The sign's tooltip: what it means, what was looked at and when, what
/// was found, and what was not done.
pub fn tip(s: &Sandboxed) -> String {
    let what = match s.verdict {
        Verdict::Checked => "Checked in a copy sandbox: nothing found that reaches the network, starts programs or reads \
                             other apps' data; 64-bit; it went in and came out of a copy of a game folder cleanly, and \
                             larp's loader would load it."
            .to_owned(),
        Verdict::Warning(why) => format!("Warning: it {why}."),
        Verdict::NothingToInstall => "Nothing to install: it has no release, and its source holds no file larp could load.".to_owned(),
        Verdict::Tool => "Tool, not a mod: it is a program of its own, which larp does not load.".to_owned(),
        Verdict::NeedsFile => "Needs your file: it loads only with a file of your own that ViceLarp cannot bring.".to_owned(),
        Verdict::NotTested(why) => format!("Not tested: {why}."),
    };
    let looked = match (s.release, s.file) {
        (Some((tag, name, sha)), _) => format!("{name} of release {tag} (SHA-256 {})", short(sha)),
        (None, Some((path, sha))) => format!("its source at {} with {path} (SHA-256 {})", short(s.commit), short(sha)),
        (None, None) => format!("its source at {}", short(s.commit)),
    };
    format!(
        "{what}\n\nWhat it is: {}.\nLooked at on {}: {looked}. {}\n\nNot played, nothing run, and its source not read in full. \
         Once it changes on GitHub this goes back to Not tested.",
        s.kind.words(),
        s.date,
        s.result
    )
}

fn short(hex: &str) -> &str {
    hex.get(..12.min(hex.len())).unwrap_or(hex)
}

// The table, one row a repository: written from the scan's results.
include!("sandboxed/table.rs");

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Sandboxed = Sandboxed {
        github_id: 7,
        repo: "maker/mod",
        commit: "0123456789abcdef0123456789abcdef01234567",
        pushed: 1_000,
        release: None,
        file: None,
        date: "2026-12-15",
        kind: Kind::SourceOnly,
        verdict: Verdict::NothingToInstall,
        needs: None,
        result: "Source code only.",
    };
    const SHA: &str = "AA11BB22CC33DD44EE55FF6600112233445566778899AABBCCDDEEFF00112233";

    #[test]
    fn a_commit_sign_holds_until_the_next_push() {
        assert!(holds(&ROW, 1_000, Live::default()));
        assert!(holds(&ROW, 0, Live::default()), "a cache without a time keeps it");
        assert!(!holds(&ROW, 1_001, Live::default()), "pushed after the scan");
    }

    #[test]
    fn a_release_the_scan_never_saw_ends_a_source_sign() {
        let none = Live { release: Some(None), downloaded: None };
        assert!(holds(&ROW, 1_000, none), "GitHub says it has no release file: still so");
        let new = Live { release: Some(Some(("v1", "mod.asi", None))), downloaded: None };
        assert!(!holds(&ROW, 1_000, new));
        let got = Live { release: None, downloaded: Some(SHA) };
        assert!(!holds(&ROW, 1_000, got), "a download nobody checked");
    }

    #[test]
    fn a_release_sign_is_bound_to_its_file_and_sha() {
        let row = Sandboxed { release: Some(("v2", "mod.asi", SHA)), verdict: Verdict::Checked, ..ROW };
        let live = |tag, name, digest| Live { release: Some(Some((tag, name, digest))), downloaded: None };
        let lower = SHA.to_ascii_lowercase();
        assert!(holds(&row, 1_000, live("v2", "mod.asi", Some(&lower))));
        assert!(holds(&row, 1_000, live("v2", "mod.asi", None)), "GitHub lists no digest: the name and tag still match");
        assert!(!holds(&row, 1_000, live("v2", "mod.asi", Some("00"))), "same name, other bytes");
        assert!(!holds(&row, 1_000, live("v3", "mod.asi", None)), "a newer release");
        assert!(!holds(&row, 1_000, live("v2", "mod-x64.asi", None)));
        assert!(!holds(&row, 1_000, Live { release: Some(None), downloaded: None }), "its release is gone");
        assert!(holds(&row, 1_000, Live { release: None, downloaded: Some(SHA) }));
        assert!(!holds(&row, 1_000, Live { release: None, downloaded: Some("BEEF") }));
    }

    #[test]
    fn the_tooltips_say_what_was_looked_at_and_what_was_not() {
        let t = tip(&ROW);
        assert!(t.starts_with("Nothing to install: it has no release"), "{t}");
        assert!(t.contains("Looked at on 2026-12-15: its source at 0123456789ab."), "{t}");
        assert!(t.contains("What it is: "), "{t}");
        assert!(t.contains("Not played, nothing run, and its source not read in full."), "{t}");
        let warn = Sandboxed { verdict: Verdict::Warning("starts other programs"), ..ROW };
        assert!(tip(&warn).starts_with("Warning: it starts other programs."));
        assert_eq!(label(warn.verdict), "Warning: starts other programs");
        let file = Sandboxed { file: Some(("bin/mod.asi", SHA)), verdict: Verdict::Checked, ..ROW };
        let t = tip(&file);
        assert!(t.starts_with("Checked in a copy sandbox"), "{t}");
        assert!(t.contains("with bin/mod.asi (SHA-256 AA11BB22CC33)"), "{t}");
        assert_eq!(label(Verdict::Tool), "Tool, not a mod");
        assert_eq!(label(Verdict::NothingToInstall), "Nothing to install");
        assert_eq!(label(Verdict::NeedsFile), "Needs your file");
        let not = Sandboxed { verdict: Verdict::NotTested("its release files could not be fetched for the scan"), ..ROW };
        assert!(tip(&not).starts_with("Not tested: its release files could not be fetched for the scan."));
        assert!(!holds(&not, 0, Live::default()), "a scan that gave no sign gives none");
    }

    #[test]
    fn the_leonida_menu_needs_the_players_own_file_and_says_its_keys() {
        let s = find(1_494_543_220).expect("the Leonida Menu PC port has its row");
        assert_eq!(s.repo, "wiktorekdev/leonida-pc");
        assert_eq!(s.verdict, Verdict::NeedsFile);
        assert!(s.file.is_none() && s.release.is_none(), "nothing of theirs is pinned or offered");
        for words in ["Discord", "Install-LeonidaPC.exe", "F4", "Home", "End", "F2"] {
            assert!(s.result.contains(words), "{words}: {}", s.result);
        }
    }

    #[test]
    fn a_library_row_shows_the_scan_sign_until_the_repository_moves_on() {
        use crate::modlib::{self, Entry, Repo, Sign};
        let s = find(1_494_543_220).expect("row");
        let repo = |pushed| Repo {
            id: s.github_id,
            full_name: s.repo.to_owned(),
            description: "A menu for larp".into(),
            stars: 1,
            license: String::new(),
            pushed,
            fork: false,
            topics: Vec::new(),
            archived: false,
            created: 0,
        };
        let e = Entry::of(repo(s.pushed));
        let sign = modlib::sign(&e, Live::default());
        assert_eq!(sign, Sign::Scanned(Verdict::NeedsFile));
        assert_eq!(sign.label(), "Needs your file");
        assert!(modlib::sign_tip(&e, sign).starts_with("Needs your file:"));
        // A push after the scan: Not tested, and the tip says a scan was made.
        let later = Entry::of(repo(s.pushed + 60));
        let sign = modlib::sign(&later, Live::default());
        assert_eq!(sign, Sign::NotTested);
        assert_eq!(sign.label(), "Not tested");
        let tip = modlib::sign_tip(&later, sign);
        assert!(tip.starts_with(modlib::NOT_TESTED_TIP) && tip.contains("A scan on 2026-12-15"), "{tip}");
        // A release file GitHub now lists, never scanned: Not tested too.
        let live = Live { release: Some(Some(("v1", "leonida-v06.dll", None))), downloaded: None };
        assert_eq!(modlib::sign(&e, live), Sign::NotTested);
        // Tested stays Tested whatever was scanned.
        let k = crate::vetted::find("ACDevkit/Kerosene", 0).expect("Kerosene");
        let tested = Entry::of(Repo { full_name: k.repo.to_owned(), id: 1, ..repo(0) });
        assert_eq!(modlib::sign(&tested, live), Sign::Tested);
    }

    #[test]
    fn the_table_is_one_row_a_repository_each_complete() {
        let mut ids: Vec<u64> = SANDBOXED.iter().map(|s| s.github_id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SANDBOXED.len(), "one row a repository");
        for s in SANDBOXED {
            assert!(s.github_id > 0 && crate::modlib::valid_full_name(s.repo), "{}", s.repo);
            // SHA-1, or SHA-256 for a repository made with it.
            assert!(matches!(s.commit.len(), 40 | 64), "{}", s.repo);
            assert!(s.commit.bytes().all(|b| b.is_ascii_hexdigit()), "{}", s.repo);
            assert!(s.pushed > 0 && s.date.len() == 10 && !s.result.is_empty(), "{}", s.repo);
            if let Some((path, sha)) = s.file {
                assert!(!path.is_empty() && sha.len() == 64, "{}", s.repo);
            }
            // A mod ViceLarp tested keeps its Tested sign: no scan row for it.
            assert!(crate::vetted::find(s.repo, s.github_id).is_none(), "{}", s.repo);
            // Checked is for a file larp loads, and nothing else.
            if s.verdict == Verdict::Checked {
                let (path, _) = s.file.expect("Checked names the file");
                let leaf = path.rsplit('/').next().unwrap_or(path);
                assert!(crate::modman::classify(leaf).is_some_and(|(_, on)| on), "{}", s.repo);
            }
            if let Verdict::Warning(why) = s.verdict {
                assert!(!why.is_empty() && !why.ends_with('.'), "{}", s.repo);
            }
        }
        assert!(find(0).is_none());
    }
}
