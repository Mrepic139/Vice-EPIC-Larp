//! The top of the Play page in Glass: the hero (the living skyline and the
//! player's dashboard over it, `hero`), then a
//! band of two grouped lists, what a start needs at the left and how the
//! next run is set at the right; and the game folder as one row. Every
//! word and figure is the launcher's own, as Classic's Play page says it.

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::super::theme::mono;
use super::super::modwatch::Act;
use super::super::{App, Page, anim, pages, pick_folder, short_console, short_controls, widgets as classic};
use super::tokens::*;
use super::widgets::{self as glass, Status};
use crate::config;
use crate::fmt;
use crate::ready::Level;
use crate::readysum::{Fix, Shaders, Summary};
use classic::Icon;

/// The grid's gutter: 12 columns with 24 px between.
pub const GRID_GUTTER: f32 = 24.0;

/// The width of `n` of the grid's 12 columns in `width`.
pub fn span(width: f32, n: usize) -> f32 {
    let col = (width - 11.0 * GRID_GUTTER) / 12.0;
    col * n as f32 + GRID_GUTTER * (n.max(1) - 1) as f32
}

/// The status a check's level reads as.
pub fn status_of(level: Level) -> Status {
    match level {
        Level::Bad => Status::Problem,
        Level::Warn | Level::Note => Status::NeedsCheck,
        Level::Ok => Status::Ready,
    }
}

/// A row of the Ready list.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadyRow {
    pub icon: Icon,
    pub title: &'static str,
    pub detail: String,
    /// Everything it says, for its hover (empty: the detail is all).
    pub more: String,
    pub status: Status,
    pub fix: Option<Fix>,
    /// The section below it opens on (by its title).
    pub jump: Option<&'static str>,
}

/// Where the game folder stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    None,
    Missing,
    Found,
}

/// How many of the summary's items the list shows.
pub const ITEMS_SHOWN: usize = 4;

/// The Ready list: the game folder, ViceLarp's own files, then what the
/// ready check and the shaders say (worst first), as the hero's summary
/// has them. `summary` is `None` while the checks are made.
pub fn ready_rows(folder: Folder, larp_ok: bool, summary: Option<&Summary>) -> Vec<ReadyRow> {
    let row = |icon, title, detail: &str, status, jump| ReadyRow {
        icon,
        title,
        detail: detail.to_owned(),
        more: String::new(),
        status,
        fix: None,
        jump,
    };
    let mut rows = vec![match folder {
        Folder::Found => row(Icon::Folder, "Game folder", "game_scarlett_master.exe found", Status::Ready, Some("Game folder")),
        Folder::Missing => row(Icon::Folder, "Game folder", "game_scarlett_master.exe is not there", Status::Problem, Some("Game folder")),
        Folder::None => row(Icon::Folder, "Game folder", "No folder picked yet", Status::Problem, Some("Game folder")),
    }];
    rows.push(if larp_ok {
        row(Icon::Tools, "ViceLarp", "bin\\larp.exe in place", Status::Ready, None)
    } else {
        row(Icon::Tools, "ViceLarp", "bin\\larp.exe is missing: keep ViceLarp.exe in the Larp folder", Status::Problem, None)
    });
    if folder != Folder::Found || !larp_ok {
        return rows;
    }
    let Some(s) = summary else {
        rows.push(row(Icon::Shield, "Ready check", "Checking what a start needs…", Status::NeedsCheck, None));
        return rows;
    };
    if s.clear() {
        rows.push(row(Icon::Shield, "Ready check", &s.clear_line(), Status::Ready, Some("Ready check")));
        return rows;
    }
    for item in s.items.iter().take(ITEMS_SHOWN) {
        let shaders = item.title == "Shaders";
        // The column is narrow: "not checked" says it all there, and the
        // whole line is the row's hover text.
        let (detail, more) = if shaders && s.shaders == Shaders::NotChecked {
            ("Not checked yet".to_owned(), item.line.clone())
        } else {
            (item.line.clone(), item.detail.clone())
        };
        rows.push(ReadyRow {
            icon: if shaders { Icon::Chip } else { Icon::Shield },
            title: item.title,
            detail,
            more,
            status: status_of(item.level),
            fix: item.fix,
            jump: Some(if shaders { "Shaders" } else { "Ready check" }),
        });
    }
    if s.shaders == Shaders::Ready {
        rows.push(row(Icon::Chip, "Shaders", "Prepared for this build and driver", Status::Ready, Some("Shaders")));
    }
    let more = s.items.len().saturating_sub(ITEMS_SHOWN);
    let passed = match s.passed {
        0 => String::new(),
        1 => "1 check passes".to_owned(),
        n => format!("{n} checks pass"),
    };
    let words = match (more, passed.is_empty()) {
        (0, true) => None,
        (0, false) => Some(passed),
        (m, true) => Some(format!("{m} more below")),
        (m, false) => Some(format!("{passed} · {m} more below")),
    };
    if let Some(words) = words {
        let status = if more > 0 { Status::NeedsCheck } else { Status::Ready };
        rows.push(row(Icon::Check, "The other checks", &words, status, Some("Ready check")));
    }
    rows
}

