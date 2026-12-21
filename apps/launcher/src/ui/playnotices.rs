//! The Play page's notices: the Safe Mode question first, always, as Play
//! waits on its answer; then of the rest only the newest, with "N more"
//! to open the others. The ones not in view are still drawn, unseen and
//! unclickable, so each keeps its own state and none is lost.

use eframe::egui::{self, RichText, Ui, UiBuilder};

use super::App;
use super::widgets::button;

/// A notice of the Play page, by what it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    SaveFind,
    Hunt,
    Trial,
    Ended,
    Test,
    Said,
    Guard,
    Fit,
    Cap,
    Autopilot,
    Away,
}

/// Every slot, in the order they are drawn when open.
pub const ALL: [Slot; 11] = [
    Slot::SaveFind,
    Slot::Hunt,
    Slot::Trial,
    Slot::Ended,
    Slot::Test,
    Slot::Said,
    Slot::Guard,
    Slot::Fit,
    Slot::Cap,
    Slot::Autopilot,
    Slot::Away,
];

/// The slots to draw in view, of those `showing` (each with when it first
/// showed): the `pinned` ones (something waits on them) and the newest of
/// the rest, or all of them when the list is `open`.
pub fn in_view(showing: &[(Slot, f64)], pinned: &[Slot], open: bool) -> Vec<Slot> {
    let newest = showing
        .iter()
        .filter(|(s, _)| !pinned.contains(s))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| *s);
    ALL.into_iter()
        .filter(|s| showing.iter().any(|(x, _)| x == s))
        .filter(|s| open || pinned.contains(s) || Some(*s) == newest)
        .collect()
}

/// The words of the switch under the notice in view: how many more there
/// are, or how to fold them back. `None` when there is nothing to fold.
pub fn more_words(showing: usize, pinned: usize, open: bool) -> Option<String> {
    let hidden = showing.saturating_sub(pinned).saturating_sub(1);
    match (hidden, open) {
        (0, _) => None,
        (_, true) => Some("Show the newest only".to_owned()),
        (1, false) => Some("1 more".to_owned()),
        (n, false) => Some(format!("{n} more")),
    }
}

/// What the stack keeps from frame to frame: the slots showing, each with
/// when it first showed.
#[derive(Clone, Default)]
struct Kept {
    showing: Vec<(Slot, f64)>,
    open: bool,
}

fn kept_id() -> egui::Id {
    egui::Id::unique("play-notices")
}

/// The stack as it stands: what shows, and whether it is open. Another
/// height is to be expected when it changes.
pub(super) fn stack(ctx: &egui::Context) -> (Vec<Slot>, bool) {
    let kept: Kept = ctx.data(|d| d.get_temp(kept_id())).unwrap_or_default();
    (kept.showing.into_iter().map(|(s, _)| s).collect(), kept.open)
}

impl App {
    fn draw_slot(&mut self, ui: &mut Ui, slot: Slot) {
        match slot {
            Slot::SaveFind => self.savefind_banner(ui),
            Slot::Hunt => self.hunt_notice(ui),
            Slot::Trial => self.trial_notice(ui),
            Slot::Ended => self.ended_notice(ui),
            Slot::Test => self.test_notice(ui),
            Slot::Said => self.askfirst_said(ui),
            Slot::Guard => self.askfirst_guard(ui),
            Slot::Fit => self.askfirst_fit(ui),
            Slot::Cap => self.askfirst_cap(ui),
            Slot::Autopilot => self.autopilot_notice(ui),
            Slot::Away => self.away_notice(ui),
        }
    }

    /// The notices at the top of the Play page.
    pub(super) fn play_notices(&mut self, ui: &mut Ui) {
        // Play waits on this one: always first, never folded away.
        self.askfirst_safe(ui);
        self.play_notices_rest(ui);
    }

