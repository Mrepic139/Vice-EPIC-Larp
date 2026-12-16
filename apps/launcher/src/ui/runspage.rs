//! The Runs page: what to try next from the latest run's own figures, the
//! latest run beside another kept one (the figures, the switches that
//! differ, whether the two compare at all), the card's time a timing run
//! logged as bars, the runs kept, and "Copy report". Also the Play page's
//! telemetry: the last run's figures against the one before, on a scale up
//! to its frame-rate cap.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Color32, Id, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind,
    TextFormat, pos2, vec2,
};

use super::anim;
use super::pages::header;
use super::theme::*;
use super::widgets::{
    self, Icon, button, callout, card_with, chip, divider, icon_line, ok_line, paint_icon, stat,
};
use super::{App, Page};
use crate::advice::{self, Advice, Apply, Tone};
use crate::cardtimes::{self, Entry, Found, Kind};
use crate::config::Settings;
use crate::fmt;
use crate::motion;
use crate::run::{self, FrameReport};
use crate::runs::{self, Run, Verdict};

mod glassview;
mod stuttermap;

fn verdict_colour(verdict: Verdict) -> Color32 {
    match verdict {
        Verdict::Better => GOOD,
        Verdict::Worse => BAD,
        Verdict::Same | Verdict::Neutral => WEAK,
    }
}

fn verdict_words(verdict: Verdict) -> String {
    match verdict {
        Verdict::Better => "Better than the other run.".into(),
        Verdict::Worse => "Worse than the other run.".into(),
        Verdict::Same => format!(
            "Within {:.0}%: about what two runs of the same road differ by with nothing changed.",
            runs::SAME_WITHIN * 100.0
        ),
        Verdict::Neutral => "Neither better nor worse by itself.".into(),
    }
}

/// A change's verdict as Glass shows it: none when the two runs are not a
/// fair comparison (caps that differ, a timing or compile run), as a red
/// "worse" there would only be the cap or the timing speaking.
fn judged(c: &runs::Comparison, verdict: Verdict) -> Verdict {
    if c.not_comparable.is_some() { Verdict::Neutral } else { verdict }
}

/// What hovering a change says, with why it is not judged when it is not.
fn judged_words(c: &runs::Comparison, verdict: Verdict) -> String {
    match &c.not_comparable {
        Some(why) => format!("Not judged better or worse. {why}"),
        None => verdict_words(verdict),
    }
}

/// The bars are all one tone but for the card left waiting: that one is
/// the accent, as it is time the card did nothing.
fn kind_colour(kind: Kind) -> Color32 {
    match kind {
        Kind::Idle => ACCENT,
        _ => SOFT,
    }
}

fn kind_words(kind: Kind) -> &'static str {
    match kind {
        Kind::Idle => "the card waiting",
        Kind::FrameGeneration => "frame generation",
        Kind::Upscaling => "upscaling",
        Kind::Copies => "copies and streaming",
        Kind::RayTracing => "ray tracing",
        Kind::Game => "the game's own work",
        Kind::Other => "other",
    }
}

fn short_name(run: &Run) -> String {
    match run.number {
        0 => "An earlier run".into(),
        n => format!("Run {n}"),
    }
}

/// A run as the picker and the list name it.
fn run_name(run: &Run, now: u64) -> String {
    let mut parts = vec![short_name(run)];
    if run.ended > 0 {
        parts.push(fmt::ago(run.ended, now));
    }
    if run.seconds > 0 {
        parts.push(format!("{} played", fmt::play_time(run.seconds)));
    }
    parts.push(format!("{:.1} fps", run.report.average_fps));
    parts.join("  ·  ")
}

/// The picker's list has no room for tags: they go in words.
fn picker_name(run: &Run, now: u64) -> String {
    let mut name = run_name(run, now);
    if run.compile_run() {
        name.push_str("  ·  compile run");
    }
    if run.timing_run() {
        name.push_str("  ·  timing run");
    }
    name
}

fn figures_line(run: &Run) -> String {
    let r = &run.report;
    let mut text = format!(
        "{:.1} fps · 99th percentile {:.2} ms · 1% low {:.1} fps",
        r.average_fps, r.p99_ms, r.low1_fps
    );
    if let Some(shown) = r.on_screen_fps {
        text.push_str(&format!(" · {shown:.0} fps on screen"));
    }
    text
}

/// Why a run's figures say less than they seem to, as tags.
fn tags(ui: &mut egui::Ui, run: &Run) {
    if run.compile_run() {
        chip(ui, "Compile run", WARN).on_hover_text(format!(
            "{} shaders compiled during this run, so its lows are mostly compiles. \
             The next run, with them cached, is the one to compare.",
            fmt::count(run.report.compiled.unwrap_or(0))
        ));
    }
    if run.timing_run() {
        chip(ui, "Timing run", WEAK).on_hover_text(
            "\"Where frame time goes\" was on: the timing costs a few fps, so its figures are not for comparing.",
        );
    }
}

/// A caption in a column of its own, so the values after it line up.
fn caption(ui: &mut egui::Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, 24.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.label(widgets::caps_job(text, display_strong(10.5), WEAK));
        },
    );
}

/// A change between two runs, in tabular figures in the colour of its
/// verdict: green when better, red when worse, the text's own when about
/// the same.
fn delta(ui: &mut egui::Ui, text: &str, verdict: Verdict) -> egui::Response {
    let colour = verdict_colour(verdict);
    let font = semibold(12.5);
    let size = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), colour)
        .size();
    let (rect, response) = ui.allocate_exact_size(size + vec2(6.0, 2.0), Sense::hover());
    widgets::paint_figure(
        ui.painter(),
        rect.left_top(),
        Align2::LEFT_TOP,
        text,
        font,
        colour,
    );
    response
}

