//! Glass's versions of the shared helpers in `ui::widgets`, with the same
//! signatures: `ui::widgets` hands each call here when the window is in
//! Glass, so every page gets them without a branch of its own. Every
//! control answers the pointer through `touch` (lift, rim, press) and moves
//! on the one spring.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Id, Label, Layout, Margin, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, emath::TSTransform, pos2, text::LayoutJob,
    vec2,
};

use super::super::anim;
use super::super::theme::{self, Tween};
use super::super::widgets::{self as classic, Icon, Launch, NoticeTone};
use super::depth::{self, Tilt};
use super::tokens::*;
use super::touch::{self, Touch};
use crate::config::{self, Choice};
use crate::motion;

/// A value on the spring toward `target` (`classic::glide_with`).
fn spring_to(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    classic::glide_with(ctx, id, target, secs, motion::spring)
}

/// `rect` as drawn for `t`: lifted by its level and scaled by its press.
fn pressed(rect: Rect, t: &Touch) -> Rect {
    theme::scaled(rect, t.scale)
}

// ------------------------------------------------------------- feedback ---

/// The Tide ring round a control with the keyboard's focus: it grows out
/// to the control's radius plus 3 as the focus arrives.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    let t = spring_to(
        ui.ctx(),
        response.id.with("g-focus-ring"),
        if response.has_focus() { 1.0 } else { 0.0 },
        HOVER,
    );
    if t > 0.01 {
        let out = R_FOCUS_OUT * t;
        ui.painter().rect_stroke(
            rect.expand(out),
            corner(radius + out),
            Stroke::new(2.0, fade(TIDE, t)),
            StrokeKind::Outside,
        );
    }
}

/// The ring round the text field being typed in, which egui draws itself:
/// found by the keyboard's focus once a frame, and grown in the same way.
pub fn text_focus(ctx: &egui::Context) {
    let focused = ctx.memory(|m| m.focused());
    let id = Id::unique("g-text-focus");
    let target = focused.filter(|_| ctx.egui_wants_keyboard_input());
    let rect = target.and_then(|f| ctx.read_response(f)).map(|r| r.rect);
    let t = spring_to(ctx, id, if rect.is_some() { 1.0 } else { 0.0 }, HOVER);
    if let Some(r) = rect {
        ctx.data_mut(|d| d.insert_temp(id.with("rect"), r));
    }
    let Some(r) = ctx.data(|d| d.get_temp::<Rect>(id.with("rect"))) else { return };
    if t > 0.01 {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
        let out = R_FOCUS_OUT * t;
        p.rect_stroke(r.expand(out), corner(R_CONTROL + out), Stroke::new(2.0, fade(TIDE, t * 0.9)), StrokeKind::Outside);
    }
}

// ----------------------------------------------------------------- type ---

/// A label that was spaced capitals in Classic: sentence case in the text
/// face, a little larger, no tracking.
pub fn label_job(text: &str, font: FontId, colour: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        &super::sentence(text),
        0.0,
        egui::TextFormat {
            font_id: strong(super::label_size(font.size)),
            color: colour,
            ..Default::default()
        },
    );
    job
}

// ------------------------------------------------------------- controls ---

/// An iOS switch: Signal green when on, a white thumb that slides on the
/// spring, grows 2 px under the pointer and stretches while pressed.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(51.0, 31.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let ctx = ui.ctx().clone();
    let knob = spring_to(&ctx, response.id.with("g-knob"), if *on { 1.0 } else { 0.0 }, STATE);
    let lit = spring_to(&ctx, response.id.with("g-lit"), if *on { 1.0 } else { 0.0 }, STATE);
    let t = touch::touch(ui, &response, true, 1.0);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let track = mix(white(16 + (6.0 * t.light()) as u8), SIGNAL, lit);
        p.rect_filled(rect, corner(pill(rect.height())), track);
        depth::surface(p, rect, pill(rect.height()), 0.0, Color32::TRANSPARENT, Tilt::NONE);
        let d = 27.0 + 2.0 * t.hover * (1.0 - t.press);
        let stretch = if anim::reduced(&ctx) { 0.0 } else { 6.0 * t.press };
        let inset = (rect.height() - d) / 2.0;
        let travel = rect.width() - 2.0 * inset - d - stretch;
        let x = rect.left() + inset + travel * knob;
        let thumb = Rect::from_min_size(pos2(x, rect.center().y - d / 2.0), vec2(d + stretch, d));
        let e = elevation(1.4 + 0.6 * t.hover);
        let mut shapes = Vec::with_capacity(4);
        depth::shadow(&mut shapes, thumb, pill(d), &e, egui::Vec2::ZERO);
        p.add(Shape::Vec(shapes));
        p.rect_filled(thumb, corner(pill(d)), Color32::WHITE);
    }
    focus_ring(ui, &response, rect, pill(rect.height()));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An iOS segmented control: a glass track, a lighter thumb that slides to
