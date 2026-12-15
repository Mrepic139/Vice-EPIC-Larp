//! The Play page's ready summary, under its title: the ready checks and the
//! shaders in a line when all is well, or what is not, worst first, each with
//! the one button that fixes it. The full Ready check and Shaders sections
//! further down keep every detail.

use crate::ready::{Check, FSR_VERSIONS, Fetch, Level};

/// Where the shaders stand for this build and driver, as the Shaders
/// section knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shaders {
    /// No game folder or no larp.exe: nothing to ask yet.
    Unknown,
    /// Not asked yet this session (nothing is asked until a button or Play).
    NotChecked,
    Checking,
    Preparing,
    Ready,
    Never,
    /// Prepared for something else: the reasons in words ("new driver").
    Stale(String),
    /// The check did not answer.
    Failed(String),
}

/// The one thing that fixes an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    Get(Fetch),
    Prepare,
    CheckShaders,
    AskFsr,
}

impl Fix {
    /// The button's words.
    pub fn words(self) -> &'static str {
        match self {
            Fix::Get(_) => "Get it",
            Fix::Prepare => "Prepare now",
            Fix::CheckShaders => "Check",
            Fix::AskFsr => "Check again",
        }
    }
}

/// A line of the summary: something that is not green.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub level: Level,
    pub title: &'static str,
    /// Its first clause, for one line.
    pub line: String,
    /// Everything it says, for its hover.
    pub detail: String,
    pub fix: Option<Fix>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// What is not green, worst first.
    pub items: Vec<Item>,
    /// Checks that passed.
    pub passed: usize,
    /// Notes with nothing to do: left to the Ready check section.
    pub quiet: usize,
    pub shaders: Shaders,
}

/// The summary of `checks` and the shaders. A note is shown only when it
/// has a fix; `fsr_asked`: the FSR versions note can be asked again.
pub fn summarize(checks: &[Check], shaders: Shaders, fsr_asked: bool) -> Summary {
    let mut items = Vec::new();
    let (mut passed, mut quiet) = (0, 0);
    for c in checks {
        let fix = c.fetch.map(Fix::Get).or_else(|| (c.title == FSR_VERSIONS && fsr_asked).then_some(Fix::AskFsr));
        match c.level {
            Level::Ok => passed += 1,
            Level::Note if fix.is_none() => quiet += 1,
            level => items.push(Item {
                level,
                title: c.title,
                line: headline(&c.text).to_owned(),
                detail: c.text.clone(),
                fix,
            }),
        }
    }
    let shader = |level, line: &str, fix| Item {
        level,
        title: "Shaders",
        line: line.to_owned(),
        detail: String::new(),
        fix,
    };
    let item = match &shaders {
        Shaders::Unknown | Shaders::Ready => None,
        Shaders::NotChecked => Some(shader(Level::Note, "Not checked for this build and driver yet", Some(Fix::CheckShaders))),
        Shaders::Checking => Some(shader(Level::Note, "Checking this PC's card and driver", None)),
        Shaders::Preparing => Some(shader(Level::Note, "Preparing now", None)),
        Shaders::Never => Some(shader(Level::Warn, "Not prepared: the game would build them as it plays, which stutters", Some(Fix::Prepare))),
        Shaders::Stale(why) => Some(shader(Level::Warn, &format!("Out of date ({why})"), Some(Fix::Prepare))),
        Shaders::Failed(e) => Some(shader(Level::Warn, &format!("Could not check: {e}"), Some(Fix::CheckShaders))),
    };
    items.extend(item);
    // Worst first; the checks' own order within a level.
    items.sort_by(|a, b| b.level.cmp(&a.level));
    Summary { items, passed, quiet, shaders }
}

impl Summary {
    /// Nothing to show but the one line.
    pub fn clear(&self) -> bool {
        self.items.is_empty()
    }

    /// The one line when all is well.
    pub fn clear_line(&self) -> String {
        let mut words = match self.passed {
            0 => "Nothing to fix".to_owned(),
            1 => "The ready check passes".to_owned(),
            n => format!("All {n} ready checks pass"),
        };
        if self.shaders == Shaders::Ready {
            words.push_str(" · shaders prepared");
        }
        match self.quiet {
            0 => {}
            1 => words.push_str(" · 1 note below"),
            n => words.push_str(&format!(" · {n} notes below")),
        }
        words
    }
}

/// The first clause of a check's words: up to its first ": " or ". ",
/// without a closing full stop.
pub fn headline(text: &str) -> &str {
    let cut = [": ", ". "].iter().filter_map(|s| text.find(s)).min().unwrap_or(text.len());
    text[..cut].trim_end_matches('.').trim()
}

