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
//!
//! The Glass look plays the longer [`Reel`] instead, with a line picked
//! from a large pool ([`greetings`]) and a tip ([`tips`]), both rotated so a
//! start rarely says what a recent one said ([`Recent`]).

pub mod greetings;
pub mod tips;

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
    /// The local clock's lead on UTC in seconds ([`crate::played::utc_offset`]),
    /// for the time of day and the day of the week.
    pub utc_offset: i64,
    /// Played today and the days in a row, from the kept runs (none: no
    /// run kept).
    pub played: Option<crate::played::Played>,
    /// How long the last kept run was played, in seconds (0: not known).
    pub last_session: u64,
    /// The average of the run kept before the last one, in frames a second.
    pub previous_run: Option<f64>,
    /// A start can be made now (what the Play bar calls Ready).
    pub ready: bool,
    /// The newest "What's new" entry this build brings that was not seen
    /// yet: its title (none: nothing new, or a first start).
    pub news: Option<String>,
    /// The last run crashed, this many seconds in (none: it ended well,
    /// or it is not known). Only the Glass reel's lines read it.
    pub crashed: Option<u64>,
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

// ---------------------------------------------------------------- reel ---
//
// The Glass look's welcome, a launch reel over the night: light streaks
// run in to the middle and a spark takes their light, the mark assembles
// tilted back in depth and lands flat with a ring going out from it and a
// glow, it slides aside as the name's letters rise one after another from
// behind a line (each a little past its place and back), a light passes
// over the mark and the name, the greeting, a line of status and a tip come
// up under them while the camera comes down onto the city, then the words
// go and the scene settles into the Play page's hero as the mark goes to
// its place in the sidebar.

/// How much of the welcome plays (`launcher.ini`: `welcome=1`, `short` or
/// `0`, and "Reduce motion").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// The whole reel.
    Full,
    /// The same reel at twice the speed (`welcome=short`).
    Short,
    /// Motion reduced: a still, then a short cross-fade to the page.
    Still,
}

/// The Glass welcome's clock (see [`Beat`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reel {
    pub pace: Pace,
}

/// The letters of the name, in the order they rise.
pub const LETTERS: usize = 8;

/// `welcome=short` plays the reel this many times as fast.
const SHORT_SPEED: f32 = 2.0;
/// When each part of the full reel runs (seconds).
const STREAKS: (f32, f32) = (0.0, 0.62);
const SPARK: (f32, f32) = (0.1, 0.52);
const ASSEMBLE: (f32, f32) = (0.3, 1.0);
/// The mark lands flat: the ring goes out over SHOCK, the glow pulses.
const LAND: f32 = 0.9;
const SHOCK: f32 = 0.66;
const GLOW: (f32, f32) = (0.86, 1.6);
/// The glow under the mark once it has pulsed, of its peak.
pub const GLOW_REST: f32 = 0.32;
/// The mark moving aside for the name.
const SLIDE: (f32, f32) = (0.96, 1.52);
const LETTERS_AT: f32 = 1.0;
const LETTER_GAP: f32 = 0.045;
const LETTER_SECS: f32 = 0.5;
const GLINT: (f32, f32) = (1.6, 2.1);
const TITLE: (f32, f32) = (1.36, 1.8);
const LINE: (f32, f32) = (1.46, 1.9);
const CHIPS: (f32, f32) = (1.56, 2.0);
const TIP: (f32, f32) = (1.64, 2.08);
/// The camera coming down onto the city under the reel, and its lights.
const FLY: (f32, f32) = (0.0, 1.9);
const DOLLY: (f32, f32) = (0.3, 2.1);
const LIGHTS: (f32, f32) = (1.1, 2.15);
/// The night over the city: whole, then thinning as the greeting comes,
/// to this much of it.
const VEIL_THIN: (f32, f32) = (1.2, 2.1);
pub const VEIL_REST: f32 = 0.42;
/// The words go, and the scene settles into the hero.
const LEAVE: (f32, f32) = (2.3, 2.44);
const SETTLE: (f32, f32) = (2.3, 2.8);
/// The night lifts early in the settle, so the hero lands in its own light.
const VEIL_GOES: (f32, f32) = (2.3, 2.52);
/// With motion reduced: the still, then the cross-fade to the page.
const STILL_FOR: f32 = 1.7;
const CROSS_FADE: f32 = 0.3;