/// The first number in a figure as the runs show them ("1,204", "88.0
/// fps", "12.40 ms"), for its bar.
fn number(text: &str) -> Option<f64> {
    let digits: String = text
        .trim_start_matches(['+', '-'])
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .filter(|c| *c != ',')
        .collect();
    digits.parse().ok().filter(|v: &f64| v.is_finite())
}

/// `logs\play.log`, as the player finds it next to the launcher.
fn log_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(
        || "play.log".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!("logs\\{name}")
}

/// The frame-rate cap a run started with (or, for one kept before the
/// switches were, the one set now), in fps.
fn cap_of(run: Option<&Run>, settings: &Settings) -> Option<f32> {
    run.and_then(|r| r.switch("frame_rate"))
        .unwrap_or(settings.frame_rate.as_str())
        .parse::<f32>()
        .ok()
}

/// A section of the Runs page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Share,
    Test,
    Best,
    Stutter,
    Advice,
    Compare,
    Costs,
    Times,
    Bench,
    Kept,
}

/// Which of the Runs page's waiting cards have something to show now.
#[derive(Clone, Copy, Default)]
struct Shows {
    /// A test under way or just done.
    test: bool,
    /// A render-size ladder, or a try to put back.
    best: bool,
    /// A stutter map from the last run.
    stutter: bool,
    /// One setting's cost learned at least.
    costs: bool,
    /// The card's time by kind of work, from a timed run.
    times: bool,
}

/// Glass: the Runs page's sections, top to bottom. Before a run is kept,
/// the ways to a first one lead. Once runs are kept, the cards with
/// something to show lead, what to try next first, and the cards still
/// waiting for a run go under them; each keeps its order in its group.
fn glass_order(has_runs: bool, shows: Shows) -> Vec<Section> {
    use Section::*;
    if !has_runs {
        return vec![Test, Share, Best, Stutter, Advice, Compare, Costs, Times, Bench, Kept];
    }
    let filled = |s: &Section| match s {
        Test => shows.test,
        Best => shows.best,
        Stutter => shows.stutter,
        Costs => shows.costs,
        Times => shows.times,
        // The share card shows only once opened; the rest show from a run.
        Share | Advice | Compare | Bench | Kept => true,
    };
    let (mut lead, waiting): (Vec<_>, Vec<_>) =
        [Test, Share, Advice, Compare, Best, Stutter, Costs, Times, Bench, Kept].into_iter().partition(filled);
    lead.extend(waiting);
    lead
}

