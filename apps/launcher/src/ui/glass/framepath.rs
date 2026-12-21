//! The picture's path, drawn: what the game renders, what the upscaler makes
//! of it, what frame generation adds and what the screen can show, in four
//! stages with the frames running between them. It follows the options as
//! they are changed, so a frame the card makes and the screen never shows is
//! seen before the game is started.
//!
//! Every figure is worked out from the next start's own settings
//! ([`Path`]); one that is not known here is left out, never guessed. A cap
//! is a ceiling, so frame rates read "up to".

use eframe::egui::{Align2, Color32, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::super::anim;
use super::tokens::*;
use crate::fgtruth::{self, Runs};
use crate::fitscreen;

/// What the next start draws and shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// The size the game draws at, and the size it is made into.
    pub render: Option<(u32, u32)>,
    pub output: Option<(u32, u32)>,
    /// The upscaler's name; none when it is off.
    pub upscaler: Option<&'static str>,
    /// The frame-rate cap (none: uncapped).
    pub cap: Option<u32>,
    pub fg: Runs,
    pub screen: Option<(u32, u32)>,
    pub hz: Option<u32>,
}

/// A stage's words: its figure, what happens there, and a warning in place
/// of that when frames or pixels are lost at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub figure: String,
    pub what: String,
    pub warn: bool,
}

/// `w x h` read from a resolution choice.
pub fn size_of(word: &str) -> Option<(u32, u32)> {
    let (w, h) = word.trim().split_once('x')?;
    let size = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (size.0 >= 320 && size.1 >= 200).then_some(size)
}

/// `output` drawn at the render size `scale` (a choice's word).
pub fn rendered(output: (u32, u32), scale: &str) -> (u32, u32) {
    let part = fitscreen::part_of(scale);
    let at = |v: u32| (f64::from(v) * part).round() as u32;
    (at(output.0), at(output.1))
}

fn size(s: (u32, u32)) -> String {
    format!("{} × {}", s.0, s.1)
}

impl Path {
    /// The frames a second the path makes at most.
    pub fn made(&self) -> Option<u32> {
        Some(self.cap? * self.fg.shown()?)
    }

    /// The frames a second made and never shown whole.
    pub fn lost(&self) -> Option<u32> {
        let (made, hz) = (self.made()?, self.hz?);
        (made * 100 > hz * 102).then(|| made - hz)
    }

    /// The output is larger than the screen: pixels made, then squeezed.
    pub fn squeezed(&self) -> bool {
        matches!((self.output, self.screen), (Some(o), Some(s)) if u64::from(o.0) * u64::from(o.1) > u64::from(s.0) * u64::from(s.1))
    }

    /// The four stages' words.
    pub fn stages(&self) -> [Stage; 4] {
        let stage = |figure: String, what: String, warn: bool| Stage { figure, what, warn };
        let part = match (self.render, self.output) {
            (Some(r), Some(o)) => Some((100.0 * f64::from(r.0) * f64::from(r.1) / (f64::from(o.0) * f64::from(o.1))).round() as u32),
            _ => None,
        };
        let draws = match (self.render, part) {
            (Some(r), Some(p)) if p < 100 => stage(size(r), format!("The game draws {p}% of the pixels"), false),
            (Some(r), _) => stage(size(r), "The game draws every pixel".into(), false),
            _ => stage("Game's own size".into(), "The game draws the picture".into(), false),
        };
        let builds = {
            let figure = self.output.map_or_else(|| "Game's own size".to_owned(), size);
            match (self.upscaler, self.squeezed()) {
                (_, true) => stage(figure, "Larger than your screen: squeezed back down".into(), true),
                (Some(name), _) if part.is_none_or(|p| p < 100) => stage(figure, format!("{name} rebuilds the rest"), false),
                (Some(name), _) => stage(figure, format!("{name} smooths the edges"), false),
                (None, _) => stage(figure, "No upscaler: shown as drawn".into(), false),
            }
        };
        let up_to = |v: Option<u32>| v.map_or_else(|| "As fast as your card".to_owned(), |v| format!("Up to {v} fps"));
        let adds = match self.fg {
            Runs::Off => stage(up_to(self.cap), "Every frame is the game's own".into(), false),
            Runs::Times { runs, generator, .. } => {
                let who = generator.name();
                let what = if runs == 2 { format!("{who} adds one between each two") } else { format!("{who} adds {} between each two", runs.saturating_sub(1)) };
                stage(up_to(self.made()), what, false)
            }
            Runs::NoDlss { .. } => stage(up_to(self.cap), "DLSS needs an NVIDIA card: nothing is added".into(), true),
            Runs::ByCard { .. } | Runs::NoCard { .. } => stage("Your card decides".into(), "Frame generation, as far as it goes".into(), false),
        };
        let screen = {
            let figure = match (self.screen, self.hz) {
                (_, Some(hz)) => format!("{hz} Hz"),
                (Some(s), None) => size(s),
                _ => "Your screen".into(),
            };
            match (self.lost(), self.made(), self.hz) {
                (Some(lost), ..) => stage(figure, format!("Up to {lost} a second are never shown"), true),
                (None, Some(made), Some(hz)) if made * 100 >= hz * 90 => stage(figure, "Your screen, kept full".into(), false),
                _ => stage(figure, "Your screen shows them all".into(), false),
            }
        };
        [draws, builds, adds, screen]
    }
}