/// A spring that goes about 9% past its place and settles back: the mark
/// landing, and each letter of the name. Exactly 1 at the end.
pub fn snap(t: f32) -> f32 {
    fn raw(t: f32) -> f32 {
        const Z: f32 = 0.6;
        const W: f32 = 11.0;
        let wd = W * (1.0 - Z * Z).sqrt();
        1.0 - (-Z * W * t).exp() * ((wd * t).cos() + Z / (1.0 - Z * Z).sqrt() * (wd * t).sin())
    }
    let t = if t.is_nan() { 1.0 } else { t.clamp(0.0, 1.0) };
    if t >= 1.0 {
        return 1.0;
    }
    raw(t) + (1.0 - raw(1.0)) * t
}

/// Every part of the Glass welcome at one moment: 0 (not yet) to 1 (in
/// place) unless said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    /// The streaks running in (heads from the edge to the middle).
    pub streaks: f32,
    /// The spark in the middle: grows, then gives way to the mark (0 to 1
    /// and back to 0).
    pub spark: f32,
    /// The mark's tilt back in depth: 1 tilted, 0 flat.
    pub tilt: f32,
    /// The mark's size, on [`snap`] (a little past 1, then 1).
    pub grow: f32,
    /// The mark's parts, as `markpaint::Parts` has them.
    pub tile: f32,
    pub ring: f32,
    pub sun: f32,
    pub skyline: f32,
    pub grid: f32,
    pub palms: f32,
    pub white: f32,
    pub neon: f32,
    /// The ring going out from the mark as it lands (none outside 0 to 1).
    pub shock: f32,
    /// The glow under the mark: its pulse, then [`GLOW_REST`].
    pub glow: f32,
    /// The mark from the middle to its place beside the name.
    pub slide: f32,
    /// Each letter of the name risen, on [`snap`].
    pub letters: [f32; LETTERS],
    /// The light passing over the mark and the name: where it is across
    /// (none outside 0 to 1).
    pub glint: f32,
    /// The greeting's title and line, the status chips and the tip.
    pub title: f32,
    pub line: f32,
    pub chips: f32,
    pub tip: f32,
    /// The words' opacity (they go first as the scene settles).
    pub text: f32,
    /// The night over the city, 1 whole to 0 gone.
    pub veil: f32,
    /// The camera coming down onto the city and moving in, and its lights.
    pub fly: f32,
    pub dolly: f32,
    pub lights: f32,
    /// The scene from filling the window (0) to the hero (1), and the mark
    /// from big to its place (1): `travel` is where it is on its way,
    /// `shrink` its size, which comes down sooner, so the big mark and name
    /// are near the sidebar's size before they cross the page.
    pub settle: f32,
    pub travel: f32,
    pub shrink: f32,
    /// Seconds since the mark landed (negative before): its flash and the
    /// sparks it throws.
    pub landed: f32,
    /// The hero's own words, fading in as it lands.
    pub caption: f32,
    /// The whole welcome's opacity (only the still fades).
    pub opacity: f32,
}

impl Reel {
    fn speed(&self) -> f32 {
        if self.pace == Pace::Short { SHORT_SPEED } else { 1.0 }
    }

    /// When the page under it comes in.
    pub fn resolve_at(&self) -> f32 {
        match self.pace {
            Pace::Still => STILL_FOR,
            _ => SETTLE.0 / self.speed(),
        }
    }

    /// When it is over: nothing of it is drawn from here on.
    pub fn total(&self) -> f32 {
        match self.pace {
            Pace::Still => STILL_FOR + CROSS_FADE,
            _ => SETTLE.1 / self.speed(),
        }
    }

