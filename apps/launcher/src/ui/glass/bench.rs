//! Glass's workbench: a page of options on a wide window. Its sections at
//! the left (the one in view marked, a click goes to it), the options in the
//! middle, and at the right a panel that stays put: on Graphics the
//! picture's path (`framepath`), and on every page what the option under the
//! pointer does, its whole line, its sign for this PC and its drawn example.
//! With less room the sections go first, then the panel, and an option's
//! guidance shows on hover as before.

use std::sync::Arc;

use eframe::egui::{self, Context, Id, Label, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::super::{Page, anim, diagram, guideui, widgets::Icon};
use super::tokens::*;
use super::{framepath, rows};
use crate::motion;

/// The sections' width, the panel's, and the gap between the parts.
pub const NAV_W: f32 = 208.0;
pub const PANEL_W: f32 = 420.0;
const GAP: f32 = 36.0;
/// The least the options keep beside the panel, and beside both.
const COLUMN_MIN: f32 = 700.0;

/// The Mods page's detail panel (`ui/modlib/browse.rs`): wider than an
/// option's on a wide window (`DETAIL_MIN` on a smaller one), beside a list
/// that keeps at least `LIST_MIN` and reads best no wider than `LIST_MAX`.
pub const DETAIL_W: f32 = 480.0;
const DETAIL_MIN: f32 = 400.0;
const LIST_MIN: f32 = 460.0;
const LIST_MAX: f32 = 820.0;

/// The Runs page's one column, wider than a page of reading: its dashboard
/// stands its kept runs and the picked run side by side (`runspage::dash`).
pub const DASHBOARD_W: f32 = 1400.0;

/// Where a page's parts stand, from the left of the room it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub nav: Option<f32>,
    pub column: (f32, f32),
    pub panel: Option<f32>,
    /// The panel's width.
    pub panel_w: f32,
}

/// Whether `page` is one of options, laid out as a workbench.
pub fn has(page: Page) -> bool {
    matches!(page, Page::Graphics | Page::Controls | Page::Language | Page::Tools)
}

/// Whether `page` is a list with the picked item's detail beside it.
pub fn has_detail(page: Page) -> bool {
    page == Page::Mods
}

/// The parts of `page` in `room` points: whole, centred together.
pub fn arrange(page: Page, room: f32) -> Parts {
    let most = if page == Page::Runs { DASHBOARD_W } else { COLUMN };
    let alone = room.clamp(320.0, most);
    let single = Parts { nav: None, column: (((room - alone) / 2.0).max(0.0), alone), panel: None, panel_w: PANEL_W };
    if has_detail(page) {
        if room < LIST_MIN + GAP + DETAIL_MIN {
            return single;
        }
        let detail = (room * 0.42).clamp(DETAIL_MIN, DETAIL_W);
        let width = (room - GAP - detail).min(LIST_MAX);
        let side = ((room - width - GAP - detail) / 2.0).max(0.0);
        return Parts { nav: None, column: (side, width), panel: Some(side + width + GAP), panel_w: detail };
    }
    if !has(page) || room < COLUMN_MIN + GAP + PANEL_W {
        return single;
    }
    let nav = room >= COLUMN_MIN + 2.0 * GAP + PANEL_W + NAV_W;
    let lead = if nav { NAV_W + GAP } else { 0.0 };
    let width = (room - lead - GAP - PANEL_W).min(COLUMN);
    let side = ((room - lead - width - GAP - PANEL_W) / 2.0).max(0.0);
    Parts { nav: nav.then_some(side), column: (side + lead, width), panel: Some(side + lead + width + GAP), panel_w: PANEL_W }
}

// ------------------------------------------------------------ this frame ---

/// What the page drew: its sections, and the option looked at.
#[derive(Clone, Default)]
struct Seen {
    page: Option<u8>,
    /// The panel is on show, so the options' guidance needs no hover.
    panel: bool,
    /// The sections of the last whole frame, and this frame's so far: each
    /// one's name and where its top was.
    sections: Vec<(Arc<str>, f32)>,
    next: Vec<(Arc<str>, f32)>,
    /// The option the panel tells of, and since when.
    look: Option<Look>,
}

#[derive(Clone)]
struct Look {
    title: Arc<str>,
    about: Arc<str>,
    since: f64,
    /// The pointer chose it (else it is only the page's first).
    chosen: bool,
}

fn id() -> Id {
    Id::unique("g-bench")
}

