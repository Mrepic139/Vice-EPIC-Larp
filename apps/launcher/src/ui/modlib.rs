//! The Mods page: the mod library ([`crate::modlib`]). Its head says how
//! many mods GitHub's search found and when, with Refresh; then the shelf
//! of mods LarpCity V2 checked itself, which install, switch and reinstall
//! from here; then every other mod, found by search, category, order and
//! "Tested only", each with its sign and a link to its page.
//!
//! A mod V2 has not checked gets "Open on GitHub" and "Copy link" and
//! nothing that downloads: what [`lib::actions`] offers is all a row draws.
//!
//! The list draws only the rows in view, so a long one costs no more than
//! a short one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align, Color32, Id, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder,
    pos2, vec2,
};

use super::pages::progress;
use super::theme::*;
use super::widgets::{
    self, Icon, bad_line, button, caps_job, focus_ring, icon_line, ok_line, paint_icon, toggle,
    warn_line,
};
use super::{App, anim};
use crate::fmt;
use crate::modlib::{self as lib, Action, Category, Entry, Needs, Outcome, Query, Sort};
use crate::modman;
use crate::motion;
use crate::ready;
use crate::run::Wake;
use crate::vetted::{self, Source, Vetted};

/// A row of the list, and of the shelf.
const ROW_H: f32 = 88.0;
/// The column the sign sits in, at a row's left.
const SIGN_W: f32 = 124.0;

/// The library as the page shows it, and its refresh.
#[derive(Default)]
pub(super) struct ModLib {
    /// The mods the cache holds, most stars first.
    pub(super) entries: Vec<Entry>,
    /// When the cache was written (seconds since 1970); `None`: no cache.
    written: Option<u64>,
    /// The cache read, or where it is.
    source: PathBuf,
    query: Query,
    /// The sort as the segmented control holds it.
    sort_key: String,
    /// The rows for `shown_for`: places in `entries`.
    shown: Vec<usize>,
    shown_for: Option<Query>,
    /// The refresh under way, or how the last ended (this session).
    status: Arc<Mutex<lib::Status>>,
    was_busy: bool,
    /// Whether this session looked at the cache's age on the Mods page.
    looked: bool,
}

impl ModLib {
    /// Reads the cache at `path`.
    pub(super) fn load(&mut self, path: &Path) {
        self.source = path.to_path_buf();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        self.entries = lib::library(lib::parse(&text));
        let now = std::time::SystemTime::now();
        self.written = lib::cache_age(path, now).map(|age| fmt::now().saturating_sub(age));
        self.shown_for = None;
        if self.sort_key.is_empty() {
            self.sort_key = "stars".into();
        }
    }

    /// How old the cache is, in seconds (`None`: there is none).
    pub(super) fn age(&self) -> Option<u64> {
        self.written.map(|w| fmt::now().saturating_sub(w))
    }

    pub(super) fn busy(&self) -> bool {
        self.status.lock().is_ok_and(|s| s.busy)
    }

    fn status(&self) -> lib::Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Asks GitHub again on a thread of its own, into the cache; a refresh
    /// already under way is left to finish. The preview never asks.
    pub(super) fn refresh(&mut self, wake: Wake) {
        {
            let Ok(mut s) = self.status.lock() else {
                return;
            };
            if s.busy {
                return;
            }
            *s = lib::Status {
                busy: true,
                ..lib::Status::default()
            };
        }
        let status = Arc::clone(&self.status);
        let to = self.source.clone();
        let spawned = std::thread::Builder::new()
            .name("mod-library".into())
            .spawn(move || {
                #[cfg(feature = "preview")]
                let outcome = {
                    let _ = to;
                    Outcome::Failed("the preview does not ask GitHub".into())
                };
                #[cfg(not(feature = "preview"))]
                let outcome = lib::fetch(&to, |line| {
                    if let Ok(mut s) = status.lock() {
                        s.follow(line);
                    }
                    wake();
                });
                if let Ok(mut s) = status.lock() {
                    s.busy = false;
                    s.outcome = Some(outcome);
                }
                wake();
            });
        if spawned.is_err()
            && let Ok(mut s) = self.status.lock()
        {
            s.busy = false;
            s.outcome = Some(Outcome::Failed("could not start a thread".into()));
        }
    }

