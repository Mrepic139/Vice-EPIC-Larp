//! The launcher's own widgets: painted icons, animated switches and
//! segmented pickers, setting rows, cards, chips, key caps and the Play
//! button.

use eframe::egui::{
    self, Align, Align2, Color32, Id, Label, Layout, Margin, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::theme::{self, *};
use crate::config::{self, Choice};

/// A value that glides to `target` over `secs`, kept in egui's memory under
/// `id` (the first call starts it at `target`).
pub fn glide(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let (value, moving) = ctx.data_mut(|d| {
        let t = d.get_temp_mut_or_insert_with(id, || {
            let mut t = Tween::new(target, secs);
            t.snap(target);
            t
        });
        t.set(target, now);
        (t.value(now), t.moving(now))
    });
    if moving {
        ctx.request_repaint();
    }
    value
}

/// The icons the launcher paints (no font in egui's defaults has them).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Display,
    Pad,
    Keyboard,
    Tools,
    Info,
    Check,
    Cross,
    Warn,
    Folder,
    Chip,
    Bolt,
    Clock,
    Disk,
    Spark,
    Shield,
    Log,
    Gauge,
    Globe,
    /// Bars of a chart, for figures side by side.
    Bars,
}

/// Paints `icon` centred on `c`, about `size` across.
pub fn paint_icon(p: &egui::Painter, icon: Icon, c: egui::Pos2, size: f32, colour: Color32) {
    let h = size / 2.0;
    let thin = Stroke::new((size / 9.0).max(1.4), colour);
    match icon {
        Icon::Play => {
            let pts = vec![
                pos2(c.x - h * 0.62, c.y - h * 0.92),
                pos2(c.x + h * 0.92, c.y),
                pos2(c.x - h * 0.62, c.y + h * 0.92),
            ];
            p.add(Shape::convex_polygon(pts, colour, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(c, vec2(size * 0.8, size * 0.8)),
                size * 0.14,
                colour,
            );
        }
        Icon::Display => {
            let screen = Rect::from_center_size(c - vec2(0.0, h * 0.2), vec2(size, size * 0.66));
            p.rect_stroke(screen, 2.5, thin, StrokeKind::Middle);
            p.line_segment([pos2(c.x, screen.max.y), pos2(c.x, c.y + h)], thin);
            p.line_segment(
                [pos2(c.x - h * 0.5, c.y + h), pos2(c.x + h * 0.5, c.y + h)],
                thin,
            );
        }
        Icon::Pad => {
            let body = Rect::from_center_size(c, vec2(size * 1.15, size * 0.72));
            p.rect_stroke(body, size * 0.32, thin, StrokeKind::Middle);
            let l = c - vec2(h * 0.55, 0.0);
            p.line_segment([l - vec2(h * 0.25, 0.0), l + vec2(h * 0.25, 0.0)], thin);
            p.line_segment([l - vec2(0.0, h * 0.25), l + vec2(0.0, h * 0.25)], thin);
            p.circle_filled(c + vec2(h * 0.45, -h * 0.12), size * 0.07, colour);
            p.circle_filled(c + vec2(h * 0.7, h * 0.14), size * 0.07, colour);
        }
        Icon::Keyboard => {
            let body = Rect::from_center_size(c, vec2(size * 1.15, size * 0.72));
            p.rect_stroke(body, size * 0.12, thin, StrokeKind::Middle);
            for row in 0..2 {
                for col in 0..4 {
                    let k = pos2(
                        body.min.x + size * (0.22 + col as f32 * 0.24),
                        body.min.y + size * (0.2 + row as f32 * 0.17),
                    );
                    p.rect_filled(
                        Rect::from_center_size(k, vec2(size * 0.1, size * 0.08)),
                        0.5,
                        colour,
                    );
                }
            }
            p.line_segment(
                [
                    pos2(c.x - h * 0.45, body.max.y - size * 0.16),
                    pos2(c.x + h * 0.45, body.max.y - size * 0.16),
                ],
                thin,
            );
        }
        Icon::Tools => {
            for (i, knob) in [0.35, -0.3, 0.1].iter().enumerate() {
                let y = c.y - h * 0.7 + i as f32 * h * 0.7;
                p.line_segment([pos2(c.x - h, y), pos2(c.x + h, y)], thin);
                p.circle_filled(pos2(c.x + knob * size, y), size * 0.13, colour);
            }
        }
        Icon::Info => {
            p.circle_stroke(c, h, thin);
            p.circle_filled(c - vec2(0.0, h * 0.42), size * 0.07, colour);
            p.line_segment([c - vec2(0.0, h * 0.12), c + vec2(0.0, h * 0.5)], thin);
        }
        Icon::Check => {
            let s = Stroke::new((size / 6.0).max(1.6), colour);
            p.line(
                vec![
                    pos2(c.x - h * 0.8, c.y),
                    pos2(c.x - h * 0.2, c.y + h * 0.6),
                    pos2(c.x + h * 0.85, c.y - h * 0.6),
                ],
                s,
            );
        }
        Icon::Cross => {
            let s = Stroke::new((size / 6.0).max(1.6), colour);
            p.line_segment([c - vec2(h * 0.7, h * 0.7), c + vec2(h * 0.7, h * 0.7)], s);
            p.line_segment(
                [c + vec2(-h * 0.7, h * 0.7), c + vec2(h * 0.7, -h * 0.7)],
                s,
            );
        }
        Icon::Warn => {
            let pts = vec![
                pos2(c.x, c.y - h),
                pos2(c.x + h, c.y + h * 0.8),
                pos2(c.x - h, c.y + h * 0.8),
            ];
            p.add(Shape::convex_polygon(pts, colour, Stroke::NONE));
            let dark = Color32::from_rgb(30, 24, 8);
            p.line_segment(
                [pos2(c.x, c.y - h * 0.35), pos2(c.x, c.y + h * 0.25)],
                Stroke::new((size / 8.0).max(1.4), dark),
            );
            p.circle_filled(pos2(c.x, c.y + h * 0.52), size * 0.06, dark);
        }
        Icon::Folder => {
            let body = Rect::from_min_max(
                pos2(c.x - h, c.y - h * 0.55),
                pos2(c.x + h, c.y + h * 0.75),
            );
            p.rect_stroke(body, 2.0, thin, StrokeKind::Middle);
            p.line(
                vec![
                    pos2(c.x - h, c.y - h * 0.55),
                    pos2(c.x - h, c.y - h * 0.8),
                    pos2(c.x - h * 0.2, c.y - h * 0.8),
                    pos2(c.x, c.y - h * 0.55),
                ],
                thin,
            );
        }
        Icon::Chip => {
            let body = Rect::from_center_size(c, vec2(size * 0.62, size * 0.62));
            p.rect_stroke(body, 2.0, thin, StrokeKind::Middle);
            p.rect_filled(body.shrink(size * 0.16), 1.0, colour);
            for i in 0..3 {
                let o = (i as f32 - 1.0) * size * 0.18;
                for (a, b) in [
                    (pos2(c.x + o, body.min.y), pos2(c.x + o, c.y - h)),
                    (pos2(c.x + o, body.max.y), pos2(c.x + o, c.y + h)),
                    (pos2(body.min.x, c.y + o), pos2(c.x - h, c.y + o)),
                    (pos2(body.max.x, c.y + o), pos2(c.x + h, c.y + o)),
                ] {
                    p.line_segment([a, b], thin);
                }
            }
        }
        Icon::Bolt => {
            let pts = [
                pos2(c.x + h * 0.15, c.y - h),
                pos2(c.x - h * 0.6, c.y + h * 0.12),
                pos2(c.x - h * 0.02, c.y + h * 0.12),
                pos2(c.x - h * 0.18, c.y + h),
                pos2(c.x + h * 0.6, c.y - h * 0.12),
                pos2(c.x + h * 0.02, c.y - h * 0.12),
            ];
            p.add(Shape::convex_polygon(
                vec![pts[0], pts[1], pts[2], pts[5]],
                colour,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pts[5], pts[2], pts[3], pts[4]],
                colour,
                Stroke::NONE,
            ));
        }
        Icon::Clock => {
            p.circle_stroke(c, h, thin);
            p.line_segment([c, c - vec2(0.0, h * 0.6)], thin);
            p.line_segment([c, c + vec2(h * 0.45, h * 0.2)], thin);
        }
        Icon::Disk => {
            let top = Rect::from_center_size(c - vec2(0.0, h * 0.62), vec2(size, h * 0.55));
            p.rect_stroke(
                Rect::from_center_size(c, vec2(size, size * 0.9)),
                size * 0.2,
                thin,
                StrokeKind::Middle,
            );
            p.line_segment(
                [
                    pos2(top.min.x, c.y - h * 0.15),
                    pos2(top.max.x, c.y - h * 0.15),
                ],
                thin,
            );
            p.line_segment(
                [
                    pos2(top.min.x, c.y + h * 0.3),
                    pos2(top.max.x, c.y + h * 0.3),
                ],
                thin,
            );
        }
        Icon::Spark => {
            let pts = |r: f32, k: f32| {
                let mut v = Vec::with_capacity(8);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
                    let rr = if i % 2 == 0 { r } else { r * k };
                    v.push(c + vec2(a.cos(), a.sin()) * rr);
                }
                v
            };
            let star = pts(h, 0.32);
            for i in 0..8 {
                p.add(Shape::convex_polygon(
                    vec![c, star[i], star[(i + 1) % 8]],
                    colour,
                    Stroke::NONE,
                ));
            }
        }
        Icon::Shield => {
            let pts = vec![
                pos2(c.x, c.y - h),
                pos2(c.x + h * 0.85, c.y - h * 0.6),
                pos2(c.x + h * 0.7, c.y + h * 0.3),
                pos2(c.x, c.y + h),
                pos2(c.x - h * 0.7, c.y + h * 0.3),
                pos2(c.x - h * 0.85, c.y - h * 0.6),
            ];
            p.add(Shape::closed_line(pts, thin));
            p.line(
                vec![
                    pos2(c.x - h * 0.35, c.y),
                    pos2(c.x - h * 0.05, c.y + h * 0.3),
                    pos2(c.x + h * 0.4, c.y - h * 0.25),
                ],
                thin,
            );
        }
        Icon::Log => {
            let page = Rect::from_center_size(c, vec2(size * 0.8, size));
            p.rect_stroke(page, 2.0, thin, StrokeKind::Middle);
            for i in 0..3 {
                let y = page.min.y + size * (0.28 + i as f32 * 0.22);
                p.line_segment(
                    [
                        pos2(page.min.x + size * 0.16, y),
                        pos2(page.max.x - size * 0.16, y),
                    ],
                    thin,
                );
            }
        }
        Icon::Gauge => {
            let mut arc = Vec::new();
            for i in 0..=16 {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                arc.push(c + vec2(a.cos(), a.sin()) * h + vec2(0.0, h * 0.3));
            }
            p.line(arc, thin);
            let hub = c + vec2(0.0, h * 0.3);
            p.line_segment([hub, hub + vec2(h * 0.5, -h * 0.55)], thin);
            p.circle_filled(hub, size * 0.08, colour);
        }
        Icon::Globe => {
            p.circle_stroke(c, h, thin);
            p.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], thin);
            let mut meridian = Vec::new();
            for i in 0..=16 {
                let a = std::f32::consts::PI * (i as f32 / 16.0) - std::f32::consts::FRAC_PI_2;
                meridian.push(c + vec2(a.cos() * h * 0.45, a.sin() * h));
            }
            let mirrored: Vec<_> = meridian.iter().map(|q| pos2(2.0 * c.x - q.x, q.y)).collect();
            p.line(meridian, thin);
            p.line(mirrored, thin);
        }
        Icon::Bars => {
            for (i, long) in [1.0, 0.6, 0.8].iter().enumerate() {
                let y = c.y + (i as f32 - 1.0) * h * 0.66;
                let bar = Rect::from_min_max(
                    pos2(c.x - h, y - size * 0.1),
                    pos2(c.x - h + 2.0 * h * long, y + size * 0.1),
                );
                p.rect_filled(bar, size * 0.08, colour);
            }
        }
    }
}

