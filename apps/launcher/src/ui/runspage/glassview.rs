//! The Runs page's sections in Glass, at Play's level: what to try next as
//! icon rows with their chip, one run's figures large between thin rules,
//! two runs side by side in two columns with the change, empty states
//! with their icon, and the runs kept as rows. Only the runs' own figures.

use super::*;
use crate::ui::glass::rows::{self, Figure, Tone};
use crate::ui::glass::tokens as g;
use crate::ui::glass::widgets as gw;

/// A line of advice's icon, tint and chip, by its tone.
pub(super) fn tone_look(tone: advice::Tone) -> (Icon, Tone, &'static str) {
    match tone {
        advice::Tone::Try => (Icon::Spark, Tone::Tide, "To try"),
        advice::Tone::Note => (Icon::Info, Tone::Plain, "Note"),
        advice::Tone::Caution => (Icon::Warn, Tone::Warn, "Caution"),
        advice::Tone::Better => (Icon::Check, Tone::Good, "Better"),
        advice::Tone::Worse => (Icon::Warn, Tone::Bad, "Worse"),
        advice::Tone::Calm => (Icon::Check, Tone::Good, "All good"),
    }
}

/// A verdict as a chip's tone.
pub(super) fn verdict_tone(verdict: Verdict) -> Tone {
    match verdict {
        Verdict::Better => Tone::Good,
        Verdict::Worse => Tone::Bad,
        Verdict::Same | Verdict::Neutral => Tone::Plain,
    }
}

fn tint(tone: Tone) -> Color32 {
    if tone == Tone::Plain { g::TEXT_2 } else { tone.colour() }
}

/// What to try next: a row each, its icon and chip by its tone, the
/// button for its setting at the right while the next start would not
/// already take it (the first one Sodium). The setting clicked, if one was.
pub(super) fn advice_rows(ui: &mut egui::Ui, items: &[Advice], settings: &Settings) -> Option<Apply> {
    let mut picked = None;
    let mut first_button = true;
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            gw::divider(ui);
        }
        let (icon, tone, word) = tone_look(item.tone);
        let offered = item.apply.filter(|a| !a.is_set(settings) && !a.overridden(settings));
        let response = rows::list_row(ui, ("advice", i), icon, tint(tone), &item.title, &item.why, false, |ui| {
            if let Some(apply) = offered {
                let primary = std::mem::take(&mut first_button);
                if button(ui, None, &apply.label(), primary, true)
                    .on_hover_text("Sets this one setting as the Graphics page does; the next start takes it")
                    .clicked()
                {
                    picked = Some(apply);
                }
            }
            rows::icon_chip(ui, None, word, tone);
        });
        response.on_hover_text(item.why.as_str());
        if let Some(apply) = item.apply {
            let note = if apply.overridden(settings) {
                Some((
                    Icon::Warn,
                    WARN,
                    format!(
                        "An extra line on the Tools page sets {}, which wins over the launcher's own setting.",
                        apply.var()
                    ),
                ))
            } else if apply.is_set(settings) {
                Some((Icon::Check, GOOD, apply.when_set()))
            } else {
                None
            };
            if let Some((icon, colour, words)) = note {
                ui.horizontal(|ui| {
                    ui.add_space(rows::LEAD);
                    note_line(ui, icon, colour, &words);
                });
            }
        }
    }
    picked
}

/// A run's figures large between thin rules, as Play's Last run has them;
/// under each, its change against `compared` when there is one.
pub(super) fn run_figures(ui: &mut egui::Ui, run: &Run, compared: Option<&runs::Comparison>) {
    let r = &run.report;
    let change = |label: &str| {
        compared
            .and_then(|c| c.rows.iter().find(|row| row.label == label))
            .filter(|row| !row.delta.is_empty())
            .map(|row| (row.delta.clone(), verdict_colour(row.verdict), ""))
    };
    let mut figures = vec![
        Figure { caption: "Average", value: format!("{:.1}", r.average_fps), unit: "fps", change: change("Average") },
        Figure { caption: "1% low", value: format!("{:.1}", r.low1_fps), unit: "fps", change: change("1% low") },
        Figure {
            caption: "99th percentile",
            value: format!("{:.2}", r.p99_ms),
            unit: "ms",
            change: change("99th percentile"),
        },
    ];
    if let Some(shown) = r.on_screen_fps {
        figures.push(Figure {
            caption: "On screen",
            value: format!("{shown:.0}"),
            unit: "fps",
            change: change("On screen (frame generation)"),
        });
    }
    rows::figure_band(ui, &figures, 30.0);
}

