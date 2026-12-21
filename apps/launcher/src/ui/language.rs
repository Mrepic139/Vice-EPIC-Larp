//! The Language page, two cards: the game's own text (English, or Arabic
//! from Tetn_5's pack, fetched only when asked), and ViceLarp's menus (their
//! language, the font library and the text's size, digits and shadow). The
//! font library is one large example, drawn in the family picked or the one
//! under the pointer only, over the names in four groups. The less used
//! text options are folded under "More text options".
//!
//! The window's own text cannot join Arabic letters, so every Arabic line
//! here is drawn as the game draws it (`larp_core::textdraw`: GDI, in the
//! library's files from the package's `fonts` folder) and shown as a
//! picture. The preview build off Windows has no GDI: it shows lines drawn
//! beforehand from the same files where it is given them, else says where
//! they would be.
//!
//! What is picked here goes where the F10 menu keeps it (`crate::textstyle`,
//! `crate::gametext`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, ColorImage, Id, Label, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, pos2, vec2,
};
use larp_core::i18n::{self, Numerals};
use larp_core::textdraw::{self, Line};
use larp_core::uifont::{self, Family, More, Shadow, Weight};

use super::pages::header;
use super::theme::*;
use super::widgets::{self, Icon, NoticeTone, button, card, combo, divider, segmented, setting, toggle};
use super::{App, anim};
use crate::config;
use crate::gametext::Names;
use crate::motion;
use crate::textstyle;