/// An animated on/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = glide(ui.ctx(), response.id, if *on { 1.0 } else { 0.0 }, 0.18);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = rect.height() / 2.0;
        let off_fill = if response.hovered() {
            Color32::from_rgb(52, 58, 78)
        } else {
            Color32::from_rgb(40, 45, 61)
        };
        p.rect_filled(rect, radius, off_fill);
        if t > 0.0 {
            // The brand gradient fades in as the switch turns on.
            let alpha = (t * 255.0) as u8;
            p.rect_filled(
                rect,
                radius,
                theme::lerp_colour(ACCENT, ACCENT_2, 0.35).gamma_multiply(t),
            );
            if response.hovered() {
                p.rect_filled(rect, radius, Color32::from_white_alpha(alpha / 14));
            }
        }
        if response.has_focus() {
            p.rect_stroke(
                rect.expand(2.0),
                radius + 2.0,
                Stroke::new(1.5, ACCENT_2),
                StrokeKind::Outside,
            );
        }
        let x = egui::lerp(
            (rect.left() + radius)..=(rect.right() - radius),
            t,
        );
        let knob = pos2(x, rect.center().y);
        p.circle_filled(knob + vec2(0.0, 1.0), radius - 3.0, Color32::from_black_alpha(60));
        p.circle_filled(knob, radius - 3.5, Color32::WHITE);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row of options with a highlight that slides to the one picked.
