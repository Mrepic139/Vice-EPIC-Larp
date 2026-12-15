//! The welcome as the window opens: what it says, and when each part of it
//! moves. In about a second and a half the mark draws itself (the ring
//! closes, the sun rises behind the skyline, the grid runs out, the V's two
//! arms are drawn), the name slides out from behind it, then "Welcome" (a
//! first start) or "Welcome back" with one thing the launcher knows, and all
//! of it lifts away as the mark travels to its place in the bar at the top
//! and the Play page settles in. Plain functions here; the window's side is
//! `ui::welcome`. Nothing is said that the launcher does not know: a fact it
//! does not have is not said, and the longer list ([`lines`]) is kept for
//! the name's tooltip.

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

// ------------------------------------------------------------- greeting ---

/// What the welcome says: its title, and under it one thing the launcher
/// knows (none when it knows nothing worth saying).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    pub title: &'static str,
    pub line: Option<String>,
}

const DAY: u64 = 86_400;

/// The one fact for a "Welcome back", most telling first: a new build, a
/// new graphics driver, a break of a day or more, the last run's average,
/// when it was last played. A first start just says "Welcome".
pub fn greeting(f: &Facts) -> Greeting {
    let title = title(f);
    if f.first_start {
        return Greeting { title, line: None };
    }
    let (driver, build) = new_since(&f.seen, f.driver, f.build.as_deref());
    let played = (f.last_played > 0 && f.last_played <= f.now).then(|| f.now - f.last_played);
    let average = f
        .last_run
        .map(|(average, _)| average)
        .filter(|a| a.is_finite() && *a > 0.0);
    let line = if build {
        Some("A new build is installed".to_owned())
    } else if driver {
        Some("A new graphics driver is installed".to_owned())
    } else if let Some(away) = played.filter(|s| *s >= DAY) {
        Some(format!("Last played {}", fmt::ago(f.now - away, f.now)))
    } else if let Some(a) = average {
        Some(format!("Your last run averaged {a:.1} fps"))
    } else {
        played.map(|_| format!("Last played {}", fmt::ago(f.last_played, f.now)))
    };
    Greeting { title, line }
}

// ------------------------------------------------------------- timeline ---

/// How much bigger than in the bar the mark and the name are while the
/// welcome shows.
pub const SCALE: f32 = 3.2;

/// The name's slide out from behind the mark.
const NAME_AT: f32 = 0.30;
const NAME_SECS: f32 = 0.38;
/// The hairline, the title and the line under it.
const RULE_AT: f32 = 0.46;
const TITLE_AT: f32 = 0.54;
const LINE_AT: f32 = 0.64;
/// How long the title and its line take to arrive (scale and fade, on the
/// spring).
const ARRIVE: f32 = 0.34;
/// When everything starts to lift away, and how long that takes.
const RESOLVE_AT: f32 = 1.16;
const LIFT: f32 = 0.42;
/// With motion reduced: how long the still stands (it then goes at once).
const STILL: f32 = 1.2;
/// A click or a key: everything fades in this.
pub const SKIP_FADE: f32 = 0.12;

/// 0 to 1 between `from` and `to` seconds, along `ease`.
fn span(t: f32, from: f32, to: f32, ease: fn(f32) -> f32) -> f32 {
    ease(motion::progress(t - from, to - from))
}

/// The welcome's clock: whether motion is reduced (then it is a still that
/// goes at once).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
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
    /// The name, out from behind the mark.
    pub name: f32,
    /// The hairline, the title, and the line under it.
    pub rule: f32,
    pub title: f32,
    pub line: f32,
    /// The words on their way up and out: 0 in place, 1 gone.
    pub lift: f32,
    /// The mark and the name on their way to the bar: 0 big, 1 in place.
    pub travel: f32,
    /// How solid the page behind is covered, the words are, and the big
    /// mark and name are.
    pub veil: f32,
    pub text: f32,
    pub lockup: f32,
}

impl Timeline {
    /// When the mark starts for the bar and the page starts to come in.
    pub fn resolve_at(&self) -> f32 {
        if self.reduced { STILL } else { RESOLVE_AT }
    }

    /// When it is over: nothing is drawn from here on.
    pub fn total(&self) -> f32 {
        self.resolve_at() + if self.reduced { 0.0 } else { LIFT }
    }