/// How many frames ride the rail for `fps`: enough to compare, few enough
/// to count.
pub fn dots(fps: Option<u32>) -> usize {
    fps.map_or(4, |f| (f as f32 / 36.0).round() as usize).clamp(1, 9)
}

const GLYPH: eframe::egui::Vec2 = vec2(76.0, 44.0);
const STAGE_H: f32 = 74.0;
/// The height [`tall`] takes.
pub const TALL_H: f32 = STAGE_H * 4.0 - 16.0;

/// The four stages one under another (the workbench's panel).
pub fn tall(ui: &mut Ui, path: &Path) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), TALL_H), Sense::hover());
    let boxes: [Rect; 4] = std::array::from_fn(|i| Rect::from_min_size(rect.min + vec2(0.0, i as f32 * STAGE_H), GLYPH));
    // Down to the next stage, so a line that wraps shows whole.
    let words = |i: usize| Rect::from_min_max(pos2(rect.left() + GLYPH.x + 18.0, boxes[i].top()), pos2(rect.right(), boxes[i].top() + STAGE_H - 4.0));
    draw(ui, path, &boxes, words, false);
    say(&response, path);
}

/// The four stages side by side (a window with no room for the panel).
pub fn wide(ui: &mut Ui, path: &Path) {
    // Room under each drawing for its figure and two lines of words.
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), GLYPH.y + 62.0), Sense::hover());
    let step = rect.width() / 4.0;
    let boxes: [Rect; 4] = std::array::from_fn(|i| Rect::from_min_size(rect.min + vec2(i as f32 * step, 0.0), GLYPH));
    let words = |i: usize| Rect::from_min_max(pos2(boxes[i].left(), boxes[i].bottom() + 6.0), pos2(boxes[i].left() + step - 14.0, rect.bottom()));
    draw(ui, path, &boxes, words, true);
    say(&response, path);
}

/// The drawing said in words, for a screen reader.
fn say(response: &eframe::egui::Response, path: &Path) {
    let words = path.stages().map(|s| format!("{}: {}", s.figure, s.what)).join(". ");
    response.widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Label, true, words.as_str()));
}

