//! The player's own play, for the Play page's hero in Glass: how long the
//! game has been played through ViceLarp, day by day for the last
//! [`DAYS_KEPT`] days, the longest session, and the real facts around it
//! (the last run's figures, the newest save, the shaders). Nothing here is
//! estimated: what is not known is left out, and the hero says what to do
//! instead.
//!
//! The total, the sessions and the last end are the launcher's own
//! (`play_seconds`, `sessions`, `last_played` in `launcher.ini`'s `[stats]`),
//! counted at each run's end since the launcher began to keep them. The
//! [`Tally`] adds what they lack, in the same section: the seconds of each
//! local day, the longest session and when the counting began. Each run is
//! counted into it once, by its session number (`counted_runs`); the first
//! start after the update seeds it from the runs kept on disk, and only from
//! an unbroken line of them up to the newest, so no day reads as played
//! less than it was. The hero then says "since" that day.

use std::path::Path;

use crate::played::day;
use crate::runs::Run;

/// Days of play kept, each a line in `launcher.ini`.
pub const DAYS_KEPT: usize = 14;

/// Days in the hero's strip.
pub const STRIP_DAYS: usize = 7;

/// A highlight's value where how long is not known.
pub const UNKNOWN: &str = "Unknown";

const DAY: i64 = 86_400;

/// The day-by-day tally, as `launcher.ini` keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    /// When the day-by-day counting began, seconds since 1970 (0: not yet
    /// seeded).
    pub since: u64,
    /// When the first session started, if the tally saw it (0: not known,
    /// as for a launcher that counted before the tally).
    pub first_played: u64,
    /// The longest session counted, in seconds.
    pub longest: u64,
    /// The session number of the newest run counted: a run at or under it
    /// is not counted again.
    pub counted: u32,
    /// Seconds played on each local day (days since 1970), oldest first,
    /// the last [`DAYS_KEPT`] days at most.
    pub days: Vec<(i64, u64)>,
}

/// The seconds of `start` to `end` on each local day they cover.
pub fn split(start: u64, end: u64, offset: i64) -> Vec<(i64, u64)> {
    let mut out = Vec::new();
    if end <= start {
        return out;
    }
    let mut at = start;
    while at < end {
        let d = day(at, offset);
        let next = ((d + 1) * DAY - offset).max(at as i64 + 1) as u64;
        let to = next.min(end);
        out.push((d, to - at));
        at = to;
    }
    out
}

impl Tally {
    /// Counts the run numbered `number` (the launcher's session count at
    /// its end), played from `start` to `end`: once only. Gives whether it
    /// was counted.
    pub fn add(&mut self, number: u32, start: u64, end: u64, offset: i64) -> bool {
        if number == 0 || number <= self.counted || end < start {
            return false;
        }
        self.counted = number;
        if self.since == 0 {
            self.since = start;
        }
        if number == 1 && self.first_played == 0 {
            self.first_played = start;
        }
        self.longest = self.longest.max(end - start);
        for (day, secs) in split(start, end, offset) {
            match self.days.iter_mut().find(|(d, _)| *d == day) {
                Some((_, s)) => *s += secs,
                None => self.days.push((day, secs)),
            }
        }
        self.trim(day(end, offset));
        true
    }

    /// Keeps the last [`DAYS_KEPT`] days up to `today`, oldest first.
    pub fn trim(&mut self, today: i64) {
        self.days.sort_by_key(|(d, _)| *d);
        self.days.retain(|(d, _)| *d > today - DAYS_KEPT as i64);
        let extra = self.days.len().saturating_sub(DAYS_KEPT);
        self.days.drain(..extra);
    }

    /// The first start after the update: the tally begins with the runs
    /// kept on disk, but only those in an unbroken line of session numbers
    /// down from the newest (`sessions`), each with its played time, so the
    /// days it covers are whole. With none, it begins `now`. Done once.
    pub fn seed(&mut self, runs: &[Run], sessions: u32, now: u64, offset: i64) {
        if self.since != 0 {
            return;
        }
        let mut chain: Vec<&Run> = Vec::new();
        let mut want = sessions;
        while want > 0 {
            match runs.iter().find(|r| r.number == want) {
                Some(r) if r.seconds > 0 && r.ended >= r.seconds && r.ended <= now => chain.push(r),
                _ => break,
            }
            want -= 1;
        }
        for r in chain.iter().rev() {
            self.add(r.number, r.ended - r.seconds, r.ended, offset);
        }
        if chain.is_empty() {
            self.since = now;
        }
        self.counted = self.counted.max(sessions);
        self.trim(day(now, offset));
    }

    /// Seconds played on `day`.
    pub fn on(&self, day: i64) -> u64 {
        self.days.iter().find(|(d, _)| *d == day).map_or(0, |(_, s)| *s)
    }