    /// Works out the rows for the page's query again, only when it changed.
    fn update_shown(&mut self) {
        if self.shown_for.as_ref() != Some(&self.query) {
            self.shown = lib::select(&self.entries, &self.query);
            self.shown_for = Some(self.query.clone());
        }
    }
}

/// What a row asked for, done once the page is drawn.
enum Do {
    Install(&'static Vetted),
    Switch(&'static Vetted, bool),
    Open(String),
    Copy(String),
    Refresh,
}

/// What a row shows: an entry of the list, or of the shelf.
struct Row<'a> {
    key: Id,
    name: &'a str,
    owner: &'a str,
    about: &'a str,
    stars: Option<u32>,
    pushed: u64,
    license: &'a str,
    category: Option<Category>,
    needs: Needs,
    vetted: Option<&'static Vetted>,
    url: Option<String>,
}

impl<'a> Row<'a> {
    fn of(e: &'a Entry) -> Self {
        Self {
            key: Id::unique(("modlib-row", e.repo.id)),
            name: e.repo.name(),
            owner: e.repo.owner(),
            about: &e.repo.description,
            stars: Some(e.repo.stars),
            pushed: e.repo.pushed,
            license: e.repo.license_words(),
            category: Some(e.category),
            needs: e.needs,
            vetted: e.vetted,
            url: Some(e.repo.url()),
        }
    }

    /// A tested mod on the shelf: in V2's words, with what the search
    /// found of it when it found it.
    fn shelf(v: &'static Vetted, found: Option<&'a Entry>) -> Self {
        let owner = v.repo.split_once('/').map_or("LarpCity V2", |(o, _)| o);
        let mut row = match found {
            Some(e) => Row::of(e),
            None => Row {
                key: Id::unique(("modlib-shelf", v.name)),
                name: v.name,
                owner,
                about: v.what,
                stars: None,
                pushed: 0,
                license: v.license,
                category: None,
                needs: Needs::of_vetted(v.needs),
                vetted: Some(v),
                url: (!v.repo.is_empty()).then(|| lib::repo_url(v.repo)),
            },
        };
        row.key = Id::unique(("modlib-shelf", v.name));
        row.name = v.name;
        row.about = v.what;
        row.license = v.license;
        row.vetted = Some(v);
        row
    }
}

impl App {
    /// Reads the library's cache: the preview's own copy when it is given
    /// one (`LARPCITY_PREVIEW_MODLIB`), else `modlib.tsv` beside
    /// `launcher.ini`.
    pub(super) fn load_modlib(&mut self) {
        #[cfg(feature = "preview")]
        if let Some(path) = std::env::var_os("LARPCITY_PREVIEW_MODLIB") {
            self.modlib.load(Path::new(&path));
            return;
        }
        let path = lib::cache_path(&self.paths.root);
        self.modlib.load(&path);
    }

    /// At start: asks GitHub again when the cache is missing or a day old.
    /// At start the cache is only read: GitHub is asked when the Mods page
    /// is first opened ([`Self::mods_page`]) or Refresh is pressed, never at
    /// a start that does not look at the library.
    pub(super) fn modlib_at_start(&mut self) {
        self.load_modlib();
    }

    /// Once a frame: when a refresh ends, the cache is read again and the
    /// player told.
    pub(super) fn poll_modlib(&mut self, ctx: &egui::Context) {
        let busy = self.modlib.busy();
        if self.modlib.was_busy && !busy {
            match self.modlib.status().outcome {
                Some(Outcome::Saved(_)) => {
                    let path = self.modlib.source.clone();
                    self.modlib.load(&path);
                    let n = self.modlib.entries.len();
                    self.toast(
                        ctx,
                        Icon::Check,
                        GOOD,
                        format!("Mod library updated: {n} mods"),
                    );
                }
                Some(Outcome::Limited(_)) => {
                    self.toast(
                        ctx,
                        Icon::Warn,
                        WARN,
                        "GitHub asks to wait before searching again",
                    );
                }
                Some(Outcome::Failed(_)) | None => {
                    self.toast(ctx, Icon::Info, WEAK, "Couldn't update the mod library");
                }
            }
        }
        self.modlib.was_busy = busy;
    }

