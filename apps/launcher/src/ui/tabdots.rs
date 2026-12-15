//! A small square by a page's name in the bar when something there wants
//! a look: Play when the game cannot start or the ready check is not all
//! green, Mods when a mod is on trial or a crash turned one off, Tools when
//! a newer build is downloaded and ready to install. Read from what the
//! launcher already knows, each frame, with nothing new run for it.

use eframe::egui::{self, Color32, Id, Painter, Pos2, Rect, vec2};

use super::theme::*;
use super::{App, Page, anim};
use crate::motion;
use crate::ready::Level;

/// What a tab's dot says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dot {
    #[default]
    None,
    /// Worth knowing, nothing wrong: a mod on trial, an update waiting.
    Note,
    /// Wants the player: the game cannot start, a check failed, a mod was
    /// turned off after a crash.
    Look,
}

impl Dot {
    fn colour(self) -> Color32 {
        match self {
            Dot::Look => WARN,
            Dot::Note | Dot::None => SOFT,
        }
    }
}

/// What the dots are read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Signals {
    /// There is a game to start (`App::ready`).
    pub game_ready: bool,
    /// The ready check's worst, once it has run.
    pub checks: Option<Level>,
    pub mod_on_trial: bool,
    pub mod_crashed_off: bool,
    pub update_waiting: bool,
}

/// The dots of Play, Mods and Tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dots {
    pub play: Dot,
    pub mods: Dot,
    pub tools: Dot,
}

pub fn dots(s: &Signals) -> Dots {
    let play = if !s.game_ready || s.checks.is_some_and(|l| l >= Level::Warn) {
        Dot::Look
    } else {
        Dot::None
    };
    let mods = if s.mod_crashed_off {
        Dot::Look
    } else if s.mod_on_trial {
        Dot::Note
    } else {
        Dot::None
    };
    let tools = if s.update_waiting { Dot::Note } else { Dot::None };
    Dots { play, mods, tools }
}

impl Dots {
    pub fn of(&self, page: Page) -> Dot {
        match page {
            Page::Play => self.play,
            Page::Mods => self.mods,
            Page::Tools => self.tools,
            _ => Dot::None,
        }
    }
}

impl App {
    /// The tabs' dots as things are now.
    pub(super) fn tab_dots(&self) -> Dots {
        let (mod_on_trial, mod_crashed_off) = self.trial.attention();
        let checks = self
            .ready
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|(_, c)| crate::ready::worst(c)));
        dots(&Signals {
            game_ready: self.ready(),
            checks,
            mod_on_trial,
            mod_crashed_off,
            update_waiting: self.update_waiting(),
        })
    }
}

/// Paints `dot` at `at` (the top right of a tab's name): it grows in when
/// it comes and shrinks away when it goes, and stays its colour between.
pub fn paint(p: &Painter, ctx: &egui::Context, id: Id, at: Pos2, dot: Dot) {
    let shown = anim::toward(ctx, id.with("tab-dot"), dot != Dot::None, motion::QUICK);
    if shown <= 0.0 {
        return;
    }
    // Its colour is kept while it shrinks away.
    let colour_id = id.with("tab-dot-colour");
    let colour = if dot == Dot::None {
        ctx.data(|d| d.get_temp::<Color32>(colour_id)).unwrap_or(SOFT)
    } else {
        let c = dot.colour();
        ctx.data_mut(|d| d.insert_temp(colour_id, c));
        c
    };
    let side = 5.0 * (0.4 + 0.6 * shown);
    p.rect_filled(Rect::from_center_size(at, vec2(side, side)), 1.0, colour.gamma_multiply(shown));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm() -> Signals {
        Signals { game_ready: true, checks: Some(Level::Ok), ..Signals::default() }
    }

    #[test]
    fn all_well_no_dots() {
        assert_eq!(dots(&calm()), Dots::default());
        // A note in the ready check is not a problem; not checked yet
        // neither.
        assert_eq!(dots(&Signals { checks: Some(Level::Note), ..calm() }).play, Dot::None);
        assert_eq!(dots(&Signals { checks: None, ..calm() }).play, Dot::None);
    }

    #[test]
    fn play_wants_a_look_when_the_game_cannot_start_or_a_check_is_not_green() {
        assert_eq!(dots(&Signals { game_ready: false, ..calm() }).play, Dot::Look);
        assert_eq!(dots(&Signals { checks: Some(Level::Warn), ..calm() }).play, Dot::Look);
        assert_eq!(dots(&Signals { checks: Some(Level::Bad), ..calm() }).play, Dot::Look);
    }

    #[test]
    fn mods_say_a_trial_quietly_and_a_crash_loudly() {
        assert_eq!(dots(&Signals { mod_on_trial: true, ..calm() }).mods, Dot::Note);
        assert_eq!(dots(&Signals { mod_crashed_off: true, ..calm() }).mods, Dot::Look);
        assert_eq!(dots(&Signals { mod_on_trial: true, mod_crashed_off: true, ..calm() }).mods, Dot::Look);
    }

    #[test]
    fn tools_has_a_dot_for_an_update_waiting_and_other_tabs_never_do() {
        let all = dots(&Signals {
            game_ready: false,
            checks: Some(Level::Bad),
            mod_on_trial: true,
            mod_crashed_off: true,
            update_waiting: true,
        });
        assert_eq!(all.tools, Dot::Note);
        for page in [Page::Runs, Page::Graphics, Page::Controls, Page::Language, Page::About] {
            assert_eq!(all.of(page), Dot::None);
        }
        assert_eq!(all.of(Page::Play), Dot::Look);
        assert_eq!(all.of(Page::Mods), Dot::Look);
        assert_eq!(all.of(Page::Tools), Dot::Note);
    }
}
