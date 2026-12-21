//! The command palette (Ctrl+K) and the shortcut sheet (F1 or Shift+/):
//! one box that finds a page, any option row of the pages (by its name, as
//! the page writes it) or an action, and a sheet listing every key the
//! launcher answers. Both float over either look and close on Escape.
//!
//! The option rows are read from the pages' own source as it was built
//! (`setting(ui, "Name", ...)` and the section around it), so a row added
//! to a page is found without a list kept by hand. Picking one goes to its
//! page, scrolls the row into view and lights it for a moment
//! ([`found_row`]). The same index answers Glass's search box on the
//! Graphics page ([`filter_out`], [`section_hidden`]).

use std::sync::OnceLock;

use eframe::egui::{self, Align, Align2, Color32, Id, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::theme::*;
use super::widgets::{self, Icon};
use super::{App, PAGES, Page, anim, glass, page_keys};
use crate::motion;

// ------------------------------------------------------------- the index ---

/// What an entry of the palette does.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Page(Page),
    /// An option row: its page and its name as the row writes it.
    Row(Page, String),
    Act(Act),
}

/// The palette's actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Play,
    SafeMode,
    CheckUpdates,
    OpenLogs,
    OpenGame,
    OpenViceLarp,
    BackUpSaves,
    BackUpSettings,
    SwitchLook,
    Shortcuts,
    AllUpdates,
    CopySetup,
}

/// The actions, with what they are called and the key that also does it.
pub const ACTIONS: [(Act, &str, &str, &str); 12] = [
    (Act::Play, "Play", "Start the game", "F5"),
    (Act::SafeMode, "Start in safe mode", "Every mod off and plain graphics, this start only", ""),
    (Act::CheckUpdates, "Check GitHub for updates", "Reads the newest build (Tools page)", ""),
    (Act::OpenLogs, "Open logs folder", "logs\\ in Windows Explorer", ""),
    (Act::OpenGame, "Open game folder", "The game's folder in Windows Explorer", ""),
    (Act::OpenViceLarp, "Open ViceLarp folder", "The folder ViceLarp.exe is in", ""),
    (Act::BackUpSaves, "Back up saves now", "Copies the game's saves into save-backups\\", ""),
    (Act::BackUpSettings, "Back up my settings", "Every .ini of ViceLarp into settings-backups\\", ""),
    (Act::SwitchLook, "Switch look", "Glass or Classic", ""),
    (Act::Shortcuts, "Keyboard shortcuts", "Every key the launcher answers", "F1"),
    (Act::AllUpdates, "All updates", "What changed in each ViceLarp build, newest first", ""),
    (Act::CopySetup, "Copy my setup", "Build, card and settings as text, for a post or a report", ""),
];

/// One entry: its name, a line under it, and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub label: String,
    pub detail: String,
    pub target: Target,
    pub keys: &'static str,
    /// Extra words it is found by (the row's section and its line).
    pub also: String,
}

/// An option row read from a page's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub page: Page,
    pub section: String,
    pub title: String,
    pub about: String,
}

/// The files the option rows are read from.
const SOURCES: [&str; 12] = [
    include_str!("pages.rs"),
    include_str!("holdrow.rs"),
    include_str!("perfprofile.rs"),
    include_str!("potato.rs"),
    include_str!("prepcard.rs"),
    include_str!("updates.rs"),
    include_str!("updates/repair.rs"),
    include_str!("phonemap.rs"),
    include_str!("problems.rs"),
    include_str!("autopilot.rs"),
    include_str!("language.rs"),
    include_str!("qol.rs"),
];

/// The page a function of the sources draws on (None: not indexed).
fn page_of_fn(name: &str) -> Option<Page> {
    Some(match name {
        "graphics_page" | "amd_fsr_card" | "hold_row" | "profile_bar" | "potato_card" => Page::Graphics,
        "controls_page" | "glass_play_with" => Page::Controls,
        "tools_page" | "updates_card" | "glass_updates_card" | "github_row" | "autopilot_card" | "look_row"
        | "problems_card" | "settings_backups_card" | "look_extras" | "build_channel_row" | "repair_rows" => Page::Tools,
        tools if tools.starts_with("tools_") => Page::Tools,
        "play_page" | "prep_card" | "mods_card" | "phone_map_card" => Page::Play,
        "language_page" | "language_choice" | "game_text_card" | "text_options" => Page::Language,
        _ => return None,
    })
}