pub fn segmented(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    options: &[(&str, &str, Option<Icon>)],
) -> Response {
    let font = semibold(13.5);
    let pad = 16.0;
    let icon_w = 22.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, words, icon)| {
            let text = ui
                .painter()
                .layout_no_wrap((*words).to_owned(), font.clone(), TEXT)
                .size()
                .x;
            text + pad * 2.0 + if icon.is_some() { icon_w } else { 0.0 }
        })
        .collect();
    let total = widths.iter().sum::<f32>() + 8.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(total, 38.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 11.0, Color32::from_rgb(12, 14, 20));
    p.rect_stroke(rect, 11.0, Stroke::new(1.0, LINE), StrokeKind::Inside);

    let mut x = rect.left() + 4.0;
    let mut slots = Vec::with_capacity(options.len());
    for w in &widths {
        slots.push(Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(*w, 30.0)));
        x += w;
    }
    let picked = options.iter().position(|o| o.0 == value.as_str());
    let base = Id::unique(("segmented", id));
    if let Some(i) = picked {
        let left = glide(ui.ctx(), base.with("l"), slots[i].left(), 0.22);
        let right = glide(ui.ctx(), base.with("r"), slots[i].right(), 0.22);
        let pill = Rect::from_x_y_ranges(left..=right, slots[i].y_range());
        theme::shadow(&p, pill, 8.0, 0.0, 70);
        p.rect_filled(pill, 8.0, CARD_HI);
        p.rect_stroke(pill, 8.0, Stroke::new(1.0, CARD_EDGE), StrokeKind::Inside);
    }
    for (i, ((v, words, icon), slot)) in options.iter().zip(&slots).enumerate() {
        let r = ui
            .interact(*slot, base.with(i), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = picked == Some(i);
        if r.clicked() && !on {
            *value = (*v).to_owned();
            response.mark_changed();
        }
        let colour = if on {
            TEXT
        } else if r.hovered() {
            SOFT
        } else {
            WEAK
        };
        let mut cx = slot.center().x;
        if let Some(icon) = icon {
            let text_w = slot.width() - pad * 2.0 - icon_w;
            let ix = cx - text_w / 2.0 - 4.0;
            paint_icon(
                &p,
                *icon,
                pos2(ix, slot.center().y),
                14.0,
                if on { ACCENT } else { colour },
            );
            cx += icon_w / 2.0;
        }
        p.text(
            pos2(cx, slot.center().y),
            Align2::CENTER_CENTER,
            *words,
            font.clone(),
            colour,
        );
    }
    response
}

