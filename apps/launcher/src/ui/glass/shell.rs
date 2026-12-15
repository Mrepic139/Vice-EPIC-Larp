//! Glass's window: a sidebar of pages at the left (icon and name, a Tide
//! pill sliding to the one picked, the card at its foot and the look's
//! switch), the page in a column with its large title, which shrinks into
//! a top bar as the page scrolls, and the bar at the foot with Play.
//! What the pages hold, and what the bar says, is Classic's code.

use eframe::egui::{
    self, Align, Align2, Color32, Id, Key, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, pos2,
    vec2,
};

use super::super::{App, Bar, PAGES, Page, anim, markpaint, tabdots, widgets as classic};
use super::backdrop;
use super::depth::{self, Tilt};
use super::tokens::*;
use super::touch;
use super::widgets as glass;
use crate::config::Look;
use crate::motion;
use crate::run::{self, Phase};
use classic::{Icon, Launch};

/// The sidebar's fill: a step up from the night.
const SIDEBAR_FILL: Color32 = Color32::from_rgb(0x12, 0x0F, 0x24);

fn spring_to(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    classic::glide_with(ctx, id, target, secs, motion::spring)
}

/// The sidebar's groups, in order: a caption (none for the first) and its
/// pages.
pub const GROUPS: [(&str, &[Page]); 4] = [
    ("", &[Page::Play]),
    ("Library", &[Page::Mods, Page::Runs]),
    ("Settings", &[Page::Graphics, Page::Controls, Page::Language]),
    ("More", &[Page::Tools, Page::About]),
];

/// Space between two groups, and the height of a group's caption.
const GROUP_GAP: f32 = 8.0;
const CAPTION_H: f32 = 24.0;

/// Where the sidebar's rows sit, top down from the first: each page with
/// its row's top, in the sidebar's order; and each caption with its top.
pub fn nav_layout() -> ([(Page, f32); 8], [(&'static str, f32); 3]) {
    let mut rows = [(Page::Play, 0.0); 8];
    let mut captions = [("", 0.0); 3];
    let (mut y, mut n, mut c) = (0.0, 0, 0);
    for (g, (caption, pages)) in GROUPS.iter().enumerate() {
        if g > 0 {
            y += GROUP_GAP;
            captions[c] = (*caption, y);
            c += 1;
            y += CAPTION_H;
        }
        for page in pages.iter() {
            rows[n] = (*page, y);
            n += 1;
            y += SIDEBAR_ROW_H + 2.0;
        }
    }
    (rows, captions)
}

/// A page's title as the sidebar and the large title say it.
fn title(page: Page) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| p.2)
}