/// Arabic, in Arabic.
const ARABIC: &str = "العربية";
/// What the menus' card covers, in English and (for an Arabic reader) in
/// Arabic.
const NOTE: &str = "These are ViceLarp's menus and panels. The game's own subtitles are under Game text.";
const NOTE_AR: &str = "هذه لقوائم ViceLarp ولوحاته. أما ترجمة اللعبة نفسها وقوائمها ففي «نص اللعبة».";
/// The Font row's line: a family picked (or Arabic shown), or none.
const FONT_ABOUT: &str = "Used in every language. Each has Arabic and Latin.";
const FONT_ABOUT_NONE: &str = "None picked: Arabic in Cairo, English in ViceLarp's look.";
/// The rows under "More text options".
const WEIGHT_ABOUT: &str = "Bold reads better over a busy picture.";
const SHADOW_ABOUT: &str = "Strong: a darker edge, for bright pictures.";
const NAMES_ABOUT: &str = "Arabic subtitles: after the first line, above, or off.";
/// Why the weight and the shadow's strength cannot be set yet: they are
/// kept only in the F10 menu's file, which the first start makes.
const MORE_NEEDS_START: &str = "Start the game once first: F10's file keeps these.";
/// Asked when Arabic is picked for the game's text without its pack: the
/// pack is fetched only on the first answer.
const PACK_QUESTION: &str = "Arabic subtitles need a 19 MB pack from Tetn_5's release.";
const PACK_ANSWERS: [&str; 2] = ["Get it", "Not now"];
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
        let more = self.follow_menu_file(&ctx);
        let before = self.settings.text;
        header(ui, "Language", "The game's text, and the language and font of ViceLarp's menus.");
        // The face the language list's Chinese names need, read once.
        self.cjk.request(&ctx);
        card(ui, Icon::Display, "Game text", |ui| self.game_text_card(ui));
        card(ui, Icon::Globe, "ViceLarp's menus", |ui| self.language_choice(ui, more));
        if self.settings.text != before {
            self.text_changed(&ctx);
        }
    }

    /// ViceLarp's menus: the two languages as big choices and the others in
    /// a list, the font, the text's size, digits and shadow, and the less
    /// used options folded under them.
    fn language_choice(&mut self, ui: &mut egui::Ui, more: Option<More>) {
        let lang = self.settings.language.clone();
        let family = self.settings.text.family_for(true).unwrap_or(uifont::DEFAULT_ARABIC);
        let half = ((ui.available_width() - GAP) / 2.0).floor();
        let mut pick = None;
        anim::entering(ui, |ui, _| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let on = english_lit(&lang, super::glass::on());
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
                    RichText::new("None picked: ViceLarp follows F10's language, then Windows' (never Arabic unless picked).")
                        .size(12.5)
                        .color(WEAK),
                )
                .wrap(),
            );
        }
        ui.add_space(4.0);
        anim::entering(ui, |ui, _| note(ui, family, lang == "ar"));
        divider(ui);
        setting(ui, "More languages", "The other languages ViceLarp's menus come in.", |ui| {
            combo(ui, "language-more", &mut self.settings.language, config::LANGUAGES, COMBO_W);
        });
        divider(ui);
        let picked = self.settings.text.family.is_some();
        let about = if picked || self.settings.language == "ar" { FONT_ABOUT } else { FONT_ABOUT_NONE };
        let mut back_to_default = false;
        setting(ui, "Font", about, |ui| {
            if picked && button(ui, None, "Back to default", false, true).clicked() {
                back_to_default = true;
            }
        });
        if back_to_default {
            self.settings.text.family = None;
        }
        ui.add_space(6.0);
        self.font_picker(ui, more.unwrap_or_default());
        divider(ui);
        setting(ui, "Text size", "In Arabic, and in English once a font is picked.", |ui| {
            let mut size = self.settings.text.size.to_string();
            if combo(ui, "text-size", &mut size, SIZES, COMBO_W).changed()
                && let Some(n) = uifont::parse_size(&size)
            {
                self.settings.text.size = n;
            }
        });
        // Figures in Arabic text: only for a language read right to left
        // (and while picked, so it can be put back, or when the palette
        // leads to the row).
        if shows_digits(&self.settings.language)
            || self.settings.text.numerals != Numerals::Western
            || super::cmdpal::going_to(ui.ctx(), "Digits")
        {
            divider(ui);
            setting(ui, "Digits", "Figures in Arabic text; names like F10 keep theirs.", |ui| {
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
            });
        }
        divider(ui);
        setting(ui, "Text shadow", "A dark edge, for reading over a bright picture.", |ui| {
            toggle(ui, &mut self.settings.text.shadow);
        });
        ui.add_space(10.0);
        self.text_options(ui, more);
    }

    /// The font library: one large example in the family under the pointer
    /// (else the one picked, else the default), then every family's name in
    /// its group. Only that one family is drawn (and its files loaded).
    fn font_picker(&mut self, ui: &mut egui::Ui, more: More) {
        let arabic = self.settings.language == "ar";
        let picked = self.settings.text.family;
        let chosen = |f: &Family| match picked {
            Some(p) => p.name == f.name,
            None => arabic && f.name == uifont::DEFAULT_ARABIC,
        };
        let pointed_id = Id::unique("language-font-pointed");
        let pointed = ui.ctx().data(|d| d.get_temp::<Option<usize>>(pointed_id)).flatten();
        // With the workbench's panel on show, the example is there.
        if !super::glass::bench::panel_on(ui.ctx()) {
            let shown = self.font_shown(ui.ctx());
            anim::entering(ui, |ui, _| preview(ui, shown, &self.settings.text, more));
            ui.add_space(10.0);
        }
        let mut pick = None;
        let mut over = None;
        anim::entering(ui, |ui, _| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (group, families) in font_groups() {
                ui.horizontal_top(|ui| {
                    let (head, _) = ui.allocate_exact_size(vec2(GROUP_W, 28.0), Sense::hover());
                    widgets::paint_caps(ui.painter(), head.left_center(), Align2::LEFT_CENTER, group, 10.5, WEAK);
                    ui.horizontal_wrapped(|ui| {
                        for f in families {
                            let r = name_chip(ui, f, chosen(f));
                            if r.hovered() {
                                over = uifont::LIBRARY.iter().position(|l| l.name == f.name);
                            }
                            if r.clicked() && !chosen(f) {
                                pick = Some(f);
                            }
                        }
                    });
                });
            }
        });
        if over != pointed {
            ui.ctx().data_mut(|d| d.insert_temp(pointed_id, over));
            // The example follows the pointer at once.
            ui.ctx().request_repaint();
        }
        if let Some(f) = pick {
            self.settings.text.family = Some(f);
        }
    }

    /// The family the example is drawn in: the one under the pointer, else
    /// the one picked, else the default.
    fn font_shown(&self, ctx: &egui::Context) -> &'static Family {
        ctx.data(|d| d.get_temp::<Option<usize>>(Id::unique("language-font-pointed")))
            .flatten()
            .and_then(|i| uifont::LIBRARY.get(i))
            .or(self.settings.text.family)
            .or_else(|| uifont::family(uifont::DEFAULT_ARABIC))
            .unwrap_or(&uifont::LIBRARY[0])
    }

    /// The page's panel in Glass: the menus' text as it is set, always in
    /// view beside the options that change it.
    pub(super) fn language_panel(&mut self, ui: &mut egui::Ui, rect: Rect) -> f32 {
        let more = self.follow_menu_file(&ui.ctx().clone()).unwrap_or_default();
        let shown = self.font_shown(ui.ctx());
        super::glass::bench::boxed(ui, rect, "language", |ui| preview(ui, shown, &self.settings.text, more))
    }

    /// The game's own text: English, or Arabic from Tetn_5's pack in one of
    /// its fonts (the F10 menu's `game_text`), and the pack itself. Picking
    /// Arabic without the pack asks before anything is fetched.
    fn game_text_card(&mut self, ui: &mut egui::Ui) {
        self.game_text.refresh(&self.settings, &self.paths);
        let dir = crate::ready::arabic_dir(&self.paths.root);
        let have = crate::ready::arabic_installed(&dir);
        let running = self.game.phase().busy();
        let fetching = self.tool.is_busy();
        let about = match (self.game_text.error(), self.game_text.file()) {
            (Some(error), _) => error.to_owned(),
            (None, None) => "Start the game once first: F10 keeps this.".to_owned(),
            (None, Some(_)) if running => "While the game runs, pick it in F10 (Display, Language).".to_owned(),
            (None, Some(_)) if crate::gametext::larp_reads_pack_seen(&self.paths.larp_exe) == Some(false) => {
                "This larp.exe predates Arabic game text; your pick is kept.".to_owned()
            }
            (None, Some(_)) => "Subtitles, menus and phone. From the next start.".to_owned(),
        };
        let can = self.game_text.file().is_some() && !running;
        let choice = self.game_text.choice();
        let mut clicked = None;
        setting(ui, "Subtitles and menus", &about, |ui| {
            let mut value = if choice == 0 { "english" } else { "arabic" }.to_owned();
            ui.add_enabled_ui(can, |ui| {
                if segmented(
                    ui,
                    "game-text",
                    &mut value,
                    &[("english", "English", None), ("arabic", "Arabic", None)],
                )
                .changed()
                {
                    clicked = Some(if value == "arabic" { self.game_text.last_arabic() } else { 0 });
                }
            });
        });
        // The pack's fonts, with their samples, only while Arabic is picked.
        if choice > 0 {
            let samples = self.font_samples.get(ui.ctx(), &dir, &self.wake);
            ui.add_space(12.0);
            if let Some(i) = font_list(ui, choice, can, &samples) {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            self.game_text.set(i);
        }
        // The pack: asked for when Arabic is picked without it, fetched
        // only on "Get it".
        let asking_id = Id::unique("arabic-pack-asking");
        let asking = !have && ui.ctx().data(|d| d.get_temp::<bool>(asking_id)).unwrap_or(false);
        let mut answer = None;
        if asking {
            ui.add_space(8.0);
            answer = widgets::notice(
                ui,
                "arabic-pack-ask",
                NoticeTone::Neutral,
                PACK_QUESTION,
                "Every file is checked by SHA-256. Your pick is kept either way.",
                &PACK_ANSWERS,
            );
        }
        let step = pack_step(clicked, have, answer);
        let mut get = step == PackStep::Get;
        let still_asking = match step {
            PackStep::Ask => true,
            // Another download under way: the question stays until it ends.
            PackStep::Get => fetching,
            PackStep::Close => false,
            PackStep::Stay => asking,
        };
        ui.ctx().data_mut(|d| {
            d.insert_temp(asking_id, still_asking);
        });
        if still_asking {
            // The question stands in for the pack's row.
            return;
        }
        divider(ui);
        let pack_about = if have {
            "In arabic\\. Made by Tetn_5; credits in its README.md."
        } else {
            "Tetn_5's pack, about 19 MB, every file checked by SHA-256."
        };
        setting(ui, "Arabic pack", pack_about, |ui| {
            if have && !dir.join(crate::fontpreview::FILE).is_file() {
                // A pack fetched before the samples were part of it.
                if button(ui, None, if fetching { "Getting it…" } else { "Get the font samples" }, false, !fetching).clicked() {
                    get = true;
                }
            } else if have {
                widgets::icon_line(ui, Icon::Check, "Installed", GOOD);
            } else if button(ui, None, if fetching { "Getting it…" } else { "Get the Arabic pack" }, true, !fetching).clicked() {
                get = true;
            }
        });
        if get && !fetching {
            self.font_samples.forget();
            self.fetch_runtime(crate::ready::Fetch::Arabic);
        }
    }

    /// "More text options", folded until opened (open from the start while
    /// one of them is set): the letters' weight and the shadow's strength
    /// (kept only in the F10 menu's file), and where Arabic subtitles name
    /// who speaks (the title's `settings.ini`).
    fn text_options(&mut self, ui: &mut egui::Ui, more: Option<More>) {
        let open_id = Id::unique("language-more-text");
        let names = self.game_text.names();
        let set = more.is_some_and(|m| m.weight != Weight::default() || m.shadow == Shadow::Strong)
            || names != Names::default();
        let sought = MORE_ROWS.iter().any(|t| super::cmdpal::going_to(ui.ctx(), t));
        ui.ctx().data_mut(|d| {
            if let Some(open) = fold(d.get_temp::<bool>(open_id), set, sought) {
                d.insert_temp(open_id, open);
            }
        });
        if !widgets::disclosure(ui, open_id, "More text options") {
            return;
        }
        ui.add_space(6.0);
        let path = textstyle::menu_file(&self.settings, &self.paths);
        let mut changed = more;
        if more.is_none() {
            ui.add(Label::new(RichText::new(MORE_NEEDS_START).size(12.5).color(WEAK)).wrap());
            ui.add_space(4.0);
        }
        let shown = more.unwrap_or_default();
        setting(ui, "Text weight", WEIGHT_ABOUT, |ui| {
            let mut value = shown.weight.key().to_owned();
            ui.add_enabled_ui(more.is_some(), |ui| {
                if segmented(ui, "text-weight", &mut value, &[("regular", "Regular", None), ("bold", "Bold", None)])
                    .changed()
                    && let (Some(m), Some(w)) = (changed.as_mut(), Weight::parse(&value))
                {
                    m.weight = w;
                }
            });
        });
        divider(ui);
        setting(ui, "Shadow strength", SHADOW_ABOUT, |ui| {
            let on = self.settings.text.shadow;
            let strength = if shown.shadow == Shadow::Strong { "strong" } else { "soft" };
            let mut value = strength.to_owned();
            ui.add_enabled_ui(more.is_some() && on, |ui| {
                if segmented(ui, "text-shadow-strength", &mut value, &[("soft", "Soft", None), ("strong", "Strong", None)])
                    .changed()
                    && let (Some(m), Some(s)) = (changed.as_mut(), Shadow::parse(&value))
                {
                    m.shadow = s;
                }
            });
        });
        divider(ui);
        let can_names = self.game_text.file().is_some() && !self.game.phase().busy();
        setting(ui, "Speaker names", NAMES_ABOUT, |ui| {
            let mut value = names.word().to_owned();
            ui.add_enabled_ui(can_names, |ui| {
                if segmented(
                    ui,
                    "game-text-names",
                    &mut value,
                    &[("on", "After", None), ("above", "Above", None), ("off", "Off", None)],
                )
                .changed()
                {
                    self.game_text.set_names(crate::gametext::names_of(Some(&value)));
                }
            });
        });
        if changed != more
            && let (Some(path), Some(m)) = (path, changed)
        {
            match textstyle::write_more(&path, &self.settings.text, &m, false) {
                Ok(_) => remember_more(ui.ctx(), Some(m)),
                Err(e) => {
                    let ctx = ui.ctx().clone();
                    self.toast(&ctx, Icon::Warn, WARN, format!("Not written to the F10 menu's file: {e}"));
                }
            }
        }
    }

    /// Shows what the F10 menu's file holds when it changes (a choice made
    /// in game included), looking at most once a second and reading it only
    /// when it changed. The weight and the shadow's strength it holds (the
    /// defaults while the folder is there without the file); none while
    /// there is no folder for the file yet.
    fn follow_menu_file(&mut self, ctx: &egui::Context) -> Option<More> {
        let mut seen: Seen = ctx.data(|d| d.get_temp(seen_id())).unwrap_or_default();
        let now = ctx.input(|i| i.time);
        if seen.at.is_some_and(|at| now - at < 1.0) {
            return seen.more();
        }
        seen.at = Some(now);
        let path = textstyle::menu_file(&self.settings, &self.paths);
        let file = path.as_ref().map(|path| {
            let stamp = path.metadata().and_then(|m| m.modified()).ok();
            (path.clone(), stamp)
        });
        if file != seen.file {
            seen.read = file.as_ref().and_then(|(path, _)| {
                if let Some(kept) = textstyle::read(path) {
                    self.settings.text = kept;
                }
                textstyle::read_more(path)
            });
            seen.file = file;
        }
        seen.folder = path.as_deref().and_then(std::path::Path::parent).is_some_and(std::path::Path::is_dir);
        let more = seen.more();
        ctx.data_mut(|d| d.insert_temp(seen_id(), seen));
        more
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

/// The rows under "More text options".
const MORE_ROWS: [&str; 3] = ["Text weight", "Shadow strength", "Speaker names"];

/// Whether "More text options" is open, from how it was left (`was`; none:
/// never touched): open for a row the palette or a tip leads to (`sought`),
/// open the first time while one of its options is set (`set`), else as
/// it was left. None: leave it folded.
fn fold(was: Option<bool>, set: bool, sought: bool) -> Option<bool> {
    if sought {
        return Some(true);
    }
    was.or(set.then_some(true))
}

/// What the page last read of the F10 menu's file.
#[derive(Clone, Default)]
struct Seen {
    at: Option<f64>,
    file: Option<(std::path::PathBuf, Option<std::time::SystemTime>)>,
    /// The weight and the shadow's strength the file held (none: no file).
    read: Option<More>,
    /// Whether the file's folder is there.
    folder: bool,
}

impl Seen {
    /// The options to show: the file's, the defaults where only its folder
    /// is there, none without the folder (nothing could be written).
    fn more(&self) -> Option<More> {
        self.read.or_else(|| self.folder.then(More::default))
    }
}

fn seen_id() -> Id {
    Id::unique("language-menu-file")
}

/// The options just written, shown at once (the file is read again within
/// a second anyway).
fn remember_more(ctx: &egui::Context, more: Option<More>) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Seen>(seen_id()).read = more);
}

