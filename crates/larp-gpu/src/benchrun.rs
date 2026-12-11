//! The layer's side of a benchmark (`larp_core::bench`): what the result
//! file says the run was on, the frames put on screen, and the countdown
//! in the top right corner while a window runs ("Benchmark 0:42"; with
//! the other panels it is hidden for photos, and a photo never has it).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// What the card is, as the log's card line names it: its name and driver.
static CARD: OnceLock<(String, Option<String>)> = OnceLock::new();

/// The host device's adapter, named once it is chosen (`host::say_card`).
pub(crate) fn card(name: &str, driver: Option<String>) {
    let _ = CARD.set((name.to_string(), driver));
}

/// The frames put on screen since the start: the swap chain's presents,
/// and under AMD's frame generation swap chain the frames it generated and
/// showed itself. Not known under Streamline's frame generation (its
/// generated frames are its own and not counted).
fn shown() -> Option<u64> {
    if crate::slfg::live() {
        return None;
    }
    Some(crate::overlay::perf::presents() + crate::dlssfg::proxy_generated())
}

/// `FSR 2x`, or `off`.
fn frame_generation() -> String {
    match crate::overlay::perf::generation() {
        (n, name, ..) if n > 1 && !name.is_empty() => format!("{name} {n}x"),
        _ => "off".to_string(),
    }
}

fn context() -> larp_core::bench::Context {
    let size = crate::host::output_size();
    let card = CARD.get();
    larp_core::bench::Context {
        build: Some(crate::host::build_name().to_string()),
        gpu: card.map(|c| c.0.clone()),
        driver: card.and_then(|c| c.1.clone()),
        cpu: larp_core::runinfo::get("cpu"),
        resolution: size.map(|(w, h)| format!("{w}x{h}")),
        upscaler: Some(crate::dlss::words()),
        frame_generation: Some(frame_generation()),
        frame_cap: crate::frame::cap_words(),
    }
}

/// Tells `larp_core::bench` where its shown frames and its context come
/// from; once, as the host starts.
pub(crate) fn register() {
    larp_core::bench::count_shown_with(shown);
    larp_core::bench::describe_with(context);
}

/// What the corner shows: the countdown's text, or a line a caller asked
/// for (the 3-2-1 before a run: [`say`]).
static SAID: Mutex<Option<String>> = Mutex::new(None);
/// The seconds left as last shown (u64::MAX: nothing shown).
static SHOWN_SECONDS: AtomicU64 = AtomicU64::new(u64::MAX);

/// Shows `text` in the countdown's place until [`say`] is called with
/// `None` (a run's 3-2-1, said before its window opens).
pub fn say(text: Option<&str>) {
    *SAID.lock().unwrap_or_else(|e| e.into_inner()) = text.map(str::to_string);
    SHOWN_SECONDS.store(u64::MAX - 1, Ordering::Relaxed);
    match text {
        Some(text) => crate::overlay::show_status(text),
        None => {
            if larp_core::bench::remaining().is_none() {
                crate::overlay::hide_status();
            }
            SHOWN_SECONDS.store(u64::MAX, Ordering::Relaxed);
        }
    }
}

/// `Benchmark 0:42`.
fn countdown(seconds: u64) -> String {
    format!("Benchmark {}:{:02}", seconds / 60, seconds % 60)
}

/// At each present: the countdown, redrawn when its second changes.
pub(crate) fn tick() {
    let left = larp_core::bench::remaining();
    let shown = SHOWN_SECONDS.load(Ordering::Relaxed);
    match left {
        Some(left) => {
            // Whole seconds, rounded up: 0:01 until the last frame.
            let seconds = left.as_millis().div_ceil(1000) as u64;
            if seconds != shown {
                SHOWN_SECONDS.store(seconds, Ordering::Relaxed);
                crate::overlay::show_status(&countdown(seconds));
            }
        }
        None if shown < u64::MAX - 1 => {
            SHOWN_SECONDS.store(u64::MAX, Ordering::Relaxed);
            // The window is over: a line said meanwhile again, or nothing.
            match SAID.lock().unwrap_or_else(|e| e.into_inner()).as_deref() {
                Some(text) => crate::overlay::show_status(text),
                None => crate::overlay::hide_status(),
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_countdown_reads_minutes_and_seconds() {
        assert_eq!(super::countdown(60), "Benchmark 1:00");
        assert_eq!(super::countdown(42), "Benchmark 0:42");
        assert_eq!(super::countdown(5), "Benchmark 0:05");
    }
}
