//! The Language page: V2's own text in English (the default) or Arabic,
//! the font library with an example drawn in each family, and how Arabic
//! text looks in game (its size, digits and shadow) with an example that
//! follows them.
//!
//! The window's own text cannot join Arabic letters, so every Arabic line
//! here is drawn as the game draws it (`larp_core::textdraw`: GDI, in the
//! library's files from the package's `fonts` folder) and shown as a
//! picture. The preview build off Windows has no GDI: it shows lines drawn
//! beforehand from the same files where it is given them, else says where
//! they would be.
//!
//! What is picked here goes where the F10 menu keeps it (`crate::textstyle`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, ColorImage, Id, Label, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, pos2, vec2,
};
use larp_core::i18n::{self, Numerals};
use larp_core::textdraw::{self, Line};
use larp_core::uifont::{self, Family};

use super::pages::header;
use super::theme::*;
use super::widgets::{self, Icon, button, card, card_with, combo, divider, segmented, setting, toggle};
use super::{App, anim};
use crate::config;
use crate::motion;
use crate::textstyle;

/// The example every family is shown with.
const WELCOME: &str = "مرحبًا بك في لارب سيتي — اضغط F10";
/// The Latin under it, in the same family.
const LATIN: &str = "ViceLarp · 120 fps";
/// Arabic, in Arabic.
const ARABIC: &str = "العربية";
/// What Arabic covers, in both languages: one line each.
const NOTE: &str = "This is ViceLarp's menus and panels. The game's own subtitles and menus are under Game text.";
const NOTE_AR: &str = "هذه لقوائم ViceLarp ولوحاته. أما ترجمة اللعبة نفسها وقوائمها ففي «نص اللعبة».";
/// The live example: rows of the F10 menu as they read in Arabic.
const ROWS: [(&str, &str); 3] =
    [("حد معدل الإطارات", "120 fps"), ("توليد الإطارات", "FSR 3.1 · 2x"), ("الدقة", "2560x1440")];

/// The sizes offered, as the F10 menu's row has them.
const SIZES: &[config::Choice] = &[
    ("90", "90%"),
    ("100", "100% (default)"),
    ("110", "110%"),
    ("120", "120%"),
    ("130", "130%"),
    ("140", "140%"),
    ("150", "150%"),
];

const COMBO_W: f32 = 270.0;
const GAP: f32 = 12.0;