    /// Everything in its place: the still, and the reel at rest before it
    /// settles.
    fn rest() -> Beat {
        Beat {
            streaks: 1.0,
            spark: 0.0,
            tilt: 0.0,
            grow: 1.0,
            tile: 1.0,
            ring: 1.0,
            sun: 1.0,
            skyline: 1.0,
            grid: 1.0,
            palms: 1.0,
            white: 1.0,
            neon: 1.0,
            shock: -1.0,
            glow: GLOW_REST,
            slide: 1.0,
            letters: [1.0; LETTERS],
            glint: -1.0,
            title: 1.0,
            line: 1.0,
            chips: 1.0,
            tip: 1.0,
            text: 1.0,
            veil: VEIL_REST,
            fly: 1.0,
            dolly: 1.0,
            lights: 1.0,
            settle: 0.0,
            travel: 0.0,
            shrink: 0.0,
            landed: 9.0,
            caption: 0.0,
            opacity: 1.0,
        }
    }

    pub fn at(&self, t: f32) -> Beat {
        if self.pace == Pace::Still {
            // Nothing moves: the still, then it fades as the page shows.
            return Beat {
                opacity: 1.0 - span(t, STILL_FOR, STILL_FOR + CROSS_FADE, motion::ease_in_out),
                ..Self::rest()
            };
        }
        let t = t * self.speed();
        let within = |(from, to): (f32, f32), ease: fn(f32) -> f32| span(t, from, to, ease);
        let mut letters = [0.0; LETTERS];
        for (i, l) in letters.iter_mut().enumerate() {
            let at = LETTERS_AT + i as f32 * LETTER_GAP;
            *l = span(t, at, at + LETTER_SECS, snap);
        }
        let across = |(from, to): (f32, f32)| {
            let at = (t - from) / (to - from);
            if (0.0..1.0).contains(&at) { at } else { -1.0 }
        };
        let spark = motion::progress(t - SPARK.0, SPARK.1 - SPARK.0);
        let pulse = motion::progress(t - GLOW.0, GLOW.1 - GLOW.0);
        Beat {
            streaks: motion::progress(t - STREAKS.0, STREAKS.1 - STREAKS.0),
            // Up quickly, and gone as the mark takes its light.
            spark: (spark * std::f32::consts::PI).sin().max(0.0) * if spark >= 1.0 { 0.0 } else { 1.0 },
            tilt: 1.0 - within(ASSEMBLE, motion::ease_out_expo),
            grow: within(ASSEMBLE, snap),
            tile: span(t, ASSEMBLE.0, ASSEMBLE.0 + 0.24, motion::ease_out),
            ring: span(t, 0.34, 0.74, motion::ease_in_out),
            sun: span(t, 0.4, 0.74, motion::ease_out),
            skyline: span(t, 0.46, 0.78, motion::ease_out),
            grid: span(t, 0.5, 0.82, motion::ease_out),
            palms: span(t, 0.56, 0.84, motion::ease_out),
            white: span(t, 0.42, 0.7, motion::ease_in_out),
            neon: span(t, 0.56, 0.86, motion::ease_in_out),
            shock: across((LAND, LAND + SHOCK)),
            glow: if t < GLOW.0 {
                0.0
            } else if pulse < 0.25 {
                motion::ease_out(pulse / 0.25)
            } else {
                motion::lerp(1.0, GLOW_REST, motion::ease_in_out((pulse - 0.25) / 0.75))
            },
            slide: within(SLIDE, motion::ease_in_out),
            letters,
            glint: across(GLINT),
            title: within(TITLE, motion::spring),
            line: within(LINE, motion::spring),
            chips: within(CHIPS, motion::spring),
            tip: within(TIP, motion::spring),
            text: 1.0 - within(LEAVE, motion::ease_out),
            veil: motion::lerp(1.0, VEIL_REST, within(VEIL_THIN, motion::ease_in_out)) * (1.0 - within(VEIL_GOES, motion::ease_out)),
            fly: within(FLY, motion::ease_in_out),
            dolly: within(DOLLY, motion::ease_out),
            lights: motion::progress(t - LIGHTS.0, LIGHTS.1 - LIGHTS.0),
            settle: within(SETTLE, motion::ease_in_out),
            travel: within(SETTLE, motion::ease_in_out),
            shrink: within(SETTLE, motion::ease_out),
            landed: t - LAND,
            caption: span(t, SETTLE.1 - 0.2, SETTLE.1, motion::ease_out),
            opacity: 1.0,
        }
    }

