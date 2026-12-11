//! The first start's "Getting ready" list: each step's state, worked out
//! from what the launcher already knows (the drive sweep, the save search,
//! the ready check, the card). Pure, so the rules are tested here; the card
//! is drawn by `ui/firstrun.rs`.

use std::path::Path;

use crate::ready::{Check, Fetch, Level};

/// Where one step stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Not started yet.
    Wait(String),
    /// Working on it.
    Busy(String),
    Done(String),
    /// Something to look at that does not stop the game starting.
    Offer(String),
    /// Needs the player before the game can start.
    Need(String),
}

impl State {
    pub fn text(&self) -> &str {
        match self {
            State::Wait(t) | State::Busy(t) | State::Done(t) | State::Offer(t) | State::Need(t) => t,
        }
    }

    /// Finished, one way or the other: nothing left to wait for.
    pub fn settled(&self) -> bool {
        matches!(self, State::Done(_) | State::Offer(_))
    }
}

/// Every step settled: the game can start.
pub fn ready(steps: &[State]) -> bool {
    steps.iter().all(State::settled)
}

/// How many steps are settled, for the bar across the card.
pub fn settled_count(steps: &[State]) -> usize {
    steps.iter().filter(|s| s.settled()).count()
}

/// The game step, from the folder picked and the drive sweep.
pub fn game(exe: Option<&Path>, exe_there: bool, sweeping: bool, scanned: usize, found: Option<usize>) -> State {
    if exe_there {
        let at = exe
            .and_then(Path::parent)
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        return State::Done(format!("Found in {at}"));
    }
    if sweeping {
        return State::Busy(if scanned > 0 {
            format!("Scanning your drives… {scanned} folders so far")
        } else {
            "Scanning your drives…".to_owned()
        });
    }
    match (exe.is_some(), found) {
        (true, _) => State::Need(
            "The folder picked has no game_scarlett_master.exe. Pick the right one below.".into(),
        ),
        (false, Some(0)) => State::Need(
            "Not found on your drives. Pick the folder with Browse below.".into(),
        ),
        (false, Some(n)) => State::Need(format!(
            "{n} installs found. Pick one under Game folder below."
        )),
        (false, None) => State::Wait("Starts scanning in a moment".into()),
    }
}

/// What the save search says, boiled down for the saves step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saves {
    /// The search is sweeping the drives (folders looked at so far).
    Searching(usize),
    /// "Use these saves" is copying.
    Copying,
    /// Saves elsewhere, newer than (or instead of) the ones here: the
    /// notice at the top of the page offers them.
    Offered,
    Copied(String),
    Failed(String),
    /// Nothing is running and nothing is offered.
    Quiet,
}

/// The saves step. `here` is how many titles have saves in this launcher's
/// own data folder.
pub fn saves(search: &Saves, here: usize) -> State {
    match search {
        Saves::Searching(0) => State::Busy("Looking for your saves on every drive…".into()),
        Saves::Searching(n) => State::Busy(format!(
            "Looking for your saves on every drive… {n} folders so far"
        )),
        Saves::Copying => State::Busy("Copying your saves in…".into()),
        Saves::Offered => {
            State::Offer("Saves found in another folder. The notice at the top can bring them in.".into())
        }
        Saves::Copied(what) => State::Done(what.clone()),
        Saves::Failed(why) => State::Offer(format!("Copying them failed: {why}")),
        Saves::Quiet if here == 1 => State::Done("Your saves are here".into()),
        Saves::Quiet if here > 1 => State::Done(format!("Your saves are here ({here} games)")),
        Saves::Quiet => State::Done("None yet: a new game starts fresh".into()),
    }
}

/// Whether the first start picks the settings for the card by itself: only
/// on a first start, and only while the player has picked none of them.
pub fn wants_recommended(
    first_start: bool,
    console: &str,
    upscaler: &str,
    upscaler_scale: &str,
    frame_rate: &str,
) -> bool {
    first_start && [console, upscaler, upscaler_scale, frame_rate].iter().all(|v| v.trim().is_empty())
}

/// The runtimes the first start fetches by itself: the checks that are not
/// fine and that a download fixes. Never a mod.
pub fn missing(checks: &[Check]) -> Vec<Fetch> {
    let mut out = Vec::new();
    for c in checks {
        if matches!(c.level, Level::Warn | Level::Bad)
            && let Some(f) = c.fetch
            && !matches!(f, Fetch::Kerosene | Fetch::Meritline)
            && !out.contains(&f)
        {
            out.push(f);
        }
    }
    out
}

/// The next download to start: a missing one not tried yet this start (a
/// failed one is not retried by itself, so a bad connection never loops).
pub fn next_fetch(missing: &[Fetch], tried: &[Fetch]) -> Option<Fetch> {
    missing.iter().find(|f| !tried.contains(f)).copied()
}

/// The runtimes step. `checks` is the ready check for the settings as they
/// are now (none while it runs), `fetching` the download running.
pub fn runtimes(checks: Option<&[Check]>, fetching: Option<Fetch>, tried: &[Fetch]) -> State {
    if let Some(f) = fetching {
        return State::Busy(format!("Getting {}…", f.label()));
    }
    let Some(checks) = checks else {
        return State::Busy("Checking what is there…".into());
    };
    let missing = missing(checks);
    if missing.is_empty() {
        let fine: Vec<&str> = checks
            .iter()
            .filter(|c| c.level == Level::Ok && matches!(c.title, "Direct3D 12 runtime" | "AMD FSR"))
            .map(|c| c.title)
            .collect();
        return State::Done(if fine.is_empty() {
            "Nothing to fetch".to_owned()
        } else {
            format!("{} in place", fine.join(" and "))
        });
    }
    if next_fetch(&missing, tried).is_some() {
        let names: Vec<&str> = missing.iter().map(|f| f.label()).collect();
        return State::Busy(format!("Getting {}…", names.join(", then ")));
    }
    let names: Vec<&str> = missing.iter().map(|f| f.label()).collect();
    State::Offer(format!(
        "{} could not be fetched. Try again, or play without: larp falls back on what Windows has.",
        names.join(" and ")
    ))
}

