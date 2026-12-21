//! The options' guidance in the window (`crate::guide`): each option's
//! sign for this PC, why, what it does and costs, and a drawn example
//! (`diagram`), shown while the pointer rests on the option's name. The
//! row itself carries no sign. `widgets::setting` finds a row's guidance by
//! its name, so the pages' rows are written as before.

use std::sync::Arc;

use eframe::egui::{self, Id, Label, RichText};

use super::theme::*;
use super::{App, diagram};
use crate::guide::{self, Advice, Opt, Pc, Vendor};

/// A row's guidance.
#[derive(Clone)]
pub struct Entry {
    pub opt: Opt,
    pub advice: Arc<Advice>,
    /// The player's own before and after, when two kept runs show one.
    pub own: Option<Arc<str>>,
}

struct Table {
    pc: Pc,
    runs: usize,
    rows: Vec<(&'static str, Entry)>,
}

fn table_id() -> Id {
    Id::unique("guide-table")
}

impl App {
    /// Once a frame, before the pages: the signs for this PC, worked out
    /// again only when what they depend on changed.
    pub(super) fn guide_install(&self, ctx: &egui::Context) {
        let card = self.card.as_ref();
        let fsr_runtime = self.ready.lock().ok().and_then(|r| {
            r.as_ref().map(|(_, checks)| !checks.iter().any(|c| matches!(c.fetch, Some(crate::ready::Fetch::Fsr))))
        });
        let pc = Pc {
            vendor: match card.map(|c| c.vendor) {
                Some(crate::gpu::AMD) => Vendor::Amd,
                Some(crate::gpu::NVIDIA) => Vendor::Nvidia,
                Some(crate::gpu::INTEL) => Vendor::Intel,
                _ => Vendor::Unknown,
            },
            rdna4: card.and_then(|c| c.amd_generation()) == Some("RDNA 4"),
            vram_mb: card.map_or(0, |c| c.vram_mb),
            refresh_hz: self.refresh_hz,
            fsr_runtime,
            last_average: self
                .settings
                .runs
                .last()
                .filter(|r| !r.compile_run() && !r.timing_run())
                .map(|r| r.report.average_fps),
        };
        let runs = self.settings.runs.len();
        let fresh = ctx.data(|d| d.get_temp::<Arc<Table>>(table_id())).is_some_and(|t| t.pc == pc && t.runs == runs);
        if fresh {
            return;
        }
        install(ctx, pc, &self.settings.runs);
    }
}

/// Works out every option's sign for `pc` and keeps the table where the
/// rows find it.
fn install(ctx: &egui::Context, pc: Pc, runs: &[crate::runs::Run]) {
    let rows = guide::OPTIONS
        .iter()
        .map(|&(opt, name)| {
            let own = guide::switch_key(opt).and_then(|key| guide::own_runs(runs, key)).map(|((a, x), (b, y))| {
                Arc::from(format!("Your own runs: {x:.1} fps average with \"{a}\", then {y:.1} with \"{b}\", nothing else changed."))
            });
            (name, Entry { opt, advice: Arc::new(guide::advice(opt, &pc)), own })
        })
        .collect();
    let runs = runs.len();
    ctx.data_mut(|d| d.insert_temp(table_id(), Arc::new(Table { pc, runs, rows })));
}

/// The sign's line over an option's name: "For this PC: Recommended".
pub fn sign_words(e: &Entry) -> String {
    format!("For this PC: {}", e.advice.sign.label())
}

/// The guidance for the row named `title`, if it has any.
pub fn find(ctx: &egui::Context, title: &str) -> Option<Entry> {
    let table = ctx.data(|d| d.get_temp::<Arc<Table>>(table_id()))?;
    table.rows.iter().find(|(name, _)| *name == title).map(|(_, e)| e.clone())
}

/// Once drew "Show: all / recommended for this PC" at the top of a page of
/// options. Every option shows now, so it draws nothing; kept for the
/// page's call.
pub fn filter(_ui: &mut egui::Ui) {}

/// Escape's: once closed the panel a sign opened. Signs open no panel now,
/// so there is never one to close.
pub fn close(_ctx: &egui::Context) -> bool {
    false
}

/// What shows while the pointer rests on an option's name: its sign for
/// this PC, why, what it does and costs, the player's own runs when they
/// show it, and the drawn example.
pub fn hover(ui: &mut egui::Ui, e: &Entry) {
    let glass = super::glass::on();
    let (good, ink, quiet) = if glass {
        use super::glass::tokens as g;
        (g::SIGNAL, g::TEXT, g::TEXT_2)
    } else {
        (GOOD, TEXT, SOFT)
    };
    ui.set_max_width(diagram::SIZE.x + 120.0);
    ui.spacing_mut().item_spacing.y = 6.0;
    let sign = if e.advice.sign.recommended() { good } else { quiet };
    ui.label(RichText::new(sign_words(e)).font(semibold(12.5)).color(sign));
    ui.add(Label::new(RichText::new(&e.advice.why).font(semibold(13.0)).color(ink)).wrap());
    ui.add(Label::new(RichText::new(e.advice.what).size(12.5).color(quiet)).wrap());
    if let Some(own) = &e.own {
        ui.add(Label::new(RichText::new(own.as_ref()).size(12.5).color(quiet)).wrap());
    }
    diagram::show(ui, e.advice.picture, Id::unique(("guide-hover", e.opt)));
}

/// For tests of the shared helpers: the signs for a plain PC, and frames
/// drawn with the pointer where asked, read back as what they painted.
#[cfg(test)]
pub mod testing {
    use eframe::egui::{self, Color32, Pos2, Rect, Shape};