/// A Rust string literal starting at `s[0] == '"'`: its text, unescaped,
/// and the bytes it takes in the source.
fn literal_at(s: &str) -> Option<(String, usize)> {
    let body = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut it = body.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, i + 2)),
            '\\' => match it.next()?.1 {
                'n' => out.push(' '),
                '\n' => {
                    // A line continuation: the next line's indent goes.
                    while let Some((_, c)) = it.clone().next() {
                        if !c.is_whitespace() {
                            break;
                        }
                        it.next();
                    }
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

fn literal(s: &str) -> Option<String> {
    literal_at(s).map(|(t, _)| t)
}

/// The arguments after a call's `(` up to the first literal, if the only
/// things before it are `ui`, `,`, an `Icon::X` and blanks: the literal,
/// and what follows it.
fn first_literal_arg(after: &str, skip_icon: bool) -> Option<String> {
    first_literal_with_rest(after, skip_icon).map(|(t, _)| t)
}

fn first_literal_with_rest(after: &str, skip_icon: bool) -> Option<(String, &str)> {
    let mut rest = after.trim_start().strip_prefix("ui")?.trim_start().strip_prefix(',')?.trim_start();
    if skip_icon {
        let icon = rest.strip_prefix("Icon::")?;
        let end = icon.find(|c: char| !c.is_alphanumeric())?;
        rest = icon[end..].trim_start().strip_prefix(',')?.trim_start();
    }
    let (text, used) = literal_at(rest)?;
    Some((text, &rest[used..]))
}

/// The literal after the first one (a row's line), when it is one.
fn second_literal_arg(after: &str) -> Option<String> {
    let (_, rest) = first_literal_with_rest(after, false)?;
    literal(rest.trim_start().strip_prefix(',')?.trim_start())
}

fn word_start(src: &str, at: usize) -> bool {
    at == 0 || !src.as_bytes()[at - 1].is_ascii_alphanumeric() && src.as_bytes()[at - 1] != b'_'
}

/// Every option row in `src`: the function it is drawn in decides the
/// page, the last section (`card(ui, Icon::X, "Name"`) before it in that
/// function its section.
pub fn rows_in(src: &str) -> Vec<Row> {
    let mut out = Vec::new();
    let mut page = None;
    let mut section = String::new();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        if rest.starts_with("fn ") && word_start(src, i) {
            let name: String = rest[3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            page = page_of_fn(&name);
            section.clear();
            i += 3 + name.len();
            continue;
        }
        if let Some(p) = page {
            for (call, icon) in [("card(", true), ("card_with(", true)] {
                if rest.starts_with(call)
                    && word_start(src, i)
                    && let Some(name) = first_literal_arg(&rest[call.len()..], icon)
                {
                    section = name;
                }
            }
            if rest.starts_with("setting(") && word_start(src, i) {
                let after = &rest["setting(".len()..];
                if let Some(title) = first_literal_arg(after, false)
                    && !out.iter().any(|r: &Row| r.page == p && r.title == title)
                {
                    let about = second_literal_arg(after).unwrap_or_default();
                    out.push(Row { page: p, section: section.clone(), title, about });
                }
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// Every option row of the pages, read once.
pub fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut all: Vec<Row> = Vec::new();
        for src in SOURCES {
            for r in rows_in(src) {
                if !all.iter().any(|a| a.page == r.page && a.title == r.title) {
                    all.push(r);
                }
            }
        }
        all
    })
}

/// The page a row read from the sources is on in the look shown (`glass`):
/// Glass draws the Play page's Mods card on the Mods page.
pub fn row_page(page: Page, title: &str, glass: bool) -> Page {
    if glass && page == Page::Play && title == "Mod Menu (GG Engine)" { Page::Mods } else { page }
}

pub fn page_name(page: Page) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| p.2)
}

/// The palette's whole list: the actions, the pages, then the option rows.
pub fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for (act, label, detail, keys) in ACTIONS {
        out.push(Entry { label: label.to_owned(), detail: detail.to_owned(), target: Target::Act(act), keys, also: "action".into() });
    }
    for (page, _, name, _) in PAGES {
        let keys = page_keys(page);
        out.push(Entry { label: name.to_owned(), detail: "Page".into(), target: Target::Page(page), keys, also: String::new() });
    }
    for r in rows() {
        // A row on Play and on a settings page too is found on the latter.
        if r.page == Page::Play && rows().iter().any(|o| o.page != Page::Play && o.title == r.title) {
            continue;
        }
        let detail = if r.section.is_empty() {
            page_name(r.page).to_owned()
        } else {
            format!("{} · {}", page_name(r.page), r.section)
        };
        out.push(Entry {
            label: r.title.clone(),
            detail,
            target: Target::Row(r.page, r.title.clone()),
            keys: "",
            also: r.about.clone(),
        });
    }
    out
}

// ------------------------------------------------------------- matching ---

