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
    /// The preview's one drop (`LARPCITY_PREVIEW_DROP`) is made.
    pub preview_dropped: bool,
    /// The settings backups as last read (None: read at the next look).
    pub backups: Option<Vec<crate::setbackup::Kept>>,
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
        // Glass's accent, as picked (read by its widgets as they paint).
        glass::tokens::set_accent(self.settings.prefs.accent_index());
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
    /// the accent and the start page.
    pub(super) fn look_extras(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        super::widgets::divider(ui);
        super::widgets::setting(ui, "Accent", "The colour of Play and of each section's main button.", |ui| {
            const OPTIONS: [(&str, &str, Option<Icon>); 4] = [
                (crate::prefs::ACCENTS[0].0, crate::prefs::ACCENTS[0].1, None),
                (crate::prefs::ACCENTS[1].0, crate::prefs::ACCENTS[1].1, None),
                (crate::prefs::ACCENTS[2].0, crate::prefs::ACCENTS[2].1, None),
                (crate::prefs::ACCENTS[3].0, crate::prefs::ACCENTS[3].1, None),
            ];
            super::widgets::segmented(ui, "qol-accent", &mut self.settings.prefs.accent, &OPTIONS);
        });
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

/// The file to take from a drop: the first one with a path (a drop of
/// several takes the first).
pub fn dropped_path(paths: &[Option<std::path::PathBuf>]) -> Option<std::path::PathBuf> {
    paths.iter().flatten().next().cloned()
}

impl App {
    /// Files dragged over the window: a note over everything saying what a
    /// drop does; a file dropped: read as the Tools page's "Choose a zip…"
    /// reads one, and the Tools page opened on its answer.
    pub(super) fn drop_frame(&mut self, ctx: &egui::Context) {
        #[allow(unused_mut)]
        let (mut hovering, mut dropped) = ctx.input(|i| {
            (!i.raw.hovered_files.is_empty(), dropped_path(&i.raw.dropped_files.iter().map(|f| Some(f.path()).filter(|p| !p.as_os_str().is_empty()).map(std::path::Path::to_path_buf)).collect::<Vec<_>>()))
        });
        // The preview, for screenshots: `LARPCITY_PREVIEW_DROP=hover` shows
        // the note, a path drops that file once, a few seconds in.
        #[cfg(feature = "preview")]
        match std::env::var("LARPCITY_PREVIEW_DROP").ok() {
            Some(v) if v == "hover" => hovering = true,
            Some(v) if !self.qol.preview_dropped && ctx.input(|i| i.time) > 3.0 => {
                self.qol.preview_dropped = true;
                dropped = Some(std::path::PathBuf::from(v));
            }
            Some(_) if !self.qol.preview_dropped => ctx.request_repaint_after(std::time::Duration::from_millis(500)),
            _ => {}
        }
        if let Some(path) = dropped {
            if self.drop_zip(path) {
                self.go(Page::Tools, ctx);
                self.toast(ctx, Icon::Disk, super::theme::GOOD, "Reading the zip: its install offer is on the Tools page");
            } else {
                self.toast(ctx, Icon::Info, super::theme::WEAK, "One moment: the updater is busy (Tools page)");
            }
            return;
        }
        if !hovering {
            return;
        }
        let g = glass::on();
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("qol-drop")));
        let (dim, edge, ink, sub, radius) = if g {
            (glass::tokens::DIM, glass::tokens::TIDE, glass::tokens::TEXT, glass::tokens::TEXT_2, glass::tokens::R_SHEET)
        } else {
            (egui::Color32::from_black_alpha(170), super::theme::ACCENT, super::theme::TEXT, super::theme::SOFT, 4.0)
        };
        p.rect_filled(screen, 0.0, dim);
        let card = egui::Rect::from_center_size(screen.center(), vec2(460.0_f32.min(screen.width() - 48.0), 150.0));
        p.rect(card, radius, if g { egui::Color32::from_rgb(0x1A, 0x16, 0x2C) } else { super::theme::PANEL }, egui::Stroke::new(2.0, edge), egui::StrokeKind::Inside);
        super::widgets::paint_icon(&p, Icon::Disk, card.center() - vec2(0.0, 36.0), 26.0, edge);
        let font = |size: f32, strong: bool| match (g, strong) {
            (true, true) => glass::tokens::strong(size),
            (true, false) => glass::tokens::body(size),
            (false, true) => super::theme::semibold(size),
            (false, false) => super::theme::regular(size),
        };
        p.text(card.center() + vec2(0.0, 6.0), egui::Align2::CENTER_CENTER, "Drop a ViceLarp zip to install it", font(17.0, true), ink);
        p.text(
            card.center() + vec2(0.0, 32.0),
            egui::Align2::CENTER_CENTER,
            "It is checked first; the install offer opens on the Tools page.",
            font(13.0, false),
            sub,
        );
    }
}

#[cfg(test)]
mod drop_tests {
    use std::path::PathBuf;

