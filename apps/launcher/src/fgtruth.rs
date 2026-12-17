//! What frame generation really runs, said before the game starts: the
//! multiplier asked for against what the generator that answers makes
//! (`larp_gpu::dlssfg`: its `chosen` and `wanted`), and which caps and
//! multipliers reach a rate on screen.
//!
//! As the game takes them: a generator named is the one that runs; left
//! automatic, DLSS where the card has it (NVIDIA), else FSR. FSR and DittoSR
//! make one picture between two of the game's (2x) whatever is asked; MVFG,
//! the layer's own, up to five (6x) on any card, and only when named. DLSS
//! makes what the card and its driver offer, which only the run knows.
//!
//! Pure: no file, no card, no clock.

use crate::gpu;

/// What makes the generated pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generator {
    Dlss,
    Fsr,
    Mvfg,
    Ditto,
}

impl Generator {
    pub fn name(self) -> &'static str {
        match self {
            Generator::Dlss => "DLSS",
            Generator::Fsr => "FSR",
            Generator::Mvfg => "MVFG",
            Generator::Ditto => "DittoSR",
        }
    }

    /// The most it shows to one of the game's frames (`2`: 2x); none for
    /// DLSS, whose most is the card's.
    pub fn most(self) -> Option<u32> {
        match self {
            Generator::Fsr | Generator::Ditto => Some(2),
            Generator::Mvfg => Some(6),
            Generator::Dlss => None,
        }
    }
}

/// The multiplier a frame generation word asks for (`6x`: 6); 0 for off,
/// the default (off) and anything else.
pub fn times(word: &str) -> u32 {
    match word.trim().to_ascii_lowercase().as_str() {
        "2x" => 2,
        "3x" => 3,
        "4x" => 4,
        "5x" => 5,
        "6x" => 6,
        _ => 0,
    }
}

/// The word for a multiplier, as the launcher and the F10 menu keep it.
pub fn word(times: u32) -> &'static str {
    match times {
        2 => "2x",
        3 => "3x",
        4 => "4x",
        5 => "5x",
        6 => "6x",
        _ => "off",
    }
}

/// The generator a frame generator word names; none for automatic (empty,
/// `default`, anything else).
pub fn named(word: &str) -> Option<Generator> {
    match word.trim().to_ascii_lowercase().as_str() {
        "dlss" | "1" => Some(Generator::Dlss),
        "fsr" | "2" => Some(Generator::Fsr),
        "mvfg" | "3" => Some(Generator::Mvfg),
        "ditto" | "dittosr" | "4" => Some(Generator::Ditto),
        _ => None,
    }
}

/// What a start runs of the frame generation asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// None asked for.
    Off,
    /// `asked` of `generator`, which shows `runs` (no more than its most).
    Times { asked: u32, runs: u32, generator: Generator },
    /// DLSS on an NVIDIA card: as far as the card and its driver go, which
    /// the run finds.
    ByCard { asked: u32 },
    /// DLSS named on a card that is not NVIDIA's: nothing is generated.
    NoDlss { asked: u32 },
    /// Left automatic with no card known: DLSS where the card has it, else
    /// FSR at 2x.
    NoCard { asked: u32 },
}

impl Runs {
    /// The multiplier that reaches the screen, where it is known here.
    pub fn shown(self) -> Option<u32> {
        match self {
            Runs::Off | Runs::NoDlss { .. } => Some(1),
            Runs::Times { runs, .. } => Some(runs),
            Runs::ByCard { .. } | Runs::NoCard { .. } => None,
        }
    }

    /// Asked for more than the generator makes, where MVFG would make it.
    pub fn mvfg_makes_more(self) -> bool {
        matches!(self, Runs::Times { asked, runs, generator: Generator::Fsr | Generator::Ditto } if asked > runs)
    }

