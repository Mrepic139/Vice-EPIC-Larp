//! "Send problems" without a token: `ProblemsLog.txt` and the entries
//! waiting to be sent, stripped once more, in a zip saved in Downloads
//! (`problems-<stamp>.zip`; `logs\` when there is no Downloads folder) for
//! the player to drop into a chat, with the freeze clips Scroll Lock kept in game
//! (`larp_core::freezeclip`, the newest few) under `freeze-clips/`, and the
//! last two runs' own logs ([`RUN_LOGS`]) under `logs/`: a run that was only
//! slow logs no problem, and what it says of why is there alone. The token is never in it: it is not in `logs\`, and anything that reads as
//! one is stripped.

use std::path::{Path, PathBuf};

use super::store;
use crate::testpc::strip::{Private, strip_secrets};

/// The folder in the zip the freeze clips go in.
pub const CLIPS_DIR: &str = "freeze-clips";
/// The folder in the zip the newest Test my PC reports go in.
pub const TESTS_DIR: &str = "test-my-pc";
/// The Test my PC reports the zip takes, the newest.
pub const TESTS_KEPT: usize = 2;
/// The name in the zip of every run kept (`runs::all_kept`).
pub const RUNS_FILE: &str = "runs.txt";

/// The folder in the zip the runs' own logs go in.
pub const LOGS_DIR: &str = "logs";
/// The logs of the last run and the one before it, as they are named in
/// `logs`; the frame times only when their switch was on.
pub const RUN_LOGS: [&str; 5] =
    ["play.log", "play.prev.log", larp_core::hitches::FILE, larp_core::hitches::FILE_BEFORE, "frametimes.csv"];
/// Of a log longer than both together, its first and its last bytes: how the
/// run began and how it ended.
pub const HEAD_MAX: u64 = 1 << 20;
pub const TAIL_MAX: u64 = 12 << 20;

/// The file at `path`, or the `head` and the `tail` of a longer one, in whole
/// lines, with a line between them that says what was left out. None for a
/// file that is not there or empty.
fn ends(path: &Path, head: u64, tail: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut out = Vec::new();
    if len <= head + tail {
        f.take(head + tail).read_to_end(&mut out).ok()?;
        return (!out.is_empty()).then_some(out);
    }
    f.by_ref().take(head).read_to_end(&mut out).ok()?;
    out.truncate(out.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
    f.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut last = Vec::new();
    f.take(tail).read_to_end(&mut last).ok()?;
    let from = last.iter().position(|b| *b == b'\n').map_or(last.len(), |i| i + 1);
    let left = len.saturating_sub((out.len() + last.len() - from) as u64);
    out.extend_from_slice(format!("[{left} bytes left out here by the report]\n").as_bytes());
    out.extend_from_slice(&last[from..]);
    Some(out)
}

/// The newest Test my PC reports in `logs` (`vicelarp-test-<stamp>.txt`,
/// the stamp sorting by time), newest first, at most [`TESTS_KEPT`].
pub fn test_reports(logs: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(crate::testpc::is_report_name))
        .collect();
    found.sort();
    found.into_iter().rev().take(TESTS_KEPT).collect()
}

/// The zip's name for `now`.
pub fn zip_name(now: u64) -> String {
    format!("problems-{}.zip", crate::config::stamp(now))
}

/// The DOS time and date a zip keeps, from seconds since 1970 (UTC).
fn dos_time(at: u64) -> (u16, u16) {
    let stamp = crate::config::stamp(at);
    let n = |r: std::ops::Range<usize>| {
        stamp
            .get(r)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0)
    };
    let (year, month, day) = (n(0..4), n(4..6), n(6..8));
    let (hour, minute, second) = (n(9..11), n(11..13), n(13..15));
    let time = (hour << 11) | (minute << 5) | (second / 2);
    let date = (year.saturating_sub(1980) << 9) | (month << 5) | day;
    (time, date)
}