    pub(super) fn mods_page(&mut self, ui: &mut egui::Ui) {
        let mut todo: Option<Do> = None;
        // The first look this session: a cache older than a day is updated.
        if !self.modlib.looked {
            self.modlib.looked = true;
            #[cfg(not(feature = "preview"))]
            if lib::wants_refresh(self.modlib.age()) {
                self.modlib.refresh(self.wake.clone());
            }
        }
        if self.settings.mod_menu && !self.mods_scanned {
            self.refresh_mods();
        }
        self.library_head(ui, &mut todo);
        self.shelf(ui, &mut todo);
        self.library_list(ui, &mut todo);
        if let Some(d) = todo {
            self.apply(ui.ctx(), d);
        }
    }

    /// The page's head: how many mods, from when, and Refresh.
    fn library_head(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let now = fmt::now();
        let n = self.modlib.entries.len();
        let tested = vetted::VETTED.len();
        let title = if n > 0 {
            format!("{} mods from GitHub", fmt::count(n as u64))
        } else {
            "The mod library".to_owned()
        };
        let sub = match self.modlib.written {
            Some(t) if n > 0 => format!(
                "Updated {}. {tested} checked by LarpCity V2 install from here; every other mod links to its page.",
                fmt::ago(t, now)
            ),
            Some(_) => "The last search found no mods. Refresh to ask GitHub again.".to_owned(),
            None => "Nothing here yet: Refresh asks GitHub's public search for larp mods, \
                     with no account (about three minutes)."
                .to_owned(),
        };
        let status = self.modlib.status();

        anim::entering(ui, |ui, _| {
            let width = ui.available_width();
            let wide = width >= 760.0;
            let left_w = if wide { width * 0.64 } else { width };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_w);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(caps_job(
                        "Mod library  ·  from GitHub",
                        display_strong(11.0),
                        ACCENT,
                    ));
                    ui.add(
                        Label::new(RichText::new(title).font(display_light(46.0)).color(TEXT))
                            .wrap(),
                    );
                    ui.add(Label::new(RichText::new(sub).size(14.5).color(SOFT)).wrap());
                });
                let gap = if wide { width * 0.05 } else { 0.0 };
                if wide {
                    ui.add_space(gap);
                    let right_w = width - left_w - gap;
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(right_w);
                            ui.add_space(22.0);
                            refresh_block(ui, &status, right_w, todo);
                        },
                    );
                }
            });
            if !wide {
                ui.add_space(10.0);
                let w = ui.available_width().min(420.0);
                refresh_block(ui, &status, w, todo);
            }
        });
        ui.add_space(40.0);
    }

    /// The shelf: every mod V2 checked, found by the search or not.
    fn shelf(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let shelf = lib::shelf(&self.modlib.entries);
        let busy = self.tool.is_busy() || self.game.phase().busy();
        let mod_menu = self.settings.mod_menu;
        let root = self.paths.root.clone();
        let mods = self.mods.clone();
        let tool_title = self.tool.snapshot().0;
        let getting = self.tool.is_busy().then_some(tool_title);
        let entries = &self.modlib.entries;
        section(
            ui,
            "Checked by V2",
            |ui| {
                ui.label(
                    RichText::new(format!("{} mods", shelf.len()))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                ui.add(
                    Label::new(
                        RichText::new(
                            "Read and built by LarpCity V2 itself, and the only mods that install from here. \
                             Hover the sign for exactly what was checked.",
                        )
                        .size(13.0)
                        .color(SOFT),
                    )
                    .wrap(),
                );
                if !mod_menu {
                    ui.add_space(4.0);
                    warn_line(
                        ui,
                        "Mods are off: Mod Menu (GG Engine) on the Play page is the switch that loads them.",
                    );
                }
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for &(v, at) in &shelf {
                    let row = Row::shelf(v, at.map(|i| &entries[i]));
                    let state = RowState::of(v, &mods, &root, busy, getting.as_deref());
                    if let Some(d) = paint_row(ui, &row, Some(&state)) {
                        *todo = Some(d);
                    }
                }
                rule_below(ui);
            },
        );
    }

    /// The list: filters, then the rows in view.
    fn library_list(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let busy = self.tool.is_busy() || self.game.phase().busy();
        let root = self.paths.root.clone();
        let mods = self.mods.clone();
        let tool_title = self.tool.snapshot().0;
        let getting = self.tool.is_busy().then_some(tool_title);
        let total = self.modlib.entries.len();
        let counts = lib::counts(&self.modlib.entries);
        let refreshing = self.modlib.busy();
        let lib_state = &mut self.modlib;
        section(
            ui,
            "Library",
            |ui| {
                ui.label(
                    RichText::new(format!("{total} mods"))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                if total == 0 {
                    empty_state(ui, refreshing, todo);
                    return;
                }
                // Category, then search, order and "Tested only".
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if filter_chip(ui, "All", total, lib_state.query.category.is_none()).clicked() {
                        lib_state.query.category = None;
                    }
                    for (c, n) in &counts {
                        if *n == 0 {
                            continue;
                        }
                        let on = lib_state.query.category == Some(*c);
                        if filter_chip(ui, c.label(), *n, on).clicked() {
                            lib_state.query.category = if on { None } else { Some(*c) };
                        }
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let w = (ui.available_width() - 470.0).clamp(180.0, 420.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut lib_state.query.text)
                            .id_salt("modlib-search")
                            .desired_width(w)
                            .margin(vec2(10.0, 7.0))
                            .hint_text("Search names, owners and words"),
                    );
                    if widgets::segmented(
                        ui,
                        "modlib-sort",
                        &mut lib_state.sort_key,
                        &[
                            ("stars", "Stars", None),
                            ("updated", "Recently updated", None),
                            ("name", "Name", None),
                        ],
                    )
                    .changed()
                    {
                        lib_state.query.sort = match lib_state.sort_key.as_str() {
                            "updated" => Sort::Updated,
                            "name" => Sort::Name,
                            _ => Sort::Stars,
                        };
                    }
                    toggle(ui, &mut lib_state.query.tested_only)
                        .on_hover_text("Only the mods LarpCity V2 checked itself");
                    ui.label(RichText::new("Tested only").size(13.0).color(SOFT));
                });
                ui.add_space(6.0);
                lib_state.update_shown();
                let shown_n = lib_state.shown.len();
                ui.label(
                    RichText::new(if shown_n == total {
                        format!("Showing all {total}")
                    } else {
                        format!("Showing {shown_n} of {total}")
                    })
                    .size(12.0)
                    .color(WEAK),
                );
                ui.add_space(6.0);
                if shown_n == 0 {
                    icon_line(
                        ui,
                        Icon::Info,
                        "Nothing matches: try fewer words or another category.",
                        WEAK,
                    );
                    return;
                }

                // Only the rows in view are drawn; the space of the others is kept.
                ui.spacing_mut().item_spacing.y = 0.0;
                let top = ui.cursor().top();
                let clip = ui.clip_rect();
                let first = (((clip.top() - top) / ROW_H).floor().max(0.0) as usize).min(shown_n);
                let last =
                    (((clip.bottom() - top) / ROW_H).ceil().max(0.0) as usize + 1).min(shown_n);
                if first > 0 {
                    ui.add_space(first as f32 * ROW_H);
                }
                for &i in &lib_state.shown[first..last.max(first)] {
                    let e = &lib_state.entries[i];
                    let row = Row::of(e);
                    let state = e
                        .vetted
                        .map(|v| RowState::of(v, &mods, &root, busy, getting.as_deref()));
                    if let Some(d) = paint_row(ui, &row, state.as_ref()) {
                        *todo = Some(d);
                    }
                }
                if shown_n > last {
                    ui.add_space((shown_n - last) as f32 * ROW_H);
                }
                rule_below(ui);
            },
        );
    }

    /// Does what a row asked for.
    fn apply(&mut self, ctx: &egui::Context, d: Do) {
        match d {
            Do::Refresh => self.modlib.refresh(self.wake.clone()),
            Do::Open(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Do::Copy(url) => {
                ctx.copy_text(url);
                self.toast(ctx, Icon::Check, GOOD, "Link copied");
            }
            Do::Switch(v, on) => {
                let mut failed = None;
                for f in lib::files_of(v, &self.mods) {
                    if let Err(e) = modman::set_enabled(&f, on) {
                        failed = Some(e);
                    }
                }
                self.refresh_mods();
                match failed {
                    Some(e) => self.toast(
                        ctx,
                        Icon::Info,
                        BAD,
                        format!("Couldn't switch {}: {e}", v.name),
                    ),
                    None => self.toast(
                        ctx,
                        Icon::Check,
                        GOOD,
                        format!("{} {}", v.name, if on { "on" } else { "off" }),
                    ),
                }
            }
            Do::Install(v) => match v.source {
                Source::Fetch(f) => {
                    let to = self.mods_folder();
                    self.tool.spawn(
                        &format!("Get {}", f.label()),
                        self.wake.clone(),
                        move || ready::fetch(f, &to),
                    );
                }
                Source::Extras(_) | Source::ExtrasMods(_) => {
                    let mods_dir = self.mods_folder();
                    let srcs = lib::extras_sources(v, &self.paths.root).unwrap_or_default();
                    let failed = srcs
                        .iter()
                        .find_map(|src| modman::add_copy(src, &mods_dir).err());
                    self.refresh_mods();
                    match failed {
                        Some(e) => self.toast(
                            ctx,
                            Icon::Info,
                            BAD,
                            format!("Couldn't add {}: {e}", v.name),
                        ),
                        None => self.toast(
                            ctx,
                            Icon::Check,
                            GOOD,
                            format!("{} added to mods\\", v.name),
                        ),
                    }
                }
            },
        }
    }
}

