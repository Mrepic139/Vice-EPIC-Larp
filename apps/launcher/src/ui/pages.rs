//! The launcher's pages: Play, Graphics, Controls, Tools and About.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};

use super::theme::*;
use super::widgets::{
    self, Icon, bad_line, button, callout, card, card_with, chip, combo, divider, glass_chip,
    keycap, ok_line, paint_icon, segmented, setting, stat, toggle,
};
use super::{App, elevated, pick_folder, vendor_colour};
use crate::config;
use crate::fmt;
use crate::gpu;
use crate::modman;
use crate::ready::{self, Level};
use crate::run;

/// The width of a setting's drop-down.
const COMBO_W: f32 = 270.0;

impl App {
    /// Under the game-folder row: a spinner while the drives are swept, then
    /// a one-click list of the installs found that are not already chosen.
    fn detect_strip(&mut self, ui: &mut egui::Ui) {
        if self.detect_busy() {
            let scanned = self.detect_scanned();
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(15.0));
                let text = if scanned > 0 {
                    format!("Scanning your drives for the game… {scanned} folders")
                } else {
                    "Scanning your drives for the game…".to_owned()
                };
                ui.label(RichText::new(text).size(12.5).color(WEAK));
            });
            ui.ctx().request_repaint();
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
        ui.label(RichText::new("Detected installs").size(12.0).color(WEAK));
        for c in others {
            ui.horizontal(|ui| {
                if button(ui, Some(Icon::Folder), "Use", false, true).clicked() {
                    self.settings.game_dir = c.dir.to_string_lossy().into_owned();
                }
                let note = if c.markers.is_empty() {
                    String::new()
                } else {
                    format!("   ·   {}", c.markers.join(", "))
                };
                ui.label(
                    RichText::new(format!("{}{note}", c.dir.display()))
                        .size(12.5)
                        .color(TEXT),
                );
            });
        }
    }

    /// The Mods card on the Play page: the master Mod Menu switch, then a
    /// manager that lists the mods the runtime would load and turns each on or
    /// off. Mod-manager ideas adapted from VISE, Kerosene, Ignition,
    /// AmericasLauncher and VI-Launcher (see About → Credits).
    fn mods_card(&mut self, ui: &mut egui::Ui) {
        if self.settings.mod_menu && !self.mods_scanned {
            self.refresh_mods();
        }
        let mods = self.mods.clone();
        let mut toggle_mod: Option<(usize, bool)> = None;
        let mut rescan = false;
        let mut open = false;
        let (tool_title, tool_output) = self.tool.snapshot();
        let tool_busy = self.tool.is_busy() || self.game.phase().busy();
        let getting = self.tool.is_busy() && tool_title == "Get Kerosene";
        let extras_src = self.paths.root.join("extras").join(modman::GG_EXTRAS);
        let have_extras = extras_src.is_file();
        let mut get_kerosene = false;
        let mut add_gg = false;

        card(ui, Icon::Spark, "Mods", |ui| {
            setting(
                ui,
                "Mod Menu (GG Engine)",
                "The in-game menu (F11) — and the master switch for loading mods.",
                |ui| {
                    toggle(ui, &mut self.settings.mod_menu);
                },
            );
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
                ui.label(RichText::new("Mod menu — Kerosene").size(13.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if kerosene.is_some() { "Reinstall" } else { "Get Kerosene" };
                    if button(ui, Some(Icon::Spark), label, kerosene.is_none(), !tool_busy)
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
                    "Installed — F3 opens it in game (its keys are moved off LarpCity's F5–F11).",
                ),
                Some(_) => widgets::warn_line(ui, "Installed, but switched off in the list below."),
                None => {
                    ui.label(
                        RichText::new(
                            "God mode, vehicle and ped spawner, 1,400+ teleports, weather, wardrobe and more. \
                             One click installs the release LarpCity checked, verified by SHA-256.",
                        )
                        .size(12.0)
                        .color(WEAK),
                    );
                }
            }
            if getting {
                ui.label(RichText::new("Installing Kerosene: downloading and checking...").size(12.0).color(SOFT));
            } else if tool_title == "Get Kerosene" {
                let last = tool_output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
                if !last.is_empty() {
                    ui.label(RichText::new(last).size(12.0).color(WEAK));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("GG Extras — LarpCity's addon for Kerosene").size(13.0).strong());
                if gg.is_none() && have_extras {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, Some(Icon::Spark), "Add GG Extras", false, !tool_busy)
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
                        RichText::new("In the release zip's extras\\ folder: copy GG-Extras.asi into mods\\.")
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
                        .size(13.0)
                        .strong(),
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
                    ui.horizontal(|ui| {
                        let mut en = m.enabled;
                        if toggle(ui, &mut en).changed() {
                            toggle_mod = Some((i, en));
                        }
                        let colour = if m.enabled { TEXT } else { WEAK };
                        let suffix = if m.enabled { "" } else { "   (off)" };
                        ui.label(
                            RichText::new(format!("{}{suffix}", m.display))
                                .size(13.0)
                                .color(colour),
                        );
                    });
                }
            }
        });

        // Apply the chosen action outside the card's borrow of `self`.
        if let Some((i, en)) = toggle_mod {
            if let Some(m) = self.mods.get(i) {
                let _ = crate::modman::set_enabled(m, en);
            }
            self.refresh_mods();
        }
        if rescan {
            self.refresh_mods();
        }
        if open {
            let dir = self.mods_folder();
            Self::open_folder(&dir);
        }
        if get_kerosene {
            let to = self.mods_folder();
            self.tool.spawn("Get Kerosene", self.wake.clone(), move || {
                ready::fetch(ready::Fetch::Kerosene, &to)
            });
        }
        if add_gg {
            let ctx = ui.ctx().clone();
            match modman::add_copy(&extras_src, &self.mods_folder()) {
                Ok(_) => self.toast(&ctx, Icon::Check, GOOD, "GG Extras added to mods\\"),
                Err(e) => self.toast(&ctx, Icon::Info, BAD, format!("Couldn't add GG Extras: {e}")),
            }
            self.refresh_mods();
        }
    }

    pub(super) fn play_page(&mut self, ui: &mut egui::Ui) {
        self.hero(ui);
        ui.add_space(18.0);
        self.stats_row(ui);
        if !self.settings.last_report.is_empty() {
            ui.add_space(10.0);
            let text = format!("Last run: {}", self.settings.last_report);
            widgets::icon_line(ui, Icon::Gauge, &text, ACCENT);
        }
        ui.add_space(18.0);

        card(ui, Icon::Folder, "Game folder", |ui| {
            ui.label(
                RichText::new("The folder that holds game_scarlett_master.exe.")
                    .size(13.0)
                    .color(WEAK),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 250.0;
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.settings.game_dir)
                        .desired_width(w)
                        .margin(vec2(10.0, 7.0))
                        .hint_text("D:\\Games\\...\\Content"),
                );
                if edit.lost_focus() {
                    self.settings.game_dir = self.settings.game_dir.trim().trim_matches('"').to_owned();
                }
                let scanning = self.detect_busy();
                if button(ui, Some(Icon::Spark), "Auto-detect", false, !scanning)
                    .on_hover_text("Sweep every drive for the game and pick it for you")
                    .clicked()
                {
                    self.start_detect();
                }
                if button(ui, Some(Icon::Folder), "Browse", true, true)
                    .on_hover_text("Pick the folder in a dialog")
                    .clicked()
                    && let Some(dir) = pick_folder()
                {
                    self.settings.game_dir = dir.to_string_lossy().into_owned();
                }
            });
            ui.add_space(6.0);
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
                        "{} is missing: keep LarpCity.exe in the Larp folder next to bin\\",
                        self.paths.larp_exe.display()
                    ),
                );
            }
        });

        self.ready_card(ui);
        self.mods_card(ui);

        let ctx = ui.ctx().clone();
        let mut apply = false;
        card_with(
            ui,
            Icon::Chip,
            "Your system",
            |ui| {
                if self.card.is_some()
                    && button(ui, Some(Icon::Spark), "Use recommended", false, true)
                        .on_hover_text("Console by memory, the card's upscaler, and a frame cap that fits your display")
                        .clicked()
                {
                    apply = true;
                }
            },
            |ui| match &self.card {
                Some(c) => {
                    ui.horizontal_wrapped(|ui| {
                        let (colour, vendor) = vendor_colour(c);
                        chip(ui, vendor, colour);
                        if let Some(generation) = c.amd_generation() {
                            chip(ui, generation, ACCENT_2);
                        }
                        chip(ui, &format!("{} GB", (c.vram_mb + 512) / 1024), SOFT);
                        if let Some(hz) = self.refresh_hz {
                            chip(ui, &format!("{hz} Hz display"), SOFT);
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(&c.name).font(semibold(17.0)).color(TEXT));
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
                        .color(WEAK),
                    );
                    let notes = c.notes();
                    if !notes.is_empty() {
                        ui.add_space(6.0);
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
                    combo(ui, "session_console", &mut self.settings.console, config::CONSOLES, COMBO_W);
                },
            );
            divider(ui);
            setting(ui, "Frame-rate cap", "Above 60 drives V2's faster frame clock.", |ui| {
                combo(ui, "session_fps", &mut self.settings.frame_rate, config::FRAME_RATES, COMBO_W);
            });
            divider(ui);
            setting(
                ui,
                "Minimize while playing",
                "The launcher steps aside and comes back when the game closes.",
                |ui| {
                    toggle(ui, &mut self.settings.minimize_while_playing);
                },
            );
        });

        self.output_card(ui);
    }

    /// The banner at the top of the Play page: the brand gradient, a skyline,
    /// what the next run will be, and chips for the card and its settings.
    fn hero(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 212.0), Sense::hover());
        let p = ui.painter().clone();
        let time = ui.input(|i| i.time) as f32;
        shadow(&p, rect, 20.0, 4.0, 120);
        textured(&p, rect, 20, &self.grads.hero, Color32::WHITE);
        // The skyline, two layers deep, with a few lit windows.
        let clip = p.with_clip_rect(rect.shrink(1.0));
        for (layer, (shade, scale, seed)) in [(70u8, 0.8f32, 7u32), (140, 1.0, 13)].iter().enumerate() {
            let mut x = rect.left() - 10.0;
            let mut s = *seed;
            let mut next = || {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (s >> 16) as f32 / 65_535.0
            };
            while x < rect.right() {
                let w = 22.0 + next() * 34.0;
                let h = (40.0 + next() * 90.0) * scale;
                let building = Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + w - 4.0, rect.bottom()));
                clip.rect_filled(building, 2.0, Color32::from_rgba_premultiplied(10, 4, 18, *shade));
                if layer == 1 {
                    let cols = ((w - 10.0) / 7.0) as i32;
                    let rows = ((h - 14.0) / 10.0) as i32;
                    for r in 0..rows {
                        for c in 0..cols {
                            let lit = next();
                            if lit > 0.86 {
                                let flicker = ((time * 0.7 + lit * 40.0).sin() * 0.5 + 0.5) * 0.35 + 0.65;
                                let win = Rect::from_min_size(
                                    pos2(building.left() + 5.0 + c as f32 * 7.0, building.top() + 7.0 + r as f32 * 10.0),
                                    vec2(3.0, 4.0),
                                );
                                clip.rect_filled(
                                    win,
                                    0.5,
                                    Color32::from_rgba_premultiplied(255, 196, 120, (90.0 * flicker) as u8),
                                );
                            }
                        }
                    }
                }
                x += w;
            }
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        textured(&clip, rect, 20, &self.grads.shade, Color32::WHITE.gamma_multiply(0.85));
        // A thin light along the top edge.
        p.rect_stroke(
            rect,
            20.0,
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            egui::StrokeKind::Inside,
        );

        let (title, sub) = if let (Some(pct), Some(m)) = (self.moving_percent(), &self.moving) {
            (
                "Bringing your things over",
                format!("Compiled shaders and mods from {}: {pct}%. Play is ready when it finishes.", m.from.display()),
            )
        } else if self.ready() {
            (
                "Ready when you are",
                format!(
                    "{}  ·  {}  ·  {}",
                    super::short_console(&self.settings.console),
                    super::short_controls(&self.settings.controls),
                    super::frame_rate_words(&self.settings.frame_rate)
                ),
            )
        } else if !self.game_ok() {
            (
                "Let's find your game",
                "Point LarpCity at the folder with game_scarlett_master.exe below.".to_owned(),
            )
        } else {
            (
                "Almost there",
                "bin\\larp.exe is missing: keep LarpCity.exe in the Larp folder.".to_owned(),
            )
        };
        let left = rect.left() + 30.0;
        p.text(
            pos2(left, rect.top() + 30.0),
            Align2::LEFT_TOP,
            "LARPCITY V2",
            semibold(12.0),
            Color32::from_white_alpha(190),
        );
        p.text(
            pos2(left, rect.top() + 50.0),
            Align2::LEFT_TOP,
            title,
            bold(34.0),
            Color32::WHITE,
        );
        p.text(
            pos2(left, rect.top() + 96.0),
            Align2::LEFT_TOP,
            sub,
            regular(14.5),
            Color32::from_white_alpha(225),
        );

        let chips = Rect::from_min_size(pos2(left, rect.bottom() - 52.0), vec2(width - 60.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(chips), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(c) = &self.card {
                    glass_chip(ui, Some(Icon::Chip), &c.name.replace("AMD ", "").replace("NVIDIA ", ""));
                }
                if let Some(hz) = self.refresh_hz {
                    glass_chip(ui, Some(Icon::Display), &format!("{hz} Hz"));
                }
                let upscaler = match self.settings.upscaler.as_str() {
                    "" => "Upscaler from F10".to_owned(),
                    u => config::label(config::UPSCALERS, u),
                };
                glass_chip(ui, Some(Icon::Spark), &upscaler);
                if !matches!(self.settings.frame_generation.as_str(), "" | "off") {
                    glass_chip(ui, Some(Icon::Bolt), &format!("Frame gen {}", self.settings.frame_generation));
                }
            });
        });
    }

    fn stats_row(&mut self, ui: &mut egui::Ui) {
        let gap = 12.0;
        let w = ((ui.available_width() - gap * 3.0) / 4.0).max(140.0);
        let cache = self.cache_stats();
        let (play, sessions, last) = (
            fmt::play_time(self.settings.play_seconds),
            fmt::count(u64::from(self.settings.sessions)),
            fmt::ago(self.settings.last_played, fmt::now()),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            stat(ui, w, Icon::Clock, ACCENT, &play, "played here");
            let runs = if self.settings.sessions == 1 { "session" } else { "sessions" };
            stat(ui, w, Icon::Play, ACCENT_2, &sessions, runs);
            stat(ui, w, Icon::Spark, VIOLET, &last, "last played");
            let (value, caption) = match cache {
                Some(c) if c.files > 0 => (fmt::bytes(c.bytes), format!("cache · {} files", fmt::count(c.files))),
                Some(_) => ("Empty".into(), "first start compiles".into()),
                None => ("...".into(), "counting the cache".into()),
            };
            stat(ui, w, Icon::Disk, GOOD, &value, &caption);
        });
    }

    /// What a start needs that the launcher can check first, with the
    /// downloads that fix what is missing. Passed checks are chips; the rest
    /// are lines saying what to do.
    fn ready_card(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        self.refresh_ready(now, false);
        let checks = self.ready.lock().ok().and_then(|r| r.as_ref().map(|(_, c)| c.clone()));
        let (title, output) = self.tool.snapshot();
        let fetching = self.tool.is_busy() && title.starts_with("Get ");
        let busy = self.tool.is_busy() || self.game.phase().busy();
        let mut fetch = None;
        card_with(
            ui,
            Icon::Shield,
            "Ready check",
            |ui| match checks.as_deref().map(ready::worst) {
                _ if fetching => {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    widgets::spinner(ui.painter(), r.center(), 7.0, now, ACCENT_2);
                    ui.ctx().request_repaint();
                }
                None => {
                    ui.label(RichText::new("Checking...").size(12.0).color(WEAK));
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
                let passed: Vec<_> = checks.iter().filter(|c| c.level == Level::Ok).collect();
                if !passed.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for c in &passed {
                            chip(ui, c.title, GOOD).on_hover_text(c.text.as_str());
                        }
                    });
                }
                for c in checks.iter().filter(|c| c.level != Level::Ok) {
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        let room = ui.available_width() - if c.fetch.is_some() { 132.0 } else { 0.0 };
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
                            && button(ui, Some(Icon::Spark), "Get it", c.level >= Level::Warn, !busy)
                                .on_hover_text(match f {
                                    ready::Fetch::Agility => {
                                        "Microsoft's Agility SDK 1.620.2 from nuget.org, checked by SHA-256, into D3D12\\ beside larp.exe"
                                    }
                                    ready::Fetch::Fsr => {
                                        "AMD's FidelityFX SDK 2.4.0 runtime from its GitHub repository, checked by SHA-256, into the FSR folder"
                                    }
                                    ready::Fetch::Kerosene => {
                                        "Kerosene's larp release from its GitHub page, checked by SHA-256, into mods\\"
                                    }
                                })
                                .clicked()
                        {
                            fetch = Some(f);
                        }
                    });
                }
                if !fetching && title.starts_with("Get ") {
                    let last = output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
                    if !last.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(last).size(12.0).color(WEAK));
                    }
                }
            },
        );
        if let Some(f) = fetch {
            let env = self.settings.environment(&self.paths);
            let to = match f {
                ready::Fetch::Agility => ready::agility_dir(&self.paths.larp_exe),
                ready::Fetch::Fsr => ready::upscaler_dirs(&env, &self.paths.larp_exe).0,
                ready::Fetch::Kerosene => self.mods_folder(),
            };
            self.tool.spawn(&format!("Get {}", f.label()), self.wake.clone(), move || ready::fetch(f, &to));
        }
    }

    fn output_card(&mut self, ui: &mut egui::Ui) {
        let lines = self
            .game
            .lines
            .lock()
            .map(|l| l.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        if lines.is_empty() {
            return;
        }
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
                ui.label(RichText::new(format!("{} lines", fmt::count(lines.len() as u64))).size(12.0).color(WEAK));
            },
            |ui| {
                if self.show_output {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(8, 9, 13))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            // Without a floor, egui squeezes a scroll area at
                            // the foot of the page to 64 points (four lines).
                            egui::ScrollArea::vertical()
                                .max_height(280.0)
                                .min_scrolled_height(280.0)
                                .stick_to_bottom(true)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for line in &lines {
                                        ui.label(RichText::new(line).font(mono(12.0)).color(line_colour(line)));
                                    }
                                });
                        });
                } else {
                    let last = lines.last().cloned().unwrap_or_default();
                    ui.label(RichText::new(last).font(mono(12.0)).color(line_colour(lines.last().map_or("", |l| l))));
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
            "\"F10 menu decides\" keeps what you set in game; anything else wins over it at every start.",
        );

        card(ui, Icon::Display, "Display", |ui| {
            setting(ui, "Window", "Borderless switches instantly with Alt+Enter.", |ui| {
                combo(ui, "display_mode", &mut self.settings.display_mode, config::DISPLAY_MODES, COMBO_W);
            });
            divider(ui);
            setting(ui, "Resolution", "The output size; the upscaler renders below it.", |ui| {
                combo(ui, "resolution", &mut self.settings.resolution, config::RESOLUTIONS, COMBO_W);
            });
            divider(ui);
            setting(ui, "HDR10", "When Windows HDR is on for this display.", |ui| {
                toggle(ui, &mut self.settings.hdr);
            });
            divider(ui);
            setting(
                ui,
                "No tearing",
                "Turn on if you see a tear band; leave off for VRR (FreeSync, G-Sync).",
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
                    combo(ui, "frame_rate", &mut self.settings.frame_rate, config::FRAME_RATES, COMBO_W);
                },
            );
            if let Some(hz) = hz
                && hz >= 120
                && !self.settings.frame_rate_above_sixty()
            {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Quick pick:").size(12.5).color(WEAK));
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
                    "Above 60 is past what the game was made for. V2's frame clock and display modes follow the cap; if physics or animation act up, go back to 60. Frame generation on top smooths motion further (FSR makes 2x; MVFG up to 6x).",
                );
            }
            divider(ui);
            setting(
                ui,
                "Even frame pacing",
                "Steadier frame times with frame generation, for a little latency.",
                |ui| {
                    toggle(ui, &mut self.settings.even_pacing);
                },
            );
            divider(ui);
            setting(
                ui,
                "Frame-time log",
                "Every frame's time in logs\\frametimes.csv, for graphs. The run's average, 99th percentile and 1% low show on the Play page either way.",
                |ui| {
                    toggle(ui, &mut self.settings.frametimes_csv);
                },
            );
            divider(ui);
            setting(
                ui,
                "Where frame time goes (one run)",
                "For finding stutter, not for measuring fps: the next run logs the card's time by kind of work in logs\\play.log, costing a few fps, and this turns itself off when the game closes.",
                |ui| {
                    toggle(ui, &mut self.settings.card_times);
                },
            );
        });

        card(ui, Icon::Spark, "Upscaling and frame generation", |ui| {
            setting(ui, "Upscaler", "FSR runs on every card; DLSS needs NVIDIA RTX.", |ui| {
                combo(ui, "upscaler", &mut self.settings.upscaler, config::UPSCALERS, COMBO_W);
            });
            divider(ui);
            setting(ui, "Render size", "Lower renders faster and upscales more.", |ui| {
                combo(ui, "upscaler_scale", &mut self.settings.upscaler_scale, config::UPSCALER_SCALES, COMBO_W);
            });
            divider(ui);
            setting(ui, "Frame generation", "Generated frames between the rendered ones.", |ui| {
                combo(
                    ui,
                    "frame_generation",
                    &mut self.settings.frame_generation,
                    config::FRAME_GENERATIONS,
                    COMBO_W,
                );
            });
            divider(ui);
            setting(ui, "Frame generator", "Automatic picks your card's own.", |ui| {
                combo(
                    ui,
                    "frame_generator",
                    &mut self.settings.frame_generator,
                    config::FRAME_GENERATORS,
                    COMBO_W,
                );
            });
            if let Some(c) = &self.card
                && c.vendor == gpu::AMD
                && self.settings.upscaler == "dlss"
            {
                ui.add_space(6.0);
                callout(ui, Icon::Warn, WARN, "DLSS needs an NVIDIA card; on your AMD card pick FSR.");
            }
            if !matches!(self.settings.frame_generation.as_str(), "" | "off")
                && self.settings.upscaler == "off"
            {
                ui.add_space(6.0);
                callout(ui, Icon::Warn, WARN, "Frame generation needs DLSS, FSR or DittoSR upscaling.");
            }
        });

        card(ui, Icon::Bolt, "Start-up", |ui| {
            setting(
                ui,
                "Shader compile threads",
                "More threads finish the first start sooner, with the PC busier meanwhile.",
                |ui| {
                    combo(ui, "threads", &mut self.settings.compile_threads, config::COMPILE_THREADS, COMBO_W);
                },
            );
            divider(ui);
            setting(ui, "Skip the intro movie", "Straight to the title screen.", |ui| {
                toggle(ui, &mut self.settings.skip_intro);
            });
        });
    }

    pub(super) fn controls_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Controls",
            "Keyboard and mouse, or a controller with matching button prompts.",
        );
        card(ui, Icon::Pad, "Play with", |ui| {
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
                        "The camera swings back behind the car by itself (F8 cycles in game).",
                        |ui| {
                            toggle(ui, &mut self.settings.vehicle_auto_center);
                        },
                    );
                }
                "playstation" => {
                    setting(
                        ui,
                        "Adaptive triggers and light bar",
                        "DualSense and DualShock 4 over USB or Bluetooth; no DS4Windows needed.",
                        |ui| {
                            toggle(ui, &mut self.settings.adaptive_triggers);
                        },
                    );
                }
                "xbox" => {
                    widgets::icon_line(ui, Icon::Info, "Pure controller mode: the mouse cursor stays free.", SOFT);
                }
                _ => {
                    widgets::icon_line(
                        ui,
                        Icon::Info,
                        "The F10 menu's Controls tab decides (keyboard and mouse until a controller is used).",
                        SOFT,
                    );
                }
            }
            ui.add_space(10.0);
            let ini = self.paths.root.join("controls.ini");
            if button(ui, Some(Icon::Keyboard), "Edit key bindings", false, true)
                .on_hover_text(ini.display().to_string())
                .clicked()
            {
                run::edit(&ini);
            }
        });
        card(ui, Icon::Keyboard, "In game", |ui| {
            for (keys, what) in [
                (&["F10"][..], "Settings menu: graphics, controls, console, frame rate"),
                (&["F11"][..], "GG Engine: performance and settings menu"),
                (&["F9"][..], "GG Mod: player, vehicle, weapons, teleport, world, fun"),
                (&["F2"][..], "Overlay: frame rate, frame times, memory"),
                (&["F7"][..], "First-person camera"),
                (&["F5"][..], "Back on foot"),
                (&["F6"][..], "Free the mouse cursor"),
                (&["[", "]"][..], "Mouse sensitivity down and up"),
                (&["Alt", "Enter"][..], "Fullscreen on and off"),
                (&["View", "Menu"][..], "Settings menu on a controller"),
            ] {
                ui.horizontal(|ui| {
                    ui.set_min_height(30.0);
                    let (slot, _) = ui.allocate_exact_size(vec2(150.0, 26.0), Sense::hover());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (i, key) in keys.iter().enumerate() {
                                if i > 0 {
                                    ui.label(RichText::new("+").size(12.0).color(FAINT));
                                }
                                keycap(ui, key);
                            }
                        });
                    });
                    ui.label(RichText::new(what).color(SOFT));
                });
            }
        });
    }

    pub(super) fn tools_page(&mut self, ui: &mut egui::Ui) {
        header(ui, "Tools", "Checks, fixes and logs for a report.");
        self.cjk.request(ui.ctx());
        let wake = self.wake.clone();
        let paths = self.paths.clone();
        let env = self.settings.environment(&self.paths);
        let exe = self.settings.game_exe();
        let busy = self.tool.is_busy();

        card(ui, Icon::Check, "Check", |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, Some(Icon::Folder), "Check folders", false, !busy)
                    .on_hover_text("larp.exe config")
                    .clicked()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("Check folders", wake.clone(), move || {
                        run::capture(&p.larp_exe, &["config".into()], &e, &p.root).1
                    });
                }
                if button(ui, Some(Icon::Chip), "Which console fits my card", false, !busy && exe.is_some())
                    .on_hover_text("larp.exe setup --dry-run")
                    .clicked()
                    && let Some(exe) = exe.clone()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("Console check", wake.clone(), move || {
                        run::capture(
                            &p.larp_exe,
                            &["setup".into(), exe.into_os_string(), "--dry-run".into()],
                            &e,
                            &p.root,
                        )
                        .1
                    });
                }
                if button(ui, Some(Icon::Clock), "Start-up times", false, !busy)
                    .on_hover_text("larp.exe startup-report: where the last start spent its time")
                    .clicked()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("Start-up times", wake.clone(), move || {
                        run::capture(&p.larp_exe, &["startup-report".into()], &e, &p.root).1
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
            });
        });

        let cache = self.cache_stats();
        card(ui, Icon::Disk, "Folders and cache", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, dir) in [
                    ("Logs", paths.logs()),
                    ("Cache", paths.cache()),
                    ("Saves and settings", paths.data()),
                    ("Mods", paths.root.join("mods")),
                    ("Larp folder", paths.root.clone()),
                ] {
                    if button(ui, Some(Icon::Folder), name, false, true)
                        .on_hover_text(dir.display().to_string())
                        .clicked()
                    {
                        let _ = std::fs::create_dir_all(&dir);
                        run::open(&dir);
                    }
                }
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
                &format!("{size}. Clearing it is the documented fix after a driver or larp update that keeps crashing."),
                |ui| {
                    if !self.confirm_clear
                        && button(ui, Some(Icon::Cross), "Clear cache...", false, !busy && !self.game.phase().busy())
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

        let data = crate::saves::data_dir(&env, &paths);
        card(ui, Icon::Disk, "Save backups", |ui| {
            setting(
                ui,
                "Back up saves before every start",
                &format!(
                    "Copies the game's saves into save-backups\\ beside them, newest {} kept. The game can't be told \
                     to save from outside yet, so this is what protects your progress from a mod or a crash.",
                    crate::saves::KEEP
                ),
                |ui| {
                    toggle(ui, &mut self.settings.backup_saves);
                },
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, Some(Icon::Disk), "Back up now", false, !busy)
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
                let titles = crate::saves::titles_with_saves(&data);
                let folder = titles
                    .first()
                    .map_or_else(|| data.clone(), |(_, s)| s.with_file_name("save-backups"));
                if button(ui, Some(Icon::Folder), "Open backups", false, true)
                    .on_hover_text(folder.display().to_string())
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&folder);
                    run::open(&folder);
                }
            });
            ui.label(
                RichText::new(
                    "To restore one: close the game, then copy a backup's files back into the saves folder beside it.",
                )
                .size(12.0)
                .color(WEAK),
            );
        });

        let nvidia = self.card.as_ref().is_some_and(|c| c.vendor == gpu::NVIDIA);
        card(ui, Icon::Shield, "Fixes (need Administrator)", |ui| {
            if nvidia {
                let mb = if self.card.as_ref().is_some_and(|c| c.vram_mb >= 11 * 1024) {
                    2048
                } else {
                    1024
                };
                setting(
                    ui,
                    "NVIDIA shader heap",
                    "Prevents 0x887A0005 device-lost crashes.",
                    |ui| {
                        if button(ui, Some(Icon::Shield), &format!("Set {mb} MiB"), false, !busy).clicked() {
                            let p = paths.clone();
                            let e = env.clone();
                            self.tool.spawn("NVIDIA shader heap", wake.clone(), move || {
                                let larp = p.larp_exe.to_string_lossy().into_owned();
                                let ran = elevated(&larp, &format!("nv-profile --mb {mb}"), &p.root);
                                let check = run::capture(&p.larp_exe, &["nv-profile".into()], &e, &p.root).1;
                                format!("{ran}\n\n{check}")
                            });
                        }
                    },
                );
                divider(ui);
            }
            let pipelines = paths.cache().join("pipelines");
            setting(
                ui,
                "Windows Defender exclusion",
                "The first start writes about 75,000 small files to cache\\pipelines; scanning each slows it down.",
                |ui| {
                    if button(ui, Some(Icon::Shield), "Exclude", false, !busy).clicked() {
                        let p = paths.clone();
                        self.tool.spawn("Defender exclusion", wake.clone(), move || {
                            let _ = std::fs::create_dir_all(&pipelines);
                            let path = pipelines.to_string_lossy().replace('\'', "''");
                            let ps = format!(
                                "-NoProfile -ExecutionPolicy Bypass -Command \"Add-MpPreference -ExclusionPath '{path}'\""
                            );
                            elevated("powershell.exe", &ps, &p.root)
                        });
                    }
                },
            );
        });

        card(ui, Icon::Globe, "Advanced", |ui| {
            setting(ui, "Language", "The game's text and the F10 menu.", |ui| {
                combo(ui, "language", &mut self.settings.language, config::LANGUAGES, COMBO_W);
            });
            divider(ui);
            ui.label(RichText::new("More variables for larp.exe").font(semibold(14.5)).color(TEXT));
            ui.label(
                RichText::new("One NAME=value a line; they win over the pages above. # starts a comment.")
                    .size(12.5)
                    .color(WEAK),
            );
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

        let (title, output) = self.tool.snapshot();
        if !title.is_empty() {
            let running = self.tool.is_busy();
            card_with(
                ui,
                Icon::Log,
                &title,
                |ui| {
                    if running {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        widgets::spinner(ui.painter(), r.center(), 7.0, ui.input(|i| i.time), ACCENT_2);
                        ui.ctx().request_repaint();
                    } else if button(ui, None, "Copy", false, true).clicked() {
                        ui.ctx().copy_text(output.clone());
                    }
                },
                |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(8, 9, 13))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .min_scrolled_height(260.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&output).font(mono(12.0)).color(SOFT))
                                            .selectable(true),
                                    );
                                });
                        });
                },
            );
        }
    }

    pub(super) fn about_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "About",
            "LarpCity V2: LarpCity, tuned for AMD Radeon, with this launcher and the GG Engine menu.",
        );
        card(ui, Icon::Spark, "What V2 adds", |ui| {
            for (icon, title, line) in [
                (
                    Icon::Chip,
                    "RX 9000 (RDNA 4) support",
                    "The larp-amd fixes for amdxc64 shader crashes, page faults after tile copies and the frame-rate collapse after respawn at 4K.",
                ),
                (
                    Icon::Display,
                    "Rendering fixes",
                    "No black textures after a texture is placed again, no NaN blotches in water, wave32 ballots counted whole on AMD's 64-lane waves, and more from the forks below.",
                ),
                (
                    Icon::Gauge,
                    "Over 60 fps",
                    "Caps of 90 to 240 and Uncapped drive larp's frame clock and offer high-refresh display modes.",
                ),
                (
                    Icon::Bolt,
                    "Faster starts",
                    "Input held only for the pipelines the first frames draw, kept world-load pipelines, merged DirectStorage reads, no shader compiled twice, and controls or frame-rate changes no longer re-check every shader.",
                ),
                (
                    Icon::Tools,
                    "GG Engine",
                    "An in-game menu (F11) with live graphics, camera, overlay and mod controls, and a mod API for native DLLs.",
                ),
                (
                    Icon::Play,
                    "This launcher",
                    "The card's console, FSR or DLSS, frame generation, controls and fixes in one window, with logs zipped when a run ends badly.",
                ),
            ] {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                    ui.painter().rect_filled(r, 10.0, ACCENT.gamma_multiply(0.12));
                    paint_icon(ui.painter(), icon, r.center(), 16.0, ACCENT);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(title).font(semibold(14.5)).color(TEXT));
                        ui.add(egui::Label::new(RichText::new(line).size(13.0).color(WEAK)).wrap());
                    });
                });
                ui.add_space(8.0);
            }
        });
        card(ui, Icon::Info, "Credits and license", |ui| {
            for (who, what, url) in [
                (
                    "LarpCity",
                    "the compatibility layer V2 is built on, and its contributors",
                    "https://github.com/larpcity/larp",
                ),
                ("larp-amd", "the RDNA 4 fixes", "https://github.com/iceboerg00/larp-amd"),
                (
                    "MiniXS",
                    "rendering and AMD fixes, and the Ready check and its downloads (MiniXS-Launcher)",
                    "https://github.com/Androtim/MiniXS",
                ),
                (
                    "Kerosene",
                    "the mod menu Get Kerosene installs (ACDevkit and contributors, MIT); GG Extras uses its addon API (by NaVAWU) and follows its teleport landing",
                    "https://github.com/ACDevkit/Kerosene",
                ),
                (
                    "ViceHook and NativeDB",
                    "the plugin host GG Extras runs in (MIT), and the native ids from ScriptHook VI's NativeDB (CC BY 4.0)",
                    "https://github.com/modpapi/scripthook-vi",
                ),
                (
                    "Mod-manager ideas",
                    "enable/disable, rescan, open-folder and trust notes adapted from VI-Launcher (MPL-2.0), AmericasLauncher (GPL-3.0), Ignition, VISE and Kerosene (MIT)",
                    "https://github.com/letilav0/VISE",
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(RichText::new(who).font(semibold(14.0)), url);
                    ui.label(RichText::new(format!("— {what}")).color(WEAK));
                });
            }
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "GPL-3.0-or-later. Not affiliated with or endorsed by the game's publisher, AMD or NVIDIA. You need your own copy of the game.",
                    )
                    .size(12.5)
                    .color(WEAK),
                )
                .wrap(),
            );
        });
        if let Some(e) = &self.save_error {
            bad_line(ui, e);
        }
    }
}

/// A page's title and what it is for.
fn header(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).font(bold(30.0)).color(TEXT));
    ui.add(egui::Label::new(RichText::new(sub).size(14.0).color(WEAK)).wrap());
    ui.add_space(18.0);
}

/// A red button for the one thing that deletes.
fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font: FontId = semibold(13.5);
    let w = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), TEXT).size().x + 32.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let hover = widgets::glide(ui.ctx(), response.id.with("hover"), if response.hovered() { 1.0 } else { 0.0 }, 0.12);
    let p = ui.painter();
    p.rect_filled(rect, 9.0, lerp_colour(BAD.gamma_multiply(0.85), BAD, hover));
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn is_var_name(k: &str) -> bool {
    !k.is_empty()
        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !k.starts_with(|c: char| c.is_ascii_digit())
}

/// A colour for a line of the game's output, by what it says.
fn line_colour(line: &str) -> Color32 {
    let l = line.to_ascii_lowercase();
    if l.contains("error") || l.contains("panic") || l.contains("fatal") {
        BAD
    } else if l.contains("warn") {
        WARN
    } else {
        SOFT
    }
}

#[allow(dead_code)]
fn unused(_: Arc<()>) {}