    pub fn at(&self, t: f32) -> Frame {
        let resolve = self.resolve_at();
        if self.reduced {
            // A still, then gone: nothing moves or fades.
            let on = if t < resolve { 1.0 } else { 0.0 };
            return Frame {
                tile: 1.0,
                ring: 1.0,
                sun: 1.0,
                skyline: 1.0,
                grid: 1.0,
                palms: 1.0,
                white: 1.0,
                neon: 1.0,
                name: 1.0,
                rule: 1.0,
                title: 1.0,
                line: 1.0,
                lift: 0.0,
                travel: 0.0,
                veil: on,
                text: on,
                lockup: on,
            };
        }
        let leaving = motion::progress(t - resolve, LIFT);
        Frame {
            tile: span(t, 0.0, 0.30, motion::spring),
            ring: span(t, 0.0, 0.46, motion::ease_in_out),
            sun: span(t, 0.08, 0.50, motion::ease_out),
            skyline: span(t, 0.16, 0.52, motion::ease_out),
            grid: span(t, 0.22, 0.60, motion::ease_out),
            palms: span(t, 0.34, 0.62, motion::ease_out),
            white: span(t, 0.16, 0.44, motion::ease_in_out),
            neon: span(t, 0.34, 0.62, motion::ease_in_out),
            name: span(t, NAME_AT, NAME_AT + NAME_SECS, motion::spring),
            rule: span(t, RULE_AT, RULE_AT + motion::SLOW, motion::ease_out),
            title: span(t, TITLE_AT, TITLE_AT + ARRIVE, motion::spring),
            line: span(t, LINE_AT, LINE_AT + ARRIVE, motion::spring),
            lift: motion::ease_in(motion::progress(t - resolve, LIFT * 0.55)),
            travel: motion::ease_in_out(leaving),
            // The page shows through from early in the travel.
            veil: 1.0 - span(t, resolve + LIFT * 0.2, resolve + LIFT * 0.95, motion::ease_in_out),
            // The words leave first.
            text: 1.0 - span(t, resolve, resolve + LIFT * 0.5, motion::ease_out),
            lockup: 1.0,
        }
    }
}

// -------------------------------------------------------------- cinema ---
//
// The Glass look's welcome: the camera starts high in the night sky, comes
// down onto the city as its lights come on in a ripple from the middle, the
// mark draws itself with a light passing over it and the name's letters
// rise one by one, the greeting fades up, and then the whole scene shrinks
// into the Play page's hero, where it stays (the mark goes to its place).

/// The letters of the name, in the order they rise.
pub const NAME_LETTERS: usize = 8;

/// When the camera, the lights, the mark, the name and the greeting arrive,
/// and when the scene settles into the hero (seconds).
const FLY: (f32, f32) = (0.0, 0.8);
const DOLLY: (f32, f32) = (0.1, 0.85);
const LIGHTS: (f32, f32) = (0.3, 0.85);
const SHINE: (f32, f32) = (0.6, 0.92);
const LETTERS_AT: f32 = 0.42;
const LETTER_GAP: f32 = 0.035;
const LETTER_SECS: f32 = 0.3;
const GREET: (f32, f32) = (0.62, 0.92);
const GREET_LINE: (f32, f32) = (0.7, 1.0);
const SETTLE: (f32, f32) = (1.1, 1.6);
/// With motion reduced: the still, then a cross-fade to the page.
const STILL_FOR: f32 = 1.0;
const CROSS_FADE: f32 = 0.35;

/// The Glass welcome's clock (see [`Shot`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cinema {
    pub reduced: bool,
}

/// Every part of the Glass welcome at one moment, 0 (not yet) to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    /// The camera coming down from the sky onto the city, and moving in.
    pub fly: f32,
    pub dolly: f32,
    /// The city's lights coming on, from the middle out.
    pub lights: f32,
    /// The mark's parts, as `Frame` has them.
    pub tile: f32,
    pub ring: f32,
    pub sun: f32,
    pub skyline: f32,
    pub grid: f32,
    pub palms: f32,
    pub white: f32,
    pub neon: f32,
    /// The light passing over the mark: where it is across, none outside
    /// 0 to 1.
    pub shine: f32,
    /// Each letter of the name risen.
    pub letters: [f32; NAME_LETTERS],
    pub title: f32,
    pub line: f32,
    /// The words' opacity (they go first as the scene settles).
    pub text: f32,
    /// The scene from filling the window (0) to the hero (1), and the mark
    /// from big to its place (1).
    pub settle: f32,
    pub travel: f32,
    /// The hero's own words, fading in as it lands.
    pub caption: f32,
    /// The whole welcome's opacity (only the reduced one fades).
    pub opacity: f32,
}

