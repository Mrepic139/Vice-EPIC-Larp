//! "This PC" on the Tools page (`crate::telemetry`): the card, its driver,
//! memory and temperature, the processor, memory, Windows, the display and
//! the power plan. Closed until opened; open, it reads every 2 seconds on
//! a thread of its own while it is on screen, and not while the game runs.
//! Read only.

use eframe::egui::{self, RichText};

use super::theme::*;
use super::widgets::{self, Icon, button, card_with};
use super::App;
use crate::telemetry::{self, Sampler};

/// The panel: open or not, and its readings.
#[derive(Default)]
pub struct ThisPcView {
    open: bool,
    sampler: Sampler,
}

impl App {
    pub(super) fn this_pc_card(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_THISPC").is_some() {
            self.this_pc.open = true;
        }
        let open = self.this_pc.open;
        let mut toggle = false;
        let header = |ui: &mut egui::Ui| {
            if button(ui, None, if open { "Close" } else { "Show" }, false, true)
                .on_hover_text("Reads your card, processor, memory and Windows, live while this is open")
                .clicked()
            {
                toggle = true;
            }
        };
        let playing = self.game.phase().busy();
        let reading = self.this_pc.sampler.latest();
        let card = self.card.as_ref().map(|c| (c.name.as_str(), c.vram_mb, c.driver_text()));
        let mut on_screen = false;
        card_with(ui, Icon::Gauge, "This PC", header, |ui| {
            if !open {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Your card, its driver, memory and temperature, the processor, memory, Windows, \
                             display and power plan. Read only: nothing here changes a fan, clock, voltage or \
                             power setting.",
                        )
                        .size(12.5)
                        .color(WEAK),
                    )
                    .wrap(),
                );
                return;
            }
            match &reading {
                Some(r) => {
                    egui::Grid::new("this_pc").num_columns(2).spacing([20.0, 7.0]).show(ui, |ui| {
                        for (name, value) in telemetry::rows(card.clone(), r) {
                            ui.label(widgets::caps_job(name, display_strong(10.5), WEAK));
                            let colour = if value.contains("not available") || value.contains("not known") {
                                WEAK
                            } else {
                                TEXT
                            };
                            ui.label(RichText::new(value).font(semibold(13.0)).color(colour));
                            ui.end_row();
                        }
                    });
                }
                None if playing => {}
                None => {
                    ui.label(RichText::new("Reading…").size(12.5).color(WEAK));
                }
            }
            ui.add_space(4.0);
            let note = if playing {
                "Paused while the game runs, so it costs the game nothing."
            } else {
                "Read every 2 seconds while this is open. Read only: nothing here changes a fan, clock, \
                 voltage or power setting. Temperature, fan and clocks show where Windows reports them."
            };
            ui.add(egui::Label::new(RichText::new(note).size(12.0).color(WEAK)).wrap());
            on_screen = ui.is_rect_visible(ui.min_rect());
        });
        if toggle {
            self.this_pc.open = !open;
            if open {
                self.this_pc.sampler.closed();
            }
        } else if open && on_screen {
            // Drawn on screen: the readings go on (or start).
            self.this_pc.sampler.shown(&self.wake, playing);
        }
    }
}