/// Refresh, and how the refresh goes or went.
fn refresh_block(ui: &mut egui::Ui, status: &lib::Status, width: f32, todo: &mut Option<Do>) {
    ui.spacing_mut().item_spacing.y = 8.0;
    if button(ui, None, "Refresh", false, !status.busy)
        .on_hover_text(format!(
            "Ask GitHub's public search again: {} searches, {} seconds apart, no account",
            lib::QUERIES.len(),
            lib::GAP_SECS
        ))
        .clicked()
    {
        *todo = Some(Do::Refresh);
    }
    if status.busy {
        let words = if status.of > 0 {
            format!("Asking GitHub… {}/{}", status.step, status.of)
        } else {
            "Asking GitHub…".to_owned()
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            widgets::spinner(
                ui.painter(),
                rect.center(),
                7.0,
                anim::now(ui.ctx()),
                ACCENT,
            );
            ui.label(RichText::new(words).size(12.5).color(SOFT));
        });
        if let Some(pct) = (status.step.saturating_sub(1) * 100).checked_div(status.of) {
            progress(ui, width.min(320.0), pct);
        }
        return;
    }
    match &status.outcome {
        Some(Outcome::Saved(n)) => ok_line(ui, &format!("Updated: GitHub found {n} repositories.")),
        Some(Outcome::Limited(at)) => {
            let when = at
                .map(|at| at.saturating_sub(fmt::now()).div_ceil(60))
                .map_or("in a while".to_owned(), |m| format!("in {} min", m.max(1)));
            warn_line(
                ui,
                &format!(
                    "GitHub's limit for searches without an account is reached: try again {when}."
                ),
            );
        }
        Some(Outcome::Failed(e)) => bad_line(ui, &format!("Couldn't ask GitHub: {e}.")),
        None => {
            ui.label(
                RichText::new("Asked again by itself when a day old.")
                    .size(12.0)
                    .color(WEAK),
            );
        }
    }
}

