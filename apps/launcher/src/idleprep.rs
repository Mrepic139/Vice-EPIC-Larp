//! Shaders prepared while the player is away: after a driver update (or a
//! new larp), the Shaders card's own low-priority prep starts by itself once
//! the PC has had no keyboard or mouse input for [`AWAY`], so the first
//! session after an Adrenalin update does not stutter.
//!
//! What it looks at, cheapest first: how long since the last input
//! (Windows' `GetLastInputInfo`; the preview's stand-in is the window's own
//! input), then what the PC has now ([`fingerprint`]: the card's driver as
//! DXGI tells it, larp.exe's size and time, the build in `build.txt`)
//! against what it last decided for (`Settings::prep_away_seen`). Only when
//! that changed is larp asked what the cache needs (`larp prep --identity`,
//! which makes the card's device for a moment), and a prep starts when the
//! cache was prepared before for another driver or larp. Each change is
//! tried once: prepared, failed or stopped, nothing starts by itself again
//! until the next change (the card's buttons still work).
//!
//! Never while the game starts or runs, while a prep or a check goes, while
//! an update, a copy or a tool has the files, or while Play waits. Waiting
//! for the PC to be left alone, the window looks again when the idle time
//! could first be reached and sleeps in between.
//!
//! [`step`] decides from what the window knows; nothing here keeps state.

use std::time::Duration;

use crate::config::Layout;
use crate::prep::protocol::{Need, Why};
use crate::prep::{Check, held_back};

/// No keyboard or mouse input for this long: the PC is taken as left alone.
pub const AWAY: Duration = Duration::from_secs(120);

/// The shortest wait between two looks at the idle time.
const SOONEST: Duration = Duration::from_secs(1);

/// How long the PC has had no keyboard or mouse input, and since when: a
/// mark that stays the same for one time away and changes at the next input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Idle {
    pub since_input: Duration,
    pub mark: u64,
}

impl Idle {
    /// From Windows' tick counts (milliseconds since the PC started, which
    /// wrap after 49 days): `now` and the last input's.
    pub fn from_ticks(now: u32, last_input: u32) -> Idle {
        Idle {
            since_input: Duration::from_millis(u64::from(now.wrapping_sub(last_input))),
            mark: u64::from(last_input),
        }
    }
}

/// How long since the last keyboard or mouse input on this PC (any window).
#[cfg(windows)]
pub fn since_input() -> Option<Idle> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a sized LASTINPUTINFO the call fills in.
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    // SAFETY: no arguments.
    let now = unsafe { GetTickCount() };
    Some(Idle::from_ticks(now, info.dwTime))
}

/// What the PC has now that a prepared cache depends on and the launcher can
/// tell without larp, in a line: the card's driver, larp.exe's size and
/// time, the installed build's commit (`-` for what is not known).
pub fn fingerprint(driver: Option<u64>, larp: Option<(u64, u64)>, build: Option<&str>) -> String {
    let driver = driver.map_or_else(|| "-".to_owned(), |d| format!("{d:016x}"));
    let larp = larp.map_or_else(|| "-".to_owned(), |(len, at)| format!("{len}@{at}"));
    format!("driver={driver} larp={larp} build={}", build.filter(|b| !b.is_empty()).unwrap_or("-"))
}

/// [`fingerprint`] of this PC: asks DXGI (no device) and reads two files,
/// on a thread.
pub fn look(layout: &Layout) -> String {
    let larp = std::fs::metadata(&layout.larp_exe).ok().map(|m| {
        let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        (m.len(), at.map_or(0, |d| d.as_secs()))
    });
    let build = crate::update::installed(&layout.root).map(|b| b.commit);
    fingerprint(crate::gpu::driver(), larp, build.as_deref())
}

/// Whether a cache that needs `need` is prepared while the player is away:
/// one prepared before, for another driver or another larp. One never
/// prepared (nothing listed yet, or the player never used prep), a new card,
/// another pipelines folder or an unreadable record are left to the card's
/// buttons and Play.
pub fn for_away(need: &Need) -> bool {
    matches!(need, Need::Stale(why) if why.iter().any(|w| matches!(w, Why::Driver | Why::Version)))
}