/// the pick on the spring, a tint on the segment under the pointer.
pub fn segmented(ui: &mut Ui, id: &str, value: &mut String, options: &[(&str, &str, Option<Icon>)]) -> Response {
    let font = strong(13.5);
    let pad = 16.0;
    let mut total = 4.0;
    let mut widths = [0.0f32; 16];
    for (i, (_, words, _)) in options.iter().enumerate().take(16) {
        let w = ui.painter().layout_no_wrap((*words).to_owned(), font.clone(), TEXT).size().x + pad * 2.0;
        widths[i] = w;
        total += w;
    }
    let (rect, mut response) = ui.allocate_exact_size(vec2(total, 32.0), Sense::hover());
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(rect, corner(9.0), white(8));
    let base = Id::unique(("g-segmented", id));
    let slot = |i: usize| {
        let x = rect.left() + 2.0 + widths[..i].iter().sum::<f32>();
        Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(widths[i], rect.height() - 4.0))
    };
    let picked = options.iter().position(|o| o.0 == value.as_str());
    if let Some(i) = picked {
        let s = slot(i);
        let l = spring_to(&ctx, base.with("l"), s.left(), STATE);
        let r = spring_to(&ctx, base.with("r"), s.right(), STATE);
        let thumb = Rect::from_x_y_ranges(l..=r, s.y_range());
        depth::surface(&p, thumb, 7.0, 1.0, Color32::from_rgb(0x4A, 0x45, 0x63), Tilt::NONE);
    }
    for (i, (v, words, _)) in options.iter().enumerate().take(16) {
        let s = slot(i);
        let r = ui.interact(s, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = picked == Some(i);
        if r.clicked() && !on {
            *value = (*v).to_owned();
            response.mark_changed();
        }
        let t = touch::touch(ui, &r, !on, 0.0);
        if t.hover > 0.01 && !on {
            p.rect_filled(theme::scaled(s, t.scale), corner(7.0), white((6.0 * t.hover) as u8));
        }
        let colour = if on { TEXT } else { mix(TEXT_2, TEXT, t.hover) };
        p.text(s.center(), Align2::CENTER_CENTER, *words, font.clone(), colour);
        focus_ring(ui, &r, s, 7.0);
    }
    response
}

/// A drop-down's chevron, turning over as the list opens (on the spring).
pub fn chevron_icon(id: Id) -> impl FnOnce(&Ui, Rect, &egui::style::WidgetVisuals, bool) + 'static {
    move |ui, rect, visuals, open| {
        let t = spring_to(ui.ctx(), id.with("g-chevron"), if open { 1.0 } else { 0.0 }, STATE);
        let c = rect.center();
        let w = rect.width().min(9.0) / 2.0;
        let a = t * std::f32::consts::PI;
        let (sin, cos) = a.sin_cos();
        let rot = |v: egui::Vec2| c + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
        ui.painter().line(
            vec![rot(vec2(-w, -w * 0.5)), rot(vec2(0.0, w * 0.5)), rot(vec2(w, -w * 0.5))],
            Stroke::new(1.6, mix(visuals.fg_stroke.color, TIDE, t)),
        );
    }
}