impl App {
    pub(super) fn runs_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Runs",
            &format!(
                "Your last {} runs, kept when the game closes: compare two, what changed, where frame time goes.",
                runs::KEPT
            ),
        );
        // A copy, so the sections can set what they change on `self` after.
        let kept = self.settings.runs.clone();
        let found = self.found_card_times();
        let now = fmt::now();
        if super::glass::on() {
            let shows = Shows {
                test: self.test_active(),
                best: self.best_shows(),
                stutter: crate::freezes::cached_all(&self.paths.logs()).map.is_some(),
                costs: !crate::costs::shown(&self.settings.costs).is_empty(),
                times: found.is_some(),
            };
            for section in glass_order(!kept.is_empty(), shows) {
                match section {
                    Section::Share => self.share_section(ui),
                    Section::Test => self.test_card(ui),
                    Section::Best => self.best_card(ui),
                    Section::Stutter => self.stutter_map(ui, &kept),
                    Section::Advice => self.advice_card(ui, &kept, found.as_ref()),
                    Section::Compare => self.compare_card(ui, &kept, found.as_ref(), now),
                    Section::Costs => self.costs_card(ui),
                    Section::Times => self.card_times_card(ui, found.as_ref(), now),
                    Section::Bench => self.bench_card(ui),
                    Section::Kept => self.kept_card(ui, &kept, now),
                }
            }
            return;
        }
        self.test_card(ui);
        self.share_section(ui);
        self.best_card(ui);
        if super::glass::on() {
            self.stutter_map(ui, &kept);
        } else {
            super::freezes::freezes_card(ui, &self.paths.logs());
        }
        self.advice_card(ui, &kept, found.as_ref());
        self.compare_card(ui, &kept, found.as_ref(), now);
        if super::glass::on() {
            self.costs_card(ui);
        }
        self.card_times_card(ui, found.as_ref(), now);
        self.bench_card(ui);
        self.kept_card(ui, &kept, now);
    }

    /// On the Play page: the last run's figures large, each with its change
    /// against the run before, its frame rate on a scale up to its cap, and
    /// the rest of its line in words.
    pub(super) fn last_run_strip(&mut self, ui: &mut egui::Ui) {
        let latest = self.settings.runs.last();
        let text = match latest {
            _ if !self.settings.last_report.is_empty() => self.settings.last_report.clone(),
            Some(run) => run.report.short(),
            None => return,
        };
        let Some(report) = latest.map(|r| r.report).or_else(|| run::parse_short(&text)) else {
            ui.add_space(6.0);
            icon_line(ui, Icon::Gauge, &format!("Last run: {text}"), SOFT);
            return;
        };
        let compared = match self.settings.runs.as_slice() {
            [.., old, new] => Some(runs::compare(new, old)),
            _ => None,
        };
        let cap = cap_of(latest, &self.settings);
        if super::glass::on() {
            if self.glass_last_run(ui, latest, report, &text, compared.as_ref(), cap) {
                let ctx = ui.ctx().clone();
                self.go(Page::Runs, &ctx);
            }
            return;
        }
        let mut open = false;
        anim::entering(ui, |ui, _| {
            let width = ui.available_width();
            ui.horizontal(|ui| {
                ui.label(widgets::caps_job("Last run", display_strong(11.0), TEXT));
                if let Some(run) = latest {
                    ui.label(widgets::caps_job(&short_name(run), display(11.0), WEAK));
                }
                if compared.is_some() {
                    ui.label(widgets::caps_job(
                        "against the run before",
                        display(11.0),
                        WEAK,
                    ));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if compared.is_some()
                        && button(ui, None, "Compare on the Runs page", false, true).clicked()
                    {
                        open = true;
                    }
                });
            });
            ui.add_space(10.0);
            let mut figures: Vec<(&str, &str, String, &str)> = vec![
                (
                    "Average",
                    "Average",
                    format!("{:.1}", report.average_fps),
                    "fps",
                ),
                ("1% low", "1% low", format!("{:.1}", report.low1_fps), "fps"),
                (
                    "99th percentile",
                    "99th percentile",
                    format!("{:.2}", report.p99_ms),
                    "ms",
                ),
            ];
            if let Some(shown) = report.on_screen_fps {
                figures.push((
                    "On screen",
                    "On screen (frame generation)",
                    format!("{shown:.0}"),
                    "fps",
                ));
            }
            let gap = 16.0;
            let w =
                ((width - gap * (figures.len() as f32 - 1.0)) / figures.len() as f32).max(120.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (label, row_label, value, unit) in &figures {
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        widgets::readout(ui, w, label, value, unit, 38.0);
                        let row = compared
                            .as_ref()
                            .and_then(|c| c.rows.iter().find(|r| r.label == *row_label));
                        match row {
                            Some(r) if !r.delta.is_empty() => {
                                delta(ui, &r.delta, r.verdict)
                                    .on_hover_text(verdict_words(r.verdict));
                            }
                            _ => {
                                ui.add_space(17.0);
                            }
                        }
                    });
                }
            });
            ui.add_space(14.0);
            widgets::range_meter(ui, report.low1_fps as f32, report.average_fps as f32, cap);
            // What the bar is, quietly under its scale.
            ui.label(
                RichText::new(match cap {
                    Some(c) => format!("Bar: 1% low to average · dashed tick: the {c:.0} fps cap"),
                    None => "Bar: 1% low to average · no cap".to_owned(),
                })
                .size(11.5)
                .color(FAINT),
            );
            // The rest of the run's line: what held the frame rate, the
            // shaders it compiled.
            for part in rest_of_line(&text) {
                icon_line(ui, Icon::Info, part, SOFT);
            }
            if let Some(why) = compared.as_ref().and_then(|c| c.not_comparable.as_ref()) {
                ui.add_space(2.0);
                chip(ui, "Not a fair comparison", WARN).on_hover_text(why.as_str());
            }
        });
        ui.add_space(40.0);
        if open {
            let ctx = ui.ctx().clone();
            self.go(Page::Runs, &ctx);
        }
    }

    /// The last run in Glass: one card, its figures side by side between
    /// hairlines, the range under them, and the averages of the runs kept
    /// as a line when there are two or more. True: open the Runs page.
    fn glass_last_run(
        &self,
        ui: &mut egui::Ui,
        latest: Option<&Run>,
        report: FrameReport,
        text: &str,
        compared: Option<&runs::Comparison>,
        cap: Option<f32>,
    ) -> bool {
        use super::glass::tokens as g;
        use super::glass::widgets as gw;
        let mut open = false;
        let sub = match (latest, compared.is_some()) {
            (Some(run), true) => format!("{} against the run before", short_name(run)),
            (Some(run), false) => short_name(run),
            (None, _) => "From the game's last line".to_owned(),
        };
        anim::entering(ui, |ui, _| {
            gw::section_head(ui, "Last run", &sub, |ui| {
                if compared.is_some() && button(ui, None, "Compare on the Runs page", false, true).clicked() {
                    open = true;
                }
            });
            gw::group(ui, |ui| {
                let mut figures: [(&str, &str, String, &str); 4] = [
                    ("Average", "Average", format!("{:.1}", report.average_fps), "fps"),
                    ("1% low", "1% low", format!("{:.1}", report.low1_fps), "fps"),
                    ("99th percentile", "99th percentile", format!("{:.2}", report.p99_ms), "ms"),
                    ("", "", String::new(), ""),
                ];
                let mut n = 3;
                if let Some(shown) = report.on_screen_fps {
                    figures[3] = ("On screen", "On screen (frame generation)", format!("{shown:.0}"), "fps");
                    n = 4;
                }
                let width = ui.available_width();
                // Thin rules between the figures, the full height of the row.
                let gap = 32.0;
                let w = (width - gap * (n as f32 - 1.0)) / n as f32;
                let row = ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (label, row_label, value, unit) in &figures[..n] {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            widgets::readout(ui, w, label, value, unit, 30.0);
                            match compared.and_then(|c| c.rows.iter().find(|r| r.label == *row_label).map(|r| (c, r))) {
                                Some((c, r)) if !r.delta.is_empty() => {
                                    delta(ui, &r.delta, judged(c, r.verdict)).on_hover_text(judged_words(c, r.verdict));
                                }
                                _ => ui.add_space(17.0),
                            }
                        });
                    }
                });
                let rect = row.response.rect;
                for i in 1..n {
                    let x = rect.left() + i as f32 * (w + gap) - gap / 2.0;
                    ui.painter().rect_filled(
                        Rect::from_min_max(pos2(x, rect.top() + 4.0), pos2(x + 1.0, rect.bottom() - 4.0)),
                        0.0,
                        g::SEPARATOR,
                    );
                }
                ui.add_space(10.0);
                widgets::range_meter(ui, report.low1_fps as f32, report.average_fps as f32, cap);
                ui.label(
                    RichText::new(match cap {
                        Some(c) => format!("Bar: 1% low to average · dashed tick: the {c:.0} fps cap"),
                        None => "Bar: 1% low to average · no cap".to_owned(),
                    })
                    .font(g::body(g::CAPTION))
                    .color(g::TEXT_3),
                );
                // The averages of the runs kept, oldest first, when there
                // are two or more: no allocation, the last 32 at most.
                let kept = &self.settings.runs;
                if kept.len() >= 2 {
                    let mut buf = [0.0f32; 32];
                    let from = kept.len().saturating_sub(buf.len());
                    let shown = &kept[from..];
                    for (b, r) in buf.iter_mut().zip(shown) {
                        *b = r.report.average_fps as f32;
                    }
                    let values = &buf[..shown.len()];
                    gw::icon_divider(ui);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new("Average, run by run").font(g::body(g::FOOTNOTE)).color(g::TEXT_2));
                            let (lo, hi) = values.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
                            ui.label(
                                RichText::new(format!("Last {} runs · {lo:.0} to {hi:.0} fps", values.len()))
                                    .font(g::body(g::CAPTION))
                                    .color(g::TEXT_3),
                            );
                        });
                        let room = ui.available_width();
                        gw::sparkline(ui, values, vec2(room, 40.0))
                            .on_hover_text("The average frame rate of each run kept, oldest at the left");
                    });
                }
                let rest = rest_of_line(text);
                if !rest.is_empty() {
                    gw::icon_divider(ui);
                    for part in rest {
                        // Each its own line, so each starts as a sentence.
                        icon_line(ui, Icon::Info, &super::glass::sentence(part), SOFT);
                    }
                }
                if let Some(why) = compared.and_then(|c| c.not_comparable.as_ref()) {
                    ui.add_space(2.0);
                    chip(ui, "Not a fair comparison", WARN).on_hover_text(why.as_str());
                }
            });
        });
        ui.add_space(gw::SECTION_GAP);
        open
    }

    /// What to try next, from the latest run's own figures (and the run it
    /// is compared with, and the card's time a timing run logged): in Glass
    /// first on the page once runs are kept (after a test under way), so it
    /// opens on what to do. A line's button sets its one setting as the
    /// Graphics page does.
    fn advice_card(&mut self, ui: &mut egui::Ui, kept: &[Run], found: Option<&Found>) {
        let (latest, other) = runs::pair(kept, self.compare_with);
        let Some(latest) = latest else {
            return;
        };
        let items = advice::advise_on(latest, other.map(|(_, r)| r), found.map(|f| &f.times), self.refresh_hz);
        let settings = &self.settings;
        let mut picked = None;
        card_with(
            ui,
            Icon::Spark,
            "What to try next",
            |ui| {
                ui.label(
                    RichText::new(format!("From {}", short_name(latest)))
                        .size(12.5)
                        .color(WEAK),
                )
                .on_hover_text(
                    "From the latest run's own figures, the smallest cost to the picture first, \
                     one step at a time",
                );
            },
            |ui| {
                if super::glass::on() {
                    picked = glassview::advice_rows(ui, &items, settings);
                    return;
                }
                let mut first_button = true;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    if let Some(apply) = advice_row(ui, item, settings, &mut first_button) {
                        picked = Some(apply);
                    }
                }
            },
        );
        if let Some(apply) = picked {
            apply.set(&mut self.settings);
            let ctx = ui.ctx().clone();
            self.toast(&ctx, Icon::Check, GOOD, apply.done());
        }
    }

    /// Glass: what each setting did to the frame rate on this PC, from the
    /// pairs of runs that differ in it alone (`crate::costs`).
    fn costs_card(&mut self, ui: &mut egui::Ui) {
        let rows = crate::costs::shown(&self.settings.costs);
        let next = crate::costs::not_learned(&self.settings.costs);
        card_with(
            ui,
            Icon::Bars,
            "What each setting costs here",
            |ui| {
                ui.label(RichText::new("How it learns").size(12.5).color(WEAK)).on_hover_text(
                    "Each pair of runs that differ in one setting only, both played a few minutes, not compiling \
                     and not held at the frame-rate cap. Kept after the runs themselves drop off.",
                );
            },
            |ui| glassview::cost_rows(ui, &rows, &next),
        );
    }

    fn compare_card(&mut self, ui: &mut egui::Ui, kept: &[Run], found: Option<&Found>, now: u64) {
        let (latest, other) = runs::pair(kept, self.compare_with);
        let mut copy = false;
        let mut pick = None;
        card_with(
            ui,
            Icon::Gauge,
            "Compare runs",
            |ui| {
                let any = latest.is_some() || found.is_some();
                if super::widgets::copy_button(ui, "Copy report", true, any)
                    .on_hover_text(
                        "The two runs compared here, the switches that differ and where the frame time goes, \
                         as plain text to paste in a message",
                    )
                    .clicked()
                {
                    copy = true;
                }
            },
            |ui| match (latest, other) {
                _ if super::glass::on() => pick = glassview::compare_body(ui, kept, latest, other, now),
                (None, _) => icon_line(
                    ui,
                    Icon::Info,
                    "No run kept yet. When the game closes, its average, 99th percentile and 1% low are kept \
                     here with the switches it started with.",
                    WEAK,
                ),
                (Some(new), None) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(run_name(new, now))
                                .font(semibold(14.0))
                                .color(TEXT),
                        )
                        .on_hover_text(runs::when(new.ended));
                        tags(ui, new);
                    });
                    ui.label(
                        RichText::new(figures_line(new))
                            .font(mono(12.5))
                            .color(SOFT),
                    );
                    ui.add_space(8.0);
                    icon_line(
                        ui,
                        Icon::Info,
                        "Play once more to compare: the next run shows beside this one, with the switches that \
                         changed.",
                        WEAK,
                    );
                }
                (Some(new), Some((at, old))) => pick = comparison(ui, kept, new, at, old, now),
            },
        );
        if let Some(i) = pick {
            self.compare_with = Some(i);
        }
        if copy {
            let card = self.card.as_ref().map(|c| c.summary());
            let source = found.map(|f| log_name(&f.log));
            let times = found.zip(source.as_deref()).map(|(f, s)| (&f.times, s));
            let text = runs::report(
                crate::VERSION,
                card.as_deref(),
                latest,
                other.map(|(_, r)| r),
                times,
            );
            let ctx = ui.ctx().clone();
            ctx.copy_text(text);
            self.toast(
                &ctx,
                Icon::Check,
                GOOD,
                "Report copied: paste it where you keep notes or ask for help.",
            );
        }
    }

    fn card_times_card(&mut self, ui: &mut egui::Ui, found: Option<&Found>, now: u64) {
        let busy = self.card_times_busy.load(Ordering::Relaxed);
        let time = ui.input(|i| i.time);
        let timing_next = self.settings.card_times;
        let mut open: Option<PathBuf> = None;
        let mut time_next = false;
        card_with(
            ui,
            Icon::Bars,
            "Where frame time goes",
            |ui| {
                if busy {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    widgets::spinner(ui.painter(), r.center(), 7.0, time, ACCENT);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(250));
                } else if let Some(f) = found
                    && button(ui, Some(Icon::Log), "Open log", false, true)
                        .on_hover_text(f.log.display().to_string())
                        .clicked()
                {
                    open = Some(f.log.clone());
                }
            },
            |ui| match found {
                None if busy => {
                    ui.label(
                        RichText::new("Reading logs\\play.log…")
                            .size(13.0)
                            .color(WEAK),
                    );
                }
                None if super::glass::on() => time_next = glassview::times_empty(ui, timing_next),
                None => {
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Time one run: when the game closes, the card's time by kind of work shows here, \
                                 heaviest first. Costs a few fps for that run, then turns itself off.",
                            )
                            .size(13.0)
                            .color(SOFT),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    if timing_next {
                        ok_line(ui, "On: the next run is timed, then it turns itself off.");
                    } else if button(ui, Some(Icon::Bars), "Time the next run", false, true)
                        .on_hover_text(
                            "Turns on \"Where frame time goes (one run)\" on the Graphics page",
                        )
                        .clicked()
                    {
                        time_next = true;
                    }
                }
                Some(f) => card_times(ui, f, now),
            },
        );
        if let Some(path) = open {
            run::open(&path);
        }
        if time_next {
            self.settings.card_times = true;
        }
    }

    fn kept_card(&mut self, ui: &mut egui::Ui, kept: &[Run], now: u64) {
        let Some(last) = kept.len().checked_sub(1) else {
            return;
        };
        let compared = runs::pair(kept, self.compare_with).1.map(|(i, _)| i);
        let most = kept
            .iter()
            .map(|r| r.report.average_fps)
            .fold(0.0, f64::max)
            .max(1.0);
        let mut pick = None;
        let mut share = None;
        card_with(
            ui,
            Icon::Clock,
            "Kept runs",
            |ui| {
                ui.label(
                    RichText::new(format!("{} of {}", kept.len(), runs::KEPT))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                if super::glass::on() {
                    glassview::kept_rows(ui, kept, now, compared, &mut pick, &mut share);
                    return;
                }
                for (row, (i, run)) in kept.iter().enumerate().rev().enumerate() {
                    if i != last {
                        divider(ui);
                    }
                    ui.horizontal(|ui| {
                        let right = 200.0;
                        ui.vertical(|ui| {
                            ui.set_width((ui.available_width() - right).max(200.0));
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(run_name(run, now))
                                        .font(semibold(13.5))
                                        .color(TEXT),
                                )
                                .on_hover_text(runs::when(run.ended));
                                tags(ui, run);
                            });
                            ui.label(
                                RichText::new(figures_line(run))
                                    .font(mono(12.0))
                                    .color(SOFT),
                            );
                            run_bar(ui, &run.report, most, row, i == last);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, None, "Share", false, true)
                                .on_hover_text("A picture of this run's figures to post")
                                .clicked()
                            {
                                share = Some(i);
                            }
                            if i == last {
                                chip(ui, "Latest", ACCENT);
                            } else if Some(i) == compared {
                                chip(ui, "Compared", WEAK);
                            } else if button(ui, None, "Compare", false, true)
                                .on_hover_text("Compare the latest run with this one")
                                .clicked()
                            {
                                pick = Some(i);
                            }
                        });
                    });
                }
            },
        );
        if let Some(i) = pick {
            self.compare_with = Some(i);
        }
        if let Some(run) = share.and_then(|i| kept.get(i)) {
            self.share_run(run);
        }
    }
}

