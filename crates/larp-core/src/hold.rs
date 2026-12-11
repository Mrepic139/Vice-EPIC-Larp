//! The frame-rate hold ("Hold my frame rate", `hold_frame_rate` in the F10
//! menu and `settings.ini`): what it measures and what it decides, as plain
//! code with no game in it, so that it is tested here. `larp_hle`'s
//! `settings::hold` gives the decisions to the title's live options.
//!
//! What it measures ([`feed`], fed by `larp_gpu` only while the hold is on):
//! the time between the title's presents, how long the title's frames waited
//! on larp's frame clock (time they had to spare), and the card's busy share
//! of the last second (larp's card clock). The budget is the frame-rate cap:
//! one title frame every 1/cap of a second.
//!
//! What it decides ([`Governor::sample`]), one step at a time:
//! - down, one option a step cheaper, when the smoothed frame time stayed
//!   above the budget by more than [`Tuning::over`] for [`Tuning::down_after`]
//!   seconds of frames;
//! - up, the last step taken undone, when the smoothed frame time stayed
//!   within [`Tuning::on`] of the budget, with room to spare on the side that
//!   step cut, for [`Tuning::up_after`] seconds; a step down that comes within
//!   [`Tuning::bounce`] of a step up doubles that wait (at most
//!   [`Tuning::up_after_most`]), and one that comes later puts it back, so
//!   frames at the edge of the budget step ever more rarely;
//! - never two steps closer together than [`Tuning::dwell`].
//!
//! Between the two marks neither timer moves (hysteresis). Frames longer than
//! [`Tuning::hitch`] budgets (a pipeline compiled, a load) count for nothing:
//! no option makes them shorter.
//!
//! Which option steps: one that cuts what held the frame. With the card at its
//! limit ([`Tuning::card_limit`] busy) any of them; with the card not at its
//! limit the processor's side held it, and only an option that also cuts work
//! there steps. Options take turns (each one step before any takes a second),
//! and an option marked [`Knob::last`] steps only when no other can.
//!
//! Bounds: each option's steps are counted from the player's own value, at
//! most [`Knob::steps`] of them; the hold never raises an option above the
//! player's value, and [`Governor::release`] gives every one back.
//!
//! Steps that do not help: a step down after which the smoothed frame time is
//! no shorter when the next one is due counts as useless; after
//! [`Tuning::useless`] in a row the hold gives every step back and takes none
//! for [`Tuning::rest`] seconds. Such a limit is one no option moves: the
//! display's refresh under a higher cap, the title's own pacing, an option
//! that changes nothing on the card it runs on. Each give-up in a row doubles
//! the rest (to at most [`MOST_REST_DOUBLINGS`] doublings), so a limit that
//! stays is not stepped against every two minutes all evening; frames back on
//! budget, a new budget or a release start the count again.
//!
//! The numbers of [`Tuning::DEFAULT`] are starting points chosen for these
//! rules, not results of a measured run.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

/// What held the title's frame, as far as larp can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The card was at its limit.
    Card,
    /// The card had room: the title's threads, or larp's own work on the
    /// processor, set the pace.
    Processor,
    /// There is no card clock in this run.
    Unknown,
}

/// What a step of an option cuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cuts {
    /// The card's work only.
    Card,
    /// The card's and the processor's (fewer or simpler things drawn).
    Both,
}

/// An option the hold can step, as it stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Knob {
    pub cuts: Cuts,
    /// The steps below the player's value it has (0: none, it cannot step).
    pub steps: u8,
    /// Stepped only when no other option can step.
    pub last: bool,
}

/// What [`feed`] counted since the last [`feed::take`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// The title's frames, hitches left out, and their time together (µs).
    pub frames: u32,
    pub frame_us: u64,
    /// Frames longer than [`Tuning::hitch`] budgets.
    pub hitches: u32,
    /// How long the title's frames waited on larp's frame clock (µs).
    pub waited_us: u64,
    /// The card's busy share of the last second counted (percent).
    pub card_busy: Option<f32>,
}

/// What a sample decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Option `k` one step cheaper.
    Down(usize),
    /// Option `k` one step back towards the player's value.
    Up(usize),
    /// The last steps did not shorten the frame: every option is back at the
    /// player's value, and none steps for [`Tuning::rest`] seconds.
    GaveUp,
}

/// The rules' numbers (module comment). Times are seconds of the title's
/// frames, not of the wall clock: a frame shown counts its own time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Over the budget: the smoothed frame time above budget × (1 + over).
    pub over: f64,
    /// On the budget: at or below budget × (1 + on).
    pub on: f64,
    /// The smoothing's time constant.
    pub smooth: f64,
    pub down_after: f64,
    pub up_after: f64,
    pub up_after_most: f64,
    pub dwell: f64,
    pub bounce: f64,
    /// The card's busy share (percent) from which it held the frame, and
    /// below which it has room to spare.
    pub card_limit: f32,
    pub card_room: f32,
    /// The share of the budget the title's frames must wait on larp's frame
    /// clock for the processor's side to have room to spare.
    pub spare: f64,
    /// A frame longer than this many budgets is a hitch.
    pub hitch: f64,
    /// Useless steps down in a row before the hold gives up, and how long it
    /// rests then.
    pub useless: u32,
    pub rest: f64,
    /// Frames are not judged until this long after the hold starts or the
    /// budget changes.
    pub warm: f64,
}

