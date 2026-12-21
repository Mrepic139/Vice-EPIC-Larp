//! larp.exe's own Safe Mode: a run that ends without closing cleanly leaves
//! a marker in the cache, and the next start turns frame generation and the
//! mods off and opens in a window, whatever the launcher and F10 say.
//!
//! That start is for a game that cannot get going. Where the launcher knows
//! the marker is another run's ([`refused`]), it asks larp.exe for a start
//! with the player's settings (`LARP_SAFE_MODE=0`). Where it does not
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

/// The variable for a start with the settings' `env`, after the runs `kept`;
/// none where the player set one, or where larp decides. `refuse`: a round
/// of the mod hunt (with the mods off it would say nothing) or the player's
/// "Normal start" always refuses.
pub fn variable(
    env: &[(String, String)],
    cache: &Path,
    kept: &[ModRun],
    refuse: bool,
) -> Option<(String, String)> {
    if own(env) {
        return None;
    }
    (refuse || refused(kept.last(), marker_at(cache))).then(|| (VAR.to_owned(), "0".to_owned()))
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
        assert_eq!(variable(&own, none, &[], true), None);
        assert_eq!(variable(&[], none, &[], false), None);
        assert_eq!(variable(&[], none, &[], true), Some((VAR.to_owned(), "0".to_owned())));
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
        assert_eq!(variable(&[], &dir, &[], false), None);
        assert_eq!(variable(&[], &dir, &[], true), Some((VAR.to_owned(), "0".to_owned())));
        assert_eq!(variable(&own, &dir, &[], true), None, "the player's own wins");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(marker_at(&dir), None);
    }

    #[test]
    fn a_start_asks_here_and_its_output_is_read_here() {
        let run = include_str!("run.rs");
        assert!(run.contains("env.extend(crate::saferun::variable(&env,"));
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
        assert!(run.contains("crate::saferun::variable(&env, &cache, &settings.mod_runs, refuse)"));
        let ask = include_str!("ui/askfirst.rs");
        assert!(ask.contains("let cache = crate::migrate::cache_dir(&env, &self.paths);"));
        assert!(ask.contains("crate::saferun::marker_at(&cache)"));
        assert!(!run.contains("saferun::variable(&env, &layout.root.join(\"cache\")"));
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