/// A drop-down: a glass field whose list opens as a floating glass menu,
/// scaling in from the field on the spring.
pub fn combo(ui: &mut Ui, id: &str, value: &mut String, choices: &[Choice], width: f32) -> Response {
    let before = value.clone();
    let open = Id::unique(("g-combo-open", id));
    let mut layer = None;
    let inner = egui::ComboBox::from_id_salt(id)
        .width(width)
        .height(360.0)
        .selected_text(RichText::new(config::label(choices, value)).color(TEXT))
        .icon(chevron_icon(open))
        .show_ui(ui, |ui| {
            layer = Some(ui.layer_id());
            for (v, words) in choices {
                ui.selectable_value(value, (*v).to_owned(), *words);
            }
        });
    let mut r = inner.response;
    let ctx = ui.ctx().clone();
    let t = spring_to(&ctx, open.with("t"), if inner.inner.is_some() { 1.0 } else { 0.0 }, STATE);
    if inner.inner.is_none() {
        // Closed: the next opening starts from the field again.
        ctx.data_mut(|d| d.remove::<Tween>(open.with("t")));
    } else if let Some(layer) = layer
        && t < 1.0
        && !anim::reduced(&ctx)
    {
        let anchor = r.rect.center_bottom();
        let s = motion::lerp(0.92, 1.0, t);
        let to = TSTransform::from_translation(anchor.to_vec2())
            * TSTransform::from_scaling(s)
            * TSTransform::from_translation(-anchor.to_vec2());
        ctx.transform_layer_shapes(layer, to);
    }
    if *value != before {
        r.mark_changed();
    }
    // Under the pointer the field's rim brightens and a soft light comes up
    // inside it, as every other control's does.
    let t = touch::touch(ui, &r, true, 1.0);
    if t.hover > 0.01 {
        let p = ui.painter();
        p.rect_filled(r.rect, corner(R_CONTROL), white((4.0 * t.light()) as u8));
        p.rect_stroke(r.rect, corner(R_CONTROL), Stroke::new(1.0, white((14.0 * t.hover) as u8)), StrokeKind::Inside);
    }
    focus_ring(ui, &r, r.rect, R_CONTROL);
    r
}

/// A line with a chevron that opens what is under it: the chevron turns
/// and nudges 2 px under the pointer. Whether it is open.
pub fn disclosure(ui: &mut Ui, id: Id, text: &str) -> bool {
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), strong(14.0), TEXT_2);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 28.0), Sense::click());
    if response.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    let turn = spring_to(ui.ctx(), id.with("g-turn"), if open { 1.0 } else { 0.0 }, STATE);
    let t = touch::touch(ui, &response, true, 0.0);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if t.hover > 0.01 {
            p.rect_filled(rect.expand2(vec2(6.0, 0.0)), corner(R_CONTROL), white((5.0 * t.hover) as u8));
        }
        let ink = mix(TEXT_2, TEXT, t.hover);
        let a = turn * std::f32::consts::FRAC_PI_2;
        let (sin, cos) = a.sin_cos();
        let nudge = if anim::reduced(ui.ctx()) { 0.0 } else { 2.0 * t.hover };
        let c = pos2(rect.left() + 6.0 + nudge, rect.center().y);
        let points = [vec2(-2.5, -4.5), vec2(2.5, 0.0), vec2(-2.5, 4.5)]
            .map(|v| c + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos));
        p.line(points.to_vec(), Stroke::new(1.6, mix(ink, TIDE, turn)));
        p.galley_with_override_text_color(pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    focus_ring(ui, &response, rect, R_CONTROL);
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    open
}

// ----------------------------------------------------------------- rows ---

/// A row of a grouped list that answers the pointer: a soft highlight
/// comes up behind it, reaching the group's edges.
pub fn hover_row<R>(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    let wash = ui.painter().add(Shape::Noop);
    let inner = ui.scope(add);
    let rect = inner.response.rect.expand2(vec2(GROUP_PAD - 6.0, 6.0));
    let over = ui.rect_contains_pointer(rect) && ui.is_enabled();
    let t = spring_to(ui.ctx(), ui.make_persistent_id(("g-row", salt)), if over { 1.0 } else { 0.0 }, HOVER);
    if t > 0.01 {
        ui.painter().set(wash, Shape::rect_filled(rect, corner(R_CONTROL), white((5.0 * t).round() as u8)));
    }
    inner.inner
}

