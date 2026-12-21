//! The launcher's pages: Play, Graphics, Controls, Tools and About (Runs is
//! in `runspage`).

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2,
};

use super::theme::*;
use super::widgets::{
    self, Icon, NoticeTone, bad_line, button, callout, card, card_with, chip, combo, divider,
    keycap, ok_line, segmented, setting, stat, toggle,
};
use super::{App, anim, askfirst, elevated, less, pick_folder, vendor_name};
use crate::config;
use crate::fmt;
use crate::gpu;
use crate::modman;
use crate::ready::{self, Level};
use crate::keyref;
use crate::readysum;
use crate::run;

/// The width of a setting's drop-down.
const COMBO_W: f32 = 270.0;

impl App {
    /// Under the game-folder row: a scan sweeping to and fro while the
    /// drives are searched, then a one-click list of the installs found that
    /// are not already chosen.
    pub(super) fn detect_strip(&mut self, ui: &mut egui::Ui) {
        if self.detect_busy() {
            let scanned = self.detect_scanned();
            let text = if scanned > 0 {
                format!(
                    "Scanning your drives for the game… {} folders",
                    fmt::count(scanned as u64)
                )
            } else {
                "Scanning your drives for the game…".to_owned()
            };
            ui.label(RichText::new(text).size(12.5).color(SOFT));
            widgets::scan_line(ui, ui.available_width().min(420.0));
            // The count of folders read, while it climbs.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        let Some(found) = self.detected() else {
            return;
        };
        let current = config::clean_path(&self.settings.game_dir);
        let others: Vec<_> = found
            .into_iter()
            .filter(|c| current.as_deref() != Some(c.dir.to_string_lossy().as_ref()))
            .take(4)
            .collect();
        if others.is_empty() {
            return;
        }
        ui.add_space(4.0);
        widgets::caps(ui, "Detected installs", 10.5, WEAK);
        for c in others {
            ui.horizontal(|ui| {
                if button(ui, None, "Use", false, true).clicked() {
                    self.settings.game_dir = c.dir.to_string_lossy().into_owned();
                }
                let note = if c.markers.is_empty() {
                    String::new()
                } else {
                    format!("   ·   {}", c.markers.join(", "))
                };
                ui.label(
                    RichText::new(format!("{}{note}", c.dir.display()))
                        .font(mono(12.5))
                        .color(TEXT),
                );
            });
        }
    }

