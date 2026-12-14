//! The save timeline on the Tools page: every backup of the saves, newest
//! first, each one click from being put back (`crate::timeline`).

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{Icon, button, chip};
use crate::fmt;
use crate::saves::Kind;
use crate::timeline::{self, Entry};

/// Rows shown before "Show all".
const FIRST: usize = 8;

/// What a read of the data folder found: the timeline, and the first
/// title's `save-backups` folder (where "Open backups" opens).
type Read = (Vec<Entry>, Option<PathBuf>);

/// The list as last read, and the row asking "Put this back?".
#[derive(Default)]
pub(super) struct TimelineView {
    entries: Vec<Entry>,
    backups_dir: Option<PathBuf>,
    /// When it was read (egui time); read again every few seconds, on a
    /// thread: every backup folder is walked to size it.
    read_at: Option<f64>,
    read_from: PathBuf,
    reading: Option<super::updates::Pending<Read>>,
    asking: Option<PathBuf>,
    show_all: bool,
}

impl TimelineView {
    /// Where "Open backups" opens for `data`, as the last read found it.
    pub(super) fn backups_dir(&self, data: &Path) -> PathBuf {
        match &self.backups_dir {
            Some(dir) if self.read_from == data => dir.clone(),
            _ => data.to_owned(),
        }
    }
}

fn kind_colour(kind: Kind) -> egui::Color32 {
    match kind {
        Kind::WhilePlaying => GOOD,
        Kind::BeforeRestore | Kind::BeforeBringIn | Kind::BeforeMod => ACCENT,
        _ => WEAK,
    }
}

impl App {
    /// The timeline's rows, for the saves in `data`.
    pub(super) fn timeline_rows(&mut self, ui: &mut egui::Ui, data: &Path) {
        let now = ui.input(|i| i.time);
        let tool_busy = self.tool.is_busy();
        let wake = self.wake.clone();
        let view = &mut self.timeline;
        if let Some((entries, dir)) = view.reading.as_ref().and_then(super::updates::Pending::take) {
            view.reading = None;
            view.entries = entries;
            view.backups_dir = dir;
        }
        if view.read_from != data {
            // Another folder: its own list, not the last one's.
            view.entries.clear();
            view.backups_dir = None;
            view.read_at = None;
        }
        let stale = view.read_at.is_none_or(|t| now - t > 3.0);
        if stale && !tool_busy && view.reading.is_none() {
            let from = data.to_owned();
            view.reading = super::updates::Pending::spawn("timeline-read", wake, move || {
                let first = crate::saves::titles_with_saves(&from)
                    .into_iter()
                    .next()
                    .map(|(_, saves)| saves.with_file_name("save-backups"));
                (timeline::entries(&from), first)
            });
            view.read_at = Some(now);
            view.read_from = data.to_owned();
        }
        let playing = self.game.phase().busy();

        ui.label(RichText::new("Save timeline").size(14.0).color(TEXT).strong());
        ui.add(
            egui::Label::new(
                RichText::new(
                    "A backup is made before every start and, while you play, each time the game writes a new \
                     save. Put any of them back; the saves it replaces are backed up first, so nothing is lost.",
                )
                .size(12.5)
                .color(WEAK),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        if view.entries.is_empty() {
            ui.label(RichText::new("No backups yet.").size(12.5).color(FAINT));
            return;
        }
        let clock = fmt::now();
        let shown = if view.show_all { view.entries.len() } else { view.entries.len().min(FIRST) };
        let mut restore: Option<Entry> = None;
        let mut open: Option<PathBuf> = None;
        for entry in &view.entries[..shown] {
            let asking = view.asking.as_deref() == Some(entry.dir.as_path());
            // Keyed by the backup, not its place: a new one on top does not
            // hand its buttons' motion to the row below.
            ui.push_id(&entry.dir, |ui| egui::Frame::new()
                .fill(if asking { RAISED } else { WELL })
                .stroke(egui::Stroke::new(1.0, if asking { ACCENT } else { HAIRLINE }))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let when = entry.made.map_or_else(|| entry.name.clone(), |t| fmt::ago(t, clock));
                        ui.label(RichText::new(when).size(13.0).color(TEXT).strong())
                            .on_hover_text(format!("{} UTC", entry.name));
                        chip(ui, &entry.label(), kind_colour(entry.kind));
                        ui.label(
                            RichText::new(format!(
                                "{} file{} · {}",
                                entry.files,
                                if entry.files == 1 { "" } else { "s" },
                                fmt::bytes(entry.bytes)
                            ))
                            .size(12.0)
                            .color(WEAK),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if asking {
                                if button(ui, None, "Cancel", false, true).clicked() {
                                    view.asking = None;
                                }
                                if button(ui, None, "Put it back", true, !playing && !tool_busy)
                                    .on_disabled_hover_text("Close the game first")
                                    .clicked()
                                {
                                    restore = Some(entry.clone());
                                    view.asking = None;
                                }
                            } else {
                                if button(ui, Some(Icon::Folder), "Open", false, true).clicked() {
                                    open = Some(entry.dir.clone());
                                }
                                if button(ui, None, "Restore", false, !playing && !tool_busy)
                                    .on_hover_text("Put these saves back")
                                    .on_disabled_hover_text("Close the game first")
                                    .clicked()
                                {
                                    view.asking = Some(entry.dir.clone());
                                }
                            }
                        });
                    });
                    if asking {
                        ui.label(
                            RichText::new(
                                "Your saves now are backed up first, then this backup becomes your saves.",
                            )
                            .size(12.0)
                            .color(SOFT),
                        );
                    }
                }));
            ui.add_space(3.0);
        }
        if view.entries.len() > FIRST {
            let label = if view.show_all {
                "Show fewer".to_owned()
            } else {
                format!("Show all {}", view.entries.len())
            };
            if button(ui, None, &label, false, true).clicked() {
                view.show_all = !view.show_all;
            }
        }
        if let Some(dir) = open {
            crate::run::open(&dir);
        }
        if let Some(entry) = restore {
            view.read_at = None;
            let data = data.to_owned();
            self.tool.spawn("Restore saves", self.wake.clone(), move || {
                match timeline::restore(&entry, &data, &crate::run::now_stamp(), crate::saves::KEEP) {
                    Ok(done) => done.describe(&entry),
                    Err(e) => format!("The restore stopped: {e}"),
                }
            });
        }
    }
}