impl Tuning {
    pub const DEFAULT: Tuning = Tuning {
        over: 0.05,
        on: 0.02,
        smooth: 0.3,
        down_after: 1.0,
        up_after: 6.0,
        up_after_most: 96.0,
        dwell: 2.0,
        bounce: 15.0,
        card_limit: crate::frametimes::AT_LIMIT as f32,
        card_room: 80.0,
        spare: 0.10,
        hitch: 4.0,
        useless: 2,
        rest: 120.0,
        warm: 10.0,
    };
}

/// The most times a give-up in a row doubles [`Tuning::rest`]: 16 rests,
/// 32 minutes at the default.
pub const MOST_REST_DOUBLINGS: u32 = 4;

/// The hold's decisions over a run of samples (module comment).
#[derive(Clone, Debug)]
pub struct Governor {
    tuning: Tuning,
    budget_us: f64,
    /// Per option, the steps it is below the player's value.
    levels: Vec<u8>,
    /// The steps taken down and not undone, the latest last.
    stack: Vec<usize>,
    smoothed_us: Option<f64>,
    /// The smoothed share of the budget the frames waited on larp's clock.
    spare: Option<f64>,
    card_busy: Option<f32>,
    warm_s: f64,
    over_s: f64,
    room_s: f64,
    since_step: f64,
    since_up: f64,
    up_after: f64,
    resting: f64,
    /// The smoothed frame time at the last step down, by which that step
    /// is judged when the next is due.
    judged: Option<f64>,
    useless: u32,
    /// Give-ups since the frames were last on budget (module comment).
    gave_up: u32,
}

impl Governor {
    /// A governor for `knobs` options and a budget of `budget_us` a frame.
    pub fn new(tuning: Tuning, budget_us: f64, knobs: usize) -> Self {
        Governor {
            tuning,
            budget_us,
            levels: vec![0; knobs],
            stack: Vec::new(),
            smoothed_us: None,
            spare: None,
            card_busy: None,
            warm_s: 0.0,
            over_s: 0.0,
            room_s: 0.0,
            since_step: f64::INFINITY,
            since_up: f64::INFINITY,
            up_after: tuning.up_after,
            resting: 0.0,
            judged: None,
            useless: 0,
            gave_up: 0,
        }
    }

    pub fn budget_us(&self) -> f64 {
        self.budget_us
    }

    /// The budget changed (the player changed the cap): the frames are
    /// judged anew after a warm-up; the steps taken stay.
    pub fn set_budget(&mut self, budget_us: f64) {
        if budget_us == self.budget_us {
            return;
        }
        self.budget_us = budget_us;
        self.gave_up = 0;
        self.restart();
    }

    /// The steps option `k` is below the player's value.
    pub fn level(&self, k: usize) -> u8 {
        self.levels.get(k).copied().unwrap_or(0)
    }

    /// The steps taken and not undone, all options together.
    pub fn held(&self) -> usize {
        self.stack.len()
    }

    /// The smoothed frame time (µs), once a frame was seen.
    pub fn smoothed_us(&self) -> Option<f64> {
        self.smoothed_us
    }

    /// What held the frame as the last sample said.
    pub fn side(&self) -> Side {
        match self.card_busy {
            None => Side::Unknown,
            Some(b) if b >= self.tuning.card_limit => Side::Card,
            Some(_) => Side::Processor,
        }
    }

    /// The card's busy share the last sample said.
    pub fn card_busy(&self) -> Option<f32> {
        self.card_busy
    }

    /// Whether the hold rests after giving up.
    pub fn resting(&self) -> bool {
        self.resting > 0.0
    }

    /// The player set option `k` themselves: their new value is its ceiling,
    /// and the hold's steps of it are forgotten.
    pub fn forget(&mut self, k: usize) {
        if let Some(level) = self.levels.get_mut(k) {
            *level = 0;
        }
        self.stack.retain(|&s| s != k);
        self.judged = None;
    }

    /// Every option back at the player's value (the hold switched off);
    /// whether any was below it.
    pub fn release(&mut self) -> bool {
        let any = !self.stack.is_empty();
        self.levels.iter_mut().for_each(|l| *l = 0);
        self.stack.clear();
        self.up_after = self.tuning.up_after;
        self.resting = 0.0;
        self.useless = 0;
        self.gave_up = 0;
        self.restart();
        any
    }

    /// The timers and the smoothing from nothing, after a warm-up.
    fn restart(&mut self) {
        self.smoothed_us = None;
        self.spare = None;
        self.warm_s = 0.0;
        self.over_s = 0.0;
        self.room_s = 0.0;
        self.judged = None;
    }

