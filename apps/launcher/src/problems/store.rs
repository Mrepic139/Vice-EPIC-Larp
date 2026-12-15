//! Where problem entries are kept, all in `logs\` (which the updater never
//! writes: `crate::update`'s `players`):
//!
//! * `ProblemsLog.txt`: every entry, the newest last, held to [`LOG_MAX`]
//!   by dropping the oldest whole entries.
//! * `problems-seen.txt`: the runs (and failures) already looked at, so a
//!   run is never written twice, a launcher started again included.
//! * `problems-queue\`: an entry a file, waiting to be sent; it outlives the
//!   launcher. Once sent it moves to `problems-sent\`, of which the newest
//!   [`SENT_KEPT`] stay.
//!
//! Files are written whole or not at all (`config::write_replacing`), with
//! lines ending as Notepad reads them; the writes of the window's threads
//! take one lock, so two entries at once do not lose one another.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::entry::HEAD;
use super::{Kind, parse_file_name};

pub const LOG_FILE: &str = "ProblemsLog.txt";
pub const SEEN_FILE: &str = "problems-seen.txt";
pub const QUEUE_DIR: &str = "problems-queue";
pub const SENT_DIR: &str = "problems-sent";

/// `ProblemsLog.txt` is held to this many bytes.
pub const LOG_MAX: usize = 2 * 1024 * 1024;
/// Keys of runs looked at, kept.
pub const SEEN_KEPT: usize = 200;
/// Entries sent, kept in `problems-sent\`.
pub const SENT_KEPT: usize = 50;

/// The log's first line.
const LOG_TOP: &str = "ViceLarp problems log: one entry for each crash, freeze, failed start, failed update or \
                       Autopilot warning, the newest last. User name, computer name, folders, e-mail addresses, \
                       tokens and network addresses are taken out.";

/// One writer at a time in `logs\` for these files.
static WRITING: Mutex<()> = Mutex::new(());

fn writing() -> std::sync::MutexGuard<'static, ()> {
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// `text` with lines ending in `\r\n`.
fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// A file's text with `\n` line ends, any bytes that are not UTF-8
/// replaced; empty when it is not there.
fn read_lf(path: &Path) -> String {
    std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"))
        .unwrap_or_default()
}

/// The entries of a log's text, oldest first: each from its head line to
/// the line before the next head.
pub fn entries(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(HEAD) {
            starts.push(at);
        }
        at += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, &s)| &text[s..starts.get(i + 1).copied().unwrap_or(text.len())])
        .collect()
}

/// The log's text with `entry` added as the newest, the oldest entries
/// dropped while it is over `max` bytes (the newest always stays).
pub fn with_entry(existing: &str, entry: &str, max: usize) -> String {
    let mut all: Vec<&str> = entries(existing);
    all.push(entry);
    let top = format!("{LOG_TOP}\n\n");
    let mut size = top.len() + all.iter().map(|e| e.len() + 1).sum::<usize>();
    let mut first = 0;
    while size > max && first + 1 < all.len() {
        size -= all[first].len() + 1;
        first += 1;
    }
    let mut out = top;
    for e in &all[first..] {
        out.push_str(e);
        if !e.ends_with('\n') {
            out.push('\n');
        }
        if !e.ends_with("\n\n") {
            out.push('\n');
        }
    }
    out
}

/// Adds `entry` to `logs\ProblemsLog.txt`.
pub fn append(logs: &Path, entry: &str) -> io::Result<()> {
    let _w = writing();
    std::fs::create_dir_all(logs)?;
    let path = logs.join(LOG_FILE);
    let text = with_entry(&read_lf(&path), entry, LOG_MAX);
    crate::config::write_replacing(&path, crlf(&text))
}

/// How many entries `logs\ProblemsLog.txt` holds.
pub fn count(logs: &Path) -> usize {
    entries(&read_lf(&logs.join(LOG_FILE))).len()
}

/// Whether the run or failure `key` was looked at already.
pub fn seen(logs: &Path, key: &str) -> bool {
    read_lf(&logs.join(SEEN_FILE))
        .lines()
        .any(|l| l.trim() == key)
}