fn draw(ui: &Ui, path: &Path, boxes: &[Rect; 4], words: impl Fn(usize) -> Rect, across: bool) {
    if !ui.is_rect_visible(boxes[0].union(boxes[3])) {
        return;
    }
    let p = ui.painter();
    let stages = path.stages();
    // The frames move while the window is used, and stand evenly at rest.
    let used = ui.ctx().input(|i| rails_move(i.focused, i.pointer.time_since_last_movement()));
    let phase = if used { anim::ambient_phase(ui.ctx(), 2.4).unwrap_or(0.0) } else { 0.0 };
    let own = path.cap;
    let rails: [(Option<u32>, usize); 3] = [(own, 0), (own, 0), (path.made(), path.lost().map_or(0, |l| dots(Some(l))))];
    for (i, (fps, lost)) in rails.into_iter().enumerate() {
        let (a, b) = if across {
            (pos2(boxes[i].right() + 8.0, boxes[i].center().y), pos2(boxes[i + 1].left() - 8.0, boxes[i].center().y))
        } else {
            (pos2(boxes[i].center().x, boxes[i].bottom() + 4.0), pos2(boxes[i].center().x, boxes[i + 1].top() - 4.0))
        };
        rail(p, a, b, dots(fps), lost, phase);
    }
    glyph(p, boxes[0], path.render, path, 5);
    glyph(p, boxes[1], path.output, path, 10);
    generated(p, boxes[2], path.fg);
    screen(p, boxes[3], path.lost().is_some());
    for (i, s) in stages.iter().enumerate() {
        let r = words(i);
        let y = if across { r.top() } else { r.top() + GLYPH.y / 2.0 - 19.0 };
        let clip = p.with_clip_rect(r.expand(2.0).intersect(ui.clip_rect()));
        clip.text(pos2(r.left(), y), Align2::LEFT_TOP, &s.figure, strong(HEADLINE), TEXT);
        let ink = if s.warn { SODIUM } else { TEXT_2 };
        let galley = clip.layout(s.what.clone(), body(FOOTNOTE), ink, r.width());
        clip.galley(pos2(r.left(), y + 21.0), galley, ink);
    }
}

/// A line of frames from `a` to `b`: `n` of them, the last `lost` of them
/// fading out before they arrive.
fn rail(p: &Painter, a: eframe::egui::Pos2, b: eframe::egui::Pos2, n: usize, lost: usize, phase: f32) {
    p.line_segment([a, b], Stroke::new(1.0, white(9)));
    for k in 0..n {
        let t = ((k as f32 + 0.5) / n as f32 + phase).rem_euclid(1.0);
        let gone = k + lost.min(n) >= n;
        let c = if gone { fade(ALERT, (1.0 - t * 1.25).clamp(0.0, 1.0)) } else { TIDE };
        p.circle_filled(a + (b - a) * t, 2.2, c);
    }
}

/// A picture of `size`, as large beside the others as it is, with a grid
/// as fine as it is.
fn glyph(p: &Painter, slot: Rect, size: Option<(u32, u32)>, path: &Path, cells: usize) {
    let most = [path.render, path.output, path.screen].into_iter().flatten().map(|s| s.0.max(1)).max().unwrap_or(1);
    let share = size.map_or(0.8, |s| (s.0 as f32 / most as f32).clamp(0.3, 1.0));
    let r = Rect::from_center_size(slot.center(), GLYPH * share);
    p.rect_filled(r, 4.0, fade(TIDE, 0.10));
    for k in 1..cells {
        let x = r.left() + r.width() * k as f32 / cells as f32;
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, fade(TIDE, 0.16)));
    }
    let rows = (cells * 9).div_ceil(16);
    for k in 1..rows {
        let y = r.top() + r.height() * k as f32 / rows as f32;
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, fade(TIDE, 0.16)));
    }
    p.rect_stroke(r, 4.0, Stroke::new(1.4, fade(TIDE, 0.85)), StrokeKind::Inside);
}

/// The game's frame, and behind it the ones added.
fn generated(p: &Painter, slot: Rect, fg: Runs) {
    let extra = match fg {
        Runs::Times { runs, .. } => runs.saturating_sub(1).min(5) as usize,
        Runs::ByCard { .. } | Runs::NoCard { .. } => 1,
        Runs::Off | Runs::NoDlss { .. } => 0,
    };
    let step = vec2(7.0, 4.0);
    let one = Rect::from_center_size(slot.center() - step * extra as f32 * 0.5, vec2(40.0, 25.0));
    for k in (1..=extra).rev() {
        let r = one.translate(step * k as f32);
        p.rect_filled(r, 3.0, BAY_NIGHT);
        p.rect_stroke(r, 3.0, Stroke::new(1.2, fade(NEON, 0.75)), StrokeKind::Inside);
    }
    p.rect_filled(one, 3.0, BAY_NIGHT);
    p.rect_filled(one, 3.0, fade(TIDE, 0.22));
    p.rect_stroke(one, 3.0, Stroke::new(1.4, TIDE), StrokeKind::Inside);
}