    /// The Graphics page's AMD FSR card (AMD cards only): the FSR versions
    /// and AMD's frame generation switches, each "F10 menu decides" until
    /// picked here. Every switch is one `larp.exe` already reads. Under each
    /// version, what AMD's runtime offers on this card (`crate::fsrprobe`),
    /// asked again by "Check again".
    fn amd_fsr_card(&mut self, ui: &mut egui::Ui, rdna4: bool, amd: bool) {
        let shown = self.fsr_shown();
        let asked = self.fsr_wanted();
        let can_ask = !self.fsr_probe.busy() && !self.game.phase().busy();
        let mut again = false;
        let header = |ui: &mut egui::Ui| {
            if asked
                && button(ui, None, "Check again", false, can_ask)
                    .on_hover_text(
                        "Asks AMD's runtime again which FSR versions your card is offered, in a process of its own \
                         (a few seconds)",
                    )
                    .clicked()
            {
                again = true;
            }
        };
        card_with(ui, Icon::Spark, "AMD FSR", header, |ui| {
            // (Shown on another card only while one is set, so it can be put back.)
            if !amd {
                ui.label(
                    RichText::new("Set while a Radeon was in. \"F10 menu decides\" on each puts it back.")
                        .size(12.0)
                        .color(WEAK),
                );
                ui.add_space(4.0);
            }
            setting(
                ui,
                "FSR version",
                if rdna4 {
                    "Newest runs FSR 4, AMD's machine-learning upscaler, on your RX 9000. FSR 3.1 is the older one."
                } else {
                    "Newest takes the newest version AMD's runtime offers your card. FSR 3.1 takes less of each frame."
                },
                |ui| {
                    combo(
                        ui,
                        "fsr_version",
                        &mut self.settings.fsr_version,
                        config::FSR_VERSIONS,
                        COMBO_W,
                    );
                },
            );
            offered_row(ui, &shown, false, rdna4);
            divider(ui);
            setting(
                ui,
                "FSR frame generation version",
                if rdna4 {
                    "Newest runs FSR 4's machine-learning frame generation on your RX 9000 (Windows 11). FSR 3.1 is the fallback if it stutters or flickers."
                } else {
                    "FSR 4's frame generation needs an RX 9000; your card runs FSR 3.1 either way."
                },
                |ui| {
                    combo(
                        ui,
                        "fsr_fg_version",
                        &mut self.settings.fsr_fg_version,
                        config::FSR_FG_VERSIONS,
                        COMBO_W,
                    );
                },
            );
            offered_row(ui, &shown, true, rdna4);
            divider(ui);
            setting(
                ui,
                "AMD frame pacing",
                "AMD's own frame generation swap chain, whose driver spaces the frames (RX 9000, Adrenalin 26.10.1 or later). Off until seen working on players' cards: try it if generated frames feel uneven.",
                |ui| {
                    combo(
                        ui,
                        "fsr_fg_pacing",
                        &mut self.settings.fsr_fg_pacing,
                        config::FSR_SWITCHES,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Frame generation on async compute",
                "Generates on a compute queue of its own, beside the game's drawing. Off until seen working on players' cards: try it with FSR frame generation at 2x.",
                |ui| {
                    combo(
                        ui,
                        "fg_async",
                        &mut self.settings.fg_async,
                        config::FSR_SWITCHES,
                        COMBO_W,
                    );
                },
            );
        });
        if again {
            self.fsr_probe.again();
        }
    }

    /// Under the Upscaler setting: the version that answered in the latest
    /// run, as larp logged it, and what it means on this card ([`ran_line`]).
    fn upscaler_ran_line(&self, ui: &mut egui::Ui, ran: Option<&str>, generation: Option<&str>) {
        match ran_line(ran, generation, &self.settings.fsr_version, &self.settings.upscaler) {
            Some(RanLine::Ok(text)) => ok_line(ui, &text),
            Some(RanLine::Warn(text)) => widgets::warn_line(ui, &text),
            Some(RanLine::Note(text)) if super::glass::on() => {
                // Glass: under the row's words, past its icon.
                let lead = super::glass::rows::LEAD as i8;
                egui::Frame::NONE.inner_margin(egui::Margin { left: lead, ..Default::default() }).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(WEAK)).wrap());
                });
            }
            Some(RanLine::Note(text)) => {
                ui.label(RichText::new(text).size(12.0).color(WEAK));
            }
            None => {}
        }
    }

    /// The Mods card on the Play page (in Glass, "Your mods" on the Mods
    /// page): the master Mod Menu switch, then a
    /// manager that lists the mods the runtime would load and turns each on or
    /// off. Mod-manager ideas adapted from VISE, Kerosene, Ignition,
    /// AmericasLauncher and VI-Launcher (see About → Credits).
    pub(super) fn mods_card(&mut self, ui: &mut egui::Ui) {
        if self.settings.mod_menu && !self.mods_scanned {
            self.refresh_mods();
        }
        let mods = self.mods.clone();
        let mut toggle_mod: Option<(usize, bool)> = None;
        let mut update_mod: Option<(u64, String)> = None;
        let mut rescan = false;
        let mut open = false;
        let (tool_title, tool_output) = self.tool.snapshot();
        let tool_busy = self.tool.is_busy() || self.game.phase().busy();
        let getting = self.tool.is_busy() && tool_title == "Get Kerosene";
        let extras_src = self.paths.root.join("extras").join(modman::GG_EXTRAS);
        let have_extras = extras_src.is_file();
        let mut get_kerosene = false;
        let mut add_gg = false;
        // The mod library, a page of its own, by the card's name.
        let found = self.modlib.entries.len();
        let mut browse = false;
        // On the Mods page itself (Glass) the library is the rest of it.
        let here = self.page == super::Page::Mods;
        let browse_button = |ui: &mut egui::Ui| {
            if here {
                return;
            }
            let words = if found > 0 {
                format!("Browse {} mods  →", fmt::count(found as u64))
            } else {
                "Browse mods  →".to_owned()
            };
            if button(ui, None, &words, false, true)
                .on_hover_text("The mod library: mods for larp on GitHub, and the ones ViceLarp checked (Ctrl+2)")
                .clicked()
            {
                browse = true;
            }
        };

        let title = if here { "Your mods" } else { "Mods" };
        let glass = super::glass::on();
        card_with(ui, Icon::Spark, title, browse_button, |ui| {
            self.profiles_row(ui);
            divider(ui);
            let menu_words = match (glass, self.settings.mod_menu) {
                (false, _) => "The in-game menu (F11) — and the master switch for loading mods.",
                (true, true) => "On: F11 in game opens it. It is also the switch that loads your mods.",
                (true, false) => "Off: a plain game. No menu, no F11, and no mod is loaded.",
            };
            setting(ui, "Mod Menu (GG Engine)", menu_words, |ui| {
                toggle(ui, &mut self.settings.mod_menu);
            });
            if glass {
                if self.settings.mod_menu {
                    let tool = (tool_title.as_str(), &*tool_output, getting, tool_busy);
                    // The mod update watcher: library mods with a newer release.
                    let newer = (self.trial.newer(), self.paths.root.join("mods"));
                    let asked = mods_rows_glass(ui, &mods, &self.paths.root, have_extras, tool, (&newer.0, &newer.1));
                    update_mod = asked.update;
                    get_kerosene = asked.get_kerosene;
                    add_gg = asked.add_gg;
                    open = asked.open;
                    rescan = asked.rescan;
                    toggle_mod = asked.toggle;
                    let on = mods.iter().filter(|m| m.enabled).count();
                    self.hunt_mods_row(ui, on);
                }
                return;
            }
            ui.add_space(4.0);
            if !self.settings.mod_menu {
                ui.label(
                    RichText::new(
                        "Off — a plain game: the in-game menu, its F11 key, and every mod are left out.",
                    )
                    .size(12.5)
                    .color(WEAK),
                );
                return;
            }
            ok_line(ui, "On — press F11 in-game to open the menu.");
            divider(ui);

            // Kerosene, the full mod menu, and GG Extras, LarpCity's addon for it.
            let kerosene = modman::find(&mods, modman::KEROSENE);
            let gg = modman::find(&mods, modman::GG_EXTRAS);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mod menu — Kerosene").font(semibold(14.0)).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if kerosene.is_some() { "Reinstall" } else { "Get Kerosene" };
                    if button(ui, None, label, kerosene.is_none(), !tool_busy)
                        .on_hover_text(format!(
                            "Kerosene {} (by ACDevkit) from its GitHub release, checked by SHA-256, into mods\\. \
                             Only ViceHook, Kerosene and its data folder; your Kerosene settings are kept.",
                            ready::KEROSENE_VERSION
                        ))
                        .clicked()
                    {
                        get_kerosene = true;
                    }
                });
            });
            match kerosene {
                Some(k) if k.enabled => ok_line(
                    ui,
                    "Installed — F3 opens it in game (its keys are moved off ViceLarp's F5–F11).",
                ),
                Some(_) => widgets::warn_line(ui, "Installed, but switched off in the list below."),
                None => {
                    ui.label(
                        RichText::new(
                            "God mode, vehicle and ped spawner, 1,400+ teleports, weather, wardrobe and more. \
                             One click installs the release ViceLarp checked, verified by SHA-256.",
                        )
                        .size(12.0)
                        .color(WEAK),
                    );
                }
            }
            if getting {
                ui.label(
                    RichText::new("Installing Kerosene: downloading and checking...")
                        .size(12.0)
                        .color(SOFT),
                );
            } else if tool_title == "Get Kerosene" {
                let last = tool_output
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or_default();
                if !last.is_empty() {
                    ui.label(RichText::new(last).size(12.0).color(WEAK));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("GG Extras — ViceLarp's addon for Kerosene")
                        .font(semibold(14.0))
                        .color(TEXT),
                );
                if gg.is_none() && have_extras {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, None, "Add GG Extras", false, !tool_busy)
                            .on_hover_text("Copies extras\\GG-Extras.asi into mods\\")
                            .clicked()
                        {
                            add_gg = true;
                        }
                    });
                }
            });
            match (gg, have_extras) {
                (Some(_), _) => ok_line(ui, "Added — in Kerosene's menu: Addons > GG Extras."),
                (None, true) => {
                    ui.label(
                        RichText::new(
                            "Auto teleport to waypoint, blink, sky drop, back to where you died, last vehicle, go back. \
                             Needs Kerosene.",
                        )
                        .size(12.0)
                        .color(WEAK),
                    );
                }
                (None, false) => {
                    ui.label(
                        RichText::new(
                            "In the release zip's extras\\ folder: copy GG-Extras.asi into mods\\.",
                        )
                        .size(12.0)
                        .color(WEAK),
                    );
                }
            }
            divider(ui);

            let on = mods.iter().filter(|m| m.enabled).count();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Installed mods — {on} on / {} total", mods.len()))
                        .font(semibold(14.0))
                        .color(TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, Some(Icon::Folder), "Open folder", false, true)
                        .on_hover_text("Open the mods\\ folder in Explorer")
                        .clicked()
                    {
                        open = true;
                    }
                    if button(ui, None, "Rescan", false, true).clicked() {
                        rescan = true;
                    }
                });
            });
            ui.label(
                RichText::new("Mods are native code (.dll / .asi). Add only ones you trust.")
                    .size(12.0)
                    .color(WEAK),
            );
            ui.add_space(6.0);

            if mods.is_empty() {
                ui.label(
                    RichText::new(
                        "No mods yet — drop .dll or .asi files in the mods\\ folder, then Rescan.",
                    )
                    .size(12.5)
                    .color(WEAK),
                );
            } else {
                for (i, m) in mods.iter().enumerate() {
                    // Keyed by the mod, not its place: a mod added above
                    // does not hand its switch's motion to the next row.
                    ui.push_id(m.display.to_ascii_lowercase(), |ui| ui.horizontal(|ui| {
                        let mut en = m.enabled;
                        if toggle(ui, &mut en).changed() {
                            toggle_mod = Some((i, en));
                        }
                        let colour = if m.enabled { TEXT } else { WEAK };
                        ui.add_space(4.0);
                        let suffix = if m.enabled { "" } else { "   (off)" };
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{}{suffix}", m.display))
                                    .size(13.0)
                                    .color(colour),
                            )
                            .truncate(),
                        )
                        .on_hover_text(m.path.display().to_string());
                    }));
                }
            }
            self.hunt_mods_row(ui, on);
        });

        // Apply the chosen action outside the card's borrow of `self`.
        if browse {
            let ctx = ui.ctx().clone();
            self.go(super::Page::Mods, &ctx);
        }
        if let Some((i, en)) = toggle_mod
            && !self.mods_held(ui.ctx())
        {
            if let Some(m) = self.mods.get(i).cloned() {
                let switched = crate::modman::set_enabled(&m, en);
                if let Some(why) = crate::modman::switch_failed(&m.display, &switched) {
                    self.toast(ui.ctx(), Icon::Info, BAD, why);
                }
            }
            self.refresh_mods();
        }
        if rescan {
            self.refresh_mods();
        }
        if let Some((id, repo)) = update_mod {
            let ctx = ui.ctx().clone();
            self.trial_download(&ctx, id, &repo);
        }
        if open {
            let dir = self.mods_folder();
            Self::open_folder(&dir);
        }
        if get_kerosene && !self.mods_held(ui.ctx()) {
            let to = self.mods_folder();
            self.tool.spawn("Get Kerosene", self.wake.clone(), move || {
                ready::fetch(ready::Fetch::Kerosene, &to)
            });
        }
        if add_gg && !self.mods_held(ui.ctx()) {
            let ctx = ui.ctx().clone();
            match modman::add_copy(&extras_src, &self.mods_folder()) {
                Ok(_) => self.toast(&ctx, Icon::Check, GOOD, "GG Extras added to mods\\"),
                Err(e) => self.toast(
                    &ctx,
                    Icon::Info,
                    BAD,
                    format!("Couldn't add GG Extras: {e}"),
                ),
            }
            self.refresh_mods();
        }
    }

    /// After a run that ended badly or did not start: what happened, with
    /// the logs and the game's output a click away.
    fn ended_notice(&mut self, ui: &mut egui::Ui) {
        // A round of the mod hunt: its own notice says what happened.
        if self.run_kind == super::RunKind::Hunt {
            return;
        }
        let safe = self.run_kind == super::RunKind::Safe;
        let (title, body, zip) = match self.game.phase() {
            run::Phase::Ended { code, zip, .. } if code != Some(0) => (
                if safe {
                    "The game ended with an error in safe mode"
                } else {
                    "The game ended with an error"
                },
                format!(
                    "{}{}",
                    if safe {
                        "Every mod was off, so no mod caused it. "
                    } else {
                        ""
                    },
                    match &zip {
                        Some(z) => format!(
                            "Its logs are zipped in {}. Its last lines are under Game output below.",
                            z.display()
                        ),
                        None => "Its last lines are under Game output below.".to_owned(),
                    }
                ),
                zip,
            ),
            run::Phase::Failed(e) => ("The game could not start", e, None),
            _ => return,
        };
        let has_output = self.game.lines.lock().is_ok_and(|l| !l.is_empty());
        let mut buttons = Vec::new();
        if zip.is_some() {
            buttons.push("Open logs");
        }
        if has_output {
            buttons.push(if self.show_output {
                "Hide the output"
            } else {
                "Show the output"
            });
        }
        match widgets::notice(ui, "game-ended", NoticeTone::Warn, title, &body, &buttons) {
            Some(i) if buttons[i] == "Open logs" => {
                if let Some(zip) = &zip {
                    run::open(zip.parent().unwrap_or(&self.paths.logs()));
                }
            }
            Some(_) => self.show_output = !self.show_output,
            None => {}
        }
    }

    pub(super) fn play_page(&mut self, ui: &mut egui::Ui) {
        self.savefind_banner(ui);
        self.hunt_notice(ui);
        self.trial_notice(ui);
        self.ended_notice(ui);
        self.test_notice(ui);
        self.askfirst_notices(ui);
        self.autopilot_notice(ui);
        self.away_notice(ui);
        self.hero(ui);
        self.firstrun_card(ui);
        self.live_strip(ui);
        self.last_run_strip(ui);
        self.photos_card(ui);
        // Glass's hero has the play time, the sessions and today's play.
        if !super::glass::on() {
            self.stats_row(ui);
        }

        if super::glass::on() {
            self.glass_game_folder(ui);
        } else {
        card(ui, Icon::Folder, "Game folder", |ui| {
            ui.label(
                RichText::new("The folder that holds game_scarlett_master.exe.")
                    .size(13.0)
                    .color(SOFT),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 236.0).max(160.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.settings.game_dir)
                        .desired_width(w)
                        .font(mono(13.0))
                        .margin(vec2(10.0, 7.0))
                        .hint_text("D:\\Games\\...\\Content"),
                );
                if edit.lost_focus() {
                    self.settings.game_dir =
                        self.settings.game_dir.trim().trim_matches('"').to_owned();
                }
                let scanning = self.detect_busy();
                if button(ui, None, "Auto-detect", false, !scanning)
                    .on_hover_text("Sweep every drive for the game and pick it for you")
                    .clicked()
                {
                    self.start_detect();
                }
                if button(ui, None, "Browse…", true, true)
                    .on_hover_text("Pick the folder in a dialog")
                    .clicked()
                    && let Some(dir) = pick_folder()
                {
                    self.settings.game_dir = dir.to_string_lossy().into_owned();
                }
            });
            ui.add_space(2.0);
            self.detect_strip(ui);
            match self.settings.game_exe() {
                Some(exe) if exe.is_file() => ok_line(ui, &format!("Found {}", exe.display())),
                Some(exe) => bad_line(ui, &format!("{} is not there", exe.display())),
                None => bad_line(ui, "No folder picked yet"),
            }
            if !self.paths.larp_exe.is_file() {
                bad_line(
                    ui,
                    &format!(
                        "{} is missing: keep ViceLarp.exe in the Larp folder next to bin\\",
                        self.paths.larp_exe.display()
                    ),
                );
            }
        });
        }

        self.ready_card(ui);
        self.prep_card(ui);
        // Glass has them on the Mods page, with the library.
        if !super::glass::on() {
            self.mods_card(ui);
        }
        self.phone_map_card(ui);

        let ctx = ui.ctx().clone();
        let mut apply = false;
        card_with(
            ui,
            Icon::Chip,
            "Your system",
            |ui| {
                if self.card.is_some()
                    && button(ui, None, "Use recommended", false, true)
                        .on_hover_text("Console by memory, the card's upscaler, and a frame cap that fits your display")
                        .clicked()
                {
                    apply = true;
                }
            },
            |ui| match &self.card {
                Some(c) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&c.name).font(semibold(17.0)).color(TEXT));
                        chip(ui, vendor_name(c), WEAK);
                    });
                    ui.add_space(4.0);
                    let mut figures: Vec<(&str, String, &str)> =
                        vec![("Video memory", ((c.vram_mb + 512) / 1024).to_string(), "GB")];
                    if let Some(hz) = self.refresh_hz {
                        figures.push(("Display", hz.to_string(), "Hz"));
                    }
                    if let Some(generation) = c.amd_generation() {
                        figures.push(("Architecture", generation.to_owned(), ""));
                    }
                    let w = ((ui.available_width() - 16.0 * 2.0) / 3.0).max(120.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        for (label, value, unit) in &figures {
                            widgets::readout(ui, w, label, value, unit, 34.0);
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Recommended: {} profile, {} upscaling",
                            config::label(config::CONSOLES, c.recommended_console())
                                .split(' ')
                                .take(2)
                                .collect::<Vec<_>>()
                                .join(" "),
                            config::label(config::UPSCALERS, c.recommended_upscaler())
                        ))
                        .size(13.0)
                        .color(SOFT),
                    );
                    let notes = c.notes();
                    if !notes.is_empty() {
                        ui.add_space(2.0);
                        for note in notes {
                            widgets::icon_line(ui, Icon::Info, &note, SOFT);
                        }
                    }
                }
                None => callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "No DirectX 12 card was found. The game needs one with shader model 6.6 and ray tracing.",
                ),
            },
        );
        if apply {
            self.apply_recommended(&ctx);
        }

        card(ui, Icon::Bolt, "This session", |ui| {
            setting(
                ui,
                "Console profile",
                "Series X needs a 16 GB card; Series S fits 8 to 12 GB.",
                |ui| {
                    combo(
                        ui,
                        "session_console",
                        &mut self.settings.console,
                        config::CONSOLES,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Frame-rate cap",
                "Above 60 drives ViceLarp's faster frame clock.",
                |ui| {
                    combo(
                        ui,
                        "session_fps",
                        &mut self.settings.frame_rate,
                        config::FRAME_RATES,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Minimize while playing",
                "The launcher steps aside and comes back when the game closes.",
                |ui| {
                    toggle(ui, &mut self.settings.minimize_while_playing);
                },
            );
            divider(ui);
            setting(
                ui,
                "Power plan",
                "High performance keeps the processor's clocks up while the game runs, then puts your plan back. Not measured on your PC; left alone on two-die X3D Ryzens.",
                |ui| {
                    combo(
                        ui,
                        "session_power",
                        &mut self.settings.power_plan,
                        crate::pccheck::POWER_PLANS,
                        COMBO_W,
                    );
                },
            );
        });

        self.output_card(ui);
    }

    /// The top of the Play page: whether the game can start, large, with
    /// what is not ready under it (each with its fix), and how the next run
    /// will be set beside it; while the drives are swept or a move copies,
    /// how far it is.
    fn hero(&mut self, ui: &mut egui::Ui) {
        if super::glass::on() {
            self.glass_hero(ui);
            return;
        }
        let pace = self.pace_words();
        let frame_gen = self.fg_spec();
        let summary = (self.ready() && self.moving_percent().is_none()).then(|| self.ready_summary(ui.input(|i| i.time)));
        let (title, sub) = if let (Some(pct), Some(m)) = (self.moving_percent(), &self.moving) {
            (
                "Bringing your things over",
                format!(
                    "Compiled shaders and mods from {}: {pct}%. Play is ready when it finishes.",
                    m.from.display()
                ),
            )
        } else if self.ready() && summary.as_ref().is_some_and(|s| s.as_ref().is_some_and(|s| s.items.first().is_some_and(|i| i.level == Level::Bad))) {
            ("Almost ready", pace)
        } else if self.ready() {
            ("Ready when you are", pace)
        } else if !self.game_ok() {
            (
                "Let's find your game",
                "Point ViceLarp at the folder with game_scarlett_master.exe below.".to_owned(),
            )
        } else {
            (
                "Almost there",
                "bin\\larp.exe is missing: keep ViceLarp.exe in the Larp folder.".to_owned(),
            )
        };
        let moving = self.moving_percent();
        let sweeping = self.detect_busy() && !self.game_ok();
        let scanned = self.detect_scanned();
        let upscaler = match self.settings.upscaler.as_str() {
            "" => "From F10".to_owned(),
            u => config::label(config::UPSCALERS, u),
        };
        // The card and display are in the top bar: here, how the run is set.
        let spec: Vec<(&str, String)> = vec![
            ("Profile", super::short_console(&self.settings.console).to_owned()),
            ("Controls", super::short_controls(&self.settings.controls).to_owned()),
            ("Upscaler", upscaler),
            ("Frame gen", frame_gen),
        ];
        let blocked = self.fix_blocked();
        let mut fix = None;

        anim::entering(ui, |ui, _| {
            let width = ui.available_width();
            let wide = width >= 760.0;
            let left_w = if wide { width * 0.6 } else { width };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(
                    vec2(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left_w);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new(title).font(display_light(46.0)).color(TEXT),
                            )
                            .wrap(),
                        );
                        ui.add(egui::Label::new(RichText::new(sub).size(14.5).color(SOFT)).wrap());
                        if let Some(pct) = moving {
                            ui.add_space(6.0);
                            progress(ui, left_w.min(420.0), pct);
                        } else if sweeping {
                            ui.add_space(8.0);
                            widgets::scan_line(ui, left_w.min(420.0));
                            let text = if scanned > 0 {
                                format!(
                                    "Scanning your drives for the game… {} folders",
                                    fmt::count(scanned as u64)
                                )
                            } else {
                                "Scanning your drives for the game…".to_owned()
                            };
                            ui.label(RichText::new(text).size(12.5).color(WEAK));
                        }
                        if let Some(summary) = &summary {
                            ui.add_space(12.0);
                            fix = summary_rows(ui, summary.as_ref(), blocked);
                        }
                    },
                );
                if wide {
                    let gap = width * 0.06;
                    ui.add_space(gap);
                    let spec_w = width - left_w - gap;
                    ui.allocate_ui_with_layout(
                        vec2(spec_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(spec_w);
                            ui.add_space(4.0);
                            spec_list(ui, &spec);
                        },
                    );
                }
            });
        });
        ui.add_space(40.0);
        if let Some(f) = fix {
            self.apply_fix(ui.ctx(), f);
        }
    }

    /// The ready checks and the shaders, summed up for the hero; `None`
    /// while the checks are still being made.
    pub(super) fn ready_summary(&mut self, now: f64) -> Option<readysum::Summary> {
        self.refresh_ready(now, false);
        let checks = self.ready.lock().ok().and_then(|r| r.as_ref().map(|(_, c)| c.clone()))?;
        Some(readysum::summarize(&checks, self.shader_state(), self.fsr_wanted()))
    }

    /// Why each kind of fix can't be pressed now, if it can't.
    pub(super) fn fix_blocked(&self) -> FixBlocked {
        let busy = self.tool.is_busy() || self.game.phase().busy();
        FixBlocked {
            get: busy.then_some("Wait for the game or the download under way"),
            prepare: self.prep_blocked(),
            check: (!self.ready() || self.game.phase().busy()).then_some("Not while the game runs"),
            ask: (self.fsr_probe.busy() || busy).then_some("Wait for the game or the check under way"),
        }
    }

    /// Does what a summary line's button says.
    pub(super) fn apply_fix(&mut self, ctx: &egui::Context, fix: readysum::Fix) {
        match fix {
            readysum::Fix::Get(f) => self.fetch_runtime(f),
            readysum::Fix::Prepare => self.prep_now(ctx),
            readysum::Fix::CheckShaders => self.check_shaders_now(),
            readysum::Fix::AskFsr => self.fsr_probe.again(),
        }
    }

    /// Time played, sessions, when last, and the shader cache on disk (the
    /// summary under the title says whether it is prepared): four readouts
    /// in a row, each after a hairline.
    fn stats_row(&mut self, ui: &mut egui::Ui) {
        let gap = if super::glass::on() { super::glass::play::GRID_GUTTER } else { 12.0 };
        let w = ((ui.available_width() - gap * 3.0) / 4.0).max(140.0);
        let cache = self.cache_stats();
        let (play, sessions, last) = (
            fmt::play_time(self.settings.play_seconds),
            fmt::count(u64::from(self.settings.sessions)),
            fmt::ago(self.settings.last_played, fmt::now()),
        );
        anim::entering(ui, |ui, _| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                stat(ui, w, Icon::Clock, ACCENT, &play, "played here");
                let runs = if self.settings.sessions == 1 {
                    "session"
                } else {
                    "sessions"
                };
                stat(ui, w, Icon::Play, ACCENT, &sessions, runs);
                stat(ui, w, Icon::Spark, ACCENT, &last, "last played");
                let (value, caption) = readysum::cache_stat(cache.map(|c| (c.bytes, c.files)));
                stat(ui, w, Icon::Disk, GOOD, &value, &caption);
            });
        });
        ui.add_space(if super::glass::on() { super::glass::widgets::SECTION_GAP } else { 40.0 });
    }

    /// What a start needs that the launcher can check first, with the
    /// downloads that fix what is missing. Passed checks are chips; the rest
    /// are lines saying what to do.
    fn ready_card(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        self.refresh_ready(now, false);
        let checks = self
            .ready
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|(_, c)| c.clone()));
        let (title, output) = self.tool.snapshot();
        let fetching = self.tool.is_busy() && title.starts_with("Get ");
        let busy = self.tool.is_busy() || self.game.phase().busy();
        let mut fetch = None;
        let fsr_asked = self.fsr_wanted();
        let can_ask = !self.fsr_probe.busy() && !busy;
        let mut ask_again = false;
        card_with(
            ui,
            Icon::Shield,
            "Ready check",
            |ui| match checks.as_deref().map(ready::worst) {
                _ if fetching => {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    widgets::spinner(ui.painter(), r.center(), 7.0, now, ACCENT);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(250));
                }
                None => {
                    ui.label(RichText::new("Checking...").size(12.5).color(WEAK));
                }
                Some(Level::Ok | Level::Note) => {
                    chip(ui, "Ready", GOOD);
                }
                Some(Level::Warn) => {
                    chip(ui, "Worth a look", WARN);
                }
                Some(Level::Bad) => {
                    chip(ui, "Needs a fix", BAD);
                }
            },
            |ui| {
                let Some(checks) = &checks else { return };
                // Passed checks are chips; the FSR versions offered are a
                // line, as what they name is the point.
                let line = |c: &&ready::Check| c.title == ready::FSR_VERSIONS;
                let passed: Vec<_> = checks.iter().filter(|c| c.level == Level::Ok && !line(c)).collect();
                if !passed.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for c in &passed {
                            chip(ui, c.title, GOOD).on_hover_text(c.text.as_str());
                        }
                    });
                }
                for c in checks.iter().filter(|c| c.level == Level::Ok && line(c)) {
                    ui.add_space(6.0);
                    ok_line(ui, &format!("{}: {}", c.title, c.text));
                }
                for c in checks.iter().filter(|c| c.level != Level::Ok) {
                    ui.add_space(6.0);
                    // A note on the FSR versions can be asked again here.
                    let again = line(&c) && fsr_asked;
                    ui.horizontal_top(|ui| {
                        let room = ui.available_width() - if c.fetch.is_some() || again { 132.0 } else { 0.0 };
                        ui.vertical(|ui| {
                            ui.set_width(room);
                            let text = format!("{}: {}", c.title, c.text);
                            match c.level {
                                Level::Bad => bad_line(ui, &text),
                                Level::Warn => widgets::warn_line(ui, &text),
                                _ => widgets::icon_line(ui, Icon::Info, &text, SOFT),
                            }
                        });
                        if let Some(f) = c.fetch
                            && button(ui, None, "Get it", c.level >= Level::Warn, !busy)
                                .on_hover_text(if busy { "Wait for the game or the download under way" } else { fetch_tip(f) })
                                .clicked()
                        {
                            fetch = Some(f);
                        }
                        if again
                            && button(ui, None, "Check again", false, can_ask)
                                .on_hover_text("Asks AMD's runtime again which FSR versions your card is offered")
                                .clicked()
                        {
                            ask_again = true;
                        }
                    });
                }
                if !fetching && title.starts_with("Get ") {
                    let last = output
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or_default();
                    if !last.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(last).size(12.0).color(WEAK));
                    }
                }
            },
        );
        if let Some(f) = fetch {
            self.fetch_runtime(f);
        }
        if ask_again {
            self.fsr_probe.again();
        }
    }

    /// Downloads `f` (pinned by SHA-256) into where larp.exe looks for it,
    /// as the tool job "Get …".
    pub(super) fn fetch_runtime(&mut self, f: ready::Fetch) {
        let env = self.settings.environment(&self.paths);
        let to = match f {
            ready::Fetch::Agility => ready::agility_dir(&self.paths.larp_exe),
            ready::Fetch::Fsr => ready::upscaler_dirs(&env, &self.paths.larp_exe, &self.paths.root).0,
            ready::Fetch::Kerosene | ready::Fetch::Meritline => self.mods_folder(),
            ready::Fetch::Arabic => ready::arabic_dir(&self.paths.root),
        };
        self.tool.spawn(
            &format!("Get {}", f.label()),
            self.wake.clone(),
            move || ready::fetch(f, &to),
        );
    }

    fn output_card(&mut self, ui: &mut egui::Ui) {
        // The count and the last line, not a copy of all 4,000: the rest are
        // read only for the rows on screen.
        let (count, last) = self
            .game
            .lines
            .lock()
            .map(|l| (l.len(), l.back().cloned()))
            .unwrap_or_default();
        let Some(last) = last else {
            return;
        };
        let mut toggle_output = false;
        let log = self.game.log.lock().ok().and_then(|l| l.clone());
        card_with(
            ui,
            Icon::Log,
            "Game output",
            |ui| {
                let label = if self.show_output { "Hide" } else { "Show" };
                if button(ui, None, label, false, true).clicked() {
                    toggle_output = true;
                }
                if let Some(log) = &log
                    && button(ui, Some(Icon::Log), "Open log", false, true).clicked()
                {
                    run::open(log);
                }
                ui.label(
                    RichText::new(format!("{} lines", fmt::count(count as u64)))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                if self.show_output {
                    let row = ui.fonts_mut(|f| f.row_height(&mono(12.0)));
                    egui::Frame::new()
                        .fill(WELL)
                        .stroke(Stroke::new(1.0, HAIRLINE))
                        .corner_radius(2)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            // Without a floor, egui squeezes a scroll area at
                            // the foot of the page to 64 points (four lines).
                            // One line a row, cut to the width (whole on
                            // hover, and in the log), so only the rows in
                            // view are laid out.
                            egui::ScrollArea::vertical()
                                .max_height(280.0)
                                .min_scrolled_height(280.0)
                                .stick_to_bottom(true)
                                .auto_shrink([false, true])
                                .show_rows(ui, row, count, |ui, rows| {
                                    let shown: Vec<String> = self
                                        .game
                                        .lines
                                        .lock()
                                        .map(|l| {
                                            // Lines may have come or gone since
                                            // the count above.
                                            let end = rows.end.min(l.len());
                                            l.range(rows.start.min(end)..end).cloned().collect()
                                        })
                                        .unwrap_or_default();
                                    for line in &shown {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(line)
                                                    .font(mono(12.0))
                                                    .color(line_colour(line)),
                                            )
                                            .truncate(),
                                        );
                                    }
                                });
                        });
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&last).font(mono(12.0)).color(line_colour(&last)),
                        )
                        .truncate(),
                    );
                }
            },
        );
        if toggle_output {
            self.show_output = !self.show_output;
        }
    }

    pub(super) fn graphics_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Graphics",
            "What the game starts with; F10 changes it while you play, and that shows here after. \"Needs a restart\" rows apply at the next start.",
        );
        // Glass: the last change can be undone, a section reset (`undo`).
        self.undo_begin(ui);
        // Glass's search box: the rows below narrow as it is typed in.
        if self.graphics_search(ui) {
            self.undo_end(ui);
            return;
        }

        // While Glass's search narrows the page, what is not a row it found
        // steps aside.
        if !super::cmdpal::filtering(ui.ctx()) {
            super::guideui::filter(ui);
        }
        if super::cmdpal::row_shown(ui.ctx(), "Performance profile") {
            self.profile_bar(ui);
        }
        let every = self.settings.prefs.all_options;
        let potato_top = self.potato_on_top();
        if potato_top && super::cmdpal::row_shown(ui.ctx(), "Potato mode") {
            self.potato_card(ui);
        }

        card(ui, Icon::Display, "Display", |ui| {
            setting(
                ui,
                "Window",
                "Borderless switches instantly with Alt+Enter.",
                |ui| {
                    combo(
                        ui,
                        "display_mode",
                        &mut self.settings.display_mode,
                        config::DISPLAY_MODES,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Resolution",
                "The output size; the upscaler renders below it. Needs a restart.",
                |ui| {
                    combo(
                        ui,
                        "resolution",
                        &mut self.settings.resolution,
                        config::RESOLUTIONS,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "HDR10",
                "When Windows HDR is on for this display. Needs a restart.",
                |ui| {
                    toggle(ui, &mut self.settings.hdr);
                },
            );
            divider(ui);
            setting(
                ui,
                "No tearing",
                "Turn on if you see a tear band; leave off for VRR (FreeSync, G-Sync). Needs a restart.",
                |ui| {
                    toggle(ui, &mut self.settings.no_tearing);
                },
            );
        });

        card(ui, Icon::Gauge, "Frame rate", |ui| {
            let hz = self.refresh_hz;
            setting(
                ui,
                "Frame-rate cap",
                &match hz {
                    Some(hz) => format!("Your display runs at {hz} Hz."),
                    None => "Match it to your display's refresh rate.".to_owned(),
                },
                |ui| {
                    combo(
                        ui,
                        "frame_rate",
                        &mut self.settings.frame_rate,
                        config::FRAME_RATES,
                        COMBO_W,
                    );
                },
            );
            if let Some(hz) = hz
                && hz >= 120
                && !self.settings.frame_rate_above_sixty()
            {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(widgets::caps_job("Quick pick", display_strong(10.5), WEAK));
                    for rate in ["60", "120", hz.to_string().as_str()] {
                        if config::FRAME_RATES.iter().any(|c| c.0 == rate)
                            && button(ui, None, &format!("{rate} fps"), false, true).clicked()
                        {
                            self.settings.frame_rate = rate.to_owned();
                        }
                    }
                });
            }
            if self.settings.frame_rate_above_sixty() {
                ui.add_space(4.0);
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "Above 60 is past what the game was made for. ViceLarp's frame clock and display modes follow the cap; if physics or animation act up, go back to 60. Frame generation on top smooths motion further (FSR makes 2x; MVFG up to 6x).",
                );
            }
            divider(ui);
            setting(
                ui,
                "Even frame pacing",
                "Steadier frame times with frame generation, for a little latency. Needs a restart.",
                |ui| {
                    toggle(ui, &mut self.settings.even_pacing);
                },
            );
            divider(ui);
            self.hold_row(ui);
            if less::shown(ui.ctx(), &["Frame-time log"], self.settings.frametimes_csv, every) {
                divider(ui);
                setting(
                    ui,
                    "Frame-time log",
                    "Every frame's time in logs\\frametimes.csv, for graphs. The run's average, 99th percentile and 1% low show on the Play page either way.",
                    |ui| {
                        toggle(ui, &mut self.settings.frametimes_csv);
                    },
                );
            }
            if less::shown(ui.ctx(), &["Where frame time goes (one run)"], self.settings.card_times, every) {
                divider(ui);
                setting(
                    ui,
                    "Where frame time goes (one run)",
                    "For finding stutter, not for measuring fps: the next run logs the card's time by kind of work (shown on the Runs page), costing a few fps, and this turns itself off when the game closes.",
                    |ui| {
                        toggle(ui, &mut self.settings.card_times);
                    },
                );
            }
        });

        let ran = self.upscaler_ran.lock().ok().and_then(|r| r.clone());
        let generation = self.card.as_ref().and_then(|c| c.amd_generation());
        let rdna4 = generation == Some("RDNA 4");
        let amd = self.card.as_ref().is_some_and(|c| c.vendor == gpu::AMD);
        card(ui, Icon::Spark, super::fgrow::FG_SECTION, |ui| {
            setting(
                ui,
                "Upscaler",
                "FSR runs on every card; DLSS needs NVIDIA RTX.",
                |ui| {
                    combo(
                        ui,
                        "upscaler",
                        &mut self.settings.upscaler,
                        config::UPSCALERS,
                        COMBO_W,
                    );
                },
            );
            self.upscaler_ran_line(ui, ran.as_deref(), generation);
            divider(ui);
            setting(
                ui,
                "Render size",
                "Lower renders faster and upscales more.",
                |ui| {
                    combo(
                        ui,
                        "upscaler_scale",
                        &mut self.settings.upscaler_scale,
                        config::UPSCALER_SCALES,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Frame generation",
                "Generated frames between the rendered ones.",
                |ui| {
                    combo(
                        ui,
                        "frame_generation",
                        &mut self.settings.frame_generation,
                        config::FRAME_GENERATIONS,
                        COMBO_W,
                    );
                },
            );
            divider(ui);
            setting(
                ui,
                "Frame generator",
                "Automatic picks your card's own.",
                |ui| {
                    combo(
                        ui,
                        "frame_generator",
                        &mut self.settings.frame_generator,
                        config::FRAME_GENERATORS,
                        COMBO_W,
                    );
                },
            );
            // What really runs of the multiplier asked for, by the card and
            // the generator, with F10's values where a row is left to it.
            self.fg_truth_rows(ui);
            // (Its switch is in F10; the row only says so.)
            if less::shown(ui.ctx(), &["Ultra+ preset"], false, every) {
                const ULTRA: &str = "Past what the console draws: farther detail, sharper textures, reflections \
                                     and shadows. In game: F10, Upscaling, Ultra+ preset. It takes effect at once, \
                                     so flip it to compare; it costs frames, so run a benchmark on your card. \
                                     Restore previous puts your own values back.";
                divider(ui);
                if super::glass::on() {
                    setting(ui, "Ultra+ preset", ULTRA, |ui| {
                        ui.label(RichText::new("In F10").font(semibold(13.0)).color(WEAK));
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Ultra+").font(semibold(14.0)).color(TEXT));
                        ui.label(RichText::new(ULTRA).size(12.5).color(SOFT));
                    });
                }
            }
            if let Some(c) = &self.card
                && c.vendor == gpu::AMD
                && self.settings.upscaler == "dlss"
            {
                ui.add_space(6.0);
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "DLSS needs an NVIDIA card; on your AMD card pick FSR.",
                );
            }
            if !matches!(self.settings.frame_generation.as_str(), "" | "off")
                && self.settings.upscaler == "off"
            {
                ui.add_space(6.0);
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "Frame generation needs DLSS, FSR or DittoSR upscaling.",
                );
            }
        });

        let fsr_set = self.settings.amd_fsr_set();
        if (amd || fsr_set)
            && less::shown(
                ui.ctx(),
                &["FSR version", "FSR frame generation version", "AMD frame pacing", "Frame generation on async compute"],
                fsr_set,
                every,
            )
        {
            self.amd_fsr_card(ui, rdna4, amd);
        }

        let threads_set = self.settings.compile_threads != config::Settings::default().compile_threads;
        card(ui, Icon::Bolt, "Start-up", |ui| {
            if less::shown(ui.ctx(), &["Shader compile threads"], threads_set, every) {
                setting(
                    ui,
                    "Shader compile threads",
                    "More threads finish the first start sooner, with the PC busier meanwhile.",
                    |ui| {
                        combo(
                            ui,
                            "threads",
                            &mut self.settings.compile_threads,
                            config::COMPILE_THREADS,
                            COMBO_W,
                        );
                    },
                );
                divider(ui);
            }
            setting(
                ui,
                "Skip the intro movie",
                "Straight to the title screen.",
                |ui| {
                    toggle(ui, &mut self.settings.skip_intro);
                },
            );
        });
        if !potato_top
            && super::cmdpal::row_shown(ui.ctx(), "Potato mode")
            && less::shown(ui.ctx(), &["Potato mode"], self.settings.potato, every)
        {
            self.potato_card(ui);
        }
        // The rare rows, for one problem, a comparison or a log (a row set
        // is always shown): one switch at the page's foot.
        less::foot(ui, &mut self.settings.prefs.all_options);
        self.undo_end(ui);
        super::cmdpal::clear_filter(ui.ctx());
    }

    pub(super) fn controls_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Controls",
            "Keyboard and mouse, or a controller with matching button prompts.",
        );
        card(ui, Icon::Pad, "Play with", |ui| {
            if super::glass::on() {
                self.glass_play_with(ui);
                return;
            }
            segmented(
                ui,
                "controls",
                &mut self.settings.controls,
                &[
                    ("", "F10 decides", None),
                    ("kbm", "Keyboard + mouse", Some(Icon::Keyboard)),
                    ("xbox", "Xbox", Some(Icon::Pad)),
                    ("playstation", "PlayStation", Some(Icon::Pad)),
                ],
            );
            ui.add_space(12.0);
            match self.settings.controls.as_str() {
                "kbm" => {
                    setting(
                        ui,
                        "Direct mouse camera",
                        "1:1 mouse look, no stick emulation.",
                        |ui| {
                            toggle(ui, &mut self.settings.direct_mouse);
                        },
                    );
                    divider(ui);
                    setting(
                        ui,
                        "Keyboard driving",
                        "W/S gas and brake, A/D steer.",
                        |ui| {
                            toggle(ui, &mut self.settings.keyboard_driving);
                        },
                    );
                    divider(ui);
                    setting(
                        ui,
                        "Vehicle camera re-centers",
                        "The camera swings back behind the car (F8 in game).",
                        |ui| {
                            toggle(ui, &mut self.settings.vehicle_auto_center);
                        },
                    );
                }
                "playstation" => {
                    setting(
                        ui,
                        "Adaptive triggers and light bar",
                        "DualSense and DualShock 4, USB or Bluetooth.",
                        |ui| {
                            toggle(ui, &mut self.settings.adaptive_triggers);
                        },
                    );
                }
                "xbox" => {
                    widgets::icon_line(
                        ui,
                        Icon::Info,
                        "Pure controller mode: the mouse cursor stays free.",
                        SOFT,
                    );
                }
                _ => {
                    widgets::icon_line(
                        ui,
                        Icon::Info,
                        "F10 > Controls decides (keyboard and mouse until a controller is used).",
                        SOFT,
                    );
                }
            }
            ui.add_space(10.0);
            // Classic has no key sheet: the file is where keys are bound.
            let ini = self.paths.root.join("controls.ini");
            if button(ui, Some(Icon::Log), "Edit key bindings", false, true)
                .on_hover_text(ini.display().to_string())
                .clicked()
            {
                run::edit(&ini);
            }
        });
        self.keys_card(ui);
        // Glass hides the stick tuning and the raw file; Classic hides nothing here.
        if super::glass::on() {
            less::foot(ui, &mut self.settings.prefs.all_options);
        }
    }

    /// Every key the game answers, in one card, folded: the keys you play
    /// with (on foot, at the wheel, from controls.ini) and the menus'
    /// hotkeys. The files are read only while it is open.
    fn keys_card(&mut self, ui: &mut egui::Ui) {
        card(ui, Icon::Keyboard, "Keys", |ui| {
            if !widgets::disclosure(ui, egui::Id::unique("controls-all-keys"), "Show all keys") {
                return;
            }
            ui.add_space(6.0);
            let (controls_ini, kerosene_ini) = self.key_files(ui.ctx());
            let launcher_driving = (self.settings.controls == "kbm").then_some(self.settings.keyboard_driving);
            let reference = keyref::reference(controls_ini.as_deref(), launcher_driving);
            if super::glass::on() {
                glass_playing_keys(ui, &reference);
            } else {
                classic_playing_keys(ui, &reference);
            }
            ui.add_space(12.0);
            // Kerosene's menu, when it loads.
            if self.settings.mod_menu && !self.mods_scanned {
                self.refresh_mods();
            }
            let kerosene_on = crate::vetted::VETTED.iter().find(|v| v.name == "Kerosene").is_some_and(|v| {
                crate::modlib::installed(&crate::modlib::files_of(v, &self.mods)) == crate::modlib::Installed::On
            });
            let kerosene = (self.settings.mod_menu && kerosene_on).then(|| keyref::kerosene_keys(kerosene_ini.as_deref()));
            menu_keys(ui, kerosene.as_ref());
        });
    }

    /// Glass's Play with group: the choice as a row with what it means, the
    /// choice's own switches, and the key bindings' sheet. The stick tuning
    /// and the raw file are advanced.
    fn glass_play_with(&mut self, ui: &mut egui::Ui) {
        let mode = match self.settings.controls.as_str() {
            "kbm" => "Mouse look and driving keys, set below.",
            "playstation" => "DualSense or DualShock 4, its triggers below.",
            "xbox" => "Pure controller mode: the mouse cursor stays free.",
            _ => "F10 > Controls decides, keyboard and mouse at first.",
        };
        let controls = &mut self.settings.controls;
        setting(ui, "Device", mode, |ui| {
            segmented(
                ui,
                "controls",
                controls,
                &[
                    ("", "F10 decides", None),
                    ("kbm", "Keyboard + mouse", Some(Icon::Keyboard)),
                    ("xbox", "Xbox", Some(Icon::Pad)),
                    ("playstation", "PlayStation", Some(Icon::Pad)),
                ],
            );
        });
        match self.settings.controls.as_str() {
            "kbm" => {
                divider(ui);
                setting(ui, "Direct mouse camera", "1:1 mouse look, no stick emulation.", |ui| {
                    toggle(ui, &mut self.settings.direct_mouse);
                });
                divider(ui);
                setting(ui, "Keyboard driving", "W/S gas and brake, A/D steer.", |ui| {
                    toggle(ui, &mut self.settings.keyboard_driving);
                });
                divider(ui);
                setting(
                    ui,
                    "Vehicle camera re-centers",
                    "The camera swings back behind the car (F8 in game).",
                    |ui| {
                        toggle(ui, &mut self.settings.vehicle_auto_center);
                    },
                );
            }
            "playstation" => {
                divider(ui);
                setting(
                    ui,
                    "Adaptive triggers and light bar",
                    "DualSense and DualShock 4, USB or Bluetooth.",
                    |ui| {
                        toggle(ui, &mut self.settings.adaptive_triggers);
                    },
                );
            }
            _ => {}
        }
        divider(ui);
        let ini = self.paths.root.join("controls.ini");
        let all = self.settings.prefs.all_options;
        let mut edit = false;
        // An option row like the switches above it, so the rows are even.
        setting(
            ui,
            "Key bindings",
            "controls.ini, as the game reads it at start.",
            |ui| {
                if button(ui, None, "Edit", false, true)
                    .on_hover_text("Press a key to bind it, here in the launcher")
                    .clicked()
                {
                    edit = true;
                }
                if all
                    && button(ui, Some(Icon::Log), "Open file", false, true)
                        .on_hover_text(ini.display().to_string())
                        .clicked()
                {
                    run::edit(&ini);
                }
            },
        );
        if edit {
            self.keys_sheet_open();
        }
        // A controller's stick tuning, advanced (shown when set).
        if self.settings.controls != "kbm" {
            self.sticks_rows(ui);
        }
    }

    /// `controls.ini` and Kerosene's `settings.ini` as they are now: read
    /// as the page is entered, as the window comes back to the front and as
    /// the key sheet closes ([`key_files_due`]); never on a timer.
    fn key_files(&self, ctx: &egui::Context) -> (Option<String>, Option<String>) {
        type Read = (KeyStamp, Option<String>, Option<String>);
        let id = egui::Id::unique("controls-key-files");
        let stamp = KeyStamp {
            entered: self.page_since,
            focused: ctx.input(|i| i.focused),
            sheet: self.keysheet.is_open(),
        };
        let last = ctx.data(|d| d.get_temp::<Read>(id));
        if let Some((was, a, b)) = &last
            && !key_files_due(Some(*was), stamp)
        {
            if *was != stamp {
                ctx.data_mut(|d| d.insert_temp(id, (stamp, a.clone(), b.clone())));
            }
            return (a.clone(), b.clone());
        }
        let read = |p: std::path::PathBuf| std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        let controls = read(self.paths.root.join("controls.ini"));
        let kerosene = read(self.mods_folder().join("Kerosene").join("settings.ini"));
        ctx.data_mut(|d| d.insert_temp(id, (stamp, controls.clone(), kerosene.clone())));
        (controls, kerosene)
    }

    /// Glass: a second folder each save backup is copied to, best on
    /// another drive (`crate::saves::set_mirror`).
    fn tools_backup_mirror(&mut self, ui: &mut egui::Ui, data: &std::path::Path) {
        let mirror = config::clean_path(&self.settings.backup_mirror);
        let about = match &mirror {
            Some(m) => format!(
                "Each backup is copied to {m}\\{} too, newest {} kept per game. Best on another drive: \
                 one that fails then takes only one copy.",
                crate::saves::MIRROR_DIR,
                crate::saves::KEEP
            ),
            None => "Off. Copies each backup to a folder you choose too, best on another drive or a USB \
                     stick: one drive that fails then takes only one copy."
                .to_owned(),
        };
        setting(ui, "Second copy on another drive", &about, |ui| {
            if mirror.is_some() && button(ui, None, "Stop", false, true).clicked() {
                self.settings.backup_mirror.clear();
                crate::saves::set_mirror(None);
            }
            let label = if mirror.is_some() { "Change…" } else { "Choose folder…" };
            if button(ui, Some(Icon::Folder), label, false, true)
                .on_hover_text("A folder outside the game's saves; ViceLarp makes its own folder inside it")
                .clicked()
                && let Some(dir) = pick_folder()
            {
                match crate::saves::mirror_refused(&dir, data) {
                    Some(why) => {
                        let ctx = ui.ctx().clone();
                        self.toast(&ctx, Icon::Warn, WARN, why);
                    }
                    None => {
                        self.settings.backup_mirror = dir.to_string_lossy().into_owned();
                        crate::saves::set_mirror(Some(dir));
                    }
                }
            }
        });
    }

    /// Windows' settings that bear on smooth play, read only, each with
    /// the Settings page that changes it (`crate::pccheck`).
    fn windows_check_card(&mut self, ui: &mut egui::Ui) {
        let readings = self.pc_check.get(&self.wake);
        let reading = self.pc_check.reading();
        card(ui, Icon::Gauge, "Windows check", |ui| {
            let Some(readings) = readings else {
                ui.label(RichText::new("Reading Windows' settings…").size(12.5).color(WEAK));
                return;
            };
            // Glass adds hardware scheduling and the card's driver; Classic
            // keeps its three rows.
            let mut items = readings.items();
            if super::glass::on() {
                items.extend(readings.more_items(self.card.as_ref(), crate::fmt::now().cast_signed() / 86_400));
            }
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    divider(ui);
                }
                setting(ui, item.name, &item.about, |ui| {
                    if button(ui, None, "Open", false, true)
                        .on_hover_text(if item.open.starts_with("https:") {
                            "Opens the card maker's driver page in your browser"
                        } else {
                            "Opens this in Windows Settings"
                        })
                        .clicked()
                    {
                        crate::pccheck::open_settings(item.open);
                    }
                    let colour = match item.verdict {
                        crate::pccheck::Verdict::Good => GOOD,
                        crate::pccheck::Verdict::Look => WARN,
                        crate::pccheck::Verdict::Unknown => WEAK,
                    };
                    chip(ui, &item.state, colour);
                });
            }
            divider(ui);
            ui.horizontal(|ui| {
                let looks = items.iter().filter(|i| i.verdict == crate::pccheck::Verdict::Look).count();
                let summary = match looks {
                    0 => "Nothing here holds the game back. The launcher only reads these.".to_owned(),
                    1 => "One setting to look at. The launcher only reads these: Open takes you there.".to_owned(),
                    n => format!("{n} settings to look at. The launcher only reads these: Open takes you there."),
                };
                ui.add(egui::Label::new(RichText::new(summary).size(12.5).color(WEAK)).wrap());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, None, if reading { "Checking…" } else { "Check again" }, false, !reading).clicked() {
                        self.pc_check.read(&self.wake);
                    }
                });
            });
        });
    }

    /// Tools: what you use (updates, saves, help, the look, playing,
    /// automatic help), then what is rarely needed, shown with "Show
    /// advanced options" at the foot (or as the palette leads to it).
    pub(super) fn tools_page(&mut self, ui: &mut egui::Ui) {
        header(ui, "Tools", "Updates, saves, help and how the launcher looks.");
        self.updates_card(ui);
        self.tools_saves(ui);
        self.tools_help(ui);
        self.tools_appearance(ui);
        self.tools_playing(ui);
        self.autopilot_card(ui);
        self.tools_advanced(ui);
        self.tools_output(ui);
        less::foot(ui, &mut self.settings.prefs.all_options);
    }

    /// Saves: backing them up, Back up now, Restore (a sheet with every
    /// backup) and Find my saves.
    fn tools_saves(&mut self, ui: &mut egui::Ui) {
        let env = self.settings.environment(&self.paths);
        let data = crate::saves::data_dir(&env, &self.paths);
        let busy = self.tool.is_busy();
        let wake = self.wake.clone();
        let sheet = egui::Id::unique("tools-restore-sheet");
        card(ui, Icon::Disk, "Saves", |ui| {
            setting(
                ui,
                "Back up saves before every start and after every new save",
                &format!("The newest {} kept, beside the saves.", crate::saves::KEEP),
                |ui| {
                    toggle(ui, &mut self.settings.backup_saves);
                },
            );
            ui.add_space(6.0);
            widgets::under_setting(ui, |ui| {
                if button(ui, None, "Back up now", false, !busy)
                    .on_hover_text("Best with the game closed, so the copy is a finished save")
                    .clicked()
                {
                    let data = data.clone();
                    self.tool.spawn("Back up saves", wake.clone(), move || {
                        match crate::saves::backup(&data, &run::now_stamp(), crate::saves::KEEP) {
                            Ok(done) => done.describe(),
                            Err(e) => format!("The backup stopped: {e}"),
                        }
                    });
                }
                if button(ui, None, "Restore…", false, true)
                    .on_hover_text("Every backup, newest first, each with Put back")
                    .clicked()
                {
                    ui.ctx().data_mut(|d| d.insert_temp(sheet, true));
                }
            });
            let mirror = !self.settings.backup_mirror.trim().is_empty();
            if super::glass::on() && less::shown(ui.ctx(), &["Second copy on another drive"], mirror, self.settings.prefs.all_options) {
                divider(ui);
                self.tools_backup_mirror(ui, &data);
            }
            divider(ui);
            self.find_saves_row(ui);
        });
        if ui.ctx().data(|d| d.get_temp::<bool>(sheet)).unwrap_or(false) {
            let open = self.restore_sheet(ui.ctx(), &data);
            ui.ctx().data_mut(|d| d.insert_temp(sheet, open));
        }
    }

    /// The saves' backups in a sheet, each with Put back; the folder they
    /// are in. Gives whether it stays open.
    fn restore_sheet(&mut self, ctx: &egui::Context, data: &std::path::Path) -> bool {
        let g = super::glass::on();
        let w = 640.0f32.min(ctx.content_rect().width() - 64.0);
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let folder = self.timeline.backups_dir(data);
        let modal = egui::Modal::new(egui::Id::unique("tools-restore"))
            .frame(super::cmdpal::sheet_frame(g))
            .backdrop_color(super::cmdpal::backdrop(g))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Restore saves").font(semibold(18.0)).color(super::cmdpal::ink(g, 1)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, None, "Close", false, true).clicked() {
                            open = false;
                        }
                        if button(ui, Some(Icon::Folder), "Open backups", false, true)
                            .on_hover_text(folder.display().to_string())
                            .clicked()
                        {
                            let _ = std::fs::create_dir_all(&folder);
                            run::open(&folder);
                        }
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.6).show(ui, |ui| {
                    self.timeline_rows(ui, data);
                });
            });
        open && !modal.should_close()
    }

    /// Help: a start with everything plain, a report to send, the logs, and
    /// Test my PC.
    fn tools_help(&mut self, ui: &mut egui::Ui) {
        let can_play = self.ready() && !self.game.phase().busy();
        let mut start_safe = false;
        let mut report = false;
        let mut test = false;
        let logs = self.paths.logs();
        let can_zip = self.problems.can_zip();
        let report_words = self.report_words();
        card(ui, Icon::Log, "Help", |ui| {
            setting(ui, "Start in safe mode", "Once, with every mod off and plain graphics.", |ui| {
                start_safe = button(ui, Some(Icon::Shield), "Start in safe mode", false, can_play)
                    .on_hover_text(
                        "No frame generation, no upscaler, 60 fps, no HDR. Nothing is saved: the next Play is a normal one.",
                    )
                    .clicked();
            });
            divider(ui);
            setting(ui, "Make a report", "Logs and problems in a zip, your details taken out.", |ui| {
                if button(ui, Some(Icon::Folder), "Open logs folder", false, true)
                    .on_hover_text(logs.display().to_string())
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&logs);
                    run::open(&logs);
                }
                report = button(ui, Some(Icon::Log), "Make a report", false, can_zip)
                    .on_hover_text(report_words.as_str())
                    .clicked();
            });
            self.problems_zip_line(ui);
            divider(ui);
            setting(ui, "Test my PC", "One benchmark run and a report to send.", |ui| {
                test = button(ui, Some(Icon::Gauge), "Test my PC", false, can_play && !self.test_active())
                    .on_hover_text("Prepares the shaders if they need it, then starts the game; Runs shows how it goes")
                    .clicked();
            });
        });
        if start_safe {
            self.launch_safe(ui.ctx());
        }
        if report {
            self.problems_zip();
        }
        if test {
            let ctx = ui.ctx().clone();
            self.start_test(&ctx);
            // Started: Runs shows how it goes.
            if self.test_active() {
                self.go(super::Page::Runs, &ctx);
            }
        }
    }

    /// Appearance: the look and its accent, text size and density, the
    /// moving background and motion.
    fn tools_appearance(&mut self, ui: &mut egui::Ui) {
        card(ui, Icon::Display, "Appearance", |ui| {
            self.look_row(ui);
            if super::glass::on() {
                divider(ui);
                setting(ui, "Moving background", "It drifts while you use the window, then rests.", |ui| {
                    toggle(ui, &mut self.settings.moving_background);
                });
            }
            divider(ui);
            setting(ui, "Reduce motion", "No launcher animations; the game is not affected.", |ui| {
                toggle(ui, &mut self.settings.reduce_motion);
            });
            let start_on_play = self.settings.prefs.start_on_play;
            if less::shown(ui.ctx(), &["Open on Play every start"], start_on_play, self.settings.prefs.all_options) {
                divider(ui);
                setting(ui, "Open on Play every start", "Off: it opens on the page you left it on.", |ui| {
                    toggle(ui, &mut self.settings.prefs.start_on_play);
                });
            }
        });
    }

    /// Playing: the launcher out of the way and the power plan while the
    /// game runs.
    fn tools_playing(&mut self, ui: &mut egui::Ui) {
        card(ui, Icon::Play, "Playing", |ui| {
            setting(ui, "Minimize while playing", "The launcher steps aside until the game closes.", |ui| {
                toggle(ui, &mut self.settings.minimize_while_playing);
            });
            divider(ui);
            setting(ui, "Power plan", "Keeps the processor's clocks up while the game runs.", |ui| {
                combo(ui, "session_power", &mut self.settings.power_plan, crate::pccheck::POWER_PLANS, COMBO_W);
            });
            if let Some(words) = power_warning(&self.settings.power_plan) {
                widgets::warn_line(ui, words);
            }
        });
    }

    /// What is rarely needed: each part shown with "Show advanced options",
    /// when it is set, or as the palette leads to one of its rows.
    fn tools_advanced(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let all = self.settings.prefs.all_options;
        let any = all || super::cmdpal::filtering(&ctx);
        if any {
            self.windows_check_card(ui);
            self.this_pc_card(ui);
            self.tools_checks(ui);
        }
        if less::shown(&ctx, &["Shader cache"], self.confirm_clear, all) {
            self.tools_folders(ui);
        }
        if less::shown(&ctx, &["Your last good run", "Back up my settings"], false, all) {
            self.settings_backups_card(ui);
        }
        if less::shown(&ctx, &["NVIDIA shader heap", "Windows Defender exclusion"], self.fix_asks.any(), all) {
            self.tools_fixes(ui);
        }
        if less::shown(&ctx, &["Problems log", "Send to GitHub"], self.problems.token_saved(), all) {
            self.problems_card(ui);
        }
        let extra = !self.settings.extra_env.trim().is_empty();
        if less::shown(&ctx, &["More variables for larp.exe"], extra, all) {
            self.tools_variables(ui);
        }
        if less::shown(&ctx, &["Show what I play", "Application ID"], self.settings.discord_status, all) {
            self.tools_discord(ui);
        }
    }

    /// Discord status: on or off, your own Discord application's ID, and
    /// how it stands, in one line.
    fn tools_discord(&mut self, ui: &mut egui::Ui) {
        use crate::discord::Status;
        let report = self.presence.as_ref().map(crate::presence::Presence::report).unwrap_or_default();
        let running = matches!(self.game.phase(), run::Phase::Running { .. });
        card(ui, Icon::Globe, "Discord status", |ui| {
            setting(ui, "Show what I play", "Discord friends see ViceLarp, your card and fps.", |ui| {
                toggle(ui, &mut self.settings.discord_status);
            });
            divider(ui);
            setting(ui, "Application ID", "Your own Discord application's: 17 to 20 digits.", |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.settings.discord_app_id)
                        .desired_width(ui.available_width().min(230.0))
                        .font(mono(13.0))
                        .margin(vec2(10.0, 7.0))
                        .hint_text("18 or 19 digits"),
                );
                if edit.lost_focus() {
                    self.settings.discord_app_id = self.settings.discord_app_id.trim().to_owned();
                }
            });
            ui.add_space(4.0);
            let id = self.settings.discord_app_id.trim();
            let on = self.settings.discord_status;
            if !on {
                widgets::icon_line(ui, Icon::Info, "Off: nothing is sent to Discord.", WEAK);
            } else if id.is_empty() {
                let words = RichText::new("Needs an Application ID: make one at discord.com/developers").size(12.5);
                widgets::link(ui, words, "https://discord.com/developers/applications");
            } else if !crate::discord::valid_id(id) {
                widgets::warn_line(ui, "An Application ID is 17 to 20 digits, from its General Information page.");
            } else {
                match &report.status {
                    Status::Showing => ok_line(ui, "Showing on Discord now."),
                    Status::Connecting => widgets::icon_line(ui, Icon::Clock, "Connecting to Discord…", SOFT),
                    Status::NotFound => widgets::icon_line(ui, Icon::Info, "Discord is not running on this PC.", SOFT),
                    Status::Refused(why) => bad_line(ui, &format!("Discord turned it down: {why}. Check the Application ID.")),
                    Status::Idle if running => widgets::icon_line(ui, Icon::Info, "Shows when Discord is open.", SOFT),
                    Status::Idle => widgets::icon_line(ui, Icon::Info, "Shows while the game runs.", SOFT),
                }
            }
        });
    }

    /// Checks whose answers go in the output card below: the folders larp
    /// uses, a zip of the logs, and your setup as text.
    fn tools_checks(&mut self, ui: &mut egui::Ui) {
        let wake = self.wake.clone();
        let paths = self.paths.clone();
        let env = self.settings.environment(&self.paths);
        let busy = self.tool.is_busy();
        card(ui, Icon::Check, "Check", |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, None, "Check folders", false, !busy)
                    .on_hover_text("larp.exe config")
                    .clicked()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("Check folders", wake.clone(), move || {
                        run::capture(&p.larp_exe, &["config".into()], &e, &p.root).1
                    });
                }
                if button(ui, Some(Icon::Log), "Zip logs for a report", false, !busy).clicked() {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("Zip logs", wake.clone(), move || {
                        let out = run::capture(&p.larp_exe, &["zip-logs".into()], &e, &p.root).1;
                        if let Some(zip) = run::zip_path(&out) {
                            run::open(zip.parent().unwrap_or(&p.logs()));
                        }
                        out + "\nReview the zip for personal information before you share it."
                    });
                }
                self.copy_setup_button(ui);
            });
        });
    }

    /// The folders, the photos' among them, and the shader cache with its
    /// Clear (asked first).
    fn tools_folders(&mut self, ui: &mut egui::Ui) {
        let wake = self.wake.clone();
        let paths = self.paths.clone();
        let busy = self.tool.is_busy();
        let cache = self.cache_stats();
        card(ui, Icon::Folder, "Folders and cache", |ui| {
            ui.horizontal_wrapped(|ui| {
                let photos = crate::share::export::where_kept().ok();
                for (name, dir) in [
                    ("Logs", Some(paths.logs())),
                    ("Cache", Some(paths.cache())),
                    ("Saves and settings", Some(paths.data())),
                    ("Mods", Some(paths.root.join("mods"))),
                    ("Larp folder", Some(paths.root.clone())),
                    ("Photos", photos),
                ] {
                    let hover = dir.as_ref().map_or_else(|| "Not known on this PC".to_owned(), |d| d.display().to_string());
                    if button(ui, Some(Icon::Folder), name, false, dir.is_some()).on_hover_text(hover).clicked()
                        && let Some(dir) = dir
                    {
                        let _ = std::fs::create_dir_all(&dir);
                        run::open(&dir);
                    }
                }
                // Glass: the game's folder and the screenshots' too.
                self.more_folder_buttons(ui);
            });
            ui.add_space(10.0);
            let size = match cache {
                Some(c) if c.files == 0 => "Empty".into(),
                Some(c) => format!("{} in {} files", fmt::bytes(c.bytes), fmt::count(c.files)),
                None => "Counting...".into(),
            };
            setting(
                ui,
                "Shader cache",
                &format!("{size}. Clearing it is the fix after an update that keeps crashing."),
                |ui| {
                    if !self.confirm_clear
                        && button(
                            ui,
                            None,
                            "Clear cache...",
                            false,
                            !busy && !self.game.phase().busy() && !self.prepcard.running(),
                        )
                        .clicked()
                    {
                        self.confirm_clear = true;
                    }
                },
            );
            if self.confirm_clear {
                ui.add_space(6.0);
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "This deletes Larp\\cache. The next start compiles every shader again (several minutes). Saves and settings are in data\\ and stay.",
                );
                ui.horizontal(|ui| {
                    if danger_button(ui, "Delete the cache").clicked() {
                        self.confirm_clear = false;
                        // Its stamp goes with it: the Shaders card checks again.
                        self.prepcard.cache_changed();
                        let cache = paths.cache();
                        self.tool.spawn("Clear cache", wake.clone(), move || match run::empty_dir(&cache) {
                            (n, None) => format!("Deleted {n} entries from {}.", cache.display()),
                            (n, Some(e)) => format!("Deleted {n} entries; stopped at {e}"),
                        });
                    }
                    if button(ui, None, "Keep it", false, true).clicked() {
                        self.confirm_clear = false;
                    }
                });
            }
        });
    }

    /// The fixes that need Administrator, each asked first: what it changes
    /// and how to undo it, then Windows' own prompt.
    fn tools_fixes(&mut self, ui: &mut egui::Ui) {
        let wake = self.wake.clone();
        let paths = self.paths.clone();
        let env = self.settings.environment(&self.paths);
        let busy = self.tool.is_busy();
        let nvidia = self.card.as_ref().is_some_and(|c| c.vendor == gpu::NVIDIA);
        let mb = if self.card.as_ref().is_some_and(|c| c.vram_mb >= 11 * 1024) { 2048 } else { 1024 };
        let mut run_fix = None;
        let asks = &mut self.fix_asks;
        card(ui, Icon::Shield, "Fixes (need Administrator)", |ui| {
            // Under a fix's row while it asks: what it changes, how to undo it.
            let mut asked = |ui: &mut egui::Ui, fix: Fix, asks: &mut FixAsks| {
                let mut go = false;
                if askfirst::asked(ui, &mut go, asks.confirm(fix), &fix.warning(), "Go on") {
                    run_fix = Some(fix);
                }
            };
            if nvidia {
                let fix = Fix::NvidiaHeap(mb);
                setting(ui, "NVIDIA shader heap", "Prevents 0x887A0005 device-lost crashes.", |ui| {
                    if button(ui, None, &format!("Set {mb} MiB…"), false, !busy || asks.asking(fix)).clicked() {
                        asks.click(fix);
                    }
                });
                asked(ui, fix, asks);
                divider(ui);
            }
            setting(ui, "Windows Defender exclusion", "Faster first start: the shader files are not scanned.", |ui| {
                if button(ui, None, "Exclude…", false, !busy || asks.asking(Fix::Defender)).clicked() {
                    asks.click(Fix::Defender);
                }
            });
            asked(ui, Fix::Defender, asks);
        });
        match run_fix {
            Some(Fix::NvidiaHeap(mb)) => {
                self.tool.spawn("NVIDIA shader heap", wake, move || {
                    let larp = paths.larp_exe.to_string_lossy().into_owned();
                    let ran = elevated(&larp, &format!("nv-profile --mb {mb}"), &paths.root);
                    let check = run::capture(&paths.larp_exe, &["nv-profile".into()], &env, &paths.root).1;
                    format!("{ran}\n\n{check}")
                });
            }
            Some(Fix::Defender) => {
                let pipelines = paths.cache().join("pipelines");
                self.tool.spawn("Defender exclusion", wake, move || {
                    let _ = std::fs::create_dir_all(&pipelines);
                    let path = pipelines.to_string_lossy().replace('\'', "''");
                    let ps = format!(
                        "-NoProfile -ExecutionPolicy Bypass -Command \"Add-MpPreference -ExclusionPath '{path}'\""
                    );
                    elevated("powershell.exe", &ps, &paths.root)
                });
            }
            None => {}
        }
    }

    /// Variables for larp.exe beyond the pages', a NAME=value a line.
    fn tools_variables(&mut self, ui: &mut egui::Ui) {
        card(ui, Icon::Globe, "Game variables", |ui| {
            setting(ui, "More variables for larp.exe", "One NAME=value a line; they win over the pages.", |_| {});
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut self.settings.extra_env)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .margin(vec2(10.0, 8.0))
                    .hint_text("LARP_HDR_PAPER_WHITE=200"),
            );
            let bad: Vec<String> = self
                .settings
                .extra_env
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .filter(|l| !l.split_once('=').is_some_and(|(k, _)| is_var_name(k.trim())))
                .map(str::to_owned)
                .collect();
            for line in bad {
                widgets::warn_line(ui, &format!("Skipped (not NAME=value): {line}"));
            }
        });
    }

    /// What the last check or fix said, with Copy.
    fn tools_output(&mut self, ui: &mut egui::Ui) {
        let (title, output) = self.tool.snapshot();
        if title.is_empty() {
            return;
        }
        let running = self.tool.is_busy();
        card_with(
            ui,
            Icon::Log,
            &title,
            |ui| {
                if running {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    widgets::spinner(ui.painter(), r.center(), 7.0, ui.input(|i| i.time), ACCENT);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                } else if button(ui, None, "Copy", false, true).clicked() {
                    ui.ctx().copy_text(output.to_string());
                }
            },
            |ui| {
                egui::Frame::new()
                    .fill(WELL)
                    .stroke(Stroke::new(1.0, HAIRLINE))
                    .corner_radius(2)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .min_scrolled_height(260.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&*output).font(mono(12.0)).color(SOFT))
                                        .selectable(true),
                                );
                            });
                    });
            },
        );
    }

    /// The look's switch (About, Tools, and Glass's sidebar): instant, on
    /// the same page, kept in launcher.ini.
    pub(super) fn look_row(&mut self, ui: &mut egui::Ui) {
        setting(
            ui,
            "Look",
            "Glass: depth and gentle motion. Classic: orange on black.",
            |ui| {
                let mut look = self.settings.look.key().to_owned();
                const OPTIONS: [(&str, &str, Option<Icon>); 2] = [
                    (config::Look::Glass.key(), config::Look::Glass.name(), None),
                    (config::Look::Classic.key(), config::Look::Classic.name(), None),
                ];
                if segmented(ui, "look", &mut look, &OPTIONS).changed() {
                    self.settings.look = config::Look::parse(&look).unwrap_or_default();
                }
            },
        );
        self.look_extras(ui);
    }

    /// About: one card (the mark, this build, the credits, the license
    /// and the links), then every build's changes (Glass).
    pub(super) fn about_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "About",
            "ViceLarp: LarpCity, tuned for AMD Radeon, with this launcher and the GG Engine menu.",
        );
        let glass = super::glass::on();
        let (name_font, ink, soft) = if glass {
            use super::glass::tokens;
            (tokens::strong(tokens::TITLE), tokens::TEXT, tokens::TEXT_2)
        } else {
            (semibold(20.0), TEXT, SOFT)
        };
        let line = |ui: &mut egui::Ui, text: &str| {
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(soft)).wrap());
        };
        card(ui, Icon::Info, "ViceLarp", |ui| {
            ui.horizontal_top(|ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                super::markpaint::paint(ui.painter(), mark, &super::markpaint::Parts::WHOLE, 1.0);
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(RichText::new("ViceLarp").font(name_font).color(ink));
                    let running = crate::update::running();
                    ui.label(RichText::new(super::updates::this_build(running.as_ref())).font(mono(12.0)).color(soft));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(RichText::new("Built on ").size(13.0).color(soft));
                        for (i, (who, what, url)) in CREDITS.iter().enumerate() {
                            let sep = match i {
                                0 => "",
                                _ if i + 1 == CREDITS.len() => ", and ideas from ",
                                1 => ", with ",
                                _ => ", ",
                            };
                            ui.label(RichText::new(sep).size(13.0).color(soft));
                            widgets::link(ui, RichText::new(*who).size(13.0), url).on_hover_text(*what);
                        }
                        ui.label(RichText::new(".").size(13.0).color(soft));
                    });
                    line(
                        ui,
                        "Not affiliated with or endorsed by the game's publisher, AMD or NVIDIA. You need your own copy of the game.",
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        let releases = format!("https://github.com/{}", crate::update::github::REPO);
                        widgets::link(ui, RichText::new("Builds on GitHub").size(13.0), &releases);
                        widgets::link(ui, RichText::new("License: GPL-3.0-or-later").size(13.0), "https://www.gnu.org/licenses/gpl-3.0.html");
                    });
                });
            });
        });
        self.all_updates_card(ui);
        if let Some(e) = &self.save_error {
            bad_line(ui, e);
        }
    }
}