/// How well one word of a query matches `text` (higher is better), or None:
/// its letters in order (a subsequence), with more for letters that follow
/// one another, start a word, or start the text; a plain substring scores
/// over any scattered match.
pub fn word_score(word: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = word.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let lower: String = t.iter().collect();
    let needle: String = q.iter().collect();
    if let Some(at) = lower.find(&needle) {
        let at_chars = lower[..at].chars().count();
        let starts = at_chars == 0 || !t[at_chars - 1].is_alphanumeric();
        return Some(1000 - at_chars.min(200) as i32 + if starts { 300 } else { 0 } + if at_chars == 0 { 200 } else { 0 });
    }
    let (mut qi, mut score, mut last) = (0, 0, None::<usize>);
    for (i, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            score += 10;
            if last.is_some_and(|l| l + 1 == i) {
                score += 15;
            }
            if i == 0 || !t[i - 1].is_alphanumeric() {
                score += 20;
            }
            last = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then(|| score - (t.len() as i32) / 8)
}

/// A word's score from which it was found as typed (a substring of the
/// name, the line or the words found by), not letters scattered.
const STRONG: i32 = 400;

/// How well `query` matches an entry: every word must match its name or
/// its line or the words it is also found by; the name counts most.
pub fn score(query: &str, e: &Entry) -> Option<i32> {
    let mut total = 0;
    for word in query.split_whitespace() {
        let best = [
            word_score(word, &e.label).map(|s| s * 3),
            word_score(word, &e.detail),
            word_score(word, &e.also).map(|s| s / 2),
        ]
        .into_iter()
        .flatten()
        .max()?;
        total += best;
    }
    Some(total)
}

/// The entries that match `query`, best first, at most `max`; with no
/// query, the list as it is (actions, then pages).
pub fn rank(entries: &[Entry], query: &str, max: usize) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..entries.len()).filter(|&i| !matches!(entries[i].target, Target::Row(..))).take(max).collect();
    }
    let mut hits: Vec<(i32, usize)> = entries.iter().enumerate().filter_map(|(i, e)| score(query, e).map(|s| (s, i))).collect();
    // When some entries hold every word as typed, letters scattered
    // through others are noise: only the former are shown.
    let strong = STRONG * query.split_whitespace().count() as i32;
    if hits.iter().any(|h| h.0 >= strong) {
        hits.retain(|h| h.0 >= strong);
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().take(max).map(|(_, i)| i).collect()
}

/// The picked line after an arrow key: down is +1, up -1, wrapping round.
pub fn step(sel: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (sel as i64 + delta as i64).rem_euclid(len as i64) as usize
}

// ------------------------------------------------- Graphics search filter ---

/// Whether a row with these words shows for `query`: every word of it is
/// in the row's name, its line or its section (case aside).
pub fn row_matches(query: &str, title: &str, about: &str, section: &str) -> bool {
    let hay = format!("{title} {about} {section}").to_lowercase();
    query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

/// The option rows of `page` that show for `query`.
pub fn matching_rows<'a>(rows: &'a [Row], page: Page, query: &str) -> Vec<&'a Row> {
    rows.iter().filter(|r| r.page == page && row_matches(query, &r.title, &r.about, &r.section)).collect()
}

/// Whether a section of `page` has nothing to show for `query`: it holds
/// rows, and none of them shows. A section the index does not know shows.
pub fn section_empty(rows: &[Row], page: Page, section: &str, query: &str) -> bool {
    let mut of = rows.iter().filter(|r| r.page == page && r.section == section).peekable();
    if of.peek().is_none() {
        return false;
    }
    !of.any(|r| row_matches(query, &r.title, &r.about, &r.section))
}

/// The search typed on the page drawn now, and the section being drawn.
#[derive(Clone, Default)]
struct Filter {
    query: String,
    page: Option<Page>,
    section: String,
}

fn filter_id() -> Id {
    Id::unique("qol-row-filter")
}

/// Every frame, before the page: no search unless the page sets one.
pub fn clear_filter(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Filter>(filter_id()));
}

/// The page's search, for the rows drawn after this.
pub fn set_filter(ctx: &egui::Context, page: Page, query: &str) {
    if query.trim().is_empty() {
        clear_filter(ctx);
        return;
    }
    ctx.data_mut(|d| d.insert_temp(filter_id(), Filter { query: query.to_owned(), page: Some(page), section: String::new() }));
}

fn filter(ctx: &egui::Context) -> Option<Filter> {
    ctx.data(|d| d.get_temp::<Filter>(filter_id()))
}

/// Whether a search is narrowing the rows now.
pub fn filtering(ctx: &egui::Context) -> bool {
    filter(ctx).is_some()
}

/// Whether the row `title` is left out by the search.
pub fn filter_out(ctx: &egui::Context, title: &str, about: &str) -> bool {
    filter(ctx).is_some_and(|f| !row_matches(&f.query, title, about, &f.section))
}

/// Whether the indexed row `title` of the searched page shows (always,
/// with no search).
pub fn row_shown(ctx: &egui::Context, title: &str) -> bool {
    let Some(f) = filter(ctx) else { return true };
    rows().iter().any(|r| Some(r.page) == f.page && r.title == title && row_matches(&f.query, &r.title, &r.about, &r.section))
}

/// Whether the section `title` is left out by the search (every row of it
/// is); as it is drawn, it becomes the section the rows' words include.
pub fn section_hidden(ctx: &egui::Context, title: &str) -> bool {
    let Some(mut f) = filter(ctx) else { return false };
    let Some(page) = f.page else { return false };
    if section_empty(rows(), page, title, &f.query) {
        return true;
    }
    f.section = title.to_owned();
    ctx.data_mut(|d| d.insert_temp(filter_id(), f));
    false
}

