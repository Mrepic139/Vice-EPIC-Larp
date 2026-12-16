//! Find my best settings: from the in-game benchmarks run on this PC, the
//! sharpest render size that holds a frame rate the player picks.
//!
//! Nothing is guessed. Each benchmark file (`crate::bench`) says the render
//! size it ran at (`upscaler=FSR quality`), so the results already on disk
//! are sorted onto a ladder of render sizes, sharpest first. A size holds
//! the target when the run's game frames a second reached it, its 1% low
//! stayed within two thirds of it, and it froze (a frame over 50 ms) once at
//! most. The game's own frames, not the frames shown: with frame generation
//! more are shown, and the launcher's cap is on the game's own too.
//!
//! Sharper sizes cost more, so a size that misses says every sharper one
//! would too, and a size that holds says every lighter one would. The next
//! size to try is the middle of those not yet known, so a whole ladder is
//! settled in three runs at most. Only results with the newest result's
//! card, output size, upscaler and frame generation are compared: changing
//! any of those starts a new ladder.

use crate::bench::{Bench, Cap};

/// The render sizes, sharpest first, as `launcher.ini` keeps them
/// (`upscaler_scale`) and as larp names them in a result (`FSR quality`).
pub const LADDER: [&str; 6] = ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"];

/// The targets offered: the frame-rate caps the launcher offers.
pub const TARGETS: [u32; 10] = [30, 40, 60, 70, 80, 90, 120, 144, 165, 240];

/// A result older than this is not compared (a driver or a build since).
pub const FRESH_FOR: u64 = 30 * 86_400;

/// The share of the target an average must reach (a cap at the target
/// shows a frame or two under it).
const AVERAGE_SHARE: f64 = 0.97;
/// The share of the target the 1% low must keep.
const LOW_SHARE: f64 = 2.0 / 3.0;
/// Frames over 50 ms a holding run may have.
const FREEZES: u64 = 1;

/// A render size's name in words.
pub fn size_name(rung: usize) -> &'static str {
    match rung {
        0 => "Native (AA only)",
        1 => "Ultra quality",
        2 => "Quality",
        3 => "Balanced",
        4 => "Performance",
        _ => "Ultra performance",
    }
}

/// A result's upscaler, split: its name (`FSR`) and its rung. None for
/// `off` (the game's own) or words that do not end in a size.
pub fn split_upscaler(words: &str) -> Option<(String, usize)> {
    let w = words.trim();
    // The longer names first: "ultra quality" ends in "quality" too.
    let mut by_length: Vec<(usize, &str)> = LADDER.iter().copied().enumerate().collect();
    by_length.sort_by_key(|(_, s)| std::cmp::Reverse(s.len()));
    by_length.into_iter().find_map(|(rung, size)| {
        let cut = w.len().checked_sub(size.len())?;
        let (name, tail) = (w.get(..cut)?, w.get(cut..)?);
        if !tail.eq_ignore_ascii_case(size) || !name.ends_with(' ') {
            return None;
        }
        let name = name.trim();
        (!name.is_empty()).then(|| (name.to_owned(), rung))
    })
}

/// The launcher's `upscaler` value for a name a result gives.
pub fn upscaler_key(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "fsr" => Some("fsr"),
        "dlss" => Some("dlss"),
        "dittosr" => Some("dittosr"),
        _ => None,
    }
}

/// What the results are compared within.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub gpu: String,
    pub resolution: String,
    /// `FSR`.
    pub upscaler: String,
    /// `off` or `FSR 2x`.
    pub frame_generation: String,
}

impl Setup {
    fn of(b: &Bench) -> Option<(Setup, usize)> {
        let (upscaler, rung) = split_upscaler(b.upscaler.as_deref()?)?;
        Some((
            Setup {
                gpu: b.gpu.clone()?,
                resolution: b.resolution.clone()?,
                upscaler,
                frame_generation: b.frame_generation.clone().unwrap_or_else(|| "off".into()),
            },
            rung,
        ))
    }

    /// `2560x1440, FSR, frame generation off`.
    pub fn words(&self) -> String {
        let fg = if self.frame_generation.eq_ignore_ascii_case("off") {
            "frame generation off".to_owned()
        } else {
            format!("frame generation {}", self.frame_generation)
        };
        format!("{}, {}, {fg}", self.resolution, self.upscaler)
    }
}

