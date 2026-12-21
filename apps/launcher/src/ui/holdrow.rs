//! The "Hold my frame rate" row of the Graphics page's Frame rate card: the
//! F10 menu's switch, kept in the title's `settings.ini`
//! (`crate::holdswitch`).

use eframe::egui;

use super::App;
use super::widgets::{setting, toggle};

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
    pub(super) fn hold_row(&mut self, ui: &mut egui::Ui) {
        self.hold.refresh(&self.settings, &self.paths);
        let running = self.game.phase().busy();
        let about = hold_about(self.hold.error(), self.hold.file().is_some(), running);
        let can = self.hold.file().is_some() && !running;
        setting(ui, "Hold my frame rate", &about, |ui| {
            let mut on = self.hold.on();
            ui.add_enabled_ui(can, |ui| {
                if toggle(ui, &mut on).changed() {
                    self.hold.set(on);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::hold_about;

    #[test]
    fn the_hold_row_says_its_line_in_60_characters_or_fewer() {
        for (file, running) in [(false, false), (true, true), (true, false)] {
            let about = hold_about(None, file, running);
            assert!(about.chars().count() <= 60, "{about}");
        }
        assert_eq!(hold_about(Some("settings.ini could not be read"), true, false), "settings.ini could not be read");
    }
}