impl App {
    pub(super) fn language_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.follow_menu_file(&ctx);
        let before = self.settings.text;
        header(
            ui,
            "Language",
            "The language and the font of ViceLarp's menus and panels in game. Changes here take effect at the next start; F10 changes them in game at once.",
        );
        card(ui, Icon::Globe, "Language", |ui| self.language_choice(ui));
        card(ui, Icon::Display, "Game text", |ui| self.game_text_card(ui));
        let mut back_to_default = false;
        let picked = self.settings.text.family.is_some();
        card_with(
            ui,
            Icon::Display,
            "Font",
            |ui| {
                if picked && button(ui, None, "Back to default", false, true).clicked() {
                    back_to_default = true;
                }
            },
            |ui| self.font_library(ui),
        );
        if back_to_default {
            self.settings.text.family = None;
        }
        card(ui, Icon::Spark, "Arabic text", |ui| self.text_options(ui));
        if self.settings.text != before {
            self.text_changed(&ctx);
        }
    }

    /// The two languages as big choices, the others in a list, and what
    /// Arabic covers.
    fn language_choice(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.language.clone();
        let family = self.settings.text.family_for(true).unwrap_or(uifont::DEFAULT_ARABIC);
        let half = ((ui.available_width() - GAP) / 2.0).floor();
        let mut pick = None;
        anim::entering(ui, |ui, _| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let on = lang == "en" || lang.is_empty();
                if big_choice(ui, half, Word::Latin("English"), "Default", on).clicked() {
                    pick = Some("en");
                }
                ui.add_space(GAP);
                if big_choice(ui, half, Word::Arabic(ARABIC, family), "Arabic, read right to left", lang == "ar")
                    .clicked()
                {
                    pick = Some("ar");
                }
            });
        });
        if let Some(p) = pick {
            self.settings.language = p.to_owned();
        }
        if lang.is_empty() {
            ui.add(
                Label::new(
                    RichText::new("Until one is picked here, ViceLarp follows the F10 menu's language, then Windows' (never Arabic unless picked).")
                        .size(12.5)
                        .color(WEAK),
                )
                .wrap(),
            );
        }
        divider(ui);
        setting(ui, "More languages", "The other languages ViceLarp's menus come in.", |ui| {
            combo(ui, "language-more", &mut self.settings.language, config::LANGUAGES, COMBO_W);
        });
        divider(ui);
        anim::entering(ui, |ui, _| note(ui, family));
    }

    /// The fifteen families: the default across the top, the others two to
    /// a row, each with the example drawn in it.
    fn font_library(&mut self, ui: &mut egui::Ui) {
        let arabic = self.settings.language == "ar";
        let picked = self.settings.text.family.map(|f| f.name);
        let chosen = |f: &Family| picked == Some(f.name) || (picked.is_none() && arabic && f.name == uifont::DEFAULT_ARABIC);
        ui.add(
            Label::new(
                RichText::new(if picked.is_none() && !arabic {
                    "Each family has Arabic and Latin letters. None is picked: Arabic is drawn in Cairo, and English keeps ViceLarp's own look."
                } else {
                    "Each family has Arabic and Latin letters. The one picked is used in every language."
                })
                .size(12.5)
                .color(WEAK),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        let mut pick = None;
        let full = ui.available_width();
        let first = &uifont::LIBRARY[0];
        anim::entering(ui, |ui, _| {
            if tile(ui, full, first, true, chosen(first)).clicked() {
                pick = Some(first);
            }
        });
        let half = ((full - GAP) / 2.0).floor();
        for pair in uifont::LIBRARY[1..].chunks(2) {
            ui.add_space(GAP - 8.0);
            anim::entering(ui, |ui, _| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (i, f) in pair.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(GAP);
                        }
                        if tile(ui, half, f, false, chosen(f)).clicked() {
                            pick = Some(f);
                        }
                    }
                });
            });
        }
        if let Some(f) = pick {
            self.settings.text.family = Some(f);
        }
    }

    /// The game's own text: English, or Arabic from Tetn_5's pack in one of
    /// its fonts (the F10 menu's `game_text`), and the pack itself.
    fn game_text_card(&mut self, ui: &mut egui::Ui) {
        use crate::gametext::CHOICES;
        self.game_text.refresh(&self.settings, &self.paths);
        let dir = crate::ready::arabic_dir(&self.paths.root);
        let have = crate::ready::arabic_installed(&dir);
        let running = self.game.phase().busy();
        let fetching = self.tool.is_busy();
        let about = match (self.game_text.error(), self.game_text.file()) {
            (Some(error), _) => error.to_owned(),
            (None, None) => "Start the game once first: this is kept in its F10 settings, which the first start makes.".to_owned(),
            (None, Some(_)) if running => "While the game runs, pick it in F10 (Display, Language). It takes effect at the next start.".to_owned(),
            (None, Some(_)) => "The story's subtitles, the menus and the phone, in the font you pick. From the next start; game build 1.0.2.1.".to_owned(),
        };
        let can = self.game_text.file().is_some() && !running;
        let mut get = false;
        setting(ui, "Subtitles and menus", &about, |ui| {
            let mut value = CHOICES[self.game_text.choice()].0.to_owned();
            ui.add_enabled_ui(can, |ui| {
                if combo(ui, "game-text", &mut value, &CHOICES, COMBO_W).changed()
                    && let Some(i) = CHOICES.iter().position(|(word, _)| *word == value)
                {
                    self.game_text.set(i);
                    // Arabic picked without its pack: get the pack too.
                    get = i > 0 && !have;
                }
            });
        });
        divider(ui);
        let pack_about = if have {
            "Installed in arabic\\. Translation, shaping and fonts by Tetn_5 (github.com/Tetn5/GTA6-Arabic); larp reads it as the game streams its text."
        } else {
            "Tetn_5's Arabic localization, v0.5: about 19 MB from its GitHub release, every file checked by SHA-256, into arabic\\. Only its text and fonts; never its scripts."
        };
        setting(ui, "Arabic pack", pack_about, |ui| {
            if have {
                widgets::icon_line(ui, Icon::Check, "Installed", GOOD);
            } else if button(ui, None, if fetching { "Getting it…" } else { "Get the Arabic pack" }, true, !fetching).clicked() {
                get = true;
            }
        });
        if get && !fetching {
            self.fetch_runtime(crate::ready::Fetch::Arabic);
        }
    }

    /// Size, digits and shadow, and an example that follows them.
    fn text_options(&mut self, ui: &mut egui::Ui) {
        setting(ui, "Text size", "In Arabic, and in English once a font is picked.", |ui| {
            let mut size = self.settings.text.size.to_string();
            if combo(ui, "text-size", &mut size, SIZES, COMBO_W).changed()
                && let Some(n) = uifont::parse_size(&size)
            {
                self.settings.text.size = n;
            }
        });
        divider(ui);
        setting(
            ui,
            "Digits",
            "Figures in Arabic text. Names such as F10, DX12 or 2560x1440 keep their own.",
            |ui| {
                let mut digits = self.settings.text.numerals.key().to_owned();
                if segmented(
                    ui,
                    "text-digits",
                    &mut digits,
                    &[("western", "Western", None), ("arabic", "Arabic-Indic", None)],
                )
                .changed()
                    && let Some(n) = Numerals::parse(&digits)
                {
                    self.settings.text.numerals = n;
                }
            },
        );
        divider(ui);
        setting(ui, "Text shadow", "A dark edge around the letters, for reading over a bright picture.", |ui| {
            toggle(ui, &mut self.settings.text.shadow);
        });
        ui.add_space(14.0);
        anim::entering(ui, |ui, _| example(ui, &self.settings.text));
    }

    /// Shows what the F10 menu's file holds when it changes (a choice made
    /// in game included), looking at most once a second.
    fn follow_menu_file(&mut self, ctx: &egui::Context) {
        #[derive(Clone, Default)]
        struct Seen {
            at: Option<f64>,
            file: Option<(std::path::PathBuf, Option<std::time::SystemTime>)>,
        }
        let id = Id::unique("language-menu-file");
        let now = ctx.input(|i| i.time);
        let mut seen: Seen = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        if seen.at.is_some_and(|at| now - at < 1.0) {
            return;
        }
        seen.at = Some(now);
        let file = textstyle::menu_file(&self.settings, &self.paths).map(|path| {
            let stamp = path.metadata().and_then(|m| m.modified()).ok();
            (path, stamp)
        });
        if file != seen.file {
            if let Some(kept) = file.as_ref().and_then(|(path, _)| textstyle::read(path)) {
                self.settings.text = kept;
            }
            seen.file = file;
        }
        ctx.data_mut(|d| d.insert_temp(id, seen));
    }

    /// A change on the page, written into the F10 menu's file when the
    /// title's folder is there (else at the next start).
    fn text_changed(&mut self, ctx: &egui::Context) {
        let Some(path) = textstyle::menu_file(&self.settings, &self.paths) else {
            return;
        };
        if let Err(e) = textstyle::write(&path, &self.settings.text, false) {
            self.toast(ctx, Icon::Warn, WARN, format!("Not written to the F10 menu's file: {e}"));
        }
    }
}