/// Who About thanks: the name, what they made (on hover; the licenses'
/// attributions) and where. The first is what ViceLarp is built on; the
/// last the mod managers whose ideas the Mods page adapts.
const CREDITS: [(&str, &str, &str); 6] = [
    (
        "LarpCity",
        "The compatibility layer ViceLarp is built on, and its contributors",
        "https://github.com/larpcity/larp",
    ),
    ("larp-amd", "The RDNA 4 fixes", "https://github.com/iceboerg00/larp-amd"),
    (
        "MiniXS",
        "Rendering and AMD fixes, and the Ready check and its downloads (MiniXS-Launcher)",
        "https://github.com/Androtim/MiniXS",
    ),
    (
        "Kerosene",
        "The mod menu Get Kerosene installs (ACDevkit and contributors, MIT); GG Extras uses its addon API (by NaVAWU) and follows its teleport landing",
        "https://github.com/ACDevkit/Kerosene",
    ),
    (
        "ViceHook and NativeDB",
        "The plugin host GG Extras runs in (MIT), and the native ids from ScriptHook VI's NativeDB (CC BY 4.0)",
        "https://github.com/modpapi/scripthook-vi",
    ),
    (
        "other mod managers",
        "Enable/disable, rescan, open-folder and trust notes adapted from VI-Launcher (MPL-2.0), AmericasLauncher (GPL-3.0), Ignition, VISE and Kerosene (MIT)",
        "https://github.com/letilav0/VISE",
    ),
];

