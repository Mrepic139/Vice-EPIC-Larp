//! "Find my saves": the notice at the top of the Play page, the button on the
//! Tools page, and the window's side of `crate::savefind` (when it searches by
//! itself, what it announces and remembers in `launcher.ini`).
//!
//! The drawing is all in [`App::savefind_banner`], built from `widgets`
//! only (a `notice_with` for every state); the search and its state are in
//! `crate::savefind`.

use std::cell::Cell;
use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{
    self, Icon, NoticeTone, bad_line, button, icon_line, notice_with, ok_line, warn_line,
};
use crate::fmt;
use crate::run;
use crate::savefind::{self, Event, Notice, SaveSet};

/// What a click on the notice asks for, done once the notice is drawn.
enum Act {
    Use(SaveSet),
    Open(PathBuf),
    NotMine,
    Others,
    Choose,
    Search,
    Cancel,
    Hide,
}

impl App {
    /// The data folder `larp.exe` will use (`crate::saves::data_dir`).
    fn saves_data_dir(&self) -> PathBuf {
        crate::saves::data_dir(&self.settings.environment(&self.paths), &self.paths)
    }

    /// At start: with no saves here, the whole-disk search (unless one found
    /// nothing in the last day); with saves here, the quick look beside this
    /// folder for newer ones, offered without a toast.
    pub(super) fn saves_at_start(&mut self) {
        #[cfg(feature = "preview")]
        if let Ok(kind) = std::env::var("LARPCITY_PREVIEW_SAVES") {
            self.savefind.preview(&kind, fmt::now());
            return;
        }
        let data = self.saves_data_dir();
        let here = !crate::saves::titles_with_saves(&data).is_empty();
        let s = &self.settings;
        if savefind::search_at_start(
            here,
            s.saves_searched,
            &s.saves_searched_for,
            &s.saves_found,
            &data,
            fmt::now(),
        ) {
            self.find_saves();
        } else if here {
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
            let ignore = self
                .settings
                .saves_not_mine
                .iter()
                .map(PathBuf::from)
                .collect();
            self.savefind.start_quick(
                data,
                self.paths.root.clone(),
                local,
                ignore,
                self.wake.clone(),
            );
        }
    }

    /// Searches every fixed drive and larp.exe's own folder for saves.
    pub(super) fn find_saves(&mut self) {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let req = savefind::Request {
            roots: savefind::fixed_drives(),
            extra: savefind::larp_default(local.as_deref())
                .into_iter()
                .collect(),
            here: self.saves_data_dir(),
            ignore: self
                .settings
                .saves_not_mine
                .iter()
                .map(PathBuf::from)
                .collect(),
        };
        self.savefind.start_search(req, self.wake.clone());
    }

