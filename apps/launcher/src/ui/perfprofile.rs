//! The Profile section at the top of the Graphics page (`crate::perfprofile`)
//! and auto-tune's card in it (`crate::autotune`): a drop-down of the eight
//! profiles with the one that suits this PC marked, the picked one's line,
//! what a pick changed with its Undo, and "Detected: ... → Recommended: ...".
//!
//! Potato is picked through Potato mode's own two clicks (its card, just
//! below): picking it here asks, as its switch does.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::theme::*;
use super::widgets::{self, Icon, NoticeTone, button, card_with, setting};
use super::App;
use crate::autotune::{self, Offer};
use crate::gpu::Card;
use crate::perfprofile::{self, ALL, Applied, Machine, Profile};

/// A detection the "Detect again" button asked for: the card and the
/// display's rate, read on a thread of their own.
type Detected = (Option<Card>, Option<u32>, bool);

/// The section's state.
#[derive(Default)]
pub struct TuneView {
    /// Wine, read once.
    wine: std::cell::OnceCell<bool>,
    /// The latest pick, for its list of changes and its Undo.
    last: Option<Applied>,
    /// "Detect again": its result once read, and the detection under way.
    again: Option<Detected>,
    detecting: Option<Arc<Mutex<Option<Detected>>>>,
    /// The suggestion was asked for by Detect again (shown even where it
    /// was answered before).
    asked: bool,
}

impl App {
    /// The PC as the profiles see it, and the card's name.
    pub(super) fn tune_machine(&self) -> (Machine, Option<String>) {
        let wine = *self.tune.wine.get_or_init(autotune::on_wine);
        // The output fitted to the screen only where the launcher has not
        // picked Series S (`crate::fitscreen`).
        let display = self.display.filter(|_| self.settings.console != "series-s");
        match &self.tune.again {
            Some((card, hz, wine)) => (
                Machine::of(card.as_ref(), *hz, *wine).on_display(display),
                card.as_ref().map(|c| c.name.clone()),
            ),
            None => (
                Machine::of(self.card.as_ref(), self.refresh_hz, wine).on_display(display),
                self.card.as_ref().map(|c| c.name.clone()),
            ),
        }
    }

    /// A first start whose graphics were never picked: the profile that
    /// suits this PC, to offer (none: nothing to offer, or answered for
    /// this PC). Nothing is applied here.
    pub(super) fn tune_first_offer(&self) -> Option<Profile> {
        let (m, name) = self.tune_machine();
        let recommended = autotune::recommend(&m);
        let current = perfprofile::current(&self.settings, &m);
        let print = autotune::fingerprint(&m, name.as_deref());
        match autotune::offer(self.card.is_some(), true, false, &self.settings.autotune_seen, &print, current, recommended) {
            Offer::Suggest(p) => Some(p),
            Offer::Quiet => None,
        }
    }

    /// The first start's offer answered: Apply picks `p` as the Profile
    /// section does (with its Undo there); either answer is kept for this
    /// PC, so the Graphics page does not ask again.
    pub(super) fn tune_first_answer(&mut self, ctx: &egui::Context, apply: Option<Profile>) {
        let (m, name) = self.tune_machine();
        self.settings.autotune_seen = autotune::fingerprint(&m, name.as_deref());
        if let Some(p) = apply {
            self.pick_profile(ctx, p, &m);
        }
    }