/// What a run's line says after its figures: what held the frame rate,
/// the shaders it compiled.
fn rest_of_line(text: &str) -> Vec<&str> {
    text.split(" · ")
        .filter(|part| {
            !(part.ends_with(" fps average")
                || part.starts_with("99th percentile ")
                || part.starts_with("1% low ")
                || (part.starts_with("about ") && part.ends_with(" fps on screen")))
        })
        .collect()
}

/// A kept run's average as a bar on the scale of the fastest kept, its 1%
/// low a mark on it: the latest in the accent. Draws in after its row.
fn run_bar(ui: &mut egui::Ui, report: &FrameReport, most: f64, row: usize, latest: bool) {
    let w = ui.available_width().min(420.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
    let t = anim::sweep(ui.ctx(), 0.15 + row as f32 * 0.03, motion::SLOW);
    let p = ui.painter();
    let y = rect.center().y;
    p.rect_filled(
        Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + 1.0)),
        0.0,
        HAIRLINE,
    );
    let share = |v: f64| (v / most).clamp(0.0, 1.0) as f32 * t;
    let colour = if latest { ACCENT } else { WEAK };
    p.rect_filled(
        Rect::from_min_max(
            pos2(rect.left(), y - 1.0),
            pos2(rect.left() + w * share(report.average_fps), y + 2.0),
        ),
        0.0,
        colour,
    );
    let lx = rect.left() + w * share(report.low1_fps);
    p.rect_filled(
        Rect::from_center_size(pos2(lx, y + 0.5), vec2(1.5, 7.0)),
        0.0,
        TEXT.gamma_multiply(t),
    );
}