/// A new frame of `page`: the last one's sections are the ones to show.
pub fn begin(ctx: &Context, page: Page, panel: bool) {
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Seen>(id());
        if s.page != Some(page as u8) {
            *s = Seen { page: Some(page as u8), ..Seen::default() };
        }
        s.panel = panel;
        s.sections = std::mem::take(&mut s.next);
    });
}

/// Whether the panel is on show.
pub fn panel_on(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<Seen>(id())).is_some_and(|s| s.panel)
}

/// A section titled `title` starts at `y`.
pub fn section(ctx: &Context, title: &str, y: f32) {
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Seen>(id());
        if s.page.is_some() && s.next.iter().all(|(t, _)| t.as_ref() != title) {
            s.next.push((title.into(), y));
        }
    });
}

/// The page's sections start here: its own title is not one of them.
pub fn from_here(ctx: &Context) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Seen>(id()).next.clear());
}

/// The option `title` was drawn in `rect`: the panel tells of it while the
/// pointer is on it and after, and of the page's first until then.
pub fn option(ui: &Ui, title: &str, about: &str, rect: Rect) {
    let ctx = ui.ctx();
    if !panel_on(ctx) {
        return;
    }
    // As far as the row lights up (`widgets::hover_row`).
    let over = ui.is_enabled() && ui.rect_contains_pointer(rect.expand2(vec2(10.0, 6.0)));
    let now = anim::now(ctx);
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Seen>(id());
        let same = s.look.as_ref().is_some_and(|l| l.title.as_ref() == title);
        if over && !same {
            s.look = Some(Look { title: title.into(), about: about.into(), since: now, chosen: true });
        } else if let Some(l) = s.look.as_mut().filter(|_| same) {
            l.chosen |= over;
            if l.about.as_ref() != about {
                l.about = about.into();
            }
        } else if s.look.is_none() {
            s.look = Some(Look { title: title.into(), about: about.into(), since: now, chosen: false });
        }
    });
}

/// The section in view: the last whose top has reached `line`, the first
/// before any has, the last one at the page's end.
fn in_view(tops: &[f32], line: f32, at_end: bool) -> usize {
    if at_end {
        return tops.len().saturating_sub(1);
    }
    tops.iter().rposition(|y| *y <= line).unwrap_or(0)
}

// ----------------------------------------------------------------- parts ---

