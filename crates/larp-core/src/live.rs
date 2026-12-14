//! The game's frame rate now, for the launcher: `logs\live.txt` beside
//! `bin\` ([`crate::frametimes::logs_dir`]), rewritten every [`EVERY`] while
//! the title presents and removed when it ends cleanly.
//!
//! The presenting thread adds one to a counter a frame ([`frame`]: one
//! relaxed atomic add, no lock, no allocation). A thread of its own, started
//! at the first present, reads the counter every [`EVERY`] and writes the
//! file atomically (a temporary name, then a rename over the old one). The
//! launcher reads it only while the game it started runs, and ignores a file
//! whose process is gone or that is older than 15 s, so one a crash leaves
//! behind misleads no one.
//!
//! The file, one `key=value` a line; a figure that is not known is left out:
//!
//! ```text
//! version=1
//! pid=4242          this larp.exe
//! seconds=5.0       the window the figures are over
//! game_fps=118.0    the title's frames a second
//! fps=236.0         on screen: the title's, times what frame generation shows for each
//! frame_generation=2x   only with frame generation on
//! gpu=RX 9070       the card, short
//! ```

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// How often the file is written.
pub const EVERY: Duration = Duration::from_secs(5);
/// The file's name in the logs folder.
pub const FILE: &str = "live.txt";

/// The title's presents since the start.
static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The writer runs (set once, when it starts).
static STARTED: AtomicBool = AtomicBool::new(false);
/// The title ended: the writer stops and writes no more.
static STOP: AtomicBool = AtomicBool::new(false);
/// Held while the file is written or removed, so the end's removal is never
/// undone by a write already under way.
static WRITING: Mutex<()> = Mutex::new(());

/// The title presented a frame. Called by the presenting thread for every
/// present; a relaxed add and nothing else.
#[inline]
pub fn frame() {
    FRAMES.fetch_add(1, Relaxed);
}

/// Starts the writer (once). Called at the title's first present, so tools
/// that never present (`larp translate`, `zip-logs`) never write the file;
/// tests never start it.
pub fn start() {
    if cfg!(test) || STARTED.swap(true, Relaxed) {
        return;
    }
    let Some(path) = crate::frametimes::logs_dir().map(|d| d.join(FILE)) else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("live-fps".into())
        .spawn(move || write_every(&path));
    if let Err(e) = spawned {
        tracing::warn!("live fps: the writer did not start: {e}");
    }
}

/// The title ends: the writer stops and the file goes. Once is enough; the
/// file is left alone when the writer never ran.
pub fn finish() {
    if !STARTED.load(Relaxed) || STOP.swap(true, Relaxed) {
        return;
    }
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = crate::frametimes::logs_dir() {
        let _ = std::fs::remove_file(dir.join(FILE));
    }
}

fn write_every(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let pid = std::process::id();
    let mut since = (Instant::now(), FRAMES.load(Relaxed));
    loop {
        std::thread::sleep(EVERY);
        if STOP.load(Relaxed) {
            return;
        }
        let (now, frames) = (Instant::now(), FRAMES.load(Relaxed));
        let secs = now.duration_since(since.0).as_secs_f64();
        let made = frames.saturating_sub(since.1);
        since = (now, frames);
        // The run's hitches, when there is a new one (`logs\freezes.txt`).
        crate::hitches::flush_if_dirty();
        let gpu = crate::runinfo::get("gpu").and_then(|fact| short_gpu(card_name(&fact)?));
        let body = text(pid, secs, made, crate::frametimes::shown(), gpu.as_deref());
        let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        if STOP.load(Relaxed) {
            return;
        }
        if let Err(e) = write_atomic(path, &body) {
            tracing::debug!("live fps: {} not written: {e}", path.display());
        }
    }
}