    /// The Profile section, at the top of the Graphics page.
    pub(super) fn profile_bar(&mut self, ui: &mut egui::Ui) {
        self.poll_tune_detect(ui.ctx());
        let (m, name) = self.tune_machine();
        let recommended = autotune::recommend(&m);
        let current = perfprofile::current(&self.settings, &m);
        let print = autotune::fingerprint(&m, name.as_deref());
        let offer = autotune::offer(
            self.card.is_some() || self.tune.again.is_some(),
            false,
            self.tune.asked,
            &self.settings.autotune_seen,
            &print,
            current,
            recommended,
        );
        let detecting = self.tune.detecting.is_some();
        let mut pick: Option<Profile> = None;
        let mut not_now = false;
        let mut detect = false;
        let mut undo = false;
        let mut keep = false;
        let header = |ui: &mut egui::Ui| {
            if button(ui, None, if detecting { "Detecting…" } else { "Detect again" }, false, !detecting)
                .on_hover_text("Reads your card, its memory, your display's rate and Wine again, and says which profile suits them")
                .clicked()
            {
                detect = true;
            }
        };
        let suggest = |ui: &mut egui::Ui, pick: &mut Option<Profile>, not_now: &mut bool| {
            if let Offer::Suggest(p) = offer {
                let about = crate::perfprofile::about_on(p, &m);
                let body = match (m.wine, m.rdna4()) {
                    (true, true) => format!("{about} Running under Wine/Proton: FSR 4 is left as it is there."),
                    (true, false) => format!("{about} Running under Wine/Proton."),
                    _ => about.into_owned(),
                };
                let clicked = if super::glass::on() {
                    // Glass: a card of its own over the list, lit in Tide.
                    super::glass::rows::feature_card(
                        ui,
                        Icon::Gauge,
                        &format!("Recommended: {}", p.name()),
                        &format!("Detected: {}", autotune::detected(&m, name.as_deref())),
                        &body,
                        &["Apply", "Not now"],
                    )
                } else {
                    widgets::notice(
                        ui,
                        "autotune",
                        NoticeTone::Neutral,
                        &autotune::summary(&m, name.as_deref()),
                        &body,
                        &["Apply", "Not now"],
                    )
                };
                match clicked {
                    Some(0) => *pick = Some(p),
                    Some(_) => *not_now = true,
                    None => {}
                }
                ui.add_space(4.0);
            }
        };
        let glass = super::glass::on();
        let body = |ui: &mut egui::Ui, pick: &mut Option<Profile>, not_now: &mut bool, undo: &mut bool, keep: &mut bool| {
            if !glass {
                suggest(ui, pick, not_now);
            }
            let line = crate::perfprofile::about_on(current, &m);
            let about = if current == recommended { format!("{line} Recommended for this PC.") } else { line.into_owned() };
            setting(ui, "Performance profile", &about, |ui| {
                if let Some(p) = profile_combo(ui, current, recommended, &m) {
                    *pick = Some(p);
                }
            });
            if let Some(a) = &self.tune.last {
                let changes = a.changes();
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!("{} changed, from the next start:", a.profile.name()))
                        .size(12.5)
                        .color(SOFT),
                );
                egui::Grid::new("profile_changes").num_columns(3).spacing([16.0, 3.0]).show(ui, |ui| {
                    for c in &changes {
                        ui.label(RichText::new(c.name).size(12.5).color(SOFT));
                        ui.label(RichText::new(&c.from).size(12.5).color(WEAK));
                        ui.label(RichText::new(format!("→  {}", c.to)).size(12.5).color(TEXT));
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if button(ui, None, "Undo", false, true).clicked() {
                        *undo = true;
                    }
                    if button(ui, None, "Keep", false, true).clicked() {
                        *keep = true;
                    }
                });
            }
        };
        if glass {
            // Glass: the suggestion is a card of its own between the
            // section's head and its list.
            use super::glass::widgets as gw;
            super::glass::play::land(ui, "Profile");
            super::anim::entering(ui, |ui, _| {
                gw::section_head(ui, "Profile", gw::subtitle("Profile"), header);
                suggest(ui, &mut pick, &mut not_now);
                gw::group(ui, |ui| body(ui, &mut pick, &mut not_now, &mut undo, &mut keep));
            });
            ui.add_space(gw::SECTION_GAP);
        } else {
            card_with(ui, Icon::Gauge, "Profile", header, |ui| body(ui, &mut pick, &mut not_now, &mut undo, &mut keep));
        }

