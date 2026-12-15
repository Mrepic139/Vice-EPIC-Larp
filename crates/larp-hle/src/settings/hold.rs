//! The frame-rate hold ("Hold my frame rate", `hold_frame_rate`): the
//! decisions of `larp_core::hold` given to the title's options.
//!
//! What it steps, in this order (each one step before any takes a second):
//! the title's options that take a change while it runs, by its own settings
//! manager's set ([`super::hand_over`], as a change made in the menu goes),
//! lowered at most [`Spec::most`] steps from the player's value and never
//! below [`Spec::floor`]; and last, when none of those can step, the render
//! size of the upscaler of ours (`upscaler_mode`). The title takes a render
//! size only at its frame reset, which makes its targets again (a hitch), so
//! that step is asked for only while the F10 menu is open or the title runs
//! no game tick for a second (a load, or its own menus where they stop the
//! tick), not while it is played.
//!
//! Never above the player's value: the steps count down from it, a change of
//! an option in the menu forgets the hold's steps of it ([`changed`]), and
//! switching the hold off gives every option back.
//!
//! The options it steps are on the menu's untested page: their effect on a
//! given card was not measured. The hold judges each step by the frames that
//! follow, and gives the steps back when they do not shorten them
//! (`larp_core::hold`).
//!
//! Locks: [`HOLD`] only under [`super::STATE`] (or alone), never the other
//! way round. [`tick`] takes the settings with a `try_lock` and skips a look
//! when another thread holds them.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use larp_core::hold::{self as decide, Cuts, Governor, Knob, Step, Tuning, feed};
use larp_game::settings::{Target, When};

use super::{Opt, QUEUED, STATE, State, menu_open};

/// An option the hold steps.
struct Spec {
    key: &'static str,
    cuts: Cuts,
    /// The lowest value it steps to.
    floor: f64,
    /// Steps below the player's value, at most.
    most: usize,
    /// Stepped only when no other option can step.
    last: bool,
}

/// The render size's option, the last resort.
const RENDER: &str = "upscaler_mode";

/// The options, in the order of their priority. What each cuts is read
/// from what it draws: the screen-space samples and the volumetrics are the
/// card's work alone; grass and object detail distance draw fewer things,
/// which the title's threads also prepare. The floors keep the picture
/// within the title's own medium range; object detail distance takes one
/// step only, as cutting it further, with other distance cuts, was seen to
/// worsen pacing on Intel Arc (`docs/troubleshooting-and-crashes.md`).
const SPECS: [Spec; 5] = [
    Spec { key: "ssro_sample_count", cuts: Cuts::Card, floor: 2.0, most: 2, last: false },
    Spec { key: "volumetrics_quality", cuts: Cuts::Card, floor: 1.0, most: 2, last: false },
    Spec { key: "grass_lod", cuts: Cuts::Both, floor: 0.5, most: 2, last: false },
    Spec { key: "object_detail_distance", cuts: Cuts::Both, floor: 0.75, most: 1, last: false },
    Spec { key: RENDER, cuts: Cuts::Card, floor: 0.5, most: 1, last: true },
];
const N: usize = SPECS.len();

/// The hold is switched on (the option's value).
static ON: AtomicBool = AtomicBool::new(false);
/// The hold ran at its last look: switched off, it still gives back.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Per option, the value the hold put in place of the player's (f64 bits;
/// [`NONE`] for none), read without a lock by [`super::applying`] and
/// [`super::hand_over`].
static HELD: [AtomicU64; N] = [const { AtomicU64::new(NONE) }; N];
const NONE: u64 = u64::MAX;
/// Per option, the hold held it at some time this run.
static TOUCHED: AtomicU8 = AtomicU8::new(0);
/// Per option, a change of the hold's waits for the hand-over.
static GIVING: AtomicU8 = AtomicU8::new(0);
/// When the last look was (ms of [`clock`]).
static LAST_LOOK: AtomicU64 = AtomicU64::new(0);
/// Lines said, to [`SAY_MOST`] a run.
static SAID: AtomicU32 = AtomicU32::new(0);
const SAY_MOST: u32 = 200;
/// Looks a second, at most: a look takes the settings' lock.
const LOOK_MS: u64 = 100;
/// Looks without a game tick before the title counts as loading.
const QUIET_LOOKS: u32 = 10;

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    Holding,
    NoCap,
    NotLive,
}

