//! On the Runs page (behind "Show advanced options"): the benchmark
//! results in `logs\` as entries of their own, read on a thread; Find my
//! best settings reads them too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{Icon, card_with, chip, divider};
use crate::bench::{self, Bench};
use crate::fmt;

/// The benchmark results found, and whether a read is going.
#[derive(Default)]
pub(super) struct Benches {
    found: Arc<Mutex<Option<Vec<Bench>>>>,
    busy: Arc<AtomicBool>,
    /// When the logs were last read (the window's clock).
    read_at: Option<f64>,
}

/// How often the Runs page reads the logs again while it shows.
const READ_EVERY: f64 = 10.0;

impl App {
    /// Reads the benchmark results on a thread, when the page has not for a
    /// while (a capture may have finished since).
    pub(super) fn read_benches(&mut self, now: f64) {
        let due = self.benches.read_at.is_none_or(|t| now - t >= READ_EVERY);
        if !due || self.benches.busy.swap(true, Ordering::Relaxed) {
            return;
        }
        self.benches.read_at = Some(now);
        let logs = self.paths.logs();
        let slot = Arc::clone(&self.benches.found);
        let busy = Arc::clone(&self.benches.busy);
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new()
            .name("benchmarks".into())
            .spawn(move || {
                let found = bench::find(&logs);
                if let Ok(mut s) = slot.lock()
                    && s.as_ref() != Some(&found)
                {
                    *s = Some(found);
                    wake();
                }
                busy.store(false, Ordering::Relaxed);
            });
        if spawned.is_err() {
            // Tried again at the next read, not never.
            self.benches.busy.store(false, Ordering::Relaxed);
        }
    }

    /// The benchmark results last read, the newest first.
    pub(super) fn benches_found(&self) -> Vec<Bench> {
        self.benches.found.lock().ok().and_then(|b| b.clone()).unwrap_or_default()
    }

    /// The benchmark results found in `logs\`, the newest first, each with
    /// its figures. Not shown when there are none.
    pub(super) fn bench_card(&mut self, ui: &mut egui::Ui) {
        let found = self.benches_found();
        if found.is_empty() {
            return;
        }
        let now = fmt::now();
        card_with(
            ui,
            Icon::Bars,
            "Benchmarks",
            |ui| {
                ui.label(
                    RichText::new(format!("{} in logs", found.len()))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                for (i, b) in found.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(b.title()).font(semibold(13.5)).color(TEXT));
                                if let Some(t) = b.started {
                                    ui.label(
                                        RichText::new(fmt::ago(t, now)).size(12.5).color(WEAK),
                                    )
                                    .on_hover_text(crate::runs::when(t));
                                }
                                if i == 0 {
                                    chip(ui, "Latest", ACCENT);
                                }
                            });
                            let figures = b.figures_line();
                            if !figures.is_empty() {
                                ui.label(RichText::new(figures).font(mono(12.0)).color(SOFT));
                            }
                            let setup: Vec<&str> =
                                [&b.gpu, &b.resolution, &b.upscaler, &b.frame_generation]
                                    .into_iter()
                                    .filter_map(|v| v.as_deref())
                                    .collect();
                            if !setup.is_empty() {
                                ui.label(RichText::new(setup.join(" · ")).size(12.5).color(WEAK));
                            }
                    });
                }
            },
        );
    }
}