/// A drop-down of `choices`.
pub fn combo(ui: &mut Ui, id: &str, value: &mut String, choices: &[Choice], width: f32) -> Response {
    let before = value.clone();
    let mut r = egui::ComboBox::from_id_salt(id)
        .width(width)
        .height(360.0)
        .selected_text(RichText::new(config::label(choices, value)).color(TEXT))
        .show_ui(ui, |ui| {
            ui.set_min_width(width);
            for (v, words) in choices {
                ui.selectable_value(value, (*v).to_owned(), *words);
            }
        })
        .response;
    if *value != before {
        r.mark_changed();
    }
    r
}

/// A setting: its name and what it does on the left, its control on the
/// right, centred on the text.
pub fn setting(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let control_w = (width * 0.42).clamp(150.0, 320.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(width - control_w - 18.0, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).font(semibold(14.5)).color(TEXT));
                if !about.is_empty() {
                    ui.add(Label::new(RichText::new(about).size(12.5).color(WEAK)).wrap());
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// A thin rule between settings.
pub fn divider(ui: &mut Ui) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, LINE);
    ui.add_space(6.0);
}

/// A card: a raised panel with an icon and title over what `add` puts in.
pub fn card(ui: &mut Ui, icon: Icon, title: &str, add: impl FnOnce(&mut Ui)) {
    card_with(ui, icon, title, |_| {}, add);
}