/// What a result says of the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Holds,
    Misses,
    /// It ran under a cap below the target: it cannot say.
    Capped,
}

/// A render size's newest result.
#[derive(Clone, Debug, PartialEq)]
pub struct Tried {
    pub rung: usize,
    /// The game's own frames a second (those shown when that is all the
    /// result has).
    pub fps: f64,
    pub low1: f64,
    pub freezes: u64,
    pub mark: Mark,
    /// When it ran, in seconds since 1970.
    pub when: u64,
}

/// What a result with these figures says of `target` fps.
pub fn mark(fps: f64, low1: f64, freezes: u64, cap: Option<Cap>, target: u32) -> Mark {
    let t = f64::from(target);
    if fps >= t * AVERAGE_SHARE && low1 >= t * LOW_SHARE && freezes <= FREEZES {
        return Mark::Holds;
    }
    match cap {
        Some(Cap::Fps(c)) if f64::from(c) < t * AVERAGE_SHARE => Mark::Capped,
        _ => Mark::Misses,
    }
}

/// Where the ladder is.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    pub setup: Setup,
    pub target: u32,
    /// Each render size's newest result, sharpest first.
    pub tried: [Option<Tried>; 6],
    /// The sharpest size that holds.
    pub pick: Option<usize>,
    /// The size to try next; none: the ladder is settled.
    pub next: Option<usize>,
}

impl Sweep {
    pub fn settled(&self) -> bool {
        self.next.is_none()
    }

    /// The sizes known: tried with a result that says.
    pub fn known(&self) -> usize {
        self.tried.iter().flatten().filter(|t| t.mark != Mark::Capped).count()
    }
}

/// The ladder for `target` from `benches` (any order), as of `now`. None
/// without a fresh result that names its card, size and render size.
pub fn sweep(benches: &[Bench], target: u32, now: u64) -> Option<Sweep> {
    let fresh = |b: &&Bench| crate::testpc::collect::bench_time(b).is_some_and(|t| t + FRESH_FOR >= now && t <= now + 600);
    let mut dated: Vec<(u64, &Bench)> = benches
        .iter()
        .filter(fresh)
        .filter_map(|b| Some((crate::testpc::collect::bench_time(b)?, b)))
        .filter(|(_, b)| Setup::of(b).is_some())
        .collect();
    dated.sort_by_key(|d| std::cmp::Reverse(d.0));
    let (setup, _) = Setup::of(dated.first()?.1)?;
    let mut tried: [Option<Tried>; 6] = Default::default();
    for (when, b) in &dated {
        let Some((s, rung)) = Setup::of(b) else { continue };
        if s != setup || tried[rung].is_some() {
            continue;
        }
        let Some(fps) = b.game_fps.or(b.avg_fps) else { continue };
        let Some(low1) = b.low1_fps else { continue };
        let freezes = b.over_50ms.unwrap_or(0);
        tried[rung] = Some(Tried { rung, fps, low1, freezes, mark: mark(fps, low1, freezes, b.frame_cap, target), when: *when });
    }
    let marked = |m: Mark| tried.iter().flatten().filter(move |t| t.mark == m).map(|t| t.rung);
    let pick = marked(Mark::Holds).min();
    // The lightest size that misses and is sharper than the pick: every
    // size from it up misses too.
    let below = pick.unwrap_or(LADDER.len());
    let ceiling = marked(Mark::Misses).filter(|&r| r < below).max();
    let from = ceiling.map_or(0, |c| c + 1);
    let open: Vec<usize> = (from..below)
        .filter(|&r| tried[r].as_ref().is_none_or(|t| t.mark == Mark::Capped))
        .collect();
    let next = (!open.is_empty()).then(|| open[(open.len() - 1) / 2]);
    Some(Sweep { setup, target, tried, pick, next })
}

/// Whether the player's frame generation (`launcher.ini`'s value) is not
/// the one the ladder's results ran with: a try would start a new ladder.
/// Not known ("F10 menu decides"): not said to differ.
pub fn frame_generation_differs(setup: &Setup, settings: &str) -> bool {
    let ran = setup.frame_generation.trim();
    match settings.trim() {
        "" => false,
        "off" => !ran.eq_ignore_ascii_case("off"),
        n => !ran.to_ascii_lowercase().ends_with(&format!(" {}", n.to_ascii_lowercase())),
    }
}