/// A big choice's word: in the window's letters, or drawn.
enum Word<'a> {
    Latin(&'a str),
    Arabic(&'a str, &'static str),
}

/// One of the two languages: its name large, a line under it, a lamp and
/// the accent when it is the one picked.
fn big_choice(ui: &mut egui::Ui, width: f32, word: Word, caption: &str, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 104.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = anim::toward(ui.ctx(), response.id.with("hover"), response.hovered() && !on, motion::FAST);
    let lit = anim::toward(ui.ctx(), response.id.with("lit"), on, motion::QUICK);
    if ui.is_rect_visible(rect) {
        frame(ui.painter(), rect, hover, lit);
        let inner = rect.shrink2(vec2(20.0, 0.0));
        let baseline = rect.top() + 56.0;
        let rtl = matches!(word, Word::Arabic(..));
        match word {
            Word::Latin(text) => {
                ui.painter().text(
                    pos2(inner.left(), baseline),
                    Align2::LEFT_BOTTOM,
                    text,
                    display_light(32.0),
                    TEXT,
                );
            }
            Word::Arabic(text, family) => {
                let ask = Ask::new(ui.ctx(), text, family, 32.0, 400, TEXT, false);
                if !paint_line(ui, ask, inner.right(), baseline - 6.0, true, inner.width()) {
                    not_drawn(ui, pos2(inner.right(), baseline - 14.0), true);
                }
            }
        }
        let (at, align, lamp_x) = if rtl {
            (pos2(inner.right(), rect.bottom() - 18.0), Align2::RIGHT_CENTER, inner.left() + 3.0)
        } else {
            (pos2(inner.left(), rect.bottom() - 18.0), Align2::LEFT_CENTER, inner.right() - 3.0)
        };
        ui.painter().text(at, align, caption, regular(12.5), lerp_colour(WEAK, SOFT, lit));
        if on {
            widgets::lamp(ui.painter(), pos2(lamp_x, rect.top() + 18.0), ACCENT);
        }
    }
    widgets::focus_ring(ui, &response, rect, 3.0);
    response
}