/// The Play page's shader figure: what it says and its caption. `cache`:
/// the shader cache's bytes and files, once counted.
pub fn shader_stat(shaders: &Shaders, cache: Option<(u64, u64)>) -> (String, String) {
    let size = |c: Option<(u64, u64)>| match c {
        Some((bytes, files)) if files > 0 => format!("shaders · {} cache", crate::fmt::bytes(bytes)),
        _ => "shaders".to_owned(),
    };
    match shaders {
        Shaders::Ready => ("Prepared".into(), size(cache)),
        Shaders::Never => ("Not prepared".into(), size(cache)),
        Shaders::Stale(_) => ("Out of date".into(), size(cache)),
        Shaders::Preparing => ("Preparing".into(), size(cache)),
        Shaders::Checking => ("Checking".into(), size(cache)),
        Shaders::NotChecked | Shaders::Failed(_) | Shaders::Unknown => match cache {
            Some((_, 0)) => ("Not prepared".into(), "shaders · cache empty".into()),
            Some((bytes, _)) => (crate::fmt::bytes(bytes), "shader cache · not checked".into()),
            None => ("...".into(), "counting the shader cache".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(level: Level, title: &'static str, text: &str, fetch: Option<Fetch>) -> Check {
        Check { level, title, text: text.to_owned(), fetch }
    }

    #[test]
    fn all_green_is_one_line() {
        let checks = [
            check(Level::Ok, "Direct3D 12 runtime", "Agility SDK 1.620 beside larp.exe.", None),
            check(Level::Ok, "AMD FSR", "AMD FidelityFX SDK 2.4.0 runtime (checked).", None),
        ];
        let s = summarize(&checks, Shaders::Ready, false);
        assert!(s.clear());
        assert_eq!(s.clear_line(), "All 2 ready checks pass · shaders prepared");
    }

    #[test]
    fn a_note_with_nothing_to_do_stays_below() {
        let checks = [
            check(Level::Ok, "Direct3D 12 runtime", "ok", None),
            check(Level::Note, FSR_VERSIONS, "FSR 4 offered", None),
        ];
        let s = summarize(&checks, Shaders::Ready, false);
        assert!(s.clear());
        assert_eq!(s.quiet, 1);
        assert_eq!(s.clear_line(), "The ready check passes · shaders prepared · 1 note below");
        // Once it can be asked again, it has a fix and shows.
        let s = summarize(&checks, Shaders::Ready, true);
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.items[0].fix, Some(Fix::AskFsr));
    }

    #[test]
    fn the_worst_comes_first_each_with_its_fix() {
        let checks = [
            check(Level::Note, "AMD FSR", "Not installed. Your Radeon upscales best with FSR.", Some(Fetch::Fsr)),
            check(Level::Warn, "Virtual memory", "2.0 GB free of a 20.0 GB commit limit, under the 26.0 GB: let Windows manage it.", None),
            check(Level::Ok, "Game text", "Arabic.", None),
            check(Level::Bad, "Direct3D 12 runtime", "D3D12\\D3D12Core.dll beside larp.exe is not Microsoft's.", Some(Fetch::Agility)),
        ];
        let s = summarize(&checks, Shaders::Never, false);
        let order: Vec<_> = s.items.iter().map(|i| (i.level, i.title, i.fix)).collect();
        assert_eq!(
            order,
            [
                (Level::Bad, "Direct3D 12 runtime", Some(Fix::Get(Fetch::Agility))),
                (Level::Warn, "Virtual memory", None),
                (Level::Warn, "Shaders", Some(Fix::Prepare)),
                (Level::Note, "AMD FSR", Some(Fix::Get(Fetch::Fsr))),
            ]
        );
        assert_eq!(s.passed, 1);
        assert_eq!(s.items[1].line, "2.0 GB free of a 20.0 GB commit limit, under the 26.0 GB");
        assert_eq!(s.items[3].line, "Not installed");
        assert!(s.items[0].detail.ends_with("not Microsoft's."));
    }

    #[test]
    fn shaders_say_plainly_where_they_stand() {
        let fix = |sh: Shaders| summarize(&[], sh, false).items.first().map(|i| (i.level, i.fix));
        assert_eq!(fix(Shaders::Ready), None);
        assert_eq!(fix(Shaders::Unknown), None);
        assert_eq!(fix(Shaders::Never), Some((Level::Warn, Some(Fix::Prepare))));
        assert_eq!(fix(Shaders::Stale("new driver".into())), Some((Level::Warn, Some(Fix::Prepare))));
        assert_eq!(fix(Shaders::NotChecked), Some((Level::Note, Some(Fix::CheckShaders))));
        assert_eq!(fix(Shaders::Failed("no device".into())), Some((Level::Warn, Some(Fix::CheckShaders))));
        assert_eq!(fix(Shaders::Preparing), Some((Level::Note, None)));
        let s = summarize(&[], Shaders::Stale("new driver".into()), false);
        assert_eq!(s.items[0].line, "Out of date (new driver)");
    }

    #[test]
    fn headline_is_the_first_clause() {
        assert_eq!(headline("Only 1.0 GB free for the shader cache: it needs several GB."), "Only 1.0 GB free for the shader cache");
        assert_eq!(headline("Not installed. Your Radeon upscales best."), "Not installed");
        assert_eq!(headline("Agility SDK 1.620 beside larp.exe."), "Agility SDK 1.620 beside larp.exe");
        // A full stop inside a name is not the end of the clause.
        assert_eq!(headline("larp.exe is old"), "larp.exe is old");
    }

    #[test]
    fn the_shader_figure_never_says_empty_alone() {
        assert_eq!(shader_stat(&Shaders::NotChecked, Some((0, 0))), ("Not prepared".into(), "shaders · cache empty".into()));
        assert_eq!(shader_stat(&Shaders::Ready, Some((2048, 3))), ("Prepared".into(), "shaders · 2.0 KB cache".into()));
        assert_eq!(shader_stat(&Shaders::Never, None), ("Not prepared".into(), "shaders".into()));
        assert_eq!(shader_stat(&Shaders::NotChecked, Some((2048, 3))).1, "shader cache · not checked");
        assert_eq!(shader_stat(&Shaders::Unknown, None).0, "...");
    }
}
