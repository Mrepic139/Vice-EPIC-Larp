//! Numbers as the launcher words them: sizes, play time and "how long ago".

/// `bytes` in the largest unit that keeps it at least 1 (1024-based, the way
/// Explorer counts), one decimal under 10.
pub fn bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// A play time: `0 min`, `42 min`, `3 h 05 min`, `128 h`.
pub fn play_time(secs: u64) -> String {
    let minutes = secs / 60;
    let hours = minutes / 60;
    match hours {
        0 => format!("{minutes} min"),
        1..=99 => format!("{hours} h {:02} min", minutes % 60),
        _ => format!("{hours} h"),
    }
}

/// How long before `now` the moment `then` was (both in seconds since
/// 1970): `never` for 0, `just now`, `5 min ago`, `3 h ago`, `yesterday`,
/// `4 days ago`, `3 weeks ago`, `5 months ago`, `a year ago`, `2 years ago`.
pub fn ago(then: u64, now: u64) -> String {
    if then == 0 {
        return "never".into();
    }
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => "just now".into(),
        60..3_600 => format!("{} min ago", secs / 60),
        3_600..86_400 => format!("{} h ago", secs / 3_600),
        86_400..172_800 => "yesterday".into(),
        172_800..1_209_600 => format!("{} days ago", secs / 86_400),
        1_209_600..5_259_600 => format!("{} weeks ago", secs / 604_800),
        // Months of 30.44 days, so that a year is twelve of them.
        5_259_600..31_557_600 => format!("{} months ago", secs / 2_629_800),
        31_557_600..63_115_200 => "a year ago".into(),
        _ => format!("{} years ago", secs / 31_557_600),
    }
}

/// A day as people write it, `3 Dec 2026`, for seconds since 1970 (UTC).
pub fn date(unix_secs: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let stamp = crate::config::stamp(unix_secs);
    let month: usize = stamp[4..6].parse().unwrap_or(1);
    let day: u32 = stamp[6..8].parse().unwrap_or(1);
    format!("{day} {} {}", MONTHS[month.clamp(1, 12) - 1], &stamp[..4])
}

/// A count with thousands apart: `75,312`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Seconds since 1970, now.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_explorer() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(5 * 1024 * 1024 * 1024 + (300 << 20)), "5.3 GB");
        assert_eq!(bytes(742 << 20), "742 MB");
    }

    #[test]
    fn play_time_in_hours_and_minutes() {
        assert_eq!(play_time(0), "0 min");
        assert_eq!(play_time(59), "0 min");
        assert_eq!(play_time(42 * 60), "42 min");
        assert_eq!(play_time(3 * 3600 + 5 * 60), "3 h 05 min");
        assert_eq!(play_time(128 * 3600 + 59 * 60), "128 h");
    }

    #[test]
    fn how_long_ago() {
        let now = 1_800_000_000;
        assert_eq!(ago(0, now), "never");
        assert_eq!(ago(now - 10, now), "just now");
        assert_eq!(ago(now + 50, now), "just now");
        assert_eq!(ago(now - 300, now), "5 min ago");
        assert_eq!(ago(now - 3 * 3600, now), "3 h ago");
        assert_eq!(ago(now - 30 * 3600, now), "yesterday");
        assert_eq!(ago(now - 4 * 86_400, now), "4 days ago");
        assert_eq!(ago(now - 21 * 86_400, now), "3 weeks ago");
        assert_eq!(ago(now - 59 * 86_400, now), "8 weeks ago");
        assert_eq!(ago(now - 61 * 86_400, now), "2 months ago");
        assert_eq!(ago(now - 150 * 86_400, now), "4 months ago");
        assert_eq!(ago(now - 364 * 86_400, now), "11 months ago");
        assert_eq!(ago(now - 366 * 86_400, now), "a year ago");
        assert_eq!(ago(now - 800 * 86_400, now), "2 years ago");
    }

    #[test]
    fn dates_as_people_write_them() {
        assert_eq!(date(0), "1 Jan 1970");
        assert_eq!(date(951_782_400), "29 Feb 2000");
        assert_eq!(date(1_796_774_399), "8 Dec 2026");
    }

    #[test]
    fn counts_with_thousands_apart() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1,000");
        assert_eq!(count(75_312), "75,312");
        assert_eq!(count(1_234_567), "1,234,567");
    }
}
