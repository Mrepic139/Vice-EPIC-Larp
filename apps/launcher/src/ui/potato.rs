//! The Potato mode card on the Graphics page (`crate::potato`): at its top,
//! or in Glass at its foot for a card it is not made for (`on_top`).
//! Off by default. The switch's first click only shows what would change;
//! "Apply potato mode" (a second click, elsewhere on the card, so a
//! double-click cannot apply it) turns it on. Turning it off is one click
//! and puts the player's own values back.

use eframe::egui::{self, RichText};

use super::theme::*;
use super::widgets::{Icon, button, callout, card, ok_line, setting, toggle};
use super::App;
use crate::potato;

/// What a click on the card asks for, done once it is drawn.
enum Act {
    Ask,
    Apply,
    Cancel,
    Off,
}

/// Whether the card goes at the top of the Graphics page: always in
/// Classic; in Glass where the card suits it or is not known, and at the
/// foot of the page otherwise, out of the way of a card it is not made
/// for. By the card alone, so the switch never moves under a click.
fn on_top(glass: bool, vram_mb: u64) -> bool {
    !glass || vram_mb == 0 || potato::suits(vram_mb)
}

impl App {
    pub(super) fn potato_on_top(&self) -> bool {
        on_top(super::glass::on(), self.card.as_ref().map_or(0, |c| c.vram_mb))
    }

    pub(super) fn potato_card(&mut self, ui: &mut egui::Ui) {
        let vram = self.card.as_ref().map_or(0, |c| c.vram_mb);
        let suits = potato::suits(vram);
        let asked = self.potato_confirm.asked();
        let on = self.settings.potato;
        let legacy_gpu = self.card_check.option_helps();
        let old_card = self.settings.old_card;
        let changes = potato::changes_with_legacy(&self.settings, legacy_gpu);
        let mut act = None;
        super::glass::play::land(ui, "Potato mode");
        card(ui, Icon::Gauge, "Potato mode", |ui| {
            let about = if legacy_gpu {
                "Your card needs the legacy graphics path. Review the changes, then Apply: this \
                 preset also enables Old graphics card compatibility. The fallback can be slower, \
                 with darker lighting or flickering see-through clothes, and may still crash."
                    .to_owned()
            } else if suits {
                format!(
                    "Made for a card like yours ({:.0} GB of its own memory) and a processor with \
                     few cores: smooth over sharp. Off unless you turn it on.",
                    vram as f64 / 1024.0
                )
            } else {
                "For a card with 4 GB of its own memory and a processor with few cores: smooth \
                 over sharp. Off unless you turn it on."
                    .to_owned()
            };
            setting(ui, "Potato mode", &about, |ui| {
                let mut shown = on;
                if toggle(ui, &mut shown).clicked() {
                    act = Some(match (on, asked) {
                        (true, _) => Act::Off,
                        (false, true) => Act::Cancel,
                        (false, false) => Act::Ask,
                    });
                }
            });
            if asked && !on {
                ui.add_space(6.0);
                callout(
                    ui,
                    Icon::Warn,
                    WARN,
                    "Not on yet. Apply potato mode is the second click. Your own values are kept \
                     and come back when you turn it off.",
                );
                egui::Grid::new("potato_changes")
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for c in &changes {
                            ui.label(RichText::new(c.name).size(12.5).color(SOFT));
                            ui.label(RichText::new(&c.from).size(12.5).color(WEAK));
                            ui.label(RichText::new(format!("→  {}", c.to)).size(12.5).color(TEXT));
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, None, "Apply potato mode", true, true).clicked() {
                        act = Some(Act::Apply);
                    }
                    if button(ui, None, "Cancel", false, true).clicked() {
                        act = Some(Act::Cancel);
                    }
                });
            } else if on {
                ui.add_space(4.0);
                ok_line(
                    ui,
                    "On: output 1664 x 936 or lower, FSR at Performance, a 30 fps cap evenly paced, \
                     no frame generation, textures 2 levels down, compilers sized to your PC.",
                );
                if legacy_gpu && !old_card {
                    callout(
                        ui,
                        Icon::Warn,
                        WARN,
                        "Old graphics card compatibility is still off. Turn it on in Start-up before Play; \
                         when Potato mode is active, it is included in the restore backup.",
                    );
                }
                ui.label(
                    RichText::new(
                        "Lighter still, in game: F10, Upscaling, Potato preset lowers the game's own \
                         shadows, reflections, fog, grass and object detail (never raises one), and \
                         Restore previous puts them back. Turning this switch off puts your launcher \
                         values back (one you changed since stays); if you turned on Ultra+ in F10, \
                         restore it there too.",
                    )
                    .size(12.0)
                    .color(WEAK),
                );
            }
        });
        let ctx = ui.ctx().clone();
        match act {
            Some(Act::Ask) => self.potato_confirm.click(),
            Some(Act::Cancel) => self.potato_confirm.cancel(),
            Some(Act::Apply) => {
                if self.potato_confirm.confirm() {
                    let n = changes.len();
                    potato::apply_with_legacy(&mut self.settings, legacy_gpu);
                    self.toast(
                        &ctx,
                        Icon::Check,
                        GOOD,
                        format!("Potato mode on: {n} changes, from the next start"),
                    );
                }
            }
            Some(Act::Off) => {
                self.potato_confirm.cancel();
                let n = potato::undo(&mut self.settings);
                self.toast(
                    &ctx,
                    Icon::Check,
                    GOOD,
                    format!("Potato mode off: {n} of your settings put back"),
                );
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::on_top;

    #[test]
    fn potato_mode_steps_down_the_page_only_for_a_card_it_is_not_made_for() {
        // Classic keeps its place.
        assert!(on_top(false, 16 * 1024));
        // Glass: a 4 GB card, or a card not known yet, keeps it on top.
        assert!(on_top(true, 4 * 1024));
        assert!(on_top(true, 0));
        // A 16 GB card has it at the foot of the page.
        assert!(!on_top(true, 16 * 1024));
    }
}
