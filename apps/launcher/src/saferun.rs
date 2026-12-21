//! larp.exe's own Safe Mode: a run that ends without closing cleanly leaves
//! a marker in the cache, and the next start turns frame generation and the
//! mods off and opens in a window, whatever the launcher and F10 say.
//!
//! That start is for a game that cannot get going. Where the launcher knows
//! the marker is another run's ([`refused`]), it asks larp.exe for a start
//! with the player's settings: it takes the marker out, or passes
//! `LARP_SAFE_MODE=0` where it cannot ([`refuse`]). Where it does not
//! ([`stands`]), the player is asked before Play: Safe Mode leaves the start
//! to larp, and the launcher says so while it runs ([`says_so`]); Normal
//! start refuses it as above.

use std::path::Path;

use crate::modwatch::ModRun;

/// The variable that refuses it.
const VAR: &str = "LARP_SAFE_MODE";
/// The marker's file in the cache folder (`larp`'s `safe_mode`).
const MARKER: &str = "safe-mode.marker";
/// Seconds played after which a crash is no crash at the start.
const GOT_GOING: u64 = 300;
/// The marker is written once the game's files are read, some time after the
/// launcher starts counting; the two clocks may differ by this much.
const SLACK: u64 = 5;

/// Whether the start goes without larp's own Safe Mode: the marker, written
/// at `marker` (seconds since 1970), is `last`'s, and that run had got going
/// or was ended by the player. A marker of a run the launcher did not see to
/// its end (the PC went off) is no run's of these.
fn refused(last: Option<&ModRun>, marker: Option<u64>) -> bool {
    let (Some(run), Some(at)) = (last, marker) else { return false };
    let started = run.ended.saturating_sub(run.seconds);
    (started.saturating_sub(SLACK)..=run.ended + SLACK).contains(&at) && (!run.crashed || run.seconds >= GOT_GOING)
}

/// Whether the player set the variable themselves (in the settings' `env`
/// or the launcher's own): theirs wins, nothing is asked or passed.
fn own(env: &[(String, String)]) -> bool {
    env.iter().any(|(k, _)| k.eq_ignore_ascii_case(VAR)) || std::env::var_os(VAR).is_some()
}

/// When the marker in the `cache` folder was written (seconds since 1970);
/// none where there is none.
pub fn marker_at(cache: &Path) -> Option<u64> {
    std::fs::metadata(cache.join(MARKER))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

/// The marker written at `marker` where larp's Safe Mode would start with
/// the settings' `env` after the runs `kept`: the last run did not close
/// cleanly and the launcher does not refuse it by itself. Asked before Play.
pub fn stands(env: &[(String, String)], marker: Option<u64>, kept: &[ModRun]) -> Option<u64> {
    let at = marker?;
    (!own(env) && !refused(kept.last(), Some(at))).then_some(at)
}

/// What [`refuse`] did about larp's Safe Mode for a start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing: no marker the launcher refuses, or the player's own variable.
    Not,
    /// The marker was taken out: larp consumes a refused one all the same,
    /// and the start passes nothing more than a normal start does.
    Cleared,
    /// The variable that refuses it, where the marker could not be taken out
    /// (or was not where the launcher looked).
    Variable((String, String)),
}

impl Refusal {
    /// The variable to pass, if any.
    pub fn variable(self) -> Option<(String, String)> {
        match self {
            Refusal::Variable(var) => Some(var),
            Refusal::Not | Refusal::Cleared => None,
        }
    }
}

/// Refuses larp's Safe Mode for a start with the settings' `env`, after the
/// runs `kept`, where the launcher knows the marker in `cache` is another
/// run's; `refuse`: a round of the mod hunt (with the mods off it would say
/// nothing) or the player's "Normal start" always refuses. None where the
/// player set the variable, or where larp decides.
///
/// The marker is taken out rather than `LARP_SAFE_MODE=0` passed: every
/// `LARP_*` variable larp-gpu does not list names another build of the
/// shader list it keeps (the warm manifest), so a start with the variable
/// prepared every shader again, and so did the normal start after it.
pub fn refuse(env: &[(String, String)], cache: &Path, kept: &[ModRun], refuse: bool) -> Refusal {
    if own(env) || !(refuse || refused(kept.last(), marker_at(cache))) {
        return Refusal::Not;
    }
    match std::fs::remove_file(cache.join(MARKER)) {
        Ok(()) => Refusal::Cleared,
        Err(_) => Refusal::Variable((VAR.to_owned(), "0".to_owned())),
    }
}