/// The badge colour of a line of advice, as a bar down its left.
fn tone_colour(tone: Tone) -> Color32 {
    match tone {
        Tone::Try | Tone::Caution => ACCENT,
        Tone::Note => EDGE_HI,
        Tone::Better | Tone::Calm => GOOD,
        Tone::Worse => BAD,
    }
}

/// One line of "What to try next": a bar in its tone, its title and why,
/// and the button for its setting at the right while the next start would
/// not already take it (the first such button in the accent). Gives the
/// setting when its button was clicked.
fn advice_row(
    ui: &mut egui::Ui,
    item: &Advice,
    settings: &Settings,
    first_button: &mut bool,
) -> Option<Apply> {
    let colour = tone_colour(item.tone);
    let offered = item
        .apply
        .filter(|a| !a.is_set(settings) && !a.overridden(settings));
    let label = offered.map(Apply::label);
    let button_w = label.as_ref().map_or(0.0, |l| {
        ui.painter()
            .layout_no_wrap(l.clone(), semibold(13.0), TEXT)
            .size()
            .x
            + 28.0
            + 16.0
    });
    let mut clicked = None;
    let row = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        // Room for the bar down the left.
        ui.allocate_exact_size(vec2(4.0, 1.0), Sense::hover());
        let room = (ui.available_width() - button_w).max(200.0);
        ui.vertical(|ui| {
            ui.set_width(room);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add(
                Label::new(
                    RichText::new(&item.title)
                        .font(semibold(14.5))
                        .color(TEXT),
                )
                .wrap(),
            );
            ui.add(Label::new(RichText::new(&item.why).size(13.0).color(SOFT)).wrap());
            if let Some(apply) = item.apply {
                if apply.overridden(settings) {
                    ui.add_space(2.0);
                    note_line(
                        ui,
                        Icon::Warn,
                        WARN,
                        &format!(
                            "An extra line on the Tools page sets {}, which wins over the launcher's own \
                             setting.",
                            apply.var()
                        ),
                    );
                } else if apply.is_set(settings) {
                    ui.add_space(2.0);
                    note_line(ui, Icon::Check, GOOD, &apply.when_set());
                }
            }
        });
        if let (Some(apply), Some(label)) = (offered, &label) {
            let primary = std::mem::take(first_button);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if button(ui, None, label, primary, true)
                    .on_hover_text(
                        "Sets this one setting as the Graphics page does; the next start takes it",
                    )
                    .clicked()
                {
                    clicked = Some(apply);
                }
            });
        }
    });
    let r = row.response.rect;
    let t = anim::reveal(ui.ctx(), row.response.id.with("bar"), motion::MOVE);
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, vec2(2.0, r.height() * t)),
        0.0,
        colour,
    );
    clicked
}

