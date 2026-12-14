//! The welcome as the window opens: what it says, and when each part of it
//! moves. The mark draws itself (the ring closes, the sun rises behind the
//! skyline, the grid runs out, the V's two arms are drawn), the name sets in
//! letter by letter, then "Welcome back" and a few lines of what the
//! launcher knows, and all of it resolves into the window: the mark travels
//! to its place in the bar at the top. Plain functions here; the window's
//! side is `ui::welcome`. Nothing is said that the launcher does not know:
//! a line without its fact is left out.

use crate::fmt;
use crate::motion;

/// What the shaders are, as far as the launcher can tell without asking
/// larp (it is only asked on the Play page, or by Play).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shaders {
    /// Not checked this start.
    #[default]
    Unknown,
    Ready,
    NeedsPreparing,
}

/// What the launcher knows as it opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// No `launcher.ini` before this start.
    pub first_start: bool,
    /// Now, and when the game last closed (seconds since 1970; 0: never).
    pub now: u64,
    pub last_played: u64,
    pub play_seconds: u64,
    pub sessions: u32,
    /// The card's name without its maker's, its memory and the display.
    pub card: Option<String>,
    pub vram_gb: u64,
    pub refresh_hz: Option<u32>,
    /// The card's driver package (`gpu::driver`) and this build's commit.
    pub driver: Option<u64>,
    pub build: Option<String>,
    /// What the last start saw of those two ([`seen`]).
    pub seen: String,
    /// The last kept run's average and 1% low, in frames a second.
    pub last_run: Option<(f64, f64)>,
    /// The game's exe is where the settings say.
    pub game_found: bool,
    /// Titles with saves in the data folder (none: not looked yet).
    pub saves: Option<usize>,
    pub shaders: Shaders,
}

/// How a line is marked: plainly, as good news, or as worth a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Look,
}

/// A line of the welcome: its label, in capitals at the left, and what it
/// says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub text: String,
    pub tone: Tone,
}

fn line(label: &'static str, text: impl Into<String>, tone: Tone) -> Line {
    Line {
        label,
        text: text.into(),
        tone,
    }
}

/// A driver package's version as Windows writes it: `32.0.21001.9005`.
pub fn driver_words(version: u64) -> String {
    format!(
        "{}.{}.{}.{}",
        version >> 48,
        (version >> 32) & 0xffff,
        (version >> 16) & 0xffff,
        version & 0xffff
    )
}

/// What a start saw, kept in `launcher.ini` (`welcome_seen`) for the next
/// one: the driver and the build, `-` for what is not known.
pub fn seen(driver: Option<u64>, build: Option<&str>) -> String {
    let driver = driver.map_or_else(|| "-".to_owned(), |d| format!("{d:016x}"));
    let build = build.map(str::trim).filter(|b| !b.is_empty() && !b.contains(' ')).unwrap_or("-");
    format!("driver={driver} build={build}")
}

fn seen_value<'a>(seen: &'a str, key: &str) -> Option<&'a str> {
    seen.split_whitespace()
        .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
        .filter(|v| !v.is_empty() && *v != "-")
}

/// What is new since the start that kept `before`: the driver, the build.
/// Only what both starts knew counts: a value missing on either side is
/// not a change.
pub fn new_since(before: &str, driver: Option<u64>, build: Option<&str>) -> (bool, bool) {
    let now = seen(driver, build);
    let changed = |key: &str| match (seen_value(before, key), seen_value(&now, key)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    (changed("driver"), changed("build"))
}

/// The words over the lines.
pub fn title(facts: &Facts) -> &'static str {
    if facts.first_start { "Welcome" } else { "Welcome back" }
}

fn card_line(f: &Facts, with_driver: bool) -> Option<Line> {
    let name = f.card.as_ref()?;
    let mut words = vec![name.clone()];
    if f.vram_gb > 0 {
        words.push(format!("{} GB", f.vram_gb));
    }
    if let Some(hz) = f.refresh_hz {
        words.push(format!("{hz} Hz"));
    }
    if with_driver && let Some(d) = f.driver {
        words.push(format!("driver {}", driver_words(d)));
    }
    Some(line("Card", words.join("  ·  "), Tone::Plain))
}

fn saves_line(f: &Facts) -> Option<Line> {
    Some(match f.saves? {
        0 if f.first_start => line("Saves", "None here yet: ViceLarp looks for yours on every drive", Tone::Plain),
        0 => line("Saves", "None in this folder", Tone::Look),
        _ => line("Saves", "Found, and backed up before each start", Tone::Good),
    })
}