/// Whether `line` of larp.exe's output says the run is in its Safe Mode.
pub fn says_so(line: &str) -> bool {
    line.starts_with("SAFE MODE:") || line.starts_with("SAFE MODE (strict):")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ended: u64, seconds: u64, crashed: bool) -> ModRun {
        ModRun { number: 1, ended, seconds, crashed, mods: Vec::new(), kept: false }
    }

    #[test]
    fn only_a_crash_at_the_start_leaves_the_next_one_to_safe_mode() {
        // Eighty minutes played, then a crash: the settings are the player's.
        assert!(refused(Some(&run(10_000, 4_800, true)), Some(5_230)));
        assert!(!refused(Some(&run(10_000, 60, true)), Some(9_970)));
        // Ended by the launcher's Stop, which leaves the marker too.
        assert!(refused(Some(&run(10_000, 60, false)), Some(9_970)));
    }

    #[test]
    fn a_marker_of_a_run_the_launcher_did_not_see_end_stands() {
        assert!(!refused(Some(&run(10_000, 4_800, true)), Some(20_000)));
        assert!(!refused(Some(&run(10_000, 4_800, true)), Some(1_000)));
        assert!(!refused(None, Some(5_230)));
        assert!(!refused(Some(&run(10_000, 4_800, true)), None));
    }

    #[test]
    fn the_players_own_variable_wins_and_a_hunt_refuses() {
        let none = Path::new("no such folder");
        let own = [(VAR.to_owned(), "1".to_owned())];
        assert_eq!(refuse(&own, none, &[], true), Refusal::Not);
        assert_eq!(refuse(&[], none, &[], false), Refusal::Not);
        // No marker where the launcher looked: the variable, as before, in
        // case larp keeps it elsewhere.
        assert_eq!(refuse(&[], none, &[], true), Refusal::Variable((VAR.to_owned(), "0".to_owned())));
    }

    /// A temporary cache folder holding a marker written at `at`.
    fn cache_with_marker(name: &str, at: u64) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vicelarp-saferun-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join(MARKER);
        std::fs::write(&marker, b"").unwrap();
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(at);
        std::fs::File::options().write(true).open(&marker).unwrap().set_modified(when).unwrap();
        dir
    }

    /// `LARP_SAFE_MODE` counts in the name of the shader list larp keeps
    /// (larp-gpu's warm manifest counts every `LARP_*` it does not list), so
    /// a start that passed it prepared every shader again, and so did the
    /// normal start after it. The marker is taken out instead: larp consumes
    /// a refused one all the same, and the start's variables stay a normal
    /// start's.
    #[test]
    fn a_refused_marker_is_taken_out_and_the_start_passes_nothing() {
        let stopped = [run(10_000, 60, false)];
        let dir = cache_with_marker("stop", 9_970);
        assert_eq!(refuse(&[], &dir, &stopped, false), Refusal::Cleared);
        assert_eq!(marker_at(&dir), None, "the marker is gone");
        std::fs::remove_dir_all(&dir).unwrap();

        // "Normal start" and a hunt's round: the same, with a marker there.
        let dir = cache_with_marker("normal", 20_000);
        assert_eq!(refuse(&[], &dir, &stopped, true), Refusal::Cleared);
        assert_eq!(marker_at(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();

        // A crash at the start: the marker stays for larp's Safe Mode (or the
        // question before Play), and nothing is passed.
        let dir = cache_with_marker("early", 9_970);
        assert_eq!(refuse(&[], &dir, &[run(10_000, 60, true)], false), Refusal::Not);
        assert_eq!(marker_at(&dir), Some(9_970));
        // The player's own variable: their marker, their word.
        let own = [(VAR.to_owned(), "0".to_owned())];
        assert_eq!(refuse(&own, &dir, &stopped, true), Refusal::Not);
        assert_eq!(marker_at(&dir), Some(9_970));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_what_was_not_cleared_goes_in_as_a_variable() {
        assert_eq!(Refusal::Not.variable(), None);
        assert_eq!(Refusal::Cleared.variable(), None);
        let var = (VAR.to_owned(), "0".to_owned());
        assert_eq!(Refusal::Variable(var.clone()).variable(), Some(var));
    }

    #[test]
    fn a_marker_that_would_start_safe_mode_stands_until_the_player_answers() {
        let own = [(VAR.to_owned(), "1".to_owned())];
        let long_crash = [run(10_000, 4_800, true)];
        // No marker, the player's own variable, or a marker the launcher refuses: nothing to ask.
        assert_eq!(stands(&[], None, &[]), None);
        assert_eq!(stands(&own, Some(5_230), &[]), None);
        assert_eq!(stands(&[], Some(5_230), &long_crash), None);
        // A run that did not close and that the launcher cannot place: larp's Safe Mode would start.
        assert_eq!(stands(&[], Some(20_000), &long_crash), Some(20_000));
        assert_eq!(stands(&[], Some(9_970), &[run(10_000, 60, true)]), Some(9_970));
        // "Normal start" refuses it, as a hunt's round does.
        let dir = std::env::temp_dir().join(format!("vicelarp-saferun-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MARKER), b"").unwrap();
        assert!(marker_at(&dir).is_some());
        assert_eq!(refuse(&[], &dir, &[], false), Refusal::Not);
        assert_eq!(refuse(&own, &dir, &[], true), Refusal::Not, "the player's own wins");
        assert!(marker_at(&dir).is_some());
        assert_eq!(refuse(&[], &dir, &[], true), Refusal::Cleared);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(marker_at(&dir), None);
    }

    #[test]
    fn a_start_asks_here_and_its_output_is_read_here() {
        let run = include_str!("run.rs");
        assert!(run.contains("let refusal = crate::saferun::refuse(&env, &cache, &settings.mod_runs, refuse);"));
        assert!(run.contains("env.extend(refusal.variable());"));
        // The player's "Normal start" refuses it, as a round of the hunt does.
        assert!(run.contains("mode == Mode::Hunt || settings.safe_mode_refused"));
        assert!(run.contains("if crate::saferun::says_so(&line) {"));
    }

    /// The question before Play and the start look for the marker in the
    /// same folder: the cache larp uses with the start's variables.
    #[test]
    fn the_question_and_the_start_read_the_marker_in_the_cache_larp_uses() {
        let run = include_str!("run.rs");
        assert!(run.contains("let cache = crate::migrate::cache_dir(&env, layout);"));
        assert!(run.contains("crate::saferun::refuse(&env, &cache, &settings.mod_runs, refuse)"));
        let ask = include_str!("ui/askfirst.rs");
        assert!(ask.contains("let cache = crate::migrate::cache_dir(&env, &self.paths);"));
        assert!(ask.contains("crate::saferun::marker_at(&cache)"));
        assert!(!run.contains("saferun::refuse(&env, &layout.root.join(\"cache\")"));
    }

    /// The names and the banner are larp.exe's, read from its source.
    #[test]
    fn larp_keeps_the_marker_and_says_it_as_read_here() {
        let larp = include_str!("../../larp/src/safe_mode.rs");
        assert!(larp.contains(&format!("const MARKER_FILE: &str = \"{MARKER}\";")));
        assert!(larp.contains("cache_dir.join(MARKER_FILE)"));
        assert!(larp.contains(&format!("std::env::var(\"{VAR}\")")));
        let banner = larp.split("pub fn banner(").nth(1).unwrap().split("\n}").next().unwrap();
        let heads: Vec<&str> = banner.split('"').filter(|text| text.starts_with("SAFE MODE")).collect();
        assert_eq!(heads.len(), 2, "{heads:?}");
        assert!(heads.iter().all(|head| says_so(head)));
        assert!(!says_so("[launcher] SAFE MODE:"));
    }
}
