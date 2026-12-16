//! The run's frame times as a whole.
//!
//! The log's five-second lines give each window's own percentiles, and a
//! whole run's cannot be put back together from those (`tools/frame-report`
//! says so). This keeps every interval between the title's presents, from
//! [`WARM`] after the first, in a fixed table of bins, and figures the run's
//! average, median, 95th / 99th / 99.9th percentiles, 1 % and 0.1 % lows (the
//! mean time of the slowest 1 % / 0.1 % of frames, as the F2 panel figures
//! them) and its long frames, at any time.
//!
//! Counting a frame is a few relaxed atomic adds into a static table: no
//! lock, no allocation. Bins are 10 µs wide up to 100 ms and 1 ms wide up to
//! 1 s; frames of a second or more share a bin that keeps their exact sum. A
//! percentile is the middle of the bin its rank falls in (nearest rank),
//! never more than the longest frame, so below 100 ms it is within 5 µs.
//!
//! The figures go to the log as one line ([`LINE_START`]) every [`LOG_EVERY`]
//! and when the title ends ([`finish`]); the launcher shows the last one.
//! `LARP_FRAMETIMES=1` also writes every interval to `logs\frametimes.csv`
//! beside `bin\` (seconds since the first counted frame, milliseconds) for
//! graphs; `zip-logs` leaves it out.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Frames are counted from this long after the first present: the start's
/// own (loading, the first pipelines) are not the game's usual ones.
pub const WARM: Duration = Duration::from_secs(10);
/// How often the run's line is logged while it runs, so a run ended from
/// outside (the launcher's Stop, a crash) still leaves a recent one.
pub const LOG_EVERY: Duration = Duration::from_secs(15);
/// The start of the run's line, which the launcher looks for.
pub const LINE_START: &str = "frame times over the whole run";
/// Fewer counted frames give no figures (the F2 panel's floor for its lows).
pub const MIN_FRAMES: u64 = 100;

const FINE_US: u32 = 10;
const FINE_END_US: u32 = 100_000;
const COARSE_US: u32 = 1_000;
const COARSE_END_US: u32 = 1_000_000;
const FINE_BINS: usize = (FINE_END_US / FINE_US) as usize;
const COARSE_BINS: usize = ((COARSE_END_US - FINE_END_US) / COARSE_US) as usize;
const BINS: usize = FINE_BINS + COARSE_BINS + 1;
/// The bin of the frames of a second or more.
const LONG: usize = BINS - 1;

/// The bin a frame of `us` microseconds is counted in.
fn bin(us: u32) -> usize {
    if us < FINE_END_US {
        (us / FINE_US) as usize
    } else if us < COARSE_END_US {
        FINE_BINS + ((us - FINE_END_US) / COARSE_US) as usize
    } else {
        LONG
    }
}

/// The shortest time (µs) bin `i` holds, and its width; not for [`LONG`].
fn bin_span(i: usize) -> (u32, u32) {
    if i < FINE_BINS {
        (i as u32 * FINE_US, FINE_US)
    } else {
        (FINE_END_US + (i - FINE_BINS) as u32 * COARSE_US, COARSE_US)
    }
}

fn fps(ms: f64) -> f64 {
    if ms > 0.0 { 1000.0 / ms } else { 0.0 }
}

/// Frame times counted into bins; any thread may count and read.
pub struct Histogram {
    bins: [AtomicU32; BINS],
    total_us: AtomicU64,
    longest_us: AtomicU32,
    /// The exact sum of the frames in [`LONG`].
    long_us: AtomicU64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

impl Histogram {
    pub const fn new() -> Self {
        Self {
            bins: [const { AtomicU32::new(0) }; BINS],
            total_us: AtomicU64::new(0),
            longest_us: AtomicU32::new(0),
            long_us: AtomicU64::new(0),
        }
    }

    /// Counts a frame of `us` microseconds.
    pub fn record_us(&self, us: u32) {
        let i = bin(us);
        self.bins[i].fetch_add(1, Relaxed);
        if i == LONG {
            self.long_us.fetch_add(u64::from(us), Relaxed);
        }
        self.total_us.fetch_add(u64::from(us), Relaxed);
        self.longest_us.fetch_max(us, Relaxed);
    }

    /// Forgets every frame counted.
    pub fn reset(&self) {
        for b in &self.bins {
            b.store(0, Relaxed);
        }
        self.total_us.store(0, Relaxed);
        self.longest_us.store(0, Relaxed);
        self.long_us.store(0, Relaxed);
    }