        let ctx = ui.ctx().clone();
        if detect {
            self.tune_detect_again(&ctx);
        }
        if not_now {
            self.settings.autotune_seen = print.clone();
            self.tune.asked = false;
        }
        if keep {
            self.tune.last = None;
        }
        if undo && let Some(a) = self.tune.last.take() {
            let n = perfprofile::undo(&mut self.settings, &a);
            self.toast(&ctx, Icon::Check, GOOD, format!("{} undone: {n} settings put back", a.profile.name()));
        }
        if let Some(p) = pick {
            if offer != Offer::Quiet {
                self.settings.autotune_seen = print;
                self.tune.asked = false;
            }
            self.pick_profile(&ctx, p, &m);
        }
    }

    fn pick_profile(&mut self, ctx: &egui::Context, p: Profile, m: &Machine) {
        match p {
            Profile::Custom => {}
            // Potato mode's own two clicks: its card below shows what changes.
            Profile::Potato if !self.settings.potato => {
                self.tune.last = None;
                self.potato_confirm.click();
                // Glass may have the card at the foot of the page: it comes into view.
                if super::glass::on() {
                    super::glass::play::jump_to(ctx, "Potato mode");
                }
                self.toast(ctx, Icon::Gauge, ACCENT, "Potato mode: see what changes below, then Apply potato mode");
            }
            _ => match perfprofile::apply(&mut self.settings, p, m) {
                Some(a) if !a.changes().is_empty() => {
                    let n = a.changes().len();
                    self.toast(ctx, Icon::Check, GOOD, format!("{}: {n} settings changed", p.name()));
                    self.tune.last = Some(a);
                }
                _ => {
                    self.toast(ctx, Icon::Check, GOOD, format!("{} is already set", p.name()));
                }
            },
        }
    }

    /// "Detect again": the card and the display read on a thread of their
    /// own; the result is picked up by [`Self::poll_tune_detect`].
    fn tune_detect_again(&mut self, ctx: &egui::Context) {
        if self.tune.detecting.is_some() {
            return;
        }
        let slot: Arc<Mutex<Option<Detected>>> = Arc::default();
        let (out, ctx2) = (Arc::clone(&slot), ctx.clone());
        let spawned = std::thread::Builder::new().name("detect-again".into()).spawn(move || {
            let (card, hz) = crate::gpu::detect();
            let wine = autotune::on_wine();
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some((card, hz, wine));
            ctx2.request_repaint();
        });
        if spawned.is_ok() {
            self.tune.detecting = Some(slot);
        }
    }

    fn poll_tune_detect(&mut self, ctx: &egui::Context) {
        let Some(slot) = &self.tune.detecting else { return };
        let Some(found) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.tune.detecting = None;
        self.tune.again = Some(found);
        self.tune.asked = true;
        ctx.request_repaint();
    }
}

/// The profiles' drop-down: the one in force shown, the one that suits this
/// PC marked. Gives the profile picked.
fn profile_combo(ui: &mut egui::Ui, current: Profile, recommended: Profile, m: &Machine) -> Option<Profile> {
    let mut picked = None;
    let open = egui::Id::unique("perf_profile_open");
    let words = |p: Profile| {
        if p == recommended { format!("{}  ·  recommended", p.name()) } else { p.name().to_owned() }
    };
    let inner = egui::ComboBox::from_id_salt("perf_profile")
        .width(270.0)
        .height(360.0)
        .selected_text(RichText::new(words(current)).color(TEXT))
        .icon(widgets::chevron_icon(open))
        .show_ui(ui, |ui| {
            for (i, p) in ALL.into_iter().enumerate() {
                let t = widgets::unfold(ui, open, i);
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    let r = ui.selectable_label(p == current, words(p)).on_hover_text(crate::perfprofile::about_on(p, m));
                    if r.clicked() && p != current {
                        picked = Some(p);
                    }
                });
            }
        });
    if inner.inner.is_none() {
        widgets::folded(ui, open);
    }
    widgets::field_light(ui, &inner.response);
    widgets::focus_ring(ui, &inner.response, inner.response.rect, 3.0);
    picked
}
