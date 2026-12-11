//! A benchmark capture: a window of the title's frames, from the first
//! present after [`begin`] until the frames counted add up to the seconds
//! asked, figured and written to `logs\benchmark-YYYYMMDD-HHMMSS.txt` in
//! the launcher's benchmark format (one `key=value` a line; a key whose
//! value is not known is left out).
//!
//! The window is fed by the same intervals as the run's frame times
//! ([`crate::frametimes::present_interval`]): a game frame is a present of
//! the title's, its time the interval since the one before. The frames on
//! screen (frame generation puts more than one up for each) come from a
//! counter the layer registers ([`count_shown_with`]); where it cannot
//! count them, the shown frames and the average are left out.
//!
//! Only the window's start and end touch a lock on the presenting thread's
//! way; a frame in the window is pushed to a list made big enough at the
//! start. The figures are worked out and the file written on a thread of
//! its own.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The shortest and longest window [`begin`] takes, in seconds.
pub const SHORTEST: f32 = 5.0;
pub const LONGEST: f32 = 600.0;
/// A game frame longer than this many microseconds counts in `over_50ms`.
const OVER_US: u32 = 50_000;
/// Fewer game frames than this in a window give no result.
pub const MIN_FRAMES: usize = 10;

/// The figures of a window, as the format names them.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub seconds: f64,
    pub game_frames: u64,
    /// `None` where the layer could not count the frames on screen.
    pub shown_frames: Option<u64>,
    pub avg_fps: Option<f64>,
    pub game_fps: f64,
    /// 1000 / [`Stats::p99_ms`].
    pub low1_fps: f64,
    /// The 99th-percentile game frame time (nearest rank).
    pub p99_ms: f64,
    pub longest_ms: f64,
    /// Game frames longer than 50 ms.
    pub over_50ms: u64,
}

/// The figures of the game frames `frames_us` (each's time in
/// microseconds) with `shown` frames on screen meanwhile; `None` for fewer
/// than [`MIN_FRAMES`].
pub fn stats(frames_us: &[u32], shown: Option<u64>) -> Option<Stats> {
    if frames_us.len() < MIN_FRAMES {
        return None;
    }
    let mut sorted = frames_us.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let total_us: u64 = sorted.iter().map(|&us| u64::from(us)).sum();
    if total_us == 0 {
        return None;
    }
    let seconds = total_us as f64 / 1e6;
    // Nearest rank: the frame at rank ceil(n * 0.99), counted from one.
    let rank = (n * 99).div_ceil(100).clamp(1, n);
    let p99_ms = f64::from(sorted[rank - 1]) / 1000.0;
    let longest_ms = f64::from(sorted[n - 1]) / 1000.0;
    let over_50ms = sorted.iter().rev().take_while(|&&us| us > OVER_US).count() as u64;
    let game_frames = n as u64;
    // Fewer frames on screen than the title made: not a count to trust.
    let shown_frames = shown.filter(|&s| s >= game_frames);
    Some(Stats {
        seconds,
        game_frames,
        shown_frames,
        avg_fps: shown_frames.map(|s| s as f64 / seconds),
        game_fps: game_frames as f64 / seconds,
        low1_fps: if p99_ms > 0.0 { 1000.0 / p99_ms } else { 0.0 },
        p99_ms,
        longest_ms,
        over_50ms,
    })
}

/// What the run was on, as the layer knows it at the window's end; each
/// `None` is left out of the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    pub build: Option<String>,
    pub gpu: Option<String>,
    pub driver: Option<String>,
    pub cpu: Option<String>,
    /// `2560x1440`.
    pub resolution: Option<String>,
    /// `FSR balanced`.
    pub upscaler: Option<String>,
    /// `FSR 2x` or `off`.
    pub frame_generation: Option<String>,
    /// A number of frames a second, or `uncapped`.
    pub frame_cap: Option<String>,
}

