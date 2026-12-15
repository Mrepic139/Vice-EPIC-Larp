//! "Test my PC": one button on the Runs page that prepares the shaders when
//! they need it, starts the game as Play does with "Where frame time goes"
//! on for that run alone, says what to do in the game (the built-in
//! benchmark), and when the game closes puts what that run left into one
//! plain-text report, `logs\vicelarp-test-YYYYMMDD-HHMMSS.txt`, with the
//! player's personal details taken out, to send as it is.
//!
//! Nothing runs while the game does: the report is put together after it
//! closes, from the files the run wrote, matched to it by time.
//!
//! * this file: the test's state, kept in `launcher.ini` (`pc_test`) so a
//!   test survives the launcher closing, and what the player is told.
//! * [`collect`]: the run's files found by time and read.
//! * [`report`]: the report's text.
//! * [`strip`]: personal details out.

pub mod collect;
pub mod report;
pub mod strip;

use crate::bench::Bench;
use crate::prep::{BEFORE_FIRST_RUN, Check, Outcome};

/// Where the test is.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum State {
    #[default]
    Idle,
    /// The button was pressed: Play waits for the shaders' check or prep.
    /// `prepared`: a prep ran meanwhile. Not kept: the prep ends with the
    /// launcher.
    Starting { prepared: bool },
    /// The test's game was started (and may have ended).
    Running(Running),
    /// The report is being put together.
    Collecting(Running),
    /// The report could not be written, and why: tried again on a click or
    /// at the next start.
    Unwritten(Running, String),
    Done(Done),
    /// The test stopped before its game ran, and why. Not kept.
    Stopped(String),
}

/// The test's run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Running {
    /// When Play started it, in seconds since 1970: the run's files are
    /// the ones written after.
    pub launched: u64,
    /// "Where frame time goes" as the player had it, put back after.
    pub card_times_before: bool,
    /// What the shaders were at the start, in words.
    pub shaders: String,
    /// GG Mod's key ("F9") and whether RB + D-pad Down opens it too.
    pub key: String,
    pub chord: bool,
    /// The in-game menus were on (`LARP_GG` not off): the benchmark is in
    /// GG Mod.
    pub menu: bool,
    /// The switches the run started with (`crate::runs::SWITCHES`).
    pub switches: Vec<(String, String)>,
    /// How it ended, once the launcher saw it end (none after a start that
    /// did not).
    pub end: Option<End>,
}

/// The end of the test's game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    /// When, in seconds since 1970.
    pub at: u64,
    pub code: Option<i32>,
    pub seconds: u64,
    /// The Stop button ended it.
    pub stopped: bool,
}

/// The test's result, for its card.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Done {
    /// The report's file name, in `logs\`.
    pub file: String,
    pub written: u64,
    /// The benchmark's figures (none: no benchmark ran).
    pub bench: Option<Headline>,
    /// The whole run's average, 99th percentile and 1% low.
    pub run: Option<(f64, f64, f64)>,
    /// The in-game menus were on.
    pub menu: bool,
}

/// A benchmark's figures as the card shows them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Headline {
    pub avg_fps: Option<f64>,
    /// The game's own frames a second, with frame generation on.
    pub game_fps: Option<f64>,
    pub low1_fps: Option<f64>,
    pub p99_ms: Option<f64>,
    pub longest_ms: Option<f64>,
    pub over_50ms: Option<u64>,
    pub frame_generation: bool,
}

impl Headline {
    pub fn of(b: &Bench) -> Headline {
        let fg = b.frame_generation_on() == Some(true);
        Headline {
            avg_fps: b.avg_fps,
            game_fps: b.game_fps.filter(|_| fg),
            low1_fps: b.low1_fps,
            p99_ms: b.p99_ms,
            longest_ms: b.longest_ms,
            over_50ms: b.over_50ms,
            frame_generation: fg,
        }
    }
}