#[cfg(test)]
mod op_tests {
    use super::super::{Page, cmdpal};
    use super::*;

    /// A method's body in `src`: from `name` to the end of the method.
    fn body(src: &'static str, name: &str) -> &'static str {
        src.split(name).nth(1).and_then(|b| b.split("\n    }\n").next()).unwrap_or_default()
    }

    /// About is one card (the mark, this build, credits, license, links)
    /// and the updates; the look's rows are on Tools, where the palette
    /// finds them.
    #[test]
    fn about_is_one_card_and_the_updates() {
        let about = body(include_str!("pages.rs"), "fn about_page(");
        assert_eq!(about.matches("card(ui,").count(), 1, "{about}");
        assert!(about.contains("self.all_updates_card(ui)"));
        assert!(!about.contains("What ViceLarp adds") && !about.contains("look_row"), "{about}");
        let rows = cmdpal::rows();
        for title in ["Look", "Accent", "Launcher text size", "Density"] {
            assert!(rows.iter().any(|r| r.page == Page::Tools && r.title == title), "{title} on Tools");
        }
        assert!(!rows.iter().any(|r| r.page == Page::About), "About has no option rows");
    }

    /// Tools holds what you use (updates, saves, help, the look, playing,
    /// automatic help), the rest behind "Show advanced options". The
    /// Discord card, the Language box and the start rows are gone.
    #[test]
    fn tools_is_the_everyday_groups_then_advanced() {
        let tools = body(include_str!("pages.rs"), "fn tools_page(");
        let mut at = 0;
        for call in [
            "self.updates_card(ui)",
            "self.tools_saves(ui)",
            "self.tools_help(ui)",
            "self.tools_appearance(ui)",
            "self.tools_playing(ui)",
            "self.autopilot_card(ui)",
            "self.tools_advanced(ui)",
            "less::foot(",
        ] {
            at += tools[at..].find(call).unwrap_or_else(|| panic!("{call} in order: {tools}"));
        }
        let rows = cmdpal::rows();
        let on_tools = |t: &str| rows.iter().any(|r| r.page == Page::Tools && r.title == t);
        for title in [
            "Minimize while playing",
            "Power plan",
            "Autopilot",
            "Make changes without asking",
            "Look",
            "Accent",
            "Reduce motion",
            "Moving background",
            "Start in safe mode",
            "Make a report",
            "Test my PC",
            "Build channel",
            "Shader cache",
            "NVIDIA shader heap",
            "Windows Defender exclusion",
            "More variables for larp.exe",
            "Problems log",
            "Send to GitHub",
        ] {
            assert!(on_tools(title), "{title}");
        }
        for gone in ["Language", "Welcome at start"] {
            assert!(!on_tools(gone), "{gone}");
        }
        assert!(!include_str!("cmdpal.rs").contains("discordcard.rs"));
        assert!(!tools.contains("cjk"), "the language names' fonts are the Language page's");
    }

    /// The `less::shown(` call in `src` that hides `title`: the rest of its
    /// line after the titles (whether the row is set, then the foot switch).
    fn gate<'a>(src: &'a str, title: &str) -> &'a str {
        src.match_indices("less::shown(")
            .map(|(at, _)| &src[at..])
            .find(|call| call.split_once(']').is_some_and(|(titles, _)| titles.contains(&format!("\"{title}\""))))
            .and_then(|call| call.split_once(']'))
            .and_then(|(_, rest)| rest.split_once('\n'))
            .map_or("", |(args, _)| args)
    }

    /// A setting that keeps acting has a switch to turn it off: Discord
    /// status, Open on Play every start and the problems' token each show
    /// with "Show advanced options", and by themselves while on.
    #[test]
    fn every_setting_that_acts_keeps_its_switch() {
        let rows = cmdpal::rows();
        let on_tools = |t: &str| rows.iter().any(|r| r.page == Page::Tools && r.title == t);
        for title in ["Show what I play", "Application ID", "Open on Play every start", "Send to GitHub"] {
            assert!(on_tools(title), "{title}");
        }
        let advanced = body(include_str!("pages.rs"), "fn tools_advanced(");
        let discord = gate(advanced, "Show what I play");
        assert!(discord.contains("discord_status") && discord.contains("all"), "{discord:?}");
        let appearance = body(include_str!("pages.rs"), "fn tools_appearance(");
        let start = gate(appearance, "Open on Play every start");
        assert!(start.contains("start_on_play") && start.contains("all_options"), "{start:?}");
        let token = gate(include_str!("problems.rs"), "Send to GitHub");
        assert!(token.contains("tail.is_some()") && token.contains("all_options"), "{token:?}");
        let discord_card = body(include_str!("pages.rs"), "fn tools_discord(");
        assert!(discord_card.contains("discord_status") && discord_card.contains("discord_app_id"), "{discord_card}");
    }

    /// Updates: this build, the zip found with Install and Look again, On
    /// GitHub with Check GitHub, and the build channel are always there
    /// (Check GitHub, then Install, is how you update). Choose a zip…, Go
    /// back, New builds on GitHub and Repair install come with "Show
    /// advanced options", or by themselves when set or under way.
    #[test]
    fn updates_keep_check_and_install_in_sight() {
        let src = include_str!("updates.rs");
        for look in ["fn updates_card(", "fn glass_updates_card("] {
            let card = body(src, look);
            for always in ["\"Check GitHub\"", "\"Install update…\"", "\"Look again\"", "self.build_channel_row(ui"] {
                assert!(card.contains(always), "{look} {always}");
            }
            assert_eq!(gate(card, "Go back"), ", false, all);", "{look}");
            let flat = card.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(flat.contains("if zips && button(ui, None, \"Choose a zip…\""), "{look}");
            assert_eq!(gate(card, "New builds on GitHub"), ", self.settings.github_updates != \"check\", all);", "{look}");
            let (if_builds, row) = (card.find("if builds {"), card.find("\"New builds on GitHub\","));
            assert!(if_builds.is_some() && if_builds < row, "{look}");
            assert_eq!(gate(card, "Repair install"), ", self.repair_started(), all);", "{look}");
            let (if_repair, rows) = (card.find("if repair {"), card.find("self.repair_rows("));
            assert!(if_repair.is_some() && if_repair < rows, "{look}");
        }
        assert!(body(src, "fn glass_updates_card(").contains("if zips && let Some(back) = self.previous_build("));
        let rows = cmdpal::rows();
        for title in ["This build", "On GitHub", "Build channel", "Go back", "New builds on GitHub", "Repair install"] {
            assert!(rows.iter().any(|r| r.page == Page::Tools && r.title == title), "{title}");
        }
    }

    /// Glass cuts a row's helper text that runs past its line: on Tools
    /// and Controls each fits in 60 characters.
    #[test]
    fn the_helper_text_of_every_row_here_fits_its_line() {
        let long: Vec<String> = cmdpal::rows()
            .iter()
            .filter(|r| matches!(r.page, Page::Tools | Page::Controls) && r.about.chars().count() > 60)
            .map(|r| format!("{}: {} ({})", r.title, r.about, r.about.chars().count()))
            .collect();
        assert!(long.is_empty(), "{long:#?}");
    }

    /// Where the words mean this launcher or its zip, they say ViceLarp;
    /// the credits to the LarpCity project stay as they are.
    #[test]
    fn the_launcher_calls_itself_vicelarp() {
        assert!(kerosene_words(Some(true)).contains("ViceLarp's F5–F11"));
        assert!(kerosene_words(None).contains("release ViceLarp checked"));
        let saves = include_str!("savebanner.rs");
        assert!(saves.contains("unzipping ViceLarp?") && saves.contains("New to ViceLarp?"));
        for old in ["unzipping LarpCity", "New to LarpCity", "LarpCity saves", "off LarpCity's", "release LarpCity"] {
            for (name, src) in [("savebanner.rs", saves), ("pages.rs", include_str!("pages.rs").split("mod op_tests").next().unwrap_or_default())] {
                assert!(!src.contains(old), "{name}: {old}");
            }
        }
        assert!(include_str!("pages.rs").contains("\"LarpCity\","), "the credits keep the project's name");
    }

    /// High performance says what it costs, and only then.
    #[test]
    fn the_power_plan_warns_only_when_high() {
        assert_eq!(power_warning("keep"), None);
        assert_eq!(power_warning(""), None);
        let high = power_warning("high").expect("a warning");
        assert!(high.len() <= 120 && high.contains("back"), "{high}");
        assert!(crate::pccheck::POWER_PLANS.iter().any(|(k, _)| *k == "high"));
    }

    /// Each fix that needs Administrator asks first, saying what it
    /// changes and how to undo it, in a callout's length.
    #[test]
    fn each_admin_fix_says_what_it_changes_and_how_to_undo_it() {
        for fix in [Fix::NvidiaHeap(1024), Fix::NvidiaHeap(2048), Fix::Defender] {
            let words = fix.warning();
            assert!(words.len() <= 120, "{} {words}", words.len());
            assert!(words.contains("Undo:"), "{words}");
        }
        assert!(Fix::NvidiaHeap(2048).warning().contains("2048 MiB"));
        assert!(Fix::NvidiaHeap(1024).warning().contains("nv-profile --remove"));
        assert!(Fix::Defender.warning().contains("Exclusions"));
        // One is asked at a time: asking for one takes the other's back.
        let mut asks = FixAsks::default();
        asks.click(Fix::Defender);
        assert!(asks.asking(Fix::Defender) && !asks.asking(Fix::NvidiaHeap(1024)));
        asks.click(Fix::NvidiaHeap(1024));
        assert!(asks.asking(Fix::NvidiaHeap(2048)) && !asks.asking(Fix::Defender));
        asks.cancel();
        assert!(!asks.asking(Fix::Defender) && !asks.asking(Fix::NvidiaHeap(1024)));
    }

    /// The Controls page reads controls.ini and Kerosene's settings.ini as
    /// it is entered, as the window comes back to the front and as the key
    /// sheet closes (it may have written the file); never on a timer while
    /// the page sits there.
    #[test]
    fn the_key_files_are_read_on_entering_and_on_coming_back_not_every_two_seconds() {
        let at = |entered: f64, focused: bool, sheet: bool| KeyStamp { entered, focused, sheet };
        assert!(key_files_due(None, at(5.0, true, false)), "the first look");
        assert!(!key_files_due(Some(at(5.0, true, false)), at(5.0, true, false)), "sitting on the page");
        assert!(key_files_due(Some(at(5.0, true, false)), at(30.0, true, false)), "entered again");
        assert!(!key_files_due(Some(at(5.0, true, false)), at(5.0, false, false)), "the window went behind");
        assert!(key_files_due(Some(at(5.0, false, false)), at(5.0, true, false)), "and came back");
        assert!(!key_files_due(Some(at(5.0, true, false)), at(5.0, true, true)), "the key sheet opened");
        assert!(key_files_due(Some(at(5.0, true, true)), at(5.0, true, false)), "and closed");
        // Neither reader of controls.ini on the page keeps a clock.
        let files = body(include_str!("pages.rs"), "fn key_files(");
        assert!(files.contains("key_files_due(") && !files.contains("2.0"), "{files}");
        let sticks = body(include_str!("sticks.rs"), "fn sticks_rows(");
        assert!(sticks.contains("key_files_due(") && !sticks.contains("2.0"), "{sticks}");
    }
}