/// The lines under the title, in the order they arrive. A first start says
/// what the launcher found; later ones what happened since.
pub fn lines(f: &Facts) -> Vec<Line> {
    let mut out = Vec::new();
    if f.first_start {
        out.extend(card_line(f, false));
        if let Some(d) = f.driver {
            out.push(line("Driver", driver_words(d), Tone::Plain));
        }
        out.push(if f.game_found {
            line("Game", "Found", Tone::Good)
        } else {
            line("Game", "Looking for it on your drives", Tone::Plain)
        });
        out.extend(saves_line(f));
        return out;
    }
    if f.last_played > 0 {
        let sessions = if f.sessions == 1 { "session" } else { "sessions" };
        out.push(line(
            "Last played",
            format!(
                "{}  ·  {} over {} {sessions}",
                fmt::ago(f.last_played, f.now),
                fmt::play_time(f.play_seconds),
                fmt::count(u64::from(f.sessions)),
            ),
            Tone::Plain,
        ));
    } else {
        out.push(line("Last played", "Not played from here yet", Tone::Plain));
    }
    out.extend(card_line(f, true));
    match new_since(&f.seen, f.driver, f.build.as_deref()) {
        (true, true) => out.push(line("New", "ViceLarp and the graphics driver, since last time", Tone::Look)),
        (true, false) => out.push(line("New", "The graphics driver, since last time", Tone::Look)),
        (false, true) => out.push(line("New", "ViceLarp was updated since last time", Tone::Look)),
        (false, false) => {}
    }
    if let Some((average, low)) = f.last_run
        && average.is_finite()
        && low.is_finite()
        && average > 0.0
    {
        out.push(line("Last run", format!("{average:.1} fps average  ·  1% low {low:.1} fps"), Tone::Plain));
    }
    out.extend(saves_line(f));
    match f.shaders {
        Shaders::Ready => out.push(line("Shaders", "Ready", Tone::Good)),
        Shaders::NeedsPreparing => out.push(line("Shaders", "Need preparing (Play page)", Tone::Look)),
        Shaders::Unknown => {}
    }
    out
}

// ------------------------------------------------------------- timeline ---

/// How much bigger than in the bar the mark and the name are while the
/// welcome shows.
pub const SCALE: f32 = 4.0;
/// The letters of the name.
pub const LETTERS: usize = 8;

/// When the name's first letter sets in, and how long after one the next.
const LETTER_AT: f32 = 0.50;
const LETTER_GAP: f32 = 0.045;
/// When the title comes, the first line, and how long after one the next.
const TITLE_AT: f32 = 0.62;
const LINE_AT: f32 = 0.74;
const LINE_GAP: f32 = 0.06;
/// How long everything stands once the last line is in.
const HOLD: f32 = 0.28;
/// The mark's travel to the bar.
const TRAVEL: f32 = 0.44;
/// With motion reduced: how long the still stands, and its fade.
const STILL: f32 = 1.3;
const STILL_FADE: f32 = 0.22;
/// A click or a key: everything fades in this.
pub const SKIP_FADE: f32 = 0.12;

/// 0 to 1 between `from` and `to` seconds, along `ease`.
fn span(t: f32, from: f32, to: f32, ease: fn(f32) -> f32) -> f32 {
    ease(motion::progress(t - from, to - from))
}

/// The welcome's clock: how many lines it shows, and whether motion is
/// reduced (then it is a still that fades).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub lines: usize,
    pub reduced: bool,
}

/// Every part of the welcome at one moment, 0 (not yet) to 1 (in place).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The mark: its tile, the ring closing, the sun rising, the skyline,
    /// the grid, the palms, and the V's white arm and neon arm drawn.
    pub tile: f32,
    pub ring: f32,
    pub sun: f32,
    pub skyline: f32,
    pub grid: f32,
    pub palms: f32,
    pub white: f32,
    pub neon: f32,
    /// The title, and the hairline under it.
    pub title: f32,
    pub rule: f32,
    /// The mark and the name on their way to the bar: 0 big, 1 in place.
    pub travel: f32,
    /// How solid the page behind is covered, the lines are, and the big
    /// mark and name are.
    pub veil: f32,
    pub text: f32,
    pub lockup: f32,
}

