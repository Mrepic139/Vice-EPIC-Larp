//! About > All updates (Glass): every build's changes, from the built-in
//! whats-new text that ships as `WHATS-NEW.txt`, newest first, each one
//! opening under its title; the newest open. In either look the command
//! palette's "All updates" shows them all in the What's New card.

use std::sync::OnceLock;

use eframe::egui::{self, Align, Layout, RichText, vec2};

use super::widgets::Icon;
use super::{App, glass};
use crate::whatsnew::{self, Entry, Kind};

/// The built-in entries, newest first, read once.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| whatsnew::parse(whatsnew::BUILT_IN))
}

/// The id under which an entry's open state is kept: the newest one is
/// open until closed, the others closed until opened.
fn open_id(entry: &Entry) -> egui::Id {
    egui::Id::unique("qol-all-updates").with(entry.id.as_str())
}

fn kind_colour(kind: Kind) -> egui::Color32 {
    use glass::tokens::*;
    match kind {
        Kind::New => TIDE,
        Kind::Better => TEXT_2,
        Kind::Fixed => SIGNAL,
        Kind::Faster => SODIUM,
    }
}

impl App {
    /// The "All updates" section of Glass's About page (Classic stays as it
    /// was).
    pub(super) fn all_updates_card(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        use glass::tokens::*;
        let all = entries();
        if let Some(newest) = all.first() {
            let id = open_id(newest);
            ui.ctx().data_mut(|d| {
                if d.get_temp::<bool>(id).is_none() {
                    d.insert_temp(id, true);
                }
            });
        }
        super::widgets::card(ui, Icon::Spark, "All updates", |ui| {
            for (i, entry) in all.iter().enumerate() {
                if i > 0 {
                    super::widgets::divider(ui);
                }
                let open = ui
                    .horizontal(|ui| {
                        let open = glass::widgets::disclosure(ui, open_id(entry), &entry.title);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(whatsnew::date(&entry.id)).font(body(FOOTNOTE)).color(TEXT_3));
                        });
                        open
                    })
                    .inner;
                if !open {
                    continue;
                }
                for section in &entry.sections {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.label(RichText::new(section.kind.label()).font(strong(CAPTION)).color(kind_colour(section.kind)));
                    });
                    for item in &section.items {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let (r, _) = ui.allocate_exact_size(vec2(40.0, 18.0), egui::Sense::hover());
                            ui.painter().circle_filled(egui::pos2(r.left() + 30.0, r.center().y), 2.0, kind_colour(section.kind));
                            ui.add(egui::Label::new(RichText::new(item).font(body(FOOTNOTE)).color(TEXT_2)).wrap());
                        });
                    }
                }
                ui.add_space(4.0);
            }
        });
    }

    /// The palette's "All updates": every entry in the What's New card,
    /// in either look.
    pub(super) fn show_all_updates(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.whatsnew.show_whats_new(entries().to_vec(), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_build_is_listed_newest_first_with_something_in_it() {
        let all = entries();
        assert!(all.len() >= 2);
        for pair in all.windows(2) {
            assert!(whatsnew::is_newer(&pair[0].id, &pair[1].id), "{} before {}", pair[0].id, pair[1].id);
        }
        for e in all {
            assert!(!e.title.is_empty() && e.sections.iter().any(|s| !s.items.is_empty()), "{}", e.id);
            assert_ne!(whatsnew::date(&e.id), e.id, "{} has a readable date", e.id);
        }
    }

    #[test]
    fn each_entry_keeps_its_own_open_state() {
        let all = entries();
        assert_ne!(open_id(&all[0]), open_id(&all[1]));
    }
}