/// A setting in a grouped list: its title and a one-line footnote on the
/// left, its control on the right.
pub fn setting(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let guidance = super::super::guideui::find(ui.ctx(), title);
    let solid = guidance.as_ref().map_or(1.0, |g| super::super::guideui::dim(ui.ctx(), g));
    hover_row(ui, title, |ui| {
        anim::entering(ui, |ui, _| {
            if solid < 1.0 {
                ui.multiply_opacity(solid);
            }
            let width = ui.available_width();
            let control_w = (width * 0.38).clamp(150.0, 300.0);
            ui.horizontal(|ui| {
                ui.set_min_height(ROW_MIN_H - 12.0);
                ui.allocate_ui_with_layout(vec2(width - control_w - 24.0, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    match &guidance {
                        Some(g) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(10.0, 2.0);
                                ui.label(RichText::new(title).font(body(BODY)).color(TEXT));
                                super::super::guideui::chip(ui, g);
                            });
                        }
                        None => {
                            ui.add(Label::new(RichText::new(title).font(body(BODY)).color(TEXT)).wrap());
                        }
                    }
                    if !about.is_empty() {
                        ui.add(Label::new(RichText::new(about).font(body(FOOTNOTE)).color(TEXT_2)).wrap());
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), control);
            });
        })
    });
    if let Some(g) = &guidance {
        super::super::guideui::panel(ui, g);
    }
}

/// A hairline between rows, inset from the left and running to the
/// group's right edge.
pub fn divider(ui: &mut Ui) {
    ui.add_space(5.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let t = anim::enter(ui.ctx());
    theme::rule(ui.painter(), rect.left(), rect.right() + GROUP_PAD, rect.top(), t, SEPARATOR);
    ui.add_space(5.0);
}

/// A section: its name in sentence case in secondary text, what
/// `trailing` puts beside it, and `add` in a grouped inset list.
pub fn card_with(ui: &mut Ui, title: &str, trailing: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui)) {
    anim::entering(ui, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(super::sentence(title)).font(strong(FOOTNOTE + 0.5)).color(TEXT_2)).wrap());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                trailing(ui);
            });
        });
        ui.add_space(2.0);
        group(ui, add);
    });
    ui.add_space(RHYTHM + 4.0);
}

/// A grouped inset list round what `add` puts in: glass at level 1, the
/// list's radius, its inner margin.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new()
        .inner_margin(Margin::symmetric(GROUP_PAD as i8, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            add(ui)
        });
    let rect = inner.response.rect;
    let mut shapes = Vec::with_capacity(5);
    depth::surface_shapes(&mut shapes, rect, R_GROUP, 1.0, GLASS, Tilt::NONE);
    ui.painter().set(bg, Shape::Vec(shapes));
    inner.inner
}

// --------------------------------------------------------- small things ---