// ------------------------------------------------------ jump to a row ---

#[derive(Clone)]
struct Goto {
    title: String,
    /// When it was asked for, and when the row was reached (lit from then).
    asked: f64,
    reached: Option<f64>,
}

fn goto_id() -> Id {
    Id::unique("qol-goto")
}

/// How long a reached row stays lit, and how long an unreached ask waits.
const LIT: f32 = 1.8;
const WAIT: f64 = 3.0;

/// How lit a reached row is `age` seconds after it was reached.
pub fn lit(age: f32) -> f32 {
    1.0 - motion::ease_in(motion::progress(age, LIT))
}

/// Called by every option row after it is drawn, from `top`: the row the
/// palette asked for scrolls into view once and is lit for a moment.
pub fn found_row(ui: &mut egui::Ui, title: &str, top: f32) {
    let ctx = ui.ctx().clone();
    let Some(mut g) = ctx.data(|d| d.get_temp::<Goto>(goto_id())) else { return };
    if g.title != title {
        return;
    }
    let now = anim::now(&ctx);
    let full = ui.max_rect();
    let rect = Rect::from_min_max(pos2(full.left(), top), pos2(full.right(), ui.cursor().min.y.max(top + 24.0)));
    let reached = *g.reached.get_or_insert_with(|| {
        ui.scroll_to_rect(rect, Some(Align::Center));
        now
    });
    let t = lit((now - reached) as f32);
    if t <= 0.0 {
        ctx.data_mut(|d| d.remove::<Goto>(goto_id()));
        return;
    }
    ctx.data_mut(|d| d.insert_temp(goto_id(), g));
    let (accent, radius) = if glass::on() { (glass::tokens::TIDE, glass::tokens::R_CONTROL) } else { (ACCENT, 3.0) };
    let lit_rect = rect.expand2(vec2(6.0, 4.0));
    ui.painter().rect(
        lit_rect,
        radius,
        accent.gamma_multiply(0.10 * t),
        Stroke::new(1.5, accent.gamma_multiply(0.9 * t)),
        egui::StrokeKind::Outside,
    );
    ctx.request_repaint();
}

/// Whether the palette or a tip is leading to the row `title` now.
pub fn going_to(ctx: &egui::Context, title: &str) -> bool {
    ctx.data(|d| d.get_temp::<Goto>(goto_id())).is_some_and(|g| g.title == title)
}

/// Asks for the row `title` to be reached on the page about to be drawn.
pub(super) fn ask_goto(ctx: &egui::Context, title: &str) {
    let now = anim::now(ctx);
    ctx.data_mut(|d| d.insert_temp(goto_id(), Goto { title: title.to_owned(), asked: now, reached: None }));
    ctx.request_repaint();
}

/// An ask whose row was never drawn (a card not shown on this PC) is
/// dropped, so it cannot light the row on a later visit.
fn expire_goto(ctx: &egui::Context) {
    let now = anim::now(ctx);
    if let Some(g) = ctx.data(|d| d.get_temp::<Goto>(goto_id()))
        && g.reached.is_none()
        && now - g.asked > WAIT
    {
        ctx.data_mut(|d| d.remove::<Goto>(goto_id()));
    }
}

// ---------------------------------------------------------- shortcuts ---

/// Every key the launcher answers, as the shortcut sheet lists them.
pub const SHORTCUTS: [(&str, &str); 12] = [
    ("F5", "Play (or Ctrl+Enter)"),
    ("Ctrl+K", "Search pages, settings and actions"),
    ("F1  or  Shift+/", "This list of shortcuts"),
    ("Ctrl+1", "Play page"),
    ("Ctrl+2 … Ctrl+8", "The other pages, in the order they are listed"),
    ("Arrow keys", "Move along the pages; up and down in the search"),
    ("Enter", "Open the picked line of the search"),
    ("Tab  /  Shift+Tab", "Move between controls"),
    ("Space  or  Enter", "Press the control that has the focus"),
    ("Esc", "Close a sheet, a list or a question"),
    ("Ctrl+Z", "Undo the last Graphics change, while its note shows"),
    ("Drop a ViceLarp zip", "Offer to install it, as Tools > Choose a zip… does"),
];

// --------------------------------------------------------------- state ---

/// The palette and the shortcut sheet: which is open, what is typed, and
/// the picked line.
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    pub sel: usize,
    pub focus: bool,
    pub shortcuts: bool,
    entries: Vec<Entry>,
}