/// A family of the library: its name and look, the example in it, and the
/// Latin under it. The default, `wide`, across a whole row with why.
fn tile(ui: &mut egui::Ui, width: f32, f: &'static Family, wide: bool, on: bool) -> egui::Response {
    let height = if wide { 150.0 } else { 118.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = anim::toward(ui.ctx(), response.id.with("hover"), response.hovered() && !on, motion::FAST);
    let lit = anim::toward(ui.ctx(), response.id.with("lit"), on, motion::QUICK);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        frame(p, rect, hover, lit);
        let inner = rect.shrink2(vec2(16.0, 14.0));
        let name = p.text(inner.left_top(), Align2::LEFT_TOP, f.name, semibold(14.0), TEXT);
        p.text(
            pos2(name.right() + 10.0, name.bottom() - 1.0),
            Align2::LEFT_BOTTOM,
            f.style,
            regular(12.0),
            WEAK,
        );
        let mut right = inner.right();
        if on {
            widgets::lamp(p, pos2(right - 3.0, name.center().y), ACCENT);
            right -= 16.0;
        }
        if f.name == uifont::DEFAULT_ARABIC {
            widgets::paint_caps(p, pos2(right, name.center().y), Align2::RIGHT_CENTER, "Default", 10.5, ACCENT);
        }
        if wide {
            p.text(
                pos2(inner.left(), name.bottom() + 5.0),
                Align2::LEFT_TOP,
                "Picked as the default: clear down to small sizes, with Latin letters that sit evenly beside the Arabic.",
                regular(12.5),
                SOFT,
            );
        }
        let (size, latin) = if wide { (28.0, 15.0) } else { (20.0, 13.0) };
        let latin_base = inner.bottom() - 2.0;
        let arabic_base = latin_base - if wide { 34.0 } else { 26.0 };
        // On Windows a family whose files are not there would come out in
        // Windows' own face: said so, rather than shown under its name.
        let there = !cfg!(windows) || textdraw::available(f.name);
        let ask = Ask::new(ui.ctx(), WELCOME, f.name, size, 400, TEXT, false);
        if !there {
            let words = "Not in the fonts folder: Arabic in it is drawn in Segoe UI";
            ui.painter().text(pos2(inner.right(), arabic_base - 8.0), Align2::RIGHT_CENTER, words, regular(12.0), FAINT);
        } else if !paint_line(ui, ask, inner.right(), arabic_base, true, inner.width()) {
            not_drawn(ui, pos2(inner.right(), arabic_base - 8.0), true);
        }
        let ask = Ask::new(ui.ctx(), LATIN, f.name, latin, 400, SOFT, false);
        if !there || !paint_line(ui, ask, inner.left(), latin_base, false, inner.width()) {
            ui.painter().text(pos2(inner.left(), latin_base), Align2::LEFT_BOTTOM, LATIN, regular(latin), SOFT);
        }
    }
    widgets::focus_ring(ui, &response, rect, 3.0);
    response
}

