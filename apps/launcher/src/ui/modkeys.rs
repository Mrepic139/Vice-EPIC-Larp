//! The Mods page's Mod keys card (Glass): each key a mod that is on asks
//! for in its own settings file (`crate::modkeys`), what else uses that
//! key, and one click to move a clashing key to a free one. Classic has no
//! card; the Ready check before Play names the same clashes in both looks.

use eframe::egui;

use super::App;
use super::glass::{rows, tokens::*, widgets as gw};
use super::theme::{BAD, GOOD, WARN};
use super::widgets::Icon;
use crate::modkeys::{self, Look};

#[derive(Default)]
pub(super) struct ModKeysView {
    /// What was read, and the mods that were on then (read again when
    /// they change, after a move, or on Look again).
    look: Option<(Vec<String>, Look)>,
}

impl App {
    /// The mods' keys, read again when the mods on are not the ones they
    /// were read for.
    fn modkeys_look(&mut self) -> Option<&Look> {
        let on: Vec<String> = self.mods.iter().filter(|m| m.enabled).map(|m| m.display.clone()).collect();
        if self.modkeys.look.as_ref().is_none_or(|(was, _)| *was != on) {
            let menu = crate::textstyle::menu_file(&self.settings, &self.paths);
            let look = modkeys::look(&self.mods, &self.paths.root, menu.as_deref());
            self.modkeys.look = Some((on, look));
        }
        self.modkeys.look.as_ref().map(|(_, l)| l)
    }

    /// The card: shown with mods on and at least one of them on.
    pub(super) fn modkeys_card(&mut self, ui: &mut egui::Ui) {
        if !super::glass::on() || !self.settings.mod_menu || !self.mods.iter().any(|m| m.enabled) {
            return;
        }
        let busy = self.game.phase().busy();
        let Some(look) = self.modkeys_look().cloned() else { return };
        let mut again = false;
        let mut move_to: Option<(usize, u8)> = None;
        let clashing = look.clashing();
        gw::card_with(
            ui,
            "Mod keys",
            |ui| {
                if gw::button(ui, None, "Look again", false, true, false, 0.0)
                    .on_hover_text("Reads the mods' settings files again, after you change one yourself")
                    .clicked()
                {
                    again = true;
                }
                if clashing > 0 {
                    let words = if clashing == 1 { "1 clash".to_owned() } else { format!("{clashing} clashes") };
                    gw::chip(ui, &words, ALERT, true);
                }
            },
            |ui| {
                if look.keys.is_empty() {
                    rows::empty_state(
                        ui,
                        Icon::Keyboard,
                        "None of your mods asks for a key in a settings file",
                        "Keys a mod keeps in its code, not in an .ini beside it, are not listed here.",
                        None,
                    );
                    return;
                }
                // Clashes first, the one to move first at the top.
                let order = modkeys::order(&look.keys, &look.clashes);
                for (n, &i) in order.iter().enumerate() {
                    if n > 0 {
                        rows::hairline(ui, rows::inset(ui.ctx()));
                    }
                    let k = &look.keys[i];
                    let with = &look.clashes[i];
                    let title = format!("{}: {}", k.mod_label(), k.setting);
                    let detail = match with.len() {
                        0 => "No clash".to_owned(),
                        1 => format!("Also {}", with[0]),
                        more => format!("Also {}, and {} more", with[0], more - 1),
                    };
                    let free = (!with.is_empty()).then(|| modkeys::free_key(k, &look.keys, &look.taken)).flatten();
                    let (icon, tint) = if with.is_empty() { (Icon::Check, SIGNAL) } else { (Icon::Warn, ALERT) };
                    let row = rows::list_row(ui, ("modkey", i), icon, tint, &title, &detail, false, |ui| {
                        if let Some(to) = free {
                            let first = order.first() == Some(&i);
                            if gw::button(ui, None, &format!("Move to {}", modkeys::cap(to)), first, !busy, false, 0.0)
                                .on_hover_text(format!(
                                    "Writes {} in {} for this one setting. The file as it was is kept beside it ({}).",
                                    modkeys::value_text(k.form, to).unwrap_or_default(),
                                    k.file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                                    modkeys::BACKUP_SUFFIX,
                                ))
                                .clicked()
                            {
                                move_to = Some((i, to));
                            }
                        }
                        gw::keycap(ui, &k.cap());
                    });
                    if with.len() > 1 {
                        row.on_hover_text(format!("{} is also: {}", k.cap(), with.join("; ")));
                    }
                }
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Read from each mod's own .ini. Move writes that one value in the same form; \
                             the mod takes it at the next start.",
                        )
                        .font(body(CAPTION))
                        .color(TEXT_3),
                    )
                    .wrap(),
                );
            },
        );
        if again {
            self.refresh_mods();
            self.modkeys.look = None;
        }
        if let Some((i, to)) = move_to {
            let ctx = ui.ctx().clone();
            self.modkeys_move(&ctx, &look, i, to);
        }
    }

    fn modkeys_move(&mut self, ctx: &egui::Context, look: &Look, i: usize, to: u8) {
        let Some(k) = look.keys.get(i) else { return };
        if self.game.phase().busy() {
            self.toast(ctx, Icon::Clock, WARN, "Close the game first: a mod reads its keys when the game starts");
            return;
        }
        if self.mods_held(ctx) {
            return;
        }
        let result = if cfg!(feature = "preview") { Ok(String::new()) } else { modkeys::move_key(k, to) };
        match result {
            Ok(_) => self.toast(ctx, Icon::Check, GOOD, format!("{}'s {} is on {} now", k.mod_label(), k.setting, modkeys::cap(to))),
            Err(e) => self.toast(ctx, Icon::Warn, BAD, e),
        }
        self.modkeys.look = None;
    }
}