    /// The last [`STRIP_DAYS`] days up to `today`, oldest first: the
    /// seconds played, or none for a day before the counting began.
    pub fn strip(&self, today: i64, offset: i64) -> [Option<u64>; STRIP_DAYS] {
        let first = if self.since == 0 { today + 1 } else { day(self.since, offset) };
        std::array::from_fn(|i| {
            let d = today - (STRIP_DAYS - 1 - i) as i64;
            (d >= first).then(|| self.on(d))
        })
    }

    /// [`Tally::strip`], with a day from before the counting began that a
    /// kept run (`runs`: `(ended, seconds)`, as [`Tally::as_runs`] gives
    /// them) shows as played filled in; a day no kept run names stays not
    /// known.
    pub fn strip_with(&self, runs: &[(u64, u64)], today: i64, offset: i64) -> [Option<u64>; STRIP_DAYS] {
        let mut strip = self.strip(today, offset);
        for (i, cell) in strip.iter_mut().enumerate().filter(|(_, c)| c.is_none()) {
            let d = today - (STRIP_DAYS - 1 - i) as i64;
            let secs: u64 = runs.iter().filter(|(e, _)| *e > 0 && day(*e, offset) == d).map(|(_, s)| s).sum();
            if secs > 0 {
                *cell = Some(secs);
            }
        }
        strip
    }

    /// Seconds played in the last [`STRIP_DAYS`] days up to `today`, by the
    /// tally alone (the hero's figure adds the runs kept from before it:
    /// `crate::played::Played::week_secs`).
    #[cfg(test)]
    pub fn week(&self, today: i64) -> u64 {
        self.days.iter().filter(|(d, _)| *d > today - STRIP_DAYS as i64 && *d <= today).map(|(_, s)| s).sum()
    }

    /// Each day as `crate::played` reads runs, `(when, seconds)`: the
    /// tally's days from when it began, and before that the kept runs, so
    /// "Played today" and the days in a row read as they did, with every
    /// run since the tally began counted.
    pub fn as_runs(&self, runs: &[Run], offset: i64) -> Vec<(u64, u64)> {
        let first = if self.since == 0 { i64::MAX } else { day(self.since, offset) };
        let mut out: Vec<(u64, u64)> = runs.iter().filter(|r| r.ended > 0 && day(r.ended, offset) < first).map(|r| (r.ended, r.seconds)).collect();
        out.extend(self.days.iter().filter(|(_, s)| *s > 0).map(|(d, s)| ((d * DAY - offset + 1).max(1) as u64, *s)));
        out
    }

    /// The days as `launcher.ini` keeps them: `played_day=<day>:<secs>`.
    pub fn day_lines(&self) -> impl Iterator<Item = String> + '_ {
        self.days.iter().map(|(d, s)| format!("{d}:{s}"))
    }

    /// One `played_day` value read back (none for a broken one).
    pub fn parse_day(value: &str) -> Option<(i64, u64)> {
        let (d, s) = value.split_once(':')?;
        let (d, s) = (d.trim().parse::<i64>().ok()?, s.trim().parse::<u64>().ok()?);
        // A day of more than a day's seconds is not one.
        (d > 0 && s <= DAY as u64).then_some((d, s))
    }

    /// Adds a day read back; past [`DAYS_KEPT`] the oldest go.
    pub fn keep_day(&mut self, day: (i64, u64)) {
        match self.days.iter_mut().find(|(d, _)| *d == day.0) {
            Some(slot) => slot.1 = day.1,
            None => self.days.push(day),
        }
        let newest = self.days.iter().map(|(d, _)| *d).max().unwrap_or(day.0);
        self.trim(newest);
    }
}

/// Hours and minutes of `secs`.
pub fn hours_minutes(secs: u64) -> (u64, u64) {
    (secs / 3600, secs / 60 % 60)
}

/// The big figure in words, `126 h 4 m` (`42 m` under an hour): its
/// hover, and the hours past 99 that `crate::fmt::play_time` rounds off.
pub fn hm(secs: u64) -> String {
    match hours_minutes(secs) {
        (0, m) => format!("{m} m"),
        (h, m) => format!("{h} h {m} m"),
    }
}

/// "14 Dec": the day `at` falls on, short.
pub fn short_date(at: u64, offset: i64) -> String {
    let date = fmt_date_of(at, offset);
    date.rsplit_once(' ').map_or(date.clone(), |(d, _)| d.to_owned())
}

fn fmt_date_of(at: u64, offset: i64) -> String {
    crate::fmt::date((at as i64 + offset).max(0) as u64)
}