/// A choice's box: raised and edged in the accent when picked, its edge
/// lighter under the pointer.
fn frame(p: &egui::Painter, rect: Rect, hover: f32, lit: f32) {
    p.rect_filled(rect, 3.0, lerp_colour(PANEL, RAISED, lit));
    let edge = lerp_colour(lerp_colour(EDGE, EDGE_HI, hover), ACCENT, lit);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0 + 0.5 * lit, edge), StrokeKind::Inside);
}

/// What Arabic covers, in English and in Arabic, set apart as a note.
fn note(ui: &mut egui::Ui, family: &'static str) {
    let shown = egui::Frame::new()
        .fill(PANEL)
        .corner_radius(2)
        .inner_margin(Margin { left: 14, right: 14, top: 10, bottom: 8 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(Label::new(RichText::new(NOTE).size(13.0).color(SOFT)).wrap());
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            let ask = Ask::new(ui.ctx(), NOTE_AR, family, 15.0, 400, SOFT, false);
            if !paint_line(ui, ask, row.right(), row.top() + 20.0, true, row.width()) {
                not_drawn(ui, pos2(row.right(), row.top() + 14.0), true);
            }
        });
    let r = shown.response.rect;
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, EDGE_HI);
}

/// Rows of the F10 menu in Arabic, over a bright picture, drawn as the game
/// draws them with the size, digits and shadow chosen.
fn example(ui: &mut egui::Ui, text: &uifont::Choice) {
    ui.label(widgets::caps_job("Example", display_strong(10.5), WEAK));
    let family = text.family_for(true).unwrap_or(uifont::DEFAULT_ARABIC);
    let scale = f32::from(text.size) / 100.0;
    let em = 17.0 * scale;
    let step = (em * 2.0).round();
    let pad = 18.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, pad * 2.0 + step * ROWS.len() as f32), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    // A daylight picture's tone: where a light letter needs its edge.
    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(0xA8, 0xA2, 0x96));
    let inner = rect.shrink(pad + 4.0);
    for (i, (label, value)) in ROWS.iter().enumerate() {
        let baseline = rect.top() + pad + step * (i as f32 + 0.5) + em * 0.33;
        let value = if text.arabic_digits(true) { i18n::arabic_digits(value) } else { (*value).into() };
        let ask = Ask::new(ui.ctx(), label, family, em, 400, TEXT, text.shadow);
        if !paint_line(ui, ask, inner.right(), baseline, true, inner.width() * 0.6) {
            not_drawn(ui, pos2(inner.right(), baseline - em * 0.3), true);
        }
        let ask = Ask::new(ui.ctx(), &value, family, em, 400, TEXT, text.shadow);
        if !paint_line(ui, ask, inner.left(), baseline, false, inner.width() * 0.35) {
            not_drawn(ui, pos2(inner.left(), baseline - em * 0.3), false);
        }
    }
}

/// Where a line would be when nothing could draw it (the preview off
/// Windows with no lines given).
fn not_drawn(ui: &egui::Ui, at: egui::Pos2, right: bool) {
    let align = if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    let words = if cfg!(windows) { "(could not be drawn)" } else { "(drawn on Windows)" };
    ui.painter().text(at, align, words, regular(12.0), FAINT);
}

// ---------------------------------------------------------- drawn lines ---

