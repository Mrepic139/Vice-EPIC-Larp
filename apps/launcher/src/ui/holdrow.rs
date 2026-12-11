//! The "Hold my frame rate" row of the Graphics page's Frame rate card: the
//! F10 menu's switch, kept in the title's `settings.ini`
//! (`crate::holdswitch`).

use eframe::egui;

use super::App;
use super::widgets::{setting, toggle};

impl App {
    pub(super) fn hold_row(&mut self, ui: &mut egui::Ui) {
        self.hold.refresh(&self.settings, &self.paths);
        let running = self.game.phase().busy();
        let about = match (self.hold.error(), self.hold.file()) {
            (Some(error), _) => error.to_owned(),
            (None, None) => "Start the game once first: this switch is kept in its F10 settings, which the first start makes.".to_owned(),
            (None, Some(_)) if running => "While the game runs, switch it in the F10 menu (Display).".to_owned(),
            (None, Some(_)) => "Experimental. When frames come slower than the cap, a few in-game detail options go down a step at a time, and back up when there is room; never above your own. Not yet measured on any card. Also in F10.".to_owned(),
        };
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