struct Hold {
    gov: Governor,
    why: Why,
    fps: u32,
    /// Per option, the values it steps down through from the player's.
    ladders: [Vec<f64>; N],
    /// The render size waits for the menu or a load: `Some(None)` the
    /// player's, `Some(Some(v))` the hold's.
    render_due: Option<Option<f64>>,
    ticks_seen: bool,
    quiet_looks: u32,
}

impl Hold {
    fn new() -> Self {
        Hold {
            gov: Governor::new(Tuning::DEFAULT, 0.0, N),
            why: Why::Holding,
            fps: 0,
            ladders: Default::default(),
            render_due: None,
            ticks_seen: false,
            quiet_looks: 0,
        }
    }
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn index(key: &str) -> Option<usize> {
    SPECS.iter().position(|s| s.key == key)
}

fn held_at(k: usize) -> Option<f64> {
    match HELD[k].load(Relaxed) {
        NONE => None,
        bits => Some(f64::from_bits(bits)),
    }
}

fn set_held(k: usize, value: Option<f64>) {
    HELD[k].store(value.map_or(NONE, f64::to_bits), Relaxed);
    if value.is_some() {
        TOUCHED.fetch_or(1 << k, Relaxed);
    }
}

/// The value the hold put in place of the player's for the option `key`.
pub(super) fn held(key: &str) -> Option<f64> {
    index(key).and_then(held_at)
}

/// Whether the hold held the option `key` at some time this run.
pub(super) fn touched(key: &str) -> bool {
    index(key).is_some_and(|k| TOUCHED.load(Relaxed) & (1 << k) != 0)
}

/// Whether the change of `key` waiting for the hand-over is the hold's (and
/// that it is handed over now).
pub(super) fn handing_over(key: &str) -> bool {
    index(key).is_some_and(|k| GIVING.fetch_and(!(1 << k), Relaxed) & (1 << k) != 0)
}

/// The option's value switched (from the file at the start, or the menu).
pub(super) fn set(on: bool) {
    ON.store(on, Relaxed);
    feed::active(on);
}

/// The player set option `o` in the menu: their value is its ceiling now,
/// and the hold's steps of it are forgotten.
pub(super) fn changed(s: &State, o: usize) {
    let Some(k) = s.opts.get(o).and_then(|o| index(o.def.key)) else {
        return;
    };
    set_held(k, None);
    GIVING.fetch_and(!(1 << k), Relaxed);
    if let Some(h) = HOLD.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        h.gov.forget(k);
        if SPECS[k].key == RENDER {
            h.render_due = None;
        }
    }
}

/// At the frame's ask of the title's settings manager ([`super::asking`]),
/// before the hand-over: a look at the frames, at most every [`LOOK_MS`].
pub(super) fn tick() {
    let on = ON.load(Relaxed);
    if !on && !RUNNING.load(Relaxed) {
        return;
    }
    let now = clock();
    if now.saturating_sub(LAST_LOOK.load(Relaxed)) < LOOK_MS {
        return;
    }
    LAST_LOOK.store(now, Relaxed);
    let mut guard = match STATE.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    let Some(s) = guard.as_mut() else { return };
    let mut hold = HOLD.lock().unwrap_or_else(|e| e.into_inner());
    hold.get_or_insert_with(Hold::new).look(s, on);
}

/// The player's value of `o` (the queued one first): the ceiling of its
/// steps.
fn ceiling(o: &Opt) -> Option<f64> {
    if o.env.is_some() {
        return None;
    }
    o.queued.unwrap_or(o.running).map(|i| o.def.choices[i].value).or(o.title)
}