/// A line under a line of advice, at the size of its why: the glyph in
/// its colour, the words in the text's own.
fn note_line(ui: &mut egui::Ui, icon: Icon, colour: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 17.0), Sense::hover());
        paint_icon(ui.painter(), icon, rect.center(), 10.0, colour);
        ui.add(Label::new(RichText::new(text).size(12.5).color(SOFT)).wrap());
    });
}

/// The latest run against `old` (at `at` among `kept`): the picker, the
/// figures side by side with a pair of bars each, the switches that differ
/// and whether the two compare at all. Gives the run picked instead, if one
/// was.
fn comparison(
    ui: &mut egui::Ui,
    kept: &[Run],
    new: &Run,
    at: usize,
    old: &Run,
    now: u64,
) -> Option<usize> {
    let mut pick = None;
    let caption_w = 72.0;
    ui.horizontal(|ui| {
        caption(ui, "Latest", caption_w);
        ui.label(
            RichText::new(run_name(new, now))
                .font(semibold(13.5))
                .color(TEXT),
        )
        .on_hover_text(runs::when(new.ended));
        tags(ui, new);
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        caption(ui, "Against", caption_w);
        let open = Id::unique("compare_with-open");
        let shown = egui::ComboBox::from_id_salt("compare_with")
            .width(360.0)
            .selected_text(RichText::new(run_name(old, now)).color(TEXT))
            .icon(widgets::chevron_icon(open))
            .show_ui(ui, |ui| {
                // Newest first; the latest is left out, as it is the one compared.
                for (row, (i, run)) in kept.iter().enumerate().rev().skip(1).enumerate() {
                    let t = widgets::unfold(ui, open, row);
                    ui.scope(|ui| {
                        ui.multiply_opacity(t);
                        if ui
                            .selectable_label(i == at, picker_name(run, now))
                            .clicked()
                        {
                            pick = Some(i);
                        }
                    });
                }
            });
        if shown.inner.is_none() {
            widgets::folded(ui, open);
        }
        tags(ui, old);
    });

    let c = runs::compare(new, old);
    ui.add_space(14.0);
    compare_table(ui, &c, &short_name(old));

    ui.add_space(14.0);
    ui.label(widgets::caps_job(
        "Switches that differ",
        display_strong(11.0),
        TEXT,
    ));
    ui.add_space(2.0);
    if c.switches_unknown || new.switches.is_empty() {
        icon_line(
            ui,
            Icon::Info,
            "Not known: one of the two was kept before the launcher kept the switches a run starts with.",
            WEAK,
        );
    } else if c.changed.is_empty() {
        icon_line(
            ui,
            Icon::Check,
            "None: both runs started with the same switches.",
            SOFT,
        );
    } else {
        for change in &c.changed {
            icon_line(ui, Icon::Bolt, &change.line(), TEXT);
        }
    }
    if let Some(why) = &c.not_comparable {
        ui.add_space(8.0);
        callout(ui, Icon::Warn, WARN, why);
    }
    pick
}