/// `body` written to a name of its own beside `path`, then renamed over it,
/// so a reader finds the old file or the new one, never half of one.
fn write_atomic(path: &Path, body: &str) -> std::io::Result<()> {
    let tmp: PathBuf = path.with_extension("txt.tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, path)
}

/// The file's text: `frames` of the title over `secs`, frame generation
/// showing `shown` pictures for each (0 or 1: off), on `gpu`.
pub fn text(pid: u32, secs: f64, frames: u64, shown: u32, gpu: Option<&str>) -> String {
    let mut out = String::from(
        "# LarpCity V2: the game's frame rate now, rewritten every 5 s while it runs\nversion=1\n",
    );
    let _ = writeln!(out, "pid={pid}");
    if secs.is_finite() && secs > 0.0 {
        let game = frames as f64 / secs;
        let screen = game * f64::from(shown.max(1));
        let _ = writeln!(
            out,
            "seconds={secs:.1}\ngame_fps={game:.1}\nfps={screen:.1}"
        );
    }
    if shown > 1 {
        let _ = writeln!(out, "frame_generation={shown}x");
    }
    if let Some(gpu) = gpu.map(str::trim).filter(|g| !g.is_empty()) {
        let _ = writeln!(out, "gpu={gpu}");
    }
    out
}

/// The card's name in the run's `gpu` fact (`AMD Radeon RX 9070 (vendor
/// 0x1002, ...), driver ...`); none when the system did not name it.
fn card_name(fact: &str) -> Option<&str> {
    fact.find(" (vendor ").map(|end| fact[..end].trim())
}

/// A card's name as a status line has room for: without its maker, the
/// brand before a model line, trademark signs or a trailing "Graphics":
/// `AMD Radeon RX 9070 XT` -> `RX 9070 XT`, `NVIDIA GeForce RTX 4070 Ti` ->
/// `RTX 4070 Ti`, `Intel(R) Arc(TM) A770 Graphics` -> `Arc A770`.
pub fn short_gpu(name: &str) -> Option<String> {
    let cleaned = name
        .replace("(R)", " ")
        .replace("(TM)", " ")
        .replace("(tm)", " ");
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.first().is_some_and(|w| {
        ["AMD", "ATI", "NVIDIA", "INTEL"].contains(&w.to_ascii_uppercase().as_str())
    }) && words.len() > 1
    {
        words.remove(0);
    }
    let model_line = |w: Option<&&str>, lines: &[&str]| {
        w.is_some_and(|w| lines.iter().any(|l| w.eq_ignore_ascii_case(l)))
    };
    if words
        .first()
        .is_some_and(|w| w.eq_ignore_ascii_case("Radeon"))
        && model_line(words.get(1), &["RX", "PRO"])
    {
        words.remove(0);
    }
    if words
        .first()
        .is_some_and(|w| w.eq_ignore_ascii_case("GeForce"))
        && model_line(words.get(1), &["RTX", "GTX", "GT", "MX"])
    {
        words.remove(0);
    }
    if words.len() > 2
        && words
            .last()
            .is_some_and(|w| w.eq_ignore_ascii_case("Graphics") || w.eq_ignore_ascii_case("GPU"))
    {
        words.pop();
    }
    // At most 24 characters, cut between words.
    let mut short = String::new();
    for word in words
        .iter()
        .map(|w| w.chars().filter(|c| !c.is_control()).collect::<String>())
    {
        let room = 24 - short.chars().count().min(24);
        let need = word.chars().count() + usize::from(!short.is_empty());
        if need > room {
            if short.is_empty() {
                short = word.chars().take(24).collect();
            }
            break;
        }
        if !short.is_empty() {
            short.push(' ');
        }
        short.push_str(&word);
    }
    (!short.is_empty()).then_some(short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_named_short() {
        for (name, short) in [
            ("AMD Radeon RX 9070", "RX 9070"),
            ("AMD Radeon RX 9070 XT", "RX 9070 XT"),
            ("NVIDIA GeForce RTX 4070 Ti SUPER", "RTX 4070 Ti SUPER"),
            ("NVIDIA GeForce RTX 3060 Laptop GPU", "RTX 3060 Laptop"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770"),
            ("AMD Radeon(TM) Graphics", "Radeon Graphics"),
            ("AMD Radeon 780M Graphics", "Radeon 780M"),
            ("Microsoft Basic Render Driver", "Microsoft Basic Render"),
        ] {
            assert_eq!(short_gpu(name).as_deref(), Some(short), "{name}");
        }
        assert_eq!(short_gpu("  "), None);
    }

    #[test]
    fn the_card_is_read_from_the_runs_gpu_fact() {
        let fact = "AMD Radeon RX 9070 (vendor 0x1002, device 0x7550), driver 32.0.21013.1000, 16304 MB of its own \
                    memory, the system's budget for this process 15000 MB";
        assert_eq!(card_name(fact), Some("AMD Radeon RX 9070"));
        assert_eq!(
            card_name("the adapter of the host device is not named by the system"),
            None
        );
    }

    #[test]
    fn the_file_holds_the_figures_it_knows_and_no_others() {
        let t = text(4242, 5.0, 590, 2, Some("RX 9070"));
        assert_eq!(
            t,
            "# LarpCity V2: the game's frame rate now, rewritten every 5 s while it runs\nversion=1\npid=4242\n\
             seconds=5.0\ngame_fps=118.0\nfps=236.0\nframe_generation=2x\ngpu=RX 9070\n"
        );
        // Without frame generation the two rates are one.
        let plain = text(7, 5.0, 600, 1, None);
        assert!(
            plain.contains("game_fps=120.0\nfps=120.0\n")
                && !plain.contains("gpu=")
                && !plain.contains("frame_generation")
        );
        // No window measured yet: no rate at all rather than a made-up one.
        let none = text(7, 0.0, 0, 0, Some(" "));
        assert!(
            !none.contains("fps") && !none.contains("seconds") && !none.contains("gpu"),
            "{none}"
        );
    }

    #[test]
    fn a_rewrite_replaces_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("larp-live-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        write_atomic(&path, "a=1\n").unwrap();
        write_atomic(&path, "b=2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b=2\n");
        assert!(!path.with_extension("txt.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn frames_are_counted_without_a_writer_in_tests() {
        let before = FRAMES.load(Relaxed);
        frame();
        frame();
        assert!(FRAMES.load(Relaxed) >= before + 2);
        start();
        assert!(!STARTED.load(Relaxed));
        // Nothing to remove when the writer never ran.
        finish();
        assert!(!STOP.load(Relaxed));
    }
}
