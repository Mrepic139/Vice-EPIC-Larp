//! The last run's freezes in plain words, from `logs\freezes.txt` (the
//! runtime writes it: `larp_core::hitches`): how many, the longest, and the
//! likely causes with what to do about each.
//!
//! Read when the Runs page is drawn and no more than once in [`EVERY`]; it
//! asks for no repaint of its own.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use larp_core::hitches::{Cause, Report, State};

/// The file is read again no sooner than this after the last read.
const EVERY: Duration = Duration::from_secs(3);
/// The causes said, most time first.
const CAUSES: usize = 3;

/// What the section says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// "12 freezes, longest 3.4 s."
    pub headline: String,
    /// One line a cause: what it was, how many, and what to do.
    pub causes: Vec<String>,
    /// How the run ended, where that is worth a line.
    pub note: Option<String>,
}

/// A time as "3.4 s", or "96 ms" under a second.
fn long(us: u64) -> String {
    if us >= 1_000_000 { format!("{}.{} s", us / 1_000_000, us % 1_000_000 / 100_000) } else { format!("{} ms", us / 1000) }
}

fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A cause in the player's words, and what to do about it.
fn advice(cause: Cause) -> (&'static str, &'static str) {
    match cause {
        Cause::ShaderCompile => ("shader compiling", "Prepare the shaders in the Shaders card on the Play page; the list fills as you play."),
        Cause::PipelineCreation => ("shaders loading from the cache", "They come from the cache on first use; the same place is quicker the next time."),
        Cause::MemoryBudget => ("graphics memory full", "Lower texture detail or the resolution, and close other programs that use the card."),
        Cause::GpuWait => ("waiting for the graphics card", "The card was busy or the driver held the frame. Send the logs if it happens often."),
        Cause::DiskRead => ("reading game files", "A slow or busy disk. The game is best kept on an SSD, with nothing else reading it."),
        Cause::SaveWrite => ("saving", "A save was written. Check that an antivirus or cloud sync does not hold the saves folder."),
        Cause::HeapAllocation => ("making graphics memory", "The card's memory was being set up; it is less after the first minutes in an area."),
        Cause::Streaming => ("streaming textures", "New parts of the world were coming in. Lower texture detail if it happens while driving."),
        Cause::LayerCpu | Cause::LayerLock => ("work inside ViceLarp", "This one is ours to fix. Please send the logs."),
        Cause::DeviceLost => ("the graphics driver stopped", "The driver reset or crashed. Update it, and send the logs."),
        Cause::UnknownCpu => ("the game or Windows, not the graphics card", "The card stood idle meanwhile. Close background programs; send the logs if it stays."),
        Cause::Unknown => ("not known", "Nothing we measure explains these. Please send the logs."),
    }
}

/// The summary of `report`; `None` where the run had no long frame and
/// ended as it should.
pub fn summary(report: &Report) -> Option<Summary> {
    let note = match report.state {
        State::Frozen(ms) => Some(format!("The game was frozen for {} when it was closed.", long(ms.saturating_mul(1000)))),
        State::Lost => Some("The run ended when the graphics driver stopped.".to_owned()),
        State::Running | State::Ended => None,
    };
    if report.freezes + report.stutters == 0 && note.is_none() {
        return None;
    }
    let mut headline = match (report.freezes, report.stutters) {
        (0, 0) => "No freezes".to_owned(),
        (0, s) => format!("No freezes, {}", count(s, "short stutter", "short stutters")),
        (f, 0) => count(f, "freeze", "freezes"),
        (f, s) => format!("{}, {}", count(f, "freeze", "freezes"), count(s, "short stutter", "short stutters")),
    };
    if report.longest_us > 0 {
        headline.push_str(&format!(", longest {}", long(u64::from(report.longest_us))));
    }
    headline.push('.');
    if report.at_loads > 0 {
        headline.push_str(&format!(" {} of them at a loading screen or a menu.", report.at_loads));
    }
    let causes = report
        .causes()
        .into_iter()
        .take(CAUSES)
        .map(|(cause, n, _)| {
            let (what, to_do) = advice(cause);
            format!("{what} ({n}). {to_do}")
        })
        .collect();
    Some(Summary { headline, causes, note })
}