impl Palette {
    pub fn show(&mut self) {
        self.open = true;
        self.shortcuts = false;
        self.query.clear();
        self.sel = 0;
        self.focus = true;
        if self.entries.is_empty() {
            self.entries = entries();
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
    }
}

/// The number of lines the palette shows at most.
const LINES: usize = 9;

impl App {
    /// Every frame, over the page: the keys that open the palette and the
    /// shortcut sheet, and either one when open.
    pub(super) fn cmdpal_frame(&mut self, ctx: &egui::Context) {
        expire_goto(ctx);
        // Over another sheet (the key bindings, What's new…), the palette's
        // keys wait for it to close.
        let free = !super::qol::other_sheet_up(ctx);
        let open_palette = free && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
        if open_palette {
            if self.qol.pal.open {
                self.qol.pal.close();
            } else {
                self.qol.pal.show();
            }
            ctx.request_repaint();
        }
        if free && !self.qol.pal.open && !ctx.text_edit_focused() {
            let sheet = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::F1)
                    || i.consume_key(Modifiers::SHIFT, Key::Slash)
                    || i.consume_key(Modifiers::SHIFT, Key::Questionmark)
                    || i.consume_key(Modifiers::NONE, Key::Questionmark)
            });
            if sheet {
                self.qol.pal.shortcuts = !self.qol.pal.shortcuts;
                ctx.request_repaint();
            }
        }
        if self.qol.pal.open {
            if let Some(target) = self.palette_sheet(ctx) {
                self.qol.pal.close();
                self.palette_run(ctx, target);
            }
        } else if self.qol.pal.shortcuts {
            self.shortcut_sheet(ctx);
        }
    }

    /// The palette itself; the entry picked, if one was.
    fn palette_sheet(&mut self, ctx: &egui::Context) -> Option<Target> {
        let pal = &mut self.qol.pal;
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if escape {
            pal.close();
            return None;
        }
        let shown = rank(&pal.entries, &pal.query, LINES);
        pal.sel = pal.sel.min(shown.len().saturating_sub(1));
        if up || down {
            pal.sel = step(pal.sel, if down { 1 } else { -1 }, shown.len());
        }
        if enter {
            return shown.get(pal.sel).map(|&i| pal.entries[i].target.clone());
        }
        let g = glass::on();
        let screen = ctx.content_rect();
        let w = 600.0f32.min(screen.width() - 64.0);
        let area = egui::Modal::default_area(Id::unique("qol-palette"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, (screen.height() * 0.14).max(40.0)));
        let mut picked = None;
        let mut typed = false;
        let modal = egui::Modal::new(Id::unique("qol-palette"))
            .area(area)
            .frame(sheet_frame(g))
            .backdrop_color(backdrop(g))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                let field = ui.add(
                    egui::TextEdit::singleline(&mut pal.query)
                        .hint_text("Search pages, settings and actions")
                        .font(font_body(g, 16.0))
                        .desired_width(f32::INFINITY)
                        .margin(vec2(10.0, 8.0)),
                );
                if pal.focus {
                    field.request_focus();
                    pal.focus = false;
                }
                typed = field.changed();
                ui.add_space(6.0);
                if shown.is_empty() {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Nothing matches").font(font_strong(g, 15.0)).color(ink(g, 1)));
                        ui.label(
                            RichText::new("Try a page name, a setting such as \"frame rate\", or an action such as \"logs\".")
                                .font(font_body(g, 13.0))
                                .color(ink(g, 2)),
                        );
                    });
                    ui.add_space(10.0);
                }
                for (n, &i) in shown.iter().enumerate() {
                    let e = &pal.entries[i];
                    let r = palette_line(ui, e, n == pal.sel, g);
                    if r.hovered() && r.ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        pal.sel = n;
                    }
                    if r.clicked() {
                        picked = Some(e.target.clone());
                    }
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for (k, what) in [("↑ ↓", "move"), ("Enter", "open"), ("Esc", "close")] {
                        ui.label(RichText::new(format!("{k}  {what}")).font(font_body(g, 12.0)).color(ink(g, 3)));
                    }
                });
            });
        if typed {
            pal.sel = 0;
        }
        if picked.is_none() && modal.should_close() {
            pal.close();
        }
        picked
    }

    /// What a picked entry does.
    pub(super) fn palette_run(&mut self, ctx: &egui::Context, target: Target) {
        match target {
            Target::Page(page) => self.go(page, ctx),
            Target::Row(page, title) => {
                let page = row_page(page, &title, glass::on());
                self.go(page, ctx);
                ask_goto(ctx, &title);
            }
            Target::Act(act) => self.act(ctx, act),
        }
    }

    /// The actions of the palette.
    pub(super) fn act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Play => self.start_game(ctx),
            Act::SafeMode => self.launch_safe(ctx),
            Act::CheckUpdates => {
                self.go(Page::Tools, ctx);
                self.palette_check_github();
            }
            Act::OpenLogs => {
                let dir = self.paths.logs();
                let _ = std::fs::create_dir_all(&dir);
                crate::run::open(&dir);
            }
            Act::OpenGame => match crate::config::clean_path(&self.settings.game_dir) {
                Some(dir) => crate::run::open(std::path::Path::new(&dir)),
                None => self.toast(ctx, Icon::Info, WEAK, "No game folder picked yet: pick it on the Play page."),
            },
            Act::OpenViceLarp => crate::run::open(&self.paths.root),
            Act::BackUpSaves => self.back_up_saves_now(ctx),
            Act::BackUpSettings => self.back_up_settings(ctx),
            Act::SwitchLook => {
                self.settings.look = match self.settings.look {
                    crate::config::Look::Glass => crate::config::Look::Classic,
                    crate::config::Look::Classic => crate::config::Look::Glass,
                };
            }
            Act::Shortcuts => self.qol.pal.shortcuts = true,
            Act::AllUpdates => self.show_all_updates(ctx),
            Act::CopySetup => self.copy_setup(ctx),
        }
        ctx.request_repaint();
    }

    /// "Back up saves now", as the Tools page's button does it.
    pub(super) fn back_up_saves_now(&mut self, ctx: &egui::Context) {
        if self.tool.is_busy() {
            self.toast(ctx, Icon::Info, WEAK, "One moment: another task is running (Tools page).");
            return;
        }
        let env = self.settings.environment(&self.paths);
        let data = crate::saves::data_dir(&env, &self.paths);
        self.tool.spawn("Back up saves", self.wake.clone(), move || {
            match crate::saves::backup(&data, &crate::run::now_stamp(), crate::saves::KEEP) {
                Ok(done) => done.describe(),
                Err(e) => format!("The backup stopped: {e}"),
            }
        });
        self.toast(ctx, Icon::Disk, GOOD, "Backing up your saves");
    }

    /// The shortcut sheet.
    fn shortcut_sheet(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.qol.pal.shortcuts = false;
            return;
        }
        let g = glass::on();
        let screen = ctx.content_rect();
        let w = 600.0f32.min(screen.width() - 64.0);
        let modal = egui::Modal::new(Id::unique("qol-shortcuts"))
            .frame(sheet_frame(g))
            .backdrop_color(backdrop(g))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Keyboard shortcuts").font(font_strong(g, 18.0)).color(ink(g, 1)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, None, "Close", false, true).clicked() {
                            self.qol.pal.shortcuts = false;
                        }
                    });
                });
                ui.add_space(8.0);
                for (keys, what) in SHORTCUTS {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(150.0, 22.0), Sense::hover());
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, keys, font_strong(g, 13.5), accent(g));
                        ui.add(egui::Label::new(RichText::new(what).font(font_body(g, 14.0)).color(ink(g, 2))).wrap());
                    });
                    ui.add_space(3.0);
                }
            });
        if modal.should_close() {
            self.qol.pal.shortcuts = false;
        }
    }
}