/// A value as the line keeps it: on one line, without the line's own marks.
fn clean(value: &str) -> String {
    value
        .chars()
        .map(|c| if c == '|' { '/' } else { c })
        .filter(|c| !c.is_control())
        .take(400)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

/// `key=value` pairs, for the optional figures.
fn put<T: std::fmt::Display>(parts: &mut Vec<String>, key: &str, value: Option<T>) {
    if let Some(v) = value {
        parts.push(format!("{key}={v}"));
    }
}

/// A figure: finite and not negative.
fn figure(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

impl Running {
    fn parts(&self) -> Vec<String> {
        let mut parts = vec![
            format!("launched={}", self.launched),
            format!("card_times={}", flag(self.card_times_before)),
            format!("key={}", clean(&self.key)),
            format!("chord={}", flag(self.chord)),
            format!("menu={}", flag(self.menu)),
            format!("shaders={}", clean(&self.shaders)),
        ];
        if let Some(end) = self.end {
            parts.push(format!("ended={}", end.at));
            put(&mut parts, "code", end.code);
            parts.push(format!("secs={}", end.seconds));
            parts.push(format!("stopped={}", flag(end.stopped)));
        }
        for (key, value) in &self.switches {
            parts.push(format!("sw.{}={}", clean(key), clean(value)));
        }
        parts
    }
}

impl State {
    /// What `launcher.ini` keeps of it (`pc_test`): empty when nothing is
    /// to be kept. A report being put together, or one that could not be
    /// written, is kept as its run: the next start puts it together again.
    pub fn to_line(&self) -> String {
        match self {
            State::Running(r) | State::Collecting(r) | State::Unwritten(r, _) => {
                let mut parts = vec!["running".to_owned()];
                parts.extend(r.parts());
                parts.join("|")
            }
            State::Done(d) => {
                let mut parts = vec![
                    "done".to_owned(),
                    format!("file={}", clean(&d.file)),
                    format!("written={}", d.written),
                    format!("menu={}", flag(d.menu)),
                ];
                if let Some(h) = &d.bench {
                    parts.push(format!("fg={}", flag(h.frame_generation)));
                    put(&mut parts, "avg", h.avg_fps);
                    put(&mut parts, "game", h.game_fps);
                    put(&mut parts, "low", h.low1_fps);
                    put(&mut parts, "p99", h.p99_ms);
                    put(&mut parts, "longest", h.longest_ms);
                    put(&mut parts, "over", h.over_50ms);
                }
                if let Some((avg, p99, low)) = d.run {
                    parts.push(format!("run_avg={avg}"));
                    parts.push(format!("run_p99={p99}"));
                    parts.push(format!("run_low={low}"));
                }
                parts.join("|")
            }
            State::Idle | State::Starting { .. } | State::Stopped(_) => String::new(),
        }
    }

    /// The state a kept line stands for; anything it cannot read (an
    /// edited or cut line, another version's) is no test.
    pub fn parse(line: &str) -> State {
        let mut parts = line.trim().split('|');
        let kind = parts.next().unwrap_or("").trim();
        let pairs: Vec<(&str, &str)> = parts
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let get = |key: &str| pairs.iter().rev().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let on = |key: &str| get(key) == Some("1");
        match kind {
            "running" => {
                let Some(launched) = get("launched").and_then(|v| v.parse::<u64>().ok()).filter(|&t| t > 0) else {
                    return State::Idle;
                };
                let end = get("ended").and_then(|v| v.parse::<u64>().ok()).map(|at| End {
                    at,
                    code: get("code").and_then(|v| v.parse().ok()),
                    seconds: get("secs").and_then(|v| v.parse().ok()).unwrap_or(0),
                    stopped: on("stopped"),
                });
                let mut switches: Vec<(String, String)> = Vec::new();
                for (k, v) in &pairs {
                    if let Some(key) = k.strip_prefix("sw.")
                        && !key.is_empty()
                        && !switches.iter().any(|(s, _)| s == key)
                    {
                        switches.push((key.to_owned(), (*v).to_owned()));
                    }
                }
                State::Running(Running {
                    launched,
                    card_times_before: on("card_times"),
                    shaders: get("shaders").unwrap_or("").to_owned(),
                    key: get("key").filter(|k| !k.is_empty()).unwrap_or("F9").to_owned(),
                    chord: get("chord") != Some("0"),
                    menu: get("menu") != Some("0"),
                    switches,
                    end,
                })
            }
            "done" => {
                let Some(file) = get("file").filter(|f| is_report_name(f)) else {
                    return State::Idle;
                };
                let number = |key: &str| get(key).and_then(figure);
                let bench = [number("avg"), number("low"), number("p99"), number("longest")]
                    .iter()
                    .any(Option::is_some)
                    .then(|| Headline {
                        avg_fps: number("avg"),
                        game_fps: number("game"),
                        low1_fps: number("low"),
                        p99_ms: number("p99"),
                        longest_ms: number("longest"),
                        over_50ms: get("over").and_then(|v| v.parse().ok()),
                        frame_generation: on("fg"),
                    });
                let run = match (number("run_avg"), number("run_p99"), number("run_low")) {
                    (Some(a), Some(p), Some(l)) => Some((a, p, l)),
                    _ => None,
                };
                State::Done(Done {
                    file: file.to_owned(),
                    written: get("written").and_then(|v| v.parse().ok()).unwrap_or(0),
                    bench,
                    run,
                    menu: get("menu") != Some("0"),
                })
            }
            _ => State::Idle,
        }
    }

    /// The test's run while its game runs or its report is put together.
    pub fn running(&self) -> Option<&Running> {
        match self {
            State::Running(r) | State::Collecting(r) | State::Unwritten(r, _) => Some(r),
            _ => None,
        }
    }

    /// Whether the button can start a test now (none is going).
    pub fn can_start(&self) -> bool {
        matches!(self, State::Idle | State::Done(_) | State::Stopped(_))
    }
}

/// What a launcher starting does with the test `launcher.ini` kept.
#[derive(Clone, Debug, PartialEq)]
pub enum AtStart {
    /// Nothing to finish: the state as it was kept (idle for none).
    Keep(State),
    /// The test's game still runs: the test waits for it to close.
    Wait(Running),
    /// The test's game has closed: its report is put together now.
    Collect(Running),
}

/// What to do with the test kept in `line` as the launcher starts, and
/// what "Where frame time goes" goes back to (a launcher closed while the
/// test's game ran kept it on for that run). `game_live`: whether the game
/// still runs, asked only for a test whose game had not ended.
pub fn at_start(line: &str, game_live: impl FnOnce() -> bool) -> (AtStart, Option<bool>) {
    match State::parse(line) {
        State::Running(r) if r.end.is_none() => {
            let before = Some(r.card_times_before);
            if game_live() { (AtStart::Wait(r), before) } else { (AtStart::Collect(r), before) }
        }
        State::Running(r) => (AtStart::Collect(r), None),
        other => (AtStart::Keep(other), None),
    }
}

/// The report's file name for a test written at `unix_secs`.
pub fn report_name(unix_secs: u64) -> String {
    format!("vicelarp-test-{}.txt", crate::config::stamp(unix_secs))
}

/// Whether `name` is a report's file name (and nothing with a folder in it).
pub fn is_report_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("vicelarp-test-")
        && lower.ends_with(".txt")
        && !name.contains(['/', '\\', ':'])
        && !name.contains("..")
}

/// GG Mod's key and whether the controller's RB + D-pad Down opens it, as
/// the menu's own file (`menu_style.ini`) keeps them: `ggmod_key` (`f9`,
/// `delete`, `f1`; F9 when not set) and `ggmod_chord` (on unless `off`).
pub fn gg_key(values: &std::collections::BTreeMap<String, String>) -> (String, bool) {
    let key = match values.get("ggmod_key").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("delete") => "Delete",
        Some("f1") => "F1",
        _ => "F9",
    };
    let chord = values
        .get("ggmod_chord")
        .is_none_or(|v| !v.trim().eq_ignore_ascii_case("off"));
    (key.to_owned(), chord)
}

