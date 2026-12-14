//! A mod's special warning: from the facts the library has (its sign, its
//! licence, its last update, what it needs, its category, its words), the
//! things a player should know before installing it, most important first.
//! The row shows the first as a chip; the Info panel lists them all.
//!
//! Pure: the same facts give the same warnings, and none says more than
//! the fact behind it.

use crate::modlib::{Category, Needs};

/// A month, as [`crate::fmt::ago`] counts them.
const MONTH: u64 = 2_629_800;
/// From this age a mod says it is not updated; from [`STALE_MONTHS`] the
/// row's "updated" line says so too.
pub const QUIET_MONTHS: u64 = 6;
pub const STALE_MONTHS: u64 = 12;

/// How loud a warning is: the chip's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth knowing.
    Note,
    /// Read before installing.
    Caution,
    /// It will likely not work, or cannot be installed from here.
    Stop,
}

/// Something to know about a mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// Its repository is archived: its author stopped working on it.
    Archived,
    /// It needs something that is not in the mods folders.
    NeedsMissing(Needs),
    /// GitHub has no file to download for it.
    NoDownload,
    /// Its words talk about saves.
    ChangesSaves,
    /// Co-op and online mods.
    Online,
    /// No update for this many months.
    Quiet(u64),
    NoLicence,
    /// ViceLarp did not read its code: every mod without the Tested sign.
    NotRead,
}

impl Warning {
    pub fn severity(&self) -> Severity {
        match self {
            Warning::NeedsMissing(_) | Warning::NoDownload => Severity::Stop,
            Warning::Archived | Warning::ChangesSaves | Warning::Online => Severity::Caution,
            Warning::Quiet(m) if *m >= STALE_MONTHS => Severity::Caution,
            Warning::Quiet(_) | Warning::NoLicence | Warning::NotRead => Severity::Note,
        }
    }

    /// The chip's words.
    pub fn short(&self) -> String {
        match self {
            Warning::Archived => "Archived".into(),
            Warning::NeedsMissing(n) => format!("Needs {}, which is not installed", need_name(*n)),
            Warning::NoDownload => "No ready download: build from source".into(),
            Warning::ChangesSaves => "Changes saves".into(),
            Warning::Online => "Online / co-op: not for story saves".into(),
            Warning::Quiet(m) => format!("Not updated for {}", months(*m)),
            Warning::NoLicence => "No licence".into(),
            Warning::NotRead => "Not read by ViceLarp".into(),
        }
    }

    /// What it means, for the Info panel and the confirmation sheet.
    pub fn long(&self) -> String {
        match self {
            Warning::Archived => "Its author archived it on GitHub: it is no longer worked on, and problems with it will not be fixed.".into(),
            Warning::NeedsMissing(n) => format!(
                "It needs {}, which is not in your mods folder. Without it this mod does nothing, or stops the game at its start.",
                need_name(*n)
            ),
            Warning::NoDownload => "Its GitHub page has no file to download: this mod has to be built from its source.".into(),
            Warning::ChangesSaves => {
                "Its description talks about saves: it may change yours. A copy of your saves is kept before it goes in.".into()
            }
            Warning::Online => "An online or co-op mod: play it on a save of its own, not on your story saves.".into(),
            Warning::Quiet(m) => format!("Its last update was {} ago: it may not fit the game or larp as they are now.", months(*m)),
            Warning::NoLicence => "It has no licence: its author has not said what you may do with it.".into(),
            Warning::NotRead => {
                "ViceLarp has not read this mod's code and did not build it. It comes from its author as it is; nobody here checked what it does.".into()
            }
        }
    }
}

fn need_name(n: Needs) -> &'static str {
    match n {
        Needs::Kerosene => "Kerosene",
        Needs::ViceHook => "ViceHook",
        Needs::ScriptHookVi => "Script Hook VI",
        Needs::Vise => "VISE",
        Needs::DropIn | Needs::Unknown => "something",
    }
}

fn months(m: u64) -> String {
    match m {
        0..24 => format!("{m} months"),
        _ => format!("{} years", m / 12),
    }
}