impl Hold {
    fn look(&mut self, s: &mut State, on: bool) {
        if !on {
            if RUNNING.swap(false, Relaxed) {
                self.release(s, "switched off");
            }
            return;
        }
        if !RUNNING.swap(true, Relaxed) {
            *self = Hold::new();
        }
        let fps = larp_gpu::frame::target_fps();
        let why = if fps == 0 {
            Why::NoCap
        } else if !s.live || s.manager.is_none() {
            Why::NotLive
        } else {
            Why::Holding
        };
        if why != self.why || fps != self.fps {
            self.why = why;
            self.fps = fps;
            match why {
                Why::Holding => say(format_args!("aiming at {fps} fps")),
                Why::NoCap => say(format_args!("no frame-rate cap, nothing to aim at")),
                Why::NotLive => say(format_args!("the title's settings do not change while it runs in this build")),
            }
        }
        let (sample, ticks) = feed::take();
        if why != Why::Holding {
            if self.gov.held() > 0 || self.render_due.is_some() || HELD.iter().any(|h| h.load(Relaxed) != NONE) {
                self.release(s, "nothing to aim at");
            }
            return;
        }
        let budget = 1e6 / f64::from(fps);
        feed::budget(budget as u32);
        let knobs = self.knobs(s);
        if ticks > 0 {
            self.ticks_seen = true;
            self.quiet_looks = 0;
        } else {
            self.quiet_looks = self.quiet_looks.saturating_add(1);
        }
        let menu = menu_open();
        let loading = self.ticks_seen && self.quiet_looks >= QUIET_LOOKS;
        if menu || loading {
            self.ask_render(s, if menu { "the menu is open" } else { "no game tick for a second: a load or the title's menu" });
        }
        // Frames of the menu, of the title's own menus and of its loads are
        // not judged, nor, with its ticks counted, those before the first
        // (the start's videos and first load).
        if menu || (ticks == 0 && (self.ticks_seen || feed::counts_ticks())) {
            return;
        }
        self.gov.set_budget(budget);
        let step = self.gov.sample(sample, &knobs);
        let moved = self.follow(s);
        if let Some(step) = step {
            decide::counted(step);
            self.say_step(step, &moved);
        }
    }

    /// The options as they stand: the values each steps down through from
    /// the player's ([`Hold::ladders`]), for the governor.
    fn knobs(&mut self, s: &State) -> [Knob; N] {
        let render_on = larp_gpu::dlss::live()
            && !s.opts.iter().any(|o| o.def.target == Target::Upscaler && o.written() == Some(0.0));
        std::array::from_fn(|k| {
            let spec = &SPECS[k];
            let ladder = s.opts.iter().find(|o| o.def.key == spec.key).and_then(|o| {
                let usable = if spec.key == RENDER {
                    render_on && o.when(s.live) == When::Reset
                } else {
                    o.when(s.live) == When::Now && o.def.target.in_block()
                };
                let from = if spec.key == RENDER && o.env.is_none() {
                    // The layer's own default when the player left it.
                    Some(o.written().unwrap_or(super::RENDER_SCALE))
                } else {
                    // With none of the player's, the title's at the draw scale.
                    ceiling(o).map(|v| super::draw_scaled(&s.opts, o, v))
                };
                let from = from.filter(|&v| usable && o.def.title_only_choice(v).is_none())?;
                Some(decide::ladder(o.def.choices.iter().map(|c| c.value), from, spec.floor, spec.most))
            });
            self.ladders[k] = ladder.unwrap_or_default();
            Knob { cuts: spec.cuts, steps: self.ladders[k].len().min(u8::MAX as usize) as u8, last: spec.last }
        })
    }

    /// Each option at the value of the governor's level of it: a changed
    /// one queued for the title's settings manager, the render size kept
    /// for the menu or a load. What moved, for the log.
    fn follow(&mut self, s: &mut State) -> Vec<String> {
        let mut moved = Vec::new();
        for (k, spec) in SPECS.iter().enumerate() {
            let level = usize::from(self.gov.level(k));
            let want = level.checked_sub(1).and_then(|l| self.ladders[k].get(l).copied());
            let Some(o) = s.opts.iter_mut().find(|o| o.def.key == spec.key) else { continue };
            if spec.key == RENDER {
                let now = self.render_due.unwrap_or_else(|| held_at(k));
                if now != want {
                    self.render_due = Some(want);
                    moved.push(format!("{} {} -> {} at the next menu or load", spec.key, text(o, now), text(o, want)));
                }
                continue;
            }
            let was = held_at(k);
            if was == want {
                continue;
            }
            set_held(k, want);
            moved.push(format!("{} {} -> {}", spec.key, text(o, was), text(o, want)));
            o.queued.get_or_insert(o.running);
            GIVING.fetch_or(1 << k, Relaxed);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
        }
        moved
    }