impl App {
    /// The whole window in Glass, once a frame.
    pub(in crate::ui) fn glass_frame(&mut self, ui: &mut Ui) {
        // The backdrop under the whole window, the sidebar's place too,
        // painted once the page is drawn (it shades round the hero and
        // under the page's text); the bar lets some of it through.
        let back = backdrop::Slots::reserve(ui.painter());
        egui::Panel::left("g-sidebar")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(egui::Frame::new().fill(SIDEBAR_FILL))
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::bottom("g-play-bar")
            .exact_size(PLAY_BAR_H)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(backdrop::glass(BAY_NIGHT, backdrop::BAR_SHOWS))
                    .inner_margin(Margin::symmetric(GUTTER as i8, 0)),
            )
            .show(ui, |ui| self.glass_play_bar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let panel = ui.max_rect();
                let held = self.welcome.holds_page();
                let since = if held { f64::INFINITY } else { self.page_since };
                anim::begin_page(ui.ctx(), since, self.page_travel);
                if held {
                    ui.set_invisible();
                }
                let slide = anim::page_slide(ui.ctx());
                ui.multiply_opacity(anim::page_fade(ui.ctx()));
                let page = self.page;
                let out = egui::ScrollArea::vertical()
                    .id_salt(("g-page", page as u8))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let full = ui.available_width();
                        let width = (full - 2.0 * GUTTER).clamp(320.0, COLUMN);
                        // A page picked in the sidebar comes in from the side
                        // of the sidebar it was picked on: from below or above.
                        ui.add_space((TOP_BAR_H - 6.0 + slide).max(0.0));
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(GUTTER);
                            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_width(width);
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                // The page's top, when the bar's chip asks for it.
                                super::play::land(ui, title(page));
                                large_title(ui, title(page));
                                ui.add_space(RHYTHM - 8.0);
                                match page {
                                    Page::Play => self.play_page(ui),
                                    Page::Mods => self.mods_page(ui),
                                    Page::Runs => self.runs_page(ui),
                                    Page::Graphics => self.graphics_page(ui),
                                    Page::Controls => self.controls_page(ui),
                                    Page::Tools => self.tools_page(ui),
                                    Page::Language => self.language_page(ui),
                                    Page::About => self.about_page(ui),
                                }
                            });
                        });
                        ui.add_space(GUTTER);
                    });
                self.top_bar_glass(ui, panel, out.state.clamped_offset().y, title(page));
            });
        self.paint_backdrop(ui, &back);
    }

    /// The backdrop into its places: under the sky the skyline shows, round
    /// the hero if it was drawn, still unless it may move.
    fn paint_backdrop(&mut self, ui: &Ui, back: &backdrop::Slots) {
        let ctx = ui.ctx();
        self.welcome.skyline.read_clock(ctx);
        let inputs = backdrop::Inputs {
            sidebar: SIDEBAR_W,
            bar: PLAY_BAR_H,
            page: PAGES.iter().position(|p| p.0 == self.page).unwrap_or(0),
            sky: self.welcome.skyline.sky(),
            hero: self.welcome.skyline.hero_rect(ctx),
            game_running: self.game.phase().busy(),
            reduce_motion: self.settings.reduce_motion,
            moving: self.settings.moving_background,
            shown: anim::page_fade(ctx),
        };
        backdrop::paint(ctx, ui.painter(), back, inputs);
    }

    /// The sidebar: the mark and name, the pages, and at the foot the card
    /// and the look's switch.
    fn sidebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let side = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(
            Rect::from_min_max(pos2(side.right() - 1.0, side.top()), side.right_bottom()),
            0.0,
            white(7),
        );

        // The mark and the name: where the welcome lands.
        let owned = self.welcome.owns_brand(anim::reduced(&ctx));
        let shown = if owned { 0.0 } else { 1.0 };
        let mark = Rect::from_center_size(pos2(side.left() + 34.0, side.top() + 34.0), vec2(30.0, 30.0));
        self.welcome.slot = Some(mark);
        markpaint::paint(&p, mark, &markpaint::Parts::WHOLE, shown);
        let font = strong(HEADLINE);
        let vice = p.text(pos2(mark.right() + 10.0, mark.center().y), Align2::LEFT_CENTER, "Vice", font.clone(), fade(TEXT, shown));
        let larp = p.text(pos2(vice.right(), mark.center().y), Align2::LEFT_CENTER, "Larp", font, fade(NEON, shown));
        ui.interact(vice.union(larp), Id::unique("g-wordmark"), Sense::hover())
            .on_hover_text(match self.welcome.summary() {
                Some(lines) => format!("ViceLarp, launcher {}\n\n{lines}", crate::VERSION),
                None => format!("ViceLarp, launcher {}", crate::VERSION),
            });

        // The pages, in their groups.
        let top = side.top() + 74.0;
        let (rows, captions) = nav_layout();
        for (caption, y) in captions {
            p.text(pos2(side.left() + 24.0, top + y + CAPTION_H - 5.0), Align2::LEFT_BOTTOM, caption, strong(CAPTION), TEXT_3);
        }
        let row_rect = |i: usize| {
            Rect::from_min_size(pos2(side.left() + 12.0, top + rows[i].1), vec2(side.width() - 24.0, SIDEBAR_ROW_H))
        };
        let picked = rows.iter().position(|r| r.0 == self.page).unwrap_or(0);
        let pill_y = spring_to(&ctx, Id::unique("g-pill-y"), row_rect(picked).top(), STATE);
        let pill = Rect::from_min_size(pos2(row_rect(0).left(), pill_y), row_rect(0).size());
        depth::surface(&p, pill, R_CONTROL, 1.0, fade(TIDE, 0.16), Tilt::NONE);
        let dots = self.tab_dots();
        let wanting = self.trial.wanting();
        let mut go = None;
        for (i, (page, _)) in rows.iter().enumerate() {
            let Some((_, icon, name, keys)) = PAGES.iter().find(|p| p.0 == *page) else { continue };
            let rect = row_rect(i);
            let response = ui
                .interact(rect, Id::unique(("g-nav", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(*keys);
            let selected = i == picked;
            let t = touch::touch(ui, &response, true, 0.0);
            let r = egui::Rect::from_center_size(rect.center(), rect.size() * t.scale);
            if !selected && t.hover > 0.01 {
                p.rect_filled(r, corner(R_CONTROL), white((6.0 * t.hover) as u8));
            }
            let nudge = if anim::reduced(&ctx) { 0.0 } else { 2.0 * t.hover };
            let ink = if selected { TEXT } else { mix(TEXT_2, TEXT, t.hover) };
            let icon_ink = if selected { TIDE } else { ink };
            classic::paint_icon(&p, *icon, pos2(r.left() + 20.0 + nudge, r.center().y), 17.0, icon_ink);
            let font = if selected { strong(BODY) } else { body(BODY) };
            p.text(pos2(r.left() + 40.0 + nudge * 0.5, r.center().y), Align2::LEFT_CENTER, *name, font, ink);
            let mut dot_x = r.right() - 14.0;
            if *page == Page::Mods && wanting.total() > 0 {
                let badge = badge(&p, pos2(r.right() - 10.0, r.center().y), wanting.total());
                ui.interact(badge, Id::unique("g-mods-badge"), Sense::hover()).on_hover_text(wanting.words());
                dot_x = badge.left() - 8.0;
            }
            tabdots::paint(&p, &ctx, response.id, pos2(dot_x, r.center().y), dots.of(*page));
            glass::focus_ring(ui, &response, rect, R_CONTROL);
            if response.clicked() {
                go = Some(*page);
            }
            if response.has_focus() {
                let step = ui.input(|i| {
                    (i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight)) as i32
                        - (i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft)) as i32
                });
                if step != 0 {
                    let next = (i as i32 + step).rem_euclid(rows.len() as i32) as usize;
                    go = Some(rows[next].0);
                    ui.memory_mut(|m| m.request_focus(Id::unique(("g-nav", next))));
                }
            }
        }
        if let Some(page) = go {
            self.go(page, &ctx);
        }

        // At the foot: the look's switch, and the card over it.
        let foot = side.bottom() - 20.0;
        let switch_rect = Rect::from_min_max(pos2(side.left() + 16.0, foot - 32.0), pos2(side.right() - 16.0, foot));
        let mut look = self.settings.look.key().to_owned();
        let before = look.clone();
        ui.scope_builder(egui::UiBuilder::new().max_rect(switch_rect), |ui| {
            glass::segmented(ui, "g-look", &mut look, &[("glass", "Glass", None), ("classic", "Classic", None)]);
        });
        if look != before {
            self.settings.look = Look::parse(&look).unwrap_or_default();
        }
        p.text(pos2(side.left() + 18.0, foot - 44.0), Align2::LEFT_BOTTOM, "Look", strong(CAPTION), TEXT_3);
        if let Some(card) = &self.card {
            let name = super::super::short_card(&card.name);
            let mut words = vec![format!("{} GB", (card.vram_mb + 512) / 1024)];
            if let Some(hz) = self.refresh_hz {
                words.push(format!("{hz} Hz"));
            }
            let y = foot - 80.0;
            p.rect_filled(
                Rect::from_min_size(pos2(side.left() + 16.0, y - 34.0), vec2(side.width() - 32.0, 1.0)),
                0.0,
                SEPARATOR,
            );
            let a = p.text(pos2(side.left() + 18.0, y - 18.0), Align2::LEFT_CENTER, name, strong(FOOTNOTE), TEXT_2);
            let b = p.text(pos2(side.left() + 18.0, y), Align2::LEFT_CENTER, words.join(" · "), body(CAPTION), TEXT_3);
            ui.interact(a.union(b), Id::unique("g-card"), Sense::hover()).on_hover_text(card.summary());
        }
    }

    /// The bar over the page: clear at the top of the page, glass once the
    /// page scrolls under it, the large title shrinking into it; whether
    /// the settings are saved at its right.
    fn top_bar_glass(&mut self, ui: &mut Ui, panel: Rect, offset: f32, title: &str) {
        let ctx = ui.ctx().clone();
        let bar = Rect::from_min_size(panel.min, vec2(panel.width(), TOP_BAR_H));
        let p = ui.painter().with_clip_rect(bar);
        let collapse = collapse(offset);
        if collapse > 0.0 {
            p.rect_filled(bar, 0.0, fade(Color32::from_rgb(0x10, 0x0D, 0x22), 0.94 * collapse));
            p.rect_filled(
                Rect::from_min_max(pos2(bar.left(), bar.bottom() - 1.0), bar.right_bottom()),
                0.0,
                fade(white(9), collapse),
            );
            let size = motion::lerp(LARGE_TITLE * 0.7, BAR_TITLE, collapse);
            let rise = 10.0 * (1.0 - collapse);
            p.text(
                pos2(bar.center().x, bar.center().y + rise),
                Align2::CENTER_CENTER,
                title,
                display(size),
                fade(TEXT, collapse),
            );
        }
        let fresh = {
            let age = (anim::now(&ctx) - self.saved_at) as f32;
            let t = 1.0 - motion::progress(age, anim::secs(&ctx, 1.6));
            if t > 0.0 {
                ctx.request_repaint();
            }
            t
        };
        let (word, dot) = match &self.save_error {
            Some(_) => ("Not saved", ALERT),
            None => ("Saved", mix(TEXT_3, SIGNAL, fresh)),
        };
        let at = p.text(
            pos2(bar.right() - GUTTER, bar.center().y),
            Align2::RIGHT_CENTER,
            word,
            body(FOOTNOTE),
            mix(TEXT_3, TEXT, fresh),
        );
        p.circle_filled(pos2(at.left() - 9.0, bar.center().y), 3.0 + fresh, dot);
        ui.interact(at.expand2(vec2(16.0, 8.0)), Id::unique("g-saved"), Sense::hover())
            .on_hover_text(match &self.save_error {
                Some(e) => e.clone(),
                None => "Changes are written to launcher.ini as you make them".into(),
            });
    }

    /// The bar at the foot in Glass: a lamp and what the game is doing,
    /// what the next start will be, and Play.
    fn glass_play_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let phase = self.game.phase();
        let bar = ui.max_rect();
        let full = bar.expand2(vec2(GUTTER, 0.0));
        let p = ui.painter().clone();
        p.rect_filled(Rect::from_min_size(full.left_top(), vec2(full.width(), 1.0)), 0.0, white(8));
        let Bar { lamp_colour, state, status, launch, detail, .. } = self.bar_state(&ctx, &phase);
        // Safe mode beside Play on every page, while a start is possible.
        let safe_button = matches!(launch, Launch::Ready | Launch::Stopped);
        let lamp = recolour(lamp_colour);
        // The chip: what the game is doing, or, at rest, whether a start
        // can be made.
        let (chip_words, lamp) = match &phase {
            Phase::Idle if self.ready() => ("Ready", SIGNAL),
            Phase::Idle => (glass::Status::Problem.words(), ALERT),
            _ => (state, lamp),
        };
        // The line beside it: what the bar has to say, else the profile and
        // the last run.
        let line = match (&phase, detail.is_empty()) {
            (Phase::Running { .. }, true) => status.clone(),
            (Phase::Running { .. }, false) => format!("{status} · {detail}"),
            (_, false) => detail,
            (_, true) => context_line(
                super::super::short_console(&self.settings.console),
                self.settings.sessions,
                &crate::fmt::ago(self.settings.last_played, crate::fmt::now()),
            ),
        };
        let mut start_safe = false;
        ui.horizontal_centered(|ui| {
            let beside = if safe_button { 140.0 } else { 0.0 };
            let text_w = (ui.available_width() - 208.0 - 40.0 - beside).max(160.0);
            ui.allocate_ui_with_layout(vec2(text_w, 32.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(vec2(text_w, 32.0));
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.spacing_mut().interact_size.y = 18.0;
                let blink = match &phase {
                    Phase::Preparing => anim::ambient_phase(&ctx, 0.9)
                        .map_or(1.0, |t| 0.35 + 0.65 * (1.0 - (2.0 * t - 1.0).abs())),
                    _ => 1.0,
                };
                // The chip comes in with each change, its dot sending a
                // ring out once.
                let since = anim::shown_since(&ctx, Id::unique(("g-play-state", chip_words)));
                let age = (anim::now(&ctx) - since) as f32;
                let words = motion::spring(motion::progress(age, anim::secs(&ctx, STATE)));
                let chip = ui
                    .scope(|ui| {
                        ui.multiply_opacity(words);
                        glass::chip(ui, chip_words, fade(lamp, blink), true)
                    })
                    .inner;
                self.chip_opens(ui, &chip);
                let dot = pos2(chip.rect.left() + 12.0, chip.rect.center().y);
                p.circle_filled(dot, 9.0, fade(lamp, 0.14 * blink));
                let ring = motion::progress(age, anim::secs(&ctx, 0.6));
                if ring < 1.0 {
                    ctx.request_repaint();
                    p.circle_stroke(dot, 4.0 + 10.0 * motion::ease_out(ring), Stroke::new(1.5, fade(lamp, 0.8 * (1.0 - ring))));
                }
                ui.add(egui::Label::new(RichText::new(line.as_str()).font(body(FOOTNOTE + 0.5)).color(TEXT_2)).truncate());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let clicked = match launch {
                    Launch::Running => {
                        let secs = match &phase {
                            Phase::Running { since, .. } => since.elapsed().as_secs(),
                            _ => 0,
                        };
                        glass::launch_button(ui, Launch::Running, Some(secs)).clicked()
                    }
                    Launch::Launching => {
                        glass::launch_button(ui, Launch::Launching, None);
                        ui.add_space(4.0);
                        if classic::button(ui, None, "Cancel", false, true)
                            .on_hover_text("Stop starting the game")
                            .clicked()
                        {
                            self.game.stop();
                        }
                        false
                    }
                    other => glass::launch_button(ui, other, None).clicked() && other != Launch::NotReady,
                };
                if clicked {
                    if launch == Launch::Running {
                        self.game.stop();
                    } else {
                        self.start_game(&ctx);
                    }
                }
                if safe_button {
                    ui.add_space(6.0);
                    start_safe = classic::button(ui, Some(Icon::Shield), "Safe mode", false, true)
                        .on_hover_text(
                            "Start once with every mod off and plain graphics (no frame generation, no upscaler, 60 fps, no HDR). Nothing is saved: the next Play is a normal one.",
                        )
                        .clicked();
                }
                if let Phase::Ended { zip: Some(zip), .. } = &phase {
                    ui.add_space(6.0);
                    if classic::button(ui, Some(Icon::Folder), "Open logs", false, true).clicked() {
                        run::open(zip.parent().unwrap_or(&self.paths.logs()));
                    }
                }
            });
        });
        if start_safe {
            self.launch_safe(&ctx);
        }
    }
}