/// The figures of two runs as a table: a row each with the latest, the
/// other and the change, and under each figure a pair of bars (the latest
/// in the accent) that draw in one row after another.
fn compare_table(ui: &mut egui::Ui, c: &runs::Comparison, old_name: &str) {
    let width = ui.available_width();
    let label_w = (width * 0.3).clamp(130.0, 220.0);
    let col = ((width - label_w) / 3.0).max(80.0);
    let (head, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let p = ui.painter();
    for (i, words) in ["Latest", old_name, "Change"].iter().enumerate() {
        widgets::paint_caps(
            p,
            pos2(head.left() + label_w + col * i as f32, head.top()),
            Align2::LEFT_TOP,
            words,
            10.5,
            WEAK,
        );
    }
    for (index, row) in c.rows.iter().enumerate() {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        let t = anim::sweep(ui.ctx(), 0.1 + index as f32 * 0.035, motion::SLOW);
        let p = ui.painter();
        p.rect_filled(
            Rect::from_min_size(rect.left_top(), vec2(width, 1.0)),
            0.0,
            HAIRLINE,
        );
        let y = rect.top() + 9.0;
        p.text(
            pos2(rect.left(), y),
            Align2::LEFT_TOP,
            row.label,
            regular(13.0),
            SOFT,
        );
        widgets::paint_figure(
            p,
            pos2(rect.left() + label_w, y - 1.0),
            Align2::LEFT_TOP,
            &row.new,
            semibold(14.0),
            TEXT,
        );
        widgets::paint_figure(
            p,
            pos2(rect.left() + label_w + col, y),
            Align2::LEFT_TOP,
            &row.old,
            regular(13.0),
            SOFT,
        );
        if !row.delta.is_empty() {
            widgets::paint_figure(
                p,
                pos2(rect.left() + label_w + col * 2.0, y),
                Align2::LEFT_TOP,
                &row.delta,
                semibold(13.0),
                verdict_colour(row.verdict),
            );
        }
        // The pair of bars, on one scale for the row.
        // Not for the time played: its figures are words and numbers.
        if let (Some(n), Some(o)) = (number(&row.new), number(&row.old))
            && row.label != "Played"
        {
            let most = n.max(o).max(f64::MIN_POSITIVE);
            let bar_w = col * 2.0 - 24.0;
            let left = rect.left() + label_w;
            for (k, (v, colour)) in [(n, ACCENT), (o, WEAK)].into_iter().enumerate() {
                let by = rect.bottom() - 9.0 + k as f32 * 3.0;
                let w = bar_w * (v / most) as f32 * t;
                p.rect_filled(
                    Rect::from_min_size(pos2(left, by), vec2(w.max(1.0), 2.0)),
                    0.0,
                    colour,
                );
            }
        }
        if !row.delta.is_empty() {
            response.on_hover_text(verdict_words(row.verdict));
        }
    }
    let end = ui.cursor().top();
    ui.painter().rect_filled(
        Rect::from_min_size(pos2(ui.cursor().left(), end), vec2(width, 1.0)),
        0.0,
        HAIRLINE,
    );
}

/// The card's time a timing run logged: where it came from, each queue's
/// time, and the heaviest kinds of work as bars that draw in one after
/// another.
fn card_times(ui: &mut egui::Ui, found: &Found, now: u64) {
    let t = &found.times;
    let mut about = format!("From {}", log_name(&found.log));
    if found.written > 0 {
        about.push_str(&format!(", written {}", fmt::ago(found.written, now)));
    }
    if let Some(frames) = t.frames {
        about.push_str(&format!(
            ", per frame over {} frames",
            fmt::count(frames as u64)
        ));
    }
    about.push_str(". A timing run: the timing costs a few fps, so its fps is not for comparing.");
    ui.add(Label::new(RichText::new(about).size(12.5).color(WEAK)).wrap());
    ui.add_space(10.0);

    let queues: Vec<(String, String)> =
        [(t.graphics, "graphics queue"), (t.compute, "compute queue")]
            .into_iter()
            .filter_map(|(q, name)| {
                q.map(|(ms, kinds)| (format!("{ms:.2} ms"), format!("{name} · {kinds} kinds")))
            })
            .collect();
    if !queues.is_empty() {
        let gap = 12.0;
        let w = ((ui.available_width() - gap) / 2.0).max(140.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for (value, what) in &queues {
                stat(ui, w, Icon::Gauge, TEXT, value, what);
            }
        });
        ui.add_space(14.0);
    }

    let shown: Vec<&Entry> = t.heaviest.iter().take(runs::HEAVIEST_SHOWN).collect();
    if shown.is_empty() {
        icon_line(
            ui,
            Icon::Info,
            "The log's line was cut before its heaviest kinds of work.",
            WEAK,
        );
        return;
    }
    ui.label(widgets::caps_job(
        "The heaviest, in ms a frame",
        display_strong(11.0),
        TEXT,
    ));
    ui.add_space(2.0);
    let mut kinds: Vec<Kind> = Vec::new();
    for e in &shown {
        let kind = cardtimes::kind(&e.name);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for kind in kinds {
            let colour = if kind == Kind::Idle { WARN } else { WEAK };
            chip(ui, kind_words(kind), colour);
        }
    });
    ui.add_space(10.0);
    let most = shown.iter().map(|e| e.ms).fold(0.0, f64::max);
    for (i, e) in shown.into_iter().enumerate() {
        bar(ui, e, most, i);
    }
}