/// The sections, in `rect`. `at_end`: the page is scrolled to its foot.
pub fn nav(ui: &mut Ui, rect: Rect, line: f32, at_end: bool) {
    let ctx = ui.ctx().clone();
    let sections = ctx.data(|d| d.get_temp::<Seen>(id())).unwrap_or_default().sections;
    if sections.len() < 2 {
        return;
    }
    let tops: Vec<f32> = sections.iter().map(|s| s.1).collect();
    let here = in_view(&tops, line, at_end);
    const ROW: f32 = 34.0;
    let top = rect.top() + 6.0;
    let slab = Rect::from_min_size(rect.min, vec2(rect.width(), sections.len() as f32 * ROW + 12.0));
    ui.painter().rect_filled(slab, corner(R_GROUP), white(3));
    let y = ctx.animate_value_with_time(id().with("mark"), here as f32, anim::secs(&ctx, motion::QUICK * 1.5));
    let mark = Rect::from_min_size(pos2(rect.left() + 6.0, top + y * ROW + 2.0), vec2(rect.width() - 12.0, ROW - 4.0));
    ui.painter().rect_filled(mark, corner(R_CONTROL - 2.0), white(9));
    ui.painter().rect_filled(Rect::from_min_size(mark.min + vec2(0.0, 7.0), vec2(3.0, mark.height() - 14.0)), corner(2.0), accent());
    for (i, (title, _)) in sections.iter().enumerate() {
        let row = Rect::from_min_size(pos2(rect.left() + 6.0, top + i as f32 * ROW), vec2(rect.width() - 12.0, ROW));
        let response = ui.interact(row, id().with(("go", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == here, title.as_ref()));
        super::widgets::focus_ring(ui, &response, row, R_CONTROL);
        let ink = if i == here { TEXT } else if response.hovered() { mix(TEXT_2, TEXT, 0.6) } else { TEXT_2 };
        let font = if i == here { strong(FOOTNOTE + 1.0) } else { body(FOOTNOTE + 1.0) };
        let mut job = egui::text::LayoutJob::simple_singleline(super::sentence(title).into_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(row.width() - 24.0);
        let words = ui.painter().layout_job(job);
        ui.painter().galley(pos2(row.left() + 14.0, row.center().y - words.size().y / 2.0), words, ink);
        if response.clicked() {
            super::play::jump_to(&ctx, title);
        }
    }
}

/// The panel, in `rect`: `path` on Graphics, then the option looked at.
pub fn panel(ui: &mut Ui, rect: Rect, path: Option<&framepath::Path>) {
    let ctx = ui.ctx().clone();
    let Some(seen) = ctx.data(|d| d.get_temp::<Seen>(id())) else { return };
    let mut at = rect.top();
    if let Some(path) = path {
        let r = Rect::from_min_size(pos2(rect.left(), at), vec2(rect.width(), framepath::TALL_H + 2.0 * PAD + 34.0));
        if r.bottom() <= rect.bottom() {
            surface(ui, r);
            inside(ui, r, "path", |ui| {
                ui.label(RichText::new("Your picture's path").font(strong(HEADLINE)).color(TEXT));
                ui.add_space(8.0);
                framepath::tall(ui, path);
            });
            at = r.bottom() + 16.0;
        }
    }
    let Some(look) = seen.look else { return };
    let room = Rect::from_min_max(pos2(rect.left(), at), rect.max);
    if room.height() < 150.0 {
        return;
    }
    // Its own height, as it was last frame: the surface goes under the words.
    let h_id = id().with("height");
    let h = ctx.data(|d| d.get_temp::<f32>(h_id)).unwrap_or(220.0).min(room.height());
    let shown = ctx.animate_value_with_time(h_id.with("shown"), h, anim::secs(&ctx, motion::QUICK));
    surface(ui, Rect::from_min_size(room.min, vec2(room.width(), shown)));
    let t = motion::ease_out(motion::progress((anim::now(&ctx) - look.since) as f32, anim::secs(&ctx, motion::QUICK)));
    if t < 1.0 {
        ctx.request_repaint();
    }
    let used = inside(ui, room, "option", |ui| {
        ui.multiply_opacity(t);
        ui.add_space((1.0 - t) * 6.0);
        tell(ui, &look);
    });
    // More than there is room for stays as it is, cut at the foot: asked for
    // again it would be asked for ever.
    if (used - h).abs() > 0.5 && (h < room.height() || used < h) {
        ctx.data_mut(|d| d.insert_temp(h_id, used));
        ctx.request_repaint();
    }
}

const PAD: f32 = 20.0;

/// A surface at the top of `rect` as tall as what `add` puts in it (as it
/// was last frame; it scrolls when that is more than there is); gives where
/// the next one starts.
pub fn boxed(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) -> f32 {
    let id = id().with(("boxed", salt));
    let h = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(240.0).min(rect.height());
    surface(ui, Rect::from_min_size(rect.min, vec2(rect.width(), h)));
    let mut inner = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect.shrink(PAD)));
    let took = egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, true])
        .max_height(rect.height() - 2.0 * PAD)
        .show(&mut inner, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            add(ui);
            ui.min_rect().height()
        })
        .inner;
    let used = took + 2.0 * PAD;
    if (used - h).abs() > 0.5 && (h < rect.height() || used < h) {
        ui.ctx().data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_repaint();
    }
    rect.top() + h + 16.0
}

fn surface(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, corner(R_GROUP), GLASS);
    ui.painter().rect_stroke(r, corner(R_GROUP), Stroke::new(1.0, white(8)), egui::StrokeKind::Inside);
}

/// `add` inside `r`'s padding; the height it took, padding and all.
fn inside(ui: &mut Ui, r: Rect, salt: &str, add: impl FnOnce(&mut Ui)) -> f32 {
    let out = ui.scope_builder(UiBuilder::new().id_salt(salt).max_rect(r.shrink(PAD)), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        add(ui);
    });
    out.response.rect.height() + 2.0 * PAD
}

/// An option told in full: its name, its sign for this PC and why, its
/// drawn example, its line and what it costs, and the player's own runs.
fn tell(ui: &mut Ui, look: &Look) {
    let guide = guideui::find(ui.ctx(), &look.title);
    ui.add(Label::new(RichText::new(super::sentence(&look.title)).font(display(20.0)).color(TEXT)).wrap());
    if let Some(g) = &guide {
        let good = g.advice.sign.recommended();
        rows::icon_chip(ui, good.then_some(Icon::Check), &guideui::sign_words(g), if good { rows::Tone::Good } else { rows::Tone::Plain });
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new(&g.advice.why).font(strong(BODY)).color(TEXT)).wrap());
        ui.add_space(6.0);
        example(ui, g.advice.picture, look);
        ui.add_space(6.0);
    }
    if !look.about.is_empty() {
        ui.add(Label::new(RichText::new(look.about.as_ref()).font(body(BODY)).color(TEXT_2)).wrap());
    }
    if let Some(g) = &guide {
        ui.add(Label::new(RichText::new(g.advice.what).font(body(BODY)).color(TEXT_2)).wrap());
        if let Some(own) = &g.own {
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(own.as_ref()).font(body(BODY)).color(TIDE)).wrap());
        }
    }
}