    /// Whether the side that a step of `cuts` relieves has room to spare.
    fn room_for(&self, cuts: Cuts) -> bool {
        let spare = self.spare.is_some_and(|s| s >= self.tuning.spare);
        let card = self.card_busy.map(|b| b < self.tuning.card_room);
        match cuts {
            Cuts::Card => card.unwrap_or(spare),
            Cuts::Both => card.unwrap_or(true) && spare,
        }
    }

    /// One sample of frames: what to change, if anything. `knobs` are the
    /// options as they stand, in the order of their priority.
    pub fn sample(&mut self, s: Sample, knobs: &[Knob]) -> Option<Step> {
        self.levels.resize(knobs.len(), 0);
        // An option that has fewer steps than it is held at (its ceiling
        // was lowered): held at its last.
        for (k, knob) in knobs.iter().enumerate() {
            while self.levels[k] > knob.steps {
                self.levels[k] -= 1;
                if let Some(at) = self.stack.iter().rposition(|&x| x == k) {
                    self.stack.remove(at);
                }
            }
        }
        if s.card_busy.is_some() {
            self.card_busy = s.card_busy;
        }
        if s.frames == 0 || s.frame_us == 0 || self.budget_us <= 0.0 {
            return None;
        }
        let t = self.tuning;
        let dt = s.frame_us as f64 / 1e6;
        let mean = s.frame_us as f64 / f64::from(s.frames);
        let blend = 1.0 - (-dt / t.smooth).exp();
        let v = match self.smoothed_us {
            Some(old) => old + blend * (mean - old),
            None => mean,
        };
        self.smoothed_us = Some(v);
        let waited = (s.waited_us as f64 / f64::from(s.frames + s.hitches) / self.budget_us).min(1.0);
        self.spare = Some(match self.spare {
            Some(old) => old + blend * (waited - old),
            None => waited,
        });
        if self.warm_s < t.warm {
            self.warm_s += dt;
            return None;
        }
        self.since_step += dt;
        self.since_up += dt;
        self.resting = (self.resting - dt).max(0.0);

        let over = v > self.budget_us * (1.0 + t.over);
        let on = v <= self.budget_us * (1.0 + t.on);
        if over {
            self.over_s += dt;
        } else if on {
            // On budget: the steps so far did their part.
            self.over_s = 0.0;
            self.judged = None;
            self.useless = 0;
            self.gave_up = 0;
        }
        let room = on && self.stack.last().is_some_and(|&k| knobs.get(k).is_some_and(|n| self.room_for(n.cuts)));
        self.room_s = if room { self.room_s + dt } else { 0.0 };

        if self.since_step < t.dwell {
            return None;
        }
        if self.over_s >= t.down_after && self.resting == 0.0 {
            if let Some(before) = self.judged.take() {
                if v >= before {
                    self.useless += 1;
                } else {
                    self.useless = 0;
                }
                if self.useless >= t.useless {
                    self.levels.iter_mut().for_each(|l| *l = 0);
                    self.stack.clear();
                    self.useless = 0;
                    self.resting = t.rest * f64::from(1u32 << self.gave_up.min(MOST_REST_DOUBLINGS));
                    self.gave_up = self.gave_up.saturating_add(1);
                    self.up_after = t.up_after;
                    self.over_s = 0.0;
                    self.room_s = 0.0;
                    self.since_step = 0.0;
                    return Some(Step::GaveUp);
                }
            }
            let Some(k) = next_down(&self.levels, knobs, self.side()) else {
                // Every option that would help is at its last step.
                return None;
            };
            self.levels[k] += 1;
            self.stack.push(k);
            self.up_after = if self.since_up < t.bounce { (self.up_after * 2.0).min(t.up_after_most) } else { t.up_after };
            self.judged = Some(v);
            self.over_s = 0.0;
            self.room_s = 0.0;
            self.since_step = 0.0;
            return Some(Step::Down(k));
        }
        if self.room_s >= self.up_after
            && let Some(k) = self.stack.pop()
        {
            self.levels[k] -= 1;
            self.room_s = 0.0;
            self.over_s = 0.0;
            self.since_step = 0.0;
            self.since_up = 0.0;
            self.judged = None;
            return Some(Step::Up(k));
        }
        None
    }
}

/// The option to step down next for a frame held by `side`: among those that
/// cut that side's work and have a step left, the one held the fewest steps,
/// the first in priority among equals; an option marked last only when no
/// other can.
pub fn next_down(levels: &[u8], knobs: &[Knob], side: Side) -> Option<usize> {
    let can = |k: usize, last: bool| {
        let n = &knobs[k];
        n.last == last && levels.get(k).copied().unwrap_or(0) < n.steps && (side == Side::Card || n.cuts == Cuts::Both)
    };
    [false, true].into_iter().find_map(|last| {
        (0..knobs.len()).filter(|&k| can(k, last)).min_by_key(|&k| (levels.get(k).copied().unwrap_or(0), k))
    })
}