/// One kind of work: its name and time over a bar as long as its share of
/// the heaviest, then what it is when its name says. The `index`th draws
/// in a moment after the one above it.
fn bar(ui: &mut egui::Ui, e: &Entry, most: f64, index: usize) {
    let (name, compute) = e.plain_name();
    let colour = kind_colour(cardtimes::kind(&e.name));
    let grow = anim::sweep(ui.ctx(), 0.15 + index as f32 * 0.04, motion::SLOW);
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let p = ui.painter();
    let value = format!("{:.2} ms", e.ms);
    let value_w = p
        .layout_no_wrap(value.clone(), semibold(13.0), TEXT)
        .size()
        .x
        + 8.0;
    let tag = compute.then(|| {
        p.layout_job(widgets::caps_job(
            "compute queue",
            display_strong(9.5),
            WEAK,
        ))
    });
    let tag_w = tag.as_ref().map_or(0.0, |g| g.size().x + 20.0);
    // The draws' names carry their programs' hashes: cut rather than wrap,
    // the whole name is in the tooltip.
    let mut job =
        LayoutJob::single_section(name.to_owned(), TextFormat::simple(regular(13.0), TEXT));
    job.wrap = TextWrapping::truncate_at_width((w - value_w - tag_w - 16.0).max(40.0));
    let text = p.layout_job(job);
    let mid = rect.top() + 9.0;
    let text_w = text.size().x;
    p.galley(pos2(rect.left(), mid - text.size().y / 2.0), text, TEXT);
    if let Some(tag) = tag {
        let r = Rect::from_min_size(
            pos2(rect.left() + text_w + 8.0, mid - 8.0),
            vec2(tag.size().x + 10.0, 16.0),
        );
        p.rect_stroke(r, 2.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
        p.galley(r.center() - tag.size() / 2.0, tag, WEAK);
    }
    widgets::paint_figure(
        p,
        pos2(rect.right(), mid),
        Align2::RIGHT_CENTER,
        &value,
        semibold(13.0),
        TEXT,
    );
    let track = Rect::from_min_size(pos2(rect.left(), rect.top() + 21.0), vec2(w, 1.0));
    p.rect_filled(track, 0.0, HAIRLINE);
    let share = if most > 0.0 {
        (e.ms / most) as f32
    } else {
        0.0
    };
    // A sliver even for the lightest, so every row reads as a bar.
    let fill_w = (w * share).max(4.0) * grow;
    p.rect_filled(
        Rect::from_min_size(pos2(track.left(), track.top() - 1.0), vec2(fill_w, 3.0)),
        0.0,
        colour,
    );

    let mut tip = format!("{}\n{:.3} ms a frame", e.name, e.ms);
    if let Some(n) = e.stretches {
        tip.push_str(&format!(" in {n:.1} stretches"));
    }
    if let Some(longest) = e.longest_ms {
        tip.push_str(&format!(", the longest {longest:.2} ms"));
    }
    response.on_hover_text(tip);
    if let Some(words) = cardtimes::explain(&e.name) {
        ui.add(Label::new(RichText::new(words).size(12.5).color(WEAK)).wrap());
    }
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::{glass_order, judged, judged_words, number, rest_of_line, verdict_words, Section, Shows};
    use crate::runs::{Comparison, Verdict};

    #[test]
    fn the_runs_page_leads_with_what_runs_say_and_waits_below() {
        use Section::*;
        // Before a run: the way to a first one leads, as it always did.
        assert_eq!(
            glass_order(false, Shows::default()),
            [Test, Share, Best, Stutter, Advice, Compare, Costs, Times, Bench, Kept]
        );
        // Runs kept, nothing else yet: what to try next and the comparison
        // first, the cards still waiting for a run under the kept runs.
        assert_eq!(
            glass_order(true, Shows::default()),
            [Share, Advice, Compare, Bench, Kept, Test, Best, Stutter, Costs, Times]
        );
        // A test under way stays on top; a stutter map and learned costs
        // join the lead, in the page's own order.
        let some = Shows { test: true, stutter: true, costs: true, ..Shows::default() };
        assert_eq!(glass_order(true, some), [Test, Share, Advice, Compare, Stutter, Costs, Bench, Kept, Best, Times]);
        // Every section once, whatever shows.
        let all = Shows { test: true, best: true, stutter: true, costs: true, times: true };
        for (has, shows) in [(false, all), (true, all), (true, Shows::default())] {
            let mut order = glass_order(has, shows);
            assert_eq!(order.len(), 10);
            order.sort_by_key(|s| *s as u8);
            order.dedup();
            assert_eq!(order.len(), 10);
        }
    }

    #[test]
    fn an_unfair_comparison_paints_no_change_better_or_worse() {
        let fair = Comparison { rows: Vec::new(), changed: Vec::new(), switches_unknown: false, not_comparable: None };
        for v in [Verdict::Better, Verdict::Worse, Verdict::Same, Verdict::Neutral] {
            assert_eq!(judged(&fair, v), v);
            assert_eq!(judged_words(&fair, v), verdict_words(v));
        }
        let why = "Not a fair comparison: the frame-rate caps differ (80 fps and 144 fps).";
        let unfair = Comparison { not_comparable: Some(why.into()), ..fair };
        for v in [Verdict::Better, Verdict::Worse, Verdict::Same] {
            assert_eq!(judged(&unfair, v), Verdict::Neutral);
        }
        assert_eq!(
            judged_words(&unfair, Verdict::Worse),
            "Not judged better or worse. Not a fair comparison: the frame-rate caps differ (80 fps and 144 fps)."
        );
    }

    #[test]
    fn the_figures_of_a_row_are_read_for_its_bars() {
        assert_eq!(number("88.0 fps"), Some(88.0));
        assert_eq!(number("12.40 ms"), Some(12.4));
        assert_eq!(number("1,204"), Some(1204.0));
        assert_eq!(number("62%"), Some(62.0));
        assert_eq!(number("-"), None);
    }

    #[test]
    fn the_rest_of_a_run_line_leaves_out_the_figures_shown_large() {
        let line = "88.0 fps average · 99th percentile 16.40 ms · 1% low 61.2 fps · about 170 fps on screen · card busy 70%";
        assert_eq!(rest_of_line(line), vec!["card busy 70%"]);
    }
}
