//! The window's side of [`crate::motion`]: whether motion is reduced, or
//! may loop at all (not while the game runs), the page's entrance clock and
//! the count its rows stagger by, and the small animated values widgets
//! keep between frames. Everything here asks for frames only while
//! something moves, so an idle launcher draws nothing.

use eframe::egui::{self, Context, Id};

use crate::motion;

#[derive(Clone, Copy)]
struct State {
    reduced: bool,
    ambient: bool,
    /// When the page on show opened (the window's clock).
    page_since: f64,
    /// Rows and sections drawn so far this frame, for the stagger.
    next: usize,
    /// Which way the page came: 1 from a tab to the right of the last
    /// one, -1 from the left, 0 when it did not travel (the first page).
    travel: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            reduced: false,
            ambient: true,
            page_since: f64::NEG_INFINITY,
            next: 0,
            travel: 0.0,
        }
    }
}

fn key() -> Id {
    Id::unique("larpcity-motion")
}

fn state(ctx: &Context) -> State {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

fn put(ctx: &Context, s: State) {
    ctx.data_mut(|d| d.insert_temp(key(), s));
}

pub fn now(ctx: &Context) -> f64 {
    ctx.input(|i| i.time)
}

/// Once a frame, before anything is drawn: "Reduce motion", and whether
/// loops that run for their own sake may run (not while the game runs, nor
/// with motion reduced).
pub fn configure(ctx: &Context, reduced: bool, ambient: bool) {
    let mut s = state(ctx);
    if s.reduced != reduced {
        // egui's own fades: popups, tooltips, scroll bars.
        let secs = motion::duration(motion::QUICK, reduced);
        ctx.all_styles_mut(|st| st.animation_time = secs);
    }
    s.reduced = reduced;
    s.ambient = ambient && !reduced;
    put(ctx, s);
}

pub fn reduced(ctx: &Context) -> bool {
    state(ctx).reduced
}

/// Whether a loop (a scan sweep, a busy tick) may move.
pub fn ambient(ctx: &Context) -> bool {
    state(ctx).ambient
}

/// `secs`, or none with motion reduced.
pub fn secs(ctx: &Context, secs: f32) -> f32 {
    motion::duration(secs, reduced(ctx))
}

/// Starts drawing the page that opened at `since`: its rows and sections
/// are counted from here, for the stagger. `travel` is which way it came
/// (1 from the right, -1 from the left, 0 not at all).
pub fn begin_page(ctx: &Context, since: f64, travel: f32) {
    let mut s = state(ctx);
    s.page_since = since;
    s.next = 0;
    s.travel = travel;
    put(ctx, s);
}

/// How far (in points) the page on show is still off to the side it came
/// from: it slides in the way the tabs were walked, so the next page comes
/// from the right and the one before from the left.
pub fn page_slide(ctx: &Context) -> f32 {
    let s = state(ctx);
    if s.travel == 0.0 || s.reduced {
        return 0.0;
    }
    s.travel * motion::SLIDE * (1.0 - page_turn(ctx))
}

/// How solid the page on show is while it slides in from a tab (it fades in
/// as it travels); 1 for the first page, whose rows come in one by one.
pub fn page_fade(ctx: &Context) -> f32 {
    let s = state(ctx);
    if s.travel == 0.0 || s.reduced {
        return 1.0;
    }
    page_turn(ctx)
}

/// How far a page picked from the tabs has come in: 0 to 1 over
/// `motion::PAGE`, on the spring. Keeps the window drawing until it is in.
fn page_turn(ctx: &Context) -> f32 {
    // The preview's page turn stood still at a time, for pictures
    // (`LARPCITY_PREVIEW_TURN`, in milliseconds).
    #[cfg(feature = "preview")]
    if let Some(ms) = std::env::var("LARPCITY_PREVIEW_TURN").ok().and_then(|v| v.parse::<f32>().ok()) {
        return motion::spring(motion::progress(ms / 1000.0, motion::PAGE));
    }
    let t = motion::progress(page_age(ctx), motion::PAGE);
    if t < 1.0 {
        ctx.request_repaint();
    }
    motion::spring(t)
}

/// Seconds since the page on show opened.
pub fn page_age(ctx: &Context) -> f32 {
    (now(ctx) - state(ctx).page_since) as f32
}

/// How far the page's next row or section has come in: 0 (not yet) to 1
/// (in place). Keeps the window drawing until it is in.
pub fn enter(ctx: &Context) -> f32 {
    let mut s = state(ctx);
    let index = s.next;
    s.next += 1;
    put(ctx, s);
    // A page picked from the tabs comes in as one (`page_fade`): its rows
    // do not also arrive one by one.
    if s.travel != 0.0 {
        return 1.0;
    }
    let t = motion::entrance((now(ctx) - s.page_since) as f32, index, s.reduced);
    if t < 1.0 {
        ctx.request_repaint();
    }
    t
}

/// 0 to 1 over `secs`, `delay` seconds after the page opened, eased out:
/// gauges, bars and charts drawing in with their page.
pub fn sweep(ctx: &Context, delay: f32, secs: f32) -> f32 {
    let t = motion::progress(page_age(ctx) - delay, self::secs(ctx, secs));
    if t < 1.0 {
        ctx.request_repaint();
    }
    if reduced(ctx) {
        1.0
    } else {
        motion::ease_out(t)
    }
}

/// [`sweep`] the first time `id` is drawn this session, and whole from
/// then on: a bar that grows in as its page first shows, not on every
/// visit.
pub fn sweep_once(ctx: &Context, id: Id, delay: f32, secs: f32) -> f32 {
    let id = id.with("swept");
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return 1.0;
    }
    let t = sweep(ctx, delay, secs);
    if t >= 1.0 {
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
    t
}

/// 0 to 1 toward `on` over `secs`, eased out; egui keeps the window drawing
/// while it moves.
pub fn toward(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 {
    let t = ctx.animate_bool_with_time(id, on, self::secs(ctx, secs));
    motion::ease_out(t)
}

/// How often a loop draws: about 60 frames a second while the window has
/// the keyboard (it is being looked at), 30 behind the game.
fn ambient_step(ctx: &Context) -> std::time::Duration {
    let ms = if ctx.input(|i| i.focused) { 16 } else { 33 };
    std::time::Duration::from_millis(ms)
}

/// A loop's phase, 0 to 1 over `period` seconds, while loops may run;
/// `None` when they may not.
pub fn ambient_phase(ctx: &Context, period: f64) -> Option<f32> {
    if !ambient(ctx) {
        return None;
    }
    ctx.request_repaint_after(ambient_step(ctx));
    Some((now(ctx) / period).fract() as f32)
}

/// [`ambient_phase`] for a loop that moves only in the first `moving` part
/// of each period (a sweep, then a rest): during the rest the window draws
/// nothing until the next sweep starts.
pub fn ambient_burst(ctx: &Context, period: f64, moving: f64) -> Option<f32> {
    if !ambient(ctx) {
        return None;
    }
    let phase = (now(ctx) / period).fract();
    if phase < moving {
        ctx.request_repaint_after(ambient_step(ctx));
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((1.0 - phase) * period));
    }
    Some(phase as f32)
}

/// Since when `id` has been on show without a break: its first frame after
/// one without it. For reveals of what comes and goes (a notice, a callout).
pub fn shown_since(ctx: &Context, id: Id) -> f64 {
    let pass = ctx.cumulative_pass_nr();
    let now = now(ctx);
    ctx.data_mut(|d| {
        let seen = d.get_temp_mut_or_insert_with(id, || (pass, now));
        if seen.0 + 1 < pass {
            seen.1 = now;
        }
        seen.0 = pass;
        seen.1
    })
}

/// 0 to 1 over `secs` from when `id` came on show, eased out.
pub fn reveal(ctx: &Context, id: Id, secs: f32) -> f32 {
    let since = shown_since(ctx, id);
    let t = motion::progress((now(ctx) - since) as f32, self::secs(ctx, secs));
    if t < 1.0 {
        ctx.request_repaint();
    }
    motion::ease_out(t)
}

#[derive(Clone)]
struct Figure {
    target: String,
    from: String,
    since: f64,
    page: f64,
    /// Its count from zero has been seen to the end: a later visit to its
    /// page shows it at once.
    counted: bool,
}

/// `target` as it should show now: counting up from nothing the first time
/// its page shows (once a session), and from its old value when it changes
/// (`motion::tween_figure`).
pub fn figure(ctx: &Context, id: Id, target: &str) -> String {
    let s = state(ctx);
    let now = now(ctx);
    let secs = self::secs(ctx, motion::SLOW);
    let shown = |f: &Figure| {
        let t = motion::ease_out(motion::progress((now - f.since) as f32, secs));
        if t >= 1.0 {
            return (f.target.clone(), t);
        }
        (motion::tween_figure(&f.from, &f.target, t), t)
    };
    let (text, t) = ctx.data_mut(|d| {
        let f = d.get_temp_mut_or_insert_with(id, || Figure {
            target: target.to_owned(),
            from: String::new(),
            since: now.max(s.page_since),
            page: s.page_since,
            counted: false,
        });
        if f.page != s.page_since && !f.counted {
            // Its page opened (again) before it was ever seen whole: the
            // count starts with the page.
            *f = Figure {
                target: target.to_owned(),
                from: String::new(),
                since: s.page_since,
                page: s.page_since,
                counted: false,
            };
        }
        f.page = s.page_since;
        if f.target != target {
            let (current, _) = shown(f);
            *f = Figure {
                target: target.to_owned(),
                from: current,
                since: now,
                page: s.page_since,
                counted: f.counted,
            };
        }
        let out = shown(f);
        if out.1 >= 1.0 {
            f.counted = true;
        }
        out
    });
    if t < 1.0 {
        ctx.request_repaint();
    }
    text
}

/// Draws `add` with the page's entrance: fading in and rising into place,
/// next in the stagger (`add` is given how far in it is). The space it
/// takes does not move, so what follows does not jump.
pub fn entering<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui, f32) -> R) -> R {
    let t = enter(ui.ctx());
    // A page sliding in from the side does not also rise: one movement.
    let rise = if state(ui.ctx()).travel == 0.0 { (1.0 - t) * motion::RISE } else { 0.0 };
    if rise > 0.0 {
        ui.add_space(rise);
    }
    let r = ui
        .scope(|ui| {
            ui.multiply_opacity(t);
            add(ui, t)
        })
        .inner;
    if rise > 0.0 {
        // Takes back the rise below, so the rows under it stay put; a
        // negative space lets the next row overlap the rise.
        ui.add_space(-rise);
    }
    r
}