/// The values an option steps down through from the player's value `from`:
/// its choices below `from`, highest first, none below `floor`, at most
/// `most` of them. For an option whose lower values cost less.
pub fn ladder(choices: impl IntoIterator<Item = f64>, from: f64, floor: f64, most: usize) -> Vec<f64> {
    const EPS: f64 = 1e-4;
    let mut below: Vec<f64> = choices.into_iter().filter(|&c| c < from - EPS && c > floor - EPS).collect();
    below.sort_by(|a, b| b.total_cmp(a));
    below.dedup_by(|a, b| (*a - *b).abs() < EPS);
    below.truncate(most);
    below
}

/// Whether a frame of `us` is a hitch against a budget of `budget_us`.
pub fn is_hitch(us: u32, budget_us: u32, hitch: f64) -> bool {
    budget_us > 0 && f64::from(us) > f64::from(budget_us) * hitch
}

/// The run's steps, for the frame-time line ([`report`]): whether the hold
/// was on at all, and its steps down, up and give-ups.
static WAS_ON: AtomicBool = AtomicBool::new(false);
static DOWNS: AtomicU64 = AtomicU64::new(0);
static UPS: AtomicU64 = AtomicU64::new(0);
static GAVE_UP: AtomicU64 = AtomicU64::new(0);

/// A step was taken (for the run's line).
pub fn counted(step: Step) {
    match step {
        Step::Down(_) => &DOWNS,
        Step::Up(_) => &UPS,
        Step::GaveUp => &GAVE_UP,
    }
    .fetch_add(1, Relaxed);
}

/// The hold's part of the whole run's frame-time line, if it was on.
pub fn report() -> Option<String> {
    WAS_ON.load(Relaxed).then(|| report_text(DOWNS.load(Relaxed), UPS.load(Relaxed), GAVE_UP.load(Relaxed)))
}

fn report_text(downs: u64, ups: u64, gave_up: u64) -> String {
    let mut text = format!("frame-rate hold on: {downs} steps down, {ups} up");
    match gave_up {
        0 => {}
        1 => text.push_str(", gave up once"),
        n => text.push_str(&format!(", gave up {n} times")),
    }
    text
}

/// What the hold measures, counted by `larp_gpu` where it happens, only
/// while the hold is on ([`feed::active`]): a present costs one atomic load
/// when it is off, two or three atomic adds when it is on.
pub mod feed {
    use super::*;

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// Frames (above [`SHIFT`]) and their microseconds (below) in one word,
    /// so a take never splits a frame from its time.
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    const SHIFT: u32 = 40;
    static HITCHES: AtomicU32 = AtomicU32::new(0);
    static WAITED_US: AtomicU64 = AtomicU64::new(0);
    /// The card's busy share of the last second (f32 bits), NaN for none
    /// since the last take.
    static BUSY: AtomicU32 = AtomicU32::new(NONE);
    const NONE: u32 = 0x7FC0_0000;
    static BUDGET_US: AtomicU32 = AtomicU32::new(0);
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static TICKS_HOOKED: AtomicBool = AtomicBool::new(false);

    /// The hold is on (`true`) or off: counting starts or stops.
    pub fn active(on: bool) {
        ACTIVE.store(on, Relaxed);
        if on {
            super::WAS_ON.store(true, Relaxed);
        }
    }

    pub fn is_active() -> bool {
        ACTIVE.load(Relaxed)
    }

    /// The budget a frame has (µs), for telling hitches.
    pub fn budget(us: u32) {
        BUDGET_US.store(us, Relaxed);
    }

    /// The title presented a frame `us` after the one before.
    pub fn presented(us: u32) {
        if !ACTIVE.load(Relaxed) {
            return;
        }
        if is_hitch(us, BUDGET_US.load(Relaxed), Tuning::DEFAULT.hitch) {
            HITCHES.fetch_add(1, Relaxed);
        } else {
            FRAMES.fetch_add((1 << SHIFT) | u64::from(us), Relaxed);
        }
    }

    /// A title frame waited `us` on larp's frame clock.
    pub fn waited(us: u64) {
        if us > 0 && ACTIVE.load(Relaxed) {
            WAITED_US.fetch_add(us, Relaxed);
        }
    }

    /// The card was `percent` busy over the last second.
    pub fn card_busy(percent: f64) {
        if ACTIVE.load(Relaxed) && percent.is_finite() {
            BUSY.store((percent.clamp(0.0, 100.0) as f32).to_bits(), Relaxed);
        }
    }

    /// The title's game tick is hooked: [`game_ticked`] will count, so
    /// frames before the first tick (the start, its videos and first load)
    /// are not the game's.
    pub fn ticks_hooked() {
        TICKS_HOOKED.store(true, Relaxed);
    }

    /// Whether [`ticks_hooked`] was said.
    pub fn counts_ticks() -> bool {
        TICKS_HOOKED.load(Relaxed)
    }

    /// The title ran a game tick (it is in the game, not in its menus or
    /// loading).
    pub fn game_ticked() {
        if ACTIVE.load(Relaxed) {
            TICKS.fetch_add(1, Relaxed);
        }
    }