/// The hero's chip: "Ready", or how many rows of the Ready list (and the
/// mods row, `mods_look`'s words when it wants a look) need a look or have
/// a problem, each named in its hover. Beside "Ready to play", a bare
/// "Needs check" read as if the two disagreed.
pub fn hero_chip(rows: &[ReadyRow], mods_look: Option<&str>) -> (String, String) {
    let mut named: Vec<String> =
        rows.iter().filter(|r| r.status != Status::Ready).map(|r| format!("{}: {}", r.title, r.detail)).collect();
    if let Some(words) = mods_look {
        named.push(format!("Mods: {words}"));
    }
    let problems = rows.iter().filter(|r| r.status == Status::Problem).count();
    let words = match (problems, named.len()) {
        (0, 0) => "Ready".to_owned(),
        (0, 1) => "1 thing to check".to_owned(),
        (0, n) => format!("{n} things to check"),
        (1, _) => "1 problem".to_owned(),
        (p, _) => format!("{p} problems"),
    };
    (words, named.join("\n"))
}

/// The worst status of `rows` (Ready for none).
pub fn worst(rows: &[ReadyRow]) -> Status {
    let rank = |s: Status| match s {
        Status::Ready => 0,
        Status::NeedsCheck => 1,
        Status::Problem => 2,
    };
    rows.iter().map(|r| r.status).max_by_key(|s| rank(*s)).unwrap_or(Status::Ready)
}

/// `text` cut in the middle to at most `max` characters, with an
/// ellipsis where it was cut: a path keeps its drive and its last folder.
pub fn middle(text: &str, max: usize) -> std::borrow::Cow<'_, str> {
    let n = text.chars().count();
    if n <= max || max < 5 {
        return text.into();
    }
    let keep = max - 1;
    let head = keep / 2;
    let tail = keep - head;
    let mut s: String = text.chars().take(head).collect();
    s.push('…');
    s.extend(text.chars().skip(n - tail));
    s.into()
}

/// Asks the section titled `title` to be scrolled to on the next frame.
/// Where a row of Your setup goes when clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Goes {
    /// Another page.
    Page(Page),
    /// A card of this page, by its title.
    Card(&'static str),
}

/// Your setup's rows: each one's name and where its setting is. The console
/// profile is set in This session, on this page; Graphics' own "Profile" is
/// the performance profile, another thing.
const SETUP_GOES: [(&str, Goes); 4] = [
    ("Console profile", Goes::Card("This session")),
    ("Controls", Goes::Page(Page::Controls)),
    ("Upscaler", Goes::Page(Page::Graphics)),
    ("Frame gen", Goes::Page(Page::Graphics)),
];

pub fn jump_to(ctx: &egui::Context, title: &str) {
    ctx.data_mut(|d| d.insert_temp(jump_id(), std::sync::Arc::<str>::from(title)));
    ctx.request_repaint();
}

/// Whether the section titled `title` is being jumped to.
pub fn jumping_to(ctx: &egui::Context, title: &str) -> bool {
    ctx.data(|d| d.get_temp::<std::sync::Arc<str>>(jump_id())).as_deref() == Some(title)
}

fn jump_id() -> egui::Id {
    egui::Id::unique("g-jump")
}

/// Called where a section titled `title` starts: scrolls it under the top
/// bar if it was asked for.
pub fn land(ui: &Ui, title: &str) {
    super::bench::section(ui.ctx(), title, ui.cursor().top());
    if !jumping_to(ui.ctx(), title) {
        return;
    }
    ui.ctx().data_mut(|d| d.remove::<std::sync::Arc<str>>(jump_id()));
    let at = ui.cursor().min;
    let rect = Rect::from_min_size(pos2(at.x, at.y - TOP_BAR_H - 12.0), vec2(1.0, 1.0));
    let animation = if anim::reduced(ui.ctx()) {
        egui::style::ScrollAnimation::none()
    } else {
        egui::style::ScrollAnimation::default()
    };
    ui.scroll_to_rect_animation(rect, Some(Align::TOP), animation);
}

