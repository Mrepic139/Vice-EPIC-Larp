//! What frame generation really runs, on the Play page's list, the status
//! line and under the Graphics page's frame generation rows
//! (`crate::fgtruth`): the multiplier asked for against what the generator
//! that answers makes, a one-click MVFG for 3x to 6x, and the caps and
//! multipliers that reach the display's rate.

use eframe::egui::{self, RichText};

use super::App;
use super::theme::*;
use super::widgets::{self, Icon, button, callout};
use crate::fgtruth::{self, Aim, Runs};

impl App {
    /// What the next start runs, read again at most every two seconds and
    /// never while the game runs (its start's reading stays).
    pub(super) fn fg_runs(&mut self) -> Runs {
        if !self.game.phase().busy() {
            self.f10_seen.refresh(&self.settings, &self.paths);
        }
        self.f10_seen.runs(self.card.as_ref().map(|c| c.vendor))
    }

    /// The Play page's "Frame gen" entry.
    pub(super) fn fg_spec(&mut self) -> String {
        let runs = self.fg_runs();
        if self.settings.frame_generation.is_empty() && !self.f10_seen.switch("frame_generation").is_empty() {
            format!("From F10: {}", runs.short())
        } else {
            runs.short()
        }
    }

    /// The cap and what frame generation makes of it, for the status line
    /// and the Play page's headline: "60 fps cap × 2x (6x asked) = 120 on
    /// screen".
    /// Where frame generation makes more than the display shows (Glass),
    /// the line stops at the multiplier: [`past_note`] says the rest.
    pub(super) fn pace_words(&mut self) -> String {
        let runs = self.fg_runs();
        let cap = self.fg_cap();
        let past = self.past_display(&cap, runs);
        pace_words(&cap, runs, past)
    }

    /// The cap the next start runs: F10's where it set one, else the
    /// launcher's.
    pub(super) fn fg_cap(&self) -> String {
        match self.f10_seen.switch("frame_rate") {
            "" | "default" => self.settings.frame_rate.clone(),
            seen => seen.to_owned(),
        }
    }

    /// What the next start's frame generation makes a second and the
    /// display's rate, where it makes more than the display shows (Glass
    /// only): the hero's note then opens [`FG_SECTION`], the ways that fit.
    pub(super) fn past_screen(&mut self) -> Option<(u32, u32)> {
        let runs = self.fg_runs();
        let cap = self.fg_cap();
        let hz = self.past_display(&cap, runs)?;
        Some((fgtruth::on_screen(fgtruth::cap_at_start(&cap), runs)?, hz))
    }

    /// [`fgtruth::past_display`], in the Glass look only; with no cap asked
    /// anywhere, for the game's own 60 ([`fgtruth::cap_at_start`]).
    fn past_display(&self, cap: &str, runs: Runs) -> Option<u32> {
        super::glass::on()
            .then(|| fgtruth::past_display(fgtruth::cap_at_start(cap), runs, self.refresh_hz))
            .flatten()
    }