    /// The notices but the Safe Mode question, which Glass draws apart: it
    /// stays on the first screen when the rest goes under it.
    pub(super) fn play_notices_rest(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let mut kept: Kept = ctx.data(|d| d.get_temp(kept_id())).unwrap_or_default();
        // A round of the mod hunt under way: its step stays in view.
        let pinned: Vec<Slot> = if self.hunt_under_way() { vec![Slot::Hunt] } else { Vec::new() };
        let view = in_view(&kept.showing, &pinned, kept.open);
        let mut showing = Vec::new();
        for slot in ALL {
            let shown = view.contains(&slot);
            let mut builder = UiBuilder::new().max_rect(ui.available_rect_before_wrap()).layout(*ui.layout());
            if !shown {
                builder = builder.invisible();
            }
            let mut child = ui.new_child(builder);
            self.draw_slot(&mut child, slot);
            let r = child.min_rect();
            if r.width() <= 0.0 && r.height() <= 0.0 {
                continue;
            }
            let since = kept.showing.iter().find(|(s, _)| *s == slot).map_or(now, |(_, t)| *t);
            showing.push((slot, since));
            if shown {
                ui.advance_cursor_after_rect(r);
            }
        }
        // A notice came or went: the next frame puts the right one in view.
        if showing.iter().map(|(s, _)| *s).ne(kept.showing.iter().map(|(s, _)| *s)) {
            ctx.request_repaint();
        }
        let pinned_showing = showing.iter().filter(|(s, _)| pinned.contains(s)).count();
        if let Some(words) = more_words(showing.len(), pinned_showing, kept.open) {
            let ground = ui.painter().add(egui::Shape::Noop);
            let row = ui
                .horizontal(|ui| {
                    ui.label(RichText::new("Notices").size(12.5).color(super::theme::WEAK));
                    if button(ui, None, &words, false, true).clicked() {
                        kept.open = !kept.open;
                    }
                })
                .response
                .rect;
            // Over Glass's scene: on dark glass, as the notices are.
            if super::glass::on() && super::glass::widgets::over_scene(&ctx) {
                use super::glass::tokens::{BAY_NIGHT, R_CONTROL, corner, fade};
                let night = fade(BAY_NIGHT, super::glass::playscreen::NOTICE_GROUND);
                ui.painter().set(ground, egui::Shape::rect_filled(row.expand2(egui::vec2(12.0, 6.0)), corner(R_CONTROL), night));
            }
            ui.add_space(8.0);
        } else {
            kept.open = false;
        }
        kept.showing = showing;
        ctx.data_mut(|d| d.insert_temp(kept_id(), kept));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_notice_shows_and_n_more_opens_the_rest() {
        let showing = [(Slot::Ended, 5.0), (Slot::Fit, 9.0), (Slot::Away, 2.0)];
        assert_eq!(in_view(&showing, &[], false), [Slot::Fit]);
        assert_eq!(more_words(showing.len(), 0, false).as_deref(), Some("2 more"));
        // Open: all of them, in the page's order, and a way to fold them.
        assert_eq!(in_view(&showing, &[], true), [Slot::Ended, Slot::Fit, Slot::Away]);
        assert_eq!(more_words(showing.len(), 0, true).as_deref(), Some("Show the newest only"));
        // One: nothing to fold.
        assert_eq!(in_view(&showing[..1], &[], false), [Slot::Ended]);
        assert_eq!(more_words(1, 0, false), None);
        assert!(in_view(&[], &[], false).is_empty());
    }

    #[test]
    fn a_notice_something_waits_on_is_never_folded_away() {
        // The mod hunt's step under way, older than a new notice: both show.
        let showing = [(Slot::Hunt, 1.0), (Slot::Cap, 3.0), (Slot::Guard, 2.0)];
        assert_eq!(in_view(&showing, &[Slot::Hunt], false), [Slot::Hunt, Slot::Cap]);
        assert_eq!(more_words(showing.len(), 1, false).as_deref(), Some("1 more"));
        assert_eq!(in_view(&showing[..1], &[Slot::Hunt], false), [Slot::Hunt]);
        assert_eq!(more_words(1, 1, false), None);
    }

    #[test]
    fn the_safe_mode_question_is_drawn_first_and_outside_the_stack() {
        // Play waits on it: it is never one of the folded slots.
        let src = include_str!("playnotices.rs");
        let body = &src[src.find("fn play_notices(").unwrap()..];
        let safe = body.find("self.askfirst_safe(ui);").expect("asked first");
        assert!(safe < body.find("for slot in ALL").unwrap());
        let slots = &src[src.find("fn draw_slot(").unwrap()..src.find("fn play_notices(").unwrap()];
        assert!(!slots.contains(concat!("askfirst", "_safe")), "not a slot");
        // Every other notice the page had is a slot.
        let pages = include_str!("pages.rs");
        let play = &pages[pages.find("fn play_page(").unwrap()..];
        let play = &play[..play.find("\n    }\n").unwrap()];
        assert!(play.contains("self.play_notices(ui);"));
        for gone in ["savefind_banner", "hunt_notice", "trial_notice", "ended_notice", "test_notice", "askfirst_notices", "autopilot_notice", "away_notice"] {
            assert!(!play.contains(gone), "{gone} is drawn by the stack");
        }
    }
}
