//! The controller as it is held now, for moving about the launcher with it
//! (`ui/padnav.rs`) and for the Controls page's drawing: its buttons,
//! triggers and sticks through Windows' own XInput (an Xbox pad, or one that
//! stands in for it). Read only, on a thread that lives while the window is
//! in front and no game runs, and that wakes the window only for a press, or
//! for any move while the pad is drawn. Nothing is sent to the pad, nothing
//! is kept, and the game's own reading of it is not touched.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One reading. Sticks are -1 to 1 each way (up and right positive),
/// triggers 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: u16,
    pub lt: f32,
    pub rt: f32,
    pub left: (f32, f32),
    pub right: (f32, f32),
}

/// The buttons, as XInput numbers them.
pub const UP: u16 = 0x0001;
pub const DOWN: u16 = 0x0002;
pub const LEFT: u16 = 0x0004;
pub const RIGHT: u16 = 0x0008;
pub const MENU: u16 = 0x0010;
pub const VIEW: u16 = 0x0020;
pub const LS: u16 = 0x0040;
pub const RS: u16 = 0x0080;
pub const LB: u16 = 0x0100;
pub const RB: u16 = 0x0200;
pub const A: u16 = 0x1000;
pub const B: u16 = 0x2000;
pub const X: u16 = 0x4000;
pub const Y: u16 = 0x8000;

impl Pad {
    #[cfg(test)]
    fn down(&self, button: u16) -> bool {
        self.buttons & button != 0
    }

    /// The buttons held, with the left stick standing for the D-pad while it
    /// is pushed well out. `was`: the same a moment ago, so a stick held at
    /// the edge does not press again and again.
    fn held(&self, was: u16) -> u16 {
        const WAYS: u16 = UP | DOWN | LEFT | RIGHT;
        let (x, y) = self.left;
        let way = match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
            (true, true, _) => RIGHT,
            (true, false, _) => LEFT,
            (false, _, true) => UP,
            (false, _, false) => DOWN,
        };
        let out = if was & WAYS == way { 0.45 } else { 0.62 };
        self.buttons | if push(self.left) > out { way } else { 0 }
    }

    /// XInput's own state in these units.
    pub fn of(buttons: u16, lt: u8, rt: u8, l: (i16, i16), r: (i16, i16)) -> Self {
        let axis = |v: i16| (f32::from(v) / 32767.0).clamp(-1.0, 1.0);
        Pad {
            buttons,
            lt: f32::from(lt) / 255.0,
            rt: f32::from(rt) / 255.0,
            left: (axis(l.0), axis(l.1)),
            right: (axis(r.0), axis(r.1)),
        }
    }

    /// Whether `other` is worth drawing again after this one: a stick at
    /// rest trembles by less.
    fn moved(&self, other: &Pad) -> bool {
        let far = |a: f32, b: f32| (a - b).abs() > 0.008;
        self.buttons != other.buttons
            || far(self.lt, other.lt)
            || far(self.rt, other.rt)
            || far(self.left.0, other.left.0)
            || far(self.left.1, other.left.1)
            || far(self.right.0, other.right.0)
            || far(self.right.1, other.right.1)
    }
}

/// How far a stick is pushed, 0 to 1.
pub fn push(s: (f32, f32)) -> f32 {
    s.0.hypot(s.1).min(1.0)
}

/// The widest dead zone and the flattest and steepest curve the game layer
/// takes (`larp-hle`, `gameinput::sticks`).
pub const MOST_DEAD: f32 = 0.4;
pub const CURVES: (f32, f32) = (0.5, 3.0);

/// What the game is given for a stick pushed `at` (0 to 1), as the game
/// layer works it out: nothing in the dead zone, then from nothing again
/// over the rest, raised to the curve.
pub fn shaped(at: f32, dead: f32, curve: f32) -> f32 {
    if at <= dead { 0.0 } else { ((at - dead) / (1.0 - dead)).powf(curve).clamp(0.0, 1.0) }
}

/// The curve that passes through `y` with the stick half way past its dead
/// zone, to the nearest twentieth: where a finger drags it.
pub fn curve_through(y: f32) -> f32 {
    let y = y.clamp(0.02, 0.98);
    let c = (y.ln() / 0.5f32.ln()).clamp(CURVES.0, CURVES.1);
    (c * 20.0).round() / 20.0
}

/// The dead zone, in whole percent, that hides a stick resting `most` out:
/// a little past the farthest it drifted, none for a stick that sits still.
pub fn hides(most: f32) -> u32 {
    if most < 0.01 { 0 } else { ((most * 100.0).ceil() as u32 + 2).min((MOST_DEAD * 100.0) as u32) }
}

/// The reading thread, while it is wanted: dropped, it ends.
pub struct Reader {
    out: Arc<Out>,
}