/// The summary of the file in `logs`; `None` with no file, one that is not
/// ours, or nothing to say.
pub fn read(logs: &Path) -> Option<Summary> {
    let text = std::fs::read_to_string(logs.join(larp_core::hitches::FILE)).ok()?;
    summary(&larp_core::hitches::parse(&text)?)
}

/// [`read`], kept for [`EVERY`].
pub fn cached(logs: &Path) -> Option<Summary> {
    static KEPT: Mutex<Option<(Instant, PathBuf, Option<Summary>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, of, summary)) = kept.as_ref()
        && at.elapsed() < EVERY
        && of == logs
    {
        return summary.clone();
    }
    let summary = read(logs);
    *kept = Some((Instant::now(), logs.to_path_buf(), summary.clone()));
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_core::hitches::{COUNTERS, Counter, Gauges, Record, Ring, Seen, text};

    fn record(at_ms: u64, us: u32, counts: &[(Counter, u64)]) -> Record {
        let mut delta = [0; COUNTERS];
        for &(c, n) in counts {
            delta[c as usize] = n;
        }
        Record { at_ms, us, before_us: 8_300, median_us: 8_300, draws_before: 4_000, delta, gauges: Gauges::default(), seen: Seen::default() }
    }

    fn report(records: &[Record], state: State) -> Report {
        let mut ring = Ring::new();
        for r in records {
            ring.push(r.clone());
        }
        Report::of(&ring, state)
    }

    /// What the runtime writes is what the launcher reads: through the
    /// file's text and back.
    #[test]
    fn the_runtimes_file_reads_as_the_players_summary() {
        let compile = [(Counter::PipelineWaitUs, 3_300_000), (Counter::PipelinesCompiled, 2)];
        let written = report(
            &[
                record(10_000, 3_412_500, &compile),
                record(20_000, 900_000, &compile),
                record(30_000, 96_000, &[(Counter::FileReadUs, 80_000)]),
            ],
            State::Ended,
        );
        let read = larp_core::hitches::parse(&text(&written)).expect("ours");
        let s = summary(&read).expect("something to say");
        assert_eq!(s.headline, "2 freezes, 1 short stutter, longest 3.4 s.");
        assert_eq!(s.causes.len(), 2);
        assert!(s.causes[0].starts_with("shader compiling (2). Prepare the shaders in the Shaders card on the Play page"));
        assert!(s.causes[1].starts_with("reading game files (1)."));
        assert_eq!(s.note, None);
    }

    #[test]
    fn a_clean_run_says_nothing_and_a_frozen_or_lost_one_says_so() {
        assert_eq!(summary(&report(&[], State::Ended)), None);
        assert_eq!(summary(&report(&[], State::Running)), None);
        let frozen = summary(&report(&[], State::Frozen(12_300))).expect("said");
        assert_eq!(frozen.headline, "No freezes.");
        assert_eq!(frozen.note.as_deref(), Some("The game was frozen for 12.3 s when it was closed."));
        let lost = summary(&report(&[], State::Lost)).expect("said");
        assert!(lost.note.is_some_and(|n| n.contains("graphics driver")));
    }

    #[test]
    fn an_unknown_cause_is_said_as_unknown_and_never_as_the_card() {
        let s = summary(&report(&[record(5_000, 1_200_000, &[])], State::Ended)).expect("said");
        assert_eq!(s.headline, "1 freeze, longest 1.2 s.");
        assert!(s.causes[0].starts_with("not known (1)."));
        // Every cause has words and something to do.
        for cause in Cause::ALL {
            let (what, to_do) = advice(cause);
            assert!(!what.is_empty() && to_do.ends_with('.'));
        }
        assert_eq!(long(96_000), "96 ms");
    }

    #[test]
    fn a_missing_or_foreign_file_is_no_section() {
        let dir = std::env::temp_dir().join(format!("larp-freezes-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read(&dir), None, "no folder");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read(&dir), None, "no file");
        std::fs::write(dir.join(larp_core::hitches::FILE), "not ours\n\u{0}\u{1}").unwrap();
        assert_eq!(read(&dir), None, "not ours");
        let one = report(&[record(5_000, 700_000, &[])], State::Ended);
        std::fs::write(dir.join(larp_core::hitches::FILE), text(&one)).unwrap();
        assert!(read(&dir).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
