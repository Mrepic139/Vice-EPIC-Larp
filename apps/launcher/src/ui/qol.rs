//! The launcher's small conveniences, kept in one place on [`super::App`]:
//! the command palette and shortcut sheet (`cmdpal`), Glass's search on
//! the Graphics page, the window's maximized state and the start page.

use super::cmdpal;

#[derive(Default)]
pub struct Qol {
    /// The command palette and the shortcut sheet.
    pub pal: cmdpal::Palette,
    /// What is typed in Glass's search box on the Graphics page.
    pub graphics_query: String,
    /// Whether the window is maximized, as last seen (None: not told yet).
    pub maximized: Option<bool>,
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

/// A page's key in `launcher.ini` (`crate::prefs::PAGES`, in the order of
/// the pages).
pub fn page_key(page: Page) -> &'static str {
    let i = super::PAGES.iter().position(|p| p.0 == page).unwrap_or(0);
    crate::prefs::PAGES[i]
}

/// The page of a key; Play for anything else.
pub fn page_of_key(key: &str) -> Page {
    crate::prefs::PAGES.iter().position(|k| *k == key).map_or(Page::Play, |i| super::PAGES[i].0)
}

impl App {
    /// At start: the page the last start ended on, unless "Open on Play"
    /// is on (the preview's page, when it is asked for one, wins).
    pub(super) fn qol_at_start(&mut self) {
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_PAGE").is_some() {
            return;
        }
        self.page = page_of_key(self.settings.prefs.start_page());
    }

    /// Every frame: whether the window is maximized (not while minimized,
    /// so a window minimized from maximized comes back maximized).
    pub(super) fn qol_track(&mut self, ctx: &egui::Context) {
        let (minimized, maximized) = ctx.input(|i| (i.viewport().minimized.unwrap_or(false), i.viewport().maximized));
        if !minimized && let Some(m) = maximized {
            self.qol.maximized = Some(m);
        }
    }

    /// As the window closes: the page and the maximized state, kept for the
    /// next start (only then, so a page change writes nothing).
    pub(super) fn qol_on_exit(&mut self) {
        if let Some(m) = self.qol.maximized {
            self.settings.prefs.maximized = m;
        }
        self.settings.prefs.last_page = page_key(self.page).to_owned();
    }

    /// Under the look's switch, in Glass only (Classic stays as it was):
    /// the start page.
    pub(super) fn look_extras(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        super::widgets::divider(ui);
        super::widgets::setting(
            ui,
            "Open on Play every start",
            "Off: the launcher opens on the page you left it on.",
            |ui| {
                super::widgets::toggle(ui, &mut self.settings.prefs.start_on_play);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_a_key_and_back() {
        for (page, ..) in super::super::PAGES {
            assert_eq!(page_of_key(page_key(page)), page);
        }
        assert_eq!(page_key(Page::Graphics), "graphics");
        assert_eq!(page_of_key("nonsense"), Page::Play);
    }
}

/// Where screenshots of the game land: Windows' own captures (Win+Alt+
/// PrtScn, the Game Bar) under the user's Videos, else Win+PrtScn's under
/// Pictures; the captures folder when neither is there yet.
pub fn screenshot_dir(profile: &std::path::Path, is_dir: impl Fn(&std::path::Path) -> bool) -> std::path::PathBuf {
    let captures = profile.join("Videos").join("Captures");
    let shots = profile.join("Pictures").join("Screenshots");
    if is_dir(&captures) || !is_dir(&shots) { captures } else { shots }
}

impl App {
    /// Glass's "Folders and cache" row on the Tools page: the game's folder
    /// and where screenshots land, after the launcher's own folders.
    pub(super) fn more_folder_buttons(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        let game = crate::config::clean_path(&self.settings.game_dir).map(std::path::PathBuf::from);
        let shots = std::env::var_os("USERPROFILE").map(|p| screenshot_dir(std::path::Path::new(&p), std::path::Path::is_dir));
        for (name, dir, create) in [("Game", game, false), ("Screenshots", shots, true)] {
            let hover = dir.as_ref().map_or_else(|| "Not known on this PC yet".to_owned(), |d| d.display().to_string());
            if super::widgets::button(ui, Some(Icon::Folder), name, false, dir.is_some()).on_hover_text(hover).clicked()
                && let Some(dir) = dir
            {
                // Windows makes the captures folder at the first capture.
                if create {
                    let _ = std::fs::create_dir_all(&dir);
                }
                crate::run::open(&dir);
            }
        }
    }
}

#[cfg(test)]
mod folder_tests {
    use std::path::{Path, PathBuf};

    #[test]
    fn screenshots_open_where_windows_keeps_them() {
        let p = Path::new("/profile");
        let captures = PathBuf::from("/profile/Videos/Captures");
        let shots = PathBuf::from("/profile/Pictures/Screenshots");
        assert_eq!(super::screenshot_dir(p, |d| d == captures), captures);
        assert_eq!(super::screenshot_dir(p, |d| d == shots), shots);
        assert_eq!(super::screenshot_dir(p, |_| true), captures);
        assert_eq!(super::screenshot_dir(p, |_| false), captures);
    }
}
