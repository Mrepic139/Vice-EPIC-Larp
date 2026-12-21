//! The mod profiles row at the top of the Mods card (`crate::profiles`).

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{Icon, button};
use crate::profiles::{self, Profile};

/// What the picker shows when no profile matches the setup now.
const OWN_SETUP: &str = "Your own setup";

/// The profiles row's state: the name being typed for "Save as".
#[derive(Default)]
pub(super) struct ProfilesView {
    naming: Option<String>,
}

impl App {
    pub(super) fn profiles_row(&mut self, ui: &mut egui::Ui) {
        if !self.mods_scanned {
            self.refresh_mods();
        }
        let busy = self.game.phase().busy() || self.tool.is_busy();
        let all = self.profiles.all();
        let now = all.iter().find(|p| profiles::matches(p, &self.mods, &self.settings)).cloned();
        let mut apply: Option<Profile> = None;
        let mut remove: Option<String> = None;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Profile").font(semibold(14.0)).color(TEXT));
            ui.add_space(6.0);
            let words = match &now {
                Some(p) => format!("Now: {}", p.name),
                None => format!("Now: {}", OWN_SETUP.to_lowercase()),
            };
            ui.label(RichText::new(words).size(12.5).color(WEAK));
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for p in &all {
                let current = now.as_ref().is_some_and(|n| n.name == p.name);
                // The one in use is the lit one; clicking it again does nothing.
                let r = button(ui, None, &p.name, current, !busy);
                let about = if p.about.is_empty() { "Your profile: the mods and settings it was saved with." } else { &p.about };
                let r = r.on_hover_text(about).on_disabled_hover_text("Close the game first");
                if r.clicked() && !current {
                    apply = Some(p.clone());
                }
                if !p.builtin && r.secondary_clicked() {
                    remove = Some(p.name.clone());
                }
            }
            match &mut self.profiles_view.naming {
                None => {
                    if button(ui, Some(Icon::Spark), "Save as profile", false, !busy)
                        .on_hover_text("Keep the mods on now and these settings as a profile of your own")
                        .clicked()
                    {
                        self.profiles_view.naming = Some(String::new());
                    }
                }
                Some(name) => {
                    let field = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text("Name")
                            .desired_width(140.0)
                            .char_limit(32),
                    );
                    let trimmed = name.trim().to_owned();
                    let taken = profiles::builtins().iter().any(|b| b.name.eq_ignore_ascii_case(&trimmed));
                    let ok = !trimmed.is_empty() && !taken && !trimmed.contains(['[', ']', '=']);
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (button(ui, None, "Save", true, ok).clicked() || (enter && ok)) && ok {
                        let p = profiles::capture(&trimmed, &self.mods, &self.settings);
                        self.profiles.keep(p);
                        self.profiles.active = trimmed;
                        self.profiles_view.naming = None;
                        self.save_profiles(ui.ctx());
                    } else if button(ui, None, "Cancel", false, true).clicked() {
                        self.profiles_view.naming = None;
                    }
                }
            }
        });
        if let Some(p) = now.as_ref().filter(|p| !p.about.is_empty()) {
            ui.label(RichText::new(&p.about).size(12.0).color(FAINT));
        }
        if all.iter().any(|p| !p.builtin) {
            ui.label(RichText::new("Right-click a profile of your own to remove it.").size(11.5).color(FAINT));
        }

        if let Some(name) = remove {
            self.profiles.remove(&name);
            self.save_profiles(ui.ctx());
        }
        if let Some(p) = apply {
            self.apply_profile(ui.ctx(), &p);
        }
    }

    /// The profile in use as one drop-down (Glass Mods page): picking
    /// another puts its mods and settings in place; its last line starts
    /// keeping the setup now as a profile of your own.
    pub(super) fn profile_picker(&mut self, ui: &mut egui::Ui) {
        if !self.mods_scanned {
            self.refresh_mods();
        }
        let busy = self.game.phase().busy() || self.tool.is_busy();
        let all = self.profiles.all();
        let now = all.iter().find(|p| profiles::matches(p, &self.mods, &self.settings)).map(|p| p.name.clone());
        let mut pick: Option<Profile> = None;
        let mut keep = false;
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("mod-profile")
                .width(170.0)
                .selected_text(now.clone().unwrap_or_else(|| OWN_SETUP.to_owned()))
                .show_ui(ui, |ui| {
                    for p in &all {
                        let current = now.as_deref() == Some(p.name.as_str());
                        let about = if p.about.is_empty() { "Your profile: the mods and settings it was saved with." } else { &p.about };
                        if ui.selectable_label(current, &p.name).on_hover_text(about).clicked() && !current {
                            pick = Some(p.clone());
                        }
                    }
                    ui.separator();
                    if ui.selectable_label(false, "Keep this setup as a profile…").clicked() {
                        keep = true;
                    }
                })
        })
        .response
        .on_disabled_hover_text("Close the game first");
        if keep {
            self.profiles_view.naming = Some(String::new());
        }
        if let Some(p) = pick {
            self.apply_profile(ui.ctx(), &p);
        }
    }

    /// Whether a profile's name is being typed (its row then stays in sight).
    pub(super) fn profile_naming(&self) -> bool {
        self.profiles_view.naming.is_some()
    }

    /// Puts profile `p`'s mods and settings in place, and says how it went.
    fn apply_profile(&mut self, ctx: &egui::Context, p: &Profile) {
        if self.mods_held(ctx) {
            return;
        }
        // Read the folders again: a mod may have been added since.
        self.refresh_mods();
        let done = profiles::apply(p, &self.mods, &mut self.settings, &mut self.profiles);
        self.refresh_mods();
        self.save_profiles(ctx);
        let colour = if done.failed.is_empty() { GOOD } else { ACCENT };
        self.toast(ctx, Icon::Spark, colour, done.describe(&p.name));
    }

    fn save_profiles(&mut self, ctx: &egui::Context) {
        if let Some(why) = &self.profiles_unreadable {
            let text = format!("{why} at start, so it is not written over: close ViceLarp and start it again");
            self.toast(ctx, Icon::Spark, BAD, text);
            return;
        }
        if let Err(e) = self.profiles.save(&self.paths.root) {
            self.toast(ctx, Icon::Spark, BAD, format!("{} could not be saved: {e}", profiles::FILE));
        }
    }
}
