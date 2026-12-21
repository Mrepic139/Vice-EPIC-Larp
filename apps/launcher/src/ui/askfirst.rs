//! Nothing changes by itself: the Play page's notices for what used to act
//! without a click. Once after an older `launcher.ini` was read, the
//! switches that acted by themselves and are off now, each with a way
//! back ([`config::SwitchedOff`]). And the switch that asks before it
//! turns on ([`ask_click`]), with its warning ([`asked`]).

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{self, Icon, NoticeTone, button, notice_with};
use crate::config::{self, Settings, SwitchedOff};
use crate::potato::Confirm;

/// What the Play page's "asks first" notices hold.
#[derive(Default)]
pub(super) struct AskFirstView {
    /// The rows of the notice after an older file was read (empty: none).
    said: Vec<Row>,
}

/// A row of the notice: a switch the change turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Switch(SwitchedOff),
    /// Autopilot, whose notices after each run had no switch: it starts
    /// off now.
    Autopilot,
}

impl Row {
    fn title(self) -> &'static str {
        match self {
            Self::Switch(s) => s.title(),
            Self::Autopilot => "Autopilot",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Switch(s) => s.about(),
            Self::Autopilot => "Offers one fix after a crash or a slow run.",
        }
    }

    pub(super) fn is_on(self, s: &Settings) -> bool {
        match self {
            Self::Switch(off) => off.is_on(s),
            Self::Autopilot => s.autopilot,
        }
    }

    /// "Turn back on", and "Turn off" to take that back.
    pub(super) fn set(self, s: &mut Settings, on: bool) {
        match (self, on) {
            (Self::Switch(off), true) => off.turn_back_on(s),
            (Self::Switch(off), false) => off.turn_off(s),
            (Self::Autopilot, on) => {
                s.autopilot = on;
                if !on {
                    s.autopilot_apply = false;
                }
            }
        }
    }
}

/// The notice's rows for what the read turned off. The Discord status is
/// left out: with no app ID of its own it never showed anything. Autopilot
/// joins them when it is off: its notices came after every run before.
pub(super) fn rows(switched_off: &[SwitchedOff], autopilot_on: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = switched_off
        .iter()
        .filter(|s| **s != SwitchedOff::DiscordStatus)
        .map(|s| Row::Switch(*s))
        .collect();
    if !rows.is_empty() && !autopilot_on {
        rows.push(Row::Autopilot);
    }
    rows
}

/// A click on a switch that asks before it turns on: off, the first click
/// only asks ([`Confirm::Asked`]) and [`asked`] shows the warning; a click
/// while it asks takes that back; on, a click turns it off at once.
pub(super) fn ask_click(on: &mut bool, confirm: &mut Confirm) {
    if *on {
        *on = false;
        confirm.cancel();
    } else if confirm.asked() {
        confirm.cancel();
    } else {
        confirm.click();
    }
}

/// What a switch that asks shows: on, or asking.
pub(super) fn shown_on(on: bool, confirm: Confirm) -> bool {
    on || confirm.asked()
}

/// Under a switch that asks: the warning with `yes` and Cancel while it
/// asks. Turns `on` on with `yes`; gives whether it did.
pub(super) fn asked(
    ui: &mut egui::Ui,
    on: &mut bool,
    confirm: &mut Confirm,
    warning: &str,
    yes: &str,
) -> bool {
    if !confirm.asked() {
        return false;
    }
    widgets::callout(ui, Icon::Warn, WARN, warning);
    let mut turned_on = false;
    ui.horizontal_wrapped(|ui| {
        if button(ui, Some(Icon::Check), yes, true, true).clicked() {
            *on = confirm.confirm();
            turned_on = *on;
        }
        if button(ui, None, "Cancel", false, true).clicked() {
            confirm.cancel();
        }
    });
    turned_on
}

impl App {
    /// Just after the start: what the read of an older `launcher.ini`
    /// turned off, for the notice.
    pub(super) fn askfirst_at_start(&mut self, switched_off: &[config::SwitchedOff]) {
        self.askfirst.said = rows(switched_off, self.settings.autopilot);
    }