impl App {
    /// The hero in Glass: the skyline, 320 high, with its words and the
    /// status (Play is the bar's); then the band of the Ready list and the
    /// setup list.
    pub(in crate::ui) fn glass_hero(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let frame_gen = self.fg_spec();
        let moving = self.moving_percent();
        let summary = (self.ready() && moving.is_none()).then(|| self.ready_summary(ui.input(|i| i.time))).flatten();
        let folder = match self.settings.game_exe() {
            Some(exe) if exe.is_file() => Folder::Found,
            Some(_) => Folder::Missing,
            None => Folder::None,
        };
        let rows = ready_rows(folder, self.paths.larp_exe.is_file(), summary.as_ref());
        // Autopilot for mods: a mod that came on before a crash or a slower
        // run, last in the list (`ui/modwatch.rs`).
        let mods_row = self.modwatch_row();
        let mut status = worst(&rows);
        if mods_row.as_ref().is_some_and(|m| m.wants_look) && status == Status::Ready {
            status = Status::NeedsCheck;
        }
        let sweeping = self.detect_busy() && !self.game_ok();
        let scanned = self.detect_scanned();

        // The hero: the skyline, with what the game's state is at its
        // foot (its own words); over it, the status, and how far a sweep or
        // a move is.
        let rect = self.hero_dashboard(ui);
        let (title, detail) = self.hero_words();
        // Frame generation past the display: the line under the title is
        // amber and opens the ways that fit it, as the bar's does.
        let past_hz = self.past_screen_hz();
        let past_hz = past_hz.filter(|_| detail == self.pace_words());
        let inner = rect.shrink2(vec2(28.0, 24.0));
        // A child that leaves the page's cursor under the hero.
        let mut over = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        {
            let ui = &mut over;
            ui.spacing_mut().item_spacing.y = 8.0;
            let mods_look = mods_row.as_ref().filter(|m| m.wants_look).map(|m| m.detail.as_str());
            let (chip, named) = hero_chip(&rows, mods_look);
            let chip = glass::chip(ui, &chip, status.colour(), true);
            if !named.is_empty() {
                chip.on_hover_text(named);
            }
            // What the game's state is, over the scene's shade (`hero`).
            ui.add_space(2.0);
            ui.label(RichText::new(title).font(strong(TITLE)).color(TEXT));
            ui.add_space(-6.0);
            match past_hz {
                Some(hz) => {
                    let said = ui.add(
                        egui::Label::new(RichText::new(detail.as_str()).font(body(FOOTNOTE)).color(SODIUM))
                            .sense(Sense::click()),
                    );
                    if said.hovered() {
                        ui.painter().hline(said.rect.x_range(), said.rect.bottom() + 1.0, Stroke::new(1.0, fade(SODIUM, 0.6)));
                    }
                    let said = said
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(super::super::fgrow::past_link_words(&detail, hz));
                    if said.clicked() {
                        let ctx = ui.ctx().clone();
                        self.go(Page::Graphics, &ctx);
                        jump_to(&ctx, super::super::fgrow::FG_SECTION);
                    }
                }
                None => {
                    ui.label(RichText::new(detail).font(body(FOOTNOTE)).color(super::hero::SOFT));
                }
            }
            let w = inner.width().min(420.0);
            if let Some(pct) = moving {
                pages::progress(ui, w, pct);
            } else if sweeping {
                let text = if scanned > 0 {
                    format!("Scanning your drives for the game… {} folders", fmt::count(scanned as u64))
                } else {
                    "Scanning your drives for the game…".to_owned()
                };
                classic::scan_line(ui, w);
                ui.label(RichText::new(text).font(body(FOOTNOTE)).color(TEXT));
            }
        }
        ui.add_space(glass::SECTION_GAP);

        // The band: Ready at the left, the setup at the right.
        let width = ui.available_width();
        let wide = width >= 760.0;
        let col = if wide { span(width, 6) } else { width };
        let mut fix = None;
        let mut go = None;
        let blocked = self.fix_blocked();
        let upscaler = match self.settings.upscaler.as_str() {
            "" => "From F10".to_owned(),
            u => config::label(config::UPSCALERS, u),
        };
        let values = [short_console(&self.settings.console).to_owned(), short_controls(&self.settings.controls).to_owned(), upscaler, frame_gen];
        let icons = [Icon::Display, Icon::Pad, Icon::Spark, Icon::Bolt];
        let mut mods_act = None;
        let ready_list = |ui: &mut Ui, fix: &mut Option<Fix>, mods_act: &mut Option<Act>| {
            glass::section_head(ui, "Ready", "What a start needs, checked before you play", |_| {});
            glass::group(ui, |ui| {
                for (i, r) in rows.iter().enumerate() {
                    if i > 0 {
                        glass::icon_divider(ui);
                    }
                    let tint = r.status.colour();
                    let response = glass::icon_row(ui, ("ready", i), r.icon, tint, r.title, &r.detail, r.jump.is_some(), |ui| {
                        match r.fix {
                            Some(f) => {
                                let why = blocked.of(f);
                                let b = glass::button(ui, None, f.words(), r.status == Status::Problem, why.is_none(), false, 0.0);
                                let b = match (why, f) {
                                    (Some(why), _) => b.on_hover_text(why),
                                    (None, Fix::Get(g)) => b.on_hover_text(pages::fetch_tip(g)),
                                    (None, _) => b,
                                };
                                if b.clicked() {
                                    *fix = Some(f);
                                }
                            }
                            None => {
                                glass::status_chip(ui, r.status);
                            }
                        }
                    });
                    let response = if r.more.is_empty() { response } else { response.on_hover_text(r.more.as_str()) };
                    if response.clicked()
                        && let Some(to) = r.jump
                    {
                        jump_to(ui.ctx(), to);
                    }
                }
                if let Some(m) = &mods_row {
                    glass::icon_divider(ui);
                    let look = if m.wants_look { Status::NeedsCheck } else { Status::Ready };
                    let response = glass::icon_row(ui, ("ready", rows.len()), Icon::Spark, look.colour(), "Mods", &m.detail, true, |ui| {
                        if glass::button(ui, None, &m.button, false, true, false, 0.0).clicked() {
                            *mods_act = Some(m.act);
                        }
                    });
                    let response = if m.more.is_empty() { response } else { response.on_hover_text(m.more.as_str()) };
                    if response.clicked() && mods_act.is_none() {
                        *mods_act = Some(Act::Show);
                    }
                }
            });
        };
        let setup_list = |ui: &mut Ui, go: &mut Option<Page>| {
            glass::section_head(ui, "Your setup", "How the next run is set; each opens where it is set", |_| {});
            glass::group(ui, |ui| {
                for (i, ((label, goes), (icon, value))) in SETUP_GOES.iter().zip(icons.iter().zip(&values)).enumerate() {
                    if i > 0 {
                        glass::icon_divider(ui);
                    }
                    let response = glass::icon_row(ui, ("setup", i), *icon, TIDE, label, "", true, |ui| {
                        ui.add(egui::Label::new(RichText::new(value.as_str()).font(body(BODY)).color(TEXT_2)).truncate());
                    });
                    if response.clicked() {
                        match goes {
                            Goes::Page(page) => *go = Some(*page),
                            Goes::Card(title) => jump_to(ui.ctx(), title),
                        }
                    }
                }
            });
        };
        anim::entering(ui, |ui, _| {
            if wide {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GRID_GUTTER;
                    ui.allocate_ui_with_layout(vec2(col, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(col);
                        ready_list(ui, &mut fix, &mut mods_act);
                    });
                    ui.allocate_ui_with_layout(vec2(col, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(col);
                        setup_list(ui, &mut go);
                    });
                });
            } else {
                ready_list(ui, &mut fix, &mut mods_act);
                ui.add_space(glass::SECTION_GAP);
                setup_list(ui, &mut go);
            }
        });
        ui.add_space(glass::SECTION_GAP);
        if let Some(f) = fix {
            self.apply_fix(&ctx, f);
        }
        if let Some(act) = mods_act {
            self.modwatch_act(&ctx, act);
        }
        if let Some(page) = go {
            self.go(page, &ctx);
        }
    }

    /// The game folder in Glass: one row, the path in mono cut in the
    /// middle (whole on hover, a click edits it), Auto-detect and Browse
    /// at its right; what was found under it.
    pub(in crate::ui) fn glass_game_folder(&mut self, ui: &mut Ui) {
        let editing_id = egui::Id::unique("g-folder-edit");
        let mut editing: bool = ui.ctx().data(|d| d.get_temp(editing_id)).unwrap_or(false);
        let found = self.settings.game_exe().map(|exe| exe.is_file());
        glass::card_with(ui, "Game folder", |_| {}, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(ROW_MIN_H);
                ui.spacing_mut().item_spacing.x = 12.0;
                let tint = if found == Some(true) { SIGNAL } else { ALERT };
                let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                glass::icon_tile(ui.painter(), r, Icon::Folder, tint);
                let room = (ui.available_width() - 236.0).max(160.0);
                let font = mono(13.0);
                if editing {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.settings.game_dir)
                            .desired_width(room)
                            .font(font)
                            .margin(vec2(10.0, 7.0))
                            .hint_text("D:\\Games\\...\\Content"),
                    );
                    if !edit.has_focus() && !edit.lost_focus() && !edit.gained_focus() {
                        edit.request_focus();
                    }
                    if edit.lost_focus() {
                        self.settings.game_dir = self.settings.game_dir.trim().trim_matches('"').to_owned();
                        editing = false;
                    }
                } else {
                    let path = self.settings.game_dir.as_str();
                    let fits = (room / (13.0 * 0.6)).floor() as usize;
                    let (shown, ink) = if path.is_empty() { ("No folder picked yet".into(), TEXT_3) } else { (middle(path, fits), TEXT) };
                    let response = ui
                        .allocate_ui_with_layout(vec2(room, 30.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_width(room);
                            ui.add(
                                egui::Label::new(RichText::new(shown).font(mono(13.0)).color(ink))
                                    .sense(Sense::click())
                                    .truncate(),
                            )
                        })
                        .inner
                        .on_hover_cursor(egui::CursorIcon::Text)
                        .on_hover_text(if path.is_empty() { "Click to type the folder" } else { path });
                    glass::focus_ring(ui, &response, response.rect.expand(2.0), 6.0);
                    if response.clicked() {
                        editing = true;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if glass::button(ui, None, "Browse…", true, true, false, 0.0)
                        .on_hover_text("Pick the folder in a dialog")
                        .clicked()
                        && let Some(dir) = pick_folder()
                    {
                        self.settings.game_dir = dir.to_string_lossy().into_owned();
                    }
                    let scanning = self.detect_busy();
                    if glass::button(ui, None, "Auto-detect", false, !scanning, false, 0.0)
                        .on_hover_text("Sweep every drive for the game and pick it for you")
                        .clicked()
                    {
                        self.start_detect();
                    }
                });
            });
            self.detect_strip(ui);
            glass::icon_divider(ui);
            // The folder is the row above: the line names the file only.
            let exe = self.settings.game_exe();
            let name = exe.as_deref().and_then(|e| e.file_name()).map(|n| n.to_string_lossy().into_owned());
            let (status, words) = match (&exe, name) {
                (Some(exe), Some(name)) if exe.is_file() => (Status::Ready, format!("Found {name} in this folder")),
                (Some(_), Some(name)) => (Status::Problem, format!("{name} is not in this folder")),
                (Some(exe), None) => (Status::Problem, format!("{} is not there", exe.display())),
                (None, _) => (Status::Problem, "No folder picked yet".to_owned()),
            };
            status_line(ui, status, &words);
            if !self.paths.larp_exe.is_file() {
                glass::icon_divider(ui);
                status_line(
                    ui,
                    Status::Problem,
                    &format!("{} is missing: keep ViceLarp.exe in the Larp folder next to bin\\", self.paths.larp_exe.display()),
                );
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(editing_id, editing));
    }
}