/// The facts a mod's warnings come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About<'a> {
    pub tested: bool,
    /// SPDX id; empty for none.
    pub license: &'a str,
    /// Last update and now, seconds since 1970 (0: unknown).
    pub pushed: u64,
    pub now: u64,
    pub needs: Needs,
    /// Whether what it needs is in the mods folders (`None`: it needs
    /// nothing, or its page does not say).
    pub need_met: Option<bool>,
    pub category: Option<Category>,
    pub archived: bool,
    /// Its name, description and topics, lower case.
    pub words: &'a str,
    /// GitHub was asked and has no file for it.
    pub no_download: bool,
}

/// Whole months since `pushed` (`None`: unknown, or in the future).
pub fn months_since(pushed: u64, now: u64) -> Option<u64> {
    (pushed > 0 && now >= pushed).then(|| (now - pushed) / MONTH)
}

/// Whether a mod's words say it works on saves.
fn talks_of_saves(words: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "save edit",
        "savegame",
        "save game",
        "save file",
        "saves",
        "100% save",
        "mission skip",
        "mission skipper",
        "skip mission",
        "skip missions",
    ];
    // At the start of a word; "saves" as a whole word ("savestate" is another).
    PATTERNS.iter().any(|p| {
        words.match_indices(p).any(|(i, m)| {
            let before = words[..i].chars().next_back();
            let after = words[i + m.len()..].chars().next();
            before.is_none_or(|c| !c.is_alphanumeric()) && (*p != "saves" || after.is_none_or(|c| !c.is_alphanumeric()))
        })
    })
}

/// A mod's warnings, the most important first. A tested mod has only those
/// that still hold for one ViceLarp read and built.
pub fn warnings(a: &About) -> Vec<Warning> {
    let mut out = Vec::new();
    if a.archived && !a.tested {
        out.push(Warning::Archived);
    }
    if a.need_met == Some(false) {
        out.push(Warning::NeedsMissing(a.needs));
    }
    if a.tested {
        return out;
    }
    if a.no_download {
        out.push(Warning::NoDownload);
    }
    if talks_of_saves(a.words) {
        out.push(Warning::ChangesSaves);
    }
    if a.category == Some(Category::Coop) {
        out.push(Warning::Online);
    }
    if let Some(m) = months_since(a.pushed, a.now)
        && m >= QUIET_MONTHS
    {
        out.push(Warning::Quiet(m));
    }
    if a.license.is_empty() {
        out.push(Warning::NoLicence);
    }
    out.push(Warning::NotRead);
    out
}

/// The one the row shows.
pub fn primary(list: &[Warning]) -> Option<&Warning> {
    list.first()
}

