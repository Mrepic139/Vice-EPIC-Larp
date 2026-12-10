//! The Runs page: what to try next from the latest run's own figures, the
//! latest run beside another kept one (the figures, the switches that
//! differ, whether the two compare at all), the card's time a timing run
//! logged as bars, the runs kept, and "Copy report". Also the Play page's
//! strip under its figures: the last run against the one before.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Color32, Label, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    TextFormat, pos2, vec2,
};

use super::pages::header;
use super::theme::*;
use super::widgets::{
    self, Icon, button, callout, card_with, divider, icon_line, ok_line, paint_icon, stat,
};
use super::{App, Page};
use crate::advice::{self, Advice, Apply, Tone};
use crate::cardtimes::{self, Entry, Found, Kind};
use crate::config::Settings;
use crate::fmt;
use crate::run;
use crate::runs::{self, Run, Verdict};

/// How long the bars take to grow once the page opens.
const GROW_SECS: f64 = 0.6;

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

/// The bars take the colours the launcher already gives these kinds of work:
/// the brand's for the game's own, violet for frame generation, amber for a
/// card left waiting.
fn kind_colour(kind: Kind) -> Color32 {
    match kind {
        Kind::Idle => WARN,
        Kind::FrameGeneration => VIOLET,
        Kind::Upscaling => ACCENT_2,
        Kind::Copies => lerp_colour(INTEL_BLUE, Color32::WHITE, 0.3),
        Kind::RayTracing => GOOD,
        Kind::Game => ACCENT,
        Kind::Other => SOFT,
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

/// The picker's list has no room for chips: the tags go in words.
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

/// Why a run's figures say less than they seem to, as chips.
fn tags(ui: &mut egui::Ui, run: &Run) {
    if run.compile_run() {
        pill(ui, "Compile run", WARN).on_hover_text(format!(
            "{} shaders compiled during this run, so its lows are mostly compiles. \
             The next run, with them cached, is the one to compare.",
            fmt::count(run.report.compiled.unwrap_or(0))
        ));
    }
    if run.timing_run() {
        pill(ui, "Timing run", VIOLET).on_hover_text(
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
            ui.label(RichText::new(text).size(12.5).color(WEAK));
        },
    );
}

/// The launcher's chip at a size known before it is placed. `widgets::chip`
/// is a frame around a label: a wrapping row squeezes its text onto lines of
/// its own rather than moving it to the next row, and a centred layout
/// stretches it to the height of what stands beside it.
fn pill(ui: &mut egui::Ui, text: &str, colour: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(11.5), colour);
    let size = galley.size() + vec2(20.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let round = rect.height() / 2.0;
    p.rect_filled(rect, round, colour.gamma_multiply(0.16));
    p.rect_stroke(
        rect,
        round,
        Stroke::new(1.0, colour.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
    p.galley(rect.center() - galley.size() / 2.0, galley, colour);
    response
}

/// `logs\play.log`, as the player finds it next to the launcher.
fn log_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(
        || "play.log".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!("logs\\{name}")
}

impl App {
    pub(super) fn runs_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Runs",
            &format!(
                "The last {} runs, kept when the game closes: the latest beside another, the switches that \
                 changed between them, and where the frame time goes.",
                runs::KEPT
            ),
        );
        // A copy, so the cards can set what they change on `self` after.
        let kept = self.settings.runs.clone();
        let found = self.found_card_times();
        let now = fmt::now();
        self.advice_card(ui, &kept, found.as_ref());
        self.compare_card(ui, &kept, found.as_ref(), now);
        self.card_times_card(ui, found.as_ref(), now);
        self.kept_card(ui, &kept, now);
    }

    /// Under the Play page's figures: the last run in a line and, once there
    /// is a run before it, how it went against that one.
    pub(super) fn last_run_strip(&mut self, ui: &mut egui::Ui) {
        let text = match self.settings.runs.last() {
            _ if !self.settings.last_report.is_empty() => self.settings.last_report.clone(),
            Some(run) => run.report.short(),
            None => return,
        };
        ui.add_space(10.0);
        icon_line(ui, Icon::Gauge, &format!("Last run: {text}"), ACCENT);
        let mut open = false;
        if let [.., old, new] = self.settings.runs.as_slice() {
            let c = runs::compare(new, old);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                // Under the text of the line above, past its icon.
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Against the run before:")
                        .size(12.5)
                        .color(WEAK),
                );
                for row in c.rows.iter().filter(|r| r.verdict != Verdict::Neutral) {
                    // "On screen (frame generation)" is "On screen" here.
                    let label = row.label.split(" (").next().unwrap_or(row.label);
                    pill(
                        ui,
                        &format!("{label} {}", row.delta),
                        verdict_colour(row.verdict),
                    )
                    .on_hover_text(verdict_words(row.verdict));
                }
                if let Some(why) = &c.not_comparable {
                    pill(ui, "Not a fair comparison", WARN).on_hover_text(why.as_str());
                }
                let link = ui
                    .add(
                        Label::new(
                            RichText::new("Compare on the Runs page")
                                .size(12.5)
                                .color(ACCENT),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if link.clicked() {
                    open = true;
                }
            });
        }
        if open {
            let ctx = ui.ctx().clone();
            self.go(Page::Runs, &ctx);
        }
    }

    /// What to try next, from the latest run's own figures (and the run it
    /// is compared with, and the card's time a timing run logged): first on
    /// the page, so it opens on what to do. A line's button sets its one
    /// setting as the Graphics page does.
    fn advice_card(&mut self, ui: &mut egui::Ui, kept: &[Run], found: Option<&Found>) {
        let (latest, other) = runs::pair(kept, self.compare_with);
        let Some(latest) = latest else {
            return;
        };
        let items = advice::advise(latest, other.map(|(_, r)| r), found.map(|f| &f.times));
        let settings = &self.settings;
        let mut picked = None;
        card_with(
            ui,
            Icon::Spark,
            "What to try next",
            |ui| {
                ui.label(
                    RichText::new(format!("From {}", short_name(latest)))
                        .size(12.0)
                        .color(WEAK),
                )
                .on_hover_text(
                    "From the latest run's own figures, the smallest cost to the picture first, \
                     one step at a time",
                );
            },
            |ui| {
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
                if button(ui, Some(Icon::Log), "Copy report", true, any)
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
        let grow = ease_out(((time - self.page_since) / GROW_SECS) as f32);
        if grow < 1.0 {
            ui.ctx().request_repaint();
        }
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
                    widgets::spinner(ui.painter(), r.center(), 7.0, time, ACCENT_2);
                    ui.ctx().request_repaint();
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
                None => {
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Turn on \"Where frame time goes (one run)\" and play: when the game closes, the \
                                 card's time by kind of work shows here as bars, the heaviest first, with a word \
                                 on what each is. It costs a few fps for that run and turns itself off after.",
                            )
                            .size(13.0)
                            .color(WEAK),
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
                Some(f) => card_times(ui, f, grow, now),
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
        let mut pick = None;
        card_with(
            ui,
            Icon::Clock,
            "Kept runs",
            |ui| {
                ui.label(
                    RichText::new(format!("{} of {}", kept.len(), runs::KEPT))
                        .size(12.0)
                        .color(WEAK),
                );
            },
            |ui| {
                for (i, run) in kept.iter().enumerate().rev() {
                    if i != last {
                        divider(ui);
                    }
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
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
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if i == last {
                                pill(ui, "Latest", ACCENT);
                            } else if Some(i) == compared {
                                pill(ui, "Compared", ACCENT_2);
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
    }
}

fn tone_look(tone: Tone) -> (Icon, Color32) {
    match tone {
        Tone::Try => (Icon::Bolt, ACCENT_2),
        Tone::Note => (Icon::Info, SOFT),
        Tone::Caution => (Icon::Warn, WARN),
        Tone::Better => (Icon::Gauge, GOOD),
        Tone::Worse => (Icon::Gauge, BAD),
        Tone::Calm => (Icon::Check, GOOD),
    }
}

/// One line of "What to try next": its badge, its title and why, and the
/// button for its setting at the right while the next start would not
/// already take it (the first such button in the brand's colour). Gives the
/// setting when its button was clicked.
fn advice_row(
    ui: &mut egui::Ui,
    item: &Advice,
    settings: &Settings,
    first_button: &mut bool,
) -> Option<Apply> {
    let (icon, colour) = tone_look(item.tone);
    let offered = item
        .apply
        .filter(|a| !a.is_set(settings) && !a.overridden(settings));
    let label = offered.map(Apply::label);
    let button_w = label.as_ref().map_or(0.0, |l| {
        ui.painter()
            .layout_no_wrap(l.clone(), semibold(13.5), TEXT)
            .size()
            .x
            + 52.0
            + 16.0
    });
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 9.0, colour.gamma_multiply(0.14));
        paint_icon(p, icon, r.center(), 14.0, colour);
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
            ui.add(Label::new(RichText::new(&item.why).size(12.5).color(WEAK)).wrap());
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
                if button(ui, Some(Icon::Check), label, primary, true)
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
    clicked
}

/// A line under a line of advice, at the size of its why.
fn note_line(ui: &mut egui::Ui, icon: Icon, colour: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 17.0), Sense::hover());
        paint_icon(ui.painter(), icon, rect.center(), 10.0, colour);
        ui.add(Label::new(RichText::new(text).size(12.5).color(colour)).wrap());
    });
}

/// The latest run against `old` (at `at` among `kept`): the picker, the
/// figures side by side, the switches that differ and whether the two
/// compare at all. Gives the run picked instead, if one was.
fn comparison(
    ui: &mut egui::Ui,
    kept: &[Run],
    new: &Run,
    at: usize,
    old: &Run,
    now: u64,
) -> Option<usize> {
    let mut pick = None;
    let caption_w = 64.0;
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
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        caption(ui, "Against", caption_w);
        egui::ComboBox::from_id_salt("compare_with")
            .width(360.0)
            .selected_text(RichText::new(run_name(old, now)).color(TEXT))
            .show_ui(ui, |ui| {
                // Newest first; the latest is left out, as it is the one compared.
                for (i, run) in kept.iter().enumerate().rev().skip(1) {
                    if ui
                        .selectable_label(i == at, picker_name(run, now))
                        .clicked()
                    {
                        pick = Some(i);
                    }
                }
            });
        tags(ui, old);
    });

    let c = runs::compare(new, old);
    ui.add_space(12.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(15, 17, 24))
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("compare_grid")
                .num_columns(4)
                .spacing(vec2(32.0, 9.0))
                .show(ui, |ui| {
                    let old_name = short_name(old);
                    for head in ["", "Latest", old_name.as_str(), "Change"] {
                        ui.label(RichText::new(head).size(12.0).color(FAINT));
                    }
                    ui.end_row();
                    for row in &c.rows {
                        ui.label(RichText::new(row.label).size(13.0).color(SOFT));
                        ui.label(RichText::new(&row.new).font(semibold(13.5)).color(TEXT));
                        ui.label(RichText::new(&row.old).size(13.0).color(SOFT));
                        if row.delta.is_empty() {
                            ui.label("");
                        } else {
                            pill(ui, &row.delta, verdict_colour(row.verdict))
                                .on_hover_text(verdict_words(row.verdict));
                        }
                        ui.end_row();
                    }
                });
        });

    ui.add_space(12.0);
    ui.label(
        RichText::new("Switches that differ")
            .font(semibold(13.5))
            .color(TEXT),
    );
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
            icon_line(ui, Icon::Bolt, &change.line(), ACCENT_2);
        }
    }
    if let Some(why) = &c.not_comparable {
        ui.add_space(8.0);
        callout(ui, Icon::Warn, WARN, why);
    }
    pick
}