/// A line under a row: its chip, then what it says.
fn status_line(ui: &mut Ui, status: Status, words: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.add_space(40.0);
        glass::status_chip(ui, status);
        ui.add(egui::Label::new(RichText::new(words).font(body(FOOTNOTE)).color(TEXT_2)).truncate());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readysum;

    #[test]
    fn each_setup_row_goes_where_its_setting_is() {
        // The console profile is set in This session on this page, not on
        // Graphics (whose own "Profile" is the performance profile).
        assert_eq!(SETUP_GOES[0], ("Console profile", Goes::Card("This session")));
        assert_eq!(SETUP_GOES[1], ("Controls", Goes::Page(Page::Controls)));
        assert_eq!(SETUP_GOES[2], ("Upscaler", Goes::Page(Page::Graphics)));
        assert_eq!(SETUP_GOES[3], ("Frame gen", Goes::Page(Page::Graphics)));
    }

    #[test]
    fn the_grid_has_twelve_columns_and_24_px_gutters() {
        assert!((span(1040.0, 12) - 1040.0).abs() < 1e-3);
        assert!((span(1040.0, 6) * 2.0 + GRID_GUTTER - 1040.0).abs() < 1e-3);
        assert!((span(1040.0, 3) * 4.0 + 3.0 * GRID_GUTTER - 1040.0).abs() < 1e-3);
    }

    #[test]
    fn a_long_path_is_cut_in_the_middle() {
        let p = "D:\\Games\\Some Store\\Some Game\\Content";
        assert_eq!(middle(p, 100), p);
        let cut = middle(p, 20);
        assert_eq!(cut.chars().count(), 20);
        assert!(cut.starts_with("D:\\Games\\"));
        assert!(cut.ends_with("Content"));
        assert!(cut.contains('…'));
        assert_eq!(middle("short", 3), "short");
    }

    #[test]
    fn the_ready_list_says_what_is_missing_first_and_nothing_more() {
        let rows = ready_rows(Folder::None, true, None);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].status, Status::Problem);
        assert_eq!(rows[1].status, Status::Ready);
        assert_eq!(worst(&rows), Status::Problem);
        let rows = ready_rows(Folder::Found, false, None);
        assert_eq!(rows[1].status, Status::Problem);
    }

    #[test]
    fn the_ready_list_reads_the_summary() {
        let rows = ready_rows(Folder::Found, true, None);
        assert_eq!(rows[2].title, "Ready check");
        assert_eq!(rows[2].status, Status::NeedsCheck);

        let clear = readysum::summarize(&[], Shaders::Ready, false);
        let rows = ready_rows(Folder::Found, true, Some(&clear));
        assert_eq!(rows.len(), 3);
        assert_eq!(worst(&rows), Status::Ready);

        let never = readysum::summarize(&[], Shaders::Never, false);
        let rows = ready_rows(Folder::Found, true, Some(&never));
        let shaders = rows.iter().find(|r| r.title == "Shaders").expect("a shaders row");
        assert_eq!(shaders.status, Status::NeedsCheck);
        assert_eq!(shaders.fix, Some(Fix::Prepare));
        assert_eq!(shaders.jump, Some("Shaders"));

        // Not checked: a short line in the narrow column, the whole one on hover.
        let unchecked = readysum::summarize(&[], Shaders::NotChecked, false);
        let rows = ready_rows(Folder::Found, true, Some(&unchecked));
        let shaders = rows.iter().find(|r| r.title == "Shaders").expect("a shaders row");
        assert_eq!(shaders.detail, "Not checked yet");
        assert!(shaders.more.contains("build and driver"), "{}", shaders.more);
        assert_eq!(shaders.fix, Some(Fix::CheckShaders));
    }

    #[test]
    fn the_hero_chip_counts_what_wants_a_look_and_names_it_on_hover() {
        let clear = readysum::summarize(&[], Shaders::Ready, false);
        let rows = ready_rows(Folder::Found, true, Some(&clear));
        assert_eq!(hero_chip(&rows, None), ("Ready".to_owned(), String::new()));
        let unchecked = readysum::summarize(&[], Shaders::NotChecked, false);
        let rows = ready_rows(Folder::Found, true, Some(&unchecked));
        let (words, named) = hero_chip(&rows, None);
        assert_eq!(words, "1 thing to check");
        assert_eq!(named, "Shaders: Not checked yet");
        let (words, named) = hero_chip(&rows, Some("Kerosene came on before a crash"));
        assert_eq!(words, "2 things to check");
        assert!(named.ends_with("\nMods: Kerosene came on before a crash"), "{named}");
        let rows = ready_rows(Folder::None, true, None);
        assert_eq!(hero_chip(&rows, None).0, "1 problem");
    }

    #[test]
    fn levels_read_as_the_three_statuses() {
        assert_eq!(status_of(Level::Ok), Status::Ready);
        assert_eq!(status_of(Level::Note), Status::NeedsCheck);
        assert_eq!(status_of(Level::Warn), Status::NeedsCheck);
        assert_eq!(status_of(Level::Bad), Status::Problem);
    }
}