/// A tag: a pill of glass, with a dot in `colour` when it is a status; it
/// brightens under the pointer.
pub fn chip(ui: &mut Ui, text: &str, colour: Color32, status: bool) -> Response {
    let ink = if status { TEXT } else { TEXT_2 };
    let galley = ui.painter().layout_no_wrap(super::sentence(text).into_owned(), strong(CAPTION), ink);
    let dot = if status { 14.0 } else { 0.0 };
    let size = vec2(galley.size().x + 20.0 + dot, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let t = spring_to(ui.ctx(), response.id.with("g-chip"), if response.hovered() { 1.0 } else { 0.0 }, HOVER);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner(pill(rect.height())), white((8.0 + 6.0 * t) as u8));
        p.rect_stroke(rect, corner(pill(rect.height())), Stroke::new(1.0, white((8.0 + 8.0 * t) as u8)), StrokeKind::Inside);
        if status {
            let c = pos2(rect.left() + 12.0, rect.center().y);
            p.circle_filled(c, 3.5 + 0.5 * t, theme::lerp_colour(super::tokens::recolour(colour), Color32::WHITE, 0.15 * t));
        }
        p.galley(pos2(rect.left() + 10.0 + dot, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    response
}

/// A key on a keyboard.
pub fn keycap(ui: &mut Ui, key: &str) {
    let galley = ui.painter().layout_no_wrap(key.to_owned(), strong(CAPTION), TEXT);
    let w = (galley.size().x + 14.0).max(26.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let p = ui.painter();
    depth::surface(p, rect, 6.0, 1.0, white(10), Tilt::NONE);
    p.galley(rect.center() - galley.size() / 2.0, galley, TEXT);
}

/// A note set apart: a rounded wash of its colour with the text.
pub fn callout(ui: &mut Ui, colour: Color32, text: &str) {
    let id = ui.scope_id().with(("g-callout", text));
    let t = anim::reveal(ui.ctx(), id, motion::MOVE);
    let tint = super::tokens::recolour(colour);
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        let frame = egui::Frame::new()
            .fill(fade(tint, 0.10))
            .stroke(Stroke::new(1.0, fade(tint, 0.22)))
            .corner_radius(corner(R_CONTROL))
            .inner_margin(Margin { left: 30, right: 14, top: 10, bottom: 10 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(text).font(body(FOOTNOTE + 0.5)).color(TEXT)).wrap());
            });
        let r = frame.response.rect;
        ui.painter().circle_filled(pos2(r.left() + 15.0, r.top() + 19.0), 4.0, tint);
    });
    ui.add_space(4.0);
}

// ---------------------------------------------------------------- tiles ---

/// How a tile leans toward the pointer: its tilt this frame, eased on the
/// spring as the pointer comes and goes (none with motion reduced), and
/// where the light is.
pub fn tilt(ui: &Ui, response: &Response, rect: Rect) -> (Tilt, Pos2) {
    let ctx = ui.ctx();
    if anim::reduced(ctx) {
        return (Tilt::NONE, rect.center());
    }
    let over = response.hovered();
    let pointer = ctx.pointer_hover_pos().filter(|_| over);
    let lean = depth::lean(rect, pointer);
    let id = response.id;
    let amount = spring_to(ctx, id.with("g-tilt"), if over { 1.0 } else { 0.0 }, HOVER);
    let x = spring_to(ctx, id.with("g-lean-x"), lean.x, HOVER);
    let y = spring_to(ctx, id.with("g-lean-y"), lean.y, HOVER);
    let at = pos2(
        rect.center().x + x * rect.width() / 2.0,
        rect.center().y + y * rect.height() / 2.0,
    );
    (Tilt::new(vec2(x, y), amount), at)
}

/// A figure on a glass tile that tilts toward the pointer: its caption in
/// secondary text over the figure in tabular digits.
pub fn stat(ui: &mut Ui, width: f32, value: &str, caption: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 84.0), Sense::hover());
    let shown = anim::figure(ui.ctx(), response.id.with("figure"), value);
    let (tilt, at) = tilt(ui, &response, rect);
    let lift = spring_to(ui.ctx(), response.id.with("g-lift"), if response.hovered() { 1.0 } else { 0.0 }, HOVER);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    depth::surface(p, rect, R_GROUP, 1.0 + lift, mix(GLASS, GLASS_HI, lift), tilt);
    depth::shine(p, rect, R_GROUP, at, tilt);
    let o = rect.min + tilt.content;
    let clip = p.with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut job = label_job(caption, strong(FOOTNOTE), TEXT_2);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 28.0);
    let g = clip.layout_job(job);
    clip.galley(o + vec2(16.0, 14.0), g, TEXT_2);
    let (number, unit) = classic::split_unit(&shown);
    classic::paint_reading(&clip, o + vec2(15.0, 36.0), number, unit, 28.0, TEXT);
}

// --------------------------------------------------------------- notice ---