/// A page's title, large and light, and what the page is for: one line,
/// whole on hover when the window is too narrow for it.
pub(super) fn header(ui: &mut egui::Ui, title: &str, sub: &str) {
    if super::glass::on() {
        // Glass: the large title is the window's (`glass::shell`); under it
        // one line in secondary text.
        glass_subtitle(ui, |ui| {
            let sub = RichText::new(sub)
                .font(super::glass::tokens::body(super::glass::tokens::BODY))
                .color(super::glass::tokens::TEXT_2);
            ui.add(egui::Label::new(sub).truncate());
        });
        return;
    }
    anim::entering(ui, |ui, _| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add(egui::Label::new(
            RichText::new(title).font(display_light(46.0)).color(TEXT),
        ));
        ui.add(egui::Label::new(RichText::new(sub).size(14.5).color(SOFT)).truncate());
    });
    ui.add_space(36.0);
}

/// The line under a page's large title in Glass (what `add` puts there),
/// close under the title, and the space before the first section.
pub(super) fn glass_subtitle(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(-12.0);
    add(ui);
    ui.add_space(super::glass::tokens::RHYTHM);
}

/// The one button that deletes: red words in a red hairline, filling a
/// little under the pointer.
pub(super) fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    if super::glass::on() {
        return super::glass::widgets::danger_button(ui, text);
    }
    let font: FontId = semibold(13.0);
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT)
        .size()
        .x
        + 28.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let hover = anim::toward(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        crate::motion::FAST,
    );
    let p = ui.painter();
    p.rect_filled(rect, 3.0, BAD.gamma_multiply(0.06 + 0.12 * hover));
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, BAD.gamma_multiply(0.6 + 0.4 * hover)),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        lerp_colour(BAD, TEXT, hover * 0.3),
    );
    widgets::focus_ring(ui, &response, rect, 3.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How far a copy has come: a hairline track with the accent filled to
/// `pct`, gliding as it climbs, and the figure.
pub(super) fn progress(ui: &mut egui::Ui, width: f32, pct: u32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let t = widgets::glide(
        ui.ctx(),
        response.id.with("pct"),
        pct.min(100) as f32 / 100.0,
        crate::motion::SLOW,
    );
    let p = ui.painter();
    let y = rect.center().y;
    let track_w = width - 48.0;
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), y), vec2(track_w, 1.0)),
        0.0,
        HAIRLINE,
    );
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), y - 1.0), vec2(track_w * t, 3.0)),
        0.0,
        ACCENT,
    );
    widgets::paint_figure(
        p,
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        &format!("{pct}%"),
        semibold(13.0),
        TEXT,
    );
}