/// A card with something (`trailing`) at the right of its title.
pub fn card_with(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    trailing: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui),
) {
    let shadow_at = ui.painter().add(Shape::Noop);
    let frame = egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_EDGE))
        .corner_radius(16)
        .inner_margin(Margin::symmetric(22, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, 8.0, ACCENT.gamma_multiply(0.14));
                paint_icon(p, icon, r.center(), 14.0, ACCENT);
                ui.label(RichText::new(title).font(semibold(16.0)).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), trailing);
            });
            ui.add_space(10.0);
            add(ui);
        });
    // The shadow goes under the card, painted once its size is known.
    let rect = frame.response.rect;
    ui.painter().set(
        shadow_at,
        Shape::from(
            egui::epaint::RectShape::filled(
                rect.translate(vec2(0.0, 6.0)),
                16.0,
                Color32::from_black_alpha(90),
            )
            .with_blur_width(22.0),
        ),
    );
    // A faint light along the top edge.
    let top = Rect::from_min_size(
        rect.min + vec2(16.0, 0.5),
        vec2(rect.width() - 32.0, 1.0),
    );
    ui.painter()
        .rect_filled(top, 0.0, Color32::from_white_alpha(10));
    ui.add_space(16.0);
}

/// A small rounded label.
pub fn chip(ui: &mut Ui, text: &str, colour: Color32) -> Response {
    egui::Frame::new()
        .fill(colour.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, colour.gamma_multiply(0.55)))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(semibold(11.5)).color(colour));
        })
        .response
}

/// A chip on a picture: white text on a dark glass.
pub fn glass_chip(ui: &mut Ui, icon: Option<Icon>, text: &str) {
    egui::Frame::new()
        .fill(Color32::from_black_alpha(80))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(40)))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(icon) = icon {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
                    paint_icon(ui.painter(), icon, r.center(), 11.0, Color32::WHITE);
                }
                ui.label(
                    RichText::new(text)
                        .font(semibold(12.0))
                        .color(Color32::WHITE),
                );
            });
        });
}

/// A key on a keyboard, for shortcuts.
pub fn keycap(ui: &mut Ui, key: &str) {
    let font = semibold(12.0);
    let w = ui
        .painter()
        .layout_no_wrap(key.to_owned(), font.clone(), TEXT)
        .size()
        .x
        .max(14.0)
        + 16.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect.translate(vec2(0.0, 2.0)), 6.0, Color32::from_rgb(8, 9, 13));
    p.rect_filled(rect, 6.0, Color32::from_rgb(36, 41, 56));
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, Color32::from_rgb(54, 61, 82)),
        StrokeKind::Inside,
    );
    p.text(rect.center(), Align2::CENTER_CENTER, key, font, TEXT);
}