    /// Under the Graphics page's frame generation rows.
    pub(super) fn fg_truth_rows(&mut self, ui: &mut egui::Ui) {
        let runs = self.fg_runs();
        if let Some(line) = runs.line() {
            ui.add_space(6.0);
            match runs {
                Runs::Times { asked, runs: made, .. } if asked > made => callout(ui, Icon::Warn, WARN, &line),
                Runs::NoDlss { .. } => callout(ui, Icon::Warn, WARN, &line),
                _ => widgets::icon_line(ui, Icon::Info, &line, SOFT),
            }
        }
        let cap = self.fg_cap();
        // Only where frame generation passes the screen (in either look)
        // do the ways that fit it show.
        let past = fgtruth::past_display(fgtruth::cap_at_start(&cap), runs, self.refresh_hz);
        if past.is_none() {
            return;
        }
        if let (Some(hz), Some(made)) =
            (self.past_display(&cap, runs), fgtruth::on_screen(fgtruth::cap_at_start(&cap), runs))
        {
            ui.add_space(6.0);
            callout(ui, Icon::Warn, WARN, &past_words(made, hz));
        }
        if runs.mvfg_makes_more() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, None, "Use MVFG for 3x to 6x", false, true).clicked() {
                    self.settings.frame_generator = "mvfg".into();
                }
                if button(ui, None, "Ask for 2x", false, true).clicked() {
                    self.settings.frame_generation = "2x".into();
                }
            });
            ui.label(RichText::new(MVFG_WORDS).size(12.0).color(WEAK));
        }
        self.aim_rows(ui);
    }

    /// The caps and multipliers that reach the display's rate, each a
    /// button that sets the three rows.
    fn aim_rows(&mut self, ui: &mut egui::Ui) {
        let mut picked: Option<Aim> = None;
        // Glass, where frame generation passes the display: the way to the
        // display's rate that keeps the multiplier, only the cap changing,
        // stands out.
        let runs = self.fg_runs();
        let keep = self.past_display(&self.fg_cap(), runs).and(runs.shown());
        for (i, target) in fgtruth::targets(self.refresh_hz).into_iter().enumerate() {
            let aims = fgtruth::aims(target);
            if aims.is_empty() {
                continue;
            }
            let best = keep.filter(|_| i == 0).and_then(|n| fgtruth::keeping(&aims, n));
            ui.add_space(10.0);
            ui.label(widgets::caps_job(&format!("Aim for {target} on screen"), display_strong(10.5), WEAK));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                for aim in aims {
                    let clicked = if Some(aim) == best {
                        button(ui, None, &aim.words(), true, true).on_hover_text(keep_words(aim)).clicked()
                    } else {
                        button(ui, None, &aim.words(), false, true).clicked()
                    };
                    if clicked {
                        picked = Some(aim);
                    }
                }
            });
        }
        ui.add_space(2.0);
        ui.label(RichText::new(AIM_FOOT).size(12.0).color(WEAK));
        if let Some(aim) = picked {
            self.settings.frame_rate = aim.cap.to_string();
            self.settings.frame_generation = fgtruth::word(aim.times).to_owned();
            if aim.needs_mvfg() {
                self.settings.frame_generator = "mvfg".into();
            }
        }
    }
}

/// The Graphics section with the cap, the frame generation rows and the
/// ways that fit the screen (its card spells it out, for the search).
pub(super) const FG_SECTION: &str = "Frame rate and upscaling";

/// Under the MVFG buttons, and under the ways to the screen.
const MVFG_WORDS: &str = "MVFG is ViceLarp's own generator, from the game's motion vectors: up to 6x on any card. Compare it with 2x.";
const AIM_FOOT: &str = "On screen = the cap × the multiplier. Your card has to hold the cap; generated frames only smooth what you see.";

/// The hover of the way that keeps frame generation as it runs.
fn keep_words(aim: Aim) -> String {
    format!(
        "Keeps your {}x frame generation: only the cap changes, to {}, and {} reach the screen.",
        aim.times, aim.cap, aim.on_screen
    )
}

/// The hero's quiet note where frame generation makes `made` a second on
/// a display of `hz` (Glass).
pub(super) fn past_note(made: u32, hz: u32) -> String {
    format!("That makes {made} a second; your screen shows {hz}")
}

/// The note's hover: where a click takes it.
pub(super) fn past_link_words(hz: u32) -> String {
    format!("The caps and multipliers that fit your {hz} Hz screen, in Graphics")
}

/// The Graphics page's warning where frame generation makes `made` a
/// second on a display of `hz`.
fn past_words(made: u32, hz: u32) -> String {
    format!("That makes {made} frames a second, past your {hz} Hz screen: the rest tear or are dropped. Pick a way below.")
}

/// [`App::pace_words`] of a cap word (`60`, `uncap`, empty: F10's), what
/// runs and the display's rate where frame generation passes it.
fn pace_words(cap: &str, runs: Runs, past: Option<u32>) -> String {
    let cap_words = match cap {
        "" | "default" => "frame rate from F10".to_owned(),
        "uncap" => "uncapped".to_owned(),
        r => format!("{r} fps cap"),
    };
    // Past the screen (Glass), the line leaves out what reaches it: the
    // hero's note and the Graphics page say that, once.
    let shown = match past {
        Some(_) => String::new(),
        None => fgtruth::on_screen(cap, runs).map(|n| format!(" = {n} on screen")).unwrap_or_default(),
    };
    match runs {
        Runs::Off => cap_words,
        Runs::Times { asked, runs: made, generator } if asked > made => {
            format!("{cap_words} × {made}x {} ({asked}x asked){shown}", generator.name())
        }
        Runs::Times { runs: made, generator, .. } => format!("{cap_words} × {made}x {}{shown}", generator.name()),
        Runs::ByCard { asked } | Runs::NoCard { asked } => format!("{cap_words}  ·  frame generation {asked}x asked"),
        Runs::NoDlss { asked } => format!("{cap_words}  ·  no frame generation ({asked}x asked of DLSS)"),
    }
}