/// A run's name in the list's words, its tags beside it.
fn run_head(ui: &mut egui::Ui, run: &Run, now: u64) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new(run_name(run, now)).font(g::strong(g::BODY)).color(g::TEXT))
            .on_hover_text(runs::when(run.ended));
        tags(ui, run);
    });
}

/// Compare runs: nothing kept yet, one run (its figures and what playing
/// once more gives), or two in two columns with the change. Gives the run
/// picked to compare against instead, if one was.
pub(super) fn compare_body(
    ui: &mut egui::Ui,
    kept: &[Run],
    latest: Option<&Run>,
    other: Option<(usize, &Run)>,
    now: u64,
) -> Option<usize> {
    match (latest, other) {
        (None, _) => {
            rows::empty_state(
                ui,
                Icon::Gauge,
                "No run kept yet",
                "When the game closes, its average, 99th percentile and 1% low are kept here with the switches it \
                 started with.",
                None,
            );
            None
        }
        (Some(new), None) => {
            run_head(ui, new, now);
            ui.add_space(4.0);
            run_figures(ui, new, None);
            rows::hairline(ui, 0.0);
            rows::empty_state(
                ui,
                Icon::Clock,
                "Play once more to compare",
                "The next run shows beside this one, with the switches that changed.",
                None,
            );
            None
        }
        (Some(new), Some((at, old))) => two_runs(ui, kept, new, at, old, now),
    }
}

