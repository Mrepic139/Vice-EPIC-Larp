//! The Play page's buttons in Glass: Play, large, with Resume and Prepare
//! shaders beside it when they apply and Safe mode, quiet, last; Stop
//! while the game runs. They stand over the scene on the page's first
//! screen (`playscreen`); the Play page has no bar at its foot, so these
//! are its starts. The runs and the PC test are on the Runs page.
//!
//! The buttons' words keep 4.5:1 on their glass (the tests below).

use eframe::egui::{self, Color32, Id, Rect, Response, Sense, Stroke, Ui, pos2};

use super::super::widgets::{self as classic, Icon, Launch};
use super::super::{App, anim};
use super::tokens::*;
use super::{fx, touch};
use crate::playstats::ShaderState;
use crate::run::Phase;

/// Secondary words over the scene: lighter than the page's, as the shade
/// under them is darker.
pub const SOFT: Color32 = Color32::from_rgb(0xCB, 0xC6, 0xDD);
/// The buttons' glass under their words.
pub const BUTTON_ALPHA: f32 = 0.72;

// --------------------------------------------------------------- glass ---

fn panel_fill(a: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        (f32::from(BAY_NIGHT.r()) * a).round() as u8,
        (f32::from(BAY_NIGHT.g()) * a).round() as u8,
        (f32::from(BAY_NIGHT.b()) * a).round() as u8,
        (255.0 * a).round() as u8,
    )
}

// --------------------------------------------------------------- buttons ---

/// A button of the hero, lit as every Glass control is (`fx`): glass (or
/// Sodium for the primary) that lifts under the pointer and sinks when
/// pressed.
#[allow(clippy::too_many_arguments)]
pub(super) fn hero_button(ui: &mut Ui, id: Id, rect: Rect, icon: Option<Icon>, text: &str, keys: Option<&str>, primary: bool, enabled: bool, size: f32) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let t = touch::touch(ui, &response, enabled, 1.0);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let r = super::super::theme::scaled(rect, t.scale).translate(t.lift);
    let p = ui.painter();
    let light = t.light();
    let (fill, ink) = match (enabled, primary) {
        (false, _) => (panel_fill(BUTTON_ALPHA), TEXT_3),
        (true, true) => (mix(accent(), accent_hi(), light), SODIUM_INK),
        (true, false) => (mix(panel_fill(BUTTON_ALPHA), white(16), 0.4 + 0.4 * light), TEXT),
    };
    let glow = match (enabled, primary) {
        (false, _) => 0.0,
        (true, true) => 0.3 + 0.7 * light,
        (true, false) => 0.35 * light,
    };
    let lit_tint = if primary { fill } else { Color32::WHITE };
    fx::surface(p, r, fx::Lit { radius: 12.0, level: t.level + 0.5, fill, tint: lit_tint, glow, hover: light }, &t.fx);
    if enabled && !primary {
        p.rect_stroke(r, corner(12.0), Stroke::new(1.0, white((8.0 + 14.0 * light) as u8)), egui::StrokeKind::Inside);
    }
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let font = strong(size);
    let g = clip.layout_no_wrap(text.to_owned(), font, ink);
    let keys_g = keys.map(|k| clip.layout_no_wrap(k.to_owned(), strong(CAPTION), fade(ink, 0.6)));
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let words_w = icon_w + g.size().x;
    let left = r.center().x - words_w / 2.0 - keys_g.as_ref().map_or(0.0, |k| (k.size().x + 10.0) / 2.0);
    if let Some(icon) = icon {
        classic::paint_icon(&clip, icon, pos2(left + 7.0, r.center().y), 14.0, ink);
    }
    clip.galley(pos2(left + icon_w, r.center().y - g.size().y / 2.0), g, ink);
    if let Some(k) = keys_g {
        clip.galley(pos2(left + words_w + 10.0, r.center().y - k.size().y / 2.0), k, ink);
    }
    super::widgets::focus_ring(ui, &response, rect, 12.0);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// A button's width for its words in `size`.