impl Timeline {
    /// When the last line is in place.
    fn settled(&self) -> f32 {
        let last = self.lines.saturating_sub(1) as f32;
        (LINE_AT + last * LINE_GAP + motion::MOVE).max(LETTER_AT + (LETTERS - 1) as f32 * LETTER_GAP + motion::MOVE)
    }

    /// When the mark starts for the bar and the page starts to come in.
    pub fn resolve_at(&self) -> f32 {
        if self.reduced { STILL } else { self.settled() + HOLD }
    }

    /// When it is over: nothing is drawn from here on.
    pub fn total(&self) -> f32 {
        self.resolve_at() + if self.reduced { STILL_FADE } else { TRAVEL }
    }

    /// How far the name's `i`th letter has set in at `t`.
    pub fn letter(&self, t: f32, i: usize) -> f32 {
        if self.reduced {
            return 1.0;
        }
        let at = LETTER_AT + i.min(LETTERS) as f32 * LETTER_GAP;
        span(t, at, at + motion::MOVE, motion::ease_out)
    }

    /// How far the `i`th line has come in at `t`.
    pub fn line(&self, t: f32, i: usize) -> f32 {
        if self.reduced {
            return 1.0;
        }
        let at = LINE_AT + i as f32 * LINE_GAP;
        span(t, at, at + motion::MOVE, motion::ease_out)
    }