/// One line of the palette: its icon, name and line under it, and its key
/// at the right; lit when picked.
fn palette_line(ui: &mut egui::Ui, e: &Entry, picked: bool, g: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = ui.painter();
    let hover = response.hovered();
    if picked || hover {
        let fill = if g { glass::tokens::fade(glass::tokens::TIDE, if picked { 0.16 } else { 0.08 }) } else { RAISED };
        p.rect_filled(rect, if g { glass::tokens::R_CONTROL } else { 3.0 }, fill);
        if picked && !g {
            p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, ACCENT);
        }
    }
    let icon = match &e.target {
        Target::Page(page) => PAGES.iter().find(|q| q.0 == *page).map_or(Icon::Info, |q| q.1),
        Target::Row(..) => Icon::Tools,
        Target::Act(Act::Play | Act::SafeMode) => Icon::Play,
        Target::Act(Act::OpenLogs | Act::OpenGame | Act::OpenViceLarp) => Icon::Folder,
        Target::Act(Act::BackUpSaves | Act::BackUpSettings) => Icon::Disk,
        Target::Act(Act::CopySetup) => Icon::Log,
        Target::Act(Act::CheckUpdates | Act::AllUpdates) => Icon::Spark,
        Target::Act(Act::Shortcuts) => Icon::Keyboard,
        Target::Act(_) => Icon::Bolt,
    };
    let tone = if picked { accent(g) } else { ink(g, 2) };
    widgets::paint_icon(p, icon, pos2(rect.left() + 20.0, rect.center().y), 16.0, tone);
    let right = if e.keys.is_empty() {
        rect.right() - 12.0
    } else {
        let k = p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, e.keys, font_body(g, 12.0), ink(g, 3));
        k.left() - 12.0
    };
    let clip = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(right, rect.bottom())));
    clip.text(pos2(rect.left() + 40.0, rect.top() + 13.0), Align2::LEFT_CENTER, &e.label, font_strong(g, 14.5), ink(g, 1));
    clip.text(pos2(rect.left() + 40.0, rect.top() + 30.0), Align2::LEFT_CENTER, &e.detail, font_body(g, 12.0), ink(g, 3));
    response
}