pub(super) fn button_w(ui: &Ui, text: &str, icon: bool, keys: Option<&str>, size: f32) -> f32 {
    let p = ui.painter();
    let g = p.layout_no_wrap(text.to_owned(), strong(size), TEXT);
    let k = keys.map_or(0.0, |k| p.layout_no_wrap(k.to_owned(), strong(CAPTION), TEXT).size().x + 10.0);
    g.size().x + if icon { 22.0 } else { 0.0 } + k + 2.0 * size + 10.0
}

/// What the hero's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Resume,
    Prepare,
    Safe,
    Stop,
    Cancel,
    /// Play waits for the shaders: start the game now.
    Skip,
    /// Play waits for the shaders: do not start it.
    StopWait,
}

/// The buttons the hero shows: Stop alone while the game runs; else Play,
/// with Cancel while it starts. Once a start can be made: Resume when
/// GG Extras has kept a spot (`resume`), Prepare shaders when the shaders
/// need it, and Safe mode last.
pub fn actions(launch: Launch, shaders: Option<ShaderState>, resume: bool) -> Vec<Action> {
    match launch {
        Launch::Running => return vec![Action::Stop],
        Launch::Launching => return vec![Action::Play, Action::Cancel],
        Launch::NotReady => return vec![Action::Play],
        Launch::Ready | Launch::Stopped => {}
    }
    let mut out = vec![Action::Play];
    if resume {
        out.push(Action::Resume);
    }
    if shaders.is_some_and(ShaderState::wants_prep) {
        out.push(Action::Prepare);
    }
    out.push(Action::Safe);
    out
}

/// How long the hero's buttons take no click after others came in their
/// place: the second click of a double click on Play is not one on what
/// comes up under the pointer.
const SETTLE: f64 = 0.6;

/// The hero's buttons as they were last drawn, and when they became these.
#[derive(Clone, Default)]
struct Shown {
    set: Vec<Action>,
    since: f64,
    pass: u64,
}

impl Shown {
    /// `set` is drawn at `now`: others than in the last frame start the
    /// wait; a page just opened does not.
    fn draw(&mut self, set: Vec<Action>, now: f64, pass: u64) {
        if set != self.set {
            let changed = !self.set.is_empty() && pass.saturating_sub(self.pass) <= 2;
            self.since = if changed { now } else { f64::NEG_INFINITY };
            self.set = set;
        }
        self.pass = pass;
    }

    fn settled(&self, now: f64) -> bool {
        now - self.since >= SETTLE
    }
}

fn shown_id() -> Id {
    Id::unique("g-hero-shown")
}

/// The buttons while Play waits for the shaders.
const WAITS: [Action; 2] = [Action::Skip, Action::StopWait];

/// How a start stands now, for the buttons.
pub fn launch_of(phase: &Phase, ready: bool) -> Launch {
    match phase {
        Phase::Running { .. } => Launch::Running,
        Phase::Preparing => Launch::Launching,
        Phase::Ended { .. } if ready => Launch::Stopped,
        _ if ready => Launch::Ready,
        _ => Launch::NotReady,
    }
}

/// A button's words, icon, key, whether it is primary and can be pressed,
/// and its hover.
pub struct Look {
    pub icon: Icon,
    pub text: &'static str,
    pub keys: Option<String>,
    pub primary: bool,
    pub enabled: bool,
    pub tip: String,
}

// ------------------------------------------------------------------ page ---

/// When GG Extras last kept a spot, read once as the page appears.
#[derive(Clone)]
struct Seen {
    since: f64,
    kept: Option<u64>,
}