/// A line to draw: its text in a family of the library at `px` pixels (the
/// window's scale taken in), in `colour`, with or without the dark edge.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Ask {
    text: String,
    family: &'static str,
    px: u32,
    weight: u16,
    colour: Color32,
    shadow: bool,
}

impl Ask {
    fn new(ctx: &egui::Context, text: &str, family: &'static str, points: f32, weight: u16, colour: Color32, shadow: bool) -> Ask {
        let px = (points * ctx.pixels_per_point()).round().max(1.0) as u32;
        Ask { text: text.to_owned(), family, px, weight, colour, shadow }
    }
}

/// A line drawn and made a texture; its measures in pixels.
struct Drawn {
    texture: TextureHandle,
    size: [usize; 2],
    origin: f32,
    baseline: f32,
    advance: f32,
}

/// Lines kept: the page's several times over (sizes change with the text's
/// size and the window's scale).
const KEEP: usize = 256;

type Kept = Arc<Mutex<HashMap<Ask, Option<Arc<Drawn>>>>>;

/// `ask` drawn, once: kept until the page has asked for [`KEEP`] lines.
fn drawn(ctx: &egui::Context, ask: &Ask) -> Option<Arc<Drawn>> {
    let kept: Kept = ctx.data_mut(|d| d.get_temp_mut_or_default::<Kept>(Id::unique("language-lines")).clone());
    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = kept.get(ask) {
        return found.clone();
    }
    if kept.len() >= KEEP {
        kept.clear();
    }
    // A line with nothing in it (or measures that make no picture) is no line.
    let made = draw(ask).filter(|line| line.width > 0 && line.height > 0).map(|line| {
        let texture = ctx.load_texture(format!("language-line-{}", kept.len()), picture(ask, &line), TextureOptions::LINEAR);
        Arc::new(Drawn {
            texture,
            size: [line.width as usize, line.height as usize],
            origin: line.origin as f32,
            baseline: line.baseline as f32,
            advance: line.advance as f32,
        })
    });
    kept.insert(ask.clone(), made.clone());
    made
}

fn draw(ask: &Ask) -> Option<Line> {
    let face = textdraw::face(ask.family);
    textdraw::draw(&ask.text, &face, ask.px, ask.weight).or_else(|| stand_in(ask))
}

/// The line's cover in its colour, over its dark edge (as the game lays
/// it: black at 70 %) when the shadow is on.
fn picture(ask: &Ask, line: &Line) -> ColorImage {
    let [r, g, b, _] = ask.colour.to_array();
    let pixels = line
        .cover
        .iter()
        .zip(&line.halo)
        .map(|(&cover, &halo)| {
            let ink = f32::from(cover) / 255.0;
            let edge = if ask.shadow { 0.7 * f32::from(halo) / 255.0 } else { 0.0 };
            let alpha = ink + edge * (1.0 - ink);
            let c = |v: u8| (f32::from(v) * ink).round() as u8;
            Color32::from_rgba_premultiplied(c(r), c(g), c(b), (alpha * 255.0).round() as u8)
        })
        .collect();
    ColorImage::new([line.width as usize, line.height as usize], pixels)
}