/// A count in a Tide pill, its right edge at `right_center`. Gives its
/// rect.
fn badge(p: &egui::Painter, right_center: egui::Pos2, count: usize) -> Rect {
    let words = if count > 99 { "99+".to_owned() } else { count.to_string() };
    let g = p.layout_no_wrap(words, strong(CAPTION - 0.5), TIDE);
    let w = (g.size().x + 12.0).max(20.0);
    let rect = Rect::from_min_size(pos2(right_center.x - w, right_center.y - 9.0), vec2(w, 18.0));
    p.rect_filled(rect, pill(18.0), fade(TIDE, 0.18));
    p.rect_stroke(rect, pill(18.0), Stroke::new(1.0, fade(TIDE, 0.30)), egui::StrokeKind::Inside);
    p.galley(rect.center() - g.size() / 2.0, g, TIDE);
    rect
}

/// The bar's line at rest: the profile, and when the game was last played.
pub fn context_line(profile: &str, sessions: u32, ago: &str) -> String {
    if sessions == 0 {
        format!("Profile: {profile} · No runs yet")
    } else {
        format!("Profile: {profile} · Last run {ago}")
    }
}

/// How far the large title has shrunk into the top bar, 0 to 1, by how far
/// the page has scrolled.
pub fn collapse(offset: f32) -> f32 {
    if offset.is_nan() {
        return 0.0;
    }
    ((offset - 12.0) / 34.0).clamp(0.0, 1.0)
}