/// A notice across the page: a glass panel with a dot in its tone, its tag
/// and title, and what `add` puts under them; it unfolds to its height the
/// first time it shows.
pub fn notice_with(ui: &mut Ui, id: &str, tone: NoticeTone, tag: &str, title: &str, add: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("notice", id));
    let now = anim::now(&ctx);
    let fresh = anim::shown_since(&ctx, id) >= now;
    let (height_id, grow_id) = (id.with("g-height"), id.with("g-grow"));
    if fresh {
        ctx.data_mut(|d| {
            d.remove::<f32>(height_id);
            d.remove::<Tween>(grow_id);
        });
    }
    let measured: f32 = ctx.data(|d| d.get_temp(height_id)).unwrap_or(0.0);
    let shown_h = spring_to(&ctx, grow_id, measured, STATE);
    let fade_in = if measured > 0.0 { (shown_h / measured).clamp(0.0, 1.0) } else { 0.0 };
    let width = ui.available_width();
    // Room for the shadow under it.
    let (outer, _) = ui.allocate_exact_size(vec2(width, shown_h.max(0.0)), Sense::hover());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(outer.min, vec2(width, 4000.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(outer.expand2(vec2(40.0, 30.0)).intersect(ui.clip_rect()));
    child.multiply_opacity(fade_in);
    let colour = super::tokens::recolour(tone.colour());
    let bg = child.painter().add(Shape::Noop);
    let frame = egui::Frame::new()
        .inner_margin(Margin { left: 20, right: 18, top: 14, bottom: 16 })
        .show(&mut child, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, colour);
                if !tag.is_empty() {
                    ui.label(RichText::new(super::sentence(tag)).font(strong(FOOTNOTE)).color(colour));
                    ui.add_space(2.0);
                }
                ui.add(Label::new(RichText::new(title).font(strong(HEADLINE - 1.0)).color(TEXT)).wrap());
            });
            ui.add_space(2.0);
            add(ui);
        });
    let rect = frame.response.rect;
    let mut shapes = Vec::with_capacity(6);
    depth::surface_shapes(&mut shapes, rect, R_GROUP, 1.0, GLASS_HI, Tilt::NONE);
    // A wash of its tone along the top.
    shapes.push(Shape::rect_filled(rect, corner(R_GROUP), fade(colour, 0.05)));
    child.painter().set(bg, Shape::Vec(shapes));
    let height = rect.height();
    if (height - measured).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(height_id, height));
        ctx.request_repaint();
    }
    if shown_h > 0.5 {
        ui.add_space(RHYTHM - 4.0);
    }
}

// -------------------------------------------------------------- buttons ---

/// A button. Plain ones are glass that lifts a level and brightens its rim
/// under the pointer; `primary` ones are Sodium. A press sinks it below
/// rest at 0.97.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    primary: bool,
    enabled: bool,
    copies: bool,
    min_w: f32,
) -> Response {
    let font = strong(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), TEXT);
    let done = copies.then(|| ui.painter().layout_no_wrap("Copied".to_owned(), font.clone(), TEXT));
    let opens = matches!(icon, Some(Icon::Folder | Icon::Log));
    let words = done.as_ref().map_or(galley.size().x, |d| galley.size().x.max(d.size().x + 16.0));
    let w = (words + 32.0 + if opens { 14.0 } else { 0.0 }).max(min_w);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(w, 32.0), sense);
    let t = touch::touch(ui, &response, enabled, 1.0);
    let turned = if copies { classic::copied(ui, &response) } else { 0.0 };
    if ui.is_rect_visible(rect) {
        let r = pressed(rect, &t);
        let p = ui.painter();
        let light = t.light();
        let (fill, fg) = match (enabled, primary) {
            (false, _) => (white(4), TEXT_3),
            (true, true) => (mix(SODIUM, SODIUM_HI, light), SODIUM_INK),
            (true, false) => (white((9.0 + 6.0 * light) as u8), TEXT),
        };
        depth::surface(p, r, R_CONTROL, t.level, fill, Tilt::NONE);
        if enabled && light > 0.0 {
            // The rim brightens.
            p.rect_stroke(r, corner(R_CONTROL), Stroke::new(1.0, white((10.0 * light) as u8)), StrokeKind::Inside);
        }
        let text_pos = pos2(
            r.center().x - galley.size().x / 2.0 - if opens { 7.0 } else { 0.0 },
            r.center().y - galley.size().y / 2.0,
        );
        if turned < 1.0 {
            p.galley_with_override_text_color(text_pos - vec2(0.0, 7.0 * turned), galley.clone(), fade(fg, 1.0 - turned));
        }
        if let (Some(done), true) = (&done, turned > 0.0) {
            let lift = 7.0 * (1.0 - turned);
            let width = done.size().x + 16.0;
            let left = r.center().x - width / 2.0;
            let c = pos2(left + 5.0, r.center().y + lift);
            let ink = if primary { SODIUM_INK } else { SIGNAL };
            let tick = Stroke::new(1.8, fade(ink, turned));
            p.line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.2, 3.0), c + vec2(4.5, -3.5)], tick);
            p.galley_with_override_text_color(pos2(left + 16.0, r.center().y - done.size().y / 2.0 + lift), done.clone(), fade(ink, turned));
        }
        if opens {
            let nudge = if anim::reduced(ui.ctx()) { 0.0 } else { 1.5 * light };
            let c = pos2(r.right() - 15.0 + nudge, r.center().y - nudge);
            let s = Stroke::new(1.4, fade(fg, 0.8));
            p.line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], s);
            p.line(vec![c + vec2(-1.0, -3.0), c + vec2(3.0, -3.0), c + vec2(3.0, 1.0)], s);
        }
    }
    focus_ring(ui, &response, rect, R_CONTROL);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// The one button that deletes: Alert-tinted glass that lifts and