/// One value on one line: no line breaks, no `=`-less surprises.
fn clean(value: &str) -> String {
    value.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// The file's text: the keys in the format's order, those not known left out.
pub fn text(started: SystemTime, scene: &str, context: &Context, s: &Stats) -> String {
    let mut out = String::from("# LarpCity V2 benchmark\nversion=1\n");
    let mut key = |k: &str, v: Option<String>| {
        if let Some(v) = v.map(|v| clean(&v)).filter(|v| !v.is_empty()) {
            let _ = writeln!(out, "{k}={v}");
        }
    };
    key("started", Some(rfc3339(started)));
    key("build", context.build.clone());
    key("gpu", context.gpu.clone());
    key("driver", context.driver.clone());
    key("cpu", context.cpu.clone());
    key("resolution", context.resolution.clone());
    key("upscaler", context.upscaler.clone());
    key("frame_generation", context.frame_generation.clone());
    key("frame_cap", context.frame_cap.clone());
    key("scene", Some(scene.to_string()));
    key("seconds", Some(format!("{:.1}", s.seconds)));
    key("game_frames", Some(s.game_frames.to_string()));
    key("shown_frames", s.shown_frames.map(|n| n.to_string()));
    key("avg_fps", s.avg_fps.map(|v| format!("{v:.1}")));
    key("game_fps", Some(format!("{:.1}", s.game_fps)));
    key("low1_fps", (s.low1_fps > 0.0).then(|| format!("{:.1}", s.low1_fps)));
    key("p99_ms", Some(format!("{:.2}", s.p99_ms)));
    key("longest_ms", Some(format!("{:.1}", s.longest_ms)));
    key("over_50ms", Some(s.over_50ms.to_string()));
    out
}

/// Year, month, day, hour, minute, second (UTC) of `t`.
fn civil(t: SystemTime) -> (i64, u32, u32, u32, u32, u32) {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400) as u32);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rest / 3600, rest / 60 % 60, rest % 60)
}