/// The card's time a timing run logged: where it came from, each queue's
/// time, and the heaviest kinds of work as bars that grow in by `grow`.
fn card_times(ui: &mut egui::Ui, found: &Found, grow: f32, now: u64) {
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

    let queues: Vec<(String, String, Icon, Color32)> = [
        (t.graphics, "graphics queue", Icon::Display, ACCENT),
        (t.compute, "compute queue", Icon::Spark, VIOLET),
    ]
    .into_iter()
    .filter_map(|(q, name, icon, colour)| {
        q.map(|(ms, kinds)| {
            (
                format!("{ms:.2} ms"),
                format!("{name} · {kinds} kinds"),
                icon,
                colour,
            )
        })
    })
    .collect();
    if !queues.is_empty() {
        let gap = 12.0;
        let w = ((ui.available_width() - gap) / 2.0).max(140.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for (value, what, icon, colour) in &queues {
                stat(ui, w, *icon, *colour, value, what);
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
    ui.label(
        RichText::new("The heaviest, in ms a frame")
            .font(semibold(13.5))
            .color(TEXT),
    );
    ui.add_space(4.0);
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
            pill(ui, kind_words(kind), kind_colour(kind));
        }
    });
    ui.add_space(10.0);
    let most = shown.iter().map(|e| e.ms).fold(0.0, f64::max);
    for e in shown {
        bar(ui, e, most, grow);
    }
}