    /// The signs for a PC the launcher knows nothing of.
    pub fn install(ctx: &egui::Context) {
        super::install(ctx, crate::guide::Pc::default(), &[]);
    }

    /// What one frame painted: its words (and where each is), every filled
    /// box and its colour, and how far each shape reaches.
    #[derive(Default)]
    pub struct Painted {
        pub words: Vec<String>,
        pub places: Vec<(String, Rect)>,
        pub boxes: Vec<(Rect, Color32)>,
        pub reach: Vec<Rect>,
        pub circles: usize,
    }

    impl Painted {
        pub fn says(&self, part: &str) -> bool {
            let part = part.to_lowercase();
            self.words.iter().any(|w| w.to_lowercase().contains(&part))
        }
    }

    fn read(shape: &Shape, out: &mut Painted) {
        if let Shape::Vec(v) = shape {
            return v.iter().for_each(|s| read(s, out));
        }
        let r = shape.visual_bounding_rect();
        if r.is_positive() {
            out.reach.push(r);
        }
        match shape {
            Shape::Text(t) => {
                out.words.push(t.galley.text().to_owned());
                out.places.push((t.galley.text().to_owned(), r));
            }
            Shape::Rect(r) => out.boxes.push((r.rect, r.fill)),
            Shape::Circle(_) => out.circles += 1,
            _ => {}
        }
    }

    /// One frame of `add` for `input` on a 1000 by 800 screen, read back.
    pub fn frame(ctx: &egui::Context, mut input: egui::RawInput, add: &mut impl FnMut(&mut egui::Ui)) -> Painted {
        input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0)));
        let mut pass = ctx.run_ui(input, |ui| add(ui));
        pass.textures_delta.clear();
        let mut out = Painted::default();
        for clipped in &pass.shapes {
            read(&clipped.shape, &mut out);
        }
        out
    }

    /// Draws `add` in frames a second apart, the pointer coming to rest at
    /// `pointer` from the second (none: away), and reads the last one.
    pub fn frames(ctx: &egui::Context, n: usize, pointer: Option<Pos2>, mut add: impl FnMut(&mut egui::Ui)) -> Painted {
        let mut last = Painted::default();
        for i in 0..n {
            let mut input = egui::RawInput { time: Some(i as f64), ..Default::default() };
            if let (Some(p), 1) = (pointer, i) {
                input.events.push(egui::Event::PointerMoved(p));
            }
            last = frame(ctx, input, &mut add);
        }
        last
    }

    /// Clicks at `at` (pointer in, down, up) in frames 1/60 s apart from
    /// `t`, then draws `after` more; what each frame from the click on
    /// painted.
    pub fn click(ctx: &egui::Context, t: f64, at: Pos2, after: usize, mut add: impl FnMut(&mut egui::Ui)) -> Vec<Painted> {
        let step = 1.0 / 60.0;
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut out = Vec::new();
        for (i, events) in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]]
            .into_iter()
            .chain(std::iter::repeat_with(Vec::new).take(after))
            .enumerate()
        {
            let input = egui::RawInput { time: Some(t + step * i as f64), events, ..Default::default() };
            let painted = frame(ctx, input, &mut add);
            if i >= 2 {
                out.push(painted);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_reads_as_its_word_for_this_pc() {
        let pc = Pc::default();
        let entry = |opt| Entry { opt, advice: Arc::new(guide::advice(opt, &pc)), own: None };
        // Borderless is always the safe pick.
        assert_eq!(sign_words(&entry(guide::Opt::Window)), "For this PC: Recommended");
        // With nothing known of the card, Potato mode depends.
        assert_eq!(sign_words(&entry(guide::Opt::Potato)), "For this PC: Depends");
    }
}
