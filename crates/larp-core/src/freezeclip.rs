//! The freeze clip: Scroll Lock in game keeps the last [`SECS`] seconds of frame
//! times, the hitches among them with what was seen, and the log's last
//! lines, in `logs\freeze-clip-<time>.txt`. Pressed right after a stutter,
//! it is the stutter with what led up to it; the launcher's Send problems
//! zip takes the newest [`KEEP`] of them.
//!
//! **What a frame costs.** Each of the title's presents
//! ([`crate::frametimes::present_interval`], through [`frame`]) stores one
//! word in a ring of [`SLOTS`] and moves its count on: two loads and two
//! stores of atomics, no lock and no allocation. Only the present thread
//! writes the ring; a clip reads it from its own thread, one whole word a
//! frame, so a frame is in it whole or not at all.
//!
//! **The key.** Read where F2 is (`larp_hle`'s gameinput, and
//! `larp_gpu::overlay::perf`'s own look at the key): [`key`] takes a press
//! once a [`AGAIN_MS`] at most, so the two readings of one press make one
//! clip, and writes it on a thread of its own: nothing waits on the disk.
//!
//! The file holds no path and no name of the PC or its user but what the
//! log's lines carry; the launcher strips those before a clip leaves the PC.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The key: Scroll Lock, which neither larp, the GG menus nor Kerosene
/// take (every F key is someone's). Its virtual-key code and its name.
pub const KEY_VK: u8 = 0x91;
pub const KEY_NAME: &str = "Scroll Lock";
/// How far back a clip goes (s).
pub const SECS: u64 = 10;
/// Frames the ring holds: [`SECS`] at 400 fps.
pub const SLOTS: usize = 4096;
/// A second press within this long of a clip makes none (ms).
pub const AGAIN_MS: u64 = 3000;
/// The clips kept in the logs folder: older ones are removed.
pub const KEEP: usize = 5;
/// The start and end of a clip's file name.
pub const PREFIX: &str = "freeze-clip-";
pub const SUFFIX: &str = ".txt";
/// The log's lines a clip keeps, read from its last [`LOG_TAIL_BYTES`].
pub const LOG_LINES: usize = 120;
pub const LOG_TAIL_BYTES: u64 = 64 * 1024;

/// The last [`SLOTS`] frames, one word each: when it ended, in ms since
/// the first present, plus one (0: no frame), above; its time (µs) below.
/// One thread puts frames in ([`Frames::push`]); any may read them.
pub struct Frames {
    ring: [AtomicU64; SLOTS],
    /// Frames put in so far.
    count: AtomicU64,
}

impl Default for Frames {
    fn default() -> Self {
        Self::new()
    }
}

impl Frames {
    pub const fn new() -> Frames {
        Frames { ring: [const { AtomicU64::new(0) }; SLOTS], count: AtomicU64::new(0) }
    }

    /// A frame that ended `since` after the first present, `us` long.
    pub fn push(&self, since: Duration, us: u32) {
        let n = self.count.load(Relaxed);
        self.ring[(n % SLOTS as u64) as usize].store(pack(since, us), Relaxed);
        self.count.store(n + 1, Relaxed);
    }

    /// Frames put in so far.
    pub fn count(&self) -> u64 {
        self.count.load(Relaxed)
    }

    /// The frames that ended at or after `from_ms` (ms since the first
    /// present), oldest first: `(at_ms, us)`.
    pub fn since(&self, from_ms: u64) -> Vec<(u64, u32)> {
        let count = self.count.load(Relaxed);
        let n = count.min(SLOTS as u64);
        let mut out = Vec::with_capacity(n as usize);
        for i in (count - n)..count {
            let word = self.ring[(i % SLOTS as u64) as usize].load(Relaxed);
            let at = word >> 32;
            if at == 0 {
                continue;
            }
            let at_ms = at - 1;
            if at_ms >= from_ms {
                out.push((at_ms, word as u32));
            }
        }
        // A frame put in while this read the ring may stand out of order.
        out.sort_by_key(|f| f.0);
        out
    }
}

/// This run's frames.
static FRAMES: Frames = Frames::new();

/// The title presented `since` after its first present, `us` after its
/// present before.
pub(crate) fn frame(since: Duration, us: u32) {
    FRAMES.push(since, us);
}

fn pack(since: Duration, us: u32) -> u64 {
    let ms = u32::try_from(since.as_millis()).unwrap_or(u32::MAX - 1) + 1;
    (u64::from(ms) << 32) | u64::from(us)
}

/// A hitch in a clip: when (ms since the first present), how long (µs), and
/// in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hitch {
    pub at_ms: u64,
    pub us: u32,
    pub words: String,
}