fn screen(p: &Painter, slot: Rect, past: bool) {
    let ink: Color32 = if past { SODIUM } else { SIGNAL };
    let r = Rect::from_center_size(slot.center() - vec2(0.0, 4.0), vec2(60.0, 34.0));
    p.rect_filled(r, 4.0, fade(ink, 0.14));
    p.rect_stroke(r, 4.0, Stroke::new(1.6, ink), StrokeKind::Inside);
    let foot = slot.center().x;
    p.line_segment([pos2(foot, r.bottom()), pos2(foot, r.bottom() + 5.0)], Stroke::new(1.6, ink));
    p.line_segment([pos2(foot - 11.0, r.bottom() + 5.0), pos2(foot + 11.0, r.bottom() + 5.0)], Stroke::new(1.6, ink));
}

/// The cap a word asks for at the next start; none uncapped.
pub fn cap_of(word: &str) -> Option<u32> {
    fgtruth::cap_at_start(word).trim().parse().ok().filter(|c| (1..=1000).contains(c))
}

/// How long the frames go on moving after the pointer last moved.
const MOVE_FOR: f32 = 6.0;

/// Whether the frames move: only in a window in front that was used in
/// the last [`MOVE_FOR`] seconds; at rest they stand and ask for no frame.
pub fn rails_move(focused: bool, idle: f32) -> bool {
    // An idle time that is not a number stands them still too.
    focused && idle < MOVE_FOR
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fgtruth::Generator;

    #[test]
    fn the_frames_stand_still_once_the_window_rests() {
        assert!(rails_move(true, 0.0));
        assert!(rails_move(true, MOVE_FOR - 0.1));
        assert!(!rails_move(true, MOVE_FOR), "at rest");
        assert!(!rails_move(true, f32::NAN));
        assert!(!rails_move(false, 0.0), "the window away");
        let src = include_str!("framepath.rs");
        let draw = &src[src.find("fn draw(").unwrap()..];
        assert!(draw[..draw.find("\n}\n").unwrap()].contains("rails_move("), "draw asks first");
    }

    fn sample() -> Path {
        Path {
            render: Some(rendered((2560, 1440), "quality")),
            output: Some((2560, 1440)),
            upscaler: Some("FSR"),
            cap: Some(144),
            fg: Runs::Times { asked: 2, runs: 2, generator: Generator::Fsr },
            screen: Some((2560, 1440)),
            hz: Some(165),
        }
    }

    #[test]
    fn the_sizes_are_the_settings_own() {
        assert_eq!(rendered((2560, 1440), "quality"), (1707, 960));
        assert_eq!(rendered((2560, 1440), "native"), (2560, 1440));
        assert_eq!(rendered((3840, 2160), "performance"), (1920, 1080));
        assert_eq!(size_of("2560x1440"), Some((2560, 1440)));
        assert_eq!(size_of(""), None);
        assert_eq!(size_of("wide x tall"), None);
    }

    #[test]
    fn frames_past_the_screen_are_counted_at_the_screen() {
        let p = sample();
        assert_eq!((p.made(), p.lost()), (Some(288), Some(123)));
        let s = p.stages();
        assert_eq!(s[0].figure, "1707 × 960");
        assert_eq!(s[0].what, "The game draws 44% of the pixels");
        assert_eq!((s[1].figure.as_str(), s[1].what.as_str()), ("2560 × 1440", "FSR rebuilds the rest"));
        assert_eq!((s[2].figure.as_str(), s[2].what.as_str()), ("Up to 288 fps", "FSR adds one between each two"));
        assert_eq!((s[3].figure.as_str(), s[3].what.as_str(), s[3].warn), ("165 Hz", "Up to 123 a second are never shown", true));
        // At a cap that fits, nothing is lost and the screen is full.
        let fits = Path { cap: Some(80), ..sample() };
        assert_eq!((fits.made(), fits.lost()), (Some(160), None));
        assert_eq!((fits.stages()[3].what.as_str(), fits.stages()[3].warn), ("Your screen, kept full", false));
    }

    #[test]
    fn what_is_not_known_is_left_out_and_never_guessed() {
        let unknown = Path { render: None, output: None, upscaler: None, cap: None, fg: Runs::Off, screen: None, hz: None };
        assert_eq!((unknown.made(), unknown.lost(), unknown.squeezed()), (None, None, false));
        let s = unknown.stages();
        assert!(s.iter().all(|s| !s.figure.chars().any(|c| c.is_ascii_digit()) && !s.what.contains('%') && !s.warn), "{s:?}");
        let by_card = Path { fg: Runs::ByCard { asked: 4 }, ..sample() };
        assert_eq!(by_card.stages()[2].figure, "Your card decides");
        assert_eq!(by_card.lost(), None);
    }

    #[test]
    fn an_output_larger_than_the_screen_says_it_is_squeezed() {
        let p = Path { output: Some((3840, 2160)), ..sample() };
        assert!(p.squeezed() && p.stages()[1].warn);
        assert!(!sample().squeezed());
        assert!(!Path { output: Some((1920, 1080)), ..sample() }.squeezed());
    }

    #[test]
    fn every_line_fits_beside_its_drawing() {
        let mut all = vec![sample(), Path { output: Some((3840, 2160)), ..sample() }, Path { upscaler: None, render: Some((2560, 1440)), ..sample() }];
        for fg in [Runs::Off, Runs::NoDlss { asked: 4 }, Runs::ByCard { asked: 2 }, Runs::Times { asked: 6, runs: 6, generator: Generator::Mvfg }] {
            all.push(Path { fg, ..sample() });
        }
        for s in all.iter().flat_map(Path::stages) {
            assert!(s.what.chars().count() <= 46 && s.figure.chars().count() <= 20, "{s:?}");
        }
        assert!(dots(Some(60)) < dots(Some(144)) && dots(Some(144)) < dots(Some(288)));
        assert_eq!((dots(None), dots(Some(2000))), (4, 9));
    }

    #[test]
    fn its_words_show_whole_inside_its_room() {
        // The longest words a stage has, wrapped on two lines, are never cut.
        let ctx = eframe::egui::Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        let path = Path { output: Some((3840, 2160)), ..sample() };
        for (across, w) in [(true, 760.0), (true, 980.0), (false, 380.0), (false, 400.0)] {
            let room = std::cell::Cell::new(Rect::NOTHING);
            let painted = crate::ui::guideui::testing::frames(&ctx, 2, None, |ui| {
                ui.set_width(w);
                if across { wide(ui, &path) } else { tall(ui, &path) }
                room.set(ui.min_rect());
            });
            assert!(painted.says("squeezed"), "{:?}", painted.words);
            for (word, r) in &painted.places {
                assert!(r.bottom() <= room.get().bottom() + 0.5, "{across} {w}: {word:?} {r:?} past {:?}", room.get());
            }
        }
    }

    #[test]
    fn it_draws_both_ways_inside_its_room() {
        let ctx = eframe::egui::Context::default();
        ctx.set_fonts(crate::ui::theme::classic_fonts());
        for across in [false, true] {
            let painted = crate::ui::guideui::testing::frames(&ctx, 2, None, |ui| {
                ui.set_width(if across { 760.0 } else { 400.0 });
                if across { wide(ui, &sample()) } else { tall(ui, &sample()) }
            });
            assert!(painted.says("1707 × 960") && painted.says("Up to 288 fps") && painted.says("165 Hz"), "{:?}", painted.words);
            let limit = if across { 780.0 } else { 420.0 };
            assert!(painted.places.iter().all(|(w, r)| r.right() <= limit || w.is_empty()), "{:?}", painted.places);
        }
    }
}