/// A zip of `files` (name, bytes), each deflated, dated `at`.
pub fn zip(files: &[(String, Vec<u8>)], at: u64) -> Vec<u8> {
    let (time, date) = dos_time(at);
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (name, data) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crate::crc32::of(&[data]);
        let offset = out.len() as u32;
        let name = name.as_bytes();
        // UTF-8 names (flag bit 11), deflated (method 8).
        let (flags, method) = (0x0800u16, 8u16);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, flags, method, time, date] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, packed.len() as u32, data.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [name.len() as u16, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(name);
        out.extend_from_slice(&packed);

        dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        for v in [20u16, 20, flags, method, time, date] {
            dir.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, packed.len() as u32, data.len() as u32] {
            dir.extend_from_slice(&v.to_le_bytes());
        }
        for v in [name.len() as u16, 0, 0, 0, 0] {
            dir.extend_from_slice(&v.to_le_bytes());
        }
        dir.extend_from_slice(&0u32.to_le_bytes());
        dir.extend_from_slice(&offset.to_le_bytes());
        dir.extend_from_slice(name);
    }
    let dir_at = out.len() as u32;
    out.extend_from_slice(&dir);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, files.len() as u16, files.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
    out.extend_from_slice(&dir_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Saves the zip of what is in `logs` in `to` and gives its path; why not,
/// in words. `runs`: every run kept, as [`RUNS_FILE`] (`runs::all_kept`),
/// so that a zip says how the game played even when nothing went wrong.
pub fn save(
    logs: &Path,
    to: &Path,
    private: &Private,
    secrets: &[&str],
    now: u64,
    runs: Option<&str>,
) -> Result<PathBuf, String> {
    let clean = |bytes: Vec<u8>| {
        strip_secrets(&String::from_utf8_lossy(&bytes), private, secrets).into_bytes()
    };
    let mut files = Vec::new();
    if let Ok(log) = std::fs::read(logs.join(store::LOG_FILE)) {
        files.push((store::LOG_FILE.to_owned(), clean(log)));
    }
    for item in store::queued(logs) {
        if let Ok(text) = std::fs::read(&item.path) {
            files.push((format!("{}/{}", store::QUEUE_DIR, item.name), clean(text)));
        }
    }
    for clip in larp_core::freezeclip::clips_in(logs).into_iter().take(larp_core::freezeclip::KEEP) {
        let name = clip.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        if let (Some(name), Ok(text)) = (name, std::fs::read(&clip)) {
            files.push((format!("{CLIPS_DIR}/{name}"), clean(text)));
        }
    }
    for report in test_reports(logs) {
        let name = report.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        if let (Some(name), Ok(text)) = (name, std::fs::read(&report)) {
            files.push((format!("{TESTS_DIR}/{name}"), clean(text)));
        }
    }
    if let Some(runs) = runs {
        files.push((RUNS_FILE.to_owned(), clean(runs.as_bytes().to_vec())));
    }
    for name in RUN_LOGS {
        if let Some(text) = ends(&logs.join(name), HEAD_MAX, TAIL_MAX) {
            files.push((format!("{LOGS_DIR}/{name}"), clean(text)));
        }
    }
    if files.is_empty() {
        return Err("No problem, run or Test my PC report is kept yet: play once, then send.".into());
    }
    let path = to.join(zip_name(now));
    let written = std::fs::create_dir_all(to).and_then(|()| crate::config::write_replacing(&path, zip(&files, now)));
    written.map_err(|e| {
        strip_secrets(
            &format!("The zip could not be saved in {} ({e}).", to.display()),
            private,
            secrets,
        )
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::super::entry::tests::private;
    use super::super::store::tests::scratch;
    use super::super::{Kind, file_name};
    use super::*;
    use crate::update::zip::Zip;

    #[test]
    fn the_zip_reads_back_as_written() {
        let dir = scratch("pack-zip");
        let big = "line of a log\n".repeat(5000).into_bytes();
        let files = vec![
            ("ProblemsLog.txt".to_owned(), big.clone()),
            (
                "problems-queue/20261215-103100-crash-0a1b2c3d.txt".to_owned(),
                b"entry".to_vec(),
            ),
            ("empty.txt".to_owned(), Vec::new()),
        ];
        let path = dir.join("x.zip");
        std::fs::write(&path, zip(&files, 1_797_330_660)).unwrap();
        let (mut z, entries) = Zip::open(&path).unwrap();
        assert_eq!(entries.len(), 3);
        for (e, (name, data)) in entries.iter().zip(&files) {
            assert_eq!(&e.name, name);
            assert_eq!(&z.read(e, 1 << 20).unwrap(), data);
        }
        assert!(entries[0].packed < big.len() as u64 / 10, "deflated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dos_time_is_the_entrys_own() {
        // 2026-12-15 10:31:00 UTC.
        let (time, date) = dos_time(1_797_330_660);
        assert_eq!((time >> 11, (time >> 5) & 63, (time & 31) * 2), (10, 31, 0));
        assert_eq!(
            ((date >> 9) + 1980, (date >> 5) & 15, date & 31),
            (2026, 12, 15)
        );
    }

    /// With no problem logged, the zip still says how the game played: the
    /// runs kept and the newest Test my PC reports, stripped.
    #[test]
    fn a_zip_with_no_problem_takes_the_runs_and_the_newest_tests() {
        let logs = scratch("pack-runs");
        let downloads = logs.join("Downloads");
        for stamp in ["20261214-200000", "20261215-200000", "20261216-090000"] {
            std::fs::write(logs.join(format!("vicelarp-test-{stamp}.txt")), format!("test {stamp} by Sam")).unwrap();
        }
        std::fs::write(logs.join("vicelarp-test-notes.md"), "not a report").unwrap();
        let runs = r"Run 8, 71.5 fps average; game in C:\Users\Sam\Games";
        let path = save(&logs, &downloads, &private(), &[], 1_797_330_700, Some(runs)).unwrap();
        let (mut z, entries) = Zip::open(&path).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "test-my-pc/vicelarp-test-20261216-090000.txt",
                "test-my-pc/vicelarp-test-20261215-200000.txt",
                RUNS_FILE,
            ]
        );
        let all: String = entries
            .iter()
            .map(|e| String::from_utf8(z.read(e, 1 << 20).unwrap()).unwrap())
            .collect();
        assert!(!all.contains("Sam"), "{all}");
        assert!(all.contains("71.5 fps average"), "{all}");
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn send_problems_zips_the_log_and_the_queue_stripped_again() {
        let logs = scratch("pack-save");
        let secret = format!("{}{}", "ghp_", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8");
        let downloads = logs.join("Downloads");
        assert!(
            save(&logs, &downloads, &private(), &[&secret], 0, None).is_err(),
            "nothing logged"
        );
        // Written by hand: an older launcher's entry, a token pasted in.
        std::fs::write(logs.join(store::LOG_FILE), format!("Sam saw {secret}\r\n")).unwrap();
        let name = file_name(1_797_330_660, Kind::Freeze, "0a1b2c3d");
        store::enqueue(&logs, &name, r"froze in C:\Users\Sam\Games").unwrap();
        let path = save(&logs, &downloads, &private(), &[&secret], 1_797_330_700, None).unwrap();
        assert_eq!(path, downloads.join("problems-20261215-103140.zip"));
        assert!(!crate::update::zip_name("problems-20261215-103140.zip"), "never taken for an update");
        let (mut z, entries) = Zip::open(&path).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["ProblemsLog.txt", &format!("problems-queue/{name}")]
        );
        let all: String = entries
            .iter()
            .map(|e| String::from_utf8(z.read(e, 1 << 20).unwrap()).unwrap())
            .collect();
        assert!(!all.contains("Sam") && !all.contains(&secret), "{all}");
        assert!(
            all.contains("<user> saw <token>") && all.contains(r"froze in <user folder>\Games"),
            "{all}"
        );
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn the_zip_takes_the_freeze_clips_stripped_and_alone_is_enough() {
        let logs = scratch("pack-clips");
        let downloads = logs.join("Downloads");
        let clip = |at: u64| larp_core::freezeclip::file_name(at, 1);
        std::fs::write(logs.join(clip(1_797_400_000)), "clip=1\nlog=read C:\\Users\\Sam\\x\n").unwrap();
        std::fs::write(logs.join(clip(1_797_400_100)), "clip=1\n").unwrap();
        // No problem logged, but a clip: the zip is made.
        let path = save(&logs, &downloads, &private(), &[], 1_797_400_200, None).unwrap();
        let (mut z, entries) = Zip::open(&path).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [format!("{CLIPS_DIR}/{}", clip(1_797_400_100)), format!("{CLIPS_DIR}/{}", clip(1_797_400_000))],
            "newest first; nothing else"
        );
        let old = String::from_utf8(z.read(&entries[1], 1 << 20).unwrap()).unwrap();
        assert!(!old.contains("Sam"), "{old}");
        let _ = std::fs::remove_dir_all(&logs);
    }

    /// A run that was only slow: nothing crashed, so its own log is all that
    /// says why. It goes in, the run before's with it, stripped.
    #[test]
    fn the_zip_takes_the_last_two_runs_own_logs_stripped() {
        let logs = scratch("pack-run-logs");
        let downloads = logs.join("Downloads");
        let secret = format!("{}{}", "ghp_", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8");
        let slow = format!("INFO larp: read C:\\Users\\Sam\\Games\\x {secret}\n15.2 fps, 65.8 ms on the GPU\n");
        std::fs::write(logs.join("play.log"), &slow).unwrap();
        std::fs::write(logs.join("play.prev.log"), "the run before\n").unwrap();
        std::fs::write(logs.join("freezes.txt"), "freeze=1\n").unwrap();
        std::fs::write(logs.join("frametimes.csv"), "").unwrap();
        std::fs::write(logs.join("something-else.txt"), "not taken").unwrap();
        let path = save(&logs, &downloads, &private(), &[&secret], 1_797_400_200, None).unwrap();
        let (mut z, entries) = Zip::open(&path).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["logs/play.log", "logs/play.prev.log", "logs/freezes.txt"]);
        let text = String::from_utf8(z.read(&entries[0], 1 << 20).unwrap()).unwrap();
        assert!(!text.contains("Sam") && !text.contains(&secret), "{text}");
        assert!(text.contains("15.2 fps, 65.8 ms on the GPU"), "{text}");
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_long_log_keeps_its_start_and_its_end_in_whole_lines() {
        let dir = scratch("pack-ends");
        let path = dir.join("play.log");
        let lines: String = (0..1000).map(|i| format!("line {i:04}\n")).collect();
        std::fs::write(&path, &lines).unwrap();
        assert_eq!(ends(&path, 5000, 5000).unwrap(), lines.as_bytes(), "whole when it fits");
        let text = String::from_utf8(ends(&path, 25, 35).unwrap()).unwrap();
        assert_eq!(
            text,
            "line 0000\nline 0001\n[9950 bytes left out here by the report]\nline 0997\nline 0998\nline 0999\n"
        );
        std::fs::write(&path, "").unwrap();
        assert_eq!(ends(&path, 25, 35), None);
        assert_eq!(ends(&dir.join("none"), 25, 35), None);
        // One line longer than both ends: only the note.
        std::fs::write(&path, "x".repeat(500)).unwrap();
        assert_eq!(ends(&path, 25, 35).unwrap(), b"[500 bytes left out here by the report]\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