/// Labels in capitals over a hairline, each with its value: the Play
/// page's list of what the next run starts with.
/// A row of key caps in a column `keys_w` wide, then what they do; the
/// row, for a hover.
fn key_row(ui: &mut egui::Ui, keys: &[String], sep: keyref::Sep, what: &str, keys_w: f32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        key_caps(ui, keys, sep, keys_w);
        ui.label(RichText::new(what).color(SOFT));
    })
    .response
}

/// A row's key caps in a column `keys_w` wide, so the words after them
/// line up.
fn key_caps(ui: &mut egui::Ui, keys: &[String], sep: keyref::Sep, keys_w: f32) {
    ui.allocate_ui_with_layout(
        vec2(keys_w, 26.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(keys_w);
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, key) in keys.iter().enumerate() {
                let between = match sep {
                    keyref::Sep::Set => "",
                    keyref::Sep::Or => "or",
                    keyref::Sep::Pair => "/",
                    keyref::Sep::Chord => "+",
                };
                if i > 0 && !between.is_empty() {
                    ui.label(RichText::new(between).size(12.0).color(WEAK));
                }
                keycap(ui, key);
            }
        },
    );
}

/// Glass's key row: the caps, then what they do in primary text, lit
/// under the pointer within its column (`col`, when the list is split in
/// two) or to the group's edges.
fn glass_key_row(
    ui: &mut egui::Ui,
    keys: &[String],
    sep: keyref::Sep,
    what: &str,
    keys_w: f32,
    col: Option<usize>,
) -> egui::Response {
    use super::glass::tokens::{GROUP_PAD, HOVER, R_CONTROL, TEXT, body, corner, white};
    let id = ui.make_persistent_id(("g-key-row", what, col));
    let wash = ui.painter().add(egui::Shape::Noop);
    let width = ui.available_width();
    let row = ui.horizontal(|ui| {
        ui.set_min_width(width);
        ui.set_min_height(34.0);
        key_caps(ui, keys, sep, keys_w);
        ui.add(egui::Label::new(RichText::new(what).font(body(14.0)).color(TEXT)).truncate());
    });
    let rect = row.response.rect;
    let lit = match col {
        Some(_) => rect.expand2(vec2(8.0, 0.0)),
        None => rect.expand2(vec2(GROUP_PAD - 6.0, 0.0)),
    };
    let over = ui.rect_contains_pointer(lit) && ui.is_enabled();
    let t = widgets::glide_with(ui.ctx(), id, if over { 1.0 } else { 0.0 }, HOVER, crate::motion::spring);
    if t > 0.01 {
        ui.painter().set(wash, egui::Shape::rect_filled(lit, corner(R_CONTROL), white((5.0 * t).round() as u8)));
    }
    ui.interact(rect, id.with("hover"), Sense::hover())
}