    /// The Play page's notices of things that now ask first.
    pub(super) fn askfirst_notices(&mut self, ui: &mut egui::Ui) {
        self.askfirst_said(ui);
    }

    /// Once after an older file: what is off now, each with a way back.
    fn askfirst_said(&mut self, ui: &mut egui::Ui) {
        if self.askfirst.said.is_empty() {
            return;
        }
        let mut flip = None;
        let mut done = false;
        let rows = self.askfirst.said.clone();
        let settings = &self.settings;
        notice_with(
            ui,
            "asks-first",
            NoticeTone::Neutral,
            "",
            "ViceLarp now asks first",
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "These worked without a click before and are off now. Turn one back \
                             on if you want it.",
                        )
                        .size(13.0)
                        .color(SOFT),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                for row in &rows {
                    let on = row.is_on(settings);
                    ui.horizontal(|ui| {
                        let room = (ui.available_width() - 130.0).max(180.0);
                        ui.vertical(|ui| {
                            ui.set_width(room);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(row.title()).size(13.0).color(TEXT).strong());
                            ui.add(
                                egui::Label::new(RichText::new(row.about()).size(12.0).color(WEAK))
                                    .wrap(),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let words = if on { "Turn off" } else { "Turn back on" };
                            if button(ui, None, words, false, true).clicked() {
                                flip = Some((*row, !on));
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                if button(ui, Some(Icon::Check), "OK", true, true).clicked() {
                    done = true;
                }
            },
        );
        if let Some((row, on)) = flip {
            row.set(&mut self.settings, on);
        }
        if done {
            self.askfirst.said.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_lists_what_was_turned_off_and_autopilot_but_not_an_unused_discord_status() {
        use SwitchedOff::*;
        let all = [PrepWhenAway, UpdateDownloads, DiscordStatus];
        assert_eq!(
            rows(&all, false),
            [
                Row::Switch(PrepWhenAway),
                Row::Switch(UpdateDownloads),
                Row::Autopilot
            ]
        );
        // Autopilot already on (the player let it make changes): not listed.
        assert_eq!(
            rows(&all, true),
            [Row::Switch(PrepWhenAway), Row::Switch(UpdateDownloads)]
        );
        // Only a Discord status that never showed: nothing to say.
        assert!(rows(&[DiscordStatus], false).is_empty());
        assert!(rows(&[], false).is_empty());
    }

    #[test]
    fn each_row_turns_back_on_and_off_again() {
        let mut s = Settings::parse(
            "[launcher]\nprep_when_away=1\ngithub_updates=download\ndiscord_status=1\n",
        );
        let listed = rows(&s.migrated, s.autopilot);
        assert_eq!(listed.len(), 3);
        for row in &listed {
            assert!(!row.is_on(&s), "{row:?}");
            assert!(
                row.title().len() <= 60 && row.about().len() <= 60,
                "{row:?}"
            );
            row.set(&mut s, true);
            assert!(row.is_on(&s), "{row:?}");
        }
        assert!(s.prep_when_away && s.autopilot && s.github_updates == "download");
        for row in &listed {
            row.set(&mut s, false);
            assert!(!row.is_on(&s), "{row:?}");
        }
        assert_eq!(s.github_updates, "check");
        // Autopilot off takes its "without asking" with it.
        s.autopilot = true;
        s.autopilot_apply = true;
        Row::Autopilot.set(&mut s, false);
        assert!(!s.autopilot_apply);
    }

    #[test]
    fn a_switch_that_asks_turns_on_only_after_its_warning() {
        let (mut on, mut confirm) = (false, Confirm::default());
        ask_click(&mut on, &mut confirm);
        assert!(!on && confirm.asked(), "the first click only asks");
        assert!(shown_on(on, confirm), "shown on while it asks");
        ask_click(&mut on, &mut confirm);
        assert!(!on && !confirm.asked(), "a second click takes it back");
        ask_click(&mut on, &mut confirm);
        // The warning's yes turns it on.
        on = confirm.confirm();
        assert!(on && !confirm.asked());
        // On: one click turns it off, with no question.
        ask_click(&mut on, &mut confirm);
        assert!(!on && !confirm.asked());
        assert!(!shown_on(on, confirm));
    }
}
