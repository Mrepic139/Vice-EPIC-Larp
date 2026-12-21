//! Glass's Graphics page: the last change can be undone from a note above
//! the Play bar ("Frame-rate cap changed  Undo", Ctrl+Z while it shows).
//! Classic stays as it was.
//!
//! A change is read as the keys of `launcher.ini` it changed (the file
//! round-trips every setting), so an undo puts back those keys only:
//! whatever else changed meanwhile stays.

use eframe::egui::{self, Align2, Event, Id, Key, Modifiers, RichText, vec2};

use super::widgets::Icon;
use super::{App, glass};
use crate::config::Settings;

/// How long the note shows (a pointer on it holds it).
const LIFE: f64 = 6.0;

/// The keys whose own note this is not: the profile's chooser has its own
/// Undo.
const OWN_UNDO: [&str; 1] = ["perf_profile"];

/// The last change, to undo.
#[derive(Clone, Debug, PartialEq)]
pub struct Last {
    /// What the note says.
    pub what: String,
    /// The keys it changed and their lines before it (a key with no line
    /// before had none).
    pub keys: Vec<String>,
    pub before: Vec<(String, String)>,
    /// When it was made, and since when a pointer holds the note.
    pub at: f64,
}

/// The `key=value` lines `launcher.ini` would hold for `s`.
pub fn lines(s: &Settings) -> Vec<(String, String)> {
    s.to_ini()
        .lines()
        .filter(|l| !l.starts_with(['#', ';', '[']))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_owned(), v.to_owned())))
        .collect()
}

fn values<'a>(lines: &'a [(String, String)], key: &str) -> Vec<&'a str> {
    lines.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect()
}

/// The keys whose lines differ between `before` and `after`, in the file's
/// order.
pub fn changed_keys(before: &[(String, String)], after: &[(String, String)]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (k, _) in before.iter().chain(after) {
        if !keys.contains(k) && values(before, k) != values(after, k) {
            keys.push(k.clone());
        }
    }
    keys
}

/// `current` with the lines of `keys` as they are in `from`: the rest as
/// it is.
pub fn put_back(current: &Settings, from: &[(String, String)], keys: &[String]) -> Settings {
    let mut text = String::from("[launcher]\n");
    for (k, v) in lines(current).iter().filter(|(k, _)| !keys.contains(k)).chain(from.iter().filter(|(k, _)| keys.contains(k))) {
        text.push_str(&format!("{k}={v}\n"));
    }
    let mut back = Settings::parse(&text);
    // What the file does not hold stays as it is now.
    back.unknown.clone_from(&current.unknown);
    back
}

/// The note's words for a change of `keys`: by the row last touched, else
/// plainly.
pub fn change_words(touched: Option<&str>, keys: &[String]) -> String {
    match touched {
        Some(t) if !t.is_empty() => format!("{t} changed"),
        _ if keys.len() == 1 => "A graphics setting changed".to_owned(),
        _ => "Graphics settings changed".to_owned(),
    }
}

fn snapshot_id() -> Id {
    Id::unique("qol-graphics-before")
}
fn touched_id() -> Id {
    Id::unique("qol-touched-row")
}

/// Called by every option row after it is drawn, from `top`: the row the
/// pointer or the keyboard acted on, for the note's words.
pub fn touched_row(ui: &egui::Ui, title: &str, top: f32) {
    if !glass::on() {
        return;
    }
    let rect = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), top), egui::pos2(ui.max_rect().right(), ui.cursor().min.y));
    let ctx = ui.ctx();
    let pointer = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)));
    let keyed = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. })))
        && ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).is_some_and(|r| rect.contains(r.rect.center()));
    if pointer || keyed {
        let title = title.to_owned();
        ctx.data_mut(|d| d.insert_temp(touched_id(), title));
    }
}

impl App {
    /// At the top of the Graphics page (Glass): the settings as they are.
    pub(super) fn undo_begin(&mut self, ui: &egui::Ui) {
        if !glass::on() {
            return;
        }
        let before = self.settings.clone();
        ui.ctx().data_mut(|d| d.insert_temp(snapshot_id(), std::sync::Arc::new(before)));
    }