    /// Whether a frame at `t` is still wanted: the welcome asks for frames
    /// only until this says no.
    pub fn playing(&self, t: f32) -> bool {
        t.is_finite() && t < self.total()
    }
}

// ---------------------------------------------------------- rotation ---

/// What the last starts' welcomes said, newest last, kept in `launcher.ini`
/// (`welcome_recent`) so the next start picks something else: the lines'
/// ids and the tips' ids, each list at most its bound long.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent {
    pub lines: Vec<String>,
    pub tips: Vec<String>,
}

/// The most lines and tips remembered: a tip is not shown again while it
/// is among the last [`TIPS_KEPT`].
pub const LINES_KEPT: usize = 16;
pub const TIPS_KEPT: usize = 12;

/// An id as kept: lower-case letters, digits and `-`, at most 32 of them.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Recent {
    /// From `welcome_recent`'s value (`lines:a,b tips:c,d`); what it does
    /// not read is left out, and each list is cut to its bound.
    pub fn parse(value: &str) -> Self {
        let mut r = Recent::default();
        for part in value.split_whitespace() {
            let (list, bound) = match part.split_once(':') {
                Some(("lines", ids)) => (ids, LINES_KEPT),
                Some(("tips", ids)) => (ids, TIPS_KEPT),
                _ => continue,
            };
            let ids: Vec<String> = list.split(',').filter(|i| id_ok(i)).map(str::to_owned).collect();
            let keep = ids[ids.len().saturating_sub(bound)..].to_vec();
            if part.starts_with("lines:") {
                r.lines = keep;
            } else {
                r.tips = keep;
            }
        }
        r
    }

    /// The value for `launcher.ini` (empty when there is nothing to keep).
    pub fn value(&self) -> String {
        let mut parts = Vec::new();
        if !self.lines.is_empty() {
            parts.push(format!("lines:{}", self.lines.join(",")));
        }
        if !self.tips.is_empty() {
            parts.push(format!("tips:{}", self.tips.join(",")));
        }
        parts.join(" ")
    }

    /// This start said `line` and showed `tip`: each goes to the end of its
    /// list (out of its old place), and the oldest past the bound go.
    pub fn note(&mut self, line: Option<&str>, tip: Option<&str>) {
        fn push(list: &mut Vec<String>, id: &str, bound: usize) {
            if !id_ok(id) {
                return;
            }
            list.retain(|i| i != id);
            list.push(id.to_owned());
            let extra = list.len().saturating_sub(bound);
            list.drain(..extra);
        }
        if let Some(id) = line {
            push(&mut self.lines, id, LINES_KEPT);
        }
        if let Some(id) = tip {
            push(&mut self.tips, id, TIPS_KEPT);
        }
    }
}

