//! The Glass welcome's greeting: a title and the line under it, picked
//! from a pool of a few dozen by what this start knows (the time of day,
//! the break since the last game, the days in a row, a new build or
//! driver, the last run's figures, the card) and rotated, so a start
//! rarely says what one of the last [`super::LINES_KEPT`] said.
//!
//! Every line that states a fact takes it from [`Facts`], and is left out
//! when the fact is not known. A few lines state none ("Engines on."); they
//! carry the most telling fact under them instead ([`super::greeting`]).

use super::{DAY, Facts, Shaders, driver_words, new_since};
use crate::fmt;

/// How a line is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Only on a first start, and then only these.
    First,
    /// Says what is new or rare (a new build, a long break, a streak): one
    /// of these when any is eligible and not said lately.
    Event,
    /// Says a fact of this start (the hour, the last run).
    Fact,
    /// States no fact of its own.
    Plain,
}

/// One greeting: its id (kept in `welcome_recent`), its title and the line
/// under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub id: &'static str,
    pub title: String,
    pub line: Option<String>,
}

/// The local date and time of a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    pub hour: u32,
    /// 0 Monday to 6 Sunday.
    pub weekday: u32,
    pub month: u32,
    pub day: u32,
}

/// `now` (seconds since 1970, UTC) on the local clock `offset` seconds
/// ahead of UTC; none for a clock that is not set.
pub fn local(now: u64, offset: i64) -> Option<Local> {
    if now == 0 {
        return None;
    }
    let secs = now as i64 + offset;
    let days = secs.div_euclid(86_400);
    let hour = (secs.rem_euclid(86_400) / 3_600) as u32;
    // 1 January 1970 was a Thursday.
    let weekday = (days + 3).rem_euclid(7) as u32;
    // Days to a civil date (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Some(Local {
        hour,
        weekday,
        month,
        day,
    })
}

/// What the lines read, worked out once.
struct Ctx<'a> {
    f: &'a Facts,
    at: Option<Local>,
    /// Seconds since the game last closed (none: never, or a clock that
    /// went back).
    away: Option<u64>,
    new_build: bool,
    new_driver: bool,
    /// The last run's average and 1% low, and the one before's average.
    avg: Option<f64>,
    low: Option<f64>,
    prev: Option<f64>,
    /// The most telling fact, for a line that states none of its own.
    fact: Option<String>,
    /// When the game last closed on the local clock, and how many local
    /// days before today that was (0: today; none: never, or a clock that
    /// went back).
    closed: Option<Local>,
    days_ago: Option<i64>,
}

/// The local day number of `at` (days since 1970 on the local clock).
fn day(at: u64, offset: i64) -> i64 {
    (at as i64 + offset).div_euclid(86_400)
}

fn fps(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then_some(v)
}

impl<'a> Ctx<'a> {
    fn new(f: &'a Facts) -> Self {
        let (new_driver, new_build) = new_since(&f.seen, f.driver, f.build.as_deref());
        Ctx {
            f,
            at: local(f.now, f.utc_offset),
            away: (f.last_played > 0 && f.last_played <= f.now).then(|| f.now - f.last_played),
            new_build,
            new_driver,
            avg: f.last_run.and_then(|r| fps(r.0)),
            low: f.last_run.and_then(|r| fps(r.1)),
            prev: f.previous_run.and_then(fps),
            fact: super::greeting(f).line,
            closed: local(f.last_played, f.utc_offset).filter(|_| f.last_played <= f.now),
            days_ago: (f.now > 0 && f.last_played > 0 && f.last_played <= f.now)
                .then(|| day(f.now, f.utc_offset) - day(f.last_played, f.utc_offset)),
        }
    }

    /// How the last run ended, when it crashed.
    fn crash_words(&self) -> Option<String> {
        let secs = self.f.crashed?;
        Some(if secs >= MIN {
            format!("The last run crashed {} in", fmt::play_time(secs))
        } else {
            "The last run ended in a crash".to_owned()
        })
    }

    /// The last session was long and ended yesterday (on the local clock).
    fn long_yesterday(&self) -> bool {
        self.days_ago == Some(1) && self.f.last_session >= 2 * HOUR
    }

    /// The game closed late last night (after 23:00 yesterday, or before
    /// 05:00 today), and it is morning or later now: the time it closed.
    fn closed_late(&self) -> Option<String> {
        let (at, now) = (self.closed?, self.at?);
        let late = now.hour >= 8
            && match self.days_ago? {
                0 => at.hour < 5,
                1 => at.hour >= 23,
                _ => false,
            };
        let minute = (self.f.last_played as i64 + self.f.utc_offset).rem_euclid(3_600) / 60;
        late.then(|| format!("The game closed at {:02}:{minute:02}", at.hour))
    }

    fn hour_in(&self, from: u32, to: u32) -> bool {
        self.at.is_some_and(|l| l.hour >= from && l.hour < to)
    }