    /// A finished search or copy: announced once, and a whole-disk search
    /// remembered.
    pub(super) fn poll_saves(&mut self, ctx: &egui::Context) {
        if self.savefind.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let Some(event) = self.savefind.poll() else {
            return;
        };
        match event {
            Event::Searched { found, whole: true } => {
                if !found.cancelled {
                    self.settings.saves_searched = fmt::now();
                    self.settings.saves_searched_for =
                        self.saves_data_dir().to_string_lossy().into_owned();
                    self.settings.saves_found = found
                        .latest
                        .as_ref()
                        .map(|s| s.data.to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
                match &found.latest {
                    Some(set) => self.toast(
                        ctx,
                        Icon::Disk,
                        GOOD,
                        format!("Hey, we found your saves: {}", set.shown().display()),
                    ),
                    None if !found.cancelled => self.toast(
                        ctx,
                        Icon::Info,
                        WARN,
                        "Hey, we couldn't find your saves. The Play page says what you can do.",
                    ),
                    None => {}
                }
            }
            Event::Searched { .. } => {}
            Event::Used(Ok(done)) => {
                self.toast(ctx, Icon::Check, GOOD, done.short());
                self.refresh_ready(ctx.input(|i| i.time), true);
            }
            Event::Used(Err(e)) => self.toast(
                ctx,
                Icon::Warn,
                BAD,
                format!("Your saves could not be copied: {e}"),
            ),
        }
    }

    /// The Tools page's "Find my saves", with the search's progress.
    pub(super) fn find_saves_row(&mut self, ui: &mut egui::Ui) {
        let searching = self.savefind.searching();
        let mut find = false;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if button(ui, Some(Icon::Spark), "Find my saves", false, !self.savefind.busy())
                .on_hover_text("Looks for LarpCity saves on every drive and in larp's own folder; what it finds shows on the Play page")
                .clicked()
            {
                find = true;
            }
            if searching {
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Looking for your saves… {} folders", fmt::count(self.savefind.looked() as u64)))
                            .size(12.5)
                            .color(SOFT),
                    );
                    widgets::scan_line(ui, 180.0);
                });
                if button(ui, None, "Cancel", false, true).clicked() {
                    cancel = true;
                }
            }
        });
        let words = match &self.savefind.notice {
            Notice::Found(f) => f
                .latest
                .as_ref()
                .map(|s| format!("Found saves in {}: see the Play page.", s.shown().display())),
            Notice::NotFound { .. } => {
                Some("No saves found: the Play page says what you can do.".to_owned())
            }
            _ => None,
        };
        ui.add(
            egui::Label::new(
                RichText::new(words.unwrap_or_else(|| {
                    "Lost your saves after moving or unzipping LarpCity? This looks for them on every drive.".to_owned()
                }))
                .size(12.5)
                .color(WEAK),
            )
            .wrap(),
        );
        if find {
            self.find_saves();
        }
        if cancel {
            self.savefind.cancel();
        }
    }

    /// The notice at the top of the Play page: searching, found, not found,
    /// a folder the player picked, and the copy's result. One notice that
    /// unfolds when it first shows and follows its height from state to
    /// state. Everything it draws is here.
    pub(super) fn savefind_banner(&mut self, ui: &mut egui::Ui) {
        let notice = self.savefind.notice.clone();
        if notice == Notice::Hidden {
            return;
        }
        let now = fmt::now();
        let data = self.saves_data_dir();
        let game_running = self.game.phase().busy();
        let can_use = !game_running && self.moving.is_none() && !self.savefind.busy();
        let use_tip = if game_running {
            "Close the game first: it may be writing its saves."
        } else {
            "This folder's saves are backed up first (save-backups), then these are copied in. \
             The originals stay where they are; nothing is deleted."
        };
        let act: Cell<Option<Act>> = Cell::new(None);
        let show_others = self.savefind.show_others;
        let looked = fmt::count(self.savefind.looked() as u64);

        // A set's folder, what is in it, and how it compares with this folder's.
        let set_lines = |ui: &mut egui::Ui, set: &SaveSet, here: Option<&SaveSet>| {
            ui.add(
                egui::Label::new(
                    RichText::new(set.shown().display().to_string())
                        .font(mono(13.0))
                        .color(TEXT),
                )
                .wrap(),
            );
            ui.add(egui::Label::new(RichText::new(set.summary(now)).size(12.5).color(SOFT)).wrap());
            if let Some(words) = savefind::versus_here(set, here, now) {
                ui.add_space(2.0);
                if set.newest() > here.map_or(0, SaveSet::newest) {
                    ok_line(ui, &words);
                } else {
                    warn_line(ui, &words);
                }
            }
        };
        let use_button = |ui: &mut egui::Ui, set: &SaveSet, label: &str, primary: bool| {
            if button(ui, Some(Icon::Disk), label, primary, can_use)
                .on_hover_text(use_tip)
                .clicked()
            {
                act.set(Some(Act::Use(set.clone())));
            }
        };
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(WEAK)).wrap());
        };
        let buttons = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| add(ui));
        };

        match &notice {
            Notice::Hidden => {}
            Notice::Searching => notice_with(
                ui,
                "savefind",
                NoticeTone::Neutral,
                "Searching",
                &format!("Looking for your saves… {looked} folders"),
                |ui| {
                    widgets::scan_line(ui, ui.available_width().min(420.0));
                    note(
                        ui,
                        "Every drive, Windows' own folders left out. Keep using the launcher meanwhile.",
                    );
                    buttons(ui, &mut |ui| {
                        if button(ui, Some(Icon::Cross), "Cancel", false, true).clicked() {
                            act.set(Some(Act::Cancel));
                        }
                    });
                },
            ),
            Notice::Found(found) => {
                let Some(latest) = &found.latest else { return };
                let (title, tag, tone) = if found.quick {
                    ("Newer saves in another folder", "Newer", NoticeTone::Warn)
                } else {
                    ("Hey, we found your saves", "Found", NoticeTone::Ok)
                };
                notice_with(ui, "savefind", tone, tag, title, |ui| {
                    if found.quick {
                        note(
                            ui,
                            "This folder has saves, but a folder beside it has newer ones. Use them only if they are yours.",
                        );
                        ui.add_space(2.0);
                    }
                    set_lines(ui, latest, found.here.as_ref());
                    buttons(ui, &mut |ui| {
                        use_button(ui, latest, "Use these saves", true);
                        if !found.others.is_empty() {
                            let label = if show_others {
                                "Hide other places"
                            } else {
                                "Show other places"
                            };
                            if button(
                                ui,
                                None,
                                &format!("{label} ({})", found.others.len()),
                                false,
                                true,
                            )
                            .clicked()
                            {
                                act.set(Some(Act::Others));
                            }
                        }
                        if button(ui, Some(Icon::Folder), "Open folder", false, true).clicked() {
                            act.set(Some(Act::Open(latest.shown())));
                        }
                        if button(ui, Some(Icon::Cross), "Not mine", false, true)
                            .on_hover_text("Not your saves: this place is not offered again")
                            .clicked()
                        {
                            act.set(Some(Act::NotMine));
                        }
                    });
                    note(
                        ui,
                        "Your saves here are backed up first. The originals stay where they are.",
                    );
                    if show_others && !found.others.is_empty() {
                        widgets::divider(ui);
                        ui.label(widgets::caps_job(
                            "Other places with saves, newest first",
                            display_strong(10.5),
                            WEAK,
                        ));
                        for (i, other) in found.others.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(6.0);
                            }
                            ui.horizontal_top(|ui| {
                                let room = (ui.available_width() - 210.0).max(200.0);
                                ui.vertical(|ui| {
                                    ui.set_width(room);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    set_lines(ui, other, None);
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Min),
                                    |ui| {
                                        if button(ui, Some(Icon::Folder), "Open", false, true)
                                            .clicked()
                                        {
                                            act.set(Some(Act::Open(other.shown())));
                                        }
                                        use_button(ui, other, "Use these", false);
                                    },
                                );
                            });
                        }
                    }
                });
            }
            Notice::NotFound { found, problem } => notice_with(
                ui,
                "savefind",
                NoticeTone::Warn,
                "Not found",
                "Hey, we couldn't find your saves",
                |ui| {
                    if let Some(found) = found {
                        ui.add(
                            egui::Label::new(
                                RichText::new(found.where_looked()).size(13.0).color(SOFT),
                            )
                            .wrap(),
                        );
                    }
                    note(
                        ui,
                        "Keep them somewhere else, like a USB stick or a backup? Choose the folder yourself: \
                         the data folder, a folder named like 5E1A2B3C, or the saves folder inside one. \
                         New to LarpCity? Then there is nothing to find yet.",
                    );
                    if let Some(problem) = problem {
                        ui.add_space(2.0);
                        warn_line(ui, problem);
                    }
                    buttons(ui, &mut |ui| {
                        if button(
                            ui,
                            Some(Icon::Folder),
                            "Choose the folder myself",
                            true,
                            true,
                        )
                        .clicked()
                        {
                            act.set(Some(Act::Choose));
                        }
                        if button(ui, Some(Icon::Spark), "Search again", false, true).clicked() {
                            act.set(Some(Act::Search));
                        }
                        if button(ui, None, "Hide", false, true).clicked() {
                            act.set(Some(Act::Hide));
                        }
                    });
                },
            ),
            Notice::Picked { set, here } => notice_with(
                ui,
                "savefind",
                NoticeTone::Ok,
                "Saves",
                "Here's what is in the folder you chose",
                |ui| {
                    set_lines(ui, set, here.as_ref());
                    buttons(ui, &mut |ui| {
                        use_button(ui, set, "Use these saves", true);
                        if button(ui, Some(Icon::Folder), "Choose another folder", false, true)
                            .clicked()
                        {
                            act.set(Some(Act::Choose));
                        }
                        if button(ui, Some(Icon::Folder), "Open folder", false, true).clicked() {
                            act.set(Some(Act::Open(set.shown())));
                        }
                        if button(ui, None, "Hide", false, true).clicked() {
                            act.set(Some(Act::Hide));
                        }
                    });
                },
            ),
            Notice::Using => notice_with(
                ui,
                "savefind",
                NoticeTone::Neutral,
                "Copying",
                "Copying your saves in…",
                |ui| {
                    widgets::scan_line(ui, ui.available_width().min(420.0));
                    note(ui, "Backing up this folder's saves first.");
                },
            ),
            Notice::Done(words) => notice_with(
                ui,
                "savefind",
                NoticeTone::Ok,
                "Done",
                "Your saves are in",
                |ui| {
                    ok_line(ui, words);
                    buttons(ui, &mut |ui| {
                        if button(ui, Some(Icon::Check), "OK", true, true).clicked() {
                            act.set(Some(Act::Hide));
                        }
                        if button(ui, Some(Icon::Folder), "Open folder", false, true).clicked() {
                            act.set(Some(Act::Open(data.clone())));
                        }
                    });
                },
            ),
            Notice::Failed(e) => notice_with(
                ui,
                "savefind",
                NoticeTone::Warn,
                "Stopped",
                "We couldn't copy your saves",
                |ui| {
                    bad_line(ui, e);
                    icon_line(
                        ui,
                        Icon::Info,
                        "Nothing was deleted, and the place the saves were found was not changed.",
                        SOFT,
                    );
                    buttons(ui, &mut |ui| {
                        if button(ui, None, "OK", false, true).clicked() {
                            act.set(Some(Act::Hide));
                        }
                    });
                },
            ),
        }

        match act.take() {
            None => {}
            Some(Act::Use(set)) => {
                self.savefind
                    .start_use(set, data, run::now_stamp(), self.wake.clone());
            }
            Some(Act::Open(dir)) => run::open(&dir),
            Some(Act::NotMine) => {
                if let Some(place) = self.savefind.not_mine() {
                    let place = place.to_string_lossy().into_owned();
                    if !self.settings.saves_not_mine.contains(&place) {
                        self.settings.saves_not_mine.push(place);
                    }
                }
            }
            Some(Act::Others) => self.savefind.show_others = !self.savefind.show_others,
            Some(Act::Choose) => {
                if let Some(dir) = pick_saves_folder() {
                    self.savefind.pick(&dir, &data);
                }
            }
            Some(Act::Search) => self.find_saves(),
            Some(Act::Cancel) => self.savefind.cancel(),
            Some(Act::Hide) => self.savefind.notice = Notice::Hidden,
        }
    }
}

#[cfg(windows)]
fn pick_saves_folder() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose the folder with your LarpCity saves (data, a 5E1A2B3C folder, or its saves folder)")
        .pick_folder()
}

#[cfg(not(windows))]
fn pick_saves_folder() -> Option<PathBuf> {
    None
}