#[cfg(test)]
mod tests {
    use super::{AIM_FOOT, MVFG_WORDS, keep_words, pace_words, past_link_words, past_note, past_words};
    use crate::fgtruth::runs;
    use crate::gpu;

    #[test]
    fn the_ways_to_the_screen_show_only_past_it() {
        let src = include_str!("fgrow.rs");
        let rows = &src[src.find("fn fg_truth_rows(").unwrap()..];
        let rows = &rows[..rows.find("\n    }\n").unwrap()];
        let gate = rows.find("if past.is_none() {").expect("a gate");
        assert!(rows[gate..].starts_with("if past.is_none() {\n            return;"), "{rows}");
        for after in [concat!("Use MVFG", " for"), "self.aim_rows(ui)"] {
            assert!(rows.find(after).expect(after) > gate, "{after} only past the screen");
        }
        assert!(rows.contains("let past = fgtruth::past_display("), "in both looks");
        for line in [MVFG_WORDS, AIM_FOOT] {
            assert!(line.chars().count() <= 120, "{line}");
        }
    }

    #[test]
    fn the_status_line_says_what_reaches_the_screen() {
        let amd = Some(gpu::AMD);
        assert_eq!(pace_words("60", runs("6x", "", amd), None), "60 fps cap × 2x FSR (6x asked) = 120 on screen");
        assert_eq!(pace_words("60", runs("2x", "fsr", amd), None), "60 fps cap × 2x FSR = 120 on screen");
        assert_eq!(pace_words("40", runs("3x", "mvfg", amd), None), "40 fps cap × 3x MVFG = 120 on screen");
        assert_eq!(pace_words("60", runs("off", "", amd), None), "60 fps cap");
        assert_eq!(pace_words("uncap", runs("2x", "", amd), None), "uncapped × 2x FSR");
        assert_eq!(pace_words("", runs("", "", amd), None), "frame rate from F10");
        assert_eq!(pace_words("default", runs("6x", "", amd), None), "frame rate from F10 × 2x FSR (6x asked)");
        assert_eq!(
            pace_words("120", runs("4x", "", Some(gpu::NVIDIA)), None),
            "120 fps cap  ·  frame generation 4x asked"
        );
        assert_eq!(
            pace_words("60", runs("4x", "dlss", amd), None),
            "60 fps cap  ·  no frame generation (4x asked of DLSS)"
        );
    }

    #[test]
    fn glass_says_when_frame_generation_passes_the_screen() {
        let amd = Some(gpu::AMD);
        // The pace line never says it (the bar's, the hero's): only what
        // the cap and the multiplier are.
        assert_eq!(pace_words("144", runs("2x", "", amd), Some(165)), "144 fps cap × 2x FSR");
        assert_eq!(pace_words("144", runs("6x", "", amd), Some(165)), "144 fps cap × 2x FSR (6x asked)");
        assert_eq!(pace_words("uncap", runs("2x", "", amd), Some(165)), "uncapped × 2x FSR");
        assert_eq!(pace_words("", runs("2x", "", amd), Some(100)), "frame rate from F10 × 2x FSR");
        assert_eq!(pace_words("144", runs("off", "", amd), Some(165)), "144 fps cap");
        // The hero's quiet note says it, short, and where to change it.
        assert_eq!(past_note(288, 165), "That makes 288 a second; your screen shows 165");
        assert!(past_note(288, 165).chars().count() <= 60);
        assert_eq!(past_link_words(165), "The caps and multipliers that fit your 165 Hz screen, in Graphics");
        // Graphics says it once, by the setting, in a callout's length.
        let warn = past_words(288, 165);
        assert!(warn.starts_with("That makes 288 frames a second, past your 165 Hz screen"), "{warn}");
        assert!(warn.chars().count() <= 120, "{}", warn.chars().count());
        let keep = keep_words(crate::fgtruth::Aim { cap: 80, times: 2, on_screen: 160 });
        assert_eq!(keep, "Keeps your 2x frame generation: only the cap changes, to 80, and 160 reach the screen.");
    }
}