/// The in-game steps, in order: GG Mod's `key`, with the controller's
/// chord when it is on.
pub fn steps(key: &str, chord: bool) -> [String; 4] {
    let open = if chord {
        format!("Press {key} (RB + D-pad Down on a controller) to open GG Mod")
    } else {
        format!("Press {key} to open GG Mod")
    };
    [
        "Get to free roam: past the menus and any cutscene, on the street.".to_owned(),
        format!("{open}, go to Benchmark and choose Run benchmark (60 s, you drive)."),
        "Drive until it says Benchmark saved (about a minute).".to_owned(),
        "Close the game. The report is put together then.".to_owned(),
    ]
}

/// Why the benchmark cannot run when the in-game menus are off.
pub const MENU_OFF: &str = "Mod Menu (GG Engine) is off on the Play page, and GG Mod, where the benchmark is, \
                            is off with it. The test still runs and its report has everything else; turn the \
                            menu on first for the benchmark.";

/// [`MENU_OFF`] in Glass, where the switch is under Your mods on the Mods page.
pub const MENU_OFF_GLASS: &str = "Mod Menu (GG Engine) is off (Mods page, Your mods), and GG Mod, where the \
                                  benchmark is, is off with it. The test still runs and its report has everything \
                                  else; turn the menu on first for the benchmark.";