/// `2026-12-11T20:15:03Z`.
pub fn rfc3339(t: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = civil(t);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// `benchmark-20261211-201503.txt` (UTC, as `started`).
pub fn file_name(t: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = civil(t);
    format!("benchmark-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.txt")
}

/// Writes `text` to `dir\name` whole or not at all: to a temporary name
/// first, then renamed over.
pub fn write_atomically(dir: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let temp = dir.join(format!("{name}.part"));
    let written = (|| {
        use std::io::Write as _;
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    })();
    if let Err(e) = written.and_then(|()| std::fs::rename(&temp, &path)) {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok(path)
}

/// Where a window stands.
enum State {
    Idle,
    /// Asked for; starts at the next present.
    Armed { seconds: f32, scene: String },
    Running(Window),
    /// The window filled; its file is being written (or was).
    Done,
}

struct Window {
    seconds: f32,
    scene: String,
    started: SystemTime,
    shown_at_start: Option<u64>,
    frames: Vec<u32>,
    total_us: u64,
}

/// How [`end`] found the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// It had filled: its result is (being) written.
    Written,
    /// It had not filled: dropped, nothing written.
    CutShort,
    /// None was asked for.
    NotRunning,
}

/// A window and where its result goes; the layer's is [`CAPTURE`], a test
/// makes its own.
struct Capture {
    state: Mutex<State>,
    /// Whether a window is asked for or running: all a present reads while
    /// none is.
    active: AtomicBool,
    /// Where results go in place of the logs folder.
    dir: OnceLock<PathBuf>,
    last: Arc<Mutex<Option<PathBuf>>>,
}

static CAPTURE: LazyLock<Capture> = LazyLock::new(Capture::new);
static SHOWN: OnceLock<fn() -> Option<u64>> = OnceLock::new();
static CONTEXT: OnceLock<fn() -> Context> = OnceLock::new();

fn shown_now() -> Option<u64> {
    SHOWN.get().and_then(|f| f())
}

impl Capture {
    fn new() -> Capture {
        Capture {
            state: Mutex::new(State::Idle),
            active: AtomicBool::new(false),
            dir: OnceLock::new(),
            last: Arc::new(Mutex::new(None)),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(&self, seconds: f32, scene: &str) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let mut s = self.state();
        if matches!(*s, State::Armed { .. } | State::Running(_)) {
            return false;
        }
        let scene = clean(scene);
        let scene = if scene.is_empty() { "manual drive".to_string() } else { scene.chars().take(80).collect() };
        *s = State::Armed { seconds: seconds.clamp(SHORTEST, LONGEST), scene };
        self.active.store(true, Relaxed);
        true
    }

    fn end(&self) -> Ended {
        let mut s = self.state();
        let ended = match *s {
            State::Idle => Ended::NotRunning,
            State::Armed { .. } | State::Running(_) => Ended::CutShort,
            State::Done => Ended::Written,
        };
        *s = State::Idle;
        self.active.store(false, Relaxed);
        ended
    }

    fn remaining(&self) -> Option<Duration> {
        if !self.active.load(Relaxed) {
            return None;
        }
        match &*self.state() {
            State::Armed { seconds, .. } => Some(Duration::from_secs_f32(*seconds)),
            State::Running(w) => {
                Some(Duration::from_secs_f32(w.seconds).saturating_sub(Duration::from_micros(w.total_us)))
            }
            State::Idle | State::Done => None,
        }
    }

    fn filled(&self) -> bool {
        matches!(*self.state(), State::Done)
    }

    fn frame(&self, us: u32, shown_now: impl Fn() -> Option<u64>, context: impl FnOnce() -> Context) {
        if !self.active.load(Relaxed) {
            return;
        }
        let mut s = self.state();
        match &mut *s {
            State::Armed { seconds, scene } => {
                // The window opens at this present; its frames are those after it.
                let (seconds, scene) = (*seconds, std::mem::take(scene));
                *s = State::Running(Window {
                    seconds,
                    scene,
                    started: SystemTime::now(),
                    shown_at_start: shown_now(),
                    frames: Vec::with_capacity((seconds * 1000.0) as usize),
                    total_us: 0,
                });
            }
            State::Running(w) => {
                w.frames.push(us);
                w.total_us += u64::from(us);
                if w.total_us as f64 / 1e6 >= f64::from(w.seconds) {
                    let shown = match (w.shown_at_start, shown_now()) {
                        (Some(a), Some(b)) if b >= a => Some(b - a),
                        _ => None,
                    };
                    let context = context();
                    if let State::Running(w) = std::mem::replace(&mut *s, State::Done) {
                        self.active.store(false, Relaxed);
                        let dir = self.dir.get().cloned();
                        finish(w, shown, context, dir, Arc::clone(&self.last));
                    }
                }
            }
            State::Idle | State::Done => {}
        }
    }
}

/// The layer's count of frames put on screen since the start (`None` where
/// it cannot count them: then the shown frames are left out).
pub fn count_shown_with(f: fn() -> Option<u64>) {
    let _ = SHOWN.set(f);
}

/// What the run is on, asked at a window's end on the presenting thread
/// (so it must only read what is at hand).
pub fn describe_with(f: fn() -> Context) {
    let _ = CONTEXT.set(f);
}

/// Asks for a window of `seconds` (clamped to [`SHORTEST`]..[`LONGEST`])
/// from the next present on, `scene` saying what it does. False while a
/// window is asked for or running.
pub fn begin(seconds: f32, scene: &str) -> bool {
    CAPTURE.begin(seconds, scene)
}

/// Ends the window: one that has filled keeps its result; one still
/// running is dropped, and nothing is written.
pub fn end() -> Ended {
    CAPTURE.end()
}

/// The time left of a window asked for or running (the whole window while
/// it waits for its first present); `None` while none is.
pub fn remaining() -> Option<Duration> {
    CAPTURE.remaining()
}

/// Whether a window has filled and is not yet ended: its result is (being)
/// written, and [`end`] keeps it.
pub fn filled() -> bool {
    CAPTURE.filled()
}

/// Whether a window is asked for or running.
pub fn running() -> bool {
    CAPTURE.remaining().is_some()
}

/// The file of the last window written, once it is.
pub fn last_written() -> Option<PathBuf> {
    CAPTURE.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The title presented, `us` microseconds after its present before (from
/// [`crate::frametimes::present_interval`]).
pub(crate) fn frame(us: u32) {
    CAPTURE.frame(us, shown_now, || CONTEXT.get().map(|f| f()).unwrap_or_default());
}

/// Figures a filled window and writes its file into `dir` (else the logs
/// folder), on a thread of its own; its path then goes into `last`.
fn finish(w: Window, shown: Option<u64>, context: Context, dir: Option<PathBuf>, last: Arc<Mutex<Option<PathBuf>>>) {
    let job = move || {
        let Some(stats) = stats(&w.frames, shown) else {
            tracing::warn!("benchmark: too few frames in the window; nothing written");
            return;
        };
        let text = text(w.started, &w.scene, &context, &stats);
        let Some(dir) = dir.or_else(crate::frametimes::logs_dir) else {
            tracing::warn!("benchmark: no logs folder to write to");
            return;
        };
        match write_atomically(&dir, &file_name(w.started), &text) {
            Ok(path) => {
                tracing::info!(
                    "benchmark: {:.1} s, {} game frames, {:.1} game fps, 1% low {:.1} fps; written to {}",
                    stats.seconds,
                    stats.game_frames,
                    stats.game_fps,
                    stats.low1_fps,
                    path.display()
                );
                *last.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
            }
            Err(e) => tracing::warn!("benchmark: could not write the result into {}: {e}", dir.display()),
        }
    };
    if std::thread::Builder::new().name("larp-bench".into()).spawn(job).is_err() {
        tracing::warn!("benchmark: could not start the thread that writes the result");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(got: f64, want: f64) -> bool {
        (got - want).abs() < 1e-9
    }

    #[test]
    fn an_even_run_reads_as_one_rate() {
        // 120 frames of 8,333 µs: about a second at 120 fps.
        let frames = vec![8_333u32; 120];
        let s = stats(&frames, Some(240)).unwrap();
        assert_eq!(s.game_frames, 120);
        assert_eq!(s.shown_frames, Some(240));
        assert!(near(s.seconds, 0.99996));
        assert!(near(s.game_fps, 120.0 / 0.99996));
        assert!(near(s.avg_fps.unwrap(), 240.0 / 0.99996));
        assert!(near(s.p99_ms, 8.333));
        assert!(near(s.low1_fps, 1000.0 / 8.333));
        assert!(near(s.longest_ms, 8.333));
        assert_eq!(s.over_50ms, 0);
    }

    #[test]
    fn the_low_is_the_99th_percentile_by_nearest_rank() {
        // 200 frames: 197 of 10 ms, then 20, 30 and 60 ms. Rank ceil(198) is
        // the 198th: 20 ms.
        let mut frames = vec![10_000u32; 197];
        frames.extend([60_000, 20_000, 30_000]);
        let s = stats(&frames, None).unwrap();
        assert!(near(s.p99_ms, 20.0));
        assert!(near(s.low1_fps, 50.0));
        assert!(near(s.longest_ms, 60.0));
        assert_eq!(s.over_50ms, 1);
        assert!(near(s.seconds, (197.0 * 10.0 + 110.0) / 1000.0));
    }

    #[test]
    fn a_frame_of_exactly_fifty_ms_is_not_over() {
        let mut frames = vec![10_000u32; 20];
        frames.extend([50_000, 50_001, 49_999]);
        assert_eq!(stats(&frames, None).unwrap().over_50ms, 1);
    }

    #[test]
    fn no_shown_count_leaves_the_average_out() {
        let frames = vec![16_667u32; 60];
        let s = stats(&frames, None).unwrap();
        assert_eq!((s.shown_frames, s.avg_fps), (None, None));
        // Fewer on screen than made: not trusted either.
        let s = stats(&frames, Some(59)).unwrap();
        assert_eq!((s.shown_frames, s.avg_fps), (None, None));
        // Without frame generation the two are the same.
        let s = stats(&frames, Some(60)).unwrap();
        assert!(near(s.avg_fps.unwrap(), s.game_fps));
    }

    #[test]
    fn too_few_frames_give_nothing() {
        assert_eq!(stats(&[8_000; MIN_FRAMES - 1], Some(100)), None);
        assert_eq!(stats(&[0; 50], None), None);
    }

    #[test]
    fn times_read_as_utc() {
        let t = UNIX_EPOCH + Duration::from_secs(1_797_020_103); // 2026-12-11 20:15:03 UTC
        assert_eq!(rfc3339(t), "2026-12-11T20:15:03Z");
        assert_eq!(file_name(t), "benchmark-20261211-201503.txt");
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        // A leap day.
        assert_eq!(rfc3339(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn the_file_has_the_formats_keys_in_order_and_leaves_out_what_is_not_known() {
        let t = UNIX_EPOCH + Duration::from_secs(1_797_020_103);
        let context = Context {
            build: Some("2.0.0-amd".into()),
            gpu: Some("AMD Radeon RX 9070".into()),
            driver: None,
            cpu: Some("AMD Ryzen 7 9800X3D 8-Core Processor".into()),
            resolution: Some("2560x1440".into()),
            upscaler: Some("FSR balanced".into()),
            frame_generation: Some("FSR 2x".into()),
            frame_cap: Some("120".into()),
        };
        // 7,080 frames; the 99th percentile's rank, 7,010, falls in the 10.37s.
        let mut frames = vec![8_475u32; 7_000];
        frames.extend([10_370; 79]);
        frames.push(41_200);
        let s = stats(&frames, Some(14_160)).unwrap();
        let text = text(t, "auto-drive, clear, 12:00", &context, &s);
        let keys: Vec<&str> =
            text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('=').next().unwrap()).collect();
        assert_eq!(
            keys,
            [
                "version",
                "started",
                "build",
                "gpu",
                "cpu",
                "resolution",
                "upscaler",
                "frame_generation",
                "frame_cap",
                "scene",
                "seconds",
                "game_frames",
                "shown_frames",
                "avg_fps",
                "game_fps",
                "low1_fps",
                "p99_ms",
                "longest_ms",
                "over_50ms"
            ]
        );
        assert!(text.contains("\nstarted=2026-12-11T20:15:03Z\n"), "{text}");
        assert!(text.contains("\nscene=auto-drive, clear, 12:00\n"), "{text}");
        assert!(text.contains("\ngame_frames=7080\n"), "{text}");
        assert!(text.contains("\nshown_frames=14160\n"), "{text}");
        assert!(text.contains("\nlongest_ms=41.2\n"), "{text}");
        assert!(text.contains("\nover_50ms=0\n"), "{text}");
        assert!(!text.contains("driver="), "{text}");
        assert!(!text.contains('\r'));
        // The figures as the format writes them.
        let seconds = (7_000.0 * 8_475.0 + 79.0 * 10_370.0 + 41_200.0) / 1e6;
        assert!(text.contains(&format!("\nseconds={seconds:.1}\n")), "{text}");
        assert!(text.contains(&format!("\navg_fps={:.1}\n", 14_160.0 / seconds)), "{text}");
        assert!(text.contains("\np99_ms=10.37\n"), "{text}");
        assert!(text.contains("\nlow1_fps=96.4\n"), "{text}");
    }

    #[test]
    fn a_value_stays_on_its_line() {
        let context = Context { gpu: Some("Card\nname=x".into()), ..Context::default() };
        let s = stats(&[10_000; 20], None).unwrap();
        let text = text(UNIX_EPOCH, "manual drive", &context, &s);
        assert!(text.contains("\ngpu=Card name=x\n"), "{text}");
    }

    #[test]
    fn writing_replaces_the_file_whole_and_leaves_no_temporary() {
        let dir = std::env::temp_dir().join(format!("larp-bench-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = write_atomically(&dir, "benchmark-x.txt", "version=1\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "version=1\n");
        let path = write_atomically(&dir, "benchmark-x.txt", "version=1\nseconds=60.0\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "version=1\nseconds=60.0\n");
        let names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["benchmark-x.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_window_cut_short_writes_nothing_and_a_full_one_is_kept() {
        // A window of its own: the run's frame-time tests feed the layer's.
        let dir = std::env::temp_dir().join(format!("larp-bench-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = Capture::new();
        let _ = c.dir.set(dir.clone());
        let shown = std::cell::Cell::new(1_000u64);
        let frame = |us: u32| {
            shown.set(shown.get() + 2);
            c.frame(us, || Some(shown.get()), Context::default);
        };
        assert_eq!(c.end(), Ended::NotRunning);
        assert!(c.begin(5.0, "manual drive"));
        assert!(!c.begin(5.0, "manual drive"), "one window at a time");
        assert_eq!(c.remaining(), Some(Duration::from_secs(5)));
        frame(10_000); // opens the window
        for _ in 0..100 {
            frame(10_000);
        }
        assert_eq!(c.remaining(), Some(Duration::from_secs(4)));
        assert!(!c.filled());
        assert_eq!(c.end(), Ended::CutShort);
        assert_eq!(c.remaining(), None);
        assert!(c.begin(1.0, "")); // clamped to SHORTEST
        frame(10_000);
        for _ in 0..500 {
            frame(10_000);
        }
        assert_eq!(c.remaining(), None, "filled at 500 frames of 10 ms");
        assert!(c.filled());
        frame(10_000); // past the window: not counted
        assert_eq!(c.end(), Ended::Written);
        assert!(!c.filled(), "ended");
        // The file is written on a thread of its own: wait for it by its
        // presence, with no timing asserted.
        let mut written = None;
        for _ in 0..1000 {
            written = c.last.lock().unwrap().clone();
            if written.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let path = written.expect("the result was written");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\nscene=manual drive\n"), "{text}");
        assert!(text.contains("\ngame_frames=500\n"), "{text}");
        assert!(text.contains("\nshown_frames=1000\n"), "{text}");
        assert!(text.contains("\nseconds=5.0\n"), "{text}");
        assert!(text.contains("\navg_fps=200.0\n"), "{text}");
        assert!(text.contains("\ngame_fps=100.0\n"), "{text}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "only the one result");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