/// A figure with a caption, for stats.
pub fn stat(ui: &mut Ui, width: f32, icon: Icon, colour: Color32, value: &str, caption: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 74.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 14.0, Color32::from_rgb(15, 17, 24));
    p.rect_stroke(rect, 14.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let badge = Rect::from_min_size(rect.min + vec2(14.0, 17.0), vec2(40.0, 40.0));
    p.rect_filled(badge, 11.0, colour.gamma_multiply(0.14));
    paint_icon(p, icon, badge.center(), 18.0, colour);
    p.text(
        pos2(badge.max.x + 12.0, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        value,
        bold(19.0),
        TEXT,
    );
    p.text(
        pos2(badge.max.x + 12.0, rect.center().y + 13.0),
        Align2::LEFT_CENTER,
        caption,
        regular(12.0),
        WEAK,
    );
}

/// A line of `text` after a painted `icon`, wrapping under itself.
pub fn icon_line(ui: &mut Ui, icon: Icon, text: &str, colour: Color32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 19.0), Sense::hover());
        paint_icon(ui.painter(), icon, rect.center(), 11.0, colour);
        ui.add(Label::new(RichText::new(text).color(colour)).wrap());
    });
}

pub fn ok_line(ui: &mut Ui, text: &str) {
    icon_line(ui, Icon::Check, text, GOOD);
}

pub fn bad_line(ui: &mut Ui, text: &str) {
    icon_line(ui, Icon::Cross, text, BAD);
}

pub fn warn_line(ui: &mut Ui, text: &str) {
    icon_line(ui, Icon::Warn, text, WARN);
}

/// A tinted box around a warning, so it reads as one.
pub fn callout(ui: &mut Ui, icon: Icon, colour: Color32, text: &str) {
    egui::Frame::new()
        .fill(colour.gamma_multiply(0.08))
        .stroke(Stroke::new(1.0, colour.gamma_multiply(0.35)))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 19.0), Sense::hover());
                paint_icon(ui.painter(), icon, rect.center(), 13.0, colour);
                ui.add(Label::new(RichText::new(text).size(13.0).color(SOFT)).wrap());
            });
        });
    ui.add_space(4.0);
}