/// "Ready in 24 s", "Ready in 1 min 05 s"; just "Ready" when there was
/// nothing to wait for.
pub fn took(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s < 1 {
        "Ready".to_owned()
    } else if s < 60 {
        format!("Ready in {s} s")
    } else {
        format!("Ready in {} min {:02} s", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(level: Level, title: &'static str, fetch: Option<Fetch>) -> Check {
        Check {
            level,
            title,
            text: String::new(),
            fetch,
        }
    }

    #[test]
    fn the_game_step_follows_the_sweep_and_the_folder() {
        let exe = Path::new("G").join("Content").join("game_scarlett_master.exe");
        let exe = exe.as_path();
        assert!(matches!(game(Some(exe), true, false, 0, None), State::Done(t) if t.contains("Content")));
        assert!(matches!(game(None, false, true, 1200, None), State::Busy(t) if t.contains("1200")));
        assert!(matches!(game(Some(exe), false, false, 0, Some(1)), State::Need(_)));
        assert!(matches!(game(None, false, false, 0, Some(0)), State::Need(t) if t.contains("Browse")));
        assert!(matches!(game(None, false, false, 0, None), State::Wait(_)));
    }

    #[test]
    fn saves_offered_elsewhere_do_not_hold_up_the_start() {
        assert!(saves(&Saves::Offered, 0).settled());
        assert!(saves(&Saves::Failed("disk full".into()), 2).settled());
        assert!(!saves(&Saves::Searching(10), 0).settled());
        assert!(!saves(&Saves::Copying, 0).settled());
        assert_eq!(saves(&Saves::Quiet, 0), State::Done("None yet: a new game starts fresh".into()));
        assert!(saves(&Saves::Quiet, 3).text().contains("3 games"));
    }

    #[test]
    fn settings_are_picked_only_on_a_first_start_with_nothing_chosen() {
        assert!(wants_recommended(true, "", "", "", ""));
        assert!(!wants_recommended(false, "", "", "", ""));
        assert!(!wants_recommended(true, "", "fsr", "", ""));
        assert!(!wants_recommended(true, "", "", "", "120"));
        assert!(!wants_recommended(true, "series-s", "", "", ""));
    }

    #[test]
    fn only_runtimes_that_need_it_are_fetched_and_never_a_mod() {
        let checks = vec![
            check(Level::Warn, "Direct3D 12 runtime", Some(Fetch::Agility)),
            check(Level::Note, "AMD FSR", Some(Fetch::Fsr)),
            check(Level::Warn, "Mods", Some(Fetch::Kerosene)),
            check(Level::Bad, "Game", None),
        ];
        assert_eq!(missing(&checks), vec![Fetch::Agility]);
        let checks = vec![
            check(Level::Bad, "Direct3D 12 runtime", Some(Fetch::Agility)),
            check(Level::Warn, "AMD FSR", Some(Fetch::Fsr)),
        ];
        assert_eq!(missing(&checks), vec![Fetch::Agility, Fetch::Fsr]);
    }

    #[test]
    fn a_failed_download_is_offered_again_not_retried_in_a_loop() {
        let checks = vec![
            check(Level::Warn, "Direct3D 12 runtime", Some(Fetch::Agility)),
            check(Level::Warn, "AMD FSR", Some(Fetch::Fsr)),
        ];
        let m = missing(&checks);
        assert_eq!(next_fetch(&m, &[]), Some(Fetch::Agility));
        assert_eq!(next_fetch(&m, &[Fetch::Agility]), Some(Fetch::Fsr));
        assert_eq!(next_fetch(&m, &[Fetch::Agility, Fetch::Fsr]), None);
        let s = runtimes(Some(&checks), None, &[Fetch::Agility, Fetch::Fsr]);
        assert!(matches!(&s, State::Offer(t) if t.contains("could not be fetched")));
        assert!(s.settled());
        assert!(!runtimes(Some(&checks), None, &[]).settled());
        assert!(!runtimes(Some(&checks), Some(Fetch::Fsr), &[Fetch::Agility]).settled());
        assert!(!runtimes(None, None, &[]).settled());
    }

    #[test]
    fn runtimes_in_place_are_named() {
        let checks = vec![
            check(Level::Ok, "Direct3D 12 runtime", None),
            check(Level::Ok, "AMD FSR", None),
            check(Level::Ok, "Game", None),
        ];
        assert_eq!(
            runtimes(Some(&checks), None, &[]),
            State::Done("Direct3D 12 runtime and AMD FSR in place".into())
        );
    }

    #[test]
    fn ready_needs_every_step_settled() {
        let done = State::Done(String::new());
        let offer = State::Offer(String::new());
        assert!(ready(&[done.clone(), offer.clone()]));
        assert!(!ready(&[done.clone(), State::Busy(String::new())]));
        assert!(!ready(&[done, State::Need(String::new())]));
        assert_eq!(settled_count(&[offer, State::Wait(String::new())]), 1);
        assert_eq!(took(24.4), "Ready in 24 s");
        assert_eq!(took(65.0), "Ready in 1 min 05 s");
        assert_eq!(took(0.3), "Ready");
    }
}
