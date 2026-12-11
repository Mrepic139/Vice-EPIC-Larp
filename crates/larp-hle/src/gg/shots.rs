//! Photos and benchmarks from the GG menus: the GG API's version-3 entries
//! (`bench_begin`, `bench_end`, `bench_left`, `bench_say`, `overlay_hidden`,
//! `photo`, `photo_filter`; `set_disabled` is the registry's, in `api`),
//! and the benchmark built into V2, a row of the GG Mod menu's (F9)
//! Benchmark page that needs no mod: a 3-2-1, then a 60-second window of
//! the player's own driving, its result written to
//! `logs\benchmark-YYYYMMDD-HHMMSS.txt` (`larp_core::bench`). The row again,
//! or Esc, stops a run, and a run stopped writes nothing.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use larp_core::bench::{self, Ended};

/// The seconds of the built-in run.
const SECONDS: f32 = 60.0;
/// What the built-in run's result says it did.
const SCENE: &str = "manual drive";
/// Esc's virtual-key code.
const VK_ESCAPE: u8 = 0x1B;

/// Asked for once the menus first poll: the photo notice and the built-in
/// row.
pub(super) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        larp_gpu::photo::tell_with(|text, ok| {
            super::toast(text, if ok { super::paint::ToastKind::Done } else { super::paint::ToastKind::Warn });
        });
        register();
    });
}

/// The built-in row's label control, once registered (-1 before).
static STATUS: AtomicI32 = AtomicI32::new(-1);
/// A built-in run is counting down or running.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Asked to stop by the row or Esc.
static STOP: AtomicBool = AtomicBool::new(false);
/// Esc at the polls (a press is its going down) and the menus over the game.
static ESC: Mutex<EscWatch> = Mutex::new(EscWatch { down: false, menu_seen: None });

/// After a menu over the game was last open, how long an Esc press is still
/// taken for closing it (a menu closed by Esc this very poll, or by its own
/// key a moment before), not for stopping a run.
const MENU_GRACE: Duration = Duration::from_millis(400);

/// Esc presses that stop a built-in run: not the one that closes the menu
/// the run was started from.
struct EscWatch {
    down: bool,
    menu_seen: Option<Instant>,
}

impl EscWatch {
    /// One poll: whether Esc went down at it with no menu open now or within
    /// [`MENU_GRACE`].
    fn press(&mut self, esc_down: bool, menu_open: bool, now: Instant) -> bool {
        if menu_open {
            self.menu_seen = Some(now);
        }
        let pressed = esc_down && !self.down;
        self.down = esc_down;
        let menu_near = self.menu_seen.is_some_and(|t| now.saturating_duration_since(t) < MENU_GRACE);
        pressed && !menu_near
    }
}

fn register() {
    let api = super::api::table();
    // SAFETY: the table's own entries with NUL-terminated strings, as a mod
    // calls them; the callback takes no user pointer.
    unsafe {
        let m = (api.register_mod)(
            c"LarpCity V2".as_ptr(),
            c"built in".as_ptr(),
            c"".as_ptr(),
            c"What V2 itself does from this menu.".as_ptr(),
        );
        if m < 0 {
            return;
        }
        (api.set_page)(m, c"Benchmark".as_ptr());
        (api.add_button)(
            m,
            c"Run benchmark (60 s, you drive)".as_ptr(),
            c"A 3-2-1, then 60 seconds of your own driving measured. The result goes to logs\\benchmark-<time>.txt for the launcher's share card. Press again, or Esc, to stop; a stopped run writes nothing.".as_ptr(),
            Some(pressed),
            std::ptr::null_mut(),
        );
        let status = (api.add_label)(m, c"Last result".as_ptr(), c"none yet".as_ptr());
        STATUS.store(status, Ordering::Relaxed);
    }
}

fn set_status(text: &str) {
    let id = STATUS.load(Ordering::Relaxed);
    let Ok(text) = CString::new(text) else { return };
    if id >= 0 {
        // SAFETY: the table's own entry with a NUL-terminated string.
        unsafe { (super::api::table().set_label)(id, text.as_ptr()) };
    }
}