/// warms under the pointer.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let font = strong(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ALERT);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 32.0), Sense::click());
    let t = touch::touch(ui, &response, true, 1.0);
    if ui.is_rect_visible(rect) {
        let r = pressed(rect, &t);
        let p = ui.painter();
        depth::surface(p, r, R_CONTROL, t.level, fade(ALERT, 0.12 + 0.14 * t.light()), Tilt::NONE);
        p.galley_with_override_text_color(r.center() - galley.size() / 2.0, galley, mix(ALERT, TEXT, 0.3 * t.light()));
    }
    focus_ring(ui, &response, rect, R_CONTROL);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A link: Tide, its underline drawing in from the left under the pointer.
pub fn link(ui: &mut Ui, text: RichText, url: &str) -> Response {
    let label = Label::new(text.color(TIDE)).sense(Sense::click());
    let response = ui.add(label).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(url);
    let t = spring_to(ui.ctx(), response.id.with("g-link"), if response.hovered() { 1.0 } else { 0.0 }, HOVER);
    if t > 0.01 {
        let r = response.rect;
        let x = r.left() + r.width() * t;
        ui.painter().line_segment([pos2(r.left(), r.bottom()), pos2(x, r.bottom())], Stroke::new(1.2, TIDE));
    }
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    focus_ring(ui, &response, response.rect.expand(2.0), 4.0);
    response
}

// ---------------------------------------------------------- Play button ---

#[derive(Clone, Copy)]
struct Morph {
    now: Launch,
    was: Launch,
    since: f64,
}

