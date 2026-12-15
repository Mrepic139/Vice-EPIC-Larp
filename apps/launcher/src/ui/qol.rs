//! The launcher's small conveniences, kept in one place on [`super::App`]:
//! the command palette and shortcut sheet (`cmdpal`) and Glass's search
//! on the Graphics page.

use super::cmdpal;

#[derive(Default)]
pub struct Qol {
    /// The command palette and the shortcut sheet.
    pub pal: cmdpal::Palette,
    /// What is typed in Glass's search box on the Graphics page.
    pub graphics_query: String,
}

use eframe::egui::{self, vec2};

use super::widgets::Icon;
use super::{App, Page, glass};

impl App {
    /// Glass's search box at the top of the Graphics page: the rows narrow
    /// to the ones whose name, line or section holds every word typed, and
    /// "No setting matches" stands in for none. True when nothing matches
    /// (the page has nothing more to draw). Classic has no box.
    pub(super) fn graphics_search(&mut self, ui: &mut egui::Ui) -> bool {
        if !glass::on() {
            return false;
        }
        use glass::tokens::*;
        let query = &mut self.qol.graphics_query;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let w = (ui.available_width() * 0.5).clamp(240.0, 420.0);
            let field = ui.add(
                egui::TextEdit::singleline(query)
                    .hint_text("Search settings")
                    .font(body(BODY))
                    .desired_width(w)
                    .margin(vec2(10.0, 7.0)),
            );
            let field = field.on_hover_text("Type part of a setting's name, such as \"tearing\" or \"FSR\"");
            if field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                query.clear();
            }
            if !query.is_empty() && super::widgets::button(ui, None, "Clear", false, true).clicked() {
                query.clear();
            }
        });
        ui.add_space(RHYTHM - 8.0);
        let query = self.qol.graphics_query.clone();
        super::cmdpal::set_filter(ui.ctx(), Page::Graphics, &query);
        if query.trim().is_empty() || !super::cmdpal::matching_rows(super::cmdpal::rows(), Page::Graphics, &query).is_empty() {
            return false;
        }
        let mut clear = false;
        super::widgets::card(ui, Icon::Info, "Search", |ui| {
            clear = glass::rows::empty_state(
                ui,
                Icon::Info,
                "No setting matches",
                &format!("Nothing on this page is called \"{}\". Try another word, such as \"frame\" or \"FSR\".", query.trim()),
                Some(("Clear search", false, true)),
            );
        });
        if clear {
            self.qol.graphics_query.clear();
        }
        super::cmdpal::clear_filter(ui.ctx());
        true
    }
}