    /// In a few words, for the Play page's list and the status line.
    pub fn short(self) -> String {
        match self {
            Runs::Off => "Off".into(),
            Runs::Times { asked, runs, generator } if asked > runs => {
                format!("{asked}x asked · {} makes {runs}x", generator.name())
            }
            Runs::Times { runs, generator, .. } => format!("{runs}x · {}", generator.name()),
            Runs::ByCard { asked } => format!("{asked}x asked · DLSS, as far as the card goes"),
            Runs::NoDlss { asked } => format!("{asked}x asked · none: DLSS needs NVIDIA"),
            Runs::NoCard { asked } => format!("{asked}x asked"),
        }
    }

    /// A sentence for under the Graphics page's rows; none while off.
    pub fn line(self) -> Option<String> {
        Some(match self {
            Runs::Off => return None,
            Runs::Times { asked, runs, generator } if asked > runs => format!(
                "{asked}x is asked for, {runs}x runs: {} makes one picture between two of the game's, whatever \
                 is asked. With a 60 fps cap that is {} on screen, not {}.",
                generator.name(),
                60 * runs,
                60 * asked
            ),
            Runs::Times { runs, generator: Generator::Mvfg, .. } => format!(
                "{runs}x runs, made by MVFG: ViceLarp's own generator, on any card. How it looks on your card \
                 has not been measured by us."
            ),
            Runs::Times { runs, generator, .. } => format!("{runs}x runs, made by {}.", generator.name()),
            Runs::ByCard { asked } => format!(
                "{asked}x is asked for: DLSS makes as many as your card and its driver offer. The F10 menu \
                 says what runs."
            ),
            Runs::NoDlss { asked } => format!(
                "{asked}x is asked for, none runs: DLSS frame generation needs an NVIDIA card. Pick Automatic, \
                 AMD FSR or MVFG as the frame generator."
            ),
            Runs::NoCard { asked } => format!(
                "{asked}x is asked for: DLSS makes it where the card has it; otherwise FSR, which makes 2x."
            ),
        })
    }
}

/// [`Runs`] of a frame generation word and a frame generator word (the
/// launcher's, the F10 menu's or a variable's) on a card of `vendor`
/// (`crate::gpu::AMD`, ...; none: not known).
pub fn runs(frame_generation: &str, frame_generator: &str, vendor: Option<u32>) -> Runs {
    let asked = times(frame_generation);
    if asked == 0 {
        return Runs::Off;
    }
    let nvidia = vendor == Some(gpu::NVIDIA);
    let generator = match (named(frame_generator), vendor) {
        (Some(g), _) => g,
        (None, None) => return Runs::NoCard { asked },
        (None, Some(_)) if nvidia => Generator::Dlss,
        (None, Some(_)) => Generator::Fsr,
    };
    match generator.most() {
        Some(most) => Runs::Times { asked, runs: asked.min(most), generator },
        None if nvidia => Runs::ByCard { asked },
        // Named with no card known: taken as an NVIDIA card's.
        None if vendor.is_none() => Runs::ByCard { asked },
        None => Runs::NoDlss { asked },
    }
}

/// The Runs page's switch for what ran (`crate::runs::SWITCHES`), and its
/// value where that is not known.
pub const RUNS_KEY: &str = "frame_generation_runs";
pub const NOT_KNOWN: &str = "not known";

/// [`Runs`] as a run keeps it: `off`, `2x fsr`, `by card`, `none`.
pub fn run_word(runs: Runs) -> String {
    match runs {
        Runs::Off => "off".into(),
        Runs::Times { runs, generator, .. } => format!("{runs}x {}", generator.name().to_ascii_lowercase()),
        Runs::ByCard { .. } => "by card".into(),
        Runs::NoDlss { .. } => "none".into(),
        Runs::NoCard { .. } => NOT_KNOWN.into(),
    }
}

/// [`run_word`]'s value in the Runs page's words.
pub fn run_words(value: &str) -> String {
    match value {
        "by card" => "what the card's DLSS makes".into(),
        "none" => "none (DLSS needs NVIDIA)".into(),
        v => match v.split_once(' ') {
            Some((times, generator)) => match named(generator) {
                Some(g) => format!("{times} ({})", g.name()),
                None => v.to_owned(),
            },
            None => v.to_owned(),
        },
    }
}