/// One kind of work: its name and time over a bar as long as its share of
/// the heaviest, then what it is when its name says.
fn bar(ui: &mut egui::Ui, e: &Entry, most: f64, grow: f32) {
    let (name, compute) = e.plain_name();
    let colour = kind_colour(cardtimes::kind(&e.name));
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let p = ui.painter();
    let value = p.layout_no_wrap(format!("{:.2} ms", e.ms), semibold(13.0), TEXT);
    let tag = compute.then(|| p.layout_no_wrap("compute queue".to_owned(), semibold(10.5), VIOLET));
    let tag_w = tag.as_ref().map_or(0.0, |g| g.size().x + 20.0);
    // The draws' names carry their programs' hashes: cut rather than wrap,
    // the whole name is in the tooltip.
    let mut job =
        LayoutJob::single_section(name.to_owned(), TextFormat::simple(regular(13.0), TEXT));
    job.wrap = TextWrapping::truncate_at_width((w - value.size().x - tag_w - 16.0).max(40.0));
    let text = p.layout_job(job);
    let mid = rect.top() + 9.0;
    let text_w = text.size().x;
    p.galley(pos2(rect.left(), mid - text.size().y / 2.0), text, TEXT);
    if let Some(tag) = tag {
        let r = Rect::from_min_size(
            pos2(rect.left() + text_w + 8.0, mid - 8.0),
            vec2(tag.size().x + 12.0, 16.0),
        );
        p.rect_filled(r, 8.0, VIOLET.gamma_multiply(0.16));
        p.rect_stroke(
            r,
            8.0,
            Stroke::new(1.0, VIOLET.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
        p.galley(r.center() - tag.size() / 2.0, tag, VIOLET);
    }
    p.galley(
        pos2(rect.right() - value.size().x, mid - value.size().y / 2.0),
        value,
        TEXT,
    );
    let track = Rect::from_min_size(pos2(rect.left(), rect.top() + 21.0), vec2(w, 6.0));
    p.rect_filled(track, 3.0, LINE);
    let share = if most > 0.0 {
        (e.ms / most) as f32
    } else {
        0.0
    };
    // A sliver even for the lightest, so every row reads as a bar.
    let fill_w = (w * share).max(6.0) * grow;
    p.rect_filled(
        Rect::from_min_size(track.min, vec2(fill_w, 6.0)),
        3.0,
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
        ui.add(Label::new(RichText::new(words).size(12.0).color(WEAK)).wrap());
    }
    ui.add_space(8.0);
}