impl App {
    /// The hero's buttons as they are now, in order (both looks).
    pub(in crate::ui) fn hero_buttons(&mut self, ctx: &egui::Context) -> Vec<(Action, Look)> {
        let id = Id::unique("g-hero");
        let since = anim::shown_since(ctx, id);
        let phase = self.game.phase();
        // Read once as the page appears, never while the game runs.
        let seen: Option<Seen> = ctx.data(|d| d.get_temp(id.with("seen")));
        let kept = match seen {
            Some(s) if s.since == since || phase.busy() => s.kept,
            _ => {
                let kept = crate::quickresume::last_saved();
                ctx.data_mut(|d| d.insert_temp(id.with("seen"), Seen { since, kept }));
                kept
            }
        };
        let resume = kept.filter(|_| self.gg_extras_on());
        let shaders = ShaderState::of(&self.shader_state());
        let launch = launch_of(&phase, self.ready());
        let now = crate::fmt::now();
        let waits = self.play_waits();
        let stopping = waits && self.prep_stopping();
        let all = if waits { WAITS.to_vec() } else { actions(launch, shaders, resume.is_some()) };
        let (time, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Shown>(shown_id()).draw(all.clone(), time, pass));
        all.into_iter()
            .map(|a| {
                let look = match a {
                    Action::Play => {
                        let (text, live) = match launch {
                            Launch::Ready => ("Play", true),
                            Launch::Stopped => ("Play again", true),
                            Launch::Running => ("Running", false),
                            Launch::Launching => ("Starting", false),
                            Launch::NotReady => ("Play", false),
                        };
                        let tip = if live {
                            "Start the game  (F5 or Ctrl+Enter)"
                        } else if launch == Launch::NotReady {
                            "See the Ready list below first"
                        } else {
                            "The game is starting"
                        };
                        Look { icon: Icon::Play, text, keys: live.then(|| "F5".to_owned()), primary: true, enabled: live, tip: tip.to_owned() }
                    }
                    Action::Stop => Look {
                        icon: Icon::Stop,
                        text: "Stop",
                        keys: match &phase {
                            Phase::Running { since, .. } => Some(classic::run_clock(since.elapsed().as_secs())),
                            _ => None,
                        },
                        primary: false,
                        enabled: true,
                        tip: "Close the game now: it does not save first".to_owned(),
                    },
                    Action::Cancel => Look {
                        icon: Icon::Cross,
                        text: "Cancel",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: "Stop starting the game".to_owned(),
                    },
                    Action::Skip => Look {
                        icon: Icon::Play,
                        text: "Skip this time",
                        keys: None,
                        primary: true,
                        enabled: !stopping,
                        tip: "Start the game without waiting; what was prepared is kept".to_owned(),
                    },
                    Action::StopWait => Look {
                        icon: Icon::Cross,
                        text: "Cancel",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: "Do not start the game; every shader made so far is kept".to_owned(),
                    },
                    Action::Safe => Look {
                        icon: Icon::Shield,
                        text: "Safe mode",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: "Start once with every mod off and plain graphics. Nothing is saved: the next Play is a normal one.".to_owned(),
                    },
                    Action::Resume => Look {
                        icon: Icon::Clock,
                        text: "Resume",
                        keys: None,
                        primary: false,
                        enabled: true,
                        tip: format!(
                            "Start and offer the spot GG Extras kept {}: in free roam it asks first (F9, Teleport).",
                            crate::fmt::ago(resume.unwrap_or(now), now)
                        ),
                    },
                    Action::Prepare => Look {
                        icon: Icon::Bolt,
                        text: "Prepare shaders",
                        keys: None,
                        primary: false,
                        enabled: self.prep_blocked().is_none(),
                        tip: "Prepare them for this build and driver now, so play does not stutter".to_owned(),
                    },
                };
                (a, look)
            })
            .collect()
    }