/// The caps the launcher and the F10 menu offer, in fps.
pub const CAPS: [u32; 10] = [30, 40, 60, 70, 80, 90, 120, 144, 165, 240];

/// A cap and a multiplier that together reach a rate on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aim {
    /// The frame-rate cap: what the game renders, and how it feels.
    pub cap: u32,
    /// Shown to each rendered frame (1: no frame generation).
    pub times: u32,
    /// `cap` x `times`.
    pub on_screen: u32,
}

impl Aim {
    /// Above 2x only MVFG makes it (on a card without DLSS).
    pub fn needs_mvfg(self) -> bool {
        self.times > 2
    }

    pub fn words(self) -> String {
        match self.times {
            1 => format!("{} cap, no frame generation = {} on screen", self.cap, self.on_screen),
            t if self.needs_mvfg() => format!("{} cap × {t}x with MVFG = {} on screen", self.cap, self.on_screen),
            t => format!("{} cap × {t}x = {} on screen", self.cap, self.on_screen),
        }
    }
}

/// Of `aims`, the one that keeps `shown` pictures to each rendered frame
/// (2 and up: frame generation as it runs), so only the cap changes.
pub fn keeping(aims: &[Aim], shown: u32) -> Option<Aim> {
    aims.iter().copied().find(|a| shown >= 2 && a.times == shown)
}

/// The ways to `target` frames a second on screen: for no frame generation
/// and each multiplier to 4x, the highest cap offered whose product does not
/// pass the target. Those that land on it come first, then the nearest;
/// ones under 30 rendered, or that reach less than three quarters of the
/// target, are left out.
pub fn aims(target: u32) -> Vec<Aim> {
    let mut found: Vec<Aim> = (1..=4u32)
        .filter_map(|times| {
            let cap = CAPS.iter().copied().filter(|cap| cap * times <= target).max()?;
            Some(Aim { cap, times, on_screen: cap * times })
        })
        .filter(|a| a.on_screen * 4 >= target * 3)
        .collect();
    // Exact first; then by rate, and the higher cap (fewer made-up frames).
    found.sort_by_key(|a| (a.on_screen != target, std::cmp::Reverse(a.on_screen), a.times));
    found
}

/// The rates the helper aims for: the display's own, and 120 as well under
/// a faster display (a rate a card holds more easily); 120 alone where the
/// display's is not known.
pub fn targets(refresh_hz: Option<u32>) -> Vec<u32> {
    match refresh_hz.filter(|hz| (30..=1000).contains(hz)) {
        Some(hz) if hz > 120 => vec![hz, 120],
        Some(hz) => vec![hz],
        None => vec![120],
    }
}

/// The frames a second on screen a cap word and what runs give (`cap` x the
/// multiplier shown); none uncapped, with no cap known, or where the
/// multiplier is the card's to say.
pub fn on_screen(frame_rate: &str, runs: Runs) -> Option<u32> {
    let cap: u32 = frame_rate.trim().parse().ok().filter(|c| (1..=1000).contains(c))?;
    Some(cap * runs.shown()?)
}

/// The cap a start runs for a cap word: with none asked anywhere (`""`,
/// `default`), the game's own 60 (`larp_gpu::frame`: the title's interval
/// stands when nothing asks for a cap); any other word as it is.
pub fn cap_at_start(frame_rate: &str) -> &str {
    match frame_rate.trim() {
        "" | "default" => "60",
        _ => frame_rate,
    }
}