/// What a prep for `need` is for, in the notice's words.
pub fn what_is_new(need: &Need) -> &'static str {
    let has = |w: Why| matches!(need, Need::Stale(why) if why.contains(&w));
    match (has(Why::Driver), has(Why::Version)) {
        (true, true) => "the new driver and ViceLarp",
        (false, true) => "the new ViceLarp",
        _ => "the new driver",
    }
}

/// What the window knows now, for [`step`].
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// The switch (`Settings::prep_when_away`).
    pub enabled: bool,
    /// The game folder and larp.exe are there.
    pub ready: bool,
    /// The game is starting or running.
    pub game: bool,
    /// A prep is going (the player's, Play's, or one of these).
    pub prepping: bool,
    /// Something else has the files or the cache, or Play waits: an update
    /// or a repair, a copy, a tool, an import, a search for older caches.
    pub held: bool,
    /// Since the last input; none when not known (nothing starts then).
    pub idle: Option<Idle>,
    /// What the PC has now, looked at in this time away (none: not yet).
    pub seen: Option<&'a str>,
    /// That look is going.
    pub looking: bool,
    /// What it last decided for (`Settings::prep_away_seen`).
    pub decided: &'a str,
    /// What the check asked for `seen` found (none: not asked for it yet).
    pub check: Option<&'a Check>,
    /// The identity whose last prep failed (`Settings::prep_failed`).
    pub failed: &'a str,
}

/// What the window does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing now: what changes wakes the window anyway.
    Rest,
    /// Look at the idle time again in this long.
    LookIn(Duration),
    /// Look at what the PC has now ([`look`], on a thread).
    Look,
    /// Ask larp what the cache needs.
    Check,
    /// Start the prep at low priority, and keep `seen` as decided.
    Start,
    /// Nothing to prepare for this change: keep `seen` as decided.
    Decided,
}

/// Whether to start the prep now, or what to find out first.
/// Whether a game runs: the one this launcher started (`phase_busy`), or one
/// whose live file in `logs` is fresh ([`crate::live::read`]): started
/// outside the launcher, or by one that ended mid-run. A prep beside it
/// would take CPU from it, and playing with a controller only does not
/// count as input ([`idle`]).
pub fn game_on(phase_busy: bool, logs: &std::path::Path, now: std::time::SystemTime) -> bool {
    phase_busy || crate::live::read(logs, 0, now).is_some()
}