    /// At the foot of the Graphics page: a change made on it becomes the
    /// note's to undo.
    pub(super) fn undo_end(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx().clone();
        let before = ctx.data_mut(|d| d.remove_temp::<std::sync::Arc<Settings>>(snapshot_id()));
        let Some(before) = before else { return };
        let now = ctx.input(|i| i.time);
        // A change by the player only (a click, a key), not one a page made
        // by itself as it drew.
        let acted = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::PointerButton { .. } | Event::Key { .. } | Event::Text(_))));
        if !acted || *before == self.settings {
            return;
        }
        let (old, new) = (lines(&before), lines(&self.settings));
        let keys = changed_keys(&old, &new);
        if keys.is_empty() || keys.iter().any(|k| OWN_UNDO.contains(&k.as_str())) {
            return;
        }
        let touched = ctx.data(|d| d.get_temp::<String>(touched_id()));
        // More of the same change (a slider, a field typed in): the note
        // keeps what was there before the first of it.
        match &mut self.qol.undo {
            Some(last) if last.keys == keys && now - last.at < LIFE => last.at = now,
            _ => self.qol.undo = Some(Last { what: change_words(touched.as_deref(), &keys), keys, before: old, at: now }),
        }
        ctx.request_repaint();
    }

    /// The note with Undo, above the Play bar, while it lasts (Glass).
    pub(super) fn undo_frame(&mut self, ctx: &egui::Context) {
        let Some(last) = self.qol.undo.clone() else { return };
        if !glass::on() {
            self.qol.undo = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let text_focused = ctx.text_edit_focused();
        let mut undo = !text_focused && !super::qol::sheet_up(ctx) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z));
        use glass::tokens::*;
        let screen = ctx.content_rect();
        let at = egui::pos2(screen.center().x + SIDEBAR_W / 2.0, screen.bottom() - PLAY_BAR_H - 16.0);
        let area = egui::Area::new(Id::unique("qol-undo-note")).order(egui::Order::Foreground).pivot(Align2::CENTER_BOTTOM).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(0x22, 0x1D, 0x36))
                .stroke(egui::Stroke::new(1.0, white(12)))
                .corner_radius(R_CONTROL + 2.0)
                .inner_margin(egui::Margin { left: 14, right: 8, top: 6, bottom: 6 })
                .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(120) })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        super::widgets::paint_icon(ui.painter(), Icon::Check, ui.cursor().min + vec2(7.0, 14.0), 14.0, SIGNAL);
                        ui.add_space(20.0);
                        ui.label(RichText::new(&last.what).font(body(FOOTNOTE + 1.0)).color(TEXT));
                        undo |= super::widgets::button(ui, None, "Undo", false, true).on_hover_text("Ctrl+Z").clicked();
                    });
                })
        });
        let held = area.response.contains_pointer();
        if undo {
            self.settings = put_back(&self.settings, &last.before, &last.keys);
            self.qol.undo = None;
            self.toast(ctx, Icon::Check, super::theme::GOOD, "Undone");
            return;
        }
        if held {
            if let Some(l) = &mut self.qol.undo {
                l.at = now;
            }
            return;
        }
        let left = LIFE - (now - last.at);
        if left <= 0.0 {
            self.qol.undo = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(f: impl FnOnce(&mut Settings)) -> Settings {
        let mut s = Settings::default();
        f(&mut s);
        s
    }

    #[test]
    fn a_change_is_the_keys_it_changed_and_undo_puts_back_those_only() {
        let before = with(|s| s.frame_rate = "60".into());
        let after = with(|s| s.frame_rate = "144".into());
        let keys = changed_keys(&lines(&before), &lines(&after));
        assert_eq!(keys, vec!["frame_rate".to_owned()]);
        // Meanwhile something else changed: it stays.
        let mut now = after.clone();
        now.skip_intro = !now.skip_intro;
        let back = put_back(&now, &lines(&before), &keys);
        assert_eq!(back.frame_rate, "60");
        assert_eq!(back.skip_intro, now.skip_intro);
    }

    #[test]
    fn the_note_names_the_row_touched() {
        assert_eq!(change_words(Some("Frame-rate cap"), &["frame_rate".into()]), "Frame-rate cap changed");
        assert_eq!(change_words(None, &["hdr".into()]), "A graphics setting changed");
        assert_eq!(change_words(None, &["hdr".into(), "no_tearing".into()]), "Graphics settings changed");
    }
}