    fn weekday(&self, d: u32) -> bool {
        self.at.is_some_and(|l| l.weekday == d)
    }

    fn date(&self, month: u32, from: u32, to: u32) -> bool {
        self.at
            .is_some_and(|l| l.month == month && l.day >= from && l.day <= to)
    }

    fn away_in(&self, from: u64, to: u64) -> bool {
        self.away.is_some_and(|a| a >= from && a < to)
    }

    fn last_played(&self) -> String {
        format!("Last played {}", fmt::ago(self.f.last_played, self.f.now))
    }

    fn played(&self) -> Option<crate::played::Played> {
        self.f.played
    }

    fn today(&self) -> Option<String> {
        self.played()
            .filter(|p| p.today_secs >= 60)
            .map(|p| format!("Played today: {}", fmt::play_time(p.today_secs)))
    }

    fn sessions(&self) -> String {
        let s = self.f.sessions;
        format!(
            "{} over {} {}",
            fmt::play_time(self.f.play_seconds),
            fmt::count(u64::from(s)),
            if s == 1 { "session" } else { "sessions" }
        )
    }

    /// The hours mark the last session went past, if it went past one.
    fn milestone(&self) -> Option<u64> {
        let now = self.f.play_seconds;
        let last = self.f.last_session;
        if last == 0 || last > now {
            return None;
        }
        let before = now - last;
        MILESTONES
            .iter()
            .rev()
            .copied()
            .find(|h| before < h * 3_600 && h * 3_600 <= now)
    }

    fn first_line(&self) -> String {
        let f = self.f;
        match &f.card {
            Some(card) if f.vram_gb > 0 => format!("Found: {card}, {} GB", f.vram_gb),
            Some(card) => format!("Found: {card}"),
            None if f.game_found => "Game found".to_owned(),
            None => "Looking for the game on your drives".to_owned(),
        }
    }

    fn card_details(&self) -> Option<String> {
        let mut words = Vec::new();
        if self.f.vram_gb > 0 {
            words.push(format!("{} GB", self.f.vram_gb));
        }
        if let Some(hz) = self.f.refresh_hz {
            words.push(format!("{hz} Hz"));
        }
        (!words.is_empty()).then(|| words.join("  ·  "))
    }

    fn news(&self) -> String {
        match &self.f.news {
            Some(title) => format!("New: {title}"),
            None => "ViceLarp was updated since last time".to_owned(),
        }
    }
}

/// The hours of play a session going past is worth a line.
const MILESTONES: [u64; 7] = [10, 25, 50, 100, 250, 500, 1_000];
/// The session numbers worth a line as they come up.
const SESSION_MARKS: [u32; 8] = [10, 25, 50, 100, 200, 250, 500, 1_000];
const MIN: u64 = 60;
const HOUR: u64 = 3_600;