#[derive(Default)]
struct Out {
    now: Mutex<Option<Pad>>,
    /// What is held ([`Pad::held`]), and what was pressed since it was last
    /// asked: a press shorter than a frame is not missed.
    held: AtomicU16,
    pressed: AtomicU16,
    /// Every move wakes the window: the pad is drawn.
    drawn: AtomicBool,
    stop: AtomicBool,
}

impl Reader {
    /// Starts reading; `wake` is called when a button goes down or up, the
    /// pad comes or goes, and for any move while it is drawn. What is held
    /// as it starts is not a press.
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        Self::reading(source(), wake)
    }

    fn reading(mut read: impl FnMut() -> Option<Pad> + Send + 'static, wake: impl Fn() + Send + 'static) -> Self {
        let out = Arc::new(Out::default());
        let o = Arc::clone(&out);
        let _ = std::thread::Builder::new().name("pad".into()).spawn(move || {
            let mut shown: Option<Pad> = None;
            let mut was: Option<u16> = None;
            while !o.stop.load(Ordering::Relaxed) {
                let pad = read();
                let drawn = o.drawn.load(Ordering::Relaxed);
                let mut news = match (&shown, &pad) {
                    (Some(a), Some(b)) => drawn && a.moved(b),
                    (None, None) => false,
                    _ => true,
                };
                let held = pad.map(|p| p.held(was.unwrap_or(0)));
                if held != was {
                    let new = was.map_or(0, |w| held.unwrap_or(0) & !w);
                    o.held.store(held.unwrap_or(0), Ordering::Relaxed);
                    o.pressed.fetch_or(new, Ordering::Relaxed);
                    was = held;
                    news = true;
                }
                if news {
                    shown = pad;
                    if let Ok(mut now) = o.now.lock() {
                        *now = pad;
                    }
                    wake();
                }
                // With no pad, Windows takes a while over each look.
                std::thread::sleep(Duration::from_millis(match (pad.is_some(), drawn) {
                    (true, true) => 8,
                    (true, false) => 16,
                    (false, _) => 1500,
                }));
            }
        });
        Reader { out }
    }

    /// The pad as last read; none without one.
    pub fn pad(&self) -> Option<Pad> {
        self.out.now.lock().ok().and_then(|p| *p)
    }

    /// Whether the pad is drawn, so that every move matters.
    pub fn drawn(&self, on: bool) {
        self.out.drawn.store(on, Ordering::Relaxed);
    }

    /// What is held now, and what was pressed since this was last asked.
    pub fn take(&self) -> (u16, u16) {
        (self.out.held.load(Ordering::Relaxed), self.out.pressed.swap(0, Ordering::Relaxed))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.out.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(windows)]
fn source() -> impl FnMut() -> Option<Pad> + Send + 'static {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{s, w};

    #[repr(C)]
    #[derive(Default)]
    struct State {
        packet: u32,
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
    }
    type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;
    // SAFETY: Windows' own DLL, from System32 only; it stays loaded.
    let get: Option<GetState> = unsafe {
        LoadLibraryExW(w!("xinput1_4.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .ok()
            .and_then(|dll| GetProcAddress(dll, s!("XInputGetState")))
            // SAFETY: the documented signature of XInputGetState.
            .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(f))
    };
    let mut slot: Option<u32> = None;
    move || {
        let get = get?;
        let at = |i: u32| {
            let mut s = State::default();
            // SAFETY: `s` is a valid XINPUT_STATE for the call.
            (unsafe { get(i, &mut s) } == 0).then(|| Pad::of(s.buttons, s.lt, s.rt, (s.lx, s.ly), (s.rx, s.ry)))
        };
        if let Some(pad) = slot.and_then(at) {
            return Some(pad);
        }
        slot = (0..4).find(|&i| at(i).is_some());
        slot.and_then(at)
    }
}