    /// The figures of the frames counted, if there are [`MIN_FRAMES`].
    pub fn summary(&self) -> Option<Summary> {
        // One read of the table, so every figure is of the same frames.
        let counts: Vec<u64> = self.bins.iter().map(|b| u64::from(b.load(Relaxed))).collect();
        let frames: u64 = counts.iter().sum();
        if frames < MIN_FRAMES {
            return None;
        }
        let total_us = self.total_us.load(Relaxed);
        let longest_us = f64::from(self.longest_us.load(Relaxed));
        let long_mean_us = match counts[LONG] {
            0 => 0.0,
            n => self.long_us.load(Relaxed) as f64 / n as f64,
        };
        // The time a frame in bin `i` is taken as.
        let mid = |i: usize| -> f64 {
            let us = if i == LONG {
                long_mean_us
            } else {
                let (low, width) = bin_span(i);
                f64::from(low) + f64::from(width) / 2.0
            };
            us.min(longest_us)
        };
        // Nearest rank: the frame at rank ceil(frames · share) of them
        // sorted, `share` in hundred-thousandths. In ms.
        let at = |share: u64| -> f64 {
            let rank = (frames * share).div_ceil(100_000).clamp(1, frames);
            let mut seen = 0;
            for (i, &n) in counts.iter().enumerate() {
                seen += n;
                if seen >= rank {
                    return mid(i) / 1000.0;
                }
            }
            longest_us / 1000.0
        };
        // The mean time of the slowest `k` frames, in ms.
        let slowest = |k: u64| -> f64 {
            let (mut left, mut sum) = (k, 0.0);
            for (i, &n) in counts.iter().enumerate().rev() {
                if left == 0 {
                    break;
                }
                let take = n.min(left);
                sum += take as f64 * mid(i);
                left -= take;
            }
            sum / k as f64 / 1000.0
        };
        let from = |us: u32| counts[bin(us)..].iter().sum::<u64>();
        let average_ms = total_us as f64 / frames as f64 / 1000.0;
        Some(Summary {
            frames,
            secs: total_us as f64 / 1e6,
            average_fps: fps(average_ms),
            average_ms,
            median_ms: at(50_000),
            p95_ms: at(95_000),
            p99_ms: at(99_000),
            p999_ms: at(99_900),
            longest_ms: longest_us / 1000.0,
            low1_fps: fps(slowest(frames.div_ceil(100))),
            low01_fps: fps(slowest(frames.div_ceil(1000))),
            frames_50ms: from(50_000),
            frames_100ms: from(100_000),
        })
    }
}

/// A run's frame-time figures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub frames: u64,
    /// The counted frames' time together.
    pub secs: f64,
    pub average_fps: f64,
    pub average_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub p999_ms: f64,
    pub longest_ms: f64,
    /// The rate of the slowest 1 % and 0.1 % of frames.
    pub low1_fps: f64,
    pub low01_fps: f64,
    /// Frames of 50 ms or more, and of 100 ms or more.
    pub frames_50ms: u64,
    pub frames_100ms: u64,
}

impl Summary {
    /// The log's line. `shown` is the frames frame generation puts on screen
    /// for each of the title's (0 or 1: none).
    pub fn line(&self, shown: u32) -> String {
        let mut line = format!(
            "{LINE_START} (the title's frames, from {} s after the first): {} frames in {:.1} s; average {:.1} fps \
             ({:.2} ms); median {:.2} ms, 95th percentile {:.2}, 99th {:.2}, 99.9th {:.2}, longest {:.2}; 1% low \
             {:.1} fps, 0.1% low {:.1} fps; frames of 50 ms or more {}, of 100 ms or more {}",
            WARM.as_secs(),
            self.frames,
            self.secs,
            self.average_fps,
            self.average_ms,
            self.median_ms,
            self.p95_ms,
            self.p99_ms,
            self.p999_ms,
            self.longest_ms,
            self.low1_fps,
            self.low01_fps,
            self.frames_50ms,
            self.frames_100ms,
        );
        if shown > 1 {
            let _ = write!(
                line,
                "; frame generation shows {shown} for each: about {:.0} fps on screen",
                self.average_fps * f64::from(shown)
            );
        }
        line
    }
}