/// Keeps `key` as looked at (the newest [`SEEN_KEPT`] are kept).
pub fn mark_seen(logs: &Path, key: &str) -> io::Result<()> {
    let _w = writing();
    std::fs::create_dir_all(logs)?;
    let path = logs.join(SEEN_FILE);
    let text = read_lf(&path);
    let mut keys: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != key)
        .collect();
    keys.push(key.trim());
    let from = keys.len().saturating_sub(SEEN_KEPT);
    let mut out = keys[from..].join("\n");
    out.push('\n');
    crate::config::write_replacing(&path, crlf(&out))
}

/// An entry waiting to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    /// Its file name ([`super::file_name`]), which is also its name in the
    /// problems repo.
    pub name: String,
    pub path: PathBuf,
    pub at: u64,
    pub kind: Kind,
    pub id: String,
}

/// Puts an entry in the queue under `name`.
pub fn enqueue(logs: &Path, name: &str, text: &str) -> io::Result<()> {
    if parse_file_name(name).is_none() {
        return Err(io::Error::other(format!("{name} is not an entry's name")));
    }
    let dir = logs.join(QUEUE_DIR);
    std::fs::create_dir_all(&dir)?;
    crate::config::write_replacing(&dir.join(name), crlf(text))
}

/// The entries in `dir` by their names, the oldest first.
fn listed(dir: &Path) -> Vec<Queued> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Queued> = read
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            let (at, kind, id) = parse_file_name(&name)?;
            Some(Queued {
                path: e.path(),
                name,
                at,
                kind,
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The entries waiting to be sent, the oldest first.
pub fn queued(logs: &Path) -> Vec<Queued> {
    listed(&logs.join(QUEUE_DIR))
}

/// The entries sent and kept, the oldest first.
pub fn sent(logs: &Path) -> Vec<Queued> {
    listed(&logs.join(SENT_DIR))
}

/// Puts `text` in the queue as `new` in place of the entry `old` (its name
/// was taken in the repo).
pub fn rename_queued(logs: &Path, old: &str, new: &str, text: &str) -> io::Result<()> {
    let _w = writing();
    if parse_file_name(new).is_none() || parse_file_name(old).is_none() {
        return Err(io::Error::other(format!("{new} is not an entry's name")));
    }
    let dir = logs.join(QUEUE_DIR);
    crate::config::write_replacing(&dir.join(new), crlf(text))?;
    std::fs::remove_file(dir.join(old))
}

/// Moves a sent entry out of the queue into `problems-sent\`, where the
/// newest [`SENT_KEPT`] stay.
pub fn mark_sent(logs: &Path, name: &str) -> io::Result<()> {
    let _w = writing();
    if parse_file_name(name).is_none() {
        return Err(io::Error::other(format!("{name} is not an entry's name")));
    }
    let sent_dir = logs.join(SENT_DIR);
    std::fs::create_dir_all(&sent_dir)?;
    let to = sent_dir.join(name);
    let _ = std::fs::remove_file(&to);
    std::fs::rename(logs.join(QUEUE_DIR).join(name), &to)?;
    let all = listed(&sent_dir);
    for old in &all[..all.len().saturating_sub(SENT_KEPT)] {
        let _ = std::fs::remove_file(&old.path);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::entry::FOOT;
    use super::super::file_name;
    use super::*;

    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-problems-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(id: &str, body: usize) -> String {
        format!(
            "{HEAD}{id}: crash ====\n{}\n{FOOT}{id} ====\n",
            "x".repeat(body)
        )
    }

    #[test]
    fn the_log_keeps_whole_entries_the_newest_last() {
        let logs = scratch("log");
        append(&logs, &entry("00000001", 10)).unwrap();
        append(&logs, &entry("00000002", 10)).unwrap();
        let bytes = std::fs::read(logs.join(LOG_FILE)).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("ViceLarp problems log:"));
        assert!(
            text.contains("\r\n") && !text.replace("\r\n", "").contains('\n'),
            "lines end as Notepad reads them"
        );
        let lf = text.replace("\r\n", "\n");
        let ids: Vec<&str> = entries(&lf)
            .iter()
            .map(|e| &e[HEAD.len()..HEAD.len() + 8])
            .collect();
        assert_eq!(ids, ["00000001", "00000002"]);
        assert_eq!(count(&logs), 2);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn the_log_drops_its_oldest_entries_past_its_cap() {
        let mut text = String::new();
        // Entries of 100 KB: a 2 MB log holds about twenty.
        for i in 0..40 {
            text = with_entry(&text, &entry(&format!("{i:08x}"), 100 * 1024), LOG_MAX);
            assert!(text.len() <= LOG_MAX, "{} bytes after {i}", text.len());
        }
        let kept = entries(&text);
        assert!((15..=20).contains(&kept.len()), "{}", kept.len());
        // The oldest went, the newest stayed, each whole.
        assert!(
            kept.last()
                .unwrap()
                .starts_with(&format!("{HEAD}{:08x}", 39))
        );
        assert!(!text.contains(&format!("{HEAD}{:08x}", 0)));
        for e in &kept {
            assert!(e.trim_end().ends_with(" ===="), "{}", &e[..40]);
        }
        // One entry larger than the cap still stays, alone.
        let huge = with_entry(&text, &entry("ffffffff", LOG_MAX), LOG_MAX);
        assert_eq!(entries(&huge).len(), 1);
    }

    #[test]
    fn text_before_the_first_entry_is_not_an_entry() {
        let text = format!(
            "top line\n\n{}garbage\n{}",
            entry("00000001", 1),
            entry("00000002", 1)
        );
        let e = entries(&text);
        assert_eq!(e.len(), 2);
        assert!(e[0].ends_with("garbage\n"), "{:?}", e[0]);
    }

    #[test]
    fn a_run_seen_stays_seen_across_starts() {
        let logs = scratch("seen");
        assert!(!seen(&logs, "run-20261215-100000"));
        mark_seen(&logs, "run-20261215-100000").unwrap();
        mark_seen(&logs, "run-20261215-100000").unwrap();
        assert!(seen(&logs, "run-20261215-100000"));
        assert!(!seen(&logs, "run-20261215-100001"));
        let text = std::fs::read_to_string(logs.join(SEEN_FILE)).unwrap();
        assert_eq!(text.lines().count(), 1, "kept once");
        for i in 0..SEEN_KEPT + 10 {
            mark_seen(&logs, &format!("k{i}")).unwrap();
        }
        assert!(!seen(&logs, "k0") && seen(&logs, &format!("k{}", SEEN_KEPT + 9)));
        assert_eq!(
            std::fs::read_to_string(logs.join(SEEN_FILE))
                .unwrap()
                .lines()
                .count(),
            SEEN_KEPT
        );
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn the_queue_outlives_the_launcher_and_sent_entries_move_out() {
        let logs = scratch("queue");
        let a = file_name(1_797_330_000, Kind::Crash, "0000000a");
        let b = file_name(1_797_320_000, Kind::Freeze, "0000000b");
        enqueue(&logs, &a, "entry a\n").unwrap();
        enqueue(&logs, &b, "entry b\n").unwrap();
        // A file of another kind in the folder is not an entry.
        std::fs::write(logs.join(QUEUE_DIR).join("notes.txt"), "x").unwrap();
        std::fs::write(logs.join(QUEUE_DIR).join(format!("{a}.new")), "half").unwrap();
        // As a launcher started again finds it: the oldest first.
        let q = queued(&logs);
        assert_eq!(
            q.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            [b.as_str(), a.as_str()]
        );
        assert_eq!((q[0].kind, q[0].id.as_str()), (Kind::Freeze, "0000000b"));
        assert_eq!(std::fs::read_to_string(&q[1].path).unwrap(), "entry a\r\n");
        mark_sent(&logs, &b).unwrap();
        assert_eq!(queued(&logs).len(), 1);
        assert_eq!(
            sent(&logs)
                .iter()
                .map(|e| e.name.clone())
                .collect::<Vec<_>>(),
            std::slice::from_ref(&b)
        );
        assert!(enqueue(&logs, "..\\evil.txt", "x").is_err());
        assert!(mark_sent(&logs, "notes.txt").is_err());
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn only_the_newest_sent_entries_are_kept() {
        let logs = scratch("sent");
        for i in 0..(SENT_KEPT as u64 + 5) {
            let name = file_name(1_797_000_000 + i, Kind::Crash, &format!("{i:08x}"));
            enqueue(&logs, &name, "e").unwrap();
            mark_sent(&logs, &name).unwrap();
        }
        let kept = sent(&logs);
        assert_eq!(kept.len(), SENT_KEPT);
        assert_eq!(kept[0].id, format!("{:08x}", 5));
        let _ = std::fs::remove_dir_all(&logs);
    }
}