/// A start's own number, from its clock, to pick among equals with: two
/// starts a second apart pick differently.
pub fn seed(now: u64, nanos: u32) -> u64 {
    let mut z = now.wrapping_mul(1_000_000_007).wrapping_add(u64::from(nanos)).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Picks one of `weights.len()` choices by `seed`, each as likely as its
/// weight (none when every weight is 0).
pub fn weighted(weights: &[u32], seed: u64) -> Option<usize> {
    let total: u64 = weights.iter().map(|w| u64::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut at = seed % total;
    for (i, w) in weights.iter().enumerate() {
        let w = u64::from(*w);
        if at < w {
            return Some(i);
        }
        at -= w;
    }
    None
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
            ..Facts::default()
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
    fn the_reel_runs_its_length_and_then_asks_for_nothing() {
        let full = Reel { pace: Pace::Full };
        let total = full.total();
        assert!((2.2..=2.8).contains(&total), "{total}");
        assert!(full.playing(0.0) && full.playing(total - 0.01));
        assert!(!full.playing(total) && !full.playing(total + 5.0));
        assert!(!full.playing(f32::INFINITY) && !full.playing(f32::NAN));
        assert!(full.resolve_at() < total);
        let short = Reel { pace: Pace::Short };
        assert_eq!(short.total(), total / 2.0);
        assert_eq!(short.resolve_at(), full.resolve_at() / 2.0);
        // At its end the mark and the name are in the bar, the scene is
        // the hero, and nothing is over the page.
        for reel in [full, short] {
            let end = reel.at(reel.total());
            assert_eq!((end.settle, end.travel, end.shrink, end.caption, end.opacity), (1.0, 1.0, 1.0, 1.0, 1.0));
            assert_eq!((end.veil, end.text), (0.0, 0.0));
            assert_eq!((end.shock, end.glint, end.spark), (-1.0, -1.0, 0.0));
            assert_eq!(end.letters, [1.0; LETTERS]);
        }
    }

    #[test]
    fn the_reel_builds_in_order_and_nothing_goes_back() {
        let reel = Reel { pace: Pace::Full };
        let first = reel.at(0.0);
        assert_eq!((first.tile, first.grow, first.slide, first.settle, first.travel), (0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!((first.title, first.line, first.chips, first.tip), (0.0, 0.0, 0.0, 0.0));
        assert_eq!((first.veil, first.tilt, first.text), (1.0, 1.0, 1.0));
        assert_eq!(first.letters, [0.0; LETTERS]);
        let mut last = first;
        let steps = 700;
        for i in 1..=steps {
            let t = reel.total() * i as f32 / steps as f32;
            let b = reel.at(t);
            for (now, before) in [
                (b.streaks, last.streaks),
                (b.tile, last.tile),
                (b.ring, last.ring),
                (b.sun, last.sun),
                (b.skyline, last.skyline),
                (b.grid, last.grid),
                (b.palms, last.palms),
                (b.white, last.white),
                (b.neon, last.neon),
                (b.slide, last.slide),
                (b.title, last.title),
                (b.line, last.line),
                (b.chips, last.chips),
                (b.tip, last.tip),
                (b.fly, last.fly),
                (b.dolly, last.dolly),
                (b.lights, last.lights),
                (b.settle, last.settle),
                (b.travel, last.travel),
                (b.shrink, last.shrink),
                (b.landed, last.landed),
                (b.caption, last.caption),
            ] {
                // The springs' settle is the only give: under 1%.
                assert!(now >= before - 0.01, "{t}: {b:?}");
            }
            assert!(b.tilt <= last.tilt + 1e-6 && b.veil <= last.veil + 1e-6 && b.text <= last.text + 1e-6, "{t}");
            // The snaps go a little past their place, never far.
            for v in b.letters.iter().chain([&b.grow]) {
                assert!((0.0..1.12).contains(v), "{t}: {b:?}");
            }
            last = b;
        }
        // The mark lands before the name rises, the letters one after
        // another, the name before the words.
        let landing = reel.at(LAND);
        assert!(landing.grow > 0.9 && landing.tilt < 0.1, "{landing:?}");
        assert_eq!(landing.letters[0], 0.0);
        let rising = reel.at(1.2);
        assert!(rising.letters[0] > rising.letters[LETTERS - 1]);
        assert_eq!(rising.title, 0.0);
        // Everything is in place before it settles.
        let rest = reel.at(reel.resolve_at());
        assert_eq!((rest.tile, rest.grow, rest.slide, rest.white, rest.neon, rest.tilt), (1.0, 1.0, 1.0, 1.0, 1.0, 0.0));
        assert_eq!((rest.title, rest.line, rest.chips, rest.tip, rest.text), (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(rest.letters, [1.0; LETTERS]);
        assert_eq!((rest.settle, rest.travel, rest.shrink), (0.0, 0.0, 0.0));
        // On its way the mark comes down in size before it is half way.
        let mid = reel.at((SETTLE.0 + SETTLE.1) / 2.0);
        assert!(mid.shrink > mid.travel + 0.2, "{mid:?}");
        // The words are gone before the scene is half way to the hero.
        let leaving = reel.at(LEAVE.1);
        assert_eq!(leaving.text, 0.0);
        assert!(leaving.settle < 0.5);
    }

    #[test]
    fn with_motion_reduced_the_reel_is_a_still_and_a_short_cross_fade() {
        let reel = Reel { pace: Pace::Still };
        assert!(reel.total() - reel.resolve_at() <= 0.3 + 1e-6);
        assert!(reel.total() <= 2.2);
        for i in 0..=110 {
            let t = reel.total() * 1.1 * i as f32 / 100.0;
            let b = reel.at(t);
            // Nothing moves: only the whole of it fades, once.
            assert_eq!(Beat { opacity: 1.0, ..b }, Reel::rest(), "{t}");
            if t <= reel.resolve_at() {
                assert_eq!(b.opacity, 1.0);
            }
        }
        assert_eq!(reel.at(reel.total()).opacity, 0.0);
        assert!(!reel.playing(reel.total()));
    }

    #[test]
    fn the_snap_goes_a_little_past_and_lands_exactly() {
        assert_eq!((snap(0.0), snap(1.0), snap(2.0), snap(f32::NAN)), (0.0, 1.0, 1.0, 1.0));
        let peak = (0..=1000).map(|i| snap(i as f32 / 1000.0)).fold(0.0, f32::max);
        assert!((1.05..1.12).contains(&peak), "{peak}");
    }

    #[test]
    fn what_was_said_is_kept_bounded_and_reads_back() {
        let mut r = Recent::default();
        assert_eq!(r.value(), "");
        for i in 0..40 {
            r.note(Some(&format!("line-{i}")), Some(&format!("tip-{i}")));
        }
        assert_eq!((r.lines.len(), r.tips.len()), (LINES_KEPT, TIPS_KEPT));
        assert_eq!(r.lines.last().map(String::as_str), Some("line-39"));
        assert_eq!(r.tips.first().map(String::as_str), Some("tip-28"));
        assert_eq!(Recent::parse(&r.value()), r);
        // Said again: it moves to the end, and is there once.
        r.note(Some("line-30"), None);
        assert_eq!(r.lines.iter().filter(|l| *l == "line-30").count(), 1);
        assert_eq!(r.lines.last().map(String::as_str), Some("line-30"));
        assert_eq!(r.lines.len(), LINES_KEPT);
        // What is not an id is not kept.
        let before = r.clone();
        r.note(Some("Not-an-id"), Some(""));
        assert_eq!(r, before);
        // What it cannot read is left out; too many are cut to the newest.
        let many: Vec<String> = (0..50).map(|i| format!("t{i}")).collect();
        let odd = Recent::parse(&format!("lines:ok,Bad,a_b,{} tips:{} junk other:x", "x".repeat(40), many.join(",")));
        assert_eq!(odd.lines, ["ok"]);
        assert_eq!(odd.tips.len(), TIPS_KEPT);
        assert_eq!(odd.tips.last().map(String::as_str), Some("t49"));
        assert_eq!(Recent::parse(""), Recent::default());
        assert_eq!(Recent::parse("lines: tips:"), Recent::default());
    }

    #[test]
    fn picks_follow_their_weights_and_two_starts_differ() {
        assert_eq!(weighted(&[], 5), None);
        assert_eq!(weighted(&[0, 0], 5), None);
        assert_eq!(weighted(&[0, 3, 0], 7), Some(1));
        let mut counts = [0; 2];
        for i in 0..4000 {
            if let Some(at) = weighted(&[3, 1], seed(1_797_364_800 + i, 0)) {
                counts[at] += 1;
            }
        }
        assert_eq!(counts.iter().sum::<i32>(), 4000);
        assert!((2800..3200).contains(&counts[0]), "{counts:?}");
        assert_ne!(seed(1_797_364_800, 0), seed(1_797_364_801, 0));
        assert_ne!(seed(1_797_364_800, 0), seed(1_797_364_800, 1));
    }
}
