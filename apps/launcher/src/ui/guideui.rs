//! The options' guidance in the window (`crate::guide`): a small sign on
//! each option's row, and under the row a panel that opens with why, what
//! the option does and costs, and a drawn example (`diagram`). One panel is
//! open at a time. `widgets::setting` finds a row's sign by its name, so
//! the pages' rows are written as before.

use std::sync::Arc;

use eframe::egui::{self, Align, Id, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, pos2, vec2};

use super::theme::*;
use super::{App, anim, diagram, widgets};
use crate::guide::{self, Advice, Opt, Pc, Sign, Vendor};
use crate::motion;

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

fn open_id() -> Id {
    Id::unique("guide-open")
}

fn filter_id() -> Id {
    Id::unique("guide-filter")
}

fn colour(sign: Sign) -> egui::Color32 {
    match sign {
        Sign::HighlyRecommended => ACCENT,
        Sign::Recommended => GOOD,
        Sign::Depends => SOFT,
        Sign::Optional => WEAK,
        Sign::NotImportant => FAINT,
    }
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
        // The preview opens a panel (by its row's name) or sets the filter,
        // for pictures: `LARPCITY_PREVIEW_GUIDE`, `LARPCITY_PREVIEW_GUIDE_FILTER`.
        #[cfg(feature = "preview")]
        if ctx.data(|d| d.get_temp::<Arc<Table>>(table_id())).is_none() {
            if let Ok(name) = std::env::var("LARPCITY_PREVIEW_GUIDE")
                && let Some((opt, _)) = guide::OPTIONS.iter().find(|(_, n)| *n == name)
            {
                ctx.data_mut(|d| d.insert_temp(open_id(), Some(*opt)));
            }
            if std::env::var_os("LARPCITY_PREVIEW_GUIDE_FILTER").is_some() {
                ctx.data_mut(|d| d.insert_temp(filter_id(), true));
            }
        }
        let runs = self.settings.runs.len();
        let fresh = ctx.data(|d| d.get_temp::<Arc<Table>>(table_id())).is_some_and(|t| t.pc == pc && t.runs == runs);
        if fresh {
            return;
        }
        let rows = guide::OPTIONS
            .iter()
            .map(|&(opt, name)| {
                let own = guide::switch_key(opt).and_then(|key| guide::own_runs(&self.settings.runs, key)).map(|((a, x), (b, y))| {
                    Arc::from(format!("Your own runs: {x:.1} fps average with \"{a}\", then {y:.1} with \"{b}\", nothing else changed."))
                });
                (name, Entry { opt, advice: Arc::new(guide::advice(opt, &pc)), own })
            })
            .collect();
        ctx.data_mut(|d| d.insert_temp(table_id(), Arc::new(Table { pc, runs, rows })));
    }
}

/// The guidance for the row named `title`, if it has any.
pub fn find(ctx: &egui::Context, title: &str) -> Option<Entry> {
    let table = ctx.data(|d| d.get_temp::<Arc<Table>>(table_id()))?;
    table.rows.iter().find(|(name, _)| *name == title).map(|(_, e)| e.clone())
}

/// "Show: all / recommended for this PC", at the top of a page of options.
pub fn filter(ui: &mut egui::Ui) {
    let id = filter_id();
    let only = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut value = if only { "recommended" } else { "all" }.to_owned();
    anim::entering(ui, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(widgets::caps_job("Show", display_strong(10.5), WEAK));
            widgets::segmented(ui, "guide-filter", &mut value, &[("all", "All", None), ("recommended", "Recommended for this PC", None)]);
            ui.add_space(8.0);
            let words = RichText::new("Each option carries a sign for this PC. Click a sign for why, what it costs and an example.")
                .size(12.0)
                .color(WEAK);
            if super::glass::on() {
                // Wrapped in the room the row leaves: a line wider than the
                // window would widen every card under it past the edge.
                ui.add(egui::Label::new(words).wrap());
            } else {
                ui.label(words);
            }
        });
    });
    ui.add_space(18.0);
    ui.ctx().data_mut(|d| d.insert_temp(id, value == "recommended"));
}

/// How solid a row is drawn: the filter fades what is not recommended.
pub fn dim(ctx: &egui::Context, e: &Entry) -> f32 {
    let only = ctx.data(|d| d.get_temp::<bool>(filter_id())).unwrap_or(false);
    let faded = only && !e.advice.sign.recommended();
    1.0 - 0.72 * anim::toward(ctx, Id::unique(("guide-dim", e.opt)), faded, motion::MOVE)
}

/// Closes the sign panel that is open, if one is (Escape's); whether one
/// was.
pub fn close(ctx: &egui::Context) -> bool {
    let open = ctx.data(|d| d.get_temp::<Option<Opt>>(open_id())).flatten().is_some();
    if open {
        ctx.data_mut(|d| d.insert_temp(open_id(), None::<Opt>));
    }
    open
}

fn is_open(ctx: &egui::Context, opt: Opt) -> bool {
    ctx.data(|d| d.get_temp::<Option<Opt>>(open_id())).flatten() == Some(opt)
}