/// The option's drawn example across the panel; it plays once as the
/// option comes on show.
fn example(ui: &mut Ui, picture: crate::guide::Picture, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
    let ctx = ui.ctx();
    let t = if look.chosen { motion::progress((anim::now(ctx) - look.since) as f32 - 0.1, anim::secs(ctx, 1.1)) } else { 1.0 };
    if t < 1.0 {
        ctx.request_repaint();
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect_filled(rect, corner(R_CONTROL), shadow(0.35));
        diagram::paint(&p, rect.shrink2(vec2(22.0, 18.0)), picture, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::guideui::testing;

    #[test]
    fn a_page_gets_its_parts_as_the_window_has_room() {
        // 2560 wide: all three, centred, none over another.
        let p = arrange(Page::Graphics, 2560.0 - SIDEBAR_W - 2.0 * GUTTER);
        let (nav, panel) = (p.nav.expect("sections"), p.panel.expect("the panel"));
        assert_eq!(p.column.1, COLUMN);
        assert!(nav + NAV_W + GAP <= p.column.0 + 0.1 && p.column.0 + p.column.1 + GAP <= panel + 0.1);
        let right = 2560.0 - SIDEBAR_W - 2.0 * GUTTER - (panel + PANEL_W);
        assert!((right - nav).abs() < 0.5, "centred: {nav} {right}");
        // 1920 wide: all three still, a narrower column.
        let p = arrange(Page::Tools, 1920.0 - SIDEBAR_W - 2.0 * GUTTER);
        assert!(p.nav.is_some() && p.panel.is_some() && p.column.1 >= COLUMN_MIN);
        // 1500: the panel without the sections. 1280: the options alone.
        let p = arrange(Page::Controls, 1500.0 - SIDEBAR_W - 2.0 * GUTTER);
        assert!(p.nav.is_none() && p.panel.is_some() && p.column.0 == 0.0);
        let p = arrange(Page::Controls, 1280.0 - SIDEBAR_W - 2.0 * GUTTER);
        assert_eq!((p.nav, p.panel), (None, None));
        // A page that is not options keeps its one column.
        let p = arrange(Page::About, 2264.0);
        assert_eq!((p.nav, p.panel, p.column.1), (None, None, COLUMN));
        // Never wider than the room it has.
        for room in (320..2600).step_by(7) {
            for page in [Page::Graphics, Page::About] {
                let p = arrange(page, room as f32);
                let end = p.panel.map_or(p.column.0 + p.column.1, |x| x + PANEL_W);
                assert!(end <= room as f32 + 0.5 && p.column.0 >= 0.0, "{room}: {p:?}");
            }
        }
    }

    /// Mods: its list and, beside it, the picked mod's detail in a wider
    /// panel; no sections. With too little room the list stands alone and
    /// the detail opens under the picked row.
    #[test]
    fn mods_get_a_list_and_a_wider_detail_panel_without_sections() {
        let room = |w: f32| w - SIDEBAR_W - 2.0 * GUTTER;
        for w in [1280.0, 1440.0, 1920.0, 2560.0, 3840.0] {
            let p = arrange(Page::Mods, room(w));
            assert_eq!(p.nav, None, "{w}");
            let x = p.panel.expect("the detail beside the list");
            assert!(p.panel_w >= DETAIL_MIN && p.panel_w <= DETAIL_W, "{w}: {p:?}");
            assert!(p.column.1 >= p.panel_w, "the list is the wider part: {w}: {p:?}");
            if w >= 1920.0 {
                assert_eq!(p.panel_w, DETAIL_W);
            }
            assert!(p.column.1 >= LIST_MIN && p.column.1 <= LIST_MAX, "{w}: {p:?}");
            assert!(p.column.0 + p.column.1 + GAP <= x + 0.1, "{w}: {p:?}");
            let right = room(w) - (x + p.panel_w);
            assert!(right >= -0.5 && (right - p.column.0).abs() < 0.5, "centred: {w}: {p:?}");
        }
        for w in [800.0, 960.0, 1100.0] {
            let p = arrange(Page::Mods, room(w));
            assert_eq!((p.nav, p.panel), (None, None), "{w}");
        }
        for r in (320..4000).step_by(11) {
            let p = arrange(Page::Mods, r as f32);
            let end = p.panel.map_or(p.column.0 + p.column.1, |x| x + p.panel_w);
            assert!(end <= r as f32 + 0.5 && p.column.0 >= 0.0 && p.column.1 > 0.0, "{r}: {p:?}");
            if p.panel.is_some() {
                assert!(p.column.1 >= p.panel_w && p.column.1 >= LIST_MIN, "{r}: {p:?}");
            }
        }
        // The pages of options keep their panel, and Mods asks for no option.
        assert_eq!(arrange(Page::Tools, room(1920.0)).panel_w, PANEL_W);
        assert!(has_detail(Page::Mods) && !has(Page::Mods) && !has_detail(Page::Tools));
    }

    /// Runs: one wider column for its dashboard (its list and the picked
    /// run side by side), centred; no sections, no panel.
    #[test]
    fn runs_get_one_wider_column_for_its_dashboard() {
        let room = |w: f32| w - SIDEBAR_W - 2.0 * GUTTER;
        for w in [960.0, 1280.0, 1440.0, 1920.0, 2560.0, 3840.0] {
            let p = arrange(Page::Runs, room(w));
            assert_eq!((p.nav, p.panel), (None, None), "{w}");
            assert!(p.column.1 <= DASHBOARD_W && p.column.1 <= room(w), "{w}: {p:?}");
            assert!((p.column.0 * 2.0 + p.column.1 - room(w)).abs() < 0.5, "centred: {w}: {p:?}");
        }
        assert_eq!(arrange(Page::Runs, room(2560.0)).column.1, DASHBOARD_W);
        assert!(arrange(Page::Runs, room(1920.0)).column.1 > COLUMN);
        // Every other page without a panel keeps the reading column.
        assert_eq!(arrange(Page::About, room(2560.0)).column.1, COLUMN);
    }

    #[test]
    fn the_section_in_view_is_marked() {
        let tops = [-300.0, 40.0, 420.0];
        assert_eq!(in_view(&tops, 60.0, false), 1);
        assert_eq!(in_view(&tops, 20.0, false), 0);
        assert_eq!(in_view(&[200.0, 500.0], 60.0, false), 0, "none has reached the line");
        assert_eq!(in_view(&tops, 60.0, true), 2, "the page's foot");
        assert_eq!(in_view(&[], 60.0, true), 0);
    }

    #[test]
    fn the_panel_tells_the_whole_line_of_the_option_under_the_pointer() {
        let ctx = Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        testing::install(&ctx);
        let long = "A line far too long for its row, which the panel gives whole. ".repeat(3);
        let draw = |ui: &mut Ui| {
            begin(ui.ctx(), Page::Graphics, true);
            let row = |y: f32| Rect::from_min_size(pos2(10.0, y), vec2(500.0, 40.0));
            option(ui, "Window", "Short.", row(10.0));
            option(ui, "Something new", &long, row(60.0));
            panel(ui, Rect::from_min_size(pos2(560.0, 10.0), vec2(PANEL_W, 700.0)), None);
        };
        let clock = std::cell::Cell::new(0.0);
        let after = |pointer: Option<egui::Pos2>| {
            let mut last = testing::Painted::default();
            for i in 0..4 {
                clock.set(clock.get() + 1.0);
                let mut input = egui::RawInput { time: Some(clock.get()), ..Default::default() };
                if let (Some(at), 0) = (pointer, i) {
                    input.events.push(egui::Event::PointerMoved(at));
                }
                last = testing::frame(&ctx, input, &mut { draw });
            }
            last
        };
        // At rest: the page's first option, with its sign for this PC.
        let rest = after(None);
        assert!(rest.says("Window") && rest.says("For this PC:"), "{:?}", rest.words);
        // The pointer on the second: it, whole.
        let on = after(Some(pos2(100.0, 80.0)));
        assert!(on.words.iter().any(|w| w.trim() == long.trim()), "{:?}", on.words);
        assert!(!on.words.iter().any(|w| w == "Window"));
        // And still after the pointer has gone.
        let gone = after(Some(pos2(700.0, 790.0)));
        assert!(gone.words.iter().any(|w| w.trim() == long.trim()));
    }
}
