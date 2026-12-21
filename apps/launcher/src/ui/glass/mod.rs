//! Glass: the launcher's second look (`launcher.ini`, `look=glass`, the
//! default), beside Classic, which stays as it was. A sidebar instead of
//! tabs, large titles that shrink into a top bar, grouped inset lists,
//! depth (`depth`), and one spring for everything that moves.
//!
//! How it is wired: the window's frame (`shell`) is Glass's own; the pages
//! are the same code in both looks. The shared helpers they draw with
//! (`ui::widgets`: buttons, switches, pickers, rows, sections, chips,
//! figures, notices, the Play button) branch to Glass's (`widgets`) when
//! [`on`]; what a page paints by hand in Classic's colours is re-coloured
//! into Glass's palette as the frame ends (`recolour`). Switching is
//! instant and keeps the page.
//!
//! Every animation Glass adds is listed in `docs/v2/glass-motion.md`. The
//! light and motion over its controls (spotlight, sheen, ripple, the
//! glides) are `fx`; they answer a person's action and nothing else.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use eframe::egui::{
    self, Color32, FontData, FontFamily, Stroke, Vec2, epaint::text::VariationCoords,
};

pub mod backdrop;
pub mod bench;
pub mod controls;
pub mod depth;
pub mod dock;
pub mod framepath;
pub mod keyboard;
pub mod padview;
pub mod fx;
pub mod hero;
pub mod play;
pub mod recolour;
pub mod rows;
pub mod sheet;
pub mod shell;
pub mod tokens;
pub mod touch;
pub mod widgets;

use super::theme;
use crate::config::Look;
use crate::motion;
use tokens::*;

/// Whether the window is in Glass. One window, one look: read by every
/// shared helper, so it is kept where any of them can read it cheaply.
static GLASS: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    GLASS.load(Ordering::Relaxed)
}

/// Puts the window in `look`: its fonts, egui's own widgets' colours, and
/// the flag the helpers read. Once at start and on a switch, not a frame.
pub fn apply(ctx: &egui::Context, look: Look) {
    GLASS.store(look == Look::Glass, Ordering::Relaxed);
    match look {
        Look::Classic => {
            theme::install_fonts(ctx);
            theme::style(ctx);
        }
        Look::Glass => {
            install_fonts(ctx);
            style(ctx);
        }
    }
}

/// Classic's faces, with Segoe UI Variable (`crate::faces::glass_faces`)
/// put first in the text families and its Display cut for large titles.
/// Bahnschrift stays for figures.
fn install_fonts(ctx: &egui::Context) {
    use crate::faces;
    let mut fonts = theme::classic_fonts();
    let mut loaded = Vec::new();
    for face in faces::glass_faces() {
        for (path, coords) in &face.files {
            let Ok(bytes) = std::fs::read(path) else { continue };
            let mut data = FontData::from_blob(Arc::new(bytes) as egui::epaint::text::Blob, 0);
            if !coords.is_empty() {
                data.tweak.coords = VariationCoords::new(coords.iter().map(|(t, v)| (*t, *v)));
            }
            fonts.font_data.insert(face.name.into(), Arc::new(data));
            loaded.push(face.name);
            break;
        }
    }
    let first = |family: FontFamily, name: &'static str, fonts: &mut egui::FontDefinitions| {
        if loaded.contains(&name)
            && let Some(list) = fonts.families.get_mut(&family)
        {
            list.retain(|n| n != name);
            list.insert(0, name.to_owned());
        }
    };
    first(FontFamily::Proportional, faces::GLASS_TEXT, &mut fonts);
    first(FontFamily::Name(theme::SEMIBOLD.into()), faces::GLASS_TEXT_SEMIBOLD, &mut fonts);
    // Large titles: the Display cut, then whatever the semibold family has.
    let mut display: Vec<String> = Vec::new();
    if loaded.contains(&faces::GLASS_DISPLAY) {
        display.push(faces::GLASS_DISPLAY.to_owned());
    }
    display.extend(
        fonts
            .families
            .get(&FontFamily::Name(theme::SEMIBOLD.into()))
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(FontFamily::Name(DISPLAY_FAMILY.into()), display);
    ctx.set_fonts(fonts);
}

/// The accent egui's own widgets were last styled with (its place in
/// `tokens::ACCENTS`; none until Glass is applied).
static STYLED_ACCENT: AtomicUsize = AtomicUsize::new(usize::MAX);

/// egui's own widgets (text fields, drop-down lists, scroll bars, popups,
/// tooltips) in Glass: glass fills on the night, the one accent for
/// selection and focus, Tide for links, the radii of `tokens`, tinted
/// shadows.
fn style(ctx: &egui::Context) {
    STYLED_ACCENT.store(accent_index(), Ordering::Relaxed);
    style_with(ctx, accent());
}