/// The width of a group's name beside its families.
const GROUP_W: f32 = 74.0;

/// The library's families in their groups, in the order the page lists
/// them, each family once.
fn font_groups() -> impl Iterator<Item = (&'static str, Vec<&'static Family>)> {
    uifont::GROUPS.into_iter().map(|g| (g.name(), uifont::in_group(g).collect()))
}

/// Whether the Digits row is offered for the menus' language `lang`: only
/// for one read right to left.
fn shows_digits(lang: &str) -> bool {
    i18n::is_rtl_tag(lang)
}

/// What the Arabic pack's question does this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackStep {
    /// As it was: shown or not.
    Stay,
    /// Shown: Arabic was picked without the pack.
    Ask,
    /// Put away: English picked, or "Not now".
    Close,
    /// Put away and the pack fetched: "Get it".
    Get,
}

/// The question's step for `picked`, the Game text choice clicked this
/// frame (0 English, else Arabic in one of the pack's fonts), `have`,
/// whether the pack is in, and `answer`, the question's button clicked
/// ([`PACK_ANSWERS`]). Only "Get it" fetches; picking never does.
fn pack_step(picked: Option<usize>, have: bool, answer: Option<usize>) -> PackStep {
    match (answer, picked) {
        (Some(0), _) => PackStep::Get,
        (Some(_), _) => PackStep::Close,
        (None, Some(0)) => PackStep::Close,
        (None, Some(_)) if !have => PackStep::Ask,
        _ => PackStep::Stay,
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
                let ask = Ask::new(ui.ctx(), text, family, 32.0, 400, TEXT, Shadow::Off);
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

/// A family's name to pick it by, in the window's own letters (nothing is
/// drawn in the family itself here): raised and edged in the accent when
/// it is the one picked.
fn name_chip(ui: &mut egui::Ui, f: &'static Family, on: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(f.name.to_owned(), regular(13.0), TEXT);
    let size = vec2(galley.size().x + 24.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = anim::toward(ui.ctx(), response.id.with("hover"), response.hovered() && !on, motion::FAST);
    let lit = anim::toward(ui.ctx(), response.id.with("lit"), on, motion::QUICK);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        frame(p, rect, hover, lit);
        let ink = lerp_colour(SOFT, TEXT, hover.max(lit));
        p.galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, ink);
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

/// What the menus' card covers, set apart as a note: in English, and in
/// Arabic too for an Arabic reader (`arabic`).
fn note(ui: &mut egui::Ui, family: &'static str, arabic: bool) {
    let shown = egui::Frame::new()
        .fill(PANEL)
        .corner_radius(2)
        .inner_margin(Margin { left: 14, right: 14, top: 8, bottom: 8 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(Label::new(RichText::new(NOTE).size(12.5).color(SOFT)).wrap());
            if arabic {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                let ask = Ask::new(ui.ctx(), NOTE_AR, family, 14.0, 400, SOFT, Shadow::Off);
                if !paint_line(ui, ask, row.right(), row.top() + 19.0, true, row.width()) {
                    not_drawn(ui, pos2(row.right(), row.top() + 13.0), true);
                }
            }
        });
    let r = shown.response.rect;
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, EDGE_HI);
}

/// The font library's one example: family `f`'s name and look, then rows
/// of the F10 menu in Arabic in it over a bright picture, drawn as the game
/// draws them with the size, digits, weight and shadow chosen.
fn preview(ui: &mut egui::Ui, f: &'static Family, text: &uifont::Choice, more: More) {
    let scale = f32::from(text.size) / 100.0;
    let em = 17.0 * scale;
    let step = (em * 2.0).round();
    let pad = 18.0;
    let head = 30.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, head + pad * 2.0 + step * ROWS.len() as f32), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let name = p.text(rect.left_top() + vec2(0.0, 4.0), Align2::LEFT_TOP, f.name, semibold(15.0), TEXT);
    p.text(pos2(name.right() + 10.0, name.bottom() - 1.0), Align2::LEFT_BOTTOM, f.style, regular(12.5), WEAK);
    // On Windows a family whose files are not there would come out in
    // Windows' own face: said so, rather than shown under its name.
    let there = !cfg!(windows) || textdraw::available(f.name);
    let side = pos2(rect.right(), name.center().y);
    if !there {
        p.text(side, Align2::RIGHT_CENTER, "Not in the fonts folder: drawn in Segoe UI", regular(12.0), FAINT);
    } else if f.name == uifont::DEFAULT_ARABIC {
        widgets::paint_caps(p, side, Align2::RIGHT_CENTER, "Default", 10.5, ACCENT);
    }
    // A daylight picture's tone: where a light letter needs its edge.
    let picture = Rect::from_min_max(pos2(rect.left(), rect.top() + head), rect.max);
    let (sky, low) = (Color32::from_rgb(0x8F, 0xA9, 0xC4), Color32::from_rgb(0xE2, 0xB4, 0x96));
    let mut m = egui::Mesh::default();
    for (at, c) in [(picture.left_top(), sky), (picture.right_top(), sky), (picture.right_bottom(), low), (picture.left_bottom(), low)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
    let inner = picture.shrink(pad + 4.0);
    let shadow = Shadow::from_parts(text.shadow, more.shadow);
    let weight = more.weight.apply(400);
    for (i, (label, value)) in ROWS.iter().enumerate() {
        let baseline = picture.top() + pad + step * (i as f32 + 0.5) + em * 0.33;
        let value = if text.arabic_digits(true) { i18n::arabic_digits(value) } else { (*value).into() };
        let ask = Ask::new(ui.ctx(), label, f.name, em, weight, TEXT, shadow);
        if !paint_line(ui, ask, inner.right(), baseline, true, inner.width() * 0.6) {
            not_drawn(ui, pos2(inner.right(), baseline - em * 0.3), true);
        }
        let ask = Ask::new(ui.ctx(), &value, f.name, em, weight, TEXT, shadow);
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
/// window's scale taken in), in `colour`, at `weight`, over the dark edge
/// of strength `shadow`.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Ask {
    text: String,
    family: &'static str,
    px: u32,
    weight: u16,
    colour: Color32,
    shadow: Shadow,
}

impl Ask {
    #[allow(clippy::too_many_arguments)]
    fn new(ctx: &egui::Context, text: &str, family: &'static str, points: f32, weight: u16, colour: Color32, shadow: Shadow) -> Ask {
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

/// The line's cover in its colour, over its dark edge for the shadow's
/// strength (`textdraw::edge`; a soft one as the corner panels lay it:
/// black at 70 %).
fn picture(ask: &Ask, line: &Line) -> ColorImage {
    let [r, g, b, _] = ask.colour.to_array();
    let edge = textdraw::edge(line, ask.shadow);
    let dark = ask.shadow.alpha(0.7);
    let pixels = line
        .cover
        .iter()
        .enumerate()
        .map(|(i, &cover)| {
            let ink = f32::from(cover) / 255.0;
            let edge = edge.get(i).map_or(0.0, |&e| dark * f32::from(e) / 255.0);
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

/// The Arabic pack's fonts as the Game text card lists them, in the order
/// of `crate::gametext::CHOICES` after English.
const ARABIC_FONTS: [(&str, &str); 4] = [
    ("IBM Plex Arabic", "Clear and modern: the pack's default, easy on long dialogue."),
    ("Thmanyah Sans", "Elegant and geometric, smooth to read."),
    ("Thmanyah Serif", "Classic with character, made for cinematic subtitles."),
    ("Tahoma", "Compact and sharp, like the type of classic games."),
];

/// The pack's four fonts as rows to pick from, each with its own sample
/// lines (a menu line, a subtitle line) cut from the pack's picture; the
/// font clicked, as its `CHOICES` index.
fn font_list(ui: &mut egui::Ui, choice: usize, can: bool, samples: &[TextureHandle]) -> Option<usize> {
    let mut picked = None;
    anim::entering(ui, |ui, _| {
        ui.spacing_mut().item_spacing.y = 6.0;
        for (i, (name, about)) in ARABIC_FONTS.iter().enumerate() {
            let index = i + 1;
            let sample = samples.get(i);
            let width = ui.available_width();
            let text_w = (width * 0.34).clamp(170.0, 260.0);
            let image_w = (width - text_w - 52.0).max(0.0);
            let scale = sample.map_or(0.0, |t| (image_w / t.resolution_vec2().x).min(0.9));
            let mut height = sample.map_or(58.0, |t| (t.resolution_vec2().y * scale + 18.0).max(64.0));
            // Glass: with no sample beside it (the pack not in yet), the
            // line about the font takes the row's width, and the row is as
            // tall as that line needs, so none of it runs past the row.
            let wide = sample.is_none() && super::glass::on();
            let about_w = if wide { width - 56.0 } else { text_w - 40.0 };
            let about = ui.painter().layout((*about).to_owned(), egui::FontId::proportional(12.0), WEAK, about_w);
            if wide {
                height = height.max(33.0 + about.rect.height() + 12.0);
            }
            let sense = if can { Sense::click() } else { Sense::hover() };
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let id = Id::unique(("arabic-font", index));
            let on = anim::toward(ui.ctx(), id.with("on"), choice == index, crate::motion::QUICK);
            let hover = anim::toward(ui.ctx(), id.with("hover"), can && response.hovered(), crate::motion::FAST);
            let p = ui.painter();
            let fill = PANEL.lerp_to_gamma(RAISED, (on * 0.85).max(hover * 0.6));
            p.rect_filled(rect, 4.0, fill);
            p.rect_stroke(rect, 4.0, Stroke::new(1.0, EDGE.lerp_to_gamma(ACCENT, on)), StrokeKind::Inside);
            // The chosen row's mark grows from its middle.
            if on > 0.01 {
                let bar = Rect::from_center_size(
                    pos2(rect.left() + 1.5, rect.center().y),
                    vec2(3.0, (rect.height() - 10.0) * on),
                );
                p.rect_filled(bar, 1.5, ACCENT);
            }
            // A ring, filled when chosen.
            let dot = pos2(rect.left() + 20.0, rect.top() + 22.0);
            p.circle_stroke(dot, 6.5, Stroke::new(1.3, WEAK.lerp_to_gamma(ACCENT, on)));
            if on > 0.01 {
                p.circle_filled(dot, 3.6 * on, ACCENT);
            }
            let ink = if can { TEXT } else { WEAK };
            let title = p.layout_no_wrap((*name).to_owned(), semibold(14.0), ink);
            p.galley(pos2(rect.left() + 36.0, rect.top() + 13.0), title, ink);
            p.galley(pos2(rect.left() + 36.0, rect.top() + 33.0), about, WEAK);
            if let Some(texture) = sample {
                let size = texture.resolution_vec2() * scale;
                // Arabic reads from the right: the samples keep to it.
                let image = Rect::from_min_size(
                    pos2(rect.right() - 14.0 - size.x, rect.center().y - size.y / 2.0),
                    size,
                );
                let tint = Color32::WHITE.gamma_multiply(if can { 0.78 + 0.22 * on.max(hover) } else { 0.6 });
                // The chosen font writes its lines in from the right, the
                // way they read, each time it is chosen (and as the page
                // opens); the others show whole.
                let shown = if choice == index {
                    anim::reveal(ui.ctx(), id.with("written"), 0.55)
                } else {
                    1.0
                };
                let cut = Rect::from_min_max(pos2(image.right() - image.width() * shown, image.top()), image.max);
                let uv = Rect::from_min_max(pos2(1.0 - shown, 0.0), pos2(1.0, 1.0));
                p.image(texture.id(), cut, uv, tint);
                if shown < 1.0 {
                    // The pen: a thin light at the writing edge.
                    let x = cut.left();
                    p.line_segment(
                        [pos2(x, image.top() + 4.0), pos2(x, image.bottom() - 4.0)],
                        Stroke::new(1.5, ACCENT.gamma_multiply(1.0 - shown)),
                    );
                }
            }
            let response = if can {
                response.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                response
            };
            if response.clicked() && choice != index {
                picked = Some(index);
            }
        }
    });
    picked
}

/// The Arabic pack's font samples (`crate::fontpreview`) as textures, read
/// on a thread of their own once the picture is in the pack's folder.
#[derive(Default)]
pub(super) struct FontSamples {
    read: Arc<Mutex<Option<Result<crate::fontpreview::Samples, String>>>>,
    started: bool,
    textures: Vec<TextureHandle>,
    failed: bool,
}

impl FontSamples {
    fn get(&mut self, ctx: &egui::Context, dir: &std::path::Path, wake: &crate::run::Wake) -> Vec<TextureHandle> {
        if self.textures.is_empty() && !self.failed {
            if !self.started && dir.join(crate::fontpreview::FILE).is_file() {
                self.started = true;
                let (slot, dir, wake) = (Arc::clone(&self.read), dir.to_owned(), Arc::clone(wake));
                std::thread::spawn(move || {
                    let samples = crate::fontpreview::load(&dir);
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(samples);
                    wake();
                });
            }
            let done = self.read.lock().unwrap_or_else(|e| e.into_inner()).take();
            match done {
                Some(Ok(samples)) => {
                    self.textures = samples
                        .each
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            ctx.load_texture(
                                format!("arabic-font-sample-{i}"),
                                ColorImage::from_rgba_unmultiplied(s.size, &s.rgba),
                                TextureOptions::LINEAR,
                            )
                        })
                        .collect();
                }
                Some(Err(_)) => self.failed = true,
                None => {}
            }
        }
        self.textures.clone()
    }

    /// Looks for the picture again (after a download).
    fn forget(&mut self) {
        *self = Self::default();
    }
}

/// Whether the English card is lit for the `lang` setting. In Glass only
/// once picked: with none, menus follow F10 or Windows, as the line under
/// the cards says. Classic lights it for none, as it always did.
fn english_lit(lang: &str, glass: bool) -> bool {
    lang == "en" || (lang.is_empty() && !glass)
}

#[cfg(test)]
mod words_tests {
    use super::*;

    #[test]
    fn english_is_lit_only_once_picked_in_glass() {
        assert!(english_lit("en", true) && english_lit("en", false));
        assert!(!english_lit("ar", true) && !english_lit("ar", false));
        // Nothing picked: menus follow F10 or Windows, so Glass lights
        // neither card; Classic keeps how it always looked.
        assert!(!english_lit("", true));
        assert!(english_lit("", false));
    }

    #[test]
    fn picking_arabic_does_not_fetch_it_asks() {
        // Arabic, in any of the pack's fonts, picked without the pack: a
        // question, never the download.
        for i in 1..crate::gametext::CHOICES.len() {
            assert_eq!(pack_step(Some(i), false, None), PackStep::Ask, "choice {i}");
        }
        // With the pack in, or English picked: nothing to ask.
        assert_eq!(pack_step(Some(2), true, None), PackStep::Stay);
        assert_eq!(pack_step(Some(0), false, None), PackStep::Close);
        assert_eq!(pack_step(None, false, None), PackStep::Stay);
        // Only "Get it" gets it; "Not now" puts the question away.
        assert_eq!(pack_step(None, false, Some(0)), PackStep::Get);
        assert_eq!(pack_step(None, false, Some(1)), PackStep::Close);
        // The question's words: the size and whose release, in one line.
        assert!(PACK_QUESTION.contains("19 MB") && PACK_QUESTION.contains("Tetn_5"));
        assert_eq!(PACK_ANSWERS, ["Get it", "Not now"]);
    }

    #[test]
    fn digits_are_offered_only_for_a_language_read_right_to_left() {
        assert!(shows_digits("ar"));
        assert!(!shows_digits("en") && !shows_digits("") && !shows_digits("de"));
    }

    #[test]
    fn the_font_list_has_every_family_once_in_its_group() {
        let listed: Vec<&str> = font_groups().flat_map(|(_, families)| families.into_iter().map(|f| f.name)).collect();
        assert_eq!(listed.len(), uifont::LIBRARY.len());
        for f in &uifont::LIBRARY {
            assert_eq!(listed.iter().filter(|n| **n == f.name).count(), 1, "{}", f.name);
        }
        let names: Vec<&str> = font_groups().map(|(g, _)| g).collect();
        assert_eq!(names, ["Sans", "Kufi", "Naskh", "Display"]);
    }

    #[test]
    fn the_example_draws_the_shadow_strength_picked() {
        // One covered pixel in the middle of a 7 x 7 line, its edge a pixel around it.
        let mut cover = vec![0u8; 49];
        cover[3 * 7 + 3] = 255;
        let line = Line::from_cover(cover, (7, 7), 0, 5, 7, 12);
        let ask = |shadow| Ask { text: "x".into(), family: "Cairo", px: 12, weight: 400, colour: TEXT, shadow };
        let alpha = |shadow, x: usize, y: usize| picture(&ask(shadow), &line).pixels()[y * 7 + x].a();
        // The letter itself, whatever the edge.
        for s in [Shadow::Off, Shadow::Soft, Shadow::Strong] {
            assert_eq!(alpha(s, 3, 3), 255, "{s:?}");
        }
        // Beside it: nothing without the edge, the edge of before (70 %) when soft,
        // darker when strong.
        assert_eq!(alpha(Shadow::Off, 2, 3), 0);
        assert_eq!(alpha(Shadow::Soft, 2, 3), (0.7_f32 * 255.0).round() as u8);
        assert!(alpha(Shadow::Strong, 2, 3) > alpha(Shadow::Soft, 2, 3));
        // Strong also drops a pixel down and right, past the soft edge's reach.
        assert_eq!(alpha(Shadow::Soft, 5, 5), 0);
        assert!(alpha(Shadow::Strong, 5, 5) > 0);
        assert_eq!(alpha(Shadow::Strong, 1, 1), 0, "nothing up and left");
    }

    #[test]
    fn the_more_options_can_be_set_only_where_the_menu_file_can_be_written() {
        let bold = More { weight: Weight::Bold, shadow: Shadow::Strong };
        let seen = |read, folder| Seen { read, folder, ..Seen::default() };
        assert_eq!(seen(Some(bold), true).more(), Some(bold), "the file's own");
        assert_eq!(seen(None, true).more(), Some(More::default()), "a folder, no file yet");
        assert_eq!(seen(None, false).more(), None, "no folder: nothing to write into");
    }

    #[test]
    fn more_text_options_open_for_a_set_option_or_a_row_sought_and_otherwise_stay_as_left() {
        // Nothing set, nothing sought, never touched: folded.
        assert_eq!(fold(None, false, false), None);
        // An option set: open the first time; closed by hand, it stays closed.
        assert_eq!(fold(None, true, false), Some(true));
        assert_eq!(fold(Some(false), true, false), Some(false));
        // A row the palette or a tip leads to: open, however it was left.
        assert_eq!(fold(Some(false), false, true), Some(true));
        assert_eq!(fold(None, false, true), Some(true));
        // Opened by hand: open.
        assert_eq!(fold(Some(true), false, false), Some(true));
        // The rows it opens for are its own.
        let src = include_str!("language.rs");
        for title in MORE_ROWS {
            assert!(src.contains(&format!("setting(ui, \"{title}\"")), "{title}");
        }
    }

    #[test]
    fn the_page_words_are_short() {
        for about in [NOTE, FONT_ABOUT, FONT_ABOUT_NONE, SHADOW_ABOUT, WEIGHT_ABOUT, MORE_NEEDS_START, NAMES_ABOUT] {
            assert!(about.chars().count() <= 120, "{about}");
        }
        for row in [FONT_ABOUT, FONT_ABOUT_NONE, SHADOW_ABOUT, WEIGHT_ABOUT, MORE_NEEDS_START, NAMES_ABOUT] {
            assert!(row.chars().count() <= 60, "{row}");
        }
        assert!(PACK_QUESTION.chars().count() <= 120);
    }
}