/// [`MENU_OFF`] for the look the launcher has (`glass`: Glass).
pub fn menu_off(glass: bool) -> &'static str {
    if glass { MENU_OFF_GLASS } else { MENU_OFF }
}

/// What the shaders were when the test's game started, in words. `ran`:
/// the prep that ran for the test, if one did; `check`: what the check
/// last said; `held_back`: why Play does not prepare this build and driver
/// again (its last prep did not finish), if so.
pub fn shaders_words(ran: Option<&Outcome>, check: Option<&Check>, held_back: Option<&str>) -> String {
    if let Some(outcome) = ran {
        return match (outcome, outcome.not_ready()) {
            (Outcome::Done { .. }, None) => {
                "Prepared just before the test: every pipeline was built before play, as a warm-up run would have \
                 done."
                    .to_owned()
            }
            (Outcome::Done { .. }, Some(why)) if why == BEFORE_FIRST_RUN => {
                "Translations prepared just before the test; this first start made the pipelines as the game asked."
                    .to_owned()
            }
            (Outcome::Done { .. }, Some(why)) => format!(
                "Prepared just before the test, not all ({why}); the game made the rest as it asked."
            ),
            (Outcome::Cancelled, _) => {
                "Preparing was stopped before the test; the game made the rest as it asked, which can stutter."
                    .to_owned()
            }
            (Outcome::Failed(e), _) => format!(
                "Preparing failed before the test ({e}); the game made what it needed as it asked, which can stutter."
            ),
        };
    }
    match check {
        Some(Check::Known { need, .. }) if !need.wanted() => "Already prepared for this build and driver.".to_owned(),
        Some(Check::Known { need, .. }) => match held_back {
            Some(why) => {
                let why = if why.is_empty() { String::new() } else { format!(" ({why})") };
                format!(
                    "{}: the last prep for this build and driver did not finish{why}, so the test did not prepare \
                     again; the game made what it needed as it asked.",
                    need.text()
                )
            }
            None => format!(
                "{}: the test started without preparing; the game made what it needed as it asked, which can stutter.",
                need.text()
            ),
        },
        Some(Check::Failed(e)) => format!("Not known: the check of this PC's card and driver failed ({e})."),
        Some(Check::Unknown | Check::Checking) | None => "Not checked.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prep::protocol::{Identity, Need};

    fn running() -> Running {
        Running {
            launched: 1_796_774_399,
            card_times_before: false,
            shaders: "Prepared just before the test | all of it".into(),
            key: "Delete".into(),
            chord: false,
            menu: true,
            switches: vec![("frame_rate".into(), "120".into()), ("upscaler_scale".into(), "ultra performance".into())],
            end: None,
        }
    }

    #[test]
    fn a_running_test_survives_its_line() {
        let mut r = running();
        let back = State::parse(&State::Running(r.clone()).to_line());
        // The line's own mark is not kept inside a value.
        r.shaders = "Prepared just before the test / all of it".into();
        assert_eq!(back, State::Running(r.clone()));
        r.end = Some(End { at: 1_796_775_299, code: Some(0), seconds: 900, stopped: false });
        r.card_times_before = true;
        assert_eq!(State::parse(&State::Running(r.clone()).to_line()), State::Running(r.clone()));
        r.end = Some(End { at: 1_796_775_299, code: None, seconds: 12, stopped: true });
        assert_eq!(State::parse(&State::Running(r.clone()).to_line()), State::Running(r.clone()));
    }

    #[test]
    fn a_report_being_written_is_kept_as_its_run() {
        let r = running();
        let line = State::Running(r.clone()).to_line();
        assert_eq!(State::Collecting(r.clone()).to_line(), line);
        assert_eq!(State::Unwritten(r, "disk full".into()).to_line(), line);
    }

    #[test]
    fn a_done_test_survives_its_line() {
        let done = Done {
            file: "vicelarp-test-20261211-203112.txt".into(),
            written: 1_796_775_400,
            bench: Some(Headline {
                avg_fps: Some(142.6),
                game_fps: Some(71.3),
                low1_fps: Some(98.4),
                p99_ms: Some(11.42),
                longest_ms: Some(38.7),
                over_50ms: Some(0),
                frame_generation: true,
            }),
            run: Some((118.2, 14.8, 76.3)),
            menu: true,
        };
        assert_eq!(State::parse(&State::Done(done.clone()).to_line()), State::Done(done.clone()));
        let none = Done { bench: None, run: None, menu: false, ..done };
        assert_eq!(State::parse(&State::Done(none.clone()).to_line()), State::Done(none));
    }

    #[test]
    fn what_is_not_kept_writes_nothing() {
        for s in [State::Idle, State::Starting { prepared: true }, State::Stopped("x".into())] {
            assert_eq!(s.to_line(), "", "{s:?}");
        }
    }

    #[test]
    fn a_line_that_cannot_be_read_is_no_test() {
        for line in [
            "",
            "running",
            "running|launched=0",
            "running|launched=soon",
            "done",
            "done|file=../../evil.txt",
            "done|file=C:\\x\\vicelarp-test-1.txt",
            "done|file=notes.txt",
            "finished|file=vicelarp-test-20261211-203112.txt",
            "\u{feff}garbage|||==",
        ] {
            assert_eq!(State::parse(line), State::Idle, "{line}");
        }
        // Odd values fall back, the test stays.
        let odd = State::parse("running|launched=1796774399|key=|chord=x|card_times=maybe|ended=never|sw.=1");
        let State::Running(r) = odd else { panic!("{odd:?}") };
        assert_eq!((r.key.as_str(), r.chord, r.card_times_before, r.end), ("F9", true, false, None));
        assert!(r.switches.is_empty());
        let odd = State::parse("done|file=vicelarp-test-1.txt|avg=-3|p99=NaN|over=many");
        assert_eq!(
            odd,
            State::Done(Done { file: "vicelarp-test-1.txt".into(), menu: true, ..Done::default() })
        );
    }

    #[test]
    fn a_kept_test_is_finished_or_waited_for_at_start() {
        let mut r = Running { shaders: "Already prepared for this build and driver.".into(), ..running() };
        r.card_times_before = true;
        let line = State::Running(r.clone()).to_line();
        // The game still runs: wait, the switch back as the player had it.
        assert_eq!(at_start(&line, || true), (AtStart::Wait(r.clone()), Some(true)));
        // It has closed since: the report now, the switch back too.
        assert_eq!(at_start(&line, || false), (AtStart::Collect(r.clone()), Some(true)));
        // Its end was seen (the report was being written): the switch was
        // put back then, and whether the game runs is not asked.
        r.end = Some(End { at: 1_796_775_299, code: Some(0), seconds: 900, stopped: false });
        let line = State::Running(r.clone()).to_line();
        assert_eq!(at_start(&line, || panic!("not asked")), (AtStart::Collect(r), None));
        // A finished test and no test are as they were.
        let done = State::Done(Done { file: "vicelarp-test-1.txt".into(), menu: true, ..Done::default() });
        assert_eq!(at_start(&done.to_line(), || panic!("not asked")), (AtStart::Keep(done), None));
        assert_eq!(at_start("", || panic!("not asked")), (AtStart::Keep(State::Idle), None));
        assert_eq!(at_start("running|launched=soon", || panic!("not asked")), (AtStart::Keep(State::Idle), None));
    }

    #[test]
    fn report_names_carry_the_time() {
        assert_eq!(report_name(1_796_774_399), "vicelarp-test-20261208-235959.txt");
        assert!(is_report_name(&report_name(0)));
    }

    #[test]
    fn gg_mods_key_is_read_from_the_menus_file() {
        let values = |pairs: &[(&str, &str)]| {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
        };
        assert_eq!(gg_key(&values(&[])), ("F9".to_owned(), true));
        assert_eq!(gg_key(&values(&[("ggmod_key", "delete"), ("ggmod_chord", "off")])), ("Delete".to_owned(), false));
        assert_eq!(gg_key(&values(&[("ggmod_key", "F1"), ("ggmod_chord", "on")])), ("F1".to_owned(), true));
        assert_eq!(gg_key(&values(&[("ggmod_key", "f13")])), ("F9".to_owned(), true));
    }

    #[test]
    fn the_steps_name_the_key_and_the_menus_words() {
        let s = steps("F9", true);
        assert!(s[1].starts_with("Press F9 (RB + D-pad Down on a controller) to open GG Mod"), "{}", s[1]);
        assert!(s[1].contains("Benchmark") && s[1].contains("Run benchmark (60 s, you drive)"));
        assert!(s[2].contains("Benchmark saved"));
        assert!(s[3].starts_with("Close the game"));
        assert!(steps("Delete", false)[1].starts_with("Press Delete to open GG Mod,"));
    }

    fn known(need: Need) -> Check {
        Check::Known {
            identity: Identity::default(),
            need,
            stamp: None,
        }
    }

    #[test]
    fn the_menu_note_says_where_the_switch_is_in_each_look() {
        assert_eq!(menu_off(false), MENU_OFF);
        assert!(menu_off(false).contains("Play page"));
        assert!(menu_off(true).contains("Mods page") && !menu_off(true).contains("Play page"));
    }

    #[test]
    fn the_shaders_are_said_as_they_were() {
        let done = Outcome::Done { summary: vec![("stamped".into(), "1".into())], left: Vec::new() };
        assert!(shaders_words(Some(&done), None, None).starts_with("Prepared just before the test"));
        let first = Outcome::Done {
            summary: vec![("stamped".into(), "0".into()), ("listed".into(), "0".into())],
            left: Vec::new(),
        };
        assert!(shaders_words(Some(&first), None, None).starts_with("Translations prepared"));
        assert!(shaders_words(Some(&Outcome::Cancelled), None, None).starts_with("Preparing was stopped"));
        assert!(shaders_words(Some(&Outcome::Failed("no device".into())), None, None).contains("(no device)"));
        assert_eq!(shaders_words(None, Some(&known(Need::Ready)), None), "Already prepared for this build and driver.");
        let held = shaders_words(None, Some(&known(Need::Never)), Some("driver crashed"));
        assert!(held.starts_with("Never prepared: the last prep") && held.contains("(driver crashed)"), "{held}");
        assert!(shaders_words(None, Some(&known(Need::Never)), None).contains("without preparing"));
        assert!(shaders_words(None, Some(&Check::Failed("timeout".into())), None).contains("(timeout)"));
        assert_eq!(shaders_words(None, None, None), "Not checked.");
    }
}