/// A button with an icon, in the card colours (or the brand when `primary`).
pub fn button(ui: &mut Ui, icon: Option<Icon>, text: &str, primary: bool, enabled: bool) -> Response {
    let font = semibold(13.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT)
        .size()
        .x;
    let w = text_w + 30.0 + if icon.is_some() { 22.0 } else { 0.0 };
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(w, 34.0), sense);
    let hover = glide(
        ui.ctx(),
        response.id.with("hover"),
        if enabled && response.hovered() { 1.0 } else { 0.0 },
        0.12,
    );
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let rect = if response.is_pointer_button_down_on() {
            rect.shrink(0.6)
        } else {
            rect
        };
        let (fg, fill) = match (enabled, primary) {
            (false, _) => (FAINT, Color32::from_rgb(24, 27, 37)),
            (true, true) => (Color32::WHITE, ACCENT),
            (true, false) => (TEXT, Color32::from_rgb(30, 34, 47)),
        };
        if enabled && primary {
            p.rect_filled(rect, 9.0, fill);
            p.rect_filled(rect, 9.0, ACCENT_2.gamma_multiply(0.25 + hover * 0.35));
        } else {
            p.rect_filled(
                rect,
                9.0,
                theme::lerp_colour(fill, Color32::from_rgb(42, 48, 66), hover),
            );
            p.rect_stroke(
                rect,
                9.0,
                Stroke::new(
                    1.0,
                    theme::lerp_colour(
                        Color32::from_rgb(46, 52, 70),
                        ACCENT.gamma_multiply(0.8),
                        if enabled { hover } else { 0.0 },
                    ),
                ),
                StrokeKind::Inside,
            );
        }
        let mut x = rect.center().x - (w - 30.0) / 2.0;
        if let Some(icon) = icon {
            paint_icon(p, icon, pos2(x + 7.0, rect.center().y), 13.0, fg);
            x += 22.0;
        }
        p.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            font,
            fg,
        );
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// An arc that turns, for work under way.
pub fn spinner(p: &egui::Painter, c: egui::Pos2, r: f32, time: f64, colour: Color32) {
    let start = (time * 5.0) as f32;
    let sweep = 1.6 + ((time * 2.3).sin() as f32 + 1.0) * 1.1;
    let pts: Vec<_> = (0..=24)
        .map(|i| {
            let a = start + sweep * i as f32 / 24.0;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    p.line(pts, Stroke::new(r * 0.28, colour));
}

/// What the Play button shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Ready,
    NotReady,
    Starting,
}

/// The big Play button: the brand gradient, a glow that breathes while it
/// waits, a lift on hover and a spinner while the game starts.
pub fn play_button(ui: &mut Ui, grads: &Gradients, state: PlayState, animate: bool) -> Response {
    let size = vec2(214.0, 56.0);
    let sense = if state == PlayState::Ready {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let time = ui.input(|i| i.time);
    let hover = glide(
        ui.ctx(),
        response.id.with("hover"),
        if state == PlayState::Ready && response.hovered() {
            1.0
        } else {
            0.0
        },
        0.16,
    );
    let p = ui.painter();
    match state {
        PlayState::NotReady => {
            p.rect_filled(rect, 16.0, Color32::from_rgb(30, 34, 46));
            p.rect_stroke(rect, 16.0, Stroke::new(1.0, CARD_EDGE), StrokeKind::Inside);
            paint_icon(p, Icon::Play, rect.center() - vec2(40.0, 0.0), 18.0, FAINT);
            p.text(
                rect.center() + vec2(10.0, 0.0),
                Align2::CENTER_CENTER,
                "PLAY",
                bold(21.0),
                FAINT,
            );
            response.on_hover_text("Pick the game folder first")
        }
        PlayState::Ready | PlayState::Starting => {
            let breathe = if animate {
                ((time * 2.2).sin() as f32 + 1.0) / 2.0
            } else {
                0.5
            };
            let lift = hover * 2.0;
            let pressed = response.is_pointer_button_down_on();
            let body = rect.translate(vec2(0.0, -lift)).shrink(if pressed { 1.5 } else { 0.0 });
            theme::glow(
                p,
                body.expand(2.0 + breathe * 3.0 + hover * 4.0),
                18.0,
                18.0 + breathe * 10.0 + hover * 8.0,
                ACCENT.gamma_multiply(0.30 + breathe * 0.18 + hover * 0.22),
            );
            theme::shadow(p, body, 16.0, lift, 110);
            theme::textured(p, body, 16, &grads.brand, Color32::WHITE);
            // A sheen across the top half.
            p.rect_filled(
                Rect::from_min_max(body.min, pos2(body.max.x, body.center().y)),
                egui::CornerRadius {
                    nw: 16,
                    ne: 16,
                    sw: 0,
                    se: 0,
                },
                Color32::from_white_alpha(14 + (hover * 14.0) as u8),
            );
            if state == PlayState::Starting {
                spinner(p, body.center() - vec2(56.0, 0.0), 9.0, time, Color32::WHITE);
                p.text(
                    body.center() + vec2(14.0, 0.0),
                    Align2::CENTER_CENTER,
                    "STARTING",
                    bold(19.0),
                    Color32::WHITE,
                );
                ui.ctx().request_repaint();
                response
            } else {
                paint_icon(p, Icon::Play, body.center() - vec2(40.0, 0.0), 19.0, Color32::WHITE);
                p.text(
                    body.center() + vec2(10.0, 0.0),
                    Align2::CENTER_CENTER,
                    "PLAY",
                    bold(22.0),
                    Color32::WHITE,
                );
                if animate {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                }
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Start the game  (F5 or Ctrl+Enter)")
            }
        }
    }
}

/// The Stop button while the game runs.
pub fn stop_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(180.0, 56.0), Sense::click());
    let hover = glide(
        ui.ctx(),
        response.id.with("hover"),
        if response.hovered() { 1.0 } else { 0.0 },
        0.14,
    );
    let p = ui.painter();
    p.rect_filled(
        rect,
        16.0,
        theme::lerp_colour(Color32::from_rgb(30, 34, 46), Color32::from_rgb(48, 30, 38), hover),
    );
    p.rect_stroke(
        rect,
        16.0,
        Stroke::new(1.0, BAD.gamma_multiply(0.5 + hover * 0.4)),
        StrokeKind::Inside,
    );
    paint_icon(p, Icon::Stop, rect.center() - vec2(36.0, 0.0), 14.0, BAD);
    p.text(
        rect.center() + vec2(10.0, 0.0),
        Align2::CENTER_CENTER,
        "STOP",
        bold(20.0),
        TEXT,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Stop the game (it closes without saving)")
}