unsafe extern "C" fn pressed(_: *mut c_void) {
    if RUNNING.load(Ordering::Acquire) {
        STOP.store(true, Ordering::Release);
        return;
    }
    if bench::running() {
        super::toast("A benchmark is running already", super::paint::ToastKind::Warn);
        return;
    }
    RUNNING.store(true, Ordering::Release);
    STOP.store(false, Ordering::Release);
    if std::thread::Builder::new().name("larp-bench-run".into()).spawn(run).is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Esc stops a built-in run (from the menus' share of the game's poll),
/// unless it closes a menu over the game (`menu_open`: one is open now).
pub(super) fn input(vks: &[u8], menu_open: bool) {
    let press = ESC
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .press(vks.contains(&VK_ESCAPE), menu_open, Instant::now());
    if press && RUNNING.load(Ordering::Acquire) {
        STOP.store(true, Ordering::Release);
    }
}

/// Waits `d` in small steps; false if a stop was asked meanwhile.
fn wait(d: Duration) -> bool {
    let step = Duration::from_millis(50);
    let mut left = d;
    while !left.is_zero() {
        if STOP.load(Ordering::Acquire) {
            return false;
        }
        let now = step.min(left);
        std::thread::sleep(now);
        left -= now;
    }
    !STOP.load(Ordering::Acquire)
}

/// The built-in run, on a thread of its own.
fn run() {
    let finish = |toast: &str, kind: super::paint::ToastKind| {
        larp_gpu::benchrun::say(None);
        RUNNING.store(false, Ordering::Release);
        super::toast(toast, kind);
    };
    for n in (1..=3).rev() {
        larp_gpu::benchrun::say(Some(&format!("Benchmark in {n}, drive")));
        if !wait(Duration::from_secs(1)) {
            finish("Benchmark stopped; nothing written", super::paint::ToastKind::Info);
            return;
        }
    }
    larp_gpu::benchrun::say(None);
    if !bench::begin(SECONDS, SCENE) {
        finish("A benchmark is running already", super::paint::ToastKind::Warn);
        return;
    }
    let before = bench::last_written();
    // The window fills on the presents; it is over when nothing is left.
    while bench::remaining().is_some() {
        if !wait(Duration::from_millis(250)) {
            bench::end();
            finish("Benchmark stopped; nothing written", super::paint::ToastKind::Info);
            return;
        }
    }
    if bench::end() != Ended::Written {
        finish("Benchmark stopped; nothing written", super::paint::ToastKind::Info);
        return;
    }
    // Written on a thread of its own: its name once it is there.
    let mut written = None;
    for _ in 0..40 {
        written = bench::last_written().filter(|p| Some(p) != before.as_ref());
        if written.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    match written.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()) {
        Some(name) => {
            set_status(&name);
            finish(&format!("Benchmark saved: logs\\{name}"), super::paint::ToastKind::Done);
        }
        None => finish("Benchmark not saved (see the log)", super::paint::ToastKind::Warn),
    }
}

// ------------------------------------------------------- the API's entries

/// A mod's string (a scene, a line to show), empty for null.
///
/// # Safety
/// `p` is null or a NUL-terminated string.
unsafe fn scene(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: as the caller says.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// A built-in run's window, or a mod's: one at a time.
static MOD_WINDOW: Mutex<()> = Mutex::new(());

pub(super) unsafe extern "C" fn c_bench_begin(seconds: f32, scene_label: *const c_char) -> i32 {
    let _one = MOD_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if RUNNING.load(Ordering::Acquire) {
        return 0;
    }
    // SAFETY: the header asks for a NUL-terminated string or null.
    let scene = unsafe { scene(scene_label) };
    let begun = bench::begin(seconds, &scene);
    if begun {
        // The countdown takes the corner from a 3-2-1 said before.
        larp_gpu::benchrun::say(None);
    }
    i32::from(begun)
}

pub(super) unsafe extern "C" fn c_bench_end() -> i32 {
    let _one = MOD_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    // The built-in run's window is its own to end.
    if RUNNING.load(Ordering::Acquire) {
        return 0;
    }
    i32::from(bench::end() == Ended::Written)
}

pub(super) unsafe extern "C" fn c_bench_left() -> f32 {
    match bench::remaining() {
        // Never 0 while it runs: 0 says it has filled.
        Some(left) => left.as_secs_f32().max(0.001),
        None if bench::filled() => 0.0,
        None => -1.0,
    }
}

pub(super) unsafe extern "C" fn c_bench_say(text: *const c_char) {
    // The built-in run's corner is its own while it runs.
    if RUNNING.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: the header asks for a NUL-terminated string or null.
    let text: String = unsafe { scene(text) }.trim().chars().take(80).collect();
    larp_gpu::benchrun::say((!text.is_empty()).then_some(text.as_str()));
}

pub(super) unsafe extern "C" fn c_overlay_hidden(hidden: i32) {
    larp_gpu::overlay::set_hidden(hidden != 0);
}

pub(super) unsafe extern "C" fn c_photo() -> i32 {
    i32::from(larp_gpu::photo::take())
}

pub(super) unsafe extern "C" fn c_photo_filter(filter: i32) {
    larp_gpu::photofilter::set(u32::try_from(filter).unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_that_closes_a_menu_does_not_stop_a_run() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut w = EscWatch { down: false, menu_seen: None };
        // The run started from the F9 menu; Esc closes the menu.
        assert!(!w.press(false, true, at(0)));
        assert!(!w.press(true, true, at(10)));
        // Held on: no new press.
        assert!(!w.press(true, false, at(20)));
        assert!(!w.press(false, false, at(30)));
        // Pressed again right after the menu closed: still the menu's.
        assert!(!w.press(true, false, at(200)));
        assert!(!w.press(false, false, at(250)));
        // Later, with no menu: a stop.
        assert!(w.press(true, false, at(900)));
        assert!(!w.press(true, false, at(910)));
        assert!(!w.press(false, false, at(920)));
        assert!(w.press(true, false, at(1000)));
    }
}