    #[test]
    fn a_drop_takes_its_first_file_with_a_path() {
        assert_eq!(super::dropped_path(&[]), None);
        assert_eq!(super::dropped_path(&[None]), None);
        let a = PathBuf::from("ViceLarp-1a2b3c4d.zip");
        assert_eq!(super::dropped_path(&[None, Some(a.clone()), Some(PathBuf::from("b.zip"))]), Some(a));
    }

    #[test]
    fn a_file_that_is_not_a_package_gets_the_updaters_own_answer() {
        let dir = std::env::temp_dir().join(format!("qol-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = dir.join("notes.txt");
        std::fs::write(&text, b"not a zip").unwrap();
        let why = crate::update::candidate(&text).map(|_| ()).unwrap_err().to_string();
        assert!(why.contains("Nothing was changed"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

impl App {
    /// "Back up my settings": launcher.ini written first, so the copy is
    /// what the window shows.
    pub(super) fn back_up_settings(&mut self, ctx: &egui::Context) {
        self.save_now();
        self.qol.backups = None;
        match crate::setbackup::back_up(&self.paths.root, &crate::run::now_stamp()) {
            Ok(k) => self.toast(
                ctx,
                Icon::Disk,
                super::theme::GOOD,
                format!("Settings backed up: {} files in {}\\{}", k.files, crate::setbackup::DIR, k.name),
            ),
            Err(e) => self.toast(ctx, Icon::Warn, super::theme::WARN, format!("The settings could not be backed up: {e}")),
        }
    }

    /// Puts a settings backup back (the settings now are backed up first),
    /// and reads launcher.ini again; the play time and the runs stay as
    /// they are now.
    fn restore_settings(&mut self, ctx: &egui::Context, kept: &crate::setbackup::Kept) {
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Info, super::theme::WEAK, "Close the game first: it reads these files while it runs.");
            return;
        }
        self.save_now();
        self.qol.backups = None;
        match crate::setbackup::restore(&self.paths.root, &kept.name, &crate::run::now_stamp()) {
            Ok(done) => {
                if let crate::config::IniRead::Text(text) = crate::config::read_ini(&self.paths.settings_file()) {
                    let mut back = crate::config::Settings::parse(&text);
                    let now = &self.settings;
                    back.play_seconds = now.play_seconds;
                    back.sessions = now.sessions;
                    back.last_played = now.last_played;
                    back.last_report = now.last_report.clone();
                    back.runs = now.runs.clone();
                    back.window = now.window.clone();
                    self.settings = back;
                }
                self.toast(
                    ctx,
                    Icon::Check,
                    super::theme::GOOD,
                    format!(
                        "{} put back from {}. The ones before are backed up as {}. Start ViceLarp again so every part reads them.",
                        if done.files == 1 { "1 settings file".to_owned() } else { format!("{} settings files", done.files) },
                        kept.when(),
                        done.before.name
                    ),
                );
            }
            Err(e) => self.toast(ctx, Icon::Warn, super::theme::WARN, format!("Nothing was put back: {e}")),
        }
    }

    /// Glass's Tools page: "Back up my settings" and the last backups, each
    /// with Restore. Saves have their own backups above.
    pub(super) fn settings_backups_card(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        let ctx = ui.ctx().clone();
        let kept = self.qol.backups.get_or_insert_with(|| crate::setbackup::list(&self.paths.root)).clone();
        let mut back_up = false;
        let mut put_back = None;
        let busy = self.game.phase().busy();
        super::widgets::card(ui, Icon::Disk, "Settings backups", |ui| {
            super::widgets::setting(
                ui,
                "Back up my settings",
                "Every .ini of ViceLarp: the launcher's, larp's, F10's, the controls and each mod's own, into settings-backups\\. Saves are not part of it.",
                |ui| {
                    back_up = super::widgets::button(ui, None, "Back up now", false, true).clicked();
                },
            );
            for k in kept.iter().take(crate::setbackup::LISTED) {
                super::widgets::divider(ui);
                let files = if k.files == 1 { "1 file".to_owned() } else { format!("{} files", k.files) };
                super::widgets::setting(ui, &k.when(), &format!("{files} · restoring backs up the settings now first"), |ui| {
                    if super::widgets::button(ui, None, "Restore", false, !busy)
                        .on_hover_text(format!("{}\\{}", crate::setbackup::DIR, k.name))
                        .clicked()
                    {
                        put_back = Some(k.clone());
                    }
                });
            }
            if kept.is_empty() {
                super::widgets::divider(ui);
                ui.label(
                    egui::RichText::new("No settings backup yet.")
                        .font(glass::tokens::body(glass::tokens::FOOTNOTE))
                        .color(glass::tokens::TEXT_2),
                );
            }
        });
        if back_up {
            self.back_up_settings(&ctx);
        }
        if let Some(k) = put_back {
            self.restore_settings(&ctx, &k);
        }
    }
}