/// The weekday's initial of a day (days since 1970: 1 Jan 1970 was a
/// Thursday).
pub fn weekday_initial(day: i64) -> &'static str {
    ["T", "F", "S", "S", "M", "T", "W"][day.rem_euclid(7) as usize]
}

/// The weekday's name, for a bar's note.
pub fn weekday_name(day: i64) -> &'static str {
    ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][day.rem_euclid(7) as usize]
}

/// A bar's note in the hero's week: its day and what was played then.
pub fn day_note(day: i64, today: i64, secs: Option<u64>) -> String {
    let name = match today - day {
        0 => "Today",
        1 => "Yesterday",
        _ => weekday_name(day),
    };
    match secs {
        None => format!("{name}: before the counting began"),
        Some(s) if s < 60 => format!("{name}: not played"),
        Some(s) => format!("{name}: {} played", crate::fmt::play_time(s)),
    }
}

// ------------------------------------------------------------ the facts ---

/// The newest save file under a data folder: its name and when it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    pub name: String,
    pub at: u64,
}

/// The newest file under each title's `saves` folder in `data` (two
/// folders deep at most): read once as the page appears, never while the
/// game runs.
pub fn newest_save(data: &Path) -> Option<Save> {
    let mut best: Option<Save> = None;
    for (_, saves) in crate::saves::titles_with_saves(data) {
        let mut stack = vec![(saves, 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for e in entries.flatten().take(512) {
                let Ok(meta) = e.metadata() else { continue };
                if meta.is_dir() {
                    if depth < 2 {
                        stack.push((e.path(), depth + 1));
                    }
                    continue;
                }
                let at = meta
                    .modified()
                    .ok()
                    .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                if at > 0 && best.as_ref().is_none_or(|b| at > b.at) {
                    let name = e.file_name().to_string_lossy().into_owned();
                    best = Some(Save { name, at });
                }
            }
        }
    }
    best
}

/// A save's name as the hero shows it: without its extension, short.
pub fn save_name(name: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && ext.len() <= 5 => s,
        _ => name,
    };
    let mut s: String = stem.chars().filter(|c| !c.is_control()).take(28).collect();
    if stem.chars().count() > 28 {
        s.push('…');
    }
    s
}

/// What the shaders are, as one of the hero's rows says it (none while
/// nothing is known).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderState {
    Ready,
    Checking,
    Preparing,
    OutOfDate,
    Never,
}

impl ShaderState {
    pub fn of(s: &crate::readysum::Shaders) -> Option<ShaderState> {
        use crate::readysum::Shaders as S;
        match s {
            S::Ready => Some(Self::Ready),
            S::Checking => Some(Self::Checking),
            S::Preparing => Some(Self::Preparing),
            S::Stale(_) => Some(Self::OutOfDate),
            S::Never => Some(Self::Never),
            S::Unknown | S::NotChecked | S::Failed(_) => None,
        }
    }

    /// Whether "Prepare shaders" is worth offering.
    pub fn wants_prep(self) -> bool {
        matches!(self, Self::OutOfDate | Self::Never)
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Ready => "Prepared for this build and driver",
            Self::Checking => "Checking…",
            Self::Preparing => "Preparing…",
            Self::OutOfDate => "Out of date: prepare them before you play",
            Self::Never => "Not prepared yet",
        }
    }
}

/// Everything the hero's facts are made from.
#[derive(Debug, Clone, Default)]
pub struct Facts<'a> {
    pub now: u64,
    pub sessions: u32,
    pub last_played: u64,
    pub last_run: Option<&'a Run>,
    /// The next run's profile, upscaler and frame generation, in words.
    pub setup: Vec<String>,
    pub save: Option<Save>,
    pub shaders: Option<ShaderState>,
    /// The shader cache on disk, its bytes and files, once counted.
    pub cache: Option<(u64, u64)>,
}

/// Which of the hero's facts a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    LastPlayed,
    LastRun,
    Setup,
    Save,
    Shaders,
}

/// One of the hero's facts: what, its value, and a line under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub kind: Kind,
    pub label: &'static str,
    pub value: String,
    pub detail: String,
    /// It needs a look (the shaders out of date).
    pub warn: bool,
}