/// What Tools says under Power plan when it is set to High: what it
/// costs, and that your plan comes back.
pub(super) fn power_warning(plan: &str) -> Option<&'static str> {
    (plan == "high").then_some("More heat, fan noise and power while you play. Your own plan comes back when the game closes.")
}

/// A fix on Tools that needs Administrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    /// The NVIDIA profile with this shader heap, in MiB.
    NvidiaHeap(u32),
    /// Windows Defender leaves the shader files alone.
    Defender,
}

impl Fix {
    /// What it changes and how to undo it, asked before it runs.
    pub(super) fn warning(self) -> String {
        match self {
            Self::NvidiaHeap(mb) => format!(
                "Adds an NVIDIA profile for the game with a {mb} MiB shader heap. Undo: larp.exe nv-profile --remove."
            ),
            Self::Defender => {
                "Defender stops scanning Larp\\cache\\pipelines. Undo: Windows Security, Exclusions, remove it.".to_owned()
            }
        }
    }
}

/// Which fix asks before it runs (one at a time).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FixAsks {
    nvidia: crate::potato::Confirm,
    defender: crate::potato::Confirm,
}

impl FixAsks {
    pub(super) fn confirm(&mut self, fix: Fix) -> &mut crate::potato::Confirm {
        match fix {
            Fix::NvidiaHeap(_) => &mut self.nvidia,
            Fix::Defender => &mut self.defender,
        }
    }

    pub(super) fn asking(mut self, fix: Fix) -> bool {
        self.confirm(fix).asked()
    }

    pub(super) fn any(self) -> bool {
        self.nvidia.asked() || self.defender.asked()
    }

    /// A click on a fix's button: it asks, or a second click takes that
    /// back; any other fix asking is taken back.
    pub(super) fn click(&mut self, fix: Fix) {
        let asking = self.asking(fix);
        self.cancel();
        if !asking {
            let mut on = false;
            askfirst::ask_click(&mut on, self.confirm(fix));
        }
    }

    pub(super) fn cancel(&mut self) {
        self.nvidia.cancel();
        self.defender.cancel();
    }
}

/// When the Controls page's key files were read: the page's entry, whether
/// the window was in front and whether the key sheet was open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct KeyStamp {
    pub(super) entered: f64,
    pub(super) focused: bool,
    pub(super) sheet: bool,
}

/// Whether the key files are read again, last read at `last`: on the
/// page's first look, as it is entered again, as the window comes back to
/// the front, and as the key sheet closes (it may have written the file).
/// Nothing else: sitting on the page reads nothing.
pub(super) fn key_files_due(last: Option<KeyStamp>, now: KeyStamp) -> bool {
    last.is_none_or(|was| was.entered != now.entered || (now.focused && !was.focused) || (was.sheet && !now.sheet))
}

/// Classic's keys you play with: on foot and at the wheel, side by side.
fn classic_playing_keys(ui: &mut egui::Ui, reference: &keyref::Reference) {
    let source = if reference.from_file {
        format!("{} keys from controls.ini, as the game reads it at start.", reference.layout.name())
    } else {
        "Classic PC keys, the defaults: there is no controls.ini yet.".to_owned()
    };
    ui.label(RichText::new(format!("{source} F10 → Controls changes them.")).size(12.5).color(WEAK));
    ui.add_space(4.0);
    let width = ui.available_width();
    let gap = 32.0;
    let col = ((width - gap) / 2.0).max(240.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (title, lines)) in [("On foot", &reference.on_foot), ("At the wheel", &reference.driving)]
            .into_iter()
            .enumerate()
        {
            if i > 0 {
                ui.add_space(gap);
            }
            ui.allocate_ui_with_layout(vec2(col, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(col);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(widgets::caps_job(title, display_strong(11.0), SOFT));
                ui.add_space(4.0);
                for line in lines.iter() {
                    key_row(ui, &line.keys, line.sep, line.action, 128.0);
                }
            });
        }
    });
}

/// The menus' hotkeys, with Kerosene's menu key (and its other keys on
/// hover) when it loads.
fn menu_keys(ui: &mut egui::Ui, kerosene: Option<&(String, Vec<(&'static str, String)>)>) {
    let mut rows: Vec<(Vec<String>, String, Option<String>)> = Vec::new();
    let mut row = |keys: &[&str], what: &str| rows.push((keys.iter().map(|k| (*k).to_owned()).collect(), what.to_owned(), None));
    row(&["F10"], "Settings menu: graphics, controls, console, frame rate");
    row(&["F11"], "GG Engine: performance and settings menu");
    row(&["F9"], "GG Mod: player, vehicle, weapons, teleport, world, fun");
    if let Some((menu, others)) = kerosene {
        let more = others.iter().map(|(what, key)| format!("{key}: {what}")).collect::<Vec<_>>().join("\n");
        rows.push((vec![menu.clone()], "Kerosene menu".to_owned(), (!more.is_empty()).then(|| format!("Kerosene's other keys, from mods\\Kerosene\\settings.ini:\n{more}"))));
    }
    let mut row = |keys: &[&str], what: &str| rows.push((keys.iter().map(|k| (*k).to_owned()).collect(), what.to_owned(), None));
    row(&["F2"], "Overlay: frame rate, frame times, memory");
    if super::glass::on() {
        row(&[larp_core::freezeclip::KEY_NAME], "Freeze clip: the last 10 s of frame times, for a report");
    }
    row(&["F7"], "First-person camera");
    row(&["F5"], "On-foot keys at the wheel, on and off");
    row(&["F6"], "Free the mouse cursor, or take it back");
    row(&["F8"], "Vehicle camera centring: auto, off, on");
    row(&["[", "]"], "Mouse sensitivity down and up");
    row(&["Alt", "Enter"], "Fullscreen on and off");
    row(&["View", "Menu"], "Settings menu on a controller");
    let glass = super::glass::on();
    if glass {
        ui.spacing_mut().item_spacing.y = 0.0;
    }
    for (i, (keys, what, tip)) in rows.iter().enumerate() {
        // "[" and "]" are one each way; the rest are pressed together.
        let sep = if keys.first().is_some_and(|k| k == "[") { keyref::Sep::Pair } else { keyref::Sep::Chord };
        let r = if glass {
            if i > 0 {
                super::glass::rows::hairline(ui, 0.0);
            }
            // With the row's gap, the words start in line with the keys
            // you play with above them.
            glass_key_row(ui, keys, sep, what, 120.0, None)
        } else {
            key_row(ui, keys, sep, what, 150.0)
        };
        if let Some(tip) = tip {
            r.on_hover_text(tip.as_str());
        }
    }
}

/// Glass's Playing group: where the keys come from as a row, then on foot
/// and at the wheel side by side, each row lit under the pointer and
/// parted by hairlines.
fn glass_playing_keys(ui: &mut egui::Ui, reference: &keyref::Reference) {
    use super::glass::{rows, tokens};
    let (title, detail) = if reference.from_file {
        (
            format!("{} keys", reference.layout.name()),
            "From controls.ini, as the game reads it at start. F10 → Controls changes them.",
        )
    } else {
        (
            "Classic PC keys".to_owned(),
            "The defaults: there is no controls.ini yet. F10 → Controls changes them.",
        )
    };
    rows::list_row(ui, "keys-source", Icon::Keyboard, tokens::TIDE, &title, detail, false, |_| {});
    rows::hairline(ui, 0.0);
    ui.add_space(10.0);
    let width = ui.available_width();
    let gap = 32.0;
    let col = ((width - gap) / 2.0).max(240.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (title, lines)) in [("On foot", &reference.on_foot), ("At the wheel", &reference.driving)]
            .into_iter()
            .enumerate()
        {
            if i > 0 {
                ui.add_space(gap);
            }
            ui.allocate_ui_with_layout(vec2(col, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(col);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(title).font(tokens::strong(tokens::FOOTNOTE)).color(tokens::TEXT_2));
                ui.add_space(6.0);
                for (n, line) in lines.iter().enumerate() {
                    if n > 0 {
                        let (r, _) = ui.allocate_exact_size(vec2(col, 1.0), Sense::hover());
                        ui.painter().rect_filled(r, 0.0, tokens::SEPARATOR);
                    }
                    glass_key_row(ui, &line.keys, line.sep, line.action, 128.0, Some(i));
                }
            });
        }
    });
}

/// What a Get it button downloads, for its hover.
pub(super) fn fetch_tip(f: ready::Fetch) -> &'static str {
    match f {
        ready::Fetch::Agility => {
            "Microsoft's Agility SDK 1.620.2 from nuget.org, checked by SHA-256, into D3D12\\ beside larp.exe"
        }
        ready::Fetch::Fsr => {
            "AMD's FidelityFX SDK 2.4.0 runtime from its GitHub repository, checked by SHA-256, into the FSR folder (files there before are kept in a previous- folder)"
        }
        ready::Fetch::Kerosene => "Kerosene's larp release from its GitHub page, checked by SHA-256, into mods\\",
        ready::Fetch::Meritline => {
            "Meritline's release Achievements.dll from its GitHub page, checked by SHA-256, into mods\\"
        }
        ready::Fetch::Arabic => "Tetn_5's Arabic pack v0.5 from its GitHub release, checked by SHA-256, into arabic\\",
    }
}

/// Why each kind of summary fix can't be pressed now, if it can't.
#[derive(Clone, Copy, Default)]
pub(super) struct FixBlocked {
    get: Option<&'static str>,
    prepare: Option<&'static str>,
    check: Option<&'static str>,
    ask: Option<&'static str>,
}

impl FixBlocked {
    pub(super) fn of(self, fix: readysum::Fix) -> Option<&'static str> {
        match fix {
            readysum::Fix::Get(_) => self.get,
            readysum::Fix::Prepare => self.prepare,
            readysum::Fix::CheckShaders => self.check,
            readysum::Fix::AskFsr => self.ask,
        }
    }
}

/// How many of the summary's lines the hero shows; the rest are counted.
const SUMMARY_SHOWN: usize = 3;

/// The hero's ready summary: one green line when all is well, else what is
/// not, worst first, each cut to a line (whole on hover) with its fix at
/// the right. The first fix of a warning is the accent. Gives the fix
/// pressed.
fn summary_rows(ui: &mut egui::Ui, summary: Option<&readysum::Summary>, blocked: FixBlocked) -> Option<readysum::Fix> {
    let Some(s) = summary else {
        widgets::icon_line(ui, Icon::Clock, "Checking what a start needs…", WEAK);
        return None;
    };
    if s.clear() {
        ok_line(ui, &s.clear_line());
        return None;
    }
    let mut pressed = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    for (i, item) in s.items.iter().take(SUMMARY_SHOWN).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let room = ui.available_width() - if item.fix.is_some() { 128.0 } else { 0.0 };
            ui.allocate_ui_with_layout(
                vec2(room, 30.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(room);
                    let (icon, colour) = match item.level {
                        Level::Bad => (Icon::Cross, BAD),
                        Level::Warn => (Icon::Warn, WARN),
                        _ => (Icon::Info, SOFT),
                    };
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 19.0), Sense::hover());
                    widgets::line_glyph(ui.painter(), icon, r.center(), colour);
                    let ink = if item.level >= Level::Warn { TEXT } else { SOFT };
                    let words = RichText::new(format!("{}: {}", item.title, item.line)).color(ink);
                    let r = ui.add(egui::Label::new(words).truncate());
                    if !item.detail.is_empty() {
                        r.on_hover_text(item.detail.as_str());
                    }
                },
            );
            if let Some(fix) = item.fix {
                let why = blocked.of(fix);
                let accent = i == 0 && item.level >= Level::Warn;
                let r = button(ui, None, fix.words(), accent, why.is_none());
                let r = match (why, fix) {
                    (Some(why), _) => r.on_hover_text(why),
                    (None, readysum::Fix::Get(f)) => r.on_hover_text(fetch_tip(f)),
                    (None, _) => r,
                };
                if r.clicked() {
                    pressed = Some(fix);
                }
            }
        });
    }
    let more = s.items.len().saturating_sub(SUMMARY_SHOWN);
    let passed = match s.passed {
        0 => String::new(),
        1 => "1 check passes".to_owned(),
        n => format!("{n} checks pass"),
    };
    let tail = match (more, passed.is_empty()) {
        (0, true) => String::new(),
        (0, false) => passed,
        (m, true) => format!("{m} more under Ready check below"),
        (m, false) => format!("{m} more under Ready check below · {passed}"),
    };
    if !tail.is_empty() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.label(RichText::new(tail).size(12.5).color(WEAK));
        });
    }
    pressed
}

