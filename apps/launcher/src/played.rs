//! "Played today" and the days in a row, read from the kept runs only
//! (`runs::KEPT` of them, each with when it ended and how long it was
//! played): nothing is shown that they do not hold.

/// The local clock's lead on UTC, in seconds (west of Greenwich: below
/// zero), as Windows has it now.
#[cfg(windows)]
pub fn utc_offset() -> i64 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    fn secs(t: &SYSTEMTIME) -> i64 {
        days_from_civil(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay)) * 86_400
            + i64::from(t.wHour) * 3_600
            + i64::from(t.wMinute) * 60
            + i64::from(t.wSecond)
    }
    // SAFETY: both only fill in the struct they return.
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };
    // To the quarter hour: the two are read a moment apart.
    let lead = secs(&local) - secs(&utc);
    (lead as f64 / 900.0).round() as i64 * 900
}

/// The preview (Linux): UTC.
#[cfg(not(windows))]
pub fn utc_offset() -> i64 {
    0
}

/// Days since 1970-01-01 for a date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The local day of a moment (seconds since 1970, UTC), the clock
/// `offset` seconds ahead of UTC.
pub fn day(at: u64, offset: i64) -> i64 {
    (at as i64 + offset).div_euclid(86_400)
}

/// What the kept runs say: the seconds played today and in the last seven
/// days, and the days in a row with a run, up to today (or up to
/// yesterday, before today's first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Played {
    pub today_secs: u64,
    /// Today and the six days before it.
    pub week_secs: u64,
    pub streak: u32,
    /// The streak runs up to today.
    pub streak_today: bool,
}

/// [`Played`] from the runs' `(ended, seconds)`, at `now` with the local
/// clock `offset` seconds ahead of UTC. Runs with no end time are left out.
pub fn played(runs: &[(u64, u64)], now: u64, offset: i64) -> Played {
    let today = day(now, offset);
    let mut days: Vec<i64> = runs.iter().filter(|(ended, _)| *ended > 0 && *ended <= now + 60).map(|(e, _)| day(*e, offset)).collect();
    days.sort_unstable();
    days.dedup();
    let today_secs = runs.iter().filter(|(e, _)| *e > 0 && day(*e, offset) == today).map(|(_, s)| s).sum();
    let week_secs = runs
        .iter()
        .filter(|(e, _)| *e > 0 && *e <= now + 60 && (today - 6..=today).contains(&day(*e, offset)))
        .map(|(_, s)| s)
        .sum();
    let streak_today = days.last() == Some(&today);
    let mut streak = 0u32;
    let mut want = if streak_today { today } else { today - 1 };
    for d in days.iter().rev() {
        if *d == want {
            streak += 1;
            want -= 1;
        } else if *d < want {
            break;
        }
    }
    Played { today_secs, week_secs, streak, streak_today }
}

/// The Play page's line, or None when the runs hold nothing to say:
/// "Played today: 1 h 05 min · 3 days in a row".
pub fn words(p: Played) -> Option<String> {
    let today = (p.today_secs >= 60).then(|| format!("Played today: {}", crate::fmt::play_time(p.today_secs)));
    let streak = (p.streak >= 2).then(|| {
        if p.streak_today {
            format!("{} days in a row", p.streak)
        } else {
            format!("{} days in a row up to yesterday", p.streak)
        }
    });
    match (today, streak) {
        (None, None) => None,
        (Some(t), None) => Some(t),
        (None, Some(s)) => Some(s),
        (Some(t), Some(s)) => Some(format!("{t}  ·  {s}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    // 15 Dec 2026, 20:00 UTC.
    const NOW: u64 = 1_797_364_800;

    #[test]
    fn days_from_civil_knows_the_calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 12, 15) * DAY as i64 + 20 * 3_600, NOW as i64);
    }

    #[test]
    fn today_adds_up_todays_runs_only() {
        let runs = [(NOW - 3_600, 1_800), (NOW - 600, 2_100), (NOW - DAY, 5_000)];
        let p = played(&runs, NOW, 0);
        assert_eq!(p.today_secs, 3_900);
        assert_eq!(words(p).as_deref(), Some("Played today: 1 h 05 min  ·  2 days in a row"));
    }

    #[test]
    fn the_streak_counts_back_from_today_or_yesterday_and_stops_at_a_gap() {
        let runs = [(NOW - DAY, 600), (NOW - 2 * DAY, 600), (NOW - 3 * DAY, 600), (NOW - 5 * DAY, 600)];
        let p = played(&runs, NOW, 0);
        assert_eq!((p.today_secs, p.streak, p.streak_today), (0, 3, false));
        assert_eq!(words(p).as_deref(), Some("3 days in a row up to yesterday"));
        // A run two days ago and none since: no streak.
        assert_eq!(played(&[(NOW - 2 * DAY, 600), (NOW - 3 * DAY, 600)], NOW, 0).streak, 0);
    }

    #[test]
    fn the_week_is_today_and_the_six_days_before() {
        let runs = [(NOW - 600, 1_000), (NOW - 4 * DAY, 2_000), (NOW - 6 * DAY, 300), (NOW - 7 * DAY, 9_000)];
        assert_eq!(played(&runs, NOW, 0).week_secs, 3_300);
        assert_eq!(played(&[], NOW, 0).week_secs, 0);
    }

    #[test]
    fn the_local_day_decides_what_today_is() {
        // 23:30 local in UTC-5 is 04:30 UTC the next day; a run at 03:00
        // local that day is today there, not in UTC.
        let now = NOW + 8 * 3_600 + 1_800; // 16 Dec 04:30 UTC
        let run = NOW + 3 * 3_600; // 15 Dec 23:00 UTC: 18:00 in UTC-5
        assert_eq!(played(&[(run, 900)], now, -5 * 3_600).today_secs, 900);
        assert_eq!(played(&[(run, 900)], now, 0).today_secs, 0);
    }

    #[test]
    fn nothing_kept_says_nothing() {
        assert_eq!(words(played(&[], NOW, 0)), None);
        assert_eq!(words(played(&[(0, 900)], NOW, 0)), None, "a run with no end time");
        assert_eq!(words(played(&[(NOW - 100, 30)], NOW, 0)), None, "under a minute today, no streak");
    }
}
