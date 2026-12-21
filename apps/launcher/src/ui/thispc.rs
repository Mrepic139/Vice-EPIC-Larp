//! "This PC" on the Tools page (`crate::telemetry`): the card, its driver,
//! memory and temperature, the processor, memory, Windows, the display and
//! the power plan. Closed until opened; open, it reads every 2 seconds on
//! a thread of its own while it is on screen, and not while the game runs.
//! Read only.

use eframe::egui::{self, RichText};

use super::theme::*;
use super::widgets::{self, Icon, button, card_with};
use super::anim;
use super::App;
use crate::telemetry::{self, Sampler};

/// The panel: open or not, and its readings.
#[derive(Default)]
pub struct ThisPcView {
    open: bool,
    sampler: Sampler,
}

impl App {
    pub(super) fn this_pc_card(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "preview")]
        if std::env::var_os("LARPCITY_PREVIEW_THISPC").is_some() {
            self.this_pc.open = true;
        }
        if super::glass::on() {
            return self.this_pc_glass(ui);
        }
        let open = self.this_pc.open;
        let mut toggle = false;
        let header = |ui: &mut egui::Ui| {
            if button(ui, None, if open { "Close" } else { "Show" }, false, true)
                .on_hover_text("Reads your card, processor, memory and Windows, live while this is open")
                .clicked()
            {
                toggle = true;
            }
        };
        let playing = self.game.phase().busy();
        let reading = self.this_pc.sampler.latest();
        let card = self.card.as_ref().map(|c| (c.name.as_str(), c.vram_mb, c.driver_text()));
        let mut on_screen = false;
        card_with(ui, Icon::Gauge, "This PC", header, |ui| {
            if !open {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Your card, its driver, memory and temperature, the processor, memory, Windows, \
                             display and power plan. Read only: nothing here changes a fan, clock, voltage or \
                             power setting.",
                        )
                        .size(12.5)
                        .color(WEAK),
                    )
                    .wrap(),
                );
                return;
            }
            match &reading {
                Some(r) => {
                    egui::Grid::new("this_pc").num_columns(2).spacing([20.0, 7.0]).show(ui, |ui| {
                        for (name, value) in telemetry::rows(card.clone(), r) {
                            ui.label(widgets::caps_job(name, display_strong(10.5), WEAK));
                            let colour = if value.contains("not available") || value.contains("not known") {
                                WEAK
                            } else {
                                TEXT
                            };
                            ui.label(RichText::new(value).font(semibold(13.0)).color(colour));
                            ui.end_row();
                        }
                    });
                }
                None if playing => {}
                None => {
                    ui.label(RichText::new("Reading…").size(12.5).color(WEAK));
                }
            }
            ui.add_space(4.0);
            let note = if playing {
                "Paused while the game runs, so it costs the game nothing."
            } else {
                "Read every 2 seconds while this is open. Read only: nothing here changes a fan, clock, \
                 voltage or power setting. Temperature, fan and clocks show where Windows reports them."
            };
            ui.add(egui::Label::new(RichText::new(note).size(12.0).color(WEAK)).wrap());
            on_screen = ui.is_rect_visible(ui.min_rect());
        });
        if toggle {
            self.this_pc.open = !open;
            if open {
                self.this_pc.sampler.closed();
            }
        } else if open && on_screen {
            // Drawn on screen: the readings go on (or start).
            self.this_pc.sampler.shown(&self.wake, playing);
        }
    }

    /// "This PC" in Glass: the card's live values in a grouped list, each
    /// with its figure and a tiny graph of its last readings (two minutes),
    /// then the PC's lasting facts as rows. A value Windows does not report
    /// says "Not reported" and draws no line. The graphs are drawn as the
    /// readings come (one frame each), with no motion of their own.
    fn this_pc_glass(&mut self, ui: &mut egui::Ui) {
        use super::glass::{rows, tokens as g, widgets as gw};
        // With the workbench's panel on show, the readings are there, always
        // in view.
        if super::glass::bench::panel_on(ui.ctx()) {
            return;
        }
        let open = self.this_pc.open;
        let mut toggle = false;
        let playing = self.game.phase().busy();
        let reading = self.this_pc.sampler.latest();
        let card = self.card.as_ref().map(|c| (c.name.as_str(), c.vram_mb, c.driver_text()));
        super::glass::play::land(ui, "This PC");
        let top = ui.cursor().min;
        anim::entering(ui, |ui, _| {
            gw::section_head(ui, "This PC", gw::subtitle("This PC"), |ui| {
                if button(ui, None, if open { "Close" } else { "Show" }, false, true)
                    .on_hover_text("Reads your card, processor, memory and Windows, live while this is open")
                    .clicked()
                {
                    toggle = true;
                }
            });
            if !open {
                gw::group(ui, |ui| {
                    rows::wrap_row(
                        ui,
                        "this-pc-closed",
                        Icon::Gauge,
                        g::TIDE,
                        |ui| {
                            ui.label(RichText::new("Your card and PC, live").font(g::body(g::BODY)).color(g::TEXT));
                        },
                        "The card's memory, temperature, clocks and fan with a graph of each, the processor, \
                         memory, Windows, display and power plan. Read only: nothing here changes a fan, clock, \
                         voltage or power setting.",
                    );
                });
                return;
            }
            let Some(r) = &reading else {
                gw::group(ui, |ui| {
                    let words = if playing { "Paused while the game runs" } else { "Reading…" };
                    rows::list_row(ui, "this-pc-reading", Icon::Gauge, g::TIDE, words, "", false, |_| {});
                });
                return;
            };
            let gauges = telemetry::gauges(card.clone(), r);
            caption(ui, "Graphics card");
            gw::group(ui, |ui| {
                match &card {
                    Some((name, _, driver)) => {
                        let driver = driver.as_deref().map_or_else(|| "Driver not reported".to_owned(), |d| format!("Driver {d}"));
                        rows::list_row(ui, "this-pc-card", Icon::Display, g::TIDE, name, &driver, false, |_| {});
                    }
                    None => {
                        rows::list_row(ui, "this-pc-card", Icon::Display, g::TIDE, "No graphics card found", "", false, |_| {});
                    }
                }
                for gauge in gauges.iter().filter(|x| x.title != "PC memory free") {
                    rows::hairline(ui, rows::LEAD);
                    gauge_row(ui, gauge);
                }
            });
            ui.add_space(14.0);
            caption(ui, "Processor, memory and Windows");
            let f = &r.facts;
            gw::group(ui, |ui| {
                if let Some(free) = gauges.iter().find(|x| x.title == "PC memory free") {
                    gauge_row(ui, free);
                    rows::hairline(ui, rows::LEAD);
                }
                let cores = match f.cores {
                    Some(c) => format!("{c} cores, {} threads", f.threads),
                    None if f.threads > 0 => format!("{} threads", f.threads),
                    None => String::new(),
                };
                let cpu = f.cpu.clone().unwrap_or_else(|| "Processor not reported".into());
                rows::list_row(ui, "this-pc-cpu", Icon::Chip, g::TIDE, &cpu, &cores, false, |_| {});
                let facts: [(&str, Icon, &str, String); 3] = [
                    ("this-pc-windows", Icon::Globe, "Windows", telemetry::system_words(f)),
                    ("this-pc-display", Icon::Display, "Display", r.live.refresh_hz.map_or_else(String::new, |hz| format!("{hz} Hz"))),
                    ("this-pc-plan", Icon::Bolt, "Power plan", f.power_plan.clone().unwrap_or_default()),
                ];
                for (salt, icon, title, value) in facts {
                    rows::hairline(ui, rows::LEAD);
                    let known = !value.is_empty() && value != "not known";
                    let words = if known { value } else { telemetry::NOT_REPORTED.to_owned() };
                    rows::list_row(ui, salt, icon, g::TIDE, title, "", false, |ui| {
                        let colour = if known { g::TEXT_2 } else { g::TEXT_3 };
                        ui.add(egui::Label::new(RichText::new(words).font(g::body(g::FOOTNOTE + 1.0)).color(colour)).truncate());
                    });
                }
            });
            ui.add_space(8.0);
            let note = if playing {
                "Paused while the game runs, so it costs the game nothing."
            } else {
                "Read every 2 seconds while this is open; the graphs show the last two minutes. Read only: \
                 nothing here changes a fan, clock, voltage or power setting."
            };
            ui.horizontal(|ui| {
                ui.add_space(gw::GROUP_FOOT_INSET);
                ui.add(egui::Label::new(RichText::new(note).font(g::body(g::FOOTNOTE)).color(g::TEXT_2)).wrap());
            });
        });
        let block = egui::Rect::from_min_max(top, egui::pos2(top.x + ui.available_width(), ui.cursor().min.y));
        let on_screen = ui.is_rect_visible(block);
        ui.add_space(gw::SECTION_GAP);
        if toggle {
            self.this_pc.open = !open;
            if open {
                self.this_pc.sampler.closed();
            }
        } else if open && on_screen {
            // Drawn on screen: the readings go on (or start).
            self.this_pc.sampler.shown(&self.wake, playing);
        }
    }
}

