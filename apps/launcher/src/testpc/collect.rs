//! The test's run found by time and read, after its game has closed: the
//! play log the launcher started for it (by the start its first line
//! gives), the benchmark results larp wrote during it, and what that log
//! says of the PC and the run. Then the report is written.
//!
//! Only files written after the test's Play count: an older benchmark or
//! the run before is never taken for this one.

use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

use super::report::{self, Facts, Pc};
use super::strip::Private;
use super::{Done, Headline, Running, report_name};
use crate::bench::{self, Bench};
use crate::cardtimes::{self, CardTimes};
use crate::run::{self, FrameReport};

/// Seconds either side of a time two clocks of the same PC may disagree
/// by (a file's stamp, written a moment after it was taken).
const SLACK: u64 = 5;
/// The longest the launcher's own steps before the game (picking the
/// console, the save backup) may take: a log started later is another run's.
const LONGEST_START: u64 = 30 * 60;

/// The start the launcher writes on a play log's first line
/// (`[launcher] ViceLarp launcher 1.4.2, started 20261211-201503 UTC`), in
/// seconds since 1970.
pub fn log_started(first_line: &str) -> Option<u64> {
    let rest = first_line.split(", started ").nth(1)?;
    crate::config::unstamp(rest.split_whitespace().next()?)
}

/// Of `logs` (a path and the start its first line gives), the one the
/// test's game wrote: started after `launched` and, when the end was seen,
/// before `ended`; the earliest of those.
pub fn pick_log(logs: &[(PathBuf, Option<u64>)], launched: u64, ended: Option<u64>) -> Option<PathBuf> {
    let latest = (launched + LONGEST_START).min(ended.map_or(u64::MAX, |e| e + SLACK));
    logs.iter()
        .filter_map(|(path, started)| Some((path, (*started)?)))
        .filter(|(_, s)| *s + SLACK >= launched && *s <= latest)
        .min_by_key(|(_, s)| *s)
        .map(|(path, _)| path.clone())
}

/// When a benchmark's window started: as its file says, else as its name
/// does (`benchmark-YYYYMMDD-HHMMSS.txt`).
pub fn bench_time(b: &Bench) -> Option<u64> {
    b.started.or_else(|| {
        let stem = b.file.file_stem()?.to_str()?;
        crate::config::unstamp(stem.get("benchmark-".len()..)?)
    })
}

/// The benchmarks of `all` run between `launched` and `until`, the newest
/// first.
pub fn pick_benches(all: Vec<Bench>, launched: u64, until: u64) -> Vec<Bench> {
    let mut picked: Vec<(u64, Bench)> = all
        .into_iter()
        .filter_map(|b| Some((bench_time(&b)?, b)))
        .filter(|(t, _)| *t >= launched && *t <= until + SLACK)
        .collect();
    picked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.file.cmp(&a.1.file)));
    picked.into_iter().map(|(_, b)| b).collect()
}

/// The benchmark results in `logs` whose names are from `launched` on.
fn benches_since(logs: &Path, launched: u64) -> Vec<Bench> {
    let Ok(entries) = std::fs::read_dir(logs) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| bench::is_result(&e.file_name().to_string_lossy()))
        .filter(|e| {
            // An old result is not read at all.
            let name = e.file_name().to_string_lossy().into_owned();
            let stamp = name.get("benchmark-".len().."benchmark-".len() + 15).and_then(crate::config::unstamp);
            stamp.is_none_or(|s| s + SLACK >= launched)
        })
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() < 64 * 1024))
        .filter_map(|e| {
            let text = std::fs::read(e.path()).ok()?;
            let mut b = Bench::parse(&String::from_utf8_lossy(&text));
            b.file = e.path();
            Some(b)
        })
        .collect()
}

/// What a play log says that the report takes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogFacts {
    /// larp's own header lines, after their names: `build v1.3.0-amd (AMD
    /// build), commit 0123456789ab`, `Windows 10.0 build 26100`, ...
    pub larp: Option<String>,
    pub os: Option<String>,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    pub gpu: Option<String>,
    pub card_times: Option<CardTimes>,
    /// The upscaler version that answered: `FSR 4.0.2`.
    pub upscaler: Option<String>,
    pub frames: Option<FrameReport>,
}