    pub fn at(&self, t: f32) -> Frame {
        let resolve = self.resolve_at();
        if self.reduced {
            // A still, then a plain fade: nothing travels.
            let fade = 1.0 - motion::progress(t - resolve, STILL_FADE);
            return Frame {
                tile: 1.0,
                ring: 1.0,
                sun: 1.0,
                skyline: 1.0,
                grid: 1.0,
                palms: 1.0,
                white: 1.0,
                neon: 1.0,
                title: 1.0,
                rule: 1.0,
                travel: 0.0,
                veil: fade,
                text: fade,
                lockup: fade,
            };
        }
        let leaving = motion::progress(t - resolve, TRAVEL);
        Frame {
            tile: span(t, 0.0, 0.18, motion::ease_out),
            ring: span(t, 0.0, 0.55, motion::ease_in_out),
            sun: span(t, 0.12, 0.72, motion::ease_out),
            skyline: span(t, 0.26, 0.72, motion::ease_out),
            grid: span(t, 0.34, 0.84, motion::ease_out),
            palms: span(t, 0.56, 0.90, motion::ease_out),
            white: span(t, 0.28, 0.62, motion::ease_in_out),
            neon: span(t, 0.56, 0.90, motion::ease_in_out),
            title: span(t, TITLE_AT, TITLE_AT + motion::MOVE, motion::ease_out),
            rule: span(t, TITLE_AT + 0.06, TITLE_AT + 0.06 + motion::SLOW, motion::ease_out),
            travel: motion::ease_in_out(leaving),
            // The page shows through from the travel's first third on.
            veil: 1.0 - span(t, resolve + TRAVEL * 0.15, resolve + TRAVEL * 0.85, motion::ease_in_out),
            // The lines leave first.
            text: 1.0 - span(t, resolve, resolve + TRAVEL * 0.45, motion::ease_out),
            lockup: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back() -> Facts {
        Facts {
            first_start: false,
            now: 1_797_000_000,
            last_played: 1_797_000_000 - 7_300,
            play_seconds: 45_780,
            sessions: 23,
            card: Some("Radeon RX 9070 XT".into()),
            vram_gb: 16,
            refresh_hz: Some(165),
            driver: Some(0x0020_0000_5209_232d),
            build: Some("abc123".into()),
            seen: seen(Some(0x0020_0000_5209_232d), Some("abc123")),
            last_run: Some((104.23, 71.31)),
            game_found: true,
            saves: Some(1),
            shaders: Shaders::Ready,
        }
    }

    fn texts(lines: &[Line]) -> Vec<(&'static str, &str)> {
        lines.iter().map(|l| (l.label, l.text.as_str())).collect()
    }

    #[test]
    fn welcome_back_says_what_the_launcher_knows_in_order() {
        let f = back();
        assert_eq!(title(&f), "Welcome back");
        assert_eq!(
            texts(&lines(&f)),
            vec![
                ("Last played", "2 h ago  ·  12 h 43 min over 23 sessions"),
                ("Card", "Radeon RX 9070 XT  ·  16 GB  ·  165 Hz  ·  driver 32.0.21001.9005"),
                ("Last run", "104.2 fps average  ·  1% low 71.3 fps"),
                ("Saves", "Found, and backed up before each start"),
                ("Shaders", "Ready"),
            ]
        );
    }

    #[test]
    fn no_figure_is_made_up_and_a_line_without_its_fact_is_left_out() {
        let f = Facts {
            last_run: None,
            saves: None,
            shaders: Shaders::Unknown,
            driver: None,
            card: None,
            ..back()
        };
        let got = lines(&f);
        assert_eq!(texts(&got), vec![("Last played", "2 h ago  ·  12 h 43 min over 23 sessions")]);
        // No run kept: no digit followed by "fps" anywhere.
        assert!(got.iter().all(|l| !l.text.contains("fps")));
        // A report that is not a number is not shown either.
        let odd = Facts { last_run: Some((f64::NAN, 10.0)), ..back() };
        assert!(lines(&odd).iter().all(|l| l.label != "Last run"));
        let zero = Facts { last_run: Some((0.0, 0.0)), ..back() };
        assert!(lines(&zero).iter().all(|l| l.label != "Last run"));
        // Never played from here.
        let never = Facts { last_played: 0, sessions: 0, play_seconds: 0, ..back() };
        assert_eq!(lines(&never)[0].text, "Not played from here yet");
        let one = Facts { sessions: 1, ..back() };
        assert!(lines(&one)[0].text.ends_with("over 1 session"), "{}", lines(&one)[0].text);
    }

    #[test]
    fn a_new_driver_or_build_since_last_time_is_said_once_both_are_known() {
        let line_of = |f: &Facts| lines(f).into_iter().find(|l| l.label == "New").map(|l| l.text);
        assert_eq!(line_of(&back()), None);
        let driver = Facts { seen: seen(Some(0x0020_0000_5209_0001), Some("abc123")), ..back() };
        assert_eq!(line_of(&driver).as_deref(), Some("The graphics driver, since last time"));
        let build = Facts { seen: seen(Some(0x0020_0000_5209_232d), Some("old")), ..back() };
        assert_eq!(line_of(&build).as_deref(), Some("ViceLarp was updated since last time"));
        let both = Facts { seen: seen(Some(1), Some("old")), ..back() };
        assert_eq!(line_of(&both).as_deref(), Some("ViceLarp and the graphics driver, since last time"));
        // Nothing kept yet (the first start with this switch), or a side
        // that does not know: not a change.
        for before in ["", "driver=- build=-", "nonsense", "driver= build="] {
            assert_eq!(line_of(&Facts { seen: before.into(), ..back() }), None, "{before:?}");
        }
        let unknown_now = Facts { driver: None, build: None, seen: seen(Some(1), Some("old")), ..back() };
        assert_eq!(line_of(&unknown_now), None);
        assert_eq!(new_since("driver=0000000000000001 build=a", Some(2), Some("a")), (true, false));
    }

    #[test]
    fn what_was_seen_is_one_line_without_spaces_in_its_values() {
        assert_eq!(seen(Some(0x20_0000_1234_0010), Some("abc")), "driver=0020000012340010 build=abc");
        assert_eq!(seen(None, None), "driver=- build=-");
        assert_eq!(seen(None, Some("  ")), "driver=- build=-");
        assert_eq!(seen(None, Some("two words")), "driver=- build=-");
        assert_eq!(driver_words(0x0020_0000_5209_232d), "32.0.21001.9005");
        assert_eq!(driver_words(0), "0.0.0.0");
    }

    #[test]
    fn a_first_start_says_welcome_and_what_it_found() {
        let f = Facts {
            first_start: true,
            last_played: 0,
            sessions: 0,
            play_seconds: 0,
            game_found: false,
            saves: Some(0),
            seen: String::new(),
            ..back()
        };
        assert_eq!(title(&f), "Welcome");
        assert_eq!(
            texts(&lines(&f)),
            vec![
                ("Card", "Radeon RX 9070 XT  ·  16 GB  ·  165 Hz"),
                ("Driver", "32.0.21001.9005"),
                ("Game", "Looking for it on your drives"),
                ("Saves", "None here yet: ViceLarp looks for yours on every drive"),
            ]
        );
        let found = Facts { game_found: true, saves: Some(2), ..f };
        let got = lines(&found);
        assert_eq!(got[2], line("Game", "Found", Tone::Good));
        assert_eq!(got[3].tone, Tone::Good);
        // Nothing of a last time on a first start.
        assert!(got.iter().all(|l| !matches!(l.label, "Last played" | "Last run" | "New" | "Shaders")));
    }

    #[test]
    fn shaders_and_saves_are_marked_by_what_they_need() {
        let needs = Facts { shaders: Shaders::NeedsPreparing, saves: Some(0), ..back() };
        let got = lines(&needs);
        let of = |label: &str| got.iter().find(|l| l.label == label).cloned();
        assert_eq!(of("Shaders"), Some(line("Shaders", "Need preparing (Play page)", Tone::Look)));
        assert_eq!(of("Saves"), Some(line("Saves", "None in this folder", Tone::Look)));
    }

    #[test]
    fn the_welcome_is_short_and_everything_is_in_place_before_it_resolves() {
        for lines in 0..=7 {
            let tl = Timeline { lines, reduced: false };
            let total = tl.total();
            assert!((1.4..=2.1).contains(&total), "{lines} lines: {total}");
            let f = tl.at(tl.resolve_at());
            for part in [f.tile, f.ring, f.sun, f.skyline, f.grid, f.palms, f.white, f.neon, f.title, f.rule] {
                assert_eq!(part, 1.0, "{lines}: {f:?}");
            }
            assert_eq!((f.travel, f.veil, f.text, f.lockup), (0.0, 1.0, 1.0, 1.0));
            for i in 0..LETTERS {
                assert_eq!(tl.letter(tl.resolve_at(), i), 1.0);
            }
            for i in 0..lines {
                assert_eq!(tl.line(tl.resolve_at(), i), 1.0);
            }
            // At the end the mark is in the bar and nothing covers the page.
            let end = tl.at(total);
            assert_eq!((end.travel, end.veil, end.text), (1.0, 0.0, 0.0));
        }
    }

    #[test]
    fn each_part_starts_from_nothing_and_never_goes_back() {
        let tl = Timeline { lines: 6, reduced: false };
        let first = tl.at(0.0);
        assert_eq!((first.tile, first.ring, first.sun, first.white, first.neon), (0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!((first.veil, first.travel, first.title), (1.0, 0.0, 0.0));
        assert_eq!(tl.letter(0.0, 0), 0.0);
        assert_eq!(tl.line(0.0, 0), 0.0);
        let mut last = first;
        let steps = 400;
        for i in 1..=steps {
            let t = tl.total() * i as f32 / steps as f32;
            let f = tl.at(t);
            for (now, before) in [
                (f.tile, last.tile),
                (f.ring, last.ring),
                (f.sun, last.sun),
                (f.skyline, last.skyline),
                (f.grid, last.grid),
                (f.white, last.white),
                (f.neon, last.neon),
                (f.title, last.title),
                (f.travel, last.travel),
            ] {
                assert!(now >= before - 1e-6, "{t}: {f:?}");
            }
            assert!(f.veil <= last.veil + 1e-6 && f.text <= last.text + 1e-6, "{t}");
            last = f;
        }
        // The white arm is drawn before the neon one, the letters and the
        // lines one after another.
        let mid = tl.at(0.5);
        assert!(mid.white > mid.neon);
        assert!(tl.letter(0.6, 0) > tl.letter(0.6, 3));
        assert!(tl.line(0.85, 0) > tl.line(0.85, 2));
        // The lines are gone before the page is uncovered.
        let leaving = tl.at(tl.resolve_at() + TRAVEL * 0.5);
        assert_eq!(leaving.text, 0.0);
        assert!(leaving.veil > 0.0);
    }

    #[test]
    fn with_motion_reduced_it_is_a_still_that_fades() {
        let tl = Timeline { lines: 6, reduced: true };
        let first = tl.at(0.0);
        assert_eq!((first.ring, first.white, first.neon, first.title), (1.0, 1.0, 1.0, 1.0));
        assert_eq!((first.travel, first.veil, first.lockup), (0.0, 1.0, 1.0));
        assert_eq!(tl.letter(0.0, 7), 1.0);
        assert_eq!(tl.line(0.0, 5), 1.0);
        // Nothing travels, at any time.
        for i in 0..=50 {
            let f = tl.at(tl.total() * i as f32 / 50.0);
            assert_eq!(f.travel, 0.0);
            assert_eq!(f.veil, f.lockup);
        }
        assert_eq!(tl.at(tl.total()).veil, 0.0);
        assert!(tl.total() <= 2.0);
    }
}