/// Whether the row's "updated" line says the mod is stale.
pub fn stale(pushed: u64, now: u64) -> bool {
    months_since(pushed, now).is_some_and(|m| m >= STALE_MONTHS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn about() -> About<'static> {
        About {
            tested: false,
            license: "MIT",
            pushed: NOW - 3 * 86_400,
            now: NOW,
            needs: Needs::DropIn,
            need_met: None,
            category: Some(Category::Vehicles),
            archived: false,
            words: "fast cars for larp",
            no_download: false,
        }
    }

    #[test]
    fn every_untested_mod_says_it_was_not_read_and_a_tested_one_does_not() {
        assert_eq!(warnings(&about()), [Warning::NotRead]);
        assert_eq!(warnings(&About { tested: true, ..about() }), []);
        assert_eq!(primary(&warnings(&about())).map(Warning::short).as_deref(), Some("Not read by ViceLarp"));
    }

    #[test]
    fn the_most_important_warning_comes_first() {
        let a = About {
            license: "",
            pushed: NOW - 30 * MONTH,
            needs: Needs::Kerosene,
            need_met: Some(false),
            category: Some(Category::Coop),
            archived: true,
            words: "co-op save editor",
            no_download: true,
            ..about()
        };
        assert_eq!(
            warnings(&a),
            [
                Warning::Archived,
                Warning::NeedsMissing(Needs::Kerosene),
                Warning::NoDownload,
                Warning::ChangesSaves,
                Warning::Online,
                Warning::Quiet(30),
                Warning::NoLicence,
                Warning::NotRead,
            ]
        );
    }

    #[test]
    fn each_fact_gives_its_own_warning_with_its_words() {
        let one = |a: About| warnings(&a).into_iter().next().unwrap();
        let w = one(About { license: "", ..about() });
        assert_eq!((w.short().as_str(), w.severity()), ("No licence", Severity::Note));
        // "Other licence" is one.
        assert_eq!(one(About { license: "NOASSERTION", ..about() }), Warning::NotRead);
        let w = one(About { pushed: NOW - 7 * MONTH, ..about() });
        assert_eq!((w.short().as_str(), w.severity()), ("Not updated for 7 months", Severity::Note));
        let w = one(About { pushed: NOW - 14 * MONTH, ..about() });
        assert_eq!((w.short().as_str(), w.severity()), ("Not updated for 14 months", Severity::Caution));
        assert_eq!(one(About { pushed: NOW - 40 * MONTH, ..about() }).short(), "Not updated for 3 years");
        let w = one(About { needs: Needs::ScriptHookVi, need_met: Some(false), ..about() });
        assert_eq!((w.short().as_str(), w.severity()), ("Needs Script Hook VI, which is not installed", Severity::Stop));
        assert_eq!(one(About { needs: Needs::Kerosene, need_met: Some(true), ..about() }), Warning::NotRead);
        let w = one(About { no_download: true, ..about() });
        assert_eq!((w.short().as_str(), w.severity()), ("No ready download: build from source", Severity::Stop));
        let w = one(About { category: Some(Category::Coop), ..about() });
        assert_eq!(w.short(), "Online / co-op: not for story saves");
        assert_eq!(one(About { archived: true, ..about() }).short(), "Archived");
    }

    #[test]
    fn saves_are_told_by_whole_words() {
        for words in ["a save editor for larp", "100% savegame", "edits your saves", "mission skipper: skip missions"] {
            let a = About { words, ..about() };
            assert_eq!(warnings(&a)[0], Warning::ChangesSaves, "{words}");
        }
        for words in ["saves you time on long drives", "", "a safer camera", "savestate123"] {
            let a = About { words, ..about() };
            let has = warnings(&a).contains(&Warning::ChangesSaves);
            // "saves you time" does say "saves": it is a word of its own.
            assert_eq!(has, words.starts_with("saves "), "{words}");
        }
    }

    #[test]
    fn an_unknown_or_future_date_is_not_stale() {
        assert_eq!(months_since(0, NOW), None);
        assert_eq!(months_since(NOW + 5, NOW), None);
        assert_eq!(months_since(NOW - MONTH * 6, NOW), Some(6));
        assert!(!stale(0, NOW));
        assert!(!stale(NOW - 11 * MONTH, NOW));
        assert!(stale(NOW - 12 * MONTH, NOW));
        assert_eq!(warnings(&About { pushed: 0, ..about() }), [Warning::NotRead]);
        assert_eq!(warnings(&About { pushed: NOW - 5 * MONTH, ..about() }), [Warning::NotRead]);
    }

    #[test]
    fn a_tested_mod_keeps_only_what_still_holds() {
        let a = About {
            tested: true,
            license: "",
            pushed: NOW - 30 * MONTH,
            needs: Needs::Kerosene,
            need_met: Some(false),
            archived: true,
            words: "save editor",
            ..about()
        };
        assert_eq!(warnings(&a), [Warning::NeedsMissing(Needs::Kerosene)]);
    }

    #[test]
    fn no_warning_promises_anything() {
        let all = [
            Warning::Archived,
            Warning::NeedsMissing(Needs::ViceHook),
            Warning::NoDownload,
            Warning::ChangesSaves,
            Warning::Online,
            Warning::Quiet(9),
            Warning::NoLicence,
            Warning::NotRead,
        ];
        for w in all {
            let text = format!("{} {}", w.short(), w.long()).to_lowercase();
            for word in ["safe", "verified", "virus", "trusted"] {
                assert!(!text.contains(word), "{w:?}: {word}");
            }
            assert!(w.short().len() <= 48, "{w:?}");
        }
    }
}