/// This run's frames.
pub static RUN: Histogram = Histogram::new();
/// The first present this run counted from.
static FIRST: OnceLock<Instant> = OnceLock::new();
/// When the next line is due, in ns after [`FIRST`] (0: none counted yet).
/// Only the presenting thread writes it.
static NEXT_LINE_NS: AtomicU64 = AtomicU64::new(0);
/// Frames on screen for each of the title's, as the layer last said.
static SHOWN: AtomicU32 = AtomicU32::new(0);
/// Frames on screen since the start, as the layer last counted them
/// ([`NOT_COUNTED`]: it cannot), and that count when the first frame past
/// [`WARM`] was taken.
static SHOWN_TOTAL: AtomicU64 = AtomicU64::new(NOT_COUNTED);
static SHOWN_AT_WARM: AtomicU64 = AtomicU64::new(NOT_COUNTED);
const NOT_COUNTED: u64 = u64::MAX;
/// When [`SHOWN_AT_WARM`] was taken.
static SHOWN_SINCE: OnceLock<Instant> = OnceLock::new();
/// Milliseconds from [`SHOWN_SINCE`] to the latest count.
static SHOWN_SPAN: AtomicU64 = AtomicU64::new(0);
/// Pipelines the driver compiled since the start, as the layer last said.
static COMPILED: AtomicU64 = AtomicU64::new(0);
/// The card's busy share, by the layer's card clock, over the seconds counted
/// since [`WARM`]: their sum in tenths of a percent, how many seconds, and how
/// many of them had the card [`AT_LIMIT`] or busier.
static BUSY_TENTHS: AtomicU64 = AtomicU64::new(0);
static BUSY_SECONDS: AtomicU64 = AtomicU64::new(0);
static BUSY_AT_LIMIT: AtomicU64 = AtomicU64::new(0);
/// From this busy share a second's frame waited on the card: it was the limit.
pub const AT_LIMIT: f64 = 90.0;

/// How long after `first` a present at `now` came, if past [`WARM`].
fn counted(first: Instant, now: Instant) -> Option<Duration> {
    Some(now.saturating_duration_since(first)).filter(|since| *since >= WARM)
}

/// How long after the first present `now` is; `None` before it.
pub(crate) fn since_first(now: Instant) -> Option<Duration> {
    FIRST.get().map(|first| now.saturating_duration_since(*first))
}

/// The title presented at `now`, `us` microseconds after its present before.
pub fn present_interval(now: Instant, us: u32) {
    // The launcher's live figures count every present, the warm-up too,
    // and a benchmark's window counts from its start, warm or not.
    crate::live::frame();
    crate::bench::frame(us);
    let first = *FIRST.get_or_init(|| {
        crate::live::start();
        now
    });
    let Some(since) = counted(first, now) else {
        return;
    };
    RUN.record_us(us);
    // Why it was long, if it was (`logs\freezes.txt`).
    crate::hitches::frame(since, us);
    // The last seconds, for a freeze clip (F12).
    crate::freezeclip::frame(since, us);
    csv::write(since, us);
    let ns = u64::try_from(since.as_nanos()).unwrap_or(u64::MAX);
    let every = u64::try_from(LOG_EVERY.as_nanos()).unwrap_or(u64::MAX);
    match NEXT_LINE_NS.load(Relaxed) {
        0 => NEXT_LINE_NS.store(ns.saturating_add(every), Relaxed),
        next if ns >= next => {
            NEXT_LINE_NS.store(ns.saturating_add(every), Relaxed);
            log_line();
            csv::flush();
        }
        _ => {}
    }
}

/// Frame generation now puts `n` frames on screen for each of the title's
/// (0 or 1: none).
pub fn shown_per_frame(n: u32) {
    SHOWN.store(n, Relaxed);
}

/// The layer has counted `total` frames on screen since the start (the
/// title's and the generated ones); none where it cannot count them. The
/// first count is where the run's measured rate starts from.
pub fn shown_total(total: Option<u64>) {
    let total = total.unwrap_or(NOT_COUNTED);
    SHOWN_TOTAL.store(total, Relaxed);
    // Past the warm-up only, as the frame times: not the loading.
    let warm = FIRST.get().is_some_and(|first| counted(*first, Instant::now()).is_some());
    if warm && total != NOT_COUNTED && SHOWN_AT_WARM.compare_exchange(NOT_COUNTED, total, Relaxed, Relaxed).is_ok() {
        let _ = SHOWN_SINCE.set(Instant::now());
    }
    if let Some(since) = SHOWN_SINCE.get() {
        SHOWN_SPAN.store(u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX), Relaxed);
    }
}

/// The game's window is in the back (alt-tabbed): the layer caps its frames
/// and leaves them out of the frame times. Its seconds are out of the card's
/// busy share too.
static AWAY: AtomicBool = AtomicBool::new(false);
/// Since the warm-up, the frames on screen and milliseconds spent in the
/// back, left out of the measured rate on screen; and when the window went
/// to the back (with the count then), while it is there.
static AWAY_SHOWN: AtomicU64 = AtomicU64::new(0);
static AWAY_MS: AtomicU64 = AtomicU64::new(0);
static AWAY_FROM: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