/// What a clip says, made from its frames.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Clip {
    /// When the key was pressed, in ms since the first present.
    pub at_ms: u64,
    /// The frames, oldest first: `(at_ms, us)`.
    pub frames: Vec<(u64, u32)>,
    pub hitches: Vec<Hitch>,
    /// The log's last lines, oldest first.
    pub log: Vec<String>,
    /// Seconds since 1970 when it was written; the build and the card
    /// (`crate::runinfo`).
    pub written: u64,
    pub build: Option<String>,
    pub gpu: Option<String>,
}

fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

/// The `p`th hundredth of `sorted` (µs, shortest first).
fn percentile(sorted: &[u32], p: usize) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[((sorted.len() - 1) * p).div_ceil(100).min(sorted.len() - 1)]
}

/// The clip's text: one `key=value` a line, `#` lines in words.
pub fn text(clip: &Clip) -> String {
    let mut sorted: Vec<u32> = clip.frames.iter().map(|f| f.1).collect();
    sorted.sort_unstable();
    let total: u64 = sorted.iter().map(|&u| u64::from(u)).sum();
    let span_ms = clip.frames.first().map_or(0, |f| clip.at_ms.saturating_sub(f.0.saturating_sub(u64::from(f.1) / 1000)));
    let mut s = String::new();
    let _ = writeln!(s, "# ViceLarp freeze clip: the last {SECS} s of frame times before {KEY_NAME} was pressed.");
    let _ = writeln!(s, "clip=1");
    let _ = writeln!(s, "written={}", clip.written);
    if let Some(b) = &clip.build {
        let _ = writeln!(s, "build={b}");
    }
    if let Some(g) = &clip.gpu {
        let _ = writeln!(s, "gpu={g}");
    }
    let _ = writeln!(s, "played_s={}", clip.at_ms / 1000);
    let _ = writeln!(s, "seconds={:.1}", span_ms as f64 / 1000.0);
    let _ = writeln!(s, "frames={}", sorted.len());
    let fps = if total > 0 { sorted.len() as f64 * 1_000_000.0 / total as f64 } else { 0.0 };
    let _ = writeln!(s, "fps={fps:.1}");
    let _ = writeln!(s, "median_ms={}", ms(u64::from(percentile(&sorted, 50))));
    let _ = writeln!(s, "p99_ms={}", ms(u64::from(percentile(&sorted, 99))));
    let _ = writeln!(s, "worst_ms={}", ms(u64::from(sorted.last().copied().unwrap_or(0))));
    let _ = writeln!(s, "hitches={}", clip.hitches.len());
    if !clip.hitches.is_empty() {
        let _ = writeln!(s, "# Each hitch: seconds before {KEY_NAME}, its time (ms), and what was seen.");
        for h in &clip.hitches {
            let before = clip.at_ms.saturating_sub(h.at_ms) as f64 / 1000.0;
            let _ = writeln!(s, "hitch=-{before:.2}|{}|{}", ms(u64::from(h.us)), h.words.replace(['\r', '\n'], " "));
        }
    }
    let _ = writeln!(s, "# Frame times (ms), oldest first, 20 a line; at= is seconds before {KEY_NAME}.");
    for chunk in clip.frames.chunks(20) {
        let before = clip.at_ms.saturating_sub(chunk[0].0) as f64 / 1000.0;
        let times: Vec<String> = chunk.iter().map(|f| ms(u64::from(f.1))).collect();
        let _ = writeln!(s, "times=at -{before:.2}: {}", times.join(","));
    }
    if !clip.log.is_empty() {
        let _ = writeln!(s, "# The log's last {} lines when {KEY_NAME} was pressed.", clip.log.len());
        for line in &clip.log {
            let _ = writeln!(s, "log={line}");
        }
    }
    s
}