    /// Does what a hero button says, once the buttons have stood a moment.
    pub(in crate::ui) fn hero_act(&mut self, ctx: &egui::Context, a: Action) {
        let time = ctx.input(|i| i.time);
        if !ctx.data(|d| d.get_temp::<Shown>(shown_id())).is_none_or(|s| s.settled(time)) {
            return;
        }
        match a {
            Action::Play => self.start_game(ctx),
            Action::Resume => self.launch_resume(ctx),
            Action::Prepare => self.prep_now(ctx),
            Action::Safe => self.launch_safe(ctx),
            Action::Stop | Action::Cancel => self.game.stop(),
            Action::Skip => self.skip_wait(ctx),
            Action::StopWait => self.cancel_wait(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative luminance (WCAG) of an opaque colour.
    fn luminance(c: [f32; 3]) -> f32 {
        let lin = |v: f32| {
            let v = v / 255.0;
            if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn rgb(c: Color32) -> [f32; 3] {
        [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())]
    }

    /// `alpha` of `over` on `under`.
    fn over(under: [f32; 3], over: [f32; 3], alpha: f32) -> [f32; 3] {
        [0, 1, 2].map(|i| under[i] * (1.0 - alpha) + over[i] * alpha)
    }

    #[test]
    fn the_buttons_words_read_on_their_glass() {
        // Whatever is behind (white, the most the scene's light can add up
        // to), the buttons' words on their glass, lit by hover (16% white).
        let white = [255.0; 3];
        let button = over(white, rgb(BAY_NIGHT), BUTTON_ALPHA).map(|v| v * 0.84 + 255.0 * 0.16);
        assert!(contrast(rgb(TEXT), button) >= 4.5, "{:.2}", contrast(rgb(TEXT), button));
        // The primary button: its ink on Sodium, at rest and lit.
        assert!(contrast(rgb(SODIUM_INK), rgb(SODIUM)) >= 4.5);
        assert!(contrast(rgb(SODIUM_INK), rgb(SODIUM_HI)) >= 4.5);
    }

    #[test]
    fn a_double_click_never_lands_on_the_buttons_that_came_after() {
        let mut s = Shown::default();
        // The page opens: its buttons work at once.
        s.draw(vec![Action::Play, Action::Safe], 10.0, 1);
        assert!(s.settled(10.0));
        // Play was clicked; Skip and Cancel stand where it was.
        s.draw(WAITS.to_vec(), 12.0, 2);
        assert!(!s.settled(12.0) && !s.settled(12.4));
        s.draw(WAITS.to_vec(), 12.7, 3);
        assert!(s.settled(12.7));
        // And back, on Cancel.
        s.draw(vec![Action::Play, Action::Safe], 13.0, 4);
        assert!(!s.settled(13.2));
        // Another page meanwhile, and back to it with other buttons.
        s.draw(WAITS.to_vec(), 14.0, 90);
        assert!(s.settled(14.0));
    }

    #[test]
    fn the_buttons_offer_only_what_can_be_done() {
        // Play, Resume and Prepare shaders, then Safe mode, quiet, last:
        // with no bar on the Play page, the hero has the page's starts.
        let all = actions(Launch::Ready, Some(ShaderState::OutOfDate), true);
        assert_eq!(all, [Action::Play, Action::Resume, Action::Prepare, Action::Safe]);
        assert_eq!(actions(Launch::Ready, Some(ShaderState::Ready), false), [Action::Play, Action::Safe]);
        assert_eq!(actions(Launch::Ready, None, false), [Action::Play, Action::Safe]);
        // While the game runs: Stop only; no second start, no Resume.
        assert_eq!(actions(Launch::Running, Some(ShaderState::Never), true), [Action::Stop]);
        // While it starts: its state, and a way to call it off.
        assert_eq!(actions(Launch::Launching, None, true), [Action::Play, Action::Cancel]);
        assert_eq!(actions(Launch::NotReady, None, true), [Action::Play]);
        assert_eq!(actions(Launch::Stopped, Some(ShaderState::Never), false), [Action::Play, Action::Prepare, Action::Safe]);
        assert_eq!(actions(Launch::Stopped, None, true)[1], Action::Resume);
        assert_eq!(launch_of(&Phase::Preparing, true), Launch::Launching);
        assert_eq!(launch_of(&Phase::Idle, false), Launch::NotReady);
        assert_eq!(launch_of(&Phase::Failed("x".into()), true), Launch::Ready);
    }
}