impl Cinema {
    /// When the page under it comes in.
    pub fn resolve_at(&self) -> f32 {
        if self.reduced { STILL_FOR } else { SETTLE.0 }
    }

    /// When it is over.
    pub fn total(&self) -> f32 {
        if self.reduced { STILL_FOR + CROSS_FADE } else { SETTLE.1 }
    }

    /// The end, as a skip jumps to it: the scene is the hero (so the
    /// window draws nothing more of the welcome once skipped).
    #[cfg(test)]
    pub fn end(&self) -> Shot {
        let mut end = self.at(self.total());
        // Skipped, nothing fades: the hero is simply there.
        end.opacity = if self.reduced { 0.0 } else { end.opacity };
        end
    }

    pub fn at(&self, t: f32) -> Shot {
        let within = |(from, to): (f32, f32), ease: fn(f32) -> f32| span(t, from, to, ease);
        if self.reduced {
            // Nothing moves: the still, then it fades as the page shows.
            return Shot {
                fly: 1.0,
                dolly: 1.0,
                lights: 1.0,
                tile: 1.0,
                ring: 1.0,
                sun: 1.0,
                skyline: 1.0,
                grid: 1.0,
                palms: 1.0,
                white: 1.0,
                neon: 1.0,
                shine: -1.0,
                letters: [1.0; NAME_LETTERS],
                title: 1.0,
                line: 1.0,
                text: 1.0,
                settle: 0.0,
                travel: 0.0,
                caption: 0.0,
                opacity: 1.0 - within((STILL_FOR, STILL_FOR + CROSS_FADE), motion::ease_in_out),
            };
        }
        let mut letters = [0.0; NAME_LETTERS];
        for (i, l) in letters.iter_mut().enumerate() {
            let at = LETTERS_AT + i as f32 * LETTER_GAP;
            *l = span(t, at, at + LETTER_SECS, motion::spring);
        }
        let shine = (t - SHINE.0) / (SHINE.1 - SHINE.0);
        Shot {
            fly: within(FLY, motion::ease_in_out),
            dolly: within(DOLLY, motion::ease_out),
            lights: motion::progress(t - LIGHTS.0, LIGHTS.1 - LIGHTS.0),
            tile: span(t, 0.2, 0.45, motion::spring),
            ring: span(t, 0.2, 0.55, motion::ease_in_out),
            sun: span(t, 0.25, 0.55, motion::ease_out),
            skyline: span(t, 0.3, 0.58, motion::ease_out),
            grid: span(t, 0.34, 0.62, motion::ease_out),
            palms: span(t, 0.38, 0.64, motion::ease_out),
            white: span(t, 0.24, 0.5, motion::ease_in_out),
            neon: span(t, 0.36, 0.62, motion::ease_in_out),
            shine: if (0.0..1.0).contains(&shine) { shine } else { -1.0 },
            letters,
            title: within(GREET, motion::spring),
            line: within(GREET_LINE, motion::spring),
            text: 1.0 - span(t, SETTLE.0, SETTLE.0 + 0.12, motion::ease_out),
            settle: within(SETTLE, motion::ease_in_out),
            travel: within(SETTLE, motion::ease_in_out),
            caption: span(t, SETTLE.1 - 0.2, SETTLE.1, motion::ease_out),
            opacity: 1.0,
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
    fn welcome_back_says_one_real_thing_most_telling_first() {
        let f = back();
        // Played two hours ago: the last run's average.
        assert_eq!(
            greeting(&f),
            Greeting { title: "Welcome back", line: Some("Your last run averaged 104.2 fps".into()) }
        );
        // Away three days: that.
        let away = Facts { last_played: f.now - 3 * DAY - 50, ..back() };
        assert_eq!(greeting(&away).line.as_deref(), Some("Last played 3 days ago"));
        let yesterday = Facts { last_played: f.now - DAY - 50, ..back() };
        assert_eq!(greeting(&yesterday).line.as_deref(), Some("Last played yesterday"));
        // A new build beats everything; a new driver comes next.
        let build = Facts { seen: seen(Some(0x0020_0000_5209_232d), Some("old")), ..away.clone() };
        assert_eq!(greeting(&build).line.as_deref(), Some("A new build is installed"));
        let driver = Facts { seen: seen(Some(1), Some("abc123")), ..away };
        assert_eq!(greeting(&driver).line.as_deref(), Some("A new graphics driver is installed"));
        // No run kept: when it was played instead.
        let no_run = Facts { last_run: None, ..back() };
        assert_eq!(greeting(&no_run).line.as_deref(), Some("Last played 2 h ago"));
    }

    #[test]
    fn a_greeting_never_makes_a_fact_up() {
        // Nothing known: just the title.
        let bare = Facts { last_played: 0, last_run: None, seen: String::new(), ..back() };
        assert_eq!(greeting(&bare), Greeting { title: "Welcome back", line: None });
        // A run that is not a number, or none, is not said.
        for run in [Some((f64::NAN, 1.0)), Some((0.0, 0.0)), Some((f64::INFINITY, 1.0)), None] {
            let f = Facts { last_played: 0, last_run: run, ..back() };
            assert_eq!(greeting(&f).line, None, "{run:?}");
        }
        // A clock that went back (played "in the future") is not a break.
        let skew = Facts { last_played: back().now + 500, last_run: None, ..back() };
        assert_eq!(greeting(&skew).line, None);
        // What the last start saw is not known yet: no "new" claim.
        let unknown = Facts { seen: String::new(), last_run: None, last_played: 0, ..back() };
        assert_eq!(greeting(&unknown).line, None);
    }

    #[test]
    fn a_first_start_just_says_welcome() {
        let f = Facts { first_start: true, seen: seen(Some(1), Some("old")), ..back() };
        assert_eq!(greeting(&f), Greeting { title: "Welcome", line: None });
    }

    #[test]
    fn the_welcome_is_short_and_everything_is_in_place_before_it_lifts() {
        let tl = Timeline { reduced: false };
        let total = tl.total();
        assert!((1.2..=1.8).contains(&total), "{total}");
        let f = tl.at(tl.resolve_at());
        for part in [f.tile, f.ring, f.sun, f.skyline, f.grid, f.palms, f.white, f.neon, f.name, f.rule, f.title, f.line] {
            assert_eq!(part, 1.0, "{f:?}");
        }
        assert_eq!((f.travel, f.lift, f.veil, f.text, f.lockup), (0.0, 0.0, 1.0, 1.0, 1.0));
        // The mark is whole well before the words come.
        let mark = tl.at(0.62);
        assert_eq!((mark.ring, mark.white, mark.neon), (1.0, 1.0, 1.0));
        // At the end the mark is in the bar and nothing covers the page.
        let end = tl.at(total);
        assert_eq!((end.travel, end.veil, end.text, end.lift), (1.0, 0.0, 0.0, 1.0));
    }

    #[test]
    fn each_part_starts_from_nothing_and_never_goes_back() {
        let tl = Timeline { reduced: false };
        let first = tl.at(0.0);
        assert_eq!((first.tile, first.ring, first.sun, first.white, first.neon, first.name), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!((first.veil, first.travel, first.title, first.line), (1.0, 0.0, 0.0, 0.0));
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
                (f.name, last.name),
                (f.title, last.title),
                (f.line, last.line),
                (f.lift, last.lift),
                (f.travel, last.travel),
            ] {
                // The spring's settle is the only give: under 1%.
                assert!(now >= before - 0.01, "{t}: {f:?}");
            }
            assert!(f.veil <= last.veil + 1e-6 && f.text <= last.text + 1e-6, "{t}");
            last = f;
        }
        // The white arm is drawn before the neon one; the name comes after
        // the mark has started, the title before its line.
        let mid = tl.at(0.3);
        assert!(mid.white > mid.neon);
        assert_eq!(tl.at(0.25).name, 0.0);
        assert!(tl.at(0.7).title > tl.at(0.7).line);
        // The words are gone before the page is uncovered.
        let leaving = tl.at(tl.resolve_at() + LIFT * 0.5);
        assert_eq!(leaving.text, 0.0);
        assert!(leaving.veil > 0.0);
    }

    #[test]
    fn with_motion_reduced_it_is_a_still_that_goes_at_once() {
        let tl = Timeline { reduced: true };
        let first = tl.at(0.0);
        assert_eq!((first.ring, first.white, first.neon, first.title, first.line, first.name), (1.0, 1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!((first.travel, first.veil, first.lockup), (0.0, 1.0, 1.0));
        // Nothing moves or fades, at any time: on, then off.
        for i in 0..=50 {
            let f = tl.at(tl.total() * 1.1 * i as f32 / 50.0);
            assert_eq!((f.travel, f.lift), (0.0, 0.0));
            assert!(f.veil == 0.0 || f.veil == 1.0, "{f:?}");
            assert_eq!(f.veil, f.lockup);
        }
        assert_eq!(tl.at(tl.total()).veil, 0.0);
        assert!(tl.total() <= 1.8);
    }

    #[test]
    fn the_cinema_comes_down_lights_the_city_then_draws_the_mark_and_greets() {
        let c = Cinema { reduced: false };
        assert!((1.4..=2.0).contains(&c.total()));
        let first = c.at(0.0);
        assert_eq!((first.fly, first.lights, first.tile, first.title, first.settle), (0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(first.letters, [0.0; NAME_LETTERS]);
        assert_eq!(first.shine, -1.0);
        // Beat one: the camera is down and the lights are on before the
        // greeting is whole.
        let down = c.at(0.86);
        assert_eq!((down.fly, down.lights), (1.0, 1.0));
        // Beat two: the mark is whole, the light passes over it, the
        // letters rise one after another.
        let mark = c.at(0.7);
        assert_eq!((mark.ring, mark.white, mark.neon, mark.tile), (1.0, 1.0, 1.0, 1.0));
        assert!((0.0..1.0).contains(&mark.shine));
        let rising = c.at(0.55);
        for w in rising.letters.windows(2) {
            assert!(w[0] >= w[1], "{:?}", rising.letters);
        }
        assert!(rising.letters[0] > rising.letters[NAME_LETTERS - 1]);
        // Beat three: the greeting, all of it, before the scene settles.
        let greet = c.at(c.resolve_at());
        assert_eq!((greet.title, greet.line, greet.text, greet.settle, greet.travel), (1.0, 1.0, 1.0, 0.0, 0.0));
        assert_eq!(greet.letters, [1.0; NAME_LETTERS]);
        // Beat four: the words go first, then the scene lands in the hero.
        let going = c.at(c.resolve_at() + 0.15);
        assert_eq!(going.text, 0.0);
        assert!(going.settle > 0.0 && going.settle < 1.0);
    }

    #[test]
    fn the_cinema_never_goes_back_and_ends_as_the_hero() {
        let c = Cinema { reduced: false };
        let mut last = c.at(0.0);
        for i in 1..=400 {
            let t = c.total() * i as f32 / 400.0;
            let s = c.at(t);
            for (now, before) in [
                (s.fly, last.fly),
                (s.dolly, last.dolly),
                (s.lights, last.lights),
                (s.tile, last.tile),
                (s.ring, last.ring),
                (s.title, last.title),
                (s.line, last.line),
                (s.settle, last.settle),
                (s.travel, last.travel),
                (s.caption, last.caption),
            ] {
                assert!(now >= before - 0.01, "{t}: {s:?}");
            }
            assert!(s.text <= last.text + 1e-6);
            assert_eq!(s.opacity, 1.0);
            last = s;
        }
        let end = c.at(c.total());
        assert_eq!((end.settle, end.travel, end.lights, end.dolly, end.fly, end.caption), (1.0, 1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(end.text, 0.0);
        // A skip lands on exactly that.
        assert_eq!(c.end(), end);
    }

    #[test]
    fn with_motion_reduced_the_cinema_is_a_still_that_cross_fades() {
        let c = Cinema { reduced: true };
        for i in 0..=60 {
            let s = c.at(c.total() * 1.1 * i as f32 / 60.0);
            // Nothing moves, nothing draws itself.
            assert_eq!((s.fly, s.dolly, s.lights, s.settle, s.travel), (1.0, 1.0, 1.0, 0.0, 0.0));
            assert_eq!(s.letters, [1.0; NAME_LETTERS]);
            assert_eq!(s.shine, -1.0);
            assert!((0.0..=1.0).contains(&s.opacity));
        }
        assert_eq!(c.at(0.0).opacity, 1.0);
        assert_eq!(c.at(c.resolve_at()).opacity, 1.0);
        assert_eq!(c.at(c.total()).opacity, 0.0);
        assert_eq!(c.end().opacity, 0.0);
        assert!(c.total() <= 1.6);
    }
}