/// The last `lines` lines of the file at `path`, read from its last
/// `bytes`: none when it cannot be read.
pub fn tail(path: &Path, bytes: u64, lines: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let from = len.saturating_sub(bytes);
    if file.seek(SeekFrom::Start(from)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.take(bytes).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let mut all: Vec<&str> = text.lines().collect();
    // Read from the middle of a file: its first line may be a part.
    if from > 0 && !all.is_empty() {
        all.remove(0);
    }
    let skip = all.len().saturating_sub(lines);
    all[skip..].iter().map(|l| l.trim_end_matches('\r').to_owned()).collect()
}

/// A clip's file name for `written` (seconds since 1970) and its count in
/// the run (two in one second do not meet).
pub fn file_name(written: u64, nth: u64) -> String {
    format!("{PREFIX}{written}-{nth}{SUFFIX}")
}

/// Whether `name` is a clip's file name.
pub fn is_clip_name(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(SUFFIX))
        .is_some_and(|mid| !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

/// The clips in `dir`, newest first (by their time, then their count).
pub fn clips_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<((u64, u64), PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            if !is_clip_name(&name) {
                return None;
            }
            let mid = &name[PREFIX.len()..name.len() - SUFFIX.len()];
            let (at, nth) = mid.split_once('-').unwrap_or((mid, "0"));
            Some(((at.parse().ok()?, nth.parse().unwrap_or(0)), e.path()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|f| f.1).collect()
}

/// Writes `clip` into `dir` and removes the clips past the newest
/// [`KEEP`]; the file's path.
pub fn write_into(dir: &Path, clip: &Clip, nth: u64) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(clip.written, nth));
    let part = dir.join(format!("{}.part", file_name(clip.written, nth)));
    if let Err(e) = std::fs::write(&part, text(clip)).and_then(|()| std::fs::rename(&part, &path)) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    for old in clips_in(dir).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// The clip now, `since` after the first present: the ring's last [`SECS`]
/// and the hitches the run's records have in that time.
pub fn make(since: Duration, log: Vec<String>) -> Clip {
    let at_ms = u64::try_from(since.as_millis()).unwrap_or(u64::MAX);
    let from_ms = at_ms.saturating_sub(SECS * 1000);
    let mut hitches: Vec<Hitch> = crate::hitches::RUN
        .kept()
        .iter()
        .filter(|r| r.at_ms >= from_ms && r.at_ms <= at_ms)
        .map(|r| Hitch { at_ms: r.at_ms, us: r.us, words: crate::hitches::words(r) })
        .collect();
    hitches.sort_by_key(|h| h.at_ms);
    hitches.dedup_by_key(|h| h.at_ms);
    Clip {
        at_ms,
        frames: FRAMES.since(from_ms),
        hitches,
        log,
        written: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        build: crate::runinfo::get("larp"),
        gpu: crate::runinfo::get("gpu"),
    }
}

/// Says a clip was kept, or why not, in game (set by the menus' crate).
static NOTICE: OnceLock<fn(bool)> = OnceLock::new();

/// How a clip's outcome is said in game: `ok` it was written.
pub fn notice_with(notice: fn(bool)) {
    let _ = NOTICE.set(notice);
}

/// Whether the key is held, as last seen.
static HELD: AtomicBool = AtomicBool::new(false);
/// When the last clip was made, in ms since [`epoch`], plus one.
static LAST: AtomicU64 = AtomicU64::new(0);
/// Clips made in this run.
static MADE: AtomicU64 = AtomicU64::new(0);

fn epoch() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Whether a press at `now_ms` makes a clip, the last made at `last` (ms,
/// plus one; 0: none yet).
fn due(last: u64, now_ms: u64) -> bool {
    last == 0 || now_ms + 1 >= last + AGAIN_MS
}

/// The key seen held or not: a press makes a clip, on its own thread.
pub fn key(held: bool) {
    if HELD.swap(held, Relaxed) == held || !held {
        return;
    }
    let now_ms = u64::try_from(epoch().elapsed().as_millis()).unwrap_or(u64::MAX - 1);
    let last = LAST.load(Relaxed);
    if !due(last, now_ms) || LAST.compare_exchange(last, now_ms + 1, Relaxed, Relaxed).is_err() {
        return;
    }
    let Some(since) = crate::frametimes::since_first(Instant::now()) else {
        return;
    };
    let nth = MADE.fetch_add(1, Relaxed) + 1;
    let spawned = std::thread::Builder::new().name("freeze-clip".into()).spawn(move || {
        let Some(dir) = crate::frametimes::logs_dir() else {
            return;
        };
        let log = tail(&dir.join("play.log"), LOG_TAIL_BYTES, LOG_LINES);
        let clip = make(since, log);
        let ok = match write_into(&dir, &clip, nth) {
            Ok(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                tracing::info!(
                    "freeze clip kept: logs\\{name} ({} frames over {SECS} s, {} hitches)",
                    clip.frames.len(),
                    clip.hitches.len()
                );
                true
            }
            Err(e) => {
                tracing::warn!("freeze clip not written: {e}");
                false
            }
        };
        if let Some(notice) = NOTICE.get() {
            notice(ok);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("freeze clip not started: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-freezeclip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_frame_is_one_word_and_reads_back_whole() {
        let w = pack(Duration::from_millis(12_345), 6_944);
        assert_eq!(w >> 32, 12_346, "plus one: 0 is no frame");
        assert_eq!(w as u32, 6_944);
        assert_eq!(pack(Duration::from_secs(u64::from(u32::MAX)), 1) >> 32, u64::from(u32::MAX));
    }

    #[test]
    fn the_ring_gives_the_last_seconds_oldest_first() {
        let frames = Box::new(Frames::new());
        assert!(frames.since(0).is_empty());
        let start = 1_000_000u64;
        // 6000 frames of 5 ms: more than the ring holds.
        for i in 0..6000u64 {
            frames.push(Duration::from_millis(start + i * 5), 5_000 + (i % 7) as u32);
        }
        assert_eq!(frames.count(), 6000);
        let end = start + 5999 * 5;
        let got = frames.since(end - SECS * 1000);
        assert_eq!(got.len(), 2001, "10 s of 5 ms frames, both ends counted");
        assert!(got.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(got.last().unwrap().0, end);
        let all = frames.since(0);
        assert_eq!(all.len(), SLOTS, "no more than the ring holds");
        assert_eq!(all[0].0, end - (SLOTS as u64 - 1) * 5);
    }

    #[test]
    fn a_clip_says_its_figures_its_hitches_and_its_log() {
        let mut frames: Vec<(u64, u32)> = (0..100u64).map(|i| (50_000 + i * 7, 7_000)).collect();
        frames.push((50_800, 412_000));
        let clip = Clip {
            at_ms: 51_000,
            frames,
            hitches: vec![Hitch { at_ms: 50_800, us: 412_000, words: "a pipeline was made\nin the frame".into() }],
            log: vec!["larp: one".into(), "larp: two".into()],
            written: 1_797_400_000,
            build: Some("0.1.0 abcd1234".into()),
            gpu: Some("Radeon RX 9070 XT".into()),
        };
        let t = text(&clip);
        for line in [
            "clip=1",
            "written=1797400000",
            "build=0.1.0 abcd1234",
            "played_s=51",
            "frames=101",
            "median_ms=7.0",
            "worst_ms=412.0",
            "hitches=1",
            "hitch=-0.20|412.0|a pipeline was made in the frame",
            "log=larp: two",
        ] {
            assert!(t.lines().any(|l| l == line), "{line} in\n{t}");
        }
        let times: Vec<&str> = t.lines().filter(|l| l.starts_with("times=")).collect();
        assert_eq!(times.len(), 6, "101 frames, 20 a line");
        assert!(times[0].starts_with("times=at -1.00: 7.0,7.0"), "{}", times[0]);
        assert!(!t.contains('\r'));
        // Nothing yet: still a file that says so.
        let empty = text(&Clip::default());
        assert!(empty.contains("frames=0") && empty.contains("fps=0.0"), "{empty}");
    }

    #[test]
    fn only_the_newest_clips_stay() {
        let dir = scratch("keep");
        std::fs::write(dir.join("freezes.txt"), "not a clip").unwrap();
        let mut clip = Clip::default();
        for i in 0..(KEEP as u64 + 3) {
            clip.written = 1_797_400_000 + i;
            write_into(&dir, &clip, 1).unwrap();
        }
        let left = clips_in(&dir);
        assert_eq!(left.len(), KEEP);
        assert_eq!(left[0], dir.join(file_name(1_797_400_000 + KEEP as u64 + 2, 1)), "newest first");
        assert!(dir.join("freezes.txt").exists(), "other files stay");
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clip_names_are_ours_alone() {
        assert!(is_clip_name("freeze-clip-1797400000-1.txt"));
        assert!(!is_clip_name("freeze-clip-.txt"));
        assert!(!is_clip_name("freeze-clip-1797400000-1.txt.part"));
        assert!(!is_clip_name("freeze-clip-../x.txt"));
        assert!(!is_clip_name("freezes.txt"));
    }

    #[test]
    fn the_logs_tail_is_whole_lines() {
        let dir = scratch("tail");
        let path = dir.join("play.log");
        let body: String = (0..5000).map(|i| format!("line {i}\r\n")).collect();
        std::fs::write(&path, &body).unwrap();
        let got = tail(&path, 4096, 10);
        assert_eq!(got.len(), 10);
        assert_eq!(got[9], "line 4999");
        assert_eq!(got[0], "line 4990");
        let short = tail(&path, 30, 100);
        assert!(short.iter().all(|l| l.starts_with("line ")), "{short:?}");
        assert!(tail(&dir.join("none.log"), 4096, 10).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_press_soon_after_makes_no_clip() {
        assert!(due(0, 0));
        assert!(!due(1_001, 1_000 + AGAIN_MS - 2));
        assert!(due(1_001, 1_000 + AGAIN_MS));
    }
}