fn spec_list(ui: &mut egui::Ui, rows: &[(&str, String)]) {
    let width = ui.available_width();
    let label_w = 96.0;
    for (i, (label, value)) in rows.iter().enumerate() {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let t = anim::sweep(ui.ctx(), 0.08 + i as f32 * 0.03, crate::motion::MOVE);
        let p = ui.painter();
        theme_rule(p, rect, t);
        widgets::paint_caps(
            p,
            pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            10.5,
            WEAK,
        );
        let mut job = egui::text::LayoutJob::single_section(
            value.clone(),
            egui::TextFormat::simple(semibold(13.5), TEXT.gamma_multiply(t)),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(width - label_w);
        let galley = p.layout_job(job);
        p.galley(
            pos2(
                rect.left() + label_w,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            TEXT,
        );
    }
    let y = ui.cursor().top();
    ui.painter().rect_filled(
        Rect::from_min_size(pos2(ui.cursor().left(), y), vec2(width, 1.0)),
        0.0,
        HAIRLINE,
    );
}

/// The hairline over a row of a list, drawn in from the left by `t`.
fn theme_rule(p: &egui::Painter, rect: Rect, t: f32) {
    rule(p, rect.left(), rect.right(), rect.top(), t, HAIRLINE);
}

fn is_var_name(k: &str) -> bool {
    !k.is_empty()
        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !k.starts_with(|c: char| c.is_ascii_digit())
}

/// Under a version row of the AMD FSR card: what AMD's runtime offers on
/// this card ([`crate::fsrprobe::card_row`]).
fn offered_row(ui: &mut egui::Ui, shown: &crate::fsrprobe::Shown, framegen: bool, rdna4: bool) {
    use crate::fsrprobe::Row;
    let Some(row) = crate::fsrprobe::card_row(shown, framegen, rdna4) else { return };
    ui.add_space(4.0);
    match row {
        Row::Ok(text) => ok_line(ui, &text),
        Row::Note(text) => widgets::icon_line(ui, Icon::Info, &text, SOFT),
        Row::Quiet(text) => {
            ui.label(RichText::new(text).size(12.0).color(WEAK));
        }
    }
}

/// A colour for a line of the game's output, by what it says.
fn line_colour(line: &str) -> Color32 {
    // Case blind, without a lowered copy of every line every frame.
    let has = |word: &str| {
        line.as_bytes()
            .windows(word.len())
            .any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
    };
    if has("error") || has("panic") || has("fatal") {
        BAD
    } else if has("warn") {
        WARN
    } else {
        SOFT
    }
}

/// What the Upscaler setting says under it about the latest run.
#[derive(Debug, PartialEq)]
enum RanLine {
    Ok(String),
    Warn(String),
    Note(&'static str),
}

/// [`RanLine`] for the version that answered in the latest run (`ran`, as
/// larp logged it: "FSR 4.1.2"), on a card of AMD `generation`, with the FSR
/// version picked here (`fsr_pick`: `3.1` asks for FSR 3.1) and the upscaler
/// picked. AMD's runtime runs FSR 4 on an RX 9000 in FP8 and on an RX 6000 or
/// RX 7000 in an INT8 form that costs more of each frame (AMD's FSR 4 notes).
fn ran_line(ran: Option<&str>, generation: Option<&str>, fsr_pick: &str, upscaler: &str) -> Option<RanLine> {
    let rdna4 = generation == Some("RDNA 4");
    let int8 = matches!(generation, Some("RDNA 2" | "RDNA 3"));
    let fsr4 = ran.is_some_and(|r| r.starts_with("FSR 4"));
    Some(match ran {
        Some(r) if fsr4 && rdna4 => RanLine::Ok(format!(
            "Last run: {r}, AMD's machine-learning upscaler on your RX 9000 card"
        )),
        Some(r) if fsr4 && int8 => RanLine::Ok(format!(
            "Last run: {r}, AMD's machine-learning upscaler in the INT8 form for your card; \
             FSR 3.1 (AMD FSR card below) takes less of each frame"
        )),
        Some(r) if rdna4 && r.starts_with("FSR ") && fsr_pick == "3.1" => {
            RanLine::Ok(format!("Last run: {r}, as picked in the AMD FSR card below"))
        }
        Some(r) if rdna4 && r.starts_with("FSR ") => RanLine::Warn(format!(
            "Last run: {r}. Your card can run FSR 4: unless FSR 3.1 is picked in F10, update \
             the Adrenalin driver and let the Ready check get AMD's FSR files again"
        )),
        Some(r) => RanLine::Ok(format!("Last run: {r}")),
        None if upscaler == "fsr" && rdna4 => RanLine::Note(
            "FSR 4 runs on your card when AMD's FSR files are in place (Ready check). After a \
             run, the version that answered shows here.",
        ),
        None if upscaler == "fsr" && int8 => RanLine::Note(
            "FSR 4 runs on your card too, in AMD's INT8 form, when AMD's FSR files are in place \
             (Ready check); FSR 3.1 takes less of each frame. After a run, the version that \
             answered shows here.",
        ),
        None => return None,
    })
}

/// What a mod's row says in Glass: whether it loads with the game, and the
/// folder it loads from (`mods\`, `bin\mods\`, or the full one outside
/// the Larp folder).
pub(super) fn mod_row_words(m: &modman::ModEntry, root: &std::path::Path) -> String {
    let dir = m.path.parent().unwrap_or(root);
    let place = match dir.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => format!("{}\\", rel.display()).replace('/', "\\"),
        _ => dir.display().to_string(),
    };
    if m.enabled {
        format!("Loads with the game, from {place}")
    } else {
        format!("Off: left in {place} as {}, not loaded", m.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))
    }
}

/// What the Glass rows under Your mods asked for this frame.
#[derive(Default)]
struct ModsAsked {
    get_kerosene: bool,
    add_gg: bool,
    open: bool,
    rescan: bool,
    toggle: Option<(usize, bool)>,
    /// Update pressed on a library mod's row: its id and `owner/name`.
    update: Option<(u64, String)>,
}

/// The newer release out for the mod in `m`'s row, when it is one of a
/// library mod's files (`mods_dir`: where those are, `mods\`).
pub(super) fn newer_for<'a>(m: &modman::ModEntry, newer: &'a [super::modtrial::Newer], mods_dir: &std::path::Path) -> Option<&'a super::modtrial::Newer> {
    newer.iter().find(|n| n.files.iter().any(|f| super::modtrial::is_file_of(mods_dir, &m.path, f)))
}

/// The Kerosene row's words, by whether it is in (and on).
pub(super) fn kerosene_words(on: Option<bool>) -> &'static str {
    match on {
        Some(true) => "Installed. F3 opens it in game; its keys are moved off ViceLarp's F5–F11.",
        Some(false) => "Installed, but switched off in the list below.",
        None => "God mode, vehicle and ped spawner, 1,400+ teleports, weather, wardrobe and more. \
                 One click installs the release ViceLarp checked.",
    }
}

/// The GG Extras row's words, by whether it is in `mods\` and whether the
/// zip's `extras\` has it to add.
pub(super) fn gg_extras_words(added: bool, have_extras: bool) -> &'static str {
    match (added, have_extras) {
        (true, _) => "Added. In Kerosene's menu: Addons > GG Extras.",
        (false, true) => "Auto teleport to waypoint, blink, sky drop, back to where you died, last vehicle. \
                          Needs Kerosene.",
        (false, false) => "In the release zip's extras\\ folder: copy GG-Extras.asi into mods\\.",
    }
}

/// The Installed mods row's words: how many are on, and the one warning.
pub(super) fn installed_words(on: usize, total: usize) -> String {
    if total == 0 {
        return "None yet. Drop .dll or .asi files in the mods\\ folder, then Rescan.".to_owned();
    }
    format!("{on} of {total} on. Mods are native code: add only ones you trust.")
}

/// Glass: Kerosene, GG Extras, the installed count and each mod, as rows
/// with their actions at the right (Classic draws headings and lines).
/// `tool` is the running tool's title, its output, whether Kerosene is
/// being fetched, and whether a tool or the game is busy; `newer`, the
/// library mods with a newer release and the folder their files are in.
fn mods_rows_glass(
    ui: &mut egui::Ui,
    mods: &[modman::ModEntry],
    root: &std::path::Path,
    have_extras: bool,
    tool: (&str, &str, bool, bool),
    newer: (&[super::modtrial::Newer], &std::path::Path),
) -> ModsAsked {
    let (tool_title, tool_output, getting, busy) = tool;
    let mut asked = ModsAsked::default();
    let kerosene = modman::find(mods, modman::KEROSENE);
    let gg = modman::find(mods, modman::GG_EXTRAS);

    let mut words = kerosene_words(kerosene.map(|k| k.enabled)).to_owned();
    if getting {
        words = "Installing: downloading and checking...".to_owned();
    } else if tool_title == "Get Kerosene"
        && let Some(last) = tool_output.lines().rev().map(str::trim).find(|l| !l.is_empty())
    {
        words = format!("{words}\n{last}");
    }
    divider(ui);
    setting(ui, "Kerosene", &words, |ui| {
        let label = if kerosene.is_some() { "Reinstall" } else { "Get Kerosene" };
        if button(ui, None, label, kerosene.is_none(), !busy)
            .on_hover_text(format!(
                "Kerosene {} (by ACDevkit) from its GitHub release, checked by SHA-256, into mods\\. \
                 Only ViceHook, Kerosene and its data folder; your Kerosene settings are kept.",
                ready::KEROSENE_VERSION
            ))
            .clicked()
        {
            asked.get_kerosene = true;
        }
    });
    divider(ui);
    setting(ui, "GG Extras", gg_extras_words(gg.is_some(), have_extras), |ui| {
        if gg.is_none()
            && have_extras
            && button(ui, None, "Add GG Extras", false, !busy)
                .on_hover_text("Copies extras\\GG-Extras.asi into mods\\")
                .clicked()
        {
            asked.add_gg = true;
        }
    });
    divider(ui);
    let on = mods.iter().filter(|m| m.enabled).count();
    setting(ui, "Installed mods", &installed_words(on, mods.len()), |ui| {
        if button(ui, Some(Icon::Folder), "Open folder", false, true)
            .on_hover_text("Open the mods\\ folder in Explorer")
            .clicked()
        {
            asked.open = true;
        }
        if button(ui, None, "Rescan", false, true).clicked() {
            asked.rescan = true;
        }
    });
    for (i, m) in mods.iter().enumerate() {
        // Keyed by the mod, not its place: a mod added above does not
        // hand its switch's motion to the next row.
        ui.push_id(m.display.to_ascii_lowercase(), |ui| {
            divider(ui);
            let update = newer_for(m, newer.0, newer.1);
            let mut words = mod_row_words(m, root);
            if let Some(n) = update {
                words = format!("{words}\n{}", n.row_words());
            }
            setting(ui, &m.display, &words, |ui| {
                let mut en = m.enabled;
                if toggle(ui, &mut en).changed() {
                    asked.toggle = Some((i, en));
                }
                if let Some(n) = update
                    && button(ui, None, "Update", true, !busy)
                        .on_hover_text(format!(
                            "Downloads {} {} into the quarantine and shows what it is before anything changes. \
                             Until it is checked again, its sign in the library says Not tested.",
                            n.name, n.out
                        ))
                        .clicked()
                {
                    asked.update = Some((n.id, n.repo.clone()));
                }
            });
        });
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::{RanLine, ran_line};

    #[test]
    fn a_mod_row_says_whether_it_loads_and_from_where() {
        use crate::modman::ModEntry;
        use std::path::{Path, PathBuf};
        let root = Path::new("/larp");
        let on = ModEntry { display: "Kerosene.asi".into(), path: PathBuf::from("/larp/mods/Kerosene.asi"), enabled: true };
        assert_eq!(super::mod_row_words(&on, root), "Loads with the game, from mods\\");
        let off = ModEntry { display: "Trainer.dll".into(), path: PathBuf::from("/larp/bin/mods/Trainer.dll.off"), enabled: false };
        assert_eq!(super::mod_row_words(&off, root), "Off: left in bin\\mods\\ as Trainer.dll.off, not loaded");
        let outside = ModEntry { display: "x.asi".into(), path: PathBuf::from("/appdata/larp/mods/x.asi"), enabled: true };
        assert_eq!(super::mod_row_words(&outside, root), "Loads with the game, from /appdata/larp/mods");
    }

    #[test]
    fn a_library_mods_row_finds_its_newer_release() {
        use crate::modman::ModEntry;
        use std::path::{Path, PathBuf};
        let n = super::super::modtrial::Newer {
            id: 7,
            repo: "someone/Trainer".into(),
            name: "Trainer".into(),
            have: "v1.2".into(),
            out: "v1.3".into(),
            files: vec!["Trainer.asi".into()],
        };
        let dir = Path::new("/larp/mods");
        let row = |p: &str, on: bool| ModEntry { display: "Trainer.asi".into(), path: PathBuf::from(p), enabled: on };
        let newer = std::slice::from_ref(&n);
        assert_eq!(super::newer_for(&row("/larp/mods/Trainer.asi", true), newer, dir).map(|n| n.id), Some(7));
        assert_eq!(super::newer_for(&row("/larp/mods/Trainer.asi.off", false), newer, dir).map(|n| n.id), Some(7));
        // The same name loaded from elsewhere is not the library's.
        assert!(super::newer_for(&row("/larp/bin/mods/Trainer.asi", true), newer, dir).is_none());
        assert!(super::newer_for(&row("/larp/mods/Trainer.asi", true), &[], dir).is_none());
    }

    #[test]
    fn the_glass_mod_rows_say_what_is_in_and_what_to_do() {
        assert!(super::kerosene_words(Some(true)).contains("F3"));
        assert!(super::kerosene_words(Some(false)).contains("switched off"));
        assert!(super::kerosene_words(None).contains("One click"));
        assert!(super::gg_extras_words(true, false).starts_with("Added"));
        assert!(super::gg_extras_words(false, true).contains("Needs Kerosene"));
        assert!(super::gg_extras_words(false, false).contains("extras\\"));
        assert_eq!(super::installed_words(2, 4), "2 of 4 on. Mods are native code: add only ones you trust.");
        assert!(super::installed_words(0, 0).starts_with("None yet"));
        // No heading-style dashes in the rows' words.
        for w in [super::kerosene_words(Some(true)), super::gg_extras_words(true, true)] {
            assert!(!w.contains(" — "), "{w}");
        }
    }

    #[test]
    fn the_last_run_line_says_what_the_version_means_on_this_card() {
        let ok = |s: &str| Some(RanLine::Ok(s.to_owned()));
        assert_eq!(
            ran_line(Some("FSR 4.1.2"), Some("RDNA 4"), "", "fsr"),
            ok("Last run: FSR 4.1.2, AMD's machine-learning upscaler on your RX 9000 card")
        );
        assert!(matches!(
            ran_line(Some("FSR 4.1.2"), Some("RDNA 3"), "", "fsr"),
            Some(RanLine::Ok(t)) if t.contains("INT8") && t.contains("FSR 3.1")
        ));
        // FSR 3.1 on an RX 9000: asked for here, not a fault.
        assert_eq!(
            ran_line(Some("FSR 3.1.6"), Some("RDNA 4"), "3.1", "fsr"),
            ok("Last run: FSR 3.1.6, as picked in the AMD FSR card below")
        );
        assert!(matches!(ran_line(Some("FSR 3.1.6"), Some("RDNA 4"), "", "fsr"), Some(RanLine::Warn(_))));
        assert!(matches!(ran_line(Some("FSR 3.1.6"), Some("RDNA 4"), "default", "fsr"), Some(RanLine::Warn(_))));
        assert_eq!(ran_line(Some("FSR 3.1.6"), Some("RDNA 1"), "", "fsr"), ok("Last run: FSR 3.1.6"));
        assert_eq!(ran_line(Some("FSR 3.1.6"), None, "", "fsr"), ok("Last run: FSR 3.1.6"));
        assert_eq!(ran_line(Some("DittoSR 1.2"), Some("RDNA 4"), "", "dittosr"), ok("Last run: DittoSR 1.2"));
        // No run yet: a note only where FSR is picked on a card that runs FSR 4.
        assert!(matches!(ran_line(None, Some("RDNA 4"), "", "fsr"), Some(RanLine::Note(_))));
        assert!(matches!(ran_line(None, Some("RDNA 2"), "", "fsr"), Some(RanLine::Note(t)) if t.contains("INT8")));
        assert_eq!(ran_line(None, Some("RDNA 4"), "", "dlss"), None);
        assert_eq!(ran_line(None, None, "", "fsr"), None);
    }
}