/// The Play button in Glass: a Sodium pill with depth when there is a game
/// to start, glass while it starts (a light crossing it), runs (a beating
/// Signal dot and the time; Stop in Alert under the pointer) or cannot.
/// A new state's word slides up into place on the spring.
pub fn launch_button(ui: &mut Ui, state: Launch, elapsed: Option<u64>) -> Response {
    let live = matches!(state, Launch::Ready | Launch::Running | Launch::Stopped);
    let lit_now = matches!(state, Launch::Ready | Launch::Stopped);
    let sense = if live { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(208.0, 48.0), sense);
    let ctx = ui.ctx().clone();
    let id = Id::unique("g-launch-button");
    let now = anim::now(&ctx);
    let m = ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_insert_with(id, || Morph { now: state, was: state, since: f64::NEG_INFINITY });
        if m.now != state {
            m.was = m.now;
            m.now = state;
            m.since = now;
        }
        *m
    });
    let raw = motion::progress((now - m.since) as f32, anim::secs(&ctx, STATE));
    if raw < 1.0 {
        ctx.request_repaint();
    }
    let swap = motion::spring(raw);
    let lit = spring_to(&ctx, id.with("lit"), if lit_now { 1.0 } else { 0.0 }, STATE);
    let t = touch::touch(ui, &response, live, 2.0);
    let r = pressed(rect, &t);
    let p = ui.painter();
    let light = t.light();
    let stop = if state == Launch::Running { t.hover } else { 0.0 };
    let glass = mix(white(10 + (5.0 * light) as u8), fade(ALERT, 0.28), stop);
    let fill = mix(glass, mix(SODIUM, SODIUM_HI, light), lit);
    depth::surface(p, r, 12.0, if live { t.level } else { 0.5 }, fill, Tilt::NONE);
    if lit > 0.0 {
        // A warm glow under the lit button.
        p.add(egui::epaint::RectShape::filled(r.translate(vec2(0.0, 6.0)).shrink(10.0), corner(12.0), fade(SODIUM, 0.20 * lit * (0.6 + 0.4 * light))).with_blur_width(24.0));
    }
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let ink = |s: Launch| match s {
        Launch::NotReady => TEXT_3,
        Launch::Ready | Launch::Stopped => mix(TEXT, SODIUM_INK, lit),
        _ => TEXT,
    };
    let beat = motion::beat(elapsed.unwrap_or(0), anim::reduced(&ctx) || elapsed.is_none());
    let font = strong(HEADLINE);
    let words = |s: Launch| match s {
        Launch::NotReady | Launch::Ready => "Play",
        Launch::Launching => "Starting",
        Launch::Running => "Running",
        Launch::Stopped => "Play again",
    };
    let label = |s: Launch, dy: f32, alpha: f32| {
        if alpha <= 0.0 {
            return;
        }
        let c = r.center() + vec2(0.0, dy);
        if s == Launch::Running {
            let run = alpha * (1.0 - stop);
            let a = clip.text(c - vec2(0.0, 9.0 * stop), Align2::CENTER_CENTER, "Running", font.clone(), fade(TEXT, run));
            let b = clip.text(c + vec2(0.0, 9.0 * (1.0 - stop)), Align2::CENTER_CENTER, "Stop", font.clone(), fade(TEXT, alpha * stop));
            let x = motion::lerp(a.left(), b.left(), stop) - 12.0;
            clip.circle_filled(pos2(x, c.y), 4.0, fade(mix(fade(SIGNAL, beat), ALERT, stop), alpha));
            if let Some(secs) = elapsed {
                classic::paint_figure(&clip, pos2(r.right() - 14.0, c.y), Align2::RIGHT_CENTER, &classic::run_clock(secs), theme::display(11.5), fade(TEXT_2, alpha));
            }
            return;
        }
        let colour = fade(ink(s), alpha);
        clip.text(c, Align2::CENTER_CENTER, words(s), font.clone(), colour);
        if matches!(s, Launch::Ready | Launch::Stopped) {
            clip.text(pos2(r.right() - 14.0, c.y), Align2::RIGHT_CENTER, "F5", strong(CAPTION), fade(colour, 0.55));
        }
    };
    if swap < 1.0 && m.was != m.now {
        label(m.was, -12.0 * swap, 1.0 - swap);
    }
    label(m.now, 12.0 * (1.0 - swap), if m.was == m.now { 1.0 } else { swap });
    if state == Launch::Launching
        && let Some(phase) = anim::ambient_phase(&ctx, 1.2)
    {
        let mut shapes = Vec::with_capacity(1);
        let at = pos2(r.left() - 40.0 + phase * (r.width() + 80.0), r.center().y);
        depth::highlight(&mut shapes, r, 12.0, at, r.width() * 0.5, 0.12);
        clip.add(Shape::Vec(shapes));
    }
    focus_ring(ui, &response, rect, 12.0);
    match state {
        Launch::NotReady => response.on_hover_text("Pick the game folder first"),
        Launch::Ready | Launch::Stopped => response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Start the game  (F5 or Ctrl+Enter)"),
        Launch::Running => response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Stop the game (it closes without saving)"),
        Launch::Launching => response,
    }
}