type Words = (String, Option<String>);
type Line = (&'static str, Tier, fn(&Ctx) -> Option<Words>);

fn say(title: &str, line: Option<String>) -> Option<Words> {
    Some((title.to_owned(), line))
}

/// A line that states no fact: the most telling one goes under it.
fn plain(c: &Ctx, title: &str) -> Option<Words> {
    say(title, c.fact.clone())
}

/// Every greeting, with its id and tier. Ids are kept in `launcher.ini`:
/// an id, once given, keeps its meaning.
const POOL: &[Line] = &[
    // A first start.
    ("first-hello", Tier::First, |c| {
        say("Welcome to ViceLarp.", Some(c.first_line()))
    }),
    ("first-city", Tier::First, |c| {
        say("Hello, city.", Some(c.first_line()))
    }),
    ("first-meet", Tier::First, |c| {
        say("Nice to meet you.", Some(c.first_line()))
    }),
    ("first-drive", Tier::First, |c| {
        say("Your first drive starts here.", Some(c.first_line()))
    }),
    // What is new since last time.
    ("new-both", Tier::Event, |c| {
        (c.new_build && c.new_driver).then(|| {
            (
                "New build, new driver.".to_owned(),
                Some("ViceLarp and the graphics driver changed since last time".to_owned()),
            )
        })
    }),
    ("new-build", Tier::Event, |c| {
        (c.new_build && !c.new_driver)
            .then(|| ("Fresh build installed.".to_owned(), Some(c.news())))
    }),
    ("new-build-b", Tier::Event, |c| {
        (c.new_build && !c.new_driver).then(|| ("Something's new.".to_owned(), Some(c.news())))
    }),
    ("new-driver", Tier::Event, |c| {
        let d = c.f.driver.filter(|_| c.new_driver && !c.new_build)?;
        say(
            "New graphics driver.",
            Some(format!("Driver {}", driver_words(d))),
        )
    }),
    ("new-driver-b", Tier::Event, |c| {
        let d = c.f.driver.filter(|_| c.new_driver && !c.new_build)?;
        say(
            "Fresh drivers.",
            Some(format!("Driver {}, new since last time", driver_words(d))),
        )
    }),
    // The last run crashed.
    ("crash-again", Tier::Event, |c| {
        say("Let's try that again.", Some(c.crash_words()?))
    }),
    ("crash-back", Tier::Event, |c| {
        say("Back after a crash.", Some(c.crash_words()?))
    }),
    ("crash-safe", Tier::Event, |c| {
        c.f.crashed?;
        say(
            "Rough ride last time.",
            Some("If it crashes again, Safe mode is beside Play".to_owned()),
        )
    }),
    // A long session yesterday, a late one last night.
    ("yesterday-long", Tier::Event, |c| {
        c.long_yesterday().then(|| {
            (
                "Long one yesterday.".to_owned(),
                Some(format!(
                    "You played {} in one go",
                    fmt::play_time(c.f.last_session)
                )),
            )
        })
    }),
    ("late-night", Tier::Fact, |c| {
        say("Up late last night.", Some(c.closed_late()?))
    }),
    // A long break.
    ("away-week", Tier::Event, |c| {
        c.away_in(7 * DAY, 30 * DAY)
            .then(|| ("Long time, no drive.".to_owned(), Some(c.last_played())))
    }),
    ("away-week-b", Tier::Event, |c| {
        c.away_in(7 * DAY, 30 * DAY).then(|| {
            (
                "The city kept the lights on.".to_owned(),
                Some(c.last_played()),
            )
        })
    }),
    ("away-long", Tier::Event, |c| {
        c.away_in(30 * DAY, u64::MAX)
            .then(|| ("Look who's back.".to_owned(), Some(c.last_played())))
    }),
    ("away-long-b", Tier::Event, |c| {
        c.away_in(30 * DAY, u64::MAX)
            .then(|| ("It's been a while.".to_owned(), Some(c.last_played())))
    }),
    // Days in a row.
    ("streak-run", Tier::Event, |c| {
        let p = c.played().filter(|p| p.streak >= 3 && !p.streak_today)?;
        say(
            &format!("{} days in a row.", p.streak),
            Some(format!("Play today to make it {}", p.streak + 1)),
        )
    }),
    ("streak-today", Tier::Event, |c| {
        let p = c.played().filter(|p| p.streak >= 3 && p.streak_today)?;
        say(
            &format!("{} days running.", p.streak),
            c.today()
                .or_else(|| Some(format!("{} days in a row, today included", p.streak))),
        )
    }),
    ("streak-week", Tier::Event, |c| {
        let p = c.played().filter(|p| p.streak >= 7)?;
        let to = if p.streak_today {
            ""
        } else {
            " up to yesterday"
        };
        say(
            "A week and counting.",
            Some(format!("{} days in a row{to}", p.streak)),
        )
    }),
    // Marks passed.
    ("hours-mark", Tier::Event, |c| {
        let h = c.milestone()?;
        say(
            &format!("{h} hours in."),
            Some(format!("Played here: {}", c.sessions())),
        )
    }),
    ("session-mark", Tier::Event, |c| {
        let next =
            c.f.sessions
                .checked_add(1)
                .filter(|n| SESSION_MARKS.contains(n))?;
        say(
            &format!("Session {next}, coming up."),
            Some(format!("{} so far", c.sessions())),
        )
    }),
    // Days of the year.
    ("day-new-year", Tier::Event, |c| {
        c.date(1, 1, 1)
            .then(|| ("Happy new year.".to_owned(), c.fact.clone()))
    }),
    ("day-holidays", Tier::Event, |c| {
        c.date(12, 24, 26)
            .then(|| ("Happy holidays.".to_owned(), c.fact.clone()))
    }),
    ("day-last", Tier::Event, |c| {
        c.date(12, 31, 31)
            .then(|| ("Last drive of the year?".to_owned(), c.fact.clone()))
    }),
    // The break since last time.
    ("away-quick", Tier::Fact, |c| {
        c.away_in(0, 15 * MIN)
            .then(|| ("That was quick.".to_owned(), Some(c.last_played())))
    }),
    ("away-same", Tier::Fact, |c| {
        c.away_in(15 * MIN, 6 * HOUR)
            .then(|| ("Back already?".to_owned(), Some(c.last_played())))
    }),
    ("away-day", Tier::Fact, |c| {
        c.away_in(DAY, 2 * DAY)
            .then(|| ("Back for more.".to_owned(), Some(c.last_played())))
    }),
    ("away-days", Tier::Fact, |c| {
        c.away_in(2 * DAY, 7 * DAY)
            .then(|| ("Good to see you again.".to_owned(), Some(c.last_played())))
    }),
    // Today, and two days running.
    ("today-again", Tier::Fact, |c| {
        c.played()
            .filter(|p| (60..3 * HOUR).contains(&p.today_secs))?;
        say("Round two.", c.today())
    }),
    ("today-big", Tier::Fact, |c| {
        c.played().filter(|p| p.today_secs >= 3 * HOUR)?;
        say("Big day out.", c.today())
    }),
    ("streak-two", Tier::Fact, |c| {
        c.played().filter(|p| p.streak == 2 && p.streak_today)?;
        say(
            "Two days running.",
            Some("Played yesterday and today".to_owned()),
        )
    }),
    // The last session.
    ("session-long", Tier::Fact, |c| {
        (c.f.last_session >= 2 * HOUR).then(|| {
            (
                "That was a long one.".to_owned(),
                Some(format!(
                    "Your last session ran {}",
                    fmt::play_time(c.f.last_session)
                )),
            )
        })
    }),
    ("session-short", Tier::Fact, |c| {
        (MIN..=10 * MIN).contains(&c.f.last_session).then(|| {
            (
                "Short one last time.".to_owned(),
                Some(format!(
                    "Your last session ran {}",
                    fmt::play_time(c.f.last_session)
                )),
            )
        })
    }),
    // Play time and sessions.
    ("hours-clock", Tier::Fact, |c| {
        (c.f.play_seconds >= HOUR && c.f.sessions > 0).then(|| {
            (
                format!("{} on the clock.", fmt::play_time(c.f.play_seconds)),
                Some(format!(
                    "Over {} sessions",
                    fmt::count(u64::from(c.f.sessions))
                )),
            )
        })
    }),
    ("regular", Tier::Fact, |c| {
        (c.f.sessions >= 50).then(|| {
            (
                "A regular here.".to_owned(),
                Some(format!(
                    "{} sessions so far",
                    fmt::count(u64::from(c.f.sessions))
                )),
            )
        })
    }),
    // The last run.
    ("fps-last", Tier::Fact, |c| {
        let a = c.avg?;
        say(
            &format!("Last run: {a:.0} fps."),
            Some(match c.low {
                Some(l) => format!("{a:.1} fps average  ·  1% low {l:.1} fps"),
                None => format!("{a:.1} fps average"),
            }),
        )
    }),
    ("fps-up", Tier::Fact, |c| {
        let (a, p) = (c.avg?, c.prev?);
        let up = (a / p - 1.0) * 100.0;
        (up >= 3.0).then(|| {
            (
                "Faster than last time.".to_owned(),
                Some(format!("{a:.1} fps average, up {up:.0}% on the run before")),
            )
        })
    }),
    ("fps-steady", Tier::Fact, |c| {
        let (a, l) = (c.avg?, c.low?);
        (l <= a && l / a >= 0.75).then(|| {
            (
                "Smooth last time.".to_owned(),
                Some(format!("1% low {l:.1} fps on a {a:.1} fps average")),
            )
        })
    }),
    ("fps-high", Tier::Fact, |c| {
        let a = c.avg.filter(|a| *a >= 100.0)?;
        say(
            "Triple digits.",
            Some(format!("Your last run averaged {a:.1} fps")),
        )
    }),
    // The card.
    ("card-ready", Tier::Fact, |c| {
        let card = c.f.card.as_ref()?;
        say(&format!("{card}, standing by."), c.card_details())
    }),
    ("card-memory", Tier::Fact, |c| {
        let card = c.f.card.as_ref().filter(|_| c.f.vram_gb >= 12)?;
        say(
            &format!("{} GB of video memory.", c.f.vram_gb),
            Some(card.clone()),
        )
    }),
    ("all-set", Tier::Fact, |c| {
        (c.f.ready && c.f.shaders == Shaders::Ready && c.f.game_found).then(|| {
            (
                "All set.".to_owned(),
                Some("Game found, shaders ready".to_owned()),
            )
        })
    }),
    // The time of day (on the PC's clock).
    ("tod-early", Tier::Fact, |c| {
        if c.hour_in(5, 7) {
            plain(c, "Early start.")
        } else {
            None
        }
    }),
    ("tod-morning", Tier::Fact, |c| {
        if c.hour_in(5, 12) {
            plain(c, "Good morning.")
        } else {
            None
        }
    }),
    ("tod-cruise", Tier::Fact, |c| {
        if c.hour_in(6, 12) {
            plain(c, "Morning cruise?")
        } else {
            None
        }
    }),
    ("tod-lunch", Tier::Fact, |c| {
        if c.hour_in(12, 14) {
            plain(c, "Lunch break drive?")
        } else {
            None
        }
    }),
    ("tod-afternoon", Tier::Fact, |c| {
        if c.hour_in(12, 17) {
            plain(c, "Good afternoon.")
        } else {
            None
        }
    }),
    ("tod-drive", Tier::Fact, |c| {
        if c.hour_in(13, 17) {
            plain(c, "Afternoon drive?")
        } else {
            None
        }
    }),
    ("tod-evening", Tier::Fact, |c| {
        if c.hour_in(17, 22) {
            plain(c, "Good evening.")
        } else {
            None
        }
    }),
    ("tod-sunset", Tier::Fact, |c| {
        if c.hour_in(17, 20) {
            plain(c, "Sunset drive?")
        } else {
            None
        }
    }),
    ("tod-lights", Tier::Fact, |c| {
        if c.hour_in(20, 24) || c.hour_in(0, 1) {
            plain(c, "The city lights are on.")
        } else {
            None
        }
    }),
    ("tod-night", Tier::Fact, |c| {
        if c.hour_in(21, 24) || c.hour_in(0, 3) {
            plain(c, "Night shift.")
        } else {
            None
        }
    }),
    ("tod-late", Tier::Fact, |c| {
        if c.hour_in(0, 4) {
            plain(c, "Late one tonight.")
        } else {
            None
        }
    }),
    ("tod-small", Tier::Fact, |c| {
        if c.hour_in(2, 5) {
            plain(c, "The small hours.")
        } else {
            None
        }
    }),
    // The day of the week.
    ("wk-friday", Tier::Fact, |c| {
        if c.weekday(4) && c.hour_in(17, 24) {
            plain(c, "Friday night. Finally.")
        } else {
            None
        }
    }),
    ("wk-weekend", Tier::Fact, |c| {
        if c.weekday(5) || c.weekday(6) {
            plain(c, "Weekend mode.")
        } else {
            None
        }
    }),
    ("wk-saturday", Tier::Fact, |c| {
        if c.weekday(5) {
            plain(c, "Saturday cruise.")
        } else {
            None
        }
    }),
    ("wk-sunday", Tier::Fact, |c| {
        if c.weekday(6) {
            plain(c, "Sunday drive.")
        } else {
            None
        }
    }),
    ("wk-monday", Tier::Fact, |c| {
        if c.weekday(0) {
            plain(c, "New week, same streets.")
        } else {
            None
        }
    }),
    // No fact of their own.
    ("hi-back", Tier::Plain, |c| plain(c, "Welcome back.")),
    ("hi-good", Tier::Plain, |c| plain(c, "Good to see you.")),
    ("hi-seat", Tier::Plain, |c| {
        plain(c, "Back in the driver's seat.")
    }),
    ("hi-engines", Tier::Plain, |c| plain(c, "Engines on.")),
    ("hi-roll", Tier::Plain, |c| plain(c, "Let's roll.")),
    ("hi-ready", Tier::Plain, |c| plain(c, "Ready when you are.")),
    ("hi-neon", Tier::Plain, |c| plain(c, "The neon's on.")),
    ("hi-keys", Tier::Plain, |c| plain(c, "Keys in, lights on.")),
    ("hi-again", Tier::Plain, |c| plain(c, "Hello again.")),
    ("hi-strip", Tier::Plain, |c| plain(c, "Back on the strip.")),
    ("hi-waiting", Tier::Plain, |c| {
        plain(c, "The city's waiting.")
    }),
];

/// How many greetings there are in all.
#[cfg(test)]
pub fn count() -> usize {
    POOL.len()
}

/// Every id of the pool, in its order.
#[cfg(test)]
pub fn ids() -> impl Iterator<Item = &'static str> {
    POOL.iter().map(|l| l.0)
}