/// The display's rate where frame generation makes more than it shows
/// ([`on_screen`] past `refresh_hz`, by more than 2% for a rate read a
/// little low): the frames past it are never seen whole (torn, or dropped
/// with No tearing on) and the card still makes them. None with frame
/// generation off (a cap past the display there is a choice: less delay),
/// at or under the display's rate, or where either is not known.
pub fn past_display(frame_rate: &str, runs: Runs, refresh_hz: Option<u32>) -> Option<u32> {
    let hz = refresh_hz.filter(|hz| (30..=1000).contains(hz))?;
    if runs.shown()? < 2 {
        return None;
    }
    let shown = on_screen(frame_rate, runs)?;
    (shown * 100 > hz * 102).then_some(hz)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMD: Option<u32> = Some(gpu::AMD);
    const NVIDIA: Option<u32> = Some(gpu::NVIDIA);
    const INTEL: Option<u32> = Some(gpu::INTEL);

    #[test]
    fn six_asked_on_an_amd_card_left_automatic_runs_two() {
        let fsr2 = Runs::Times { asked: 6, runs: 2, generator: Generator::Fsr };
        // Both rows automatic, as the launcher's own or as F10's `default`.
        assert_eq!(runs("6x", "", AMD), fsr2);
        assert_eq!(runs("6x", "default", AMD), fsr2);
        assert_eq!(runs("6X", " FSR ", AMD), fsr2);
        assert_eq!(runs("6x", "", INTEL), fsr2);
        assert_eq!(fsr2.shown(), Some(2));
        assert!(fsr2.mvfg_makes_more());
        assert_eq!(fsr2.short(), "6x asked · FSR makes 2x");
        assert_eq!(on_screen("60", fsr2), Some(120));
        assert_eq!(on_screen("uncap", fsr2), None);
        assert_eq!(on_screen("", fsr2), None);
    }

    #[test]
    fn two_asked_of_fsr_is_what_runs() {
        let r = runs("2x", "", AMD);
        assert_eq!(r, Runs::Times { asked: 2, runs: 2, generator: Generator::Fsr });
        assert!(!r.mvfg_makes_more());
        assert_eq!(r.short(), "2x · FSR");
    }

    #[test]
    fn mvfg_named_makes_what_is_asked_on_any_card() {
        for vendor in [AMD, NVIDIA, INTEL, None] {
            for (word, n) in [("2x", 2), ("3x", 3), ("4x", 4), ("5x", 5), ("6x", 6)] {
                assert_eq!(runs(word, "mvfg", vendor), Runs::Times { asked: n, runs: n, generator: Generator::Mvfg });
            }
        }
        assert_eq!(runs("6x", "mvfg", AMD).short(), "6x · MVFG");
        assert!(!runs("6x", "mvfg", AMD).mvfg_makes_more());
    }

    #[test]
    fn dittosr_makes_two_like_fsr() {
        let r = runs("4x", "ditto", AMD);
        assert_eq!(r, Runs::Times { asked: 4, runs: 2, generator: Generator::Ditto });
        assert!(r.mvfg_makes_more());
        assert_eq!(runs("4x", "dittosr", NVIDIA), r);
    }

    #[test]
    fn dlss_is_the_cards_to_say_and_absent_off_nvidia() {
        assert_eq!(runs("4x", "", NVIDIA), Runs::ByCard { asked: 4 });
        assert_eq!(runs("4x", "dlss", NVIDIA), Runs::ByCard { asked: 4 });
        assert_eq!(runs("4x", "dlss", AMD), Runs::NoDlss { asked: 4 });
        assert_eq!(runs("4x", "dlss", AMD).shown(), Some(1));
        assert_eq!(runs("4x", "", NVIDIA).shown(), None);
        assert!(!runs("4x", "", NVIDIA).mvfg_makes_more());
        assert!(!runs("4x", "dlss", AMD).mvfg_makes_more());
        // No card known: nothing is claimed.
        assert_eq!(runs("4x", "", None), Runs::NoCard { asked: 4 });
        assert_eq!(runs("4x", "", None).shown(), None);
    }

    #[test]
    fn off_and_words_that_ask_nothing_are_off() {
        for word in ["", "off", "default", "0", "1x", "7x", "on"] {
            assert_eq!(runs(word, "fsr", AMD), Runs::Off, "{word:?}");
        }
        assert_eq!(Runs::Off.line(), None);
        assert_eq!(Runs::Off.short(), "Off");
        assert_eq!(Runs::Off.shown(), Some(1));
    }

    #[test]
    fn the_words_and_the_multipliers_go_both_ways() {
        for n in 2..=6 {
            assert_eq!(times(word(n)), n);
        }
        assert_eq!(word(0), "off");
        assert_eq!(word(1), "off");
        // Every multiplier the launcher offers is read.
        for (value, _) in crate::config::FRAME_GENERATIONS {
            let n = times(value);
            assert!(n == 0 || word(n) == *value, "{value}");
        }
        // Every generator the launcher offers is named.
        for (value, _) in crate::config::FRAME_GENERATORS.iter().filter(|c| !c.0.is_empty()) {
            assert!(named(value).is_some(), "{value}");
        }
        assert_eq!(named(""), None);
        assert_eq!(named("default"), None);
    }

    #[test]
    fn the_line_names_the_rate_a_sixty_cap_really_gives() {
        let line = runs("6x", "", AMD).line().unwrap();
        assert!(line.starts_with("6x is asked for, 2x runs: FSR makes one picture"), "{line}");
        assert!(line.contains("120 on screen, not 360"), "{line}");
        assert!(runs("3x", "mvfg", AMD).line().unwrap().contains("not been measured"));
    }

    #[test]
    fn aims_for_120_put_the_exact_ways_first() {
        let got = aims(120);
        assert_eq!(
            got,
            [
                Aim { cap: 120, times: 1, on_screen: 120 },
                Aim { cap: 60, times: 2, on_screen: 120 },
                Aim { cap: 40, times: 3, on_screen: 120 },
                Aim { cap: 30, times: 4, on_screen: 120 },
            ]
        );
        assert_eq!(got[0].words(), "120 cap, no frame generation = 120 on screen");
        assert_eq!(got[1].words(), "60 cap × 2x = 120 on screen");
        assert_eq!(got[2].words(), "40 cap × 3x with MVFG = 120 on screen");
        assert!(!got[1].needs_mvfg() && got[2].needs_mvfg());
    }

    #[test]
    fn the_way_that_keeps_frame_generation_changes_only_the_cap() {
        let to_165 = aims(165);
        assert_eq!(keeping(&to_165, 2), Some(Aim { cap: 80, times: 2, on_screen: 160 }));
        assert_eq!(keeping(&to_165, 4), Some(Aim { cap: 40, times: 4, on_screen: 160 }));
        // No frame generation, or none that fits: nothing to keep.
        assert_eq!(keeping(&to_165, 1), None);
        assert_eq!(keeping(&aims(60), 4), None);
    }

    #[test]
    fn aims_never_pass_the_target_and_use_only_caps_offered() {
        for target in [60, 75, 100, 120, 144, 165, 175, 240, 360] {
            let got = aims(target);
            assert!(!got.is_empty(), "{target}");
            for a in &got {
                assert!(a.on_screen <= target, "{target}: {a:?}");
                assert!(a.on_screen * 4 >= target * 3, "{target}: {a:?}");
                assert_eq!(a.on_screen, a.cap * a.times);
                assert!(CAPS.contains(&a.cap) && a.cap >= 30);
            }
        }
        // 144 Hz: the cap itself, then 140 by 70 x 2; 165 Hz: 160 by 80 x 2.
        assert_eq!(aims(144)[0], Aim { cap: 144, times: 1, on_screen: 144 });
        assert_eq!(aims(144)[1], Aim { cap: 70, times: 2, on_screen: 140 });
        assert_eq!(aims(165)[1], Aim { cap: 80, times: 2, on_screen: 160 });
        // A 60 Hz display: 60, or 30 doubled; nothing made of under 30.
        assert_eq!(aims(60), [Aim { cap: 60, times: 1, on_screen: 60 }, Aim { cap: 30, times: 2, on_screen: 60 }]);
        // Below the lowest cap there is nothing to offer.
        assert!(aims(20).is_empty());
    }

    #[test]
    fn the_caps_are_the_launchers() {
        let offered: Vec<u32> = crate::config::FRAME_RATES.iter().filter_map(|c| c.0.parse().ok()).collect();
        assert_eq!(offered, CAPS);
    }

    #[test]
    fn what_ran_is_kept_and_read_back_in_words() {
        assert_eq!(run_word(runs("6x", "", AMD)), "2x fsr");
        assert_eq!(run_words("2x fsr"), "2x (FSR)");
        assert_eq!(run_words(&run_word(runs("5x", "mvfg", AMD))), "5x (MVFG)");
        assert_eq!(run_words(&run_word(runs("4x", "ditto", AMD))), "2x (DittoSR)");
        assert_eq!(run_word(Runs::Off), "off");
        assert_eq!(run_words(&run_word(runs("4x", "", NVIDIA))), "what the card's DLSS makes");
        assert_eq!(run_words(&run_word(runs("4x", "dlss", AMD))), "none (DLSS needs NVIDIA)");
        assert_eq!(run_word(runs("4x", "", None)), NOT_KNOWN);
        assert_eq!(run_words(NOT_KNOWN), NOT_KNOWN);
    }

    #[test]
    fn the_targets_are_the_displays_and_120_under_a_faster_one() {
        assert_eq!(targets(Some(165)), [165, 120]);
        assert_eq!(targets(Some(120)), [120]);
        assert_eq!(targets(Some(60)), [60]);
        assert_eq!(targets(None), [120]);
        assert_eq!(targets(Some(0)), [120]);
    }

    #[test]
    fn frame_generation_past_the_display_is_said_and_a_fast_cap_alone_is_not() {
        let fsr2 = runs("2x", "", AMD);
        // 144 x 2 = 288 on a 165 Hz display.
        assert_eq!(past_display("144", fsr2, Some(165)), Some(165));
        assert_eq!(past_display("90", fsr2, Some(165)), Some(165));
        // 6x asked of FSR runs 2x: 60 x 2 = 120 fits.
        assert_eq!(past_display("60", runs("6x", "", AMD), Some(165)), None);
        assert_eq!(past_display("40", runs("4x", "mvfg", AMD), Some(165)), None);
        // On it, or a hair past a rate read low (143 for 143.9 Hz).
        assert_eq!(past_display("60", fsr2, Some(120)), None);
        assert_eq!(past_display("72", fsr2, Some(143)), None);
        // No frame generation: a cap past the display is less delay, not waste.
        assert_eq!(past_display("240", runs("off", "", AMD), Some(165)), None);
        // Not known: no cap, no display, the card's DLSS, a rate read wrong.
        assert_eq!(past_display("uncap", fsr2, Some(165)), None);
        assert_eq!(past_display("", fsr2, Some(165)), None);
        assert_eq!(past_display("144", fsr2, None), None);
        assert_eq!(past_display("144", fsr2, Some(0)), None);
        assert_eq!(past_display("144", runs("2x", "", NVIDIA), Some(165)), None);
    }

    #[test]
    fn no_cap_anywhere_runs_the_games_own_60() {
        assert_eq!(cap_at_start(""), "60");
        assert_eq!(cap_at_start("default"), "60");
        assert_eq!(cap_at_start("144"), "144");
        assert_eq!(cap_at_start("uncap"), "uncap");
        // 6x with MVFG and no cap: 360 a second on a 165 Hz screen.
        assert_eq!(past_display(cap_at_start(""), runs("6x", "mvfg", AMD), Some(165)), Some(165));
        // 2x on the game's 60: 120 fits.
        assert_eq!(past_display(cap_at_start(""), runs("2x", "", AMD), Some(165)), None);
    }
}