/// The window went to the back (`true`) or came to the front.
pub fn background(away: bool) {
    AWAY.store(away, Relaxed);
    let mut from = AWAY_FROM.lock().unwrap_or_else(|e| e.into_inner());
    if away {
        // Counted only past the warm-up, as the rate it comes out of.
        *from = SHOWN_SINCE.get().is_some().then(|| (Instant::now(), SHOWN_TOTAL.load(Relaxed)));
    } else if let Some((at, shown)) = from.take() {
        let (frames, ms) = away_span(at, shown, Instant::now(), SHOWN_TOTAL.load(Relaxed));
        AWAY_SHOWN.fetch_add(frames, Relaxed);
        AWAY_MS.fetch_add(ms, Relaxed);
    }
}

/// The frames on screen and milliseconds of a stay in the back from `at`
/// (count `shown`) to `now` (count `total`); no frames where either count
/// is missing or went backwards.
fn away_span(at: Instant, shown: u64, now: Instant, total: u64) -> (u64, u64) {
    let frames = if shown == NOT_COUNTED || total == NOT_COUNTED { 0 } else { total.saturating_sub(shown) };
    (frames, u64::try_from(now.saturating_duration_since(at).as_millis()).unwrap_or(u64::MAX))
}

/// The frames and milliseconds spent in the back so far, the stay going on
/// now included (the game closed from the taskbar).
fn away_now() -> (u64, u64) {
    let (mut frames, mut ms) = (AWAY_SHOWN.load(Relaxed), AWAY_MS.load(Relaxed));
    if let Some((at, shown)) = *AWAY_FROM.lock().unwrap_or_else(|e| e.into_inner()) {
        let (f, m) = away_span(at, shown, Instant::now(), SHOWN_TOTAL.load(Relaxed));
        frames = frames.saturating_add(f);
        ms = ms.saturating_add(m);
    }
    (frames, ms)
}

/// [`measured_fps`] with the frames and milliseconds spent in the back
/// taken out.
fn measured_in_front(start: u64, now: u64, secs: f64, away: (u64, u64)) -> Option<f64> {
    let start = if start == NOT_COUNTED { start } else { start.saturating_add(away.0) };
    measured_fps(start, now, secs - away.1 as f64 / 1000.0)
}

/// The frames a second counted on screen: `now - start` frames over the
/// `secs` between the two counts; none
/// where either count is missing, went backwards or covers under a second.
fn measured_fps(start: u64, now: u64, secs: f64) -> Option<f64> {
    if start == NOT_COUNTED || now == NOT_COUNTED || now < start || secs.is_nan() || secs < 1.0 {
        return None;
    }
    Some((now - start) as f64 / secs)
}

/// `line` with the rate counted on screen, when frame generation shows more
/// than the title's frames and the layer counted them. The line's
/// "about ... on screen" before it is average x multiplier, kept for
/// readers that know only that.
fn with_measured(mut line: String, shown: u32, measured: Option<f64>) -> String {
    if let Some(fps) = measured.filter(|_| shown > 1) {
        let _ = write!(line, "; measured on screen {fps:.1} fps");
    }
    line
}

/// Frames on screen for each of the title's, as the layer last said (0 or 1:
/// no frame generation).
pub(crate) fn shown() -> u32 {
    SHOWN.load(Relaxed)
}

/// The layer has compiled `n` pipelines since the start (not counting those
/// created from cached blobs).
pub fn pipelines_compiled(n: u64) {
    COMPILED.store(n, Relaxed);
}

/// The card was `percent` busy over the last second the layer counted. Only
/// seconds after [`WARM`] count, as the frame times do: not the loading.
pub fn card_busy_second(percent: f64) {
    let Some(first) = FIRST.get() else { return };
    if AWAY.load(Relaxed) {
        return; // the cap's seconds in the back, not the game's
    }
    if !percent.is_finite() || counted(*first, Instant::now()).is_none() {
        return;
    }
    let percent = percent.clamp(0.0, 100.0);
    BUSY_TENTHS.fetch_add((percent * 10.0).round() as u64, Relaxed);
    BUSY_SECONDS.fetch_add(1, Relaxed);
    if percent >= AT_LIMIT {
        BUSY_AT_LIMIT.fetch_add(1, Relaxed);
    }
}

/// The run's most card memory in use and the card's budget then, in MB: the
/// use in the high 32 bits, the budget in the low 32, in one word so a reader
/// never pairs one look's use with another's budget. 0: none seen yet.
static CARD_MEMORY: AtomicU64 = AtomicU64::new(0);

/// The layer looked at the card's memory (once a frame at most): `used` of
/// `budget` bytes. Kept when it is the run's most so far. Not before the
/// first frame, nor while the game is in the back.
pub fn card_memory(used: u64, budget: u64) {
    if budget == 0 || FIRST.get().is_none() || AWAY.load(Relaxed) {
        return;
    }
    keep_most(&CARD_MEMORY, used, budget);
}