/// The latest run and the one picked: the picker, a row a figure with the
/// two runs in two columns and the change as a chip, the switches that
/// differ, and whether the two compare at all.
fn two_runs(ui: &mut egui::Ui, kept: &[Run], new: &Run, at: usize, old: &Run, now: u64) -> Option<usize> {
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(RichText::new("Against").font(g::body(g::FOOTNOTE)).color(g::TEXT_2));
        let open = Id::unique("compare_with-open");
        let shown = egui::ComboBox::from_id_salt("compare_with")
            .width(360.0)
            .selected_text(RichText::new(run_name(old, now)).color(g::TEXT))
            .icon(widgets::chevron_icon(open))
            .show_ui(ui, |ui| {
                for (i, run) in kept.iter().enumerate().rev().skip(1) {
                    if ui.selectable_label(i == at, picker_name(run, now)).clicked() {
                        pick = Some(i);
                    }
                }
            });
        if shown.inner.is_none() {
            widgets::folded(ui, open);
        }
        tags(ui, old);
    });
    ui.add_space(6.0);

    let c = runs::compare(new, old);
    let width = ui.available_width();
    let label_w = (width * 0.26).clamp(130.0, 220.0);
    let change_w = 120.0;
    let col = ((width - label_w - change_w) / 2.0).max(90.0);
    // The two columns' heads: each run's name and when it ended.
    let (head, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let p = ui.painter();
    for (i, run) in [new, old].into_iter().enumerate() {
        let x = head.left() + label_w + col * i as f32;
        let ink = if i == 0 { g::TEXT } else { g::TEXT_2 };
        p.text(pos2(x, head.top()), Align2::LEFT_TOP, short_name(run), g::strong(g::FOOTNOTE), ink);
        let when = if run.ended > 0 { fmt::ago(run.ended, now) } else { String::new() };
        p.text(pos2(x, head.top() + 17.0), Align2::LEFT_TOP, when, g::body(g::CAPTION), g::TEXT_3);
    }
    p.text(pos2(head.right(), head.top()), Align2::RIGHT_TOP, "Change", g::strong(g::FOOTNOTE), g::TEXT_2);
    for (index, row) in c.rows.iter().enumerate() {
        rows::hairline(ui, 0.0);
        let (rect, response) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
        let over = ui.rect_contains_pointer(rect);
        let t = widgets::glide_with(ui.ctx(), response.id.with("g-wash"), if over { 1.0 } else { 0.0 }, g::HOVER, crate::motion::spring);
        let p = ui.painter();
        if t > 0.01 {
            p.rect_filled(rect.expand2(vec2(g::GROUP_PAD - 6.0, 0.0)), g::corner(g::R_CONTROL), g::white((5.0 * t) as u8));
        }
        let y = rect.center().y - 4.0;
        p.text(pos2(rect.left(), y), Align2::LEFT_CENTER, row.label, g::body(g::BODY), g::TEXT_2);
        let (n, u) = widgets::split_unit(&row.new);
        let fig = widgets::paint_reading(p, pos2(rect.left() + label_w, y - 12.0), n, u, 20.0, g::TEXT);
        let _ = fig;
        widgets::paint_figure(p, pos2(rect.left() + label_w + col, y), Align2::LEFT_CENTER, &row.old, g::body(g::BODY), g::TEXT_2);
        if !row.delta.is_empty() {
            let tone = verdict_tone(row.verdict);
            let ink = tint(tone);
            let font = g::strong(g::FOOTNOTE);
            let galley = p.layout_no_wrap(row.delta.clone(), font.clone(), ink);
            let chip = egui::Rect::from_min_size(
                pos2(rect.right() - galley.size().x - 20.0, y - 11.0),
                vec2(galley.size().x + 20.0, 22.0),
            );
            let (fill, rim) = if tone == Tone::Plain {
                (g::white(7), g::white(9))
            } else {
                (g::fade(ink, 0.12 + 0.06 * t), g::fade(ink, 0.26 + 0.12 * t))
            };
            p.rect_filled(chip, g::corner(11.0), fill);
            p.rect_stroke(chip, g::corner(11.0), Stroke::new(1.0, rim), StrokeKind::Inside);
            widgets::paint_figure(p, chip.center(), Align2::CENTER_CENTER, &row.delta, font, ink);
        }
        // The pair of bars on one scale for the row, the latest in Tide;
        // not for the time played, whose figures are words and numbers.
        if let (Some(nv), Some(ov)) = (number(&row.new), number(&row.old))
            && row.label != "Played"
        {
            let grow = anim::sweep(ui.ctx(), 0.1 + index as f32 * 0.035, motion::SLOW);
            let most = nv.max(ov).max(f64::MIN_POSITIVE);
            let bar_w = col * 2.0 - 24.0;
            let left = rect.left() + label_w;
            for (k, (v, colour)) in [(nv, g::TIDE), (ov, g::TEXT_3)].into_iter().enumerate() {
                let by = rect.bottom() - 7.0 + k as f32 * 3.0;
                let w = bar_w * (v / most) as f32 * grow;
                p.rect_filled(egui::Rect::from_min_size(pos2(left, by), vec2(w.max(1.0), 2.0)), 1.0, colour);
            }
        }
        if !row.delta.is_empty() {
            response.on_hover_text(verdict_words(row.verdict));
        }
    }
    rows::hairline(ui, 0.0);
    ui.add_space(6.0);
    ui.label(RichText::new("Switches that differ").font(g::strong(g::FOOTNOTE)).color(g::TEXT));
    if c.switches_unknown || new.switches.is_empty() {
        icon_line(
            ui,
            Icon::Info,
            "Not known: one of the two was kept before the launcher kept the switches a run starts with.",
            WEAK,
        );
    } else if c.changed.is_empty() {
        icon_line(ui, Icon::Check, "None: both runs started with the same switches.", SOFT);
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for change in &c.changed {
                rows::icon_chip(ui, Some(Icon::Bolt), &change.line(), Tone::Tide);
            }
        });
    }
    if let Some(why) = &c.not_comparable {
        ui.add_space(8.0);
        callout(ui, Icon::Warn, WARN, why);
    }
    pick
}

/// Where frame time goes, before a timing run: what timing one run gives,
/// and the button that times the next. Whether it was pressed.
pub(super) fn times_empty(ui: &mut egui::Ui, timing_next: bool) -> bool {
    if timing_next {
        rows::list_row(
            ui,
            "times-next",
            Icon::Bars,
            g::SIGNAL,
            "Time one run",
            "On: the next run is timed, then it turns itself off.",
            false,
            |ui| {
                rows::icon_chip(ui, None, "On", Tone::Good);
            },
        );
        return false;
    }
    rows::empty_state(
        ui,
        Icon::Bars,
        "Time one run",
        "When the game closes, the card's time by kind of work shows here, heaviest first. Costs a few fps for \
         that run, then turns itself off.",
        Some(("Time the next run", false, true)),
    )
}

