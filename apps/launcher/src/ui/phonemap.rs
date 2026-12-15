//! The Play page's "Phone map and resume" section: the phone map's switch,
//! its link as text and as a QR code while the game runs, and the Quick
//! Resume switch.

use std::sync::Arc;

use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, pos2, vec2};

use super::App;
use super::theme::*;
use super::widgets::{
    self, Icon, bad_line, callout, card, divider, ok_line, setting, toggle,
};
use crate::fmt;
use crate::modman;
use crate::phonemap::{self, Status, qr};
use crate::quickresume;

/// The QR code's quiet border, in modules (the standard asks for four).
const QUIET: usize = 4;

impl App {
    /// Whether GG Extras loads at the next start (the mod menu on, Kerosene
    /// and GG Extras switched on): it sends the position and keeps the spot.
    pub(super) fn gg_extras_on(&self) -> bool {
        self.settings.mod_menu
            && modman::find(&self.mods, modman::KEROSENE).is_some_and(|m| m.enabled)
            && modman::find(&self.mods, modman::GG_EXTRAS).is_some_and(|m| m.enabled)
    }

    pub(super) fn phone_map_card(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "preview")]
        let status = if preview::begin(ui, &mut self.settings) {
            preview::status()
        } else {
            phonemap::status()
        };
        #[cfg(not(feature = "preview"))]
        let status = phonemap::status();
        // GG Extras is what sends the position and keeps the spot.
        let extras = self.gg_extras_on();

        card(ui, Icon::Globe, "Phone map and resume", |ui| {
            let was = self.settings.phone_map;
            setting(
                ui,
                "Your phone becomes the map",
                "Open a link on your phone, on the same Wi-Fi: a live map with where you are, your waypoint \
                 and nearby markers. Tap it to drop a waypoint pin in the game. Home network only.",
                |ui| {
                    toggle(ui, &mut self.settings.phone_map);
                },
            );
            if self.settings.phone_map != was {
                phonemap::set_wanted(self.settings.phone_map);
            }
            if self.settings.phone_map {
                ui.add_space(4.0);
                if !extras {
                    widgets::warn_line(
                        ui,
                        "Needs Kerosene and GG Extras switched on (Mods, above): GG Extras sends the position from the game.",
                    );
                }
                phone_status(ui, &status);
                callout(
                    ui,
                    Icon::Shield,
                    ACCENT,
                    "The first time, Windows asks whether LarpCity may use the network: allow Private networks. \
                     If your Wi-Fi is set to Public in Windows, the phone cannot connect.",
                );
            }

            divider(ui);
            let was = self.settings.offer_resume;
            setting(
                ui,
                "Offer to resume where I left off",
                "GG Extras keeps your spot, vehicle, time and weather as you play. At the next start, once you \
                 are in free roam, it asks first (F9, Teleport). It never moves you on its own.",
                |ui| {
                    toggle(ui, &mut self.settings.offer_resume);
                },
            );
            if self.settings.offer_resume != was
                && let Err(e) = quickresume::write_flag(self.settings.offer_resume)
            {
                bad_line(
                    ui,
                    &format!("The switch could not be written for GG Extras: {e}"),
                );
            }
            if self.settings.offer_resume {
                ui.add_space(4.0);
                if !extras {
                    widgets::warn_line(
                        ui,
                        "Needs Kerosene and GG Extras switched on (Mods, above).",
                    );
                }
                let kept = last_saved(ui.ctx());
                let line = match kept {
                    Some(at) => format!("A spot was kept {}.", fmt::ago(at, fmt::now())),
                    None => "No spot kept yet: GG Extras keeps one while you play.".to_owned(),
                };
                ui.label(RichText::new(line).size(12.5).color(WEAK));
            }
        });
    }
}