impl App {
    /// The Tools page's panel: the card and the PC, live while it is on
    /// show, as [`Self::this_pc_glass`] reads them.
    pub(super) fn this_pc_panel(&mut self, ui: &mut egui::Ui, rect: egui::Rect) -> f32 {
        use super::glass::{bench, rows, tokens as g};
        let playing = self.game.phase().busy();
        let reading = self.this_pc.sampler.latest();
        let card = self.card.as_ref().map(|c| (c.name.as_str(), c.vram_mb, c.driver_text()));
        self.this_pc.sampler.shown(&self.wake, playing);
        bench::boxed(ui, rect, "this-pc", |ui| {
            let line = |ui: &mut egui::Ui, text: String| {
                ui.add(egui::Label::new(RichText::new(text).font(g::body(g::FOOTNOTE + 1.0)).color(g::TEXT_2)).truncate());
            };
            let name = card.as_ref().map_or("No graphics card found", |c| c.0);
            ui.add(egui::Label::new(RichText::new(name).font(g::strong(g::HEADLINE)).color(g::TEXT)).truncate());
            if let Some((_, _, driver)) = &card {
                line(ui, driver.as_deref().map_or_else(|| "Driver not reported".to_owned(), |d| format!("Driver {d}")));
            }
            ui.add_space(8.0);
            let Some(r) = &reading else {
                line(ui, if playing { "Paused while the game runs.".into() } else { "Reading…".into() });
                return;
            };
            for (i, gauge) in telemetry::gauges(card.clone(), r).iter().enumerate() {
                if i > 0 {
                    rows::hairline(ui, 0.0);
                }
                gauge_strip(ui, gauge);
            }
            ui.add_space(8.0);
            let f = &r.facts;
            if let Some(cpu) = &f.cpu {
                line(ui, cpu.clone());
            }
            line(ui, telemetry::system_words(f));
            line(ui, if playing { "Paused while the game runs.".into() } else { "Read only, every 2 seconds while this page is open.".into() });
        })
    }
}

