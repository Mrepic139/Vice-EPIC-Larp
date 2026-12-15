//! The Tools page's "Discord status" section (on or off, the player's own
//! Discord application's ID, how to get one, how it stands) and the Play
//! page's frame rate now, both from [`crate::presence`].

use eframe::egui::{self, RichText, Sense, vec2};

use super::App;
use super::anim;
use super::theme::*;
use super::widgets::{
    self, Icon, bad_line, card_with, chip, divider, icon_line, ok_line, readout, setting, toggle,
    warn_line,
};
use crate::discord::{self, Status};
use crate::run::Phase;

/// Where a Discord application is made.
const PORTAL: &str = "https://discord.com/developers/applications";

impl App {
    /// Hands the page's choice to the status thread (cheap: every frame).
    pub(super) fn sync_presence(&self) {
        if let Some(p) = &self.presence {
            p.configure(self.settings.discord_status, &self.settings.discord_app_id);
        }
    }

    fn presence_report(&self) -> crate::presence::Report {
        self.presence
            .as_ref()
            .map(crate::presence::Presence::report)
            .unwrap_or_default()
    }

    pub(super) fn discord_card(&mut self, ui: &mut egui::Ui) {
        let report = self.presence_report();
        let id = self.settings.discord_app_id.trim().to_owned();
        let on = self.settings.discord_status;
        let running = matches!(self.game.phase(), Phase::Running { .. });
        card_with(
            ui,
            Icon::Globe,
            "Discord status",
            |ui| {
                if report.status == Status::Showing {
                    chip(ui, "On Discord", GOOD);
                }
            },
            |ui| {
                setting(
                    ui,
                    "Show what I play",
                    "While the game runs, Discord friends see Playing on ViceLarp, your card, frame rate \
                     and time played. Sent to the Discord app on this PC only; cleared when the game closes.",
                    |ui| {
                        toggle(ui, &mut self.settings.discord_status);
                    },
                );
                divider(ui);
                setting(
                    ui,
                    "Application ID",
                    "Your own Discord application's: Discord shows its name and picture. Not a secret.",
                    |ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.settings.discord_app_id)
                                .desired_width(ui.available_width().min(230.0))
                                .font(mono(13.0))
                                .margin(vec2(10.0, 7.0))
                                .hint_text("18 or 19 digits"),
                        );
                        if edit.lost_focus() {
                            self.settings.discord_app_id =
                                self.settings.discord_app_id.trim().to_owned();
                        }
                    },
                );
                ui.add_space(4.0);
                if id.is_empty() {
                    steps(ui);
                } else if !discord::valid_id(&id) {
                    warn_line(
                        ui,
                        "An Application ID is 17 to 20 digits, from the General Information page.",
                    );
                } else {
                    match (&report.status, on, running) {
                        (_, false, _) => {
                            icon_line(ui, Icon::Info, "Off: nothing is sent to Discord.", WEAK)
                        }
                        (Status::Showing, ..) => ok_line(ui, "Showing on Discord now."),
                        (Status::Connecting, ..) => {
                            icon_line(ui, Icon::Clock, "Connecting to Discord…", SOFT)
                        }
                        (Status::NotFound, ..) => icon_line(
                            ui,
                            Icon::Info,
                            "Discord is not running on this PC; looking again every 30 seconds.",
                            SOFT,
                        ),
                        (Status::Refused(why), ..) => {
                            bad_line(
                                ui,
                                &format!(
                                    "Discord turned it down: {why}. Check the Application ID."
                                ),
                            );
                        }
                        (Status::Idle, true, _) => {
                            icon_line(
                                ui,
                                Icon::Info,
                                "Shows while the game runs, when Discord is open.",
                                SOFT,
                            );
                        }
                    }
                }
            },
        );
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

/// How to get an Application ID, in three steps. In Glass they sit under
/// the rows' words (past the icons) and as close as lines of text.
fn steps(ui: &mut egui::Ui) {
    if super::glass::on() {
        ui.horizontal_top(|ui| {
            ui.add_space(super::glass::rows::LEAD);
            ui.vertical(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.spacing_mut().item_spacing.y = 6.0;
                step_list(ui);
            });
        });
        return;
    }
    step_list(ui);
}

fn step_list(ui: &mut egui::Ui) {
    let step = |ui: &mut egui::Ui, n: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(n).font(semibold(13.0)).color(ACCENT));
            ui.add_space(4.0);
            add(ui);
        });
    };
    let text = |s: &str| RichText::new(s).size(13.0).color(SOFT);
    ui.label(RichText::new("To turn it on, once:").size(13.0).color(TEXT));
    step(ui, "1", &mut |ui| {
        ui.label(text("Open"));
        super::widgets::link(
            ui,
            RichText::new("discord.com/developers/applications").size(13.0),
            PORTAL,
        );
        ui.label(text("and sign in with your Discord account."));
    });
    step(ui, "2", &mut |ui| {
        ui.label(text(
            "Click New Application, name it ViceLarp (the name your friends see) and create it.",
        ));
    });
    step(ui, "3", &mut |ui| {
        ui.label(text(
            "Copy the Application ID from General Information and paste it above.",
        ));
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new(
            "Optional: under Rich Presence, Art Assets, upload a picture named logo to show beside the status.",
        )
        .size(12.5)
        .color(WEAK),
    );
}