/// No cache, nothing found: what Refresh does, and the button.
fn empty_state(ui: &mut egui::Ui, refreshing: bool, todo: &mut Option<Do>) {
    let text = if refreshing {
        "Asking GitHub now: the list fills in when the searches are done."
    } else {
        "No copy of the library on this computer yet. Refresh asks GitHub's public search \
         for larp mods, with no account and nothing about you, and keeps the answer for a day."
    };
    ui.add(Label::new(RichText::new(text).size(13.0).color(SOFT)).wrap());
    ui.add_space(6.0);
    if !refreshing && button(ui, None, "Refresh", true, true).clicked() {
        *todo = Some(Do::Refresh);
    }
}

/// A numbered section across the whole column: a hairline, its number and
/// name in spaced capitals with `trailing` at the right, and what `add`
/// puts in under them. The list needs the width a two-column section would
/// give its name.
fn section(
    ui: &mut egui::Ui,
    title: &str,
    trailing: impl FnOnce(&mut egui::Ui),
    add: impl FnOnce(&mut egui::Ui),
) {
    let number = anim::next_section(ui.ctx());
    anim::entering(ui, |ui, t| {
        let full = ui.available_width();
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        rule(ui.painter(), left, left + full, top, t, HAIRLINE);
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(caps_job(&format!("{number:02}"), display(10.5), FAINT));
            ui.label(caps_job(title, display_strong(13.0), TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), trailing);
        });
        ui.add_space(12.0);
        ui.scope(add);
    });
    ui.add_space(40.0);
}

