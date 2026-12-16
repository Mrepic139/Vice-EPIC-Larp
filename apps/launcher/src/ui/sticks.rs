//! Glass, Controls page, with a controller: each stick's dead zone and the
//! curve the game puts on it (`crate::keybind::Sticks`, read by larp's
//! `gameinput::sticks`). Set here, saved into `controls.ini` with a backup
//! first and Undo after, as the key binding sheet saves keys.

use std::path::PathBuf;

use eframe::egui;

use super::widgets::{Icon, bad_line, button, divider, ok_line, segmented, setting};
use super::{App, anim};
use crate::keybind::{self, Saved, Sticks};

#[derive(Default)]
pub(super) struct SticksEdit {
    /// The sticks as `controls.ini` had them when last read; none until the
    /// rows are first drawn.
    file: Option<Sticks>,
    /// As set on the page.
    now: Sticks,
    /// What the last Save, Undo or read said, and whether it was a failure.
    said: Option<(String, bool)>,
    /// The last save, for its Undo.
    last: Option<(PathBuf, Saved)>,
    /// The file could not be read: nothing is written over it.
    unreadable: bool,
    /// When the file was last read (`anim::now`).
    read_at: f64,
}

const DEAD: [(&str, &str, Option<Icon>); 6] = [
    ("", "Game's own", None),
    ("5", "5 %", None),
    ("10", "10 %", None),
    ("15", "15 %", None),
    ("20", "20 %", None),
    ("25", "25 %", None),
];

const CURVE: [(&str, &str, Option<Icon>); 4] =
    [("", "Straight", None), ("0.7", "Quick", None), ("1.5", "Fine", None), ("2", "Finer", None)];

/// The rows: (index in `Sticks`, title, what it does, options).
type Row = (usize, &'static str, &'static str, &'static [(&'static str, &'static str, Option<Icon>)]);
const ROWS: [Row; 4] = [
    (
        0,
        "Left stick dead zone",
        "Raise it if you walk or steer with the stick let go; lower it for a lighter touch.",
        &DEAD,
    ),
    (
        1,
        "Right stick dead zone",
        "Raise it if the camera drifts on its own; lower it for a lighter touch.",
        &DEAD,
    ),
    (
        3,
        "Aim curve (right stick)",
        "Fine: small moves turn the camera slower, for steadier aim. Quick: the other way. Full tilt is as fast as before.",
        &CURVE,
    ),
    (
        2,
        "Steering curve (left stick)",
        "Fine: small moves walk and steer gentler. Full tilt is as before.",
        &CURVE,
    ),
];

impl App {
    /// The sticks as `controls.ini` has them now, onto the page.
    fn sticks_read(&mut self, now: f64) {
        let path = self.paths.root.join("controls.ini");
        self.sticks.read_at = now;
        let file = match keybind::read(&path) {
            Ok(bytes) => {
                self.sticks.unreadable = false;
                keybind::sticks(&bytes.as_deref().map(keybind::decode).unwrap_or_default())
            }
            Err(e) => {
                self.sticks.unreadable = true;
                self.sticks.said = Some((format!("{e}: Save is off."), true));
                Sticks::default()
            }
        };
        self.sticks.now = file.clone();
        self.sticks.file = Some(file);
    }

    /// The four rows and their Save, under Play with (Glass, a controller).
    pub(super) fn sticks_rows(&mut self, ui: &mut egui::Ui) {
        // Read when first shown, and again every 2 s while nothing is
        // picked here, so a change made elsewhere (the key sheet, the file
        // by hand) shows.
        let at = anim::now(ui.ctx());
        let stale = !(0.0..2.0).contains(&(at - self.sticks.read_at));
        if self.sticks.file.is_none() || (stale && self.sticks.file.as_ref() == Some(&self.sticks.now)) {
            self.sticks_read(at);
        }
        let unreadable = self.sticks.unreadable;
        for (i, (index, title, about, options)) in ROWS.into_iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let value = &mut self.sticks.now.0[index];
            // A value the file has that is not one of the options is said.
            let about = if !value.is_empty() && !options.iter().any(|(v, _, _)| v == value) {
                let unit = if index < 2 { " %" } else { "" };
                format!("{about} Now {value}{unit}, set in controls.ini.")
            } else {
                about.to_owned()
            };
            setting(ui, title, &about, |ui| {
                segmented(ui, &format!("stick-{index}"), value, options);
            });
        }
        divider(ui);
        let playing = self.game.phase().busy();
        let changed = self.sticks.file.as_ref() != Some(&self.sticks.now);
        let about = if playing {
            "Close the game first: it reads controls.ini when it starts."
        } else if changed {
            "Not saved yet. The game uses them from its next start."
        } else {
            "Kept in controls.ini; the game reads them when it starts."
        };
        let mut save = false;
        let mut undo = false;
        let mut reset = false;
        setting(ui, "Stick settings", about, |ui| {
            if self.sticks.last.is_some()
                && button(ui, None, "Undo", false, !playing)
                    .on_hover_text("controls.ini as it was before the last save (also kept as controls.ini.bak)")
                    .clicked()
            {
                undo = true;
            }
            if !self.sticks.now.straight() && button(ui, None, "All straight", false, true).clicked() {
                reset = true;
            }
            if button(ui, None, "Save", true, changed && !playing && !unreadable)
                .on_hover_text("Writes controls.ini, with the old one kept as controls.ini.bak")
                .clicked()
            {
                save = true;
            }
        });
        match &self.sticks.said {
            Some((s, true)) => bad_line(ui, s),
            Some((s, false)) => ok_line(ui, s),
            None => {}
        }
        let path = self.paths.root.join("controls.ini");
        if reset {
            self.sticks.now = Sticks::default();
            self.sticks.said = None;
        }
        if save {
            match keybind::save_sticks(&path, &self.sticks.now) {
                Ok(saved) => {
                    if let Some(saved) = saved {
                        self.sticks.last = Some((path, saved));
                    }
                    self.sticks_read(at);
                    self.sticks.said =
                        Some(("Saved. The old file is kept as controls.ini.bak; the next start uses these.".to_owned(), false));
                }
                Err(e) => self.sticks.said = Some((e, true)),
            }
        } else if undo && let Some((file, saved)) = self.sticks.last.take() {
            match keybind::undo(&file, &saved) {
                Ok(()) => {
                    self.sticks_read(at);
                    self.sticks.said = Some(("Put back as it was before the last save.".to_owned(), false));
                }
                Err(e) => {
                    self.sticks.said = Some((e, true));
                    self.sticks.last = Some((file, saved));
                }
            }
        }
        // A pick after a message: the message has had its say.
        if self.sticks.said.as_ref().is_some_and(|(_, bad)| !bad) && changed && !save && !undo {
            self.sticks.said = None;
        }
    }
}
