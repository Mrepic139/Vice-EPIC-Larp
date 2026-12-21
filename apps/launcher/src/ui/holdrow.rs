//! The "Hold my frame rate" row of the Graphics page's frame rate section,
//! behind "Show advanced options": the F10 menu's switch, kept in the
//! title's `settings.ini` (`crate::holdswitch`). Turning it on is two
//! clicks; off is one.

use eframe::egui;

use super::App;
use super::theme::WARN;
use super::widgets::{Icon, button, callout, setting, toggle};

/// The row's line: what goes wrong, that a first start makes the
/// switch's file, that F10 has it while the game runs, or what it does.
fn hold_about(error: Option<&str>, file: bool, running: bool) -> String {
    match (error, file) {
        (Some(error), _) => error.to_owned(),
        (None, false) => "Start the game once first: F10's settings keep it.".to_owned(),
        (None, true) if running => "While the game runs, switch it in F10 (Display).".to_owned(),
        (None, true) => "Lowers detail a step when frames fall short. Experimental.".to_owned(),
    }
}

impl App {
    /// The row, its switch two clicks to turn on: the first says what it
    /// does and how to undo it, "Turn on" (away from the switch, so a
    /// double-click cannot do it) is the second.
    pub(super) fn hold_row(&mut self, ui: &mut egui::Ui) {
        self.hold.refresh(&self.settings, &self.paths);
        let running = self.game.phase().busy();
        let about = hold_about(self.hold.error(), self.hold.file().is_some(), running);
        let can = self.hold.file().is_some() && !running;
        let on = self.hold.on();
        let asked = self.hold_confirm.asked() && !on;
        let mut act = None;
        setting(ui, "Hold my frame rate", &about, |ui| {
            let mut shown = on;
            ui.add_enabled_ui(can, |ui| {
                if toggle(ui, &mut shown).clicked() {
                    act = Some(hold_act(on, asked));
                }
            });
        });
        if asked && can {
            ui.add_space(6.0);
            callout(ui, Icon::Warn, WARN, HOLD_ASK);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if button(ui, None, "Turn on", true, true).clicked() {
                    act = Some(Act::On);
                }
                if button(ui, None, "Cancel", false, true).clicked() {
                    act = Some(Act::Cancel);
                }
            });
        }
        match act {
            Some(Act::Ask) => self.hold_confirm.click(),
            Some(Act::Cancel) => self.hold_confirm.cancel(),
            Some(Act::On) => {
                if self.hold_confirm.confirm() {
                    self.hold.set(true);
                }
            }
            Some(Act::Off) => {
                self.hold_confirm.cancel();
                self.hold.set(false);
            }
            None => {}
        }
    }
}

/// What a click on the switch asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Ask,
    Cancel,
    On,
    Off,
}

/// The click on the switch: on is two clicks (the switch, then "Turn
/// on"), off is one.
fn hold_act(on: bool, asked: bool) -> Act {
    match (on, asked) {
        (true, _) => Act::Off,
        (false, true) => Act::Cancel,
        (false, false) => Act::Ask,
    }
}

/// What the first click says.
const HOLD_ASK: &str = "Not on yet: it lowers detail a step when frames fall short. Turn on is the second click; one click turns it off.";

#[cfg(test)]
mod tests {
    use super::{Act, HOLD_ASK, hold_about, hold_act};

    #[test]
    fn turning_hold_on_asks_first_and_off_is_one_click() {
        assert_eq!(hold_act(false, false), Act::Ask);
        assert_eq!(hold_act(false, true), Act::Cancel);
        assert_eq!(hold_act(true, false), Act::Off);
        assert_eq!(hold_act(true, true), Act::Off);
        assert!((60..=120).contains(&HOLD_ASK.chars().count()), "{HOLD_ASK}");
        assert!(HOLD_ASK.contains("off"), "says the way back: {HOLD_ASK}");
        let row = include_str!("holdrow.rs");
        assert!(row.contains("Act::On =>") && row.contains("self.hold_confirm.confirm()"));
        // Another page or Escape takes the first click back.
        assert!(include_str!("../ui.rs").matches("self.hold_confirm.cancel();").count() >= 2);
    }

    #[test]
    fn the_hold_row_says_its_line_in_60_characters_or_fewer() {
        for (file, running) in [(false, false), (true, true), (true, false)] {
            let about = hold_about(None, file, running);
            assert!(about.chars().count() <= 60, "{about}");
        }
        assert_eq!(hold_about(Some("settings.ini could not be read"), true, false), "settings.ini could not be read");
    }
}