/// Elsewhere there is no pad; the preview has a made-up one: held as it is
/// for a picture (`LARPCITY_PREVIEW_PAD=1`), or pressing the buttons named
/// there one after another ("down right a").
#[cfg(not(windows))]
fn source() -> impl FnMut() -> Option<Pad> + Send + 'static {
    let script = std::env::var("LARPCITY_PREVIEW_PAD").ok();
    let since = std::time::Instant::now();
    move || {
        let words = script.as_deref()?;
        if words == "1" {
            return Some(Pad { buttons: A, lt: 0.0, rt: 0.55, left: (0.05, -0.03), right: (0.52, 0.38) });
        }
        let at = since.elapsed().as_secs_f32() - 3.0;
        let word = if at >= 0.0 && at % 0.6 < 0.15 { words.split(' ').nth((at / 0.6) as usize) } else { None };
        let buttons = match word {
            Some("up") => UP,
            Some("down") => DOWN,
            Some("left") => LEFT,
            Some("right") => RIGHT,
            Some("a") => A,
            Some("b") => B,
            Some("lb") => LB,
            Some("rb") => RB,
            Some("menu") => MENU,
            _ => 0,
        };
        Some(Pad { buttons, ..Pad::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_in_plain_units() {
        let p = Pad::of(A | LB, 255, 0, (32767, -32768), (0, 16384));
        assert!(p.down(A) && p.down(LB) && !p.down(B));
        assert_eq!((p.lt, p.rt, p.left), (1.0, 0.0, (1.0, -1.0)));
        assert!((p.right.1 - 0.5).abs() < 0.001 && push(p.left) == 1.0);
    }

    /// The numbers are the game layer's own: its limits and its formula, in
    /// its source.
    #[test]
    fn the_stick_is_shaped_as_the_game_layer_shapes_it() {
        let src = include_str!("../../../crates/larp-hle/src/modules/gameinput/sticks.rs");
        assert!(src.contains("const MOST_DEAD: f32 = 0.4;") && src.contains("const CURVES: (f32, f32) = (0.5, 3.0);"));
        assert!(src.contains("let past = (length - self.dead) / (1.0 - self.dead);") && src.contains("past.powf(self.curve)"));
        assert_eq!(shaped(0.1, 0.1, 1.0), 0.0);
        assert!((shaped(0.55, 0.1, 1.0) - 0.5).abs() < 1e-5);
        assert!((shaped(0.5, 0.0, 2.0) - 0.25).abs() < 1e-5);
        for (dead, curve) in [(0.0, 1.0), (0.2, 0.5), (0.4, 3.0)] {
            assert_eq!(shaped(1.0, dead, curve), 1.0, "full tilt stays full");
        }
    }

    #[test]
    fn a_curve_dragged_to_a_height_passes_through_it() {
        assert_eq!(curve_through(0.5), 1.0);
        assert_eq!(curve_through(0.25), 2.0);
        assert_eq!((curve_through(0.0), curve_through(1.0)), (3.0, 0.5));
        for y in [0.2, 0.35, 0.6] {
            assert!((shaped(0.5, 0.0, curve_through(y)) - y).abs() < 0.03);
        }
    }

    #[test]
    fn the_dead_zone_offered_hides_the_drift_and_no_more() {
        assert_eq!(hides(0.0), 0);
        assert_eq!(hides(0.004), 0);
        assert_eq!(hides(0.061), 9);
        assert_eq!(hides(0.9), 40, "never past what the game layer takes");
        assert_eq!(shaped(0.061, hides(0.061) as f32 / 100.0, 1.0), 0.0);
    }

    #[test]
    fn the_thread_wakes_the_window_for_a_move_and_ends_when_dropped() {
        use std::sync::atomic::AtomicUsize;
        let (woke, reads) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (w, r) = (Arc::clone(&woke), Arc::clone(&reads));
        let reader = Reader::reading(
            move || {
                let n = r.fetch_add(1, Ordering::Relaxed);
                // At rest, wandering a little, but for one press.
                Some(Pad { buttons: if n >= 5 { A } else { 0 }, left: (0.05 * (n % 3) as f32, 0.0), ..Pad::default() })
            },
            move || {
                w.fetch_add(1, Ordering::Relaxed);
            },
        );
        for _ in 0..400 {
            if reads.load(Ordering::Relaxed) > 20 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(woke.load(Ordering::Relaxed), 2, "found, then the press: not for the wander");
        assert!(reader.pad().is_some_and(|p| p.down(A)));
        assert_eq!(reader.take(), (A, A));
        assert_eq!(reader.take(), (A, 0), "a press is told once");
        // Drawn, every move counts.
        reader.drawn(true);
        for _ in 0..400 {
            if woke.load(Ordering::Relaxed) > 5 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(woke.load(Ordering::Relaxed) > 5);
        drop(reader);
        std::thread::sleep(Duration::from_millis(60));
        let after = reads.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(reads.load(Ordering::Relaxed), after, "ended");
    }

    #[test]
    fn what_is_held_as_reading_starts_is_no_press() {
        let reader = Reader::reading(|| Some(Pad { buttons: MENU, ..Pad::default() }), || {});
        for _ in 0..400 {
            if reader.pad().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // The button that ended the game's menu does not start it again.
        assert_eq!(reader.take(), (MENU, 0));
    }

    #[test]
    fn the_left_stick_stands_for_the_d_pad_and_does_not_flutter() {
        let at = |x: f32, y: f32| Pad { left: (x, y), ..Pad::default() };
        assert_eq!(at(0.3, 0.1).held(0), 0, "a drifting stick moves nothing");
        assert_eq!((at(0.9, 0.2).held(0), at(-0.9, 0.2).held(0)), (RIGHT, LEFT));
        assert_eq!((at(0.1, 0.8).held(0), at(0.1, -0.8).held(0)), (UP, DOWN));
        // Held at the edge: down stays down until the stick is well back.
        assert_eq!(at(0.0, -0.55).held(0), 0);
        assert_eq!(at(0.0, -0.55).held(DOWN), DOWN);
        assert_eq!(at(0.0, -0.4).held(DOWN), 0);
        assert_eq!(Pad { buttons: A, ..at(0.0, 0.9) }.held(0), A | UP);
    }
}