/// The sheet's frame in either look: Glass's raised night glass, or
/// Classic's panel with its edge.
pub(super) fn sheet_frame(g: bool) -> egui::Frame {
    if g {
        egui::Frame::new()
            .fill(Color32::from_rgb(0x1A, 0x16, 0x2C))
            .stroke(Stroke::new(1.0, glass::tokens::white(12)))
            .corner_radius(glass::tokens::corner(glass::tokens::R_SHEET))
            .inner_margin(egui::Margin::same(18))
            .shadow(egui::Shadow { offset: [0, 18], blur: 56, spread: 0, color: glass::tokens::shadow(0.55) })
    } else {
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, EDGE))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(16))
            .shadow(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(140) })
    }
}

pub(super) fn backdrop(g: bool) -> Color32 {
    if g { glass::tokens::DIM } else { Color32::from_black_alpha(150) }
}

/// Text in either look: 1 primary, 2 secondary, 3 tertiary.
pub(super) fn ink(g: bool, level: u8) -> Color32 {
    match (g, level) {
        (true, 1) => glass::tokens::TEXT,
        (true, 2) => glass::tokens::TEXT_2,
        (true, _) => glass::tokens::TEXT_3,
        (false, 1) => TEXT,
        (false, 2) => SOFT,
        (false, _) => WEAK,
    }
}

pub(super) fn accent(g: bool) -> Color32 {
    if g { glass::tokens::TIDE } else { ACCENT }
}

pub(super) fn font_body(g: bool, size: f32) -> egui::FontId {
    if g { glass::tokens::body(size) } else { regular(size) }
}