/// The header lines' names, as larp prints them (a name, then the text
/// from the 16th column).
const LARP: &str = "larp           ";
const OS: &str = "os             ";
const CPU: &str = "cpu            ";
const MEMORY: &str = "memory         ";
const GPU: &str = "gpu            ";

/// The facts of a play log, read in one pass.
pub fn read_log(log: impl BufRead) -> std::io::Result<LogFacts> {
    let needles = [
        LARP,
        OS,
        CPU,
        MEMORY,
        GPU,
        cardtimes::START,
        cardtimes::UPSCALER_MADE,
        run::FRAME_REPORT,
    ];
    let found = cardtimes::last_lines_with(log, &needles)?;
    let line = |i: usize| found.get(i).cloned().flatten().map(|l| run::strip_ansi(&l));
    // A header line is the name at the line's start: the same words inside
    // another line are not it.
    let header = |i: usize, name: &str| {
        line(i)
            .and_then(|l| l.trim_start().strip_prefix(name).map(|v| v.trim().to_owned()))
            .filter(|v| !v.is_empty())
    };
    Ok(LogFacts {
        larp: header(0, LARP),
        os: header(1, OS),
        cpu: header(2, CPU),
        memory: header(3, MEMORY),
        gpu: header(4, GPU),
        card_times: line(5).and_then(|l| cardtimes::parse(&l)),
        upscaler: line(6).and_then(|l| cardtimes::upscaler_of(&l)),
        frames: line(7).and_then(|l| run::frame_report(&l)),
    })
}

/// What the test needs from the window, sent to the thread that puts the
/// report together.
#[derive(Debug, Clone)]
pub struct Job {
    pub logs: PathBuf,
    pub run: Running,
    /// Now, in seconds since 1970: the latest a result of the run can be
    /// when its end was not seen, and the report's time.
    pub now: u64,
    pub pc: Pc,
    pub private: Private,
}

/// What the launcher knows of this PC itself: the card it found and the
/// display's rate, and what Windows says of the rest.
pub fn this_pc(card: Option<crate::gpu::Card>, refresh_hz: Option<u32>) -> Pc {
    let launcher = match crate::BUILD_SHA {
        Some(sha) => format!("{}, commit {}", crate::VERSION, sha.get(..12).unwrap_or(sha)),
        None => crate::VERSION.to_owned(),
    };
    Pc {
        card,
        refresh_hz,
        ram_gib: crate::gpu::ram_gib(),
        cpu: crate::pccheck::cpu_name(),
        windows: crate::pccheck::windows_version(),
        launcher,
        more: crate::telemetry::report_rows(&crate::telemetry::read_facts()),
    }
}

/// The test's report: its run's files found and read, written to `logs`.
/// An error says why it could not be written.
pub fn collect(job: &Job) -> Result<Done, String> {
    let r = &job.run;
    let candidates: Vec<(PathBuf, Option<u64>)> = ["play.log", "play.prev.log"]
        .iter()
        .map(|name| {
            let path = job.logs.join(name);
            let first = std::fs::File::open(&path).ok().and_then(|f| {
                let mut line = String::new();
                // The launcher's own line: short, whatever follows it.
                std::io::BufReader::new(f).take(4096).read_line(&mut line).ok()?;
                Some(line)
            });
            let started = first.as_deref().and_then(log_started);
            (path, started)
        })
        .collect();
    let log = pick_log(&candidates, r.launched, r.end.map(|e| e.at));
    let facts = log
        .as_ref()
        .and_then(|path| std::fs::File::open(path).ok())
        .and_then(|f| read_log(std::io::BufReader::new(f)).ok())
        .unwrap_or_default();
    let until = r.end.map_or(job.now, |e| e.at);
    let benches = pick_benches(benches_since(&job.logs, r.launched), r.launched, until);
    let f = Facts {
        written: job.now,
        run: r,
        log: log.as_deref().map(log_name),
        lines: facts,
        benches,
        pc: job.pc.clone(),
    };
    let text = report::text(&f, &job.private);
    let file = write(&job.logs, job.now, &text)?;
    Ok(Done {
        file,
        written: job.now,
        bench: f.benches.first().map(Headline::of),
        run: f.lines.frames.map(|r| (r.average_fps, r.p99_ms, r.low1_fps)),
        menu: r.menu,
    })
}

