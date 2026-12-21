//! The Play page's frame rate now, from [`crate::presence`]. (The Discord
//! status keeps going as set, in `ui.rs`; its section on Tools is gone.)

use eframe::egui::{self, Sense, vec2};

use super::App;
use super::anim;
use super::theme::*;
use super::widgets::{self, readout};
use crate::run::Phase;

impl App {
    fn presence_report(&self) -> crate::presence::Report {
        self.presence
            .as_ref()
            .map(crate::presence::Presence::report)
            .unwrap_or_default()
    }

    /// On the Play page while the game runs: its frame rate now, from
    /// `logs\live.txt` (nothing until larp has written it once).
    pub(super) fn live_strip(&mut self, ui: &mut egui::Ui) {
        if !matches!(self.game.phase(), Phase::Running { .. }) {
            return;
        }
        let Some(live) = self.presence_report().live else {
            return;
        };
        let Some(game) = live.game_fps_whole() else {
            return;
        };
        let shown = live
            .frame_generation
            .zip(live.fps_whole())
            .filter(|(_, fps)| *fps != game);
        anim::entering(ui, |ui, _| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                widgets::lamp(ui.painter(), r.center(), GOOD);
                ui.label(widgets::caps_job("Now", display_strong(11.0), TEXT));
                ui.label(widgets::caps_job(
                    "as the game runs, every 5 s",
                    display(11.0),
                    WEAK,
                ));
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let label = if shown.is_some() {
                    "The game's frames"
                } else {
                    "Frame rate"
                };
                readout(ui, 220.0, label, &game.to_string(), "fps", 34.0);
                if let Some((times, fps)) = shown {
                    readout(
                        ui,
                        260.0,
                        &format!("On screen · frame gen {times}x"),
                        &fps.to_string(),
                        "fps",
                        34.0,
                    );
                }
            });
        });
        ui.add_space(28.0);
    }
}