/// A group's caption above it, in secondary text.
fn caption(ui: &mut egui::Ui, text: &str) {
    use super::glass::tokens as g;
    ui.horizontal(|ui| {
        ui.add_space(g::GROUP_PAD);
        ui.label(RichText::new(text).font(g::body(g::FOOTNOTE)).color(g::TEXT_2));
    });
    ui.add_space(2.0);
}

/// A live value's row: its icon, title and line, then its tiny graph and
/// its figure now at the right ("Not reported" and no graph when Windows
/// does not report it).
fn gauge_row(ui: &mut egui::Ui, gauge: &telemetry::Gauge) {
    use super::glass::{rows, tokens as g, widgets as gw};
    let icon = match gauge.title {
        "Card temperature" => Icon::Gauge,
        "Card clock" | "Memory clock" => Icon::Bolt,
        "Card fan" => Icon::Spark,
        "PC memory free" => Icon::Disk,
        _ => Icon::Chip,
    };
    let reported = gauge.now.is_some();
    let tint = if reported { g::TIDE } else { g::TEXT_3 };
    rows::list_row(ui, ("this-pc-gauge", gauge.title), icon, tint, gauge.title, &gauge.detail, false, |ui| {
        // Right to left: the figure at the far right in a fixed width, so
        // the graphs line up down the list.
        let (at, _) = ui.allocate_exact_size(egui::vec2(96.0, 22.0), egui::Sense::hover());
        let (words, font, colour) = match &gauge.now {
            Some(v) => (v.as_str(), g::strong(g::BODY), g::TEXT),
            None => (telemetry::NOT_REPORTED, g::body(g::FOOTNOTE), g::TEXT_3),
        };
        ui.painter().text(at.right_center(), egui::Align2::RIGHT_CENTER, words, font, colour);
        gw::spark(ui, &gauge.graph, gauge.span, egui::vec2(112.0, 26.0), g::TIDE);
    });
}

/// A live value on the panel, which is too narrow for a row: its name and
/// its figure on one line, its graph across the whole width below. One
/// Windows does not report says so, with no graph.
fn gauge_strip(ui: &mut egui::Ui, gauge: &telemetry::Gauge) {
    use super::glass::{tokens as g, widgets as gw};
    let wide = ui.available_width();
    ui.add_space(6.0);
    let (at, name) = ui.allocate_exact_size(egui::vec2(wide, 20.0), egui::Sense::hover());
    let (words, font, colour) = match &gauge.now {
        Some(v) => (v.as_str(), g::strong(g::BODY), g::TEXT),
        None => (telemetry::NOT_REPORTED, g::body(g::FOOTNOTE), g::TEXT_3),
    };
    let ink = if gauge.now.is_some() { g::TEXT_2 } else { g::TEXT_3 };
    ui.painter().text(at.left_center(), egui::Align2::LEFT_CENTER, gauge.title, g::body(g::FOOTNOTE + 1.0), ink);
    ui.painter().text(at.right_center(), egui::Align2::RIGHT_CENTER, words, font, colour);
    name.on_hover_text(&gauge.detail);
    if gauge.now.is_some() {
        gw::spark(ui, &gauge.graph, gauge.span, egui::vec2(wide, 24.0), g::TIDE);
    }
    ui.add_space(4.0);
}