/// A category to filter by, with its count: raised with an accent
/// underline when picked.
fn filter_chip(ui: &mut egui::Ui, text: &str, count: usize, on: bool) -> egui::Response {
    let font = semibold(12.5);
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT);
    let figure = ui
        .painter()
        .layout_no_wrap(count.to_string(), regular(11.5), WEAK);
    let size = vec2(words.size().x + figure.size().x + 30.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = anim::toward(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() && !on,
        motion::FAST,
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if on {
            p.rect_filled(rect, 2.0, RAISED);
        }
        let edge = if on {
            EDGE_HI
        } else {
            lerp_colour(HAIRLINE, EDGE_HI, hover)
        };
        p.rect_stroke(rect, 2.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        if on {
            p.rect_filled(
                Rect::from_min_max(
                    pos2(rect.left() + 8.0, rect.bottom() - 2.0),
                    pos2(rect.right() - 8.0, rect.bottom()),
                ),
                0.0,
                ACCENT,
            );
        }
        let ink = if on {
            TEXT
        } else {
            lerp_colour(SOFT, TEXT, hover)
        };
        let y = rect.center().y;
        let wx = rect.left() + 11.0;
        p.galley_with_override_text_color(pos2(wx, y - words.size().y / 2.0), words.clone(), ink);
        let fx = wx + words.size().x + 8.0;
        p.galley_with_override_text_color(
            pos2(fx, y - figure.size().y / 2.0),
            figure,
            if on { SOFT } else { WEAK },
        );
    }
    focus_ring(ui, &response, rect, 2.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tested mod's state for its row: whether it is in and on, whether it
/// can be installed now, and why not.
struct RowState {
    actions: Vec<Action>,
    /// `None`: Install can be pressed now; else why not.
    blocked: Option<String>,
    /// What Install does, for its tooltip.
    install_tip: String,
    /// It is being downloaded now.
    getting: bool,
}

impl RowState {
    fn of(
        v: &'static Vetted,
        mods: &[modman::ModEntry],
        root: &Path,
        busy: bool,
        getting: Option<&str>,
    ) -> Self {
        let installed = lib::installed(&lib::files_of(v, mods));
        let actions = lib::actions(Some(v), installed, !v.repo.is_empty());
        let (blocked, install_tip, getting) = match v.source {
            Source::Fetch(f) => {
                let title = format!("Get {}", f.label());
                let now = getting == Some(title.as_str());
                (
                    busy.then(|| "Wait for the game or the tool under way to finish".to_owned()),
                    format!(
                        "Downloads {} as LarpCity V2 checked it ({}), into mods\\",
                        v.name, v.commit
                    ),
                    now,
                )
            }
            Source::Extras(_) | Source::ExtrasMods(_) => {
                let srcs = lib::extras_sources(v, root).unwrap_or_default();
                let missing = srcs.iter().find(|p| !p.is_file());
                let rel = |p: &Path| {
                    p.strip_prefix(root)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('/', "\\")
                };
                (
                    missing
                        .map(|p| format!("Not in this copy of LarpCity V2: {} is missing", rel(p))),
                    format!(
                        "Copies {} into mods\\",
                        srcs.iter().map(|p| rel(p)).collect::<Vec<_>>().join(", ")
                    ),
                    false,
                )
            }
        };
        Self {
            actions,
            blocked,
            install_tip,
            getting,
        }
    }
}

/// The Tested or Not tested sign at `at` (its left middle); its rect.
fn paint_sign(p: &egui::Painter, at: egui::Pos2, tested: bool) -> Rect {
    let (word, ink) = if tested {
        ("Tested", TEXT)
    } else {
        ("Not tested", WEAK)
    };
    let galley = p.layout_job(caps_job(word, display_strong(10.5), ink));
    let rect = Rect::from_min_size(pos2(at.x, at.y - 11.0), vec2(galley.size().x + 32.0, 22.0));
    let mark = pos2(rect.left() + 12.0, rect.center().y);
    if tested {
        p.rect_filled(rect, 2.0, GOOD.gamma_multiply(0.10));
        p.rect_stroke(
            rect,
            2.0,
            Stroke::new(1.0, GOOD.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
        paint_icon(p, Icon::Check, mark, 11.0, GOOD);
    } else {
        p.rect_stroke(rect, 2.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
        p.circle_stroke(mark, 3.5, Stroke::new(1.3, ACCENT.gamma_multiply(0.8)));
    }
    p.galley(
        pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    rect
}

/// One line of `text` from `at`, cut with "…" at `width`.
fn line(
    p: &egui::Painter,
    at: egui::Pos2,
    text: &str,
    font: egui::FontId,
    colour: Color32,
    width: f32,
) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, colour),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let galley = p.layout_job(job);
    let rect = Rect::from_min_size(at, galley.size());
    p.galley(at, galley, colour);
    rect
}

/// A row: the sign, the name and owner, what it is, its figures and what it
/// needs, and at the right what can be done with it.
fn paint_row(ui: &mut egui::Ui, row: &Row, state: Option<&RowState>) -> Option<Do> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let mut todo = None;
    let p = ui.painter().clone();
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(width, 1.0)),
        0.0,
        HAIRLINE,
    );

    // The sign, and exactly what it means.
    let sign = paint_sign(
        &p,
        pos2(rect.left(), rect.top() + 24.0),
        row.vetted.is_some(),
    );
    let tip = match row.vetted {
        Some(v) => lib::tested_tip(v),
        None => lib::NOT_TESTED_TIP.to_owned(),
    };
    ui.interact(sign, row.key.with("sign"), Sense::hover())
        .on_hover_text(tip);

    // What can be done, from the right.
    let actions_w = match state {
        Some(s) if s.actions.contains(&Action::Install) => 330.0,
        Some(_) => 380.0,
        None => 250.0,
    };
    let actions_rect = Rect::from_min_max(
        pos2(rect.right() - actions_w, rect.top() + 9.0),
        pos2(rect.right(), rect.top() + 39.0),
    );
    let mut actions_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(row.key.with("actions"))
            .max_rect(actions_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    actions_ui.spacing_mut().item_spacing.x = 8.0;
    if let Some(url) = &row.url {
        if button(&mut actions_ui, None, "Copy link", false, true)
            .on_hover_text(url.as_str())
            .clicked()
        {
            todo = Some(Do::Copy(url.clone()));
        }
        if button(
            &mut actions_ui,
            Some(Icon::Folder),
            "Open on GitHub",
            false,
            true,
        )
        .on_hover_text(url.as_str())
        .clicked()
        {
            todo = Some(Do::Open(url.clone()));
        }
    }
    if let (Some(v), Some(s)) = (row.vetted, state) {
        for a in &s.actions {
            match *a {
                Action::Install | Action::Reinstall => {
                    let first = *a == Action::Install;
                    let words = match (s.getting, first) {
                        (true, _) => "Installing…",
                        (false, true) => "Install",
                        (false, false) => "Reinstall",
                    };
                    let r = button(
                        &mut actions_ui,
                        None,
                        words,
                        first,
                        s.blocked.is_none() && !s.getting,
                    );
                    let r = r.on_hover_text(s.blocked.as_deref().unwrap_or(s.install_tip.as_str()));
                    if r.clicked() {
                        todo = Some(Do::Install(v));
                    }
                }
                Action::Switch(target) => {
                    let mut on = !target;
                    actions_ui.add_space(4.0);
                    if toggle(&mut actions_ui, &mut on)
                        .on_hover_text(if on {
                            "On: its files are in mods\\. Switch off to keep them as .off"
                        } else {
                            "Off: its files are kept as .off. Switch on to load it again"
                        })
                        .changed()
                    {
                        todo = Some(Do::Switch(v, on));
                    }
                    actions_ui.label(
                        RichText::new(if on { "On" } else { "Off" })
                            .size(12.5)
                            .color(if on { TEXT } else { WEAK }),
                    );
                }
                Action::OpenPage | Action::CopyLink => {}
            }
        }
    }
    let used = actions_ui.min_rect().width();

    // The words, between the sign and the buttons.
    let x = rect.left() + SIGN_W;
    let text_w = rect.right() - x - used.max(120.0) - 24.0;
    let name = line(
        &p,
        pos2(x, rect.top() + 13.0),
        row.name,
        semibold(15.5),
        TEXT,
        text_w,
    );
    if !row.owner.is_empty() && name.right() + 40.0 < x + text_w {
        let by = format!("by {}", row.owner);
        line(
            &p,
            pos2(name.right() + 10.0, rect.top() + 16.0),
            &by,
            regular(12.5),
            WEAK,
            x + text_w - name.right() - 10.0,
        );
    }
    let about = if row.about.is_empty() {
        "No description."
    } else {
        row.about
    };
    line(
        &p,
        pos2(x, rect.top() + 38.0),
        about,
        regular(13.0),
        SOFT,
        rect.right() - x - 8.0,
    );

    // Figures, the category and what it needs.
    let mut meta = Vec::with_capacity(4);
    if let Some(stars) = row.stars {
        meta.push(format!("★ {}", fmt::count(u64::from(stars))));
    }
    if row.pushed > 0 {
        meta.push(format!("updated {}", fmt::ago(row.pushed, fmt::now())));
    }
    meta.push(row.license.to_owned());
    if let Some(c) = row.category {
        meta.push(c.label().to_owned());
    }
    let meta = meta.join("   ·   ");
    // Under the buttons' line: the whole width but the needs chip's.
    let meta_rect = line(
        &p,
        pos2(x, rect.top() + 62.0),
        &meta,
        regular(12.0),
        WEAK,
        rect.right() - x - 190.0,
    );
    let needs_at = pos2(meta_rect.right() + 14.0, meta_rect.center().y);
    let needs = paint_needs(&p, needs_at, row.needs);
    ui.interact(needs, row.key.with("needs"), Sense::hover())
        .on_hover_text(row.needs.about());
    todo
}

/// The "needs" chip at `at` (its left middle): what the mod needs besides
/// larp. Its rect.
fn paint_needs(p: &egui::Painter, at: egui::Pos2, needs: Needs) -> Rect {
    let word = format!("Needs  {}", needs.label());
    let ink = if needs == Needs::Unknown { WEAK } else { SOFT };
    let galley = p.layout_job(caps_job(&word, display_strong(9.5), ink));
    let rect = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2(galley.size().x + 14.0, 18.0));
    p.rect_stroke(rect, 2.0, Stroke::new(1.0, HAIRLINE), StrokeKind::Inside);
    p.galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    rect
}

/// The hairline under a list's last row.
fn rule_below(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HAIRLINE);
}