/// `logs\play.log`, as the player finds it beside the launcher.
pub fn log_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    format!("logs\\{name}")
}

/// Writes `text` as the report of `now` in `logs` (lines ending as Notepad
/// reads them everywhere), whole or not at all; its file name. A second
/// test in the same second gets a number after the time.
fn write(logs: &Path, now: u64, text: &str) -> Result<String, String> {
    let first = report_name(now);
    let fail = |e: std::io::Error| {
        format!(
            "The report could not be written in logs\\ ({e}). Free some disk space or close what \
             holds the folder, then press Try again."
        )
    };
    std::fs::create_dir_all(logs).map_err(fail)?;
    let name = (1..100)
        .map(|n| if n == 1 { first.clone() } else { first.replace(".txt", &format!("-{n}.txt")) })
        .find(|name| !logs.join(name).exists())
        .ok_or_else(|| fail(std::io::Error::other("too many reports this second")))?;
    let crlf = text.replace("\r\n", "\n").replace('\n', "\r\n");
    crate::config::write_replacing(&logs.join(&name), crlf).map_err(fail)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{stamp, unstamp};

    const LAUNCHED: u64 = 1_796_774_399; // 2026-12-08 23:59:59 UTC

    /// `2026-11-12T00:04:59Z`, as larp writes a benchmark's start.
    fn rfc3339(secs: u64) -> String {
        let s = stamp(secs);
        format!("{}-{}-{}T{}:{}:{}Z", &s[0..4], &s[4..6], &s[6..8], &s[9..11], &s[11..13], &s[13..15])
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-testpc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_logs_start_is_read_from_its_first_line() {
        let line = format!("[launcher] ViceLarp launcher 1.4.2, started {} UTC\n", stamp(LAUNCHED));
        assert_eq!(log_started(&line), Some(LAUNCHED));
        assert_eq!(log_started("[launcher] ViceLarp launcher 1.4.2"), None);
        assert_eq!(log_started("larp           build v1"), None);
        assert_eq!(log_started(", started soon UTC"), None);
    }

    #[test]
    fn the_log_of_the_test_is_the_one_started_after_its_play() {
        let (now, prev) = (PathBuf::from("play.log"), PathBuf::from("play.prev.log"));
        let logs = |a: Option<u64>, b: Option<u64>| vec![(now.clone(), a), (prev.clone(), b)];
        // Started 40 s after Play (the save backup), the run before an hour earlier.
        assert_eq!(pick_log(&logs(Some(LAUNCHED + 40), Some(LAUNCHED - 3600)), LAUNCHED, None), Some(now.clone()));
        // A normal run after the test (the launcher closed meanwhile): the test's is the earlier.
        assert_eq!(
            pick_log(&logs(Some(LAUNCHED + 2000), Some(LAUNCHED + 30)), LAUNCHED, Some(LAUNCHED + 1500)),
            Some(prev.clone())
        );
        assert_eq!(pick_log(&logs(Some(LAUNCHED + 2000), Some(LAUNCHED + 30)), LAUNCHED, None), Some(prev.clone()));
        // A clock a second or two apart still counts.
        assert_eq!(pick_log(&logs(Some(LAUNCHED - 2), None), LAUNCHED, None), Some(now.clone()));
        // Nothing from this run: no log, whatever else there is.
        assert_eq!(pick_log(&logs(Some(LAUNCHED - 600), None), LAUNCHED, None), None);
        assert_eq!(pick_log(&logs(None, None), LAUNCHED, None), None);
        assert_eq!(pick_log(&logs(Some(LAUNCHED + LONGEST_START + 1), None), LAUNCHED, None), None);
        // Started after the end the launcher saw: another run's.
        assert_eq!(pick_log(&logs(Some(LAUNCHED + 900), None), LAUNCHED, Some(LAUNCHED + 600)), None);
    }

    fn bench_at(name_time: u64, started: Option<u64>, avg: f64) -> Bench {
        Bench {
            file: PathBuf::from(format!("benchmark-{}.txt", stamp(name_time))),
            started,
            avg_fps: Some(avg),
            ..Bench::default()
        }
    }

    #[test]
    fn only_the_benchmarks_of_the_run_count_the_newest_first() {
        let all = vec![
            bench_at(LAUNCHED - 60, Some(LAUNCHED - 60), 1.0),
            bench_at(LAUNCHED + 300, Some(LAUNCHED + 300), 2.0),
            bench_at(LAUNCHED + 700, None, 3.0),
            bench_at(LAUNCHED + 5000, Some(LAUNCHED + 5000), 4.0),
        ];
        let picked = pick_benches(all.clone(), LAUNCHED, LAUNCHED + 900);
        let avgs: Vec<f64> = picked.iter().filter_map(|b| b.avg_fps).collect();
        assert_eq!(avgs, [3.0, 2.0]);
        // The end not seen: up to now.
        let picked = pick_benches(all, LAUNCHED, LAUNCHED + 6000);
        assert_eq!(picked.first().and_then(|b| b.avg_fps), Some(4.0));
        assert!(pick_benches(vec![bench_at(LAUNCHED - 1, None, 1.0)], LAUNCHED, LAUNCHED + 60).is_empty());
        // No time at all: not this run's.
        let unknown = Bench { file: PathBuf::from("benchmark-x.txt"), ..Bench::default() };
        assert!(pick_benches(vec![unknown], 0, u64::MAX - SLACK).is_empty());
    }

    const LOG: &str = "[launcher] ViceLarp launcher 1.4.2, started 20261209-000039 UTC\n\
larp           build v1.3.0-amd (AMD build), commit 0123456789ab\n\
exe            larp.exe 3 bytes, SHA-256 ba78\n\
os             Windows 10.0 build 26100\n\
cpu            AMD Ryzen 7 9700X 8-Core Processor, 16 logical processors\n\
memory         32768 MB of RAM; commit limit 40960 MB (RAM and page file)\n\
gpu            AMD Radeon RX 9070 XT (vendor 0x1002, device 0x7550), driver 32.0.21001.9005, 16304 MB of its own memory, the system's budget for this process 15600 MB\n\
\x1b[32mINFO\x1b[0m larp_gpu::fsr: FSR: the title's upscaler context made max_upscale=\"2560x1440\" runs=\"4.0.2\"\n\
INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), per frame over 10234 frames: graphics queue 6.12 ms in 41 kinds, compute queue 1.05 ms in 3 kinds; the heaviest as ms a frame (stretches a frame, the longest stretch in ms): draws 2.410 (310.0, 0.90); layer: upscaling 1.203 (1.0, 1.30)\n\
INFO larp: frame times over the whole run (the title's frames, from 10 s after the first): 52011 frames in 440.0 s; average 118.2 fps (8.46 ms); median 8.30 ms, 95th percentile 11.20, 99th 14.80, 99.9th 22.10, longest 41.00; 1% low 76.3 fps, 0.1% low 51.3 fps; frames of 50 ms or more 0, of 100 ms or more 0\n";

    #[test]
    fn a_play_log_gives_the_pc_and_the_run() {
        let facts = read_log(std::io::Cursor::new(LOG)).unwrap();
        assert_eq!(facts.larp.as_deref(), Some("build v1.3.0-amd (AMD build), commit 0123456789ab"));
        assert_eq!(facts.os.as_deref(), Some("Windows 10.0 build 26100"));
        assert_eq!(facts.cpu.as_deref(), Some("AMD Ryzen 7 9700X 8-Core Processor, 16 logical processors"));
        assert!(facts.memory.as_deref().is_some_and(|m| m.starts_with("32768 MB of RAM")));
        assert!(facts.gpu.as_deref().is_some_and(|g| g.starts_with("AMD Radeon RX 9070 XT (vendor")), "{facts:?}");
        assert_eq!(facts.upscaler.as_deref(), Some("FSR 4.0.2"));
        let t = facts.card_times.expect("card times");
        assert_eq!(t.graphics, Some((6.12, 41)));
        assert_eq!(t.heaviest.len(), 2);
        let frames = facts.frames.expect("frames");
        assert_eq!((frames.average_fps, frames.low1_fps, frames.p99_ms), (118.2, 76.3, 14.8));
        // A log of something else gives nothing.
        assert_eq!(read_log(std::io::Cursor::new("nothing here\n")).unwrap(), LogFacts::default());
    }

    fn job(logs: &Path, end: Option<u64>) -> Job {
        Job {
            logs: logs.to_path_buf(),
            run: Running {
                launched: LAUNCHED,
                key: "F9".into(),
                chord: true,
                menu: true,
                shaders: "Already prepared for this build and driver.".into(),
                end: end.map(|at| super::super::End { at, code: Some(0), seconds: at - LAUNCHED, stopped: false }),
                ..Running::default()
            },
            now: LAUNCHED + 1000,
            pc: Pc::default(),
            private: Private::default(),
        }
    }

    #[test]
    fn the_report_takes_this_runs_files_and_no_others() {
        let logs = scratch("collect");
        std::fs::write(logs.join("play.log"), LOG).unwrap();
        std::fs::write(
            logs.join("play.prev.log"),
            "[launcher] ViceLarp launcher 1.4.0, started 20261208-100000 UTC\nlarp           build v1.2.0\n",
        )
        .unwrap();
        let bench = |at: u64, avg: f64| {
            format!(
                "version=1\nstarted={}\navg_fps={avg}\nlow1_fps=98.4\np99_ms=11.42\nlongest_ms=38.7\nover_50ms=0\nframe_generation=off\n",
                rfc3339(at)
            )
        };
        std::fs::write(logs.join(format!("benchmark-{}.txt", stamp(LAUNCHED - 86_400))), bench(LAUNCHED - 86_400, 50.0)).unwrap();
        std::fs::write(logs.join(format!("benchmark-{}.txt", stamp(LAUNCHED + 300))), bench(LAUNCHED + 300, 142.6)).unwrap();

        let done = collect(&job(&logs, Some(LAUNCHED + 900))).unwrap();
        assert_eq!(done.file, report_name(LAUNCHED + 1000));
        let h = done.bench.expect("the run's benchmark");
        assert_eq!((h.avg_fps, h.low1_fps, h.over_50ms), (Some(142.6), Some(98.4), Some(0)));
        assert_eq!(done.run, Some((118.2, 14.8, 76.3)));
        let text = std::fs::read_to_string(logs.join(&done.file)).unwrap();
        assert!(text.contains("\r\n"), "lines end as Notepad reads them");
        assert!(text.contains("142.6 fps") && !text.contains("50.0 fps"), "{text}");
        assert!(text.contains("FSR 4.0.2") && text.contains("32.0.21001.9005"), "{text}");
        assert!(text.contains("logs\\play.log"), "{text}");

        // A second test in the same second does not write over the first.
        let again = collect(&job(&logs, Some(LAUNCHED + 900))).unwrap();
        assert_ne!(again.file, done.file);
        assert!(super::super::is_report_name(&again.file));
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn without_a_benchmark_or_a_log_the_report_still_has_the_rest() {
        let logs = scratch("collect-none");
        let done = collect(&job(&logs, None)).unwrap();
        assert_eq!((done.bench, done.run), (None, None));
        let text = std::fs::read_to_string(logs.join(&done.file)).unwrap();
        assert!(text.contains("benchmark: not run"), "{text}");
        assert!(text.contains("Already prepared for this build and driver."), "{text}");
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_report_that_cannot_be_written_says_so() {
        let dir = scratch("collect-blocked");
        // A file where the logs folder should be.
        let logs = dir.join("logs");
        std::fs::write(&logs, "not a folder").unwrap();
        let err = collect(&job(&logs, None)).unwrap_err();
        assert!(err.starts_with("The report could not be written"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_of_a_benchmark_name_is_its_time_when_the_file_has_none() {
        let b = bench_at(LAUNCHED, None, 1.0);
        assert_eq!(bench_time(&b), Some(LAUNCHED));
        assert_eq!(unstamp(&stamp(LAUNCHED)), Some(LAUNCHED));
    }
}