/// [`CARD_MEMORY`]'s step: `used` of `budget` replaces the word when more is
/// in use than it holds.
fn keep_most(word: &AtomicU64, used: u64, budget: u64) {
    let mb = |b: u64| (b >> 20).min(u64::from(u32::MAX));
    let new = mb(used) << 32 | mb(budget);
    let _ = word.fetch_update(Relaxed, Relaxed, |w| (new >> 32 > w >> 32).then_some(new));
}

/// The run's most card memory in use and the budget then, in MB.
fn card_memory_most(word: &AtomicU64) -> Option<(u64, u64)> {
    let w = word.load(Relaxed);
    (w != 0).then_some((w >> 32, w & 0xFFFF_FFFF))
}

/// The run's card figures: its average busy share and the share of seconds
/// it was the limit, both in percent, once a few seconds are counted.
fn card_busy() -> Option<(f64, f64)> {
    let seconds = BUSY_SECONDS.load(Relaxed);
    (seconds >= 5).then(|| {
        let n = seconds as f64;
        (BUSY_TENTHS.load(Relaxed) as f64 / 10.0 / n, 100.0 * BUSY_AT_LIMIT.load(Relaxed) as f64 / n)
    })
}

/// The run's line, once enough frames are counted.
pub fn line() -> Option<String> {
    RUN.summary().map(|s| {
        let shown = SHOWN.load(Relaxed);
        // Counted from the first interval line after the warm-up, so over a little less than
        // the summary's seconds: the time since then is what it is divided by.
        let measured = SHOWN_SPAN.load(Relaxed);
        let measured = measured_in_front(
            SHOWN_AT_WARM.load(Relaxed),
            SHOWN_TOTAL.load(Relaxed),
            measured as f64 / 1000.0,
            away_now(),
        );
        let line = with_measured(s.line(shown), shown, measured);
        let line = with_card(with_compiled(line, COMPILED.load(Relaxed)), card_busy());
        let line = with_memory(line, card_memory_most(&CARD_MEMORY));
        with_hold(line, crate::hold::report())
    })
}

/// `line` with the most card memory the run had in use, against the budget
/// the system gave then: the launcher's "What to try next" offers a step
/// down in texture detail when it came close.
fn with_memory(mut line: String, most: Option<(u64, u64)>) -> String {
    if let Some((used, budget)) = most {
        let _ = write!(line, "; card memory peak {used} of {budget} MB");
    }
    line
}

/// `line` with the frame-rate hold's steps, when it was on in the run.
fn with_hold(mut line: String, hold: Option<String>) -> String {
    if let Some(hold) = hold {
        let _ = write!(line, "; {hold}");
    }
    line
}

/// `line` with how busy the card was: whether the card or the rest (the
/// title's own threads, the layer, a frame-rate cap) held the frame rate.
fn with_card(mut line: String, card: Option<(f64, f64)>) -> String {
    if let Some((average, limit)) = card {
        let _ = write!(line, "; card busy {average:.0}% on average, at its limit in {limit:.0}% of seconds");
    }
    line
}

/// `line` with the pipelines compiled during the run, when there were any: a
/// run's hitches and lows are mostly those after an update or in new places,
/// and the next run, finding them cached, does not have them.
fn with_compiled(mut line: String, compiled: u64) -> String {
    if compiled > 0 {
        let _ = write!(line, "; pipelines compiled during the run {compiled}");
    }
    line
}

fn log_line() {
    if let Some(line) = line() {
        // Kept for the summary a crashed run ends with too.
        crate::runinfo::set("frame times", line.as_str());
        tracing::info!("{line}");
    }
}

/// The title ends: its last line, and the CSV written out. Once.
pub fn finish() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Relaxed) {
        return;
    }
    log_line();
    csv::flush();
    crate::hitches::finish();
    crate::live::finish();
}

/// `logs\` in the folder above larp.exe's (`Larp\` for `Larp\bin\larp.exe`),
/// where the launcher and `zip-logs` keep logs, the frame times' CSV and
/// the benchmarks' results.
pub fn logs_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    Some(bin.parent().unwrap_or(bin).join("logs"))
}

/// `LARP_FRAMETIMES=1`: every counted interval in `logs\frametimes.csv`.
mod csv {
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    static FILE: OnceLock<Option<Mutex<BufWriter<File>>>> = OnceLock::new();

    /// `logs\frametimes.csv` ([`super::logs_dir`]).
    fn path() -> Option<PathBuf> {
        Some(super::logs_dir()?.join("frametimes.csv"))
    }