/// The hero's facts, each only where its data is there (the longest
/// session is one of the time panel's [`highlights`]).
pub fn facts(f: &Facts) -> Vec<Fact> {
    let mut out = Vec::new();
    let mut push = |kind, label, value: String, detail: String, warn| out.push(Fact { kind, label, value, detail, warn });
    if f.last_played > 0 && f.sessions > 0 {
        let runs = if f.sessions == 1 { "1 session".to_owned() } else { format!("{} sessions", crate::fmt::count(u64::from(f.sessions))) };
        push(Kind::LastPlayed, "Last played", crate::fmt::ago(f.last_played, f.now), runs, false);
    }
    if let Some(run) = f.last_run.filter(|r| r.report.average_fps > 0.0) {
        let r = &run.report;
        let mut detail = format!("1% low {:.0} fps", r.low1_fps);
        if run.seconds > 0 {
            detail.push_str(&format!(" · {} played", crate::fmt::play_time(run.seconds)));
        }
        push(Kind::LastRun, "Last run", format!("{:.0} fps average", r.average_fps), detail, false);
    }
    let setup: Vec<&str> = f.setup.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
    if let Some((first, rest)) = setup.split_first() {
        push(Kind::Setup, "Next run", (*first).to_owned(), rest.join(" · "), false);
    }
    if let Some(s) = &f.save {
        push(Kind::Save, "Newest save", save_name(&s.name), crate::fmt::ago(s.at, f.now), false);
    }
    // One row for the shaders: their state where it is known, the cache on
    // disk (the Play page's figure in Classic) in its line or on its own.
    let on_disk = f.cache.filter(|&(_, files)| files > 0).map(|(bytes, _)| format!("{} on disk", crate::fmt::bytes(bytes)));
    match (f.shaders, f.cache) {
        (Some(s), _) => {
            let value = if s == ShaderState::Ready { "Ready" } else if s.wants_prep() { "Need preparing" } else { "Busy" };
            let busy = matches!(s, ShaderState::Checking | ShaderState::Preparing);
            let detail = on_disk.filter(|_| !busy).unwrap_or_else(|| s.words().to_owned());
            push(Kind::Shaders, "Shaders", value.to_owned(), detail, s.wants_prep());
        }
        (None, Some((bytes, files))) if files > 0 => {
            let n = if files == 1 { "1 file".to_owned() } else { format!("{} files", crate::fmt::count(files)) };
            push(Kind::Shaders, "Shader cache", crate::fmt::bytes(bytes), format!("{n} on disk"), false);
        }
        (None, Some(_)) => push(Kind::Shaders, "Shader cache", "None yet".to_owned(), "Made as you play".to_owned(), false),
        (None, None) => {}
    }
    out
}

/// One of the figures under the hero's big one: what, and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub label: &'static str,
    pub value: String,
    /// The seconds behind a value that is a time (it counts up with the
    /// big figure); none for a date.
    pub secs: Option<u64>,
}

/// The figures under the big one, left to right: today's play, the last
/// seven days' (`week_secs`, with the runs kept from before the tally:
/// `crate::played::Played`), the longest session and the first day played
/// (or, when the first run came before the tally, since when it counts).
/// Where nothing is counted in the last seven days but the last run
/// (`last_played`) ended in them before the counting began, that figure
/// is "Unknown" rather than none played. Empty before the first run:
/// the panel then says what will show.
pub fn highlights(tally: &Tally, (today_secs, week_secs): (u64, u64), last_played: u64, today: i64, offset: i64) -> Vec<Highlight> {
    if tally.counted == 0 && tally.days.is_empty() && tally.longest == 0 {
        return Vec::new();
    }
    let time = |label, secs: u64| Highlight { label, value: hm(secs), secs: Some(secs) };
    let counted_from = if tally.since == 0 { today + 1 } else { day(tally.since, offset) };
    let unseen = week_secs == 0
        && last_played > 0
        && (today - (STRIP_DAYS as i64 - 1)..counted_from.min(today + 1)).contains(&day(last_played, offset));
    let mut out = vec![
        if today_secs >= 60 { time("Today", today_secs) } else { Highlight { label: "Today", value: "Not yet".to_owned(), secs: None } },
        if unseen { Highlight { label: "Last 7 days", value: UNKNOWN.to_owned(), secs: None } } else { time("Last 7 days", week_secs) },
    ];
    if tally.longest > 0 {
        out.push(time("Longest", tally.longest));
    }
    match (tally.first_played, tally.since) {
        (0, 0) => {}
        (0, since) => out.push(Highlight { label: "Since", value: short_date(since, offset), secs: None }),
        (first, _) => out.push(Highlight { label: "First run", value: short_date(first, offset), secs: None }),
    }
    out
}

/// What the hero's big figure says under it.
pub fn total_caption(sessions: u32, first_played: u64, offset: i64) -> String {
    let runs = match sessions {
        0 => return "Press Play: your time is counted from your first run".to_owned(),
        1 => "1 session".to_owned(),
        n => format!("{} sessions", crate::fmt::count(u64::from(n))),
    };
    if first_played > 0 {
        format!("Since {} · {runs}", short_date(first_played, offset))
    } else {
        format!("Through ViceLarp · {runs}")
    }
}

