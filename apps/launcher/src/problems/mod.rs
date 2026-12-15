//! Problem reports: one plain-text entry for each crash, freeze, failed
//! start, failed update or Autopilot warning, appended to
//! `logs\ProblemsLog.txt` and queued to be sent to the owner's private
//! GitHub repo, with the player's personal details taken out
//! (`crate::testpc::strip`) before anything touches the disk.
//!
//! Nothing here runs while the game does: an entry is put together after
//! the game's process has ended (or at the launcher's start, for a run it
//! did not see end, or when an update fails), and the queue is sent only
//! while no game runs.
//!
//! * [`detect`]: what went wrong in a run, from how it ended and the files
//!   it left.
//! * [`entry`]: the entry's text.
//! * [`record`]: an entry put together and kept, once a problem.
//! * [`store`]: `ProblemsLog.txt`, the runs already looked at, and the
//!   queue of entries waiting to be sent (`logs\problems-queue\`) and sent
//!   (`logs\problems-sent\`).
//! * [`token`]: the GitHub token, kept sealed outside the Larp folder.
//! * [`upload`]: sending the queue to the problems repo; [`winhttp`] the
//!   transport on Windows.
//! * [`pack`]: the zip "Send problems" saves when no token is set.

pub mod detect;
pub mod entry;
pub mod pack;
pub mod record;
pub mod store;
pub mod token;
pub mod upload;
#[cfg(windows)]
pub mod winhttp;

/// What went wrong, as an entry's file name says it (the five words the
/// problems repo's layout names).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Crash,
    FailedStart,
    Freeze,
    FailedUpdate,
    Autopilot,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Crash,
        Kind::FailedStart,
        Kind::Freeze,
        Kind::FailedUpdate,
        Kind::Autopilot,
    ];

    /// The word in the entry's file name.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Crash => "crash",
            Kind::FailedStart => "failed-start",
            Kind::Freeze => "freeze",
            Kind::FailedUpdate => "failed-update",
            Kind::Autopilot => "autopilot",
        }
    }

    /// The kind a file name's word stands for.
    pub fn parse(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.word() == word)
    }

    /// What happened, in a few words.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Crash => "the game crashed",
            Kind::FailedStart => "the game did not start",
            Kind::Freeze => "the game froze",
            Kind::FailedUpdate => "an update failed",
            Kind::Autopilot => "Autopilot warned about the run",
        }
    }
}

/// A problem's short id: the CRC-32 of what makes it this problem and no
/// other (its run, or its message and day), in hex.
pub fn short_id(key: &str) -> String {
    format!("{:08x}", crate::crc32::of(&[key.as_bytes()]))
}

/// An entry's file name: `<stamp>-<kind>-<id>.txt`, `stamp` its time as
/// `yyyymmdd-hhmmss` UTC.
pub fn file_name(at: u64, kind: Kind, id: &str) -> String {
    format!("{}-{}-{id}.txt", crate::config::stamp(at), kind.word())
}

/// The parts of an entry's file name ([`file_name`]): its time, kind and
/// id. None for any other name (a folder in it, another extension).
pub fn parse_file_name(name: &str) -> Option<(u64, Kind, String)> {
    let stem = name.strip_suffix(".txt")?;
    if stem.contains(['/', '\\', ':', '.']) || stem.len() < 15 + 2 + 8 {
        return None;
    }
    let at = crate::config::unstamp(stem.get(..15)?)?;
    let rest = stem.get(15..)?.strip_prefix('-')?;
    let (word, id) = rest.rsplit_once('-')?;
    let kind = Kind::parse(word)?;
    (id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (at, kind, id.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_five_kinds_are_the_repos_words() {
        let words: Vec<&str> = Kind::ALL.iter().map(|k| k.word()).collect();
        assert_eq!(
            words,
            [
                "crash",
                "failed-start",
                "freeze",
                "failed-update",
                "autopilot"
            ]
        );
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.word()), Some(k));
        }
        assert_eq!(Kind::parse("Crash"), None);
    }

    #[test]
    fn a_file_name_carries_time_kind_and_id_and_reads_back() {
        // 2026-12-08 23:59:59 UTC.
        let name = file_name(1_796_774_399, Kind::FailedStart, "0a1b2c3d");
        assert_eq!(name, "20261208-235959-failed-start-0a1b2c3d.txt");
        assert_eq!(
            parse_file_name(&name),
            Some((1_796_774_399, Kind::FailedStart, "0a1b2c3d".to_owned()))
        );
        for bad in [
            "20261208-235959-crash-0a1b2c3d.zip",
            "20261208-235959-crash-0a1b2c3.txt",
            "20261208-235959-burn-0a1b2c3d.txt",
            "..\\20261208-235959-crash-0a1b2c3d.txt",
            "notes.txt",
            "2026x208-235959-crash-0a1b2c3d.txt",
        ] {
            assert_eq!(parse_file_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn ids_differ_by_key_and_stay_for_one() {
        assert_eq!(
            short_id("run-20261215-100000"),
            short_id("run-20261215-100000")
        );
        assert_ne!(
            short_id("run-20261215-100000"),
            short_id("run-20261215-100001")
        );
        assert_eq!(short_id("x").len(), 8);
    }
}