/// Every greeting this start could say, with its tier.
pub fn eligible(f: &Facts) -> Vec<(Tier, Said)> {
    let c = Ctx::new(f);
    POOL.iter()
        .filter(|(_, tier, _)| (*tier == Tier::First) == f.first_start)
        .filter_map(|(id, tier, line)| {
            line(&c).map(|(title, line)| (*tier, Said { id, title, line }))
        })
        .collect()
}

/// This start's greeting: on a first start one of the first-start lines;
/// else something new or rare when there is one not said lately, else a
/// line of this start's facts (three times as likely as one that states
/// none), never one of `recent` (newest last) while another is eligible;
/// when all were said lately, the one said longest ago. `seed` picks among
/// equals.
pub fn pick(f: &Facts, recent: &[String], seed: u64) -> Said {
    let all = eligible(f);
    let fresh = |s: &Said| !recent.iter().any(|r| r == s.id);
    let choose = |weight: &dyn Fn(Tier) -> u32| -> Option<Said> {
        let weights: Vec<u32> = all
            .iter()
            .map(|(t, s)| if fresh(s) { weight(*t) } else { 0 })
            .collect();
        super::weighted(&weights, seed).map(|i| all[i].1.clone())
    };
    let picked = if f.first_start {
        choose(&|_| 1)
    } else {
        choose(&|t| u32::from(t == Tier::Event)).or_else(|| {
            choose(&|t| match t {
                Tier::Fact => 3,
                Tier::Plain => 1,
                _ => 0,
            })
        })
    };
    picked
        .or_else(|| {
            // Everything eligible was said lately: the one said longest ago.
            all.iter()
                .min_by_key(|(_, s)| recent.iter().position(|r| r == s.id).unwrap_or(usize::MAX))
                .map(|(_, s)| s.clone())
        })
        .unwrap_or_else(|| Said {
            id: "hi-back",
            title: super::title(f).to_owned(),
            line: None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::played::Played;

    // Tuesday 15 Dec 2026, 20:00 UTC.
    const NOW: u64 = 1_797_364_800;

    fn back() -> Facts {
        Facts {
            first_start: false,
            now: NOW,
            last_played: NOW - 7_300,
            play_seconds: 45_780,
            sessions: 23,
            card: Some("Radeon RX 9070 XT".into()),
            vram_gb: 16,
            refresh_hz: Some(165),
            driver: Some(0x0020_0000_5209_232d),
            build: Some("abc123".into()),
            seen: super::super::seen(Some(0x0020_0000_5209_232d), Some("abc123")),
            last_run: Some((104.23, 71.31)),
            game_found: true,
            saves: Some(1),
            shaders: Shaders::Ready,
            ready: true,
            ..Facts::default()
        }
    }

    /// Nothing known but that it is not a first start.
    fn bare() -> Facts {
        Facts {
            first_start: false,
            ..Facts::default()
        }
    }

    fn said(f: &Facts) -> Vec<&'static str> {
        eligible(f).into_iter().map(|(_, s)| s.id).collect()
    }

    #[test]
    fn the_local_clock_knows_the_hour_the_weekday_and_the_date() {
        assert_eq!(
            local(NOW, 0),
            Some(Local {
                hour: 20,
                weekday: 1,
                month: 12,
                day: 15
            })
        );
        // Five hours behind: 15:00 the same day; nine ahead: 05:00 on Wednesday the 16th.
        assert_eq!(local(NOW, -5 * 3_600).map(|l| l.hour), Some(15));
        assert_eq!(
            local(NOW, 9 * 3_600),
            Some(Local {
                hour: 5,
                weekday: 2,
                month: 12,
                day: 16
            })
        );
        assert_eq!(local(0, 0), None);
        // 1 Jan 1970 was a Thursday; 29 Feb 2024 existed.
        assert_eq!(
            local(1, 0),
            Some(Local {
                hour: 0,
                weekday: 3,
                month: 1,
                day: 1
            })
        );
        assert_eq!(
            local(1_709_208_000, 0).map(|l| (l.month, l.day)),
            Some((2, 29))
        );
    }

    #[test]
    fn the_pool_is_large_its_ids_are_unique_and_kept_safely() {
        assert!(count() >= 60, "{}", count());
        let mut ids: Vec<_> = ids().collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "an id is used twice");
        for id in ids {
            let mut r = super::super::Recent::default();
            r.note(Some(id), None);
            assert_eq!(r.lines, vec![id.to_owned()], "{id} would not be kept");
        }
    }

    #[test]
    fn titles_are_short_in_sentence_case_and_lines_never_end_in_a_stop() {
        // Every line of the pool, made eligible by facts that cover them all
        // over a week of starts at every hour.
        let mut seen = std::collections::BTreeSet::new();
        let mut first = back();
        first.first_start = true;
        let played = Some(Played {
            today_secs: 4 * 3_600,
            week_secs: 0,
            streak: 8,
            streak_today: true,
        });
        for day in 0..7u64 {
            for hour in 0..24u64 {
                for f in [
                    Facts {
                        now: NOW + day * DAY + hour * 3_600,
                        played,
                        last_session: 3 * 3_600,
                        previous_run: Some(90.0),
                        ..back()
                    },
                    Facts {
                        now: NOW + day * DAY + hour * 3_600,
                        ..first.clone()
                    },
                ] {
                    for (_, s) in eligible(&f) {
                        assert!(s.title.len() <= 34, "{}: {}", s.id, s.title);
                        assert!(
                            s.title
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit()),
                            "{}",
                            s.title
                        );
                        assert!(
                            s.title.ends_with('.') || s.title.ends_with('?'),
                            "{}",
                            s.title
                        );
                        if let Some(l) = &s.line {
                            assert!(!l.ends_with('.') && l.len() <= 64, "{}: {l}", s.id);
                        }
                        seen.insert(s.id);
                    }
                }
            }
        }
        // All but the rare ones were reached by the loop.
        let unreached: Vec<_> = ids().filter(|id| !seen.contains(id)).collect();
        for id in &unreached {
            assert!(
                id.starts_with("new-")
                    || id.starts_with("crash-")
                    || id.starts_with("yesterday-")
                    || *id == "late-night"
                    || id.starts_with("away-")
                    || id.starts_with("day-")
                    || id.ends_with("-mark")
                    || matches!(
                        *id,
                        "streak-run"
                            | "streak-two"
                            | "today-again"
                            | "session-short"
                            | "regular"
                            | "fps-steady"
                    ),
                "{id} is never eligible"
            );
        }
    }

    #[test]
    fn a_line_that_states_a_fact_is_never_said_without_it() {
        // Nothing known: only the lines that state no fact, each carrying
        // no fact under it either.
        for (tier, s) in eligible(&bare()) {
            assert_eq!(tier, Tier::Plain, "{} said with nothing known", s.id);
            assert_eq!(s.line, None, "{}", s.id);
        }
        // No run kept: nothing in frames a second.
        let no_run = Facts {
            last_run: None,
            ..back()
        };
        assert!(
            eligible(&no_run)
                .iter()
                .all(|(_, s)| !s.title.contains("fps")
                    && !s.line.as_deref().unwrap_or("").contains("fps"))
        );
        assert!(!said(&no_run).iter().any(|id| id.starts_with("fps-")));
        // A run that is not a number is not said either.
        for run in [(f64::NAN, 50.0), (0.0, 0.0), (f64::INFINITY, 1.0)] {
            assert!(
                !said(&Facts {
                    last_run: Some(run),
                    ..back()
                })
                .iter()
                .any(|id| id.starts_with("fps-")),
                "{run:?}"
            );
        }
        // No card: no card line; no runs: no streak or today.
        let plain = Facts {
            card: None,
            played: None,
            ..back()
        };
        assert!(!said(&plain).iter().any(|id| id.starts_with("card-")
            || id.starts_with("streak")
            || id.starts_with("today")));
        // Not known what the last start saw: nothing new is claimed.
        let unknown = Facts {
            seen: String::new(),
            ..back()
        };
        assert!(!said(&unknown).iter().any(|id| id.starts_with("new-")));
        // A clock that is not set: no time of day, no weekday, no date.
        let no_clock = Facts { now: 0, ..back() };
        assert!(
            !said(&no_clock).iter().any(|id| id.starts_with("tod-")
                || id.starts_with("wk-")
                || id.starts_with("day-"))
        );
        // A clock that went back is not a break.
        let skew = Facts {
            last_played: NOW + 500,
            ..back()
        };
        assert!(!said(&skew).iter().any(|id| id.starts_with("away-")));
    }

    #[test]
    fn each_line_says_the_real_figure() {
        let f = Facts {
            played: Some(Played {
                today_secs: 3_900,
                week_secs: 0,
                streak: 4,
                streak_today: true,
            }),
            previous_run: Some(96.0),
            last_session: 9_660,
            ..back()
        };
        let got: std::collections::HashMap<_, _> =
            eligible(&f).into_iter().map(|(_, s)| (s.id, s)).collect();
        let line = |id: &str| got[id].line.clone().unwrap_or_default();
        assert_eq!(got["streak-today"].title, "4 days running.");
        assert_eq!(line("streak-today"), "Played today: 1 h 05 min");
        assert_eq!(got["fps-last"].title, "Last run: 104 fps.");
        assert_eq!(line("fps-last"), "104.2 fps average  ·  1% low 71.3 fps");
        assert_eq!(line("fps-up"), "104.2 fps average, up 9% on the run before");
        assert_eq!(line("session-long"), "Your last session ran 2 h 41 min");
        assert_eq!(got["hours-clock"].title, "12 h 43 min on the clock.");
        assert_eq!(got["card-ready"].title, "Radeon RX 9070 XT, standing by.");
        assert_eq!(line("card-ready"), "16 GB  ·  165 Hz");
        // 20:00 on a Tuesday.
        assert!(
            got.contains_key("tod-evening")
                && got.contains_key("tod-lights")
                && !got.contains_key("tod-morning")
        );
        assert!(!got.contains_key("wk-weekend") && !got.contains_key("wk-friday"));
        // A line of its own fact carries none other; a plain one the most telling.
        assert_eq!(line("hi-roll"), "Your last run averaged 104.2 fps");
        // Slower than the run before: no "faster".
        assert!(
            !said(&Facts {
                previous_run: Some(110.0),
                ..back()
            })
            .contains(&"fps-up")
        );
    }

    #[test]
    fn a_crash_a_long_day_and_a_late_night_are_said_as_they_were() {
        // Played until 01:40 local, the session 3 h 12 min, and it is 20:00.
        let closed = NOW - 18 * 3_600 - 20 * 60;
        let f = Facts {
            last_played: closed,
            last_session: 3 * 3_600 + 12 * 60,
            ..back()
        };
        let got: std::collections::HashMap<_, _> =
            eligible(&f).into_iter().map(|(_, s)| (s.id, s)).collect();
        assert_eq!(
            got["late-night"].line.as_deref(),
            Some("The game closed at 01:40")
        );
        // It closed after midnight today: not "yesterday".
        assert!(!got.contains_key("yesterday-long"));
        // Closed at 22:00 yesterday, long: "yesterday", not late.
        let f = Facts {
            last_played: NOW - 22 * 3_600,
            last_session: 3 * 3_600 + 12 * 60,
            ..back()
        };
        let got: std::collections::HashMap<_, _> =
            eligible(&f).into_iter().map(|(_, s)| (s.id, s)).collect();
        assert_eq!(
            got["yesterday-long"].line.as_deref(),
            Some("You played 3 h 12 min in one go")
        );
        assert!(!got.contains_key("late-night"));
        // Closed at 23:30 yesterday but it is 00:30 now: not "last night".
        let f = Facts {
            now: NOW + 4 * 3_600 + 30 * 60,
            last_played: NOW + 3 * 3_600 + 30 * 60,
            ..back()
        };
        assert!(!said(&f).contains(&"late-night"));
        // A crash: what it said, as an event, only when known.
        assert!(!said(&back()).iter().any(|id| id.starts_with("crash-")));
        let crash = Facts {
            crashed: Some(12 * 60 + 5),
            ..back()
        };
        let got: std::collections::HashMap<_, _> =
            eligible(&crash).into_iter().map(|(_, s)| (s.id, s)).collect();
        assert_eq!(
            got["crash-again"].line.as_deref(),
            Some("The last run crashed 12 min in")
        );
        for seed in 0..20 {
            assert!(pick(&crash, &[], seed).id.starts_with("crash-"));
        }
        let early = Facts {
            crashed: Some(20),
            ..back()
        };
        let got: std::collections::HashMap<_, _> =
            eligible(&early).into_iter().map(|(_, s)| (s.id, s)).collect();
        assert_eq!(
            got["crash-back"].line.as_deref(),
            Some("The last run ended in a crash")
        );
    }

    #[test]
    fn what_is_new_and_rare_comes_first() {
        let build = Facts {
            seen: super::super::seen(Some(0x0020_0000_5209_232d), Some("old")),
            news: Some("Glass on every page".into()),
            ..back()
        };
        for seed in 0..20 {
            let s = pick(&build, &[], seed);
            assert!(s.id.starts_with("new-build"), "{seed}: {s:?}");
            assert_eq!(s.line.as_deref(), Some("New: Glass on every page"));
        }
        // Said lately, both of them: something else.
        let recent = vec!["new-build".to_owned(), "new-build-b".to_owned()];
        assert!(!pick(&build, &recent, 3).id.starts_with("new-"));
        // A month away.
        let away = Facts {
            last_played: NOW - 40 * DAY,
            ..back()
        };
        let s = pick(&away, &[], 1);
        assert!(s.id.starts_with("away-long"), "{s:?}");
        assert_eq!(s.line.as_deref(), Some("Last played 5 weeks ago"));
        // Going past 50 hours in the last session.
        let mark = Facts {
            play_seconds: 50 * 3_600 + 600,
            last_session: 3_000,
            ..back()
        };
        assert!(said(&mark).contains(&"hours-mark"));
        let mark = pick(
            &Facts {
                seen: String::new(),
                ..mark
            },
            &[],
            0,
        );
        assert_eq!(mark.title, "50 hours in.");
        // Not past it in that session: no mark.
        assert!(
            !said(&Facts {
                play_seconds: 50 * 3_600 + 600,
                last_session: 300,
                ..back()
            })
            .contains(&"hours-mark")
        );
    }

    #[test]
    fn a_first_start_only_says_first_start_lines() {
        let f = Facts {
            first_start: true,
            ..back()
        };
        for seed in 0..30 {
            let s = pick(&f, &[], seed);
            assert!(s.id.starts_with("first-"), "{s:?}");
            assert_eq!(s.line.as_deref(), Some("Found: Radeon RX 9070 XT, 16 GB"));
        }
        let nothing = Facts {
            first_start: true,
            card: None,
            game_found: false,
            ..Facts::default()
        };
        assert_eq!(
            pick(&nothing, &[], 0).line.as_deref(),
            Some("Looking for the game on your drives")
        );
        // And a later start never does.
        assert!(!said(&back()).iter().any(|id| id.starts_with("first-")));
    }

    #[test]
    fn a_line_is_not_said_again_while_it_is_among_the_recent_ones() {
        let f = back();
        let mut recent = super::super::Recent::default();
        let mut last_ids = Vec::new();
        for start in 0..200u64 {
            let s = pick(&f, &recent.lines, super::super::seed(NOW + start, 0));
            let eligible = eligible(&f).len();
            // With more eligible lines than are kept, none of the kept repeats.
            if eligible > super::super::LINES_KEPT {
                assert!(
                    !recent.lines.contains(&s.id.to_owned()),
                    "{start}: {} repeated",
                    s.id
                );
            }
            recent.note(Some(s.id), None);
            last_ids.push(s.id);
        }
        // Over many starts most of what can be said is said.
        last_ids.sort_unstable();
        last_ids.dedup();
        assert!(last_ids.len() >= 15, "{last_ids:?}");
        // With every eligible line said lately, the one said longest ago.
        let all: Vec<String> = said(&bare()).into_iter().map(str::to_owned).collect();
        let s = pick(&bare(), &all, 7);
        assert_eq!(s.id, all[0]);
    }
}