    /// The render size the hold keeps, asked for now (the title takes it at
    /// the frame reset this asks for).
    fn ask_render(&mut self, s: &State, when: &str) {
        let Some(due) = self.render_due.take() else { return };
        let Some(k) = index(RENDER) else { return };
        let Some(o) = s.opts.iter().find(|o| o.def.key == RENDER) else { return };
        let was = held_at(k);
        set_held(k, due);
        if was == due {
            return;
        }
        super::ours(o.def.target, due.or_else(|| o.written()));
        say(format_args!("render size {} -> {} ({when})", text(o, was), text(o, due)));
    }

    /// Every option back at the player's value.
    fn release(&mut self, s: &mut State, why: &str) {
        let any = self.gov.release();
        self.follow(s);
        self.ask_render(s, why);
        if any {
            say(format_args!("every option back at yours ({why})"));
        }
    }

    fn say_step(&self, step: Step, moved: &[String]) {
        let frames = self.gov.smoothed_us().map_or_else(String::new, |us| {
            format!("; frames {:.1} ms against {:.1} ms", us / 1000.0, self.gov.budget_us() / 1000.0)
        });
        let card = self.gov.card_busy().map_or_else(String::new, |b| format!(", the card {b:.0}% busy"));
        let what = moved.join(", ");
        let kind = match step {
            Step::Down(_) => "down",
            Step::Up(_) => "up",
            Step::GaveUp => "gave up, the steps did not shorten the frames; resting",
        };
        say(format_args!("{kind}: {what}{frames}{card}"));
    }
}

/// A value of `o` the hold put in, or the player's, for the log.
fn text(o: &Opt, v: Option<f64>) -> String {
    v.map_or_else(|| "yours".to_owned(), |v| o.number(v))
}

/// One line of the log, [`SAY_MOST`] a run.
fn say(what: std::fmt::Arguments<'_>) {
    let n = SAID.fetch_add(1, Relaxed);
    if n < SAY_MOST {
        tracing::info!("frame-rate hold: {what}");
    } else if n == SAY_MOST {
        tracing::info!("frame-rate hold: further steps are only counted (the run's frame-time line)");
    }
}

/// How the hold stands, for its row of the menu.
pub(super) fn status() -> String {
    if !ON.load(Relaxed) {
        return String::new();
    }
    let Ok(guard) = HOLD.try_lock() else { return String::new() };
    let Some(h) = guard.as_ref() else {
        return "Starts with the title's frames.".to_owned();
    };
    match h.why {
        Why::NoCap => "Needs a frame-rate cap to aim at.".to_owned(),
        Why::NotLive => "The title's settings do not change while it runs in this build: nothing to step.".to_owned(),
        Why::Holding if h.gov.resting() => {
            format!("Aiming at {} fps; resting, as its last steps did not shorten the frames.", h.fps)
        }
        Why::Holding => match h.gov.held() {
            0 => format!("Aiming at {} fps; nothing lowered.", h.fps),
            1 => format!("Aiming at {} fps; one step lower.", h.fps),
            n => format!("Aiming at {} fps; {n} steps lower.", h.fps),
        },
    }
}

/// The line for the row of an option the hold has lowered.
pub(super) fn row_status(o: &Opt) -> Option<String> {
    let v = held(o.def.key)?;
    let shown = super::display_choice(o.def.target, &o.number(v));
    Some(format!("Lowered to {shown} by Hold my frame rate."))
}

#[cfg(test)]
mod tests {
    use super::{RENDER, SPECS};
    use larp_game::settings::SETTINGS;

    #[test]
    fn every_option_the_hold_steps_is_one_with_its_floor_among_its_choices() {
        for spec in &SPECS {
            let s = SETTINGS.iter().find(|s| s.key == spec.key).unwrap_or_else(|| panic!("{} is no option", spec.key));
            assert!(s.choices.iter().any(|c| (c.value - spec.floor).abs() < 1e-4), "{}", spec.key);
            assert!(spec.most >= 1);
        }
        // The render size alone is the last resort.
        assert!(SPECS.iter().all(|s| s.last == (s.key == RENDER)));
    }
}