pub(super) fn font_strong(g: bool, size: f32) -> egui::FontId {
    if g { glass::tokens::strong(size) } else { semibold(size) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_literal_is_read_with_its_escapes() {
        assert_eq!(literal("\"Frame-rate cap\", rest"), Some("Frame-rate cap".into()));
        assert_eq!(literal("\"logs\\\\frametimes.csv\""), Some("logs\\frametimes.csv".into()));
        assert_eq!(literal("\"say \\\"hi\\\"\""), Some("say \"hi\"".into()));
        assert_eq!(literal("\"one \\\n     two\""), Some("one two".into()));
        assert_eq!(literal("no quote"), None);
        assert_eq!(literal("\"unterminated"), None);
    }

    #[test]
    fn rows_are_read_with_their_page_and_section() {
        let src = r#"
            fn graphics_page(&mut self, ui: &mut Ui) {
                card(ui, Icon::Display, "Display", |ui| {
                    setting(
                        ui,
                        "Window",
                        "Borderless switches instantly.",
                        |ui| {},
                    );
                    setting(ui, &title, "skipped: not a literal", |ui| {});
                });
                card_with(ui, Icon::Gauge, "Frame rate", |ui| {}, |ui| {
                    setting(ui, "Frame-rate cap", &format!("{hz}"), |ui| {});
                });
            }
            fn helper_nobody_indexes(ui: &mut Ui) {
                setting(ui, "Hidden", "", |ui| {});
            }
            fn controls_page(&mut self, ui: &mut Ui) {
                setting(ui, "Direct mouse camera", "1:1 mouse look.", |ui| {});
            }
        "#;
        let rows = rows_in(src);
        assert_eq!(
            rows,
            vec![
                Row { page: Page::Graphics, section: "Display".into(), title: "Window".into(), about: "Borderless switches instantly.".into() },
                Row { page: Page::Graphics, section: "Frame rate".into(), title: "Frame-rate cap".into(), about: String::new() },
                Row { page: Page::Controls, section: String::new(), title: "Direct mouse camera".into(), about: "1:1 mouse look.".into() },
            ]
        );
    }

    #[test]
    fn the_real_pages_index_their_option_rows() {
        let has = |page: Page, title: &str| rows().iter().any(|r| r.page == page && r.title == title);
        for t in ["Window", "Resolution", "HDR10", "No tearing", "Frame-rate cap", "Upscaler", "Frame generation", "Skip the intro movie"] {
            assert!(has(Page::Graphics, t), "Graphics: {t}");
        }
        assert!(has(Page::Graphics, "Hold my frame rate"));
        assert!(has(Page::Graphics, "Performance profile"));
        assert!(has(Page::Controls, "Keyboard driving"));
        assert!(has(Page::Tools, "Reduce motion"));
        assert!(has(Page::Tools, "Back up saves before every start and after every new save"));
        let hdr = rows().iter().find(|r| r.title == "HDR10").map(|r| r.section.clone());
        assert_eq!(hdr.as_deref(), Some("Display"));
        // Each page's rows once.
        for r in rows() {
            assert_eq!(rows().iter().filter(|o| o.page == r.page && o.title == r.title).count(), 1, "{}", r.title);
        }
    }

    #[test]
    fn a_word_matches_in_order_and_prefers_whole_words() {
        assert!(word_score("fps", "Frame-rate cap").is_none());
        assert!(word_score("frc", "Frame-rate cap").is_some());
        assert!(word_score("xyz", "Frame-rate cap").is_none());
        let start = word_score("frame", "Frame generation").unwrap();
        let middle = word_score("frame", "Even frame pacing").unwrap();
        let scattered = word_score("fmgen", "Frame generation").unwrap();
        assert!(start > middle, "{start} {middle}");
        assert!(middle > scattered, "{middle} {scattered}");
        assert_eq!(word_score("", "anything"), Some(0));
        assert!(word_score("HDR", "hdr10").is_some());
    }

    #[test]
    fn the_mod_menu_row_goes_to_the_page_it_is_drawn_on() {
        assert!(rows().iter().any(|r| r.page == Page::Play && r.title == "Mod Menu (GG Engine)"));
        assert_eq!(row_page(Page::Play, "Mod Menu (GG Engine)", true), Page::Mods);
        assert_eq!(row_page(Page::Play, "Mod Menu (GG Engine)", false), Page::Play);
        assert_eq!(row_page(Page::Graphics, "HDR10", true), Page::Graphics);
        assert_eq!(row_page(Page::Play, "Frame-rate cap", true), Page::Play);
    }

    #[test]
    fn the_palette_finds_pages_rows_and_actions_best_first() {
        let all = entries();
        let top = |q: &str| rank(&all, q, LINES).first().map(|&i| all[i].target.clone());
        assert_eq!(top("graph"), Some(Target::Page(Page::Graphics)));
        assert_eq!(top("hdr"), Some(Target::Row(Page::Graphics, "HDR10".into())));
        assert_eq!(top("logs"), Some(Target::Act(Act::OpenLogs)));
        assert_eq!(top("safe"), Some(Target::Act(Act::SafeMode)));
        assert_eq!(top("tearing"), Some(Target::Row(Page::Graphics, "No tearing".into())));
        // The words may be split and in any order.
        assert_eq!(top("cap frame"), Some(Target::Row(Page::Graphics, "Frame-rate cap".into())));
        // Found by a word of its line only.
        assert!(rank(&all, "freesync", LINES).iter().any(|&i| all[i].target == Target::Row(Page::Graphics, "No tearing".into())));
        assert!(rank(&all, "qqqqzz", LINES).is_empty());
        // Typed as written somewhere: scattered letters elsewhere are left out.
        let tearing = rank(&all, "tearing", LINES);
        assert!(tearing.iter().all(|&i| format!("{} {} {}", all[i].label, all[i].detail, all[i].also).to_lowercase().contains("tearing")));
        // Found by letters alone when nothing holds the word as typed.
        assert!(!rank(&all, "frmcap", LINES).is_empty());
        // No query: the actions and the pages, no rows; Play first.
        let rest = rank(&all, "", 50);
        assert_eq!(rest.len(), PAGES.len() + ACTIONS.len());
        assert_eq!(all[rest[0]].target, Target::Act(Act::Play));
        assert!(rank(&all, "a", 4).len() <= 4);
    }

    #[test]
    fn arrows_wrap_round_the_list() {
        assert_eq!(step(0, 1, 3), 1);
        assert_eq!(step(2, 1, 3), 0);
        assert_eq!(step(0, -1, 3), 2);
        assert_eq!(step(5, 1, 0), 0);
    }

    #[test]
    fn the_graphics_search_narrows_rows_and_sections() {
        let r = |section: &str, title: &str, about: &str| Row { page: Page::Graphics, section: section.into(), title: title.into(), about: about.into() };
        let rows = vec![r("Display", "HDR10", "When Windows HDR is on."), r("Display", "Window", "Borderless."), r("Start-up", "Skip the intro movie", "")];
        assert!(row_matches("hdr", "HDR10", "", ""));
        assert!(row_matches("windows hdr", "HDR10", "When Windows HDR is on.", "Display"));
        assert!(!row_matches("intro", "HDR10", "", "Display"));
        assert_eq!(matching_rows(&rows, Page::Graphics, "intro").len(), 1);
        assert_eq!(matching_rows(&rows, Page::Graphics, "display").len(), 2);
        assert!(matching_rows(&rows, Page::Graphics, "nothing like it").is_empty());
        assert!(section_empty(&rows, Page::Graphics, "Display", "intro"));
        assert!(!section_empty(&rows, Page::Graphics, "Start-up", "intro"));
        // A section the index does not know is not hidden.
        assert!(!section_empty(&rows, Page::Graphics, "Something else", "intro"));
    }

    #[test]
    fn a_reached_row_is_lit_then_fades_out() {
        assert!(lit(0.0) > 0.99);
        assert!(lit(LIT * 0.5) > 0.0 && lit(LIT * 0.5) < 1.0);
        assert!(lit(LIT) <= 0.0);
    }

    #[test]
    fn every_action_is_listed_once_and_the_sheet_names_the_palette_and_f5() {
        for (a, ..) in ACTIONS {
            assert_eq!(ACTIONS.iter().filter(|x| x.0 == a).count(), 1);
        }
        assert!(SHORTCUTS.iter().any(|s| s.0.contains("Ctrl+K")));
        assert!(SHORTCUTS.iter().any(|s| s.0.contains("F5")));
        assert!(SHORTCUTS.iter().any(|s| s.0.contains("F1")));
    }
}