/// PREVIEW ONLY (`LARPCITY_PREVIEW_HERO`): a played-in tally for
/// screenshots, `played` (the default when set), `quiet` (played, but not
/// in the last seven days) or `fresh` (an empty launcher.ini's). The real
/// launcher has no such switch.
#[cfg(feature = "preview")]
pub fn preview_tally(now: u64, offset: i64) -> Option<(u64, u32, u64, Tally)> {
    let v = std::env::var("LARPCITY_PREVIEW_HERO").ok()?;
    if v.trim() == "fresh" {
        return Some((0, 0, 0, Tally { since: now, ..Tally::default() }));
    }
    let mut t = Tally { since: now - 12 * DAY as u64, first_played: now - 40 * DAY as u64, ..Tally::default() };
    if v.trim() == "quiet" {
        // Two evenings, ten and nine days ago.
        let end = now - 9 * DAY as u64 - 3600;
        t.add(1, end - DAY as u64 - 7200, end - DAY as u64, offset);
        t.add(2, end - 5400, end, offset);
        t.counted = 2;
        return Some((12_600, 2, now - 9 * DAY as u64, t));
    }
    // A week of evenings, two of them long.
    let evenings = [(6, 2 * 3600 + 14 * 60), (5, 48 * 60), (4, 0), (3, 3 * 3600 + 41 * 60), (2, 1 * 3600 + 5 * 60), (1, 0), (0, 2 * 3600 + 27 * 60)];
    let mut n = 0;
    for (ago, secs) in evenings {
        if secs == 0 {
            continue;
        }
        n += 1;
        let end = now - ago * DAY as u64 - 3600;
        t.add(n, end - secs, end, offset);
    }
    t.counted = 23;
    Some((454_440, 23, now - 3 * 3600, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::FrameReport;

    const NOW: u64 = 1_797_000_000; // 11 Dec 2026, a Friday afternoon (UTC)

    fn run(number: u32, ended: u64, seconds: u64) -> Run {
        Run {
            number,
            ended,
            seconds,
            report: FrameReport { average_fps: 104.2, p99_ms: 14.1, low1_fps: 71.3, on_screen_fps: None, compiled: None, card_busy: None, card_at_limit: None, card_memory: None },
            switches: Vec::new(),
        }
    }

    #[test]
    fn hours_and_minutes_read_as_the_hero_shows_them() {
        assert_eq!(hm(126 * 3600 + 4 * 60 + 59), "126 h 4 m");
        assert_eq!(hm(42 * 60), "42 m");
        assert_eq!(hm(0), "0 m");
        assert_eq!(hm(3600), "1 h 0 m");
        assert_eq!(hours_minutes(126 * 3600 + 4 * 60), (126, 4));
    }

    #[test]
    fn a_run_is_counted_once_and_split_across_midnight() {
        let mut t = Tally::default();
        let midnight = (day(NOW, 0) + 1) as u64 * 86_400;
        assert!(t.add(1, midnight - 1800, midnight + 600, 0));
        assert_eq!(t.days, vec![(day(NOW, 0), 1800), (day(NOW, 0) + 1, 600)]);
        assert_eq!((t.longest, t.counted, t.first_played, t.since), (2400, 1, midnight - 1800, midnight - 1800));
        // The same run again, or an older one: not counted.
        assert!(!t.add(1, midnight - 1800, midnight + 600, 0));
        assert!(!t.add(0, NOW, NOW + 60, 0));
        assert_eq!(t.on(day(NOW, 0)), 1800);
        // A newer one adds to its day; the longest stays the longest.
        assert!(t.add(2, midnight + 3600, midnight + 4200, 0));
        assert_eq!(t.on(day(NOW, 0) + 1), 1200);
        assert_eq!(t.longest, 2400);
        // A clock an hour ahead moves the day's end.
        let ahead = split(midnight - 1800, midnight + 600, 3600);
        assert_eq!(ahead, vec![(day(NOW, 0) + 1, 2400)]);
        assert!(split(NOW, NOW, 0).is_empty() && split(NOW + 5, NOW, 0).is_empty());
    }

    #[test]
    fn only_the_last_fourteen_days_are_kept() {
        let mut t = Tally::default();
        for n in 1..=30u32 {
            let end = NOW + u64::from(n) * 86_400;
            t.add(n, end - 600, end, 0);
        }
        assert_eq!(t.days.len(), DAYS_KEPT);
        assert_eq!(t.days.last().map(|d| d.0), Some(day(NOW + 30 * 86_400, 0)));
        assert!(t.days.windows(2).all(|w| w[0].0 < w[1].0));
        // Read back from a file with more: still fourteen, the newest.
        let mut back = Tally::default();
        for d in 0..40 {
            back.keep_day((20_000 + d, 60));
        }
        assert_eq!(back.days.len(), DAYS_KEPT);
        assert_eq!(back.days[0].0, 20_000 + 40 - DAYS_KEPT as i64);
        assert_eq!(Tally::parse_day("20802:3600"), Some((20_802, 3600)));
        assert_eq!(Tally::parse_day("20802:999999"), None);
        assert_eq!(Tally::parse_day("x:1"), None);
        assert_eq!(Tally::parse_day("20802"), None);
    }

    #[test]
    fn the_seed_takes_only_an_unbroken_line_of_runs_and_only_once() {
        // Runs 21 to 23 kept with their time, 20 without: 21 to 23 seed it.
        let runs = vec![run(20, NOW - 9 * 86_400, 0), run(21, NOW - 5 * 86_400, 3600), run(22, NOW - 2 * 86_400, 1800), run(23, NOW - 3600, 600)];
        let mut t = Tally::default();
        t.seed(&runs, 23, NOW, 0);
        assert_eq!(t.since, NOW - 5 * 86_400 - 3600);
        assert_eq!(t.counted, 23);
        assert_eq!(t.longest, 3600);
        assert_eq!(t.days.iter().map(|d| d.1).sum::<u64>(), 6000);
        // The launcher counted sessions before the tally: its first is unknown.
        assert_eq!(t.first_played, 0);
        // Seeded once: a second seed changes nothing, and run 23 is not
        // counted again when it ends.
        let before = t.clone();
        t.seed(&runs, 23, NOW + 50, 0);
        assert_eq!(t, before);
        assert!(!t.add(23, NOW - 4200, NOW - 3600, 0));
        assert!(t.add(24, NOW, NOW + 60, 0));
        // A gap at the newest (run 23 has no time): nothing is seeded, the
        // counting begins now.
        let gap = vec![run(22, NOW - 2 * 86_400, 1800), run(23, NOW - 3600, 0)];
        let mut t = Tally::default();
        t.seed(&gap, 23, NOW, 0);
        assert_eq!((t.since, t.counted, t.days.len(), t.longest), (NOW, 23, 0, 0));
        // Every session on disk: the first is known.
        let all = vec![run(1, NOW - 86_400, 900), run(2, NOW - 60, 60)];
        let mut t = Tally::default();
        t.seed(&all, 2, NOW, 0);
        assert_eq!(t.first_played, NOW - 86_400 - 900);
        // A fresh launcher: counting begins now, the first run sets the first.
        let mut t = Tally::default();
        t.seed(&[], 0, NOW, 0);
        assert_eq!((t.since, t.counted), (NOW, 0));
        assert!(t.add(1, NOW + 100, NOW + 700, 0));
        assert_eq!(t.first_played, NOW + 100);
        // A run that ends in the future (a clock put back) is not seeded.
        let odd = vec![run(1, NOW + 9000, 60)];
        let mut t = Tally::default();
        t.seed(&odd, 1, NOW, 0);
        assert_eq!((t.since, t.days.len()), (NOW, 0));
    }

    #[test]
    fn the_strip_says_which_days_were_counted() {
        let today = day(NOW, 0);
        let mut t = Tally { since: (today as u64 - 2) * 86_400 + 10, ..Tally::default() };
        t.days = vec![(today - 2, 600), (today, 1200)];
        let strip = t.strip(today, 0);
        assert_eq!(strip, [None, None, None, None, Some(600), Some(0), Some(1200)]);
        assert_eq!(t.week(today), 1800);
        let old = Tally { since: NOW - 30 * 86_400, days: vec![(today - 9, 50), (today - 6, 70)], ..Tally::default() };
        assert_eq!(old.strip(today, 0)[0], Some(70));
        assert_eq!(old.week(today), 70);
    }

    #[test]
    fn a_day_before_the_counting_shows_what_a_kept_run_played() {
        let today = day(NOW, 0);
        // Counting began today; a run kept from four days ago.
        let t = Tally { since: NOW - 60, days: vec![(today, 600)], ..Tally::default() };
        let runs = [run(1, NOW - 4 * 86_400, 1_800)];
        let kept = t.as_runs(&runs, 0);
        let strip = t.strip_with(&kept, today, 0);
        assert_eq!(strip, [None, None, Some(1_800), None, None, None, Some(600)]);
        // Nothing kept from before: the strip is the tally's own.
        assert_eq!(t.strip_with(&t.as_runs(&[], 0), today, 0), t.strip(today, 0));
        // The week figure counts that run too.
        assert_eq!(crate::played::played(&kept, NOW, 0).week_secs, 2_400);
        // Never seeded: no day is counted.
        assert_eq!(Tally::default().strip(today, 0), [None; STRIP_DAYS]);
        assert_eq!(weekday_initial(0), "T");
        assert_eq!(weekday_initial(4), "M");
    }

    #[test]
    fn played_today_reads_the_tally_and_the_runs_before_it() {
        let today = day(NOW, 0);
        let tally = Tally { since: (today as u64 - 1) * 86_400, days: vec![(today - 1, 1200), (today, 1500)], ..Tally::default() };
        // Kept runs: one three days ago (before the tally), one yesterday
        // (in it already, so not twice).
        let runs = vec![run(1, NOW - 3 * 86_400, 600), run(2, (today as u64 - 1) * 86_400 + 50_000, 1200)];
        let pairs = tally.as_runs(&runs, 0);
        assert_eq!(pairs.len(), 3);
        let p = crate::played::played(&pairs, NOW, 0);
        assert_eq!((p.today_secs, p.streak, p.streak_today), (1500, 2, true));
        assert_eq!(crate::played::words(p).as_deref(), Some("Played today: 25 min  ·  2 days in a row"));
        // Never seeded: the kept runs alone, as before.
        assert_eq!(Tally::default().as_runs(&runs, 0).len(), 2);
    }

    #[test]
    fn each_fact_is_left_out_when_its_data_is_missing() {
        let none = facts(&Facts::default());
        assert!(none.is_empty(), "{none:?}");
        let last = run(23, NOW - 3600, 1800);
        let all = Facts {
            now: NOW,
            sessions: 23,
            last_played: NOW - 3600,
            last_run: Some(&last),
            setup: vec!["Console by card".into(), "AMD FSR".into(), "2x · FSR".into()],
            save: Some(Save { name: "slot3.sav".into(), at: NOW - 7200 }),
            shaders: Some(ShaderState::OutOfDate),
            cache: Some((3 << 20, 41)),
        };
        let rows = facts(&all);
        let kinds: Vec<Kind> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [Kind::LastPlayed, Kind::LastRun, Kind::Setup, Kind::Save, Kind::Shaders]);
        assert_eq!(rows[0].value, "1 h ago");
        assert_eq!(rows[0].detail, "23 sessions");
        assert_eq!(rows[1].value, "104 fps average");
        assert_eq!(rows[1].detail, "1% low 71 fps · 30 min played");
        assert_eq!((rows[2].value.as_str(), rows[2].detail.as_str()), ("Console by card", "AMD FSR · 2x · FSR"));
        assert_eq!((rows[3].value.as_str(), rows[3].detail.as_str()), ("slot3", "2 h ago"));
        assert!(rows[4].warn);
        // Each missing piece takes only its own row away.
        let without = |f: Facts| facts(&f).iter().map(|r| r.kind).collect::<Vec<_>>();
        assert!(!without(Facts { last_played: 0, ..all.clone() }).contains(&Kind::LastPlayed));
        assert!(!without(Facts { sessions: 0, ..all.clone() }).contains(&Kind::LastPlayed));
        assert!(!without(Facts { last_run: None, ..all.clone() }).contains(&Kind::LastRun));
        assert!(!without(Facts { setup: vec![String::new()], ..all.clone() }).contains(&Kind::Setup));
        assert!(!without(Facts { save: None, ..all.clone() }).contains(&Kind::Save));
        assert!(!without(Facts { shaders: None, cache: None, ..all.clone() }).contains(&Kind::Shaders));
        assert_eq!(without(Facts { save: None, ..all.clone() }).len(), 4);
        // The shader cache on disk (Classic's fourth figure) keeps a place:
        // in the shaders' line, or a row of its own while their state is not
        // known, with direction when there is none yet.
        let shaders = |f: Facts| facts(&f).into_iter().find(|r| r.kind == Kind::Shaders).map(|r| (r.label, r.value, r.detail));
        let mb3 = crate::fmt::bytes(3 << 20);
        assert_eq!(shaders(all.clone()), Some(("Shaders", "Need preparing".into(), format!("{mb3} on disk"))));
        assert_eq!(shaders(Facts { cache: None, ..all.clone() }).unwrap().2, ShaderState::OutOfDate.words());
        assert_eq!(shaders(Facts { shaders: Some(ShaderState::Preparing), ..all.clone() }).unwrap().2, "Preparing…");
        assert_eq!(shaders(Facts { shaders: None, ..all.clone() }), Some(("Shader cache", mb3, "41 files on disk".into())));
        assert_eq!(shaders(Facts { shaders: None, cache: Some((0, 0)), ..all.clone() }), Some(("Shader cache", "None yet".into(), "Made as you play".into())));
        assert_eq!(without(Facts { shaders: None, cache: Some((0, 0)), ..all.clone() }).len(), 5);
        // A run with no figures says nothing.
        let mut blank = run(1, NOW, 60);
        blank.report.average_fps = 0.0;
        assert!(!without(Facts { last_run: Some(&blank), ..all.clone() }).contains(&Kind::LastRun));
        // Shaders: only out of date or never prepared asks for a look.
        assert!(ShaderState::Never.wants_prep() && !ShaderState::Ready.wants_prep() && !ShaderState::Preparing.wants_prep());
        assert_eq!(ShaderState::of(&crate::readysum::Shaders::NotChecked), None);
        assert_eq!(ShaderState::of(&crate::readysum::Shaders::Stale("new driver".into())), Some(ShaderState::OutOfDate));
    }

    #[test]
    fn the_highlights_under_the_figure_show_only_what_is_known() {
        let today = day(NOW, 0);
        // Nothing counted yet: no highlights (the panel gives direction).
        assert!(highlights(&Tally::default(), (0, 0), 0, today, 0).is_empty());
        assert!(highlights(&Tally { since: NOW, ..Tally::default() }, (0, 0), 0, today, 0).is_empty());
        let t = Tally {
            since: NOW - 12 * 86_400,
            first_played: 1_797_206_400 + 3600,
            longest: 3 * 3600 + 41 * 60,
            counted: 23,
            days: vec![(today - 3, 3600), (today, 2 * 3600 + 27 * 60)],
        };
        let h = highlights(&t, (2 * 3600 + 27 * 60, t.week(today)), NOW - 600, today, 0);
        let rows: Vec<(&str, &str, Option<u64>)> = h.iter().map(|h| (h.label, h.value.as_str(), h.secs)).collect();
        assert_eq!(
            rows,
            [
                ("Today", "2 h 27 m", Some(8820)),
                ("Last 7 days", "3 h 27 m", Some(12_420)),
                ("Longest", "3 h 41 m", Some(13_260)),
                ("First run", "14 Dec", None),
            ]
        );
        // Not played today; no longest yet; the first run before the tally:
        // since when it counts.
        let later = Tally { first_played: 0, longest: 0, ..t.clone() };
        let h = highlights(&later, (30, later.week(today)), NOW - 3 * 86_400, today, 0);
        assert_eq!(h[0].value, "Not yet");
        assert_eq!(h[0].secs, None);
        assert_eq!(h.iter().map(|h| h.label).collect::<Vec<_>>(), ["Today", "Last 7 days", "Since"]);
        assert_eq!(h[2].value, short_date(NOW - 12 * 86_400, 0));
        // Counting began today; the last run, four days ago, came before it
        // and no kept run says how long: unknown, not none.
        let fresh = Tally { since: NOW - 60, counted: 23, ..Tally::default() };
        let h = highlights(&fresh, (0, 0), NOW - 4 * 86_400, today, 0);
        assert_eq!((h[1].label, h[1].value.as_str(), h[1].secs), ("Last 7 days", "Unknown", None));
        // A last run before the seven days, or nothing played since counting
        // began a week ago: 0 m is the truth.
        assert_eq!(highlights(&fresh, (0, 0), NOW - 9 * 86_400, today, 0)[1].value, "0 m");
        assert_eq!(highlights(&later, (0, 0), NOW - 9 * 86_400, today, 0)[1].value, "0 m");
        // A bar's note names its day.
        assert_eq!(day_note(today, today, Some(8820)), "Today: 2 h 27 min played");
        assert_eq!(day_note(today - 1, today, Some(0)), "Yesterday: not played");
        assert_eq!(day_note(4, 10, None), "Monday: before the counting began");
        assert_eq!(weekday_name(0), "Thursday");
        assert_eq!(weekday_name(-1), "Wednesday");
    }

    #[test]
    fn the_caption_gives_direction_before_the_first_run() {
        assert_eq!(total_caption(0, 0, 0), "Press Play: your time is counted from your first run");
        assert_eq!(total_caption(1, 0, 0), "Through ViceLarp · 1 session");
        assert_eq!(total_caption(23, 1_797_206_400 + 3600, 0), "Since 14 Dec · 23 sessions");
        assert_eq!(total_caption(23, 1_797_206_400 - 3600, 3 * 3600), "Since 14 Dec · 23 sessions");
        assert_eq!(save_name("slot3.sav"), "slot3");
        assert_eq!(save_name("noext"), "noext");
        assert_eq!(save_name(".hidden"), ".hidden");
        assert_eq!(save_name(&"x".repeat(40)).chars().count(), 29);
    }

    #[test]
    fn the_newest_save_is_found_under_the_titles_saves() {
        let dir = std::env::temp_dir().join(format!("larp-playstats-{}", std::process::id()));
        let saves = dir.join("1A2B3C4D").join("saves").join("slots");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("a.sav"), b"x").unwrap();
        let found = newest_save(&dir);
        assert_eq!(found.as_ref().map(|s| s.name.as_str()), Some("a.sav"));
        assert!(found.is_some_and(|s| s.at > 0));
        assert_eq!(newest_save(&dir.join("nothing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