/// The target a player most likely means: the frame-rate cap they have, or
/// 60.
pub fn default_target(frame_rate: &str) -> u32 {
    frame_rate.trim().parse::<u32>().ok().filter(|n| TARGETS.contains(n)).unwrap_or(60)
}

/// The cap key the launcher offers for `target`.
pub fn cap_key(target: u32) -> Option<&'static str> {
    crate::config::FRAME_RATES.iter().map(|c| c.0).find(|k| k.parse::<u32>().ok() == Some(target))
}

/// What the card says of the ladder.
pub fn words(s: &Sweep) -> String {
    let t = s.target;
    match (s.pick, s.next) {
        (Some(p), None) => format!(
            "{} is the sharpest render size that holds {t} fps here ({}).",
            size_name(p),
            s.setup.words()
        ),
        (None, None) => format!(
            "No render size held {t} fps here ({}): pick a lower target, or turn on frame generation for more frames shown.",
            s.setup.words()
        ),
        (_, Some(n)) => format!(
            "Next: one benchmark at {}. {} of {} sizes known for {t} fps ({}).",
            size_name(n),
            s.known(),
            LADDER.len(),
            s.setup.words()
        ),
    }
}

/// A tried size's figures in a line.
pub fn tried_line(t: &Tried) -> String {
    let freezes = match t.freezes {
        0 => "no freeze".to_owned(),
        1 => "1 freeze".to_owned(),
        n => format!("{n} freezes"),
    };
    format!("{:.0} fps, 1% low {:.0}, {freezes}", t.fps, t.low1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn bench(size: &str, avg: f64, low: f64, over: u64, ago: u64) -> Bench {
        Bench {
            started: Some(NOW - ago),
            gpu: Some("AMD Radeon RX 9070 XT".into()),
            resolution: Some("2560x1440".into()),
            upscaler: Some(format!("FSR {size}")),
            frame_generation: Some("off".into()),
            frame_cap: Some(Cap::Uncapped),
            avg_fps: Some(avg),
            game_fps: Some(avg),
            low1_fps: Some(low),
            over_50ms: Some(over),
            ..Bench::default()
        }
    }

    #[test]
    fn a_result_names_its_size_and_upscaler() {
        assert_eq!(split_upscaler("FSR quality"), Some(("FSR".into(), 2)));
        assert_eq!(split_upscaler("FSR ultra quality"), Some(("FSR".into(), 1)));
        assert_eq!(split_upscaler("DLSS ultra performance"), Some(("DLSS".into(), 5)));
        assert_eq!(split_upscaler("DittoSR native"), Some(("DittoSR".into(), 0)));
        assert_eq!(split_upscaler("off"), None);
        assert_eq!(split_upscaler("quality"), None);
        assert_eq!(split_upscaler("FSRquality"), None);
        assert_eq!(split_upscaler("é quality"), Some(("é".into(), 2)));
        assert_eq!(upscaler_key("FSR"), Some("fsr"));
        assert_eq!(upscaler_key("the title's own"), None);
    }

    #[test]
    fn holding_needs_the_average_the_low_and_no_more_than_one_freeze() {
        assert_eq!(mark(118.0, 90.0, 0, None, 120), Mark::Holds);
        assert_eq!(mark(110.0, 90.0, 0, None, 120), Mark::Misses);
        assert_eq!(mark(130.0, 70.0, 0, None, 120), Mark::Misses);
        assert_eq!(mark(130.0, 90.0, 2, None, 120), Mark::Misses);
        assert_eq!(mark(130.0, 90.0, 1, None, 120), Mark::Holds);
        // Capped under the target: it cannot say.
        assert_eq!(mark(60.0, 58.0, 0, Some(Cap::Fps(60)), 120), Mark::Capped);
        // Capped at the target: it can.
        assert_eq!(mark(119.0, 100.0, 0, Some(Cap::Fps(120)), 120), Mark::Holds);
    }

    #[test]
    fn one_result_that_holds_tries_sharper_until_settled() {
        let mut benches = vec![bench("quality", 140.0, 100.0, 0, 600)];
        let s = sweep(&benches, 120, NOW).unwrap();
        assert_eq!((s.pick, s.next), (Some(2), Some(0)));
        // Native misses: ultra quality is all that is left.
        benches.push(bench("native", 95.0, 70.0, 0, 300));
        let s = sweep(&benches, 120, NOW).unwrap();
        assert_eq!((s.pick, s.next), (Some(2), Some(1)));
        benches.push(bench("ultra quality", 121.0, 85.0, 1, 100));
        let s = sweep(&benches, 120, NOW).unwrap();
        assert_eq!((s.pick, s.next), (Some(1), None));
        assert!(s.settled());
        assert!(words(&s).starts_with("Ultra quality is the sharpest render size that holds 120 fps"), "{}", words(&s));
    }

    #[test]
    fn one_result_that_misses_tries_lighter_and_none_holding_says_so() {
        let mut benches = vec![bench("quality", 50.0, 30.0, 3, 900)];
        let s = sweep(&benches, 60, NOW).unwrap();
        assert_eq!((s.pick, s.next), (None, Some(4)));
        benches.push(bench("performance", 55.0, 35.0, 0, 600));
        let s = sweep(&benches, 60, NOW).unwrap();
        assert_eq!((s.pick, s.next), (None, Some(5)));
        benches.push(bench("ultra performance", 57.0, 38.0, 0, 300));
        let s = sweep(&benches, 60, NOW).unwrap();
        // Balanced sits between misses: it would miss too.
        assert_eq!((s.pick, s.next), (None, None));
        assert!(words(&s).starts_with("No render size held 60 fps"), "{}", words(&s));
    }

    #[test]
    fn only_the_newest_setup_and_fresh_results_count() {
        let mut other_res = bench("native", 200.0, 150.0, 0, 60);
        other_res.resolution = Some("3840x2160".into());
        let benches = vec![
            other_res,
            bench("native", 200.0, 150.0, 0, 120),
            bench("quality", 200.0, 150.0, 0, FRESH_FOR + 10),
        ];
        let s = sweep(&benches, 120, NOW).unwrap();
        assert_eq!(s.setup.resolution, "3840x2160");
        assert_eq!(s.known(), 1);
        assert_eq!((s.pick, s.next), (Some(0), None));
        // The newest result per size, an older one at the same size left.
        let twice = vec![bench("native", 90.0, 60.0, 0, 50), bench("native", 200.0, 150.0, 0, 500)];
        let s = sweep(&twice, 120, NOW).unwrap();
        assert_eq!(s.tried[0].as_ref().map(|t| t.mark), Some(Mark::Misses));
        // Nothing with a render size: no ladder.
        let mut off = bench("native", 90.0, 60.0, 0, 50);
        off.upscaler = Some("off".into());
        assert_eq!(sweep(&[off], 120, NOW), None);
        assert_eq!(sweep(&[], 120, NOW), None);
    }

    #[test]
    fn a_capped_result_is_tried_again() {
        let mut capped = bench("quality", 60.0, 58.0, 0, 300);
        capped.frame_cap = Some(Cap::Fps(60));
        let s = sweep(&[capped], 120, NOW).unwrap();
        assert_eq!(s.tried[2].as_ref().map(|t| t.mark), Some(Mark::Capped));
        assert_eq!(s.known(), 0);
        assert_eq!(s.next, Some(2));
    }

    #[test]
    fn the_game_frames_decide_with_frame_generation_on() {
        let mut fg = bench("quality", 240.0, 90.0, 0, 60);
        fg.game_fps = Some(120.0);
        fg.frame_generation = Some("FSR 2x".into());
        let s = sweep(&[fg], 144, NOW).unwrap();
        assert_eq!(s.tried[2].as_ref().map(|t| (t.fps, t.mark)), Some((120.0, Mark::Misses)));
        assert!(!frame_generation_differs(&s.setup, "2x"));
        assert!(!frame_generation_differs(&s.setup, ""));
        assert!(frame_generation_differs(&s.setup, "off"));
        assert!(frame_generation_differs(&s.setup, "3x"));
        let off = sweep(&[bench("quality", 150.0, 110.0, 0, 60)], 144, NOW).unwrap();
        assert!(!frame_generation_differs(&off.setup, "off"));
        assert!(frame_generation_differs(&off.setup, "2x"));
    }

    #[test]
    fn targets_and_caps_line_up() {
        assert_eq!(default_target("120"), 120);
        // The caps for 2x frame generation on a 144 or 165 Hz display.
        assert_eq!(default_target("80"), 80);
        assert_eq!(default_target("uncap"), 60);
        assert_eq!(default_target(""), 60);
        for t in TARGETS {
            assert!(cap_key(t).is_some(), "{t}");
        }
        assert_eq!(cap_key(75), None);
    }
}