    fn open() -> Option<Mutex<BufWriter<File>>> {
        if !crate::switch::on("LARP_FRAMETIMES") {
            return None;
        }
        let path = path()?;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // The run before stays as frametimes.prev.csv, as play.log does.
        let _ = std::fs::rename(&path, path.with_file_name("frametimes.prev.csv"));
        match File::create(&path) {
            Ok(file) => {
                let mut w = BufWriter::with_capacity(64 << 10, file);
                let _ = writeln!(w, "seconds,frame_ms");
                tracing::info!("frame times: writing every one to {}", path.display());
                Some(Mutex::new(w))
            }
            Err(e) => {
                tracing::warn!("frame times: could not write {}: {e}", path.display());
                None
            }
        }
    }

    fn file() -> Option<&'static Mutex<BufWriter<File>>> {
        FILE.get_or_init(open).as_ref()
    }

    pub(super) fn write(since: Duration, us: u32) {
        if let Some(file) = file() {
            let mut w = file.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writeln!(w, "{:.3},{:.3}", since.as_secs_f64(), f64::from(us) / 1000.0);
        }
    }

    pub(super) fn flush() {
        if let Some(file) = FILE.get().and_then(Option::as_ref) {
            let _ = file.lock().unwrap_or_else(|e| e.into_inner()).flush();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_in_the_back_is_out_of_the_rate_on_screen() {
        use super::{NOT_COUNTED, away_span, measured_in_front};
        // 10 s at 240 on screen, then 5 s in the back at 60: 240, not 180.
        let frames = 2_400 + 300;
        assert_eq!(measured_in_front(1_000, 1_000 + frames, 15.0, (300, 5_000)), Some(240.0));
        assert_eq!(measured_in_front(1_000, 1_000 + frames, 15.0, (0, 0)), Some(180.0));
        // All of it in the back: under a second left, none.
        assert_eq!(measured_in_front(0, 300, 5.0, (300, 5_000)), None);
        assert_eq!(measured_in_front(NOT_COUNTED, 300, 5.0, (0, 0)), None);
        let at = std::time::Instant::now();
        let later = at + std::time::Duration::from_millis(1_500);
        assert_eq!(away_span(at, 100, later, 190), (90, 1_500));
        assert_eq!(away_span(at, NOT_COUNTED, later, 190), (0, 1_500));
        assert_eq!(away_span(at, 200, later, 190), (0, 1_500), "a count gone back");
        assert_eq!(away_span(later, 100, at, 190).1, 0, "a clock gone back");
    }

    use super::*;

    fn with(frames: &[(u32, usize)]) -> Box<Histogram> {
        let h = Box::new(Histogram::new());
        for &(us, n) in frames {
            for _ in 0..n {
                h.record_us(us);
            }
        }
        h
    }

    fn near(got: f64, want: f64, by: f64) -> bool {
        (got - want).abs() <= by
    }

    #[test]
    fn bins_meet_at_their_edges() {
        assert_eq!(bin(0), 0);
        assert_eq!(bin(9), 0);
        assert_eq!(bin(10), 1);
        assert_eq!(bin(99_999), FINE_BINS - 1);
        assert_eq!(bin(100_000), FINE_BINS);
        assert_eq!(bin(100_999), FINE_BINS);
        assert_eq!(bin(101_000), FINE_BINS + 1);
        assert_eq!(bin(999_999), LONG - 1);
        assert_eq!(bin(1_000_000), LONG);
        assert_eq!(bin(u32::MAX), LONG);
        for i in 0..LONG {
            let (low, width) = bin_span(i);
            assert_eq!(bin(low), i, "{i}");
            assert_eq!(bin(low + width - 1), i, "{i}");
            assert_eq!(bin(low + width), i + 1, "{i}");
        }
    }

    #[test]
    fn too_few_frames_give_no_figures() {
        assert_eq!(with(&[]).summary(), None);
        assert_eq!(with(&[(8_333, 99)]).summary(), None);
        assert!(with(&[(8_333, 100)]).summary().is_some());
    }

    #[test]
    fn an_even_120_fps_run_reads_as_one() {
        let s = with(&[(8_333, 1000)]).summary().unwrap();
        assert_eq!(s.frames, 1000);
        assert!(near(s.average_fps, 120.0, 0.01), "{s:?}");
        assert!(near(s.average_ms, 8.333, 0.0005), "{s:?}");
        // The bin's middle (8.335) is past the longest frame: the longest.
        for p in [s.median_ms, s.p95_ms, s.p99_ms, s.p999_ms, s.longest_ms] {
            assert!(near(p, 8.333, 0.0005), "{s:?}");
        }
        assert!(near(s.low1_fps, 120.0, 0.01), "{s:?}");
        assert_eq!((s.frames_50ms, s.frames_100ms), (0, 0));
        assert!(near(s.secs, 8.333, 0.001));
    }

    #[test]
    fn percentiles_take_the_nearest_rank_and_lows_the_slowest_mean() {
        // 990 frames of 8 ms and 10 of 33 ms: the 990th sorted is 8 ms, the
        // 991st 33 ms.
        let s = with(&[(8_000, 990), (33_000, 10)]).summary().unwrap();
        assert!(near(s.median_ms, 8.005, 0.0001), "{s:?}");
        assert!(near(s.p99_ms, 8.005, 0.0001), "{s:?}");
        assert!(near(s.p999_ms, 33.0, 0.0001), "{s:?}");
        assert!(near(s.longest_ms, 33.0, 0.0001), "{s:?}");
        // The slowest 1 % is the ten 33 ms frames; the slowest 0.1 % one.
        assert!(near(s.low1_fps, 1000.0 / 33.0, 0.01), "{s:?}");
        assert!(near(s.low01_fps, 1000.0 / 33.0, 0.01), "{s:?}");
        let mean_ms = (990.0 * 8.0 + 10.0 * 33.0) / 1000.0;
        assert!(near(s.average_ms, mean_ms, 1e-9), "{s:?}");
        // One frame more of 33 ms and the 99th is 33 ms (rank 991 of 1001).
        let s = with(&[(8_000, 990), (33_000, 11)]).summary().unwrap();
        assert!(near(s.p99_ms, 33.0, 0.0001), "{s:?}");
    }

    #[test]
    fn a_low_mixes_bins_when_the_slowest_share_spans_them() {
        // 2000 frames: the slowest 20 are 10 of 40 ms and 10 of 20 ms.
        let s = with(&[(10_000, 1980), (20_000, 10), (40_000, 10)]).summary().unwrap();
        let want_ms = (10.0 * 40.0 + 10.0 * 20.005) / 20.0;
        assert!(near(s.low1_fps, 1000.0 / want_ms, 0.01), "{s:?}");
        // The slowest 2 (0.1 %) are both 40 ms.
        assert!(near(s.low01_fps, 25.0, 0.001), "{s:?}");
    }

    #[test]
    fn long_frames_are_counted_and_kept_exact() {
        let s = with(&[(16_000, 997), (60_000, 1), (150_000, 1), (2_500_000, 1)]).summary().unwrap();
        assert_eq!((s.frames_50ms, s.frames_100ms), (3, 2));
        assert!(near(s.longest_ms, 2500.0, 1e-9), "{s:?}");
        // The slowest 0.1 % (one frame) is the 2.5 s one, from its exact sum.
        assert!(near(s.low01_fps, 0.4, 1e-9), "{s:?}");
        // The slowest 1 % (ten frames): 2.5 s, 150.5 ms, 60.005 ms, 7 × 16.005 ms.
        let want_ms = (2500.0 + 150.5 + 60.005 + 7.0 * 16.005) / 10.0;
        assert!(near(s.low1_fps, 1000.0 / want_ms, 1e-6), "{s:?}");
    }

    #[test]
    fn reset_forgets_every_frame() {
        let h = with(&[(8_333, 500)]);
        h.reset();
        assert_eq!(h.summary(), None);
        h.record_us(4_000);
        for _ in 0..99 {
            h.record_us(4_000);
        }
        let s = h.summary().unwrap();
        assert!(near(s.longest_ms, 4.0, 1e-9) && s.frames == 100, "{s:?}");
    }

    #[test]
    fn frames_count_only_from_the_warm_up_on() {
        let first = Instant::now();
        assert_eq!(counted(first, first), None);
        assert_eq!(counted(first, first + WARM - Duration::from_millis(1)), None);
        assert_eq!(counted(first, first + WARM), Some(WARM));
        assert_eq!(counted(first + WARM, first), None);
    }

    /// The run's own table, driven as the layer drives it: 30 s of 120 fps
    /// presents. The only test that touches [`RUN`].
    #[test]
    fn the_run_counts_presents_from_the_warm_up_on_and_logs_its_line() {
        let start = Instant::now();
        let step = Duration::from_micros(8_333);
        for k in 1..=3600u32 {
            present_interval(start + step * k, 8_333);
        }
        // The first present (k = 1) starts the clock; presents from 10 s
        // after it count: (k - 1) · 8.333 ms ≥ 10 s from k = 1202 on.
        let s = RUN.summary().unwrap();
        assert_eq!(s.frames, 3600 - 1202 + 1, "{s:?}");
        assert!(near(s.average_fps, 120.0, 0.01), "{s:?}");
        assert!(near(s.p99_ms, 8.333, 0.0005), "{s:?}");
        // The line came due 15 s after the first counted frame (k = 3003),
        // and was kept for a crashed run's summary.
        let kept = crate::runinfo::get("frame times").expect("the periodic line");
        assert!(kept.starts_with(LINE_START), "{kept}");
        shown_per_frame(2);
        assert!(line().unwrap().ends_with("about 240 fps on screen"), "{:?}", line());
        finish();
        finish();
    }

    /// The launcher reads this line (`apps/launcher/src/run.rs`, whose test
    /// holds the same sample): change both together.
    #[test]
    fn the_line_is_the_one_the_launcher_reads() {
        let s = Summary {
            frames: 12_345,
            secs: 98.21,
            average_fps: 125.7,
            average_ms: 7.956,
            median_ms: 7.9,
            p95_ms: 9.1,
            p99_ms: 11.4,
            p999_ms: 18.25,
            longest_ms: 240.0,
            low1_fps: 84.1,
            low01_fps: 51.3,
            frames_50ms: 3,
            frames_100ms: 1,
        };
        assert_eq!(
            s.line(0),
            "frame times over the whole run (the title's frames, from 10 s after the first): 12345 frames in 98.2 s; \
             average 125.7 fps (7.96 ms); median 7.90 ms, 95th percentile 9.10, 99th 11.40, 99.9th 18.25, longest \
             240.00; 1% low 84.1 fps, 0.1% low 51.3 fps; frames of 50 ms or more 3, of 100 ms or more 1"
        );
        assert!(s.line(1).ends_with("of 100 ms or more 1"));
        // A run that compiled pipelines says how many, last (the launcher
        // reads it too); one that compiled none says nothing.
        assert!(with_compiled(s.line(0), 3412).ends_with("of 100 ms or more 1; pipelines compiled during the run 3412"));
        assert_eq!(with_compiled(s.line(0), 0), s.line(0));
        // The counted rate comes after the estimate an older reader takes, never in its place.
        let both = with_measured(s.line(2), 2, Some(118.44));
        assert!(both.ends_with("; frame generation shows 2 for each: about 251 fps on screen; measured on screen 118.4 fps"));
        assert_eq!(with_measured(s.line(1), 1, Some(60.0)), s.line(1));
        assert_eq!(with_measured(s.line(2), 2, None), s.line(2));
        assert_eq!(measured_fps(1000, 13000, 100.0), Some(120.0));
        assert_eq!(measured_fps(NOT_COUNTED, 13000, 100.0), None);
        assert_eq!(measured_fps(1000, NOT_COUNTED, 100.0), None);
        assert_eq!(measured_fps(1000, 900, 100.0), None);
        assert_eq!(measured_fps(0, 900, 0.5), None);
        assert_eq!(measured_fps(0, 900, f64::NAN), None);
        assert!(with_card(s.line(0), Some((87.4, 64.2))).ends_with("; card busy 87% on average, at its limit in 64% of seconds"));
        assert_eq!(with_card(s.line(0), None), s.line(0));
        // The frame-rate hold's steps last, only in a run it was on in.
        let held = with_hold(s.line(0), Some("frame-rate hold on: 3 steps down, 2 up".into()));
        assert!(held.ends_with("of 100 ms or more 1; frame-rate hold on: 3 steps down, 2 up"));
        assert_eq!(with_hold(s.line(0), None), s.line(0));
        assert!(s.line(2).ends_with("; frame generation shows 2 for each: about 251 fps on screen"));
        assert!(s.line(0).starts_with(LINE_START));
        assert!(with_memory(s.line(0), Some((15_120, 15_600))).ends_with("; card memory peak 15120 of 15600 MB"));
        assert_eq!(with_memory(s.line(0), None), s.line(0));
    }

    /// The run's most memory is kept with the budget of the same look, in
    /// one word; less in use later does not replace it.
    #[test]
    fn the_card_memory_peak_keeps_its_own_budget() {
        let word = AtomicU64::new(0);
        assert_eq!(card_memory_most(&word), None);
        keep_most(&word, 9_000 << 20, 15_600 << 20);
        keep_most(&word, 14_800 << 20, 15_200 << 20);
        keep_most(&word, 12_000 << 20, 16_000 << 20);
        assert_eq!(card_memory_most(&word), Some((14_800, 15_200)));
        // Past 32 bits of MB, held at the most a word takes.
        keep_most(&word, u64::MAX, u64::MAX);
        assert_eq!(card_memory_most(&word), Some((u64::from(u32::MAX), u64::from(u32::MAX))));
    }
}