/// The sign on a row: a lamp in the sign's colour and its name, which opens
/// the row's panel (and closes the one open before).
pub fn chip(ui: &mut egui::Ui, e: &Entry) -> egui::Response {
    let sign = e.advice.sign;
    let open = is_open(ui.ctx(), e.opt);
    if super::glass::on() {
        let response = super::glass::rows::sign_chip(ui, sign.label(), glass_colour(sign), sign.recommended(), open);
        return answer(ui, e, open, response);
    }
    let galley = ui.painter().layout_job(widgets::caps_job(sign.label(), display_strong(9.5), TEXT));
    let size = vec2(galley.size().x + 12.0 + 16.0, 18.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = anim::toward(ui.ctx(), response.id.with("hover"), response.hovered() || open, motion::FAST);
    let turn = anim::toward(ui.ctx(), response.id.with("open"), open, motion::QUICK);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let c = colour(sign);
        let lamp = Rect::from_center_size(pos2(rect.left() + 3.0, rect.center().y), vec2(6.0, 6.0));
        if sign.recommended() {
            p.rect_filled(lamp, 1.0, c);
        } else {
            p.rect_stroke(lamp, 1.0, Stroke::new(1.0, c), StrokeKind::Inside);
        }
        let ink = lerp_colour(if sign.recommended() { SOFT } else { WEAK }, TEXT, hover);
        widgets::paint_caps(p, pos2(rect.left() + 12.0, rect.center().y), egui::Align2::LEFT_CENTER, sign.label(), 9.5, ink);
        // A small chevron that turns over as the panel opens.
        let at = pos2(rect.right() - 6.0, rect.center().y);
        let h = 2.0 * (1.0 - 2.0 * turn);
        p.line(vec![at + vec2(-3.5, -h), at + vec2(0.0, h), at + vec2(3.5, -h)], Stroke::new(1.2, lerp_colour(FAINT, TEXT, hover)));
    }
    widgets::focus_ring(ui, &response, rect.expand2(vec2(4.0, 1.0)), 2.0);
    answer(ui, e, open, response)
}

/// A sign's colour in Glass: Tide for the strongest, Signal for the
/// recommended, the text's own for the rest.
fn glass_colour(sign: Sign) -> egui::Color32 {
    use super::glass::tokens as g;
    match sign {
        Sign::HighlyRecommended => g::TIDE,
        Sign::Recommended => g::SIGNAL,
        Sign::Depends => g::TEXT_2,
        Sign::Optional | Sign::NotImportant => g::TEXT_3,
    }
}

/// A sign's click opens its row's panel (and closes the one open before).
fn answer(ui: &egui::Ui, e: &Entry, open: bool, response: egui::Response) -> egui::Response {
    if response.clicked() {
        let next = if open { None } else { Some(e.opt) };
        ui.ctx().data_mut(|d| d.insert_temp(open_id(), next));
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if open { "Close" } else { "Why, what it costs, and an example" })
}

/// The panel under a row, unfolding as it opens.
pub fn panel(ui: &mut egui::Ui, e: &Entry) {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("guide-panel", e.opt));
    let t = anim::toward(&ctx, id, is_open(&ctx, e.opt), motion::MOVE);
    if t <= 0.0 {
        return;
    }
    let width = ui.available_width();
    let known = ctx.data(|d| d.get_temp::<f32>(id.with("height"))).unwrap_or(150.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, (known + 10.0) * t), Sense::hover());
    let full = Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(width, known));
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(full).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.multiply_opacity(t);
    let c = colour(e.advice.sign);
    let glass = super::glass::on();
    let radius = if glass { super::glass::tokens::R_CONTROL } else { 3.0 };
    let inner = egui::Frame::new()
        .fill(if glass { super::glass::tokens::white(5) } else { PANEL })
        .stroke(Stroke::new(1.0, if glass { super::glass::tokens::white(9) } else { HAIRLINE }))
        .corner_radius(radius)
        .inner_margin(egui::Margin { left: 18, right: 14, top: 14, bottom: 14 })
        .show(&mut child, |ui| {
            let room = ui.available_width();
            let beside = room >= 560.0;
            let text_w = if beside { room - diagram::SIZE.x - 24.0 } else { room };
            let words = |ui: &mut egui::Ui| {
                ui.set_width(text_w);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(widgets::caps_job(e.advice.sign.label(), display_strong(11.0), if e.advice.sign.recommended() { c } else { TEXT }));
                    ui.label(widgets::caps_job("for this PC", display_strong(11.0), WEAK));
                });
                ui.add(Label::new(RichText::new(&e.advice.why).font(semibold(13.5)).color(TEXT)).wrap());
                ui.add_space(2.0);
                ui.label(widgets::caps_job("What it does, what it costs", display_strong(9.5), WEAK));
                ui.add(Label::new(RichText::new(e.advice.what).size(12.5).color(SOFT)).wrap());
                if let Some(own) = &e.own {
                    ui.add_space(2.0);
                    widgets::icon_line(ui, widgets::Icon::Check, own, SOFT);
                }
            };
            if beside {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    ui.vertical(words);
                    diagram::show(ui, e.advice.picture, id.with("picture"));
                });
            } else {
                words(ui);
                ui.add_space(8.0);
                diagram::show(ui, e.advice.picture, id.with("picture"));
            }
        });
    let frame = inner.response.rect;
    // The sign's colour down the panel's left edge.
    // (In Glass, a short pill inside its rounded corners.)
    let bar = if glass {
        Rect::from_min_size(frame.min + vec2(0.0, radius), vec2(2.0, (frame.height() - 2.0 * radius).max(2.0)))
    } else {
        Rect::from_min_size(frame.min, vec2(2.0, frame.height()))
    };
    child.painter().rect_filled(
        bar,
        if glass { egui::CornerRadius::same(1) } else { egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 } },
        if e.advice.sign.recommended() { c } else { EDGE_HI },
    );
    let measured = frame.height();
    if (measured - known).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(id.with("height"), measured));
        ctx.request_repaint();
    }
}