/// Once a frame, after the accent is set: egui's own widgets styled again
/// only when Glass is on and the player picked another accent.
pub fn follow_accent(ctx: &egui::Context) {
    if on() && STYLED_ACCENT.load(Ordering::Relaxed) != accent_index() {
        style(ctx);
    }
}

fn style_with(ctx: &egui::Context, accent: Color32) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BAY_NIGHT;
    v.window_fill = Color32::from_rgb(0x1E, 0x1A, 0x33);
    v.window_stroke = Stroke::new(1.0, white(12));
    v.window_corner_radius = corner(R_GROUP);
    v.window_shadow = egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: shadow(0.6) };
    v.popup_shadow = egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: shadow(0.55) };
    v.menu_corner_radius = corner(R_GROUP);
    v.extreme_bg_color = Color32::from_rgb(0x14, 0x11, 0x26);
    v.text_edit_bg_color = Some(Color32::from_rgb(0x17, 0x14, 0x2A));
    v.faint_bg_color = Color32::from_rgb(0x15, 0x12, 0x27);
    v.hyperlink_color = TIDE;
    v.selection.bg_fill = accent.gamma_multiply(0.28);
    v.selection.stroke = Stroke::new(1.5, accent);
    v.text_cursor.stroke = Stroke::new(2.0, accent);
    v.warn_fg_color = SODIUM;
    v.error_fg_color = ALERT;
    v.override_text_color = None;
    let radius = corner(R_CONTROL);
    let w = &mut v.widgets;
    for (wv, fill, edge, text) in [
        (&mut w.noninteractive, Color32::from_rgb(0x17, 0x14, 0x2A), white(8), TEXT_2),
        (&mut w.inactive, Color32::from_rgb(0x1E, 0x1B, 0x31), white(10), TEXT),
        (&mut w.hovered, Color32::from_rgb(0x26, 0x22, 0x3B), white(18), TEXT),
        (&mut w.active, Color32::from_rgb(0x2A, 0x26, 0x40), accent, TEXT),
        (&mut w.open, Color32::from_rgb(0x26, 0x22, 0x3B), accent.gamma_multiply(0.7), TEXT),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, edge);
        wv.fg_stroke = Stroke::new(1.0, text);
        wv.corner_radius = radius;
        wv.expansion = 0.0;
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.combo_height = 340.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 7.0,
            floating: true,
            ..egui::style::ScrollStyle::floating()
        };
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = motion::QUICK;
        for (style, font) in [
            (egui::TextStyle::Body, body(BODY)),
            (egui::TextStyle::Button, strong(14.0)),
            (egui::TextStyle::Heading, display(TITLE)),
            (egui::TextStyle::Small, body(CAPTION)),
            (egui::TextStyle::Monospace, theme::mono(12.5)),
        ] {
            s.text_styles.insert(style, font);
        }
    });
}

/// `text` in sentence case: Glass has no labels in spaced capitals.
pub fn sentence(text: &str) -> std::borrow::Cow<'_, str> {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_lowercase() => {
            let mut out = String::with_capacity(text.len());
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
            std::borrow::Cow::Owned(out)
        }
        _ => std::borrow::Cow::Borrowed(text),
    }
}

/// The size a label in capitals at `size` is drawn at in sentence case, so
/// it reads as large.
pub fn label_size(size: f32) -> f32 {
    (size * 1.18).max(CAPTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_in_sentence_case() {
        assert_eq!(sentence("played here"), "Played here");
        assert_eq!(sentence("Last run"), "Last run");
        assert_eq!(sentence("1% low"), "1% low");
        assert_eq!(sentence(""), "");
        assert_eq!(sentence("éclat"), "Éclat");
        assert!(label_size(10.5) >= CAPTION && label_size(16.0) > 16.0);
    }

    #[test]
    fn selection_and_focus_take_the_one_accent_and_links_stay_tide() {
        // One accent in content: what is picked, the text cursor and a
        // pressed or open control's edge are the accent (Sodium unless the
        // player picks another); links keep Tide.
        let ctx = egui::Context::default();
        style(&ctx);
        let v = ctx.style_of(egui::Theme::Dark).visuals.clone();
        let a = accent();
        assert_eq!(v.selection.stroke.color, a);
        assert_eq!(v.selection.bg_fill, a.gamma_multiply(0.28));
        assert_eq!(v.text_cursor.stroke.color, a);
        assert_eq!(v.widgets.active.bg_stroke.color, a);
        assert_eq!(v.widgets.open.bg_stroke.color, a.gamma_multiply(0.7));
        assert_eq!(v.hyperlink_color, TIDE);
        assert_eq!(v.error_fg_color, ALERT);
        // Another accent picked: the same places follow it.
        style_with(&ctx, NEON);
        let v = ctx.style_of(egui::Theme::Dark).visuals.clone();
        assert_eq!((v.selection.stroke.color, v.text_cursor.stroke.color), (NEON, NEON));
        assert_eq!(v.hyperlink_color, TIDE);
    }
}