/// The server's state under the switch: where the link will be, the link
/// with its QR code, or why there is none.
fn phone_status(ui: &mut egui::Ui, status: &Status) {
    if let Some(problem) = &status.problem {
        bad_line(ui, problem);
        return;
    }
    let Some(link) = &status.link else {
        let text = if status.game {
            "Starting the phone map..."
        } else {
            "The link shows here while the game runs. It is new each time, so an old one stops working."
        };
        ui.label(RichText::new(text).size(13.0).color(SOFT));
        return;
    };
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        paint_qr(ui, link, 4.0);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                widgets::caps(ui, "Open on your phone", 10.5, FAINT);
                ui.add(egui::Label::new(RichText::new(link).font(mono(19.0)).color(TEXT)).wrap());
                ui.label(
                    RichText::new("Scan the code with the phone's camera, or type the link.")
                        .size(12.5)
                        .color(WEAK),
                );
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if widgets::copy_button(ui, "Copy link", false, true).clicked() {
                        ui.ctx().copy_text(link.clone());
                    }
                });
                ui.add_space(2.0);
                if status.live {
                    ok_line(ui, "The game is sending your position");
                } else {
                    widgets::icon_line(
                        ui,
                        Icon::Clock,
                        "Waiting for GG Extras to send the position (it does once you are in the game)",
                        SOFT,
                    );
                }
                let phones = match status.phones {
                    0 => "No phone has the map open yet".to_owned(),
                    1 => "1 phone has the map open".to_owned(),
                    n => format!("{n} phones have the map open"),
                };
                widgets::icon_line(ui, Icon::Display, &phones, SOFT);
            },
        );
    });
}

/// Paints `link` as a QR code, `module` points a module, dark on a light
/// square with its quiet border.
fn paint_qr(ui: &mut egui::Ui, link: &str, module: f32) {
    let id = egui::Id::unique("phone-map-qr");
    let code = ui.ctx().data_mut(|d| {
        let cached: Option<Arc<(String, Option<qr::Qr>)>> = d.get_temp(id);
        match cached {
            Some(c) if c.0 == link => c,
            _ => {
                // M (about 15% may be damaged); L only for a link too long for it.
                let code = qr::Qr::encode(link.as_bytes(), qr::Ecc::M)
                    .or_else(|| qr::Qr::encode(link.as_bytes(), qr::Ecc::L));
                let made = Arc::new((link.to_owned(), code));
                d.insert_temp(id, Arc::clone(&made));
                made
            }
        }
    });
    let Some(code) = &code.1 else {
        return;
    };
    let n = code.size();
    let side = (n + 2 * QUIET) as f32 * module;
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, TEXT);
    let origin = rect.min + vec2(QUIET as f32 * module, QUIET as f32 * module);
    for y in 0..n {
        let mut x = 0;
        while x < n {
            if !code.dark(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < n && code.dark(x, y) {
                x += 1;
            }
            let min = origin + vec2(start as f32 * module, y as f32 * module);
            p.rect_filled(
                Rect::from_min_max(min, pos2(origin.x + x as f32 * module, min.y + module)),
                0.0,
                Color32::from_rgb(0x0E, 0x0D, 0x0C),
            );
        }
    }
}

/// When GG Extras last kept a spot, read at most every few seconds.
fn last_saved(ctx: &egui::Context) -> Option<u64> {
    let id = egui::Id::unique("quick-resume-kept");
    let now = super::anim::now(ctx);
    let cached: Option<(f64, Option<u64>)> = ctx.data_mut(|d| d.get_temp(id));
    match cached {
        Some((at, kept)) if now - at < 5.0 => kept,
        _ => {
            let kept = quickresume::last_saved();
            ctx.data_mut(|d| d.insert_temp(id, (now, kept)));
            kept
        }
    }
}

/// `LARPCITY_PREVIEW_PHONEMAP=1`: both switches on, a link as a running game
/// would show it, and the section scrolled into view, for screenshots.
#[cfg(feature = "preview")]
mod preview {
    use eframe::egui;

    use crate::config::Settings;
    use crate::phonemap::Status;

    pub fn begin(ui: &mut egui::Ui, settings: &mut Settings) -> bool {
        if std::env::var_os("LARPCITY_PREVIEW_PHONEMAP").is_none() {
            return false;
        }
        settings.phone_map = true;
        settings.offer_resume = true;
        if ui.ctx().cumulative_frame_nr() < 30 {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
        true
    }

    pub fn status() -> Status {
        Status {
            game: true,
            link: Some("http://192.168.178.24:51234/m/7f3a9c0e5b2d4186a0c9e7f1b3d5a28c/".into()),
            problem: None,
            phones: 1,
            live: true,
        }
    }
}