pub fn step(i: &Inputs) -> Step {
    if !i.enabled || !i.ready || i.game || i.prepping || i.held {
        return Step::Rest;
    }
    let Some(idle) = i.idle else { return Step::Rest };
    if idle.since_input < AWAY {
        // The soonest it can be reached; an input before then puts it off.
        return Step::LookIn((AWAY - idle.since_input).max(SOONEST));
    }
    if i.looking {
        return Step::Rest;
    }
    let Some(seen) = i.seen else { return Step::Look };
    if seen == i.decided {
        // Looked at again in the next time away: a driver installed meanwhile.
        return Step::LookIn(AWAY);
    }
    match i.check {
        None => Step::Check,
        // Its end wakes the window.
        Some(Check::Checking) => Step::Rest,
        Some(Check::Known { identity, need, .. })
            if for_away(need) && !held_back(identity, i.failed) =>
        {
            Step::Start
        }
        Some(Check::Known { .. } | Check::Failed(_) | Check::Unknown) => Step::Decided,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prep::identity_key;
    use crate::prep::protocol::Identity;

    fn identity() -> Identity {
        Identity {
            translator: "a".repeat(64),
            build: "b".repeat(64),
            card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 7),
            place: "d".repeat(16),
            gpu: String::new(),
        }
    }

    fn known(need: Need) -> Check {
        Check::Known { identity: identity(), need, stamp: None }
    }

    const NEW: &str = "driver=0020000012340011 larp=1@2 build=-";
    const OLD: &str = "driver=0020000012340010 larp=1@2 build=-";

    /// Away long enough, the PC looked at, nothing in the way: what the
    /// check found decides.
    fn base<'a>(check: Option<&'a Check>) -> Inputs<'a> {
        Inputs {
            enabled: true,
            ready: true,
            game: false,
            prepping: false,
            held: false,
            idle: Some(Idle { since_input: AWAY, mark: 1 }),
            seen: Some(NEW),
            looking: false,
            decided: OLD,
            check,
            failed: "",
        }
    }

    #[test]
    fn a_game_the_launcher_did_not_start_keeps_the_prep_away() {
        let logs = std::env::temp_dir().join(format!("vicelarp-idleprep-live-{}", std::process::id()));
        let empty = logs.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(logs.join(crate::live::FILE), format!("pid={}\ngame_fps=60\n", std::process::id())).unwrap();
        let now = std::time::SystemTime::now();
        assert!(game_on(false, &logs, now), "a fresh live file");
        assert!(!game_on(false, &logs, now + Duration::from_secs(60)), "a stale one");
        assert!(!game_on(false, &empty, now));
        assert!(game_on(true, &empty, now), "the launcher's own run");
        let check = known(Need::Stale(vec![Why::Driver]));
        assert_eq!(step(&base(Some(&check))), Step::Start);
        let running = Inputs { game: game_on(false, &logs, now), ..base(Some(&check)) };
        assert_eq!(step(&running), Step::Rest);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_new_driver_or_larp_is_prepared_once_away() {
        for why in [
            vec![Why::Driver],
            vec![Why::Version],
            vec![Why::Version, Why::Driver],
            vec![Why::Driver, Why::Place],
        ] {
            let check = known(Need::Stale(why.clone()));
            assert_eq!(step(&base(Some(&check))), Step::Start, "{why:?}");
        }
    }

    #[test]
    fn anything_else_the_check_says_is_decided_without_a_prep() {
        for check in [
            known(Need::Ready),
            known(Need::Never),
            known(Need::Stale(vec![Why::Card])),
            known(Need::Stale(vec![Why::Place])),
            known(Need::Stale(vec![Why::Damaged])),
            Check::Failed("no D3D12 device".into()),
            Check::Unknown,
        ] {
            assert_eq!(step(&base(Some(&check))), Step::Decided, "{check:?}");
        }
    }

    /// A prep that failed for this build and driver is not run again by
    /// itself, as Play does not run it again.
    #[test]
    fn a_failed_identity_is_not_prepared_again() {
        let check = known(Need::Stale(vec![Why::Driver]));
        let failed = identity_key(&identity());
        assert_eq!(step(&Inputs { failed: &failed, ..base(Some(&check)) }), Step::Decided);
        assert_eq!(step(&Inputs { failed: "0123456789abcdef", ..base(Some(&check)) }), Step::Start);
    }

    #[test]
    fn nothing_starts_while_anything_else_goes_or_when_turned_off() {
        let check = known(Need::Stale(vec![Why::Driver]));
        let b = base(Some(&check));
        for (what, i) in [
            ("off", Inputs { enabled: false, ..b }),
            ("no game folder or larp.exe", Inputs { ready: false, ..b }),
            ("the game", Inputs { game: true, ..b }),
            ("a prep", Inputs { prepping: true, ..b }),
            ("an update, a copy, Play waiting", Inputs { held: true, ..b }),
            ("idle time not known", Inputs { idle: None, ..b }),
        ] {
            assert_eq!(step(&i), Step::Rest, "{what}");
        }
    }

    #[test]
    fn it_waits_for_the_pc_to_be_left_alone_and_sleeps_until_then() {
        let check = known(Need::Stale(vec![Why::Driver]));
        let idle = |since_input: Duration| Some(Idle { since_input, mark: 1 });
        let at = |secs: u64| Inputs {
            idle: idle(Duration::from_secs(secs)),
            ..base(Some(&check))
        };
        assert_eq!(step(&at(0)), Step::LookIn(AWAY), "just used");
        assert_eq!(step(&at(45)), Step::LookIn(Duration::from_secs(75)));
        let almost = Inputs {
            idle: idle(AWAY - Duration::from_millis(10)),
            ..base(Some(&check))
        };
        assert_eq!(step(&almost), Step::LookIn(SOONEST), "never a spin");
        assert_eq!(step(&at(120)), Step::Start);
        assert_eq!(step(&at(3600)), Step::Start);
    }

    #[test]
    fn what_the_pc_has_is_looked_at_once_away_then_checked_only_when_new() {
        let b = base(None);
        assert_eq!(step(&Inputs { seen: None, ..b }), Step::Look);
        let looking = Inputs {
            seen: None,
            looking: true,
            ..b
        };
        assert_eq!(step(&looking), Step::Rest, "its end wakes the window");
        // The same as decided before: no check; looked at again next time away.
        assert_eq!(step(&Inputs { seen: Some(OLD), ..b }), Step::LookIn(AWAY));
        assert_eq!(step(&Inputs { seen: Some(""), decided: "", ..b }), Step::LookIn(AWAY));
        // New: larp is asked, then waited for.
        assert_eq!(step(&b), Step::Check);
        assert_eq!(step(&base(Some(&Check::Checking))), Step::Rest);
        // Never decided before (a first start with this launcher): checked.
        assert_eq!(step(&Inputs { decided: "", ..b }), Step::Check);
    }

    #[test]
    fn only_a_prepared_cache_for_another_driver_or_larp_counts() {
        assert!(for_away(&Need::Stale(vec![Why::Driver])));
        assert!(for_away(&Need::Stale(vec![Why::Version])));
        assert!(for_away(&Need::Stale(vec![Why::Place, Why::Version])));
        for need in [
            Need::Ready,
            Need::Never,
            Need::Stale(vec![Why::Card]),
            Need::Stale(vec![Why::Place, Why::Damaged]),
        ] {
            assert!(!for_away(&need), "{need:?}");
        }
        assert_eq!(what_is_new(&Need::Stale(vec![Why::Driver])), "the new driver");
        assert_eq!(what_is_new(&Need::Stale(vec![Why::Version])), "the new ViceLarp");
        assert_eq!(
            what_is_new(&Need::Stale(vec![Why::Version, Why::Driver])),
            "the new driver and ViceLarp"
        );
    }

    #[test]
    fn the_fingerprint_follows_the_driver_the_larp_exe_and_the_build() {
        let a = fingerprint(Some(0x0020_0000_1234_0010), Some((1000, 5)), Some("030a6b39"));
        assert_eq!(a, "driver=0020000012340010 larp=1000@5 build=030a6b39");
        assert_eq!(a, fingerprint(Some(0x0020_0000_1234_0010), Some((1000, 5)), Some("030a6b39")));
        for other in [
            fingerprint(Some(0x0020_0000_1234_0011), Some((1000, 5)), Some("030a6b39")),
            fingerprint(Some(0x0020_0000_1234_0010), Some((1001, 5)), Some("030a6b39")),
            fingerprint(Some(0x0020_0000_1234_0010), Some((1000, 6)), Some("030a6b39")),
            fingerprint(Some(0x0020_0000_1234_0010), Some((1000, 5)), Some("1a2b3c4d")),
            fingerprint(None, Some((1000, 5)), Some("030a6b39")),
            fingerprint(Some(0x0020_0000_1234_0010), None, Some("030a6b39")),
        ] {
            assert_ne!(a, other);
        }
        assert_eq!(fingerprint(None, None, Some("")), "driver=- larp=- build=-");
    }

    #[test]
    fn idle_time_is_read_across_the_tick_counts_wrap() {
        let two_minutes = Idle {
            since_input: Duration::from_secs(120),
            mark: 30_000,
        };
        assert_eq!(Idle::from_ticks(150_000, 30_000), two_minutes);
        let wrapped = Idle::from_ticks(5_000, u32::MAX - 4_999);
        assert_eq!(wrapped.since_input, Duration::from_secs(10));
        assert_eq!(wrapped.mark, u64::from(u32::MAX - 4_999));
    }
}