    /// What was counted since the last take, and the game ticks.
    pub fn take() -> (Sample, u64) {
        let frames = FRAMES.swap(0, Relaxed);
        let busy = f32::from_bits(BUSY.swap(NONE, Relaxed));
        let sample = Sample {
            frames: (frames >> SHIFT) as u32,
            frame_us: frames & ((1 << SHIFT) - 1),
            hitches: HITCHES.swap(0, Relaxed),
            waited_us: WAITED_US.swap(0, Relaxed),
            card_busy: busy.is_finite().then_some(busy),
        };
        (sample, TICKS.swap(0, Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: f64 = 1e6 / 120.0;

    fn knob(cuts: Cuts, steps: u8) -> Knob {
        Knob { cuts, steps, last: false }
    }

    /// The test's options: two that cut the card's work, two that cut both,
    /// one last (the render size), each two steps (the last one).
    fn knobs() -> Vec<Knob> {
        vec![
            knob(Cuts::Card, 2),
            knob(Cuts::Card, 2),
            knob(Cuts::Both, 2),
            knob(Cuts::Both, 2),
            Knob { cuts: Cuts::Card, steps: 1, last: true },
        ]
    }

    /// Frames of `ms` for `secs` seconds, the card `busy`, the frames
    /// waiting `waited` of the budget, one sample a frame as the hold takes
    /// them: the steps decided.
    fn run(g: &mut Governor, knobs: &[Knob], ms: f64, secs: f64, busy: Option<f32>, waited: f64) -> Vec<Step> {
        let us = (ms * 1000.0) as u64;
        let frames = (secs * 1e6 / us as f64).ceil() as usize;
        (0..frames)
            .filter_map(|_| {
                let s = Sample {
                    frames: 1,
                    frame_us: us,
                    hitches: 0,
                    waited_us: (waited * BUDGET) as u64,
                    card_busy: busy,
                };
                g.sample(s, knobs)
            })
            .collect()
    }

    /// A governor past its warm-up, at a 120 fps budget.
    fn warmed(knobs: &[Knob]) -> Governor {
        let mut g = Governor::new(Tuning::DEFAULT, BUDGET, knobs.len());
        assert!(run(&mut g, knobs, 8.333, Tuning::DEFAULT.warm + 0.1, Some(70.0), 0.2).is_empty());
        g
    }

    /// Frames of `ms` until a step is decided or `most` seconds went by: the
    /// step and the seconds of frames it took.
    fn until_step(g: &mut Governor, knobs: &[Knob], ms: f64, most: f64, busy: Option<f32>, waited: f64) -> (Option<Step>, f64) {
        let us = (ms * 1000.0) as u64;
        let mut secs = 0.0;
        while secs < most {
            secs += us as f64 / 1e6;
            let s = Sample { frames: 1, frame_us: us, hitches: 0, waited_us: (waited * BUDGET) as u64, card_busy: busy };
            if let Some(step) = g.sample(s, knobs) {
                return (Some(step), secs);
            }
        }
        (None, secs)
    }

    #[test]
    fn frames_on_budget_take_no_step() {
        let k = knobs();
        let mut g = warmed(&k);
        assert!(run(&mut g, &k, 8.333, 120.0, Some(70.0), 0.2).is_empty());
        assert!(run(&mut g, &k, 8.4, 120.0, Some(99.0), 0.0).is_empty());
        assert_eq!(g.held(), 0);
    }

    #[test]
    fn nothing_is_judged_during_the_warm_up() {
        let k = knobs();
        let mut g = Governor::new(Tuning::DEFAULT, BUDGET, k.len());
        assert!(run(&mut g, &k, 12.0, Tuning::DEFAULT.warm - 0.5, Some(99.0), 0.0).is_empty());
        // Past it, the long frames step.
        assert!(!run(&mut g, &k, 12.0, 3.0, Some(99.0), 0.0).is_empty());
    }

    #[test]
    fn over_budget_steps_down_after_its_time_and_one_step_a_dwell() {
        let k = knobs();
        let t = Tuning::DEFAULT;
        let mut g = warmed(&k);
        // Over budget: the first step after down_after (and the smoothing's
        // short lag), not before.
        let (step, secs) = until_step(&mut g, &k, 10.0, 10.0, Some(99.0), 0.0);
        assert_eq!(step, Some(Step::Down(0)));
        assert!(secs >= t.down_after && secs < t.down_after + 0.5, "{secs}");
        // Still over: the next no sooner than a dwell after it.
        let (step, secs) = until_step(&mut g, &k, 9.9, 10.0, Some(99.0), 0.0);
        assert_eq!(step, Some(Step::Down(1)));
        assert!(secs >= t.dwell && secs < t.dwell + 0.5, "{secs}");
        // Short frames for a moment do not keep the next step from coming.
        let (step, _) = until_step(&mut g, &k, 9.8, 10.0, Some(99.0), 0.0);
        assert_eq!(step, Some(Step::Down(2)));
    }

    #[test]
    fn between_the_marks_nothing_moves() {
        let k = knobs();
        let mut g = warmed(&k);
        // 3% over: above "on" (2%), below "over" (5%).
        let between = BUDGET * 1.03 / 1000.0;
        assert!(run(&mut g, &k, between, 300.0, Some(99.0), 0.0).is_empty());
        // Taken down once, the same frames neither step further nor back.
        assert_eq!(run(&mut g, &k, 10.0, 1.2, Some(99.0), 0.0), vec![Step::Down(0)]);
        assert!(run(&mut g, &k, between, 300.0, Some(10.0), 0.5).is_empty());
        assert_eq!(g.held(), 1);
    }

    #[test]
    fn the_card_at_its_limit_steps_every_option_in_turns_and_the_processor_only_those_that_cut_its_work() {
        let k = knobs();
        let order = |busy: f32| {
            let mut g = warmed(&k);
            let mut steps = Vec::new();
            let mut ms = 12.0;
            for _ in 0..20 {
                steps.extend(run(&mut g, &k, ms, 2.5, Some(busy), 0.0));
                ms -= 0.05;
            }
            steps
        };
        // Each one step before any takes a second; the last one when no other can.
        use Step::Down;
        assert_eq!(order(99.0), vec![Down(0), Down(1), Down(2), Down(3), Down(0), Down(1), Down(2), Down(3), Down(4)]);
        assert_eq!(order(60.0), vec![Down(2), Down(3), Down(2), Down(3)]);
    }

    #[test]
    fn no_card_clock_steps_only_options_that_cut_both() {
        let k = knobs();
        let g = warmed(&k);
        assert_eq!(g.side(), Side::Processor);
        let mut g2 = Governor::new(Tuning::DEFAULT, BUDGET, k.len());
        run(&mut g2, &k, 8.333, Tuning::DEFAULT.warm + 0.1, None, 0.2);
        assert_eq!(g2.side(), Side::Unknown);
        assert_eq!(run(&mut g2, &k, 11.0, 1.2, None, 0.0), vec![Step::Down(2)]);
    }

    #[test]
    fn steps_stop_at_each_options_floor_and_never_pass_it() {
        let k = knobs();
        let mut g = warmed(&k);
        let mut ms = 14.0;
        let mut downs = 0;
        for _ in 0..40 {
            downs += run(&mut g, &k, ms, 2.5, Some(99.0), 0.0).len();
            ms -= 0.05;
        }
        let most: usize = k.iter().map(|n| usize::from(n.steps)).sum();
        assert_eq!(downs, most);
        for (i, n) in k.iter().enumerate() {
            assert_eq!(g.level(i), n.steps, "option {i}");
        }
        // An option with no step left (the player's value at its floor) is never stepped.
        let mut fixed = knobs();
        fixed[0].steps = 0;
        assert_eq!(next_down(&[0, 0, 0, 0, 0], &fixed, Side::Card), Some(1));
    }

    #[test]
    fn room_undoes_the_last_step_first_and_never_rises_above_the_players_value() {
        let k = knobs();
        let mut g = warmed(&k);
        run(&mut g, &k, 10.0, 1.2, Some(99.0), 0.0);
        run(&mut g, &k, 9.9, 2.6, Some(99.0), 0.0);
        assert_eq!((g.level(0), g.level(1)), (1, 1));
        // On budget, the card with room: option 1 (stepped last) first.
        let up = run(&mut g, &k, 8.333, Tuning::DEFAULT.up_after + 1.0, Some(50.0), 0.2);
        assert_eq!(up, vec![Step::Up(1)]);
        let up = run(&mut g, &k, 8.333, Tuning::DEFAULT.up_after + 3.0, Some(50.0), 0.2);
        assert_eq!(up, vec![Step::Up(0)]);
        // Back at the player's values: nothing more to raise, however long.
        assert!(run(&mut g, &k, 8.333, 300.0, Some(10.0), 0.9).is_empty());
        assert_eq!((g.level(0), g.level(1), g.held()), (0, 0, 0));
    }

    #[test]
    fn no_room_on_the_side_a_step_cut_keeps_it() {
        let k = knobs();
        let mut g = warmed(&k);
        assert_eq!(run(&mut g, &k, 10.0, 1.2, Some(70.0), 0.0), vec![Step::Down(2)]);
        // On budget but the frames never wait on the clock: no room on the
        // processor's side, so the option that cuts it stays down.
        assert!(run(&mut g, &k, 8.333, 120.0, Some(50.0), 0.0).is_empty());
        // With time to spare it comes back.
        assert_eq!(run(&mut g, &k, 8.333, Tuning::DEFAULT.up_after + 1.0, Some(50.0), 0.2), vec![Step::Up(2)]);
        // A card-only step needs the card to have room.
        assert_eq!(run(&mut g, &k, 10.0, 2.5, Some(99.0), 0.0), vec![Step::Down(0)]);
        assert!(run(&mut g, &k, 8.333, 120.0, Some(85.0), 0.5).is_empty());
    }

    #[test]
    fn a_step_down_soon_after_a_step_up_doubles_the_wait_before_the_next_rise() {
        let k = knobs();
        let t = Tuning::DEFAULT;
        let mut g = warmed(&k);
        let over = |g: &mut Governor| until_step(g, &k, 10.0, 10.0, Some(99.0), 0.0).0;
        let rise = |g: &mut Governor| until_step(g, &k, 8.333, 300.0, Some(50.0), 0.2);
        assert_eq!(over(&mut g), Some(Step::Down(0)));
        // On budget with room: the rise after up_after (and the smoothing's lag).
        let (step, secs) = rise(&mut g);
        assert_eq!(step, Some(Step::Up(0)));
        assert!(secs >= t.up_after && secs < t.up_after + 1.5, "{secs}");
        // Over again at once: down, and the next rise waits twice as long.
        assert_eq!(over(&mut g), Some(Step::Down(0)));
        let (step, secs) = rise(&mut g);
        assert_eq!(step, Some(Step::Up(0)));
        assert!(secs >= 2.0 * t.up_after && secs < 2.0 * t.up_after + 1.5, "{secs}");
        // Frames at the edge of the budget: the rises come ever further
        // apart, up to up_after_most, so the options change ever more rarely.
        let mut rises = Vec::new();
        for _ in 0..6 {
            assert_eq!(over(&mut g), Some(Step::Down(0)));
            let (step, secs) = rise(&mut g);
            assert_eq!(step, Some(Step::Up(0)));
            rises.push(secs);
        }
        assert!(rises.windows(2).all(|w| w[1] >= w[0] - 0.1), "{rises:?}");
        let last = rises.last().copied().unwrap_or(0.0);
        assert!(last >= t.up_after_most && last < t.up_after_most + 1.5, "{rises:?}");
        // A step down long after the last rise waits only up_after again.
        assert_eq!(run(&mut g, &k, 8.333, t.bounce + 1.0, Some(50.0), 0.2), vec![]);
        assert_eq!(over(&mut g), Some(Step::Down(0)));
        let (_, secs) = rise(&mut g);
        assert!(secs < t.up_after + 1.5, "{secs}");
    }

    #[test]
    fn release_gives_every_option_back_and_warms_up_again() {
        let k = knobs();
        let mut g = warmed(&k);
        let mut ms = 12.0;
        for _ in 0..4 {
            run(&mut g, &k, ms, 2.5, Some(99.0), 0.0);
            ms -= 0.1;
        }
        assert!(g.held() > 0);
        assert!(g.release());
        assert!((0..k.len()).all(|i| g.level(i) == 0));
        assert_eq!(g.held(), 0);
        assert!(!g.release(), "nothing left to give back");
        // Warming up again: long frames right after are not judged.
        assert!(run(&mut g, &k, 12.0, Tuning::DEFAULT.warm - 0.5, Some(99.0), 0.0).is_empty());
    }

    #[test]
    fn the_players_own_change_is_its_new_ceiling() {
        let k = knobs();
        let mut g = warmed(&k);
        run(&mut g, &k, 10.0, 1.2, Some(99.0), 0.0);
        run(&mut g, &k, 9.9, 2.6, Some(99.0), 0.0);
        assert_eq!((g.level(0), g.level(1)), (1, 1));
        g.forget(0);
        assert_eq!((g.level(0), g.level(1), g.held()), (0, 1, 1));
        // An option whose steps shrank (the player lowered it) is held no lower than it has.
        let mut fewer = knobs();
        fewer[1].steps = 0;
        g.sample(Sample::default(), &fewer);
        assert_eq!((g.level(1), g.held()), (0, 0));
    }

    #[test]
    fn steps_that_do_not_shorten_the_frame_are_given_back_and_rested_on() {
        let k = knobs();
        let t = Tuning::DEFAULT;
        let mut g = warmed(&k);
        // A display at 60 Hz under a 120 cap: the frames stay at 16.7 ms
        // whatever steps (the card had room: the options that cut both).
        let mut step = || until_step(&mut g, &k, 16.7, 10.0, Some(40.0), 0.0).0;
        assert_eq!(step(), Some(Step::Down(2)));
        assert_eq!(step(), Some(Step::Down(3)));
        assert_eq!(step(), Some(Step::GaveUp));
        assert_eq!(g.held(), 0);
        assert!((0..k.len()).all(|i| g.level(i) == 0));
        assert!(g.resting());
        // Resting: the next step only once the rest is over.
        let (step, secs) = until_step(&mut g, &k, 16.7, 300.0, Some(40.0), 0.0);
        assert_eq!(step, Some(Step::Down(2)));
        assert!(secs >= t.rest - 0.1 && secs < t.rest + 1.0, "{secs}");
        // Steps that help are no reason to give up.
        let mut g = warmed(&k);
        let mut ms = 16.0;
        for _ in 0..4 {
            let (step, _) = until_step(&mut g, &k, ms, 10.0, Some(40.0), 0.0);
            assert!(matches!(step, Some(Step::Down(_))), "{step:?}");
            ms -= 0.5;
        }
    }

    #[test]
    fn give_ups_in_a_row_rest_longer_until_the_frames_are_on_budget_again() {
        let k = knobs();
        let t = Tuning::DEFAULT;
        let mut g = warmed(&k);
        // A limit no option moves: two useless steps, then a give-up.
        let give_up = |g: &mut Governor| {
            for _ in 0..2 {
                assert!(matches!(until_step(g, &k, 16.7, 4000.0, Some(40.0), 0.0).0, Some(Step::Down(_))));
            }
            let (step, _) = until_step(g, &k, 16.7, 10.0, Some(40.0), 0.0);
            assert_eq!(step, Some(Step::GaveUp));
        };
        give_up(&mut g);
        // The rest after each give-up in a row: 1, 2, 4, 8, 16, 16 rests.
        for doublings in [0u32, 1, 2, 3, 4, 4] {
            let rest = t.rest * f64::from(1u32 << doublings);
            let (step, secs) = until_step(&mut g, &k, 16.7, rest + 60.0, Some(40.0), 0.0);
            assert!(matches!(step, Some(Step::Down(_))), "{step:?}");
            assert!(secs >= rest - 0.1 && secs < rest + 1.0, "{doublings}: {secs}");
            assert!(matches!(until_step(&mut g, &k, 16.7, 10.0, Some(40.0), 0.0).0, Some(Step::Down(_))));
            assert_eq!(until_step(&mut g, &k, 16.7, 10.0, Some(40.0), 0.0).0, Some(Step::GaveUp));
        }
        // Frames on budget, however briefly, start the count again.
        let rested = t.rest * f64::from(1u32 << MOST_REST_DOUBLINGS);
        assert!(run(&mut g, &k, 8.0, rested + 1.0, Some(40.0), 0.0).is_empty());
        give_up(&mut g);
        let (step, secs) = until_step(&mut g, &k, 16.7, 4000.0, Some(40.0), 0.0);
        assert!(matches!(step, Some(Step::Down(_))), "{step:?}");
        assert!(secs >= t.rest - 0.1 && secs < t.rest + 1.0, "{secs}");
        assert!(matches!(until_step(&mut g, &k, 16.7, 10.0, Some(40.0), 0.0).0, Some(Step::Down(_))));
        assert_eq!(until_step(&mut g, &k, 16.7, 10.0, Some(40.0), 0.0).0, Some(Step::GaveUp));
        // So does a release (the hold switched off and on).
        g.release();
        assert!(!g.resting());
        assert!(run(&mut g, &k, 8.333, t.warm + 0.1, Some(70.0), 0.2).is_empty());
        give_up(&mut g);
        let (step, secs) = until_step(&mut g, &k, 16.7, 4000.0, Some(40.0), 0.0);
        assert!(matches!(step, Some(Step::Down(_))), "{step:?}");
        assert!(secs >= t.rest - 0.1 && secs < t.rest + 1.0, "{secs}");
    }

    #[test]
    fn a_new_budget_is_judged_after_a_warm_up() {
        let k = knobs();
        let mut g = warmed(&k);
        g.set_budget(1e6 / 60.0);
        assert!(run(&mut g, &k, 12.0, Tuning::DEFAULT.warm - 0.5, Some(99.0), 0.0).is_empty());
        // 12 ms is within a 60 fps budget.
        assert!(run(&mut g, &k, 12.0, 60.0, Some(99.0), 0.0).is_empty());
    }

    #[test]
    fn ladders_step_down_from_the_players_value_to_the_floor() {
        let distance = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];
        assert_eq!(ladder(distance, 1.0, 0.5, 2), vec![0.75, 0.5]);
        assert_eq!(ladder(distance, 4.0, 0.5, 2), vec![2.0, 1.5]);
        assert_eq!(ladder(distance, 0.75, 0.5, 2), vec![0.5]);
        // At the floor or below it already: nothing.
        assert!(ladder(distance, 0.5, 0.5, 2).is_empty());
        assert!(ladder(distance, 0.25, 0.5, 2).is_empty());
        // A value of the title's own between two choices.
        assert_eq!(ladder(distance, 1.2, 0.5, 2), vec![1.0, 0.75]);
        // Quality levels, low 0 to ultra 3, no lower than medium.
        assert_eq!(ladder([0.0, 1.0, 2.0, 3.0], 3.0, 1.0, 2), vec![2.0, 1.0]);
        assert_eq!(ladder([0.0, 1.0, 2.0, 3.0], 2.0, 1.0, 2), vec![1.0]);
    }

    #[test]
    fn hitches_are_frames_past_four_budgets() {
        let budget = 8_333;
        assert!(!is_hitch(8_333, budget, 4.0));
        assert!(!is_hitch(33_332, budget, 4.0));
        assert!(is_hitch(33_333, budget, 4.0));
        assert!(!is_hitch(1_000_000, 0, 4.0), "no budget, no hitch");
    }

    #[test]
    fn the_run_line_says_the_steps() {
        assert_eq!(report_text(3, 2, 0), "frame-rate hold on: 3 steps down, 2 up");
        assert_eq!(report_text(5, 1, 1), "frame-rate hold on: 5 steps down, 1 up, gave up once");
        assert_eq!(report_text(9, 4, 2), "frame-rate hold on: 9 steps down, 4 up, gave up 2 times");
    }
}