/// The page's large title: Segoe UI Variable Display at 34.
fn large_title(ui: &mut Ui, title: &str) {
    ui.add(egui::Label::new(RichText::new(title).font(display(LARGE_TITLE)).color(TEXT)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_holds_every_page_once_in_its_groups() {
        let (rows, captions) = nav_layout();
        for (page, _, _, _) in PAGES {
            assert_eq!(rows.iter().filter(|r| r.0 == page).count(), 1);
        }
        let order = rows.map(|r| r.0);
        assert!(
            order == [Page::Play, Page::Mods, Page::Runs, Page::Graphics, Page::Controls, Page::Language, Page::Tools, Page::About]
        );
        assert_eq!(captions.map(|c| c.0), ["Library", "Settings", "More"]);
        // Rows step by a row; a group starts 8 px and a caption lower.
        assert_eq!(rows[0].1, 0.0);
        assert_eq!(rows[1].1, SIDEBAR_ROW_H + 2.0 + GROUP_GAP + CAPTION_H);
        assert_eq!(rows[2].1 - rows[1].1, SIDEBAR_ROW_H + 2.0);
        assert!(captions.windows(2).all(|w| w[0].1 < w[1].1));
    }

    #[test]
    fn the_bar_says_the_profile_and_the_last_run() {
        assert_eq!(context_line("Console by card", 0, "never"), "Profile: Console by card · No runs yet");
        assert_eq!(context_line("Series X", 4, "3 days ago"), "Profile: Series X · Last run 3 days ago");
    }

    #[test]
    fn the_large_title_shrinks_into_the_bar_as_the_page_scrolls() {
        assert_eq!(collapse(0.0), 0.0);
        assert_eq!(collapse(12.0), 0.0);
        assert!((collapse(29.0) - 0.5).abs() < 1e-6);
        assert_eq!(collapse(46.0), 1.0);
        assert_eq!(collapse(9000.0), 1.0);
        assert_eq!(collapse(-50.0), 0.0);
        assert_eq!(collapse(f32::NAN), 0.0);
    }
}