/// The runs kept, newest first: a row each with its figures, a bar of its
/// average on the scale of the fastest kept (its 1% low a mark on it), and
/// Latest, Compared or Compare, and Share. Sets `pick` and `share`.
pub(super) fn kept_rows(
    ui: &mut egui::Ui,
    kept: &[Run],
    now: u64,
    compared: Option<usize>,
    pick: &mut Option<usize>,
    share: &mut Option<usize>,
) {
    let last = kept.len().saturating_sub(1);
    let most = kept.iter().map(|r| r.report.average_fps).fold(0.0, f64::max).max(1.0);
    for (row, (i, run)) in kept.iter().enumerate().rev().enumerate() {
        if row > 0 {
            gw::divider(ui);
        }
        let latest = i == last;
        let tint = if latest { g::TIDE } else { g::TEXT_2 };
        let detail = format!(
            "{:.1} fps · 99th percentile {:.2} ms · 1% low {:.1} fps",
            run.report.average_fps, run.report.p99_ms, run.report.low1_fps
        );
        rows::list_row(ui, ("kept", i), Icon::Gauge, tint, &run_name(run, now), &detail, false, |ui| {
            if button(ui, None, "Share", false, true).on_hover_text("A picture of this run's figures to post").clicked() {
                *share = Some(i);
            }
            if latest {
                rows::icon_chip(ui, None, "Latest", Tone::Tide);
            } else if Some(i) == compared {
                rows::icon_chip(ui, None, "Compared", Tone::Plain);
            } else if button(ui, None, "Compare", false, true)
                .on_hover_text("Compare the latest run with this one")
                .clicked()
            {
                *pick = Some(i);
            }
            if run.compile_run() {
                rows::icon_chip(ui, None, "Compile run", Tone::Warn);
            }
            if run.timing_run() {
                rows::icon_chip(ui, None, "Timing run", Tone::Plain);
            }
            mini_bar(ui, &run.report, most, row, latest);
        });
    }
}

/// A run's average as a short bar on the scale of the fastest kept, its
/// 1% low a mark on it; the latest in Tide.
fn mini_bar(ui: &mut egui::Ui, report: &FrameReport, most: f64, row: usize, latest: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(96.0, 20.0), Sense::hover());
    let t = anim::sweep(ui.ctx(), 0.15 + row as f32 * 0.03, motion::SLOW);
    let p = ui.painter();
    let y = rect.center().y;
    p.rect_filled(egui::Rect::from_min_max(pos2(rect.left(), y - 1.0), pos2(rect.right(), y + 1.0)), 1.0, g::white(8));
    let share = |v: f64| (v / most).clamp(0.0, 1.0) as f32 * t;
    let colour = if latest { g::TIDE } else { g::TEXT_3 };
    p.rect_filled(
        egui::Rect::from_min_max(pos2(rect.left(), y - 1.5), pos2(rect.left() + rect.width() * share(report.average_fps), y + 1.5)),
        1.5,
        colour,
    );
    let lx = rect.left() + rect.width() * share(report.low1_fps);
    p.rect_filled(egui::Rect::from_center_size(pos2(lx, y), vec2(1.5, 8.0)), 0.0, g::fade(g::TEXT, t));
    response.on_hover_text("Average on the scale of the fastest run kept; the mark is its 1% low");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tone_of_advice_has_its_icon_and_chip() {
        assert_eq!(tone_look(advice::Tone::Calm), (Icon::Check, Tone::Good, "All good"));
        assert_eq!(tone_look(advice::Tone::Worse).1, Tone::Bad);
        assert_eq!(tone_look(advice::Tone::Try).1, Tone::Tide);
        assert_eq!(tone_look(advice::Tone::Caution).1, Tone::Warn);
        for tone in [
            advice::Tone::Try,
            advice::Tone::Note,
            advice::Tone::Caution,
            advice::Tone::Better,
            advice::Tone::Worse,
            advice::Tone::Calm,
        ] {
            assert!(!tone_look(tone).2.is_empty());
        }
    }

    #[test]
    fn verdicts_read_as_chips() {
        assert_eq!(verdict_tone(Verdict::Better), Tone::Good);
        assert_eq!(verdict_tone(Verdict::Worse), Tone::Bad);
        assert_eq!(verdict_tone(Verdict::Same), Tone::Plain);
        assert_eq!(verdict_tone(Verdict::Neutral), Tone::Plain);
    }
}