/// Paints `ask` with its baseline at `baseline`, starting at `x` (ending
/// there when `right`), made smaller to fit `fit` points; false when it
/// could not be drawn.
fn paint_line(ui: &egui::Ui, mut ask: Ask, x: f32, baseline: f32, right: bool, fit: f32) -> bool {
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();
    let mut found = drawn(ctx, &ask);
    if let Some(d) = &found
        && fit > 0.0
        && d.advance / ppp > fit
    {
        ask.px = ((ask.px as f32 * fit * ppp / d.advance).floor() as u32).max(6);
        found = drawn(ctx, &ask);
    }
    let Some(d) = found else {
        return false;
    };
    let snap = |v: f32| (v * ppp).round() / ppp;
    let left = if right { x - d.advance / ppp } else { x };
    let min = pos2(snap(left - d.origin / ppp), snap(baseline - d.baseline / ppp));
    let rect = Rect::from_min_size(min, vec2(d.size[0] as f32 / ppp, d.size[1] as f32 / ppp));
    ui.painter().image(d.texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    true
}

/// Windows draws every line itself.
#[cfg(windows)]
fn stand_in(_: &Ask) -> Option<Line> {
    None
}

/// The preview off Windows: a line drawn beforehand from the library's
/// files, from the folder `LARPCITY_PREVIEW_SAMPLES` names (a PGM of its
/// cover, named by [`sample_name`], with `# larp origin baseline advance`
/// in its header). One that is not there is named on the output, once.
#[cfg(not(windows))]
fn stand_in(ask: &Ask) -> Option<Line> {
    let dir = std::env::var_os("LARPCITY_PREVIEW_SAMPLES")?;
    let name = sample_name(ask);
    let Ok(bytes) = std::fs::read(std::path::Path::new(&dir).join(&name)) else {
        println!("preview sample missing\t{name}\t{}\t{}\t{}\t{}", ask.family, ask.px, ask.weight, ask.text);
        return None;
    };
    sample(&bytes, ask.px)
}

/// A stand-in line's file read: `None` for anything but a whole one.
#[cfg(not(windows))]
fn sample(bytes: &[u8], px: u32) -> Option<Line> {
    let mut at = 0;
    let mut head = Vec::new();
    for _ in 0..4 {
        let end = at + bytes.get(at..)?.iter().position(|&b| b == b'\n')?;
        head.push(std::str::from_utf8(&bytes[at..end]).ok()?);
        at = end + 1;
    }
    let numbers = |s: &str| s.split_whitespace().filter_map(|w| w.parse::<u32>().ok()).collect::<Vec<_>>();
    let (measures, size) = (numbers(head[1].strip_prefix("# larp")?), numbers(head[2]));
    let (&[origin, baseline, advance], &[w, h], "P5") = (measures.as_slice(), size.as_slice(), head[0]) else {
        return None;
    };
    // Sizes from the file: none, or one past a page's worth, is no line.
    let area = (w as usize).checked_mul(h as usize).filter(|&a| a > 0 && a <= 1 << 24)?;
    let cover = bytes.get(at..at.checked_add(area)?)?.to_vec();
    Some(Line::from_cover(cover, (w, h), origin, baseline, advance, px))
}

/// A stand-in line's file name: FNV-1a of what it draws.
#[cfg(not(windows))]
fn sample_name(ask: &Ask) -> String {
    let key = format!("{}|{}|{}|{}", ask.family, ask.px, ask.weight, ask.text);
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}.pgm")
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::sample;

    fn file(head: &str, cover: &[u8]) -> Vec<u8> {
        let mut bytes = head.as_bytes().to_vec();
        bytes.extend_from_slice(cover);
        bytes
    }

    #[test]
    fn a_whole_sample_is_read_and_a_bad_one_is_no_line() {
        let line = sample(&file("P5\n# larp 2 9 5\n3 2\n255\n", &[0, 128, 255, 0, 64, 0]), 12).expect("a whole sample");
        assert_eq!((line.width, line.height, line.origin, line.baseline, line.advance), (3, 2, 2, 9, 5));
        assert_eq!(line.cover, [0, 128, 255, 0, 64, 0]);
        // Cut short, sizes of nothing or past any page, no header, not a PGM:
        // none of them a line, and none of them a panic.
        assert!(sample(&file("P5\n# larp 2 9 5\n3 2\n255\n", &[0, 1, 2]), 12).is_none());
        assert!(sample(&file("P5\n# larp 2 9 5\n0 2\n255\n", &[]), 12).is_none());
        assert!(sample(&file("P5\n# larp 2 9 5\n4294967295 4294967295\n255\n", &[0; 8]), 12).is_none());
        assert!(sample(&file("P5\n3 2\n255\n", &[0; 6]), 12).is_none());
        assert!(sample(&file("P6\n# larp 2 9 5\n3 2\n255\n", &[0; 6]), 12).is_none());
        assert!(sample(b"", 12).is_none());
    }
}
