//! What a share card says and where: the figures of a benchmark result or
//! a kept run, worded as the launcher words them, and laid out as the
//! launcher draws its pages (the level-meter mark and the name in spaced
//! capitals, a hairline with the accent under the mark, one figure large in
//! light tabular digits, a list of what it ran on, readouts after
//! hairlines). Every value comes from the result or run as it was kept; a
//! value it does not have is left out with its place, never shown as 0 or
//! a dash.

use crate::bench::{Bench, Cap};
use crate::faces;
use crate::palette::{self, Rgb};
use crate::runs::{self, Run};

use super::font::{Fonts, Style};
use super::raster::{Canvas, Path};

/// The card's size in its own units (a social card's 1.91:1); it is drawn
/// at [`EXPORT_SCALE`] pixels a unit for the image.
pub const WIDTH: f32 = 1200.0;
pub const HEIGHT: f32 = 630.0;
pub const EXPORT_SCALE: f32 = 2.0;

/// A figure with its label and unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    pub label: String,
    pub value: String,
    pub unit: &'static str,
}

/// A readout in the row under the large figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub label: String,
    pub value: String,
    pub unit: &'static str,
    pub note: Option<String>,
}

/// The 1% low and the average on a scale to the frame-rate cap, as the Play
/// page's meter shows them (the scale's steps are left out: on the card only
/// figures the run measured are written).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meter {
    pub low: f64,
    pub average: f64,
    pub cap: Option<f64>,
}

/// What a card says.
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// The tag at the top right: `Benchmark`, `Run 41`.
    pub kind: String,
    /// The average, large.
    pub big: Option<Figure>,
    /// With frame generation: the other rate (the game's own, or about how
    /// many reached the screen), so no one takes the one for the other.
    pub second: Option<Figure>,
    pub meter: Option<Meter>,
    /// What it ran on: the card, resolution, upscaler, frame generation,
    /// scene.
    pub specs: Vec<(&'static str, String)>,
    pub tiles: Vec<Tile>,
    pub date: Option<String>,
    pub duration: Option<String>,
    pub build: Option<String>,
}

/// A frame rate as the card writes it: one decimal, none from 1000.
pub fn fps(v: f64) -> String {
    if v >= 999.95 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// A frame time in milliseconds, one decimal.
pub fn ms(v: f64) -> String {
    format!("{v:.1}")
}

/// `2560x1440` as `2560 × 1440`; anything else as it is.
pub fn resolution(text: &str) -> String {
    let t = text.trim();
    match t.split_once(['x', 'X', '×']) {
        Some((w, h))
            if !w.trim().is_empty()
                && !h.trim().is_empty()
                && w.trim().bytes().all(|b| b.is_ascii_digit())
                && h.trim().bytes().all(|b| b.is_ascii_digit()) =>
        {
            format!("{} × {}", w.trim(), h.trim())
        }
        _ => t.to_owned(),
    }
}

/// A capture's length: `60 s`, `2 min 05 s`.
pub fn capture_length(secs: f64) -> String {
    let s = secs.round() as u64;
    if s < 120 {
        format!("{s} s")
    } else {
        format!("{} min {:02} s", s / 60, s % 60)
    }
}

/// Whether two rates read the same as the card writes them.
fn same_figure(a: f64, b: f64) -> bool {
    fps(a) == fps(b)
}

impl Content {
    /// A benchmark result's card.
    pub fn from_bench(b: &Bench) -> Content {
        let fg = b.frame_generation_on();
        let shown_differs =
            matches!((b.avg_fps, b.game_fps), (Some(a), Some(g)) if !same_figure(a, g));
        let two_rates = fg == Some(true) || shown_differs;
        let (big, second) = match (b.avg_fps, b.game_fps) {
            (Some(avg), game) if two_rates => (
                Some(Figure {
                    label: "Average · shown on screen".into(),
                    value: fps(avg),
                    unit: "fps",
                }),
                game.map(|g| Figure {
                    label: "The game's own frames".into(),
                    value: fps(g),
                    unit: "fps",
                }),
            ),
            (Some(avg), _) => (
                Some(Figure {
                    label: "Average".into(),
                    value: fps(avg),
                    unit: "fps",
                }),
                None,
            ),
            (None, Some(game)) => (
                Some(Figure {
                    label: "Average · the game's own frames".into(),
                    value: fps(game),
                    unit: "fps",
                }),
                None,
            ),
            (None, None) => (None, None),
        };
        // The meter is in the game's frames, as the cap and the 1% low are:
        // shown with frame generation off, where they are the average's.
        let meter = match (b.low1_fps, b.avg_fps.or(b.game_fps)) {
            (Some(low), Some(average)) if !two_rates => Some(Meter {
                low,
                average,
                cap: match b.frame_cap {
                    Some(Cap::Fps(n)) => Some(f64::from(n)),
                    _ => None,
                },
            }),
            _ => None,
        };
        let mut specs = Vec::new();
        if let Some(gpu) = &b.gpu {
            specs.push(("Card", gpu.clone()));
        }
        if let Some(r) = &b.resolution {
            specs.push(("Resolution", resolution(r)));
        }
        if let Some(u) = &b.upscaler {
            specs.push(("Upscaler", u.clone()));
        }
        if let Some(f) = &b.frame_generation {
            let words = if fg == Some(false) {
                "Off".to_owned()
            } else {
                f.clone()
            };
            specs.push(("Frame gen", words));
        }
        if let Some(scene) = &b.scene {
            specs.push(("Scene", scene.clone()));
        }
        let mut tiles = Vec::new();
        if let Some(low) = b.low1_fps {
            tiles.push(Tile {
                label: "1% low".into(),
                value: fps(low),
                unit: "fps",
                note: two_rates.then(|| "of the game's own frames".into()),
            });
        }
        if let Some(longest) = b.longest_ms {
            tiles.push(Tile {
                label: "Longest freeze".into(),
                value: ms(longest),
                unit: "ms",
                note: b.over_50ms.map(|n| match n {
                    1 => "1 frame over 50 ms".to_owned(),
                    n => format!("{n} frames over 50 ms"),
                }),
            });
        }
        Content {
            kind: "Benchmark".into(),
            big,
            second,
            meter,
            specs,
            tiles,
            date: b.started.map(crate::fmt::date),
            duration: b.seconds.map(|s| format!("{} measured", capture_length(s))),
            build: b.build.clone(),
        }
    }

    /// A kept run's card. `card` is the graphics card the launcher finds
    /// now: a run does not keep its own.
    pub fn from_run(run: &Run, card: Option<&str>) -> Content {
        let r = &run.report;
        let fg = r.on_screen_fps.is_some();
        let big = Some(Figure {
            label: if fg {
                "Average · the game's own frames".into()
            } else {
                "Average".into()
            },
            value: fps(r.average_fps),
            unit: "fps",
        });
        let second = r.on_screen_fps.map(|v| Figure {
            label: "On screen, about".into(),
            value: format!("{v:.0}"),
            unit: "fps",
        });
        let cap = run
            .switch("frame_rate")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|c| *c > 0.0);
        let meter = (!fg).then_some(Meter {
            low: r.low1_fps,
            average: r.average_fps,
            cap,
        });
        let known = |key: &str| run.switch(key).filter(|v| !matches!(*v, "default" | ""));
        let mut specs = Vec::new();
        if let Some(card) = card.map(str::trim).filter(|c| !c.is_empty()) {
            specs.push(("Card", card.to_owned()));
        }
        if let Some(res) = known("resolution") {
            specs.push(("Resolution", resolution(res)));
        }
        if let Some(up) = known("upscaler") {
            let mut words = runs::words("upscaler", up);
            if up == "off" {
                words = "Off".into();
            } else if let Some(scale) = known("upscaler_scale") {
                words = format!(
                    "{words} {}",
                    runs::words("upscaler_scale", scale).to_lowercase()
                );
            }
            specs.push(("Upscaler", words));
        }
        let generator = known("frame_generator").map(|g| runs::words("frame_generator", g));
        match known("frame_generation") {
            Some("off") => specs.push(("Frame gen", "Off".into())),
            Some(times) => specs.push((
                "Frame gen",
                match generator {
                    Some(g) => format!("{g} {times}"),
                    None => times.to_owned(),
                },
            )),
            None if fg => specs.push(("Frame gen", generator.unwrap_or_else(|| "On".into()))),
            None => {}
        }
        let tiles = vec![Tile {
            label: "1% low".into(),
            value: fps(r.low1_fps),
            unit: "fps",
            note: fg.then(|| "of the game's own frames".into()),
        }];
        Content {
            kind: match run.number {
                0 => "Run".into(),
                n => format!("Run {n}"),
            },
            big,
            second,
            meter,
            specs,
            tiles,
            date: (run.ended > 0).then(|| crate::fmt::date(run.ended)),
            duration: (run.seconds > 0)
                .then(|| format!("{} played", crate::fmt::play_time(run.seconds))),
            build: None,
        }
    }

    /// Every word and figure the card writes, for the tests.
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        let mut out = vec![self.kind.clone()];
        for f in self.big.iter().chain(&self.second) {
            out.extend([f.label.clone(), f.value.clone(), f.unit.into()]);
        }
        if let Some(cap) = self.meter.and_then(|m| m.cap) {
            out.push(format!("{cap:.0}"));
        }
        for (label, value) in &self.specs {
            out.extend([(*label).to_owned(), value.clone()]);
        }
        for t in &self.tiles {
            out.extend([t.label.clone(), t.value.clone(), t.unit.into()]);
            out.extend(t.note.clone());
        }
        out.extend(self.date.clone());
        out.extend(self.duration.clone());
        out.extend(self.build.clone());
        out
    }
}

/// One thing drawn, in card units.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Fill {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        colour: [u8; 4],
    },
    Round {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        colour: [u8; 4],
    },
    Text {
        x: f32,
        baseline: f32,
        text: String,
        style: Style,
        colour: [u8; 4],
    },
}

const fn opaque(c: Rgb) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

const fn alpha(c: Rgb, a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}

const BG: [u8; 4] = opaque(palette::BG);
const HAIRLINE: [u8; 4] = opaque(palette::HAIRLINE);
const EDGE: [u8; 4] = opaque(palette::EDGE);
const TEXT: [u8; 4] = opaque(palette::TEXT);
const SOFT: [u8; 4] = opaque(palette::SOFT);
const WEAK: [u8; 4] = opaque(palette::WEAK);
const FAINT: [u8; 4] = opaque(palette::FAINT);
const ACCENT: [u8; 4] = opaque(palette::AMBER);

const LEFT: f32 = 64.0;
const RIGHT: f32 = WIDTH - 64.0;
/// Where the list of what it ran on starts.
const SPEC_LEFT: f32 = 736.0;

fn caps(size: f32) -> Style {
    Style::new(faces::DISP_STRONG, size).caps()
}

/// `text` in `style`, made smaller down to `smallest` and then cut with an
/// ellipsis until it fits `room`.
fn fit(fonts: &Fonts, style: Style, text: &str, room: f32, smallest: f32) -> (Style, String) {
    let mut s = style;
    while fonts.width(&s, text) > room && s.size > smallest {
        s = s.sized((s.size - 1.0).max(smallest));
    }
    if fonts.width(&s, text) <= room {
        return (s, text.to_owned());
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let cut: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
        if fonts.width(&s, &cut) <= room {
            return (s, cut);
        }
    }
    (s, String::new())
}

/// Lays the card out.
pub fn layout(content: &Content, fonts: &Fonts) -> Vec<Op> {
    let mut ops = Vec::new();
    let fill = |ops: &mut Vec<Op>, x0: f32, y0: f32, x1: f32, y1: f32, colour: [u8; 4]| {
        ops.push(Op::Fill {
            x0,
            y0,
            x1,
            y1,
            colour,
        });
    };
    let text =
        |ops: &mut Vec<Op>, x: f32, baseline: f32, text: &str, style: Style, colour: [u8; 4]| {
            if !text.is_empty() {
                ops.push(Op::Text {
                    x,
                    baseline,
                    text: text.to_owned(),
                    style,
                    colour,
                });
            }
        };
    fill(&mut ops, 0.0, 0.0, WIDTH, HEIGHT, BG);

    // The mark and the name, as the top bar draws them, twice the size.
    let head = 96.0;
    for (i, h) in [16.0, 28.0, 22.0].iter().enumerate() {
        let x = LEFT + i as f32 * 10.0;
        fill(&mut ops, x, head + 2.0 - h, x + 6.0, head + 2.0, ACCENT);
    }
    let name = caps(30.0);
    let name_x = LEFT + 48.0;
    // ViceLarp: "Vice" in the text's colour, "Larp" in the accent.
    text(&mut ops, name_x, head, "Vice", name, TEXT);
    let larp_x = name_x + fonts.width(&name, "Vice") + 2.0;
    text(&mut ops, larp_x, head, "Larp", name, ACCENT);
    let mark_end = larp_x + fonts.width(&name, "Larp");

    // The tag at the right: a hairline chip with a lamp in the accent.
    let tag = caps(15.0);
    let tag_w = fonts.width(&tag, &content.kind);
    let tag_cap = fonts.cap(&tag);
    let (chip_x1, chip_mid) = (RIGHT, head - 11.0);
    let chip_x0 = chip_x1 - tag_w - 54.0;
    let (chip_y0, chip_y1) = (chip_mid - 18.0, chip_mid + 18.0);
    ops.push(Op::Round {
        x0: chip_x0,
        y0: chip_y0,
        x1: chip_x1,
        y1: chip_y1,
        r: 4.0,
        colour: EDGE,
    });
    ops.push(Op::Round {
        x0: chip_x0 + 2.0,
        y0: chip_y0 + 2.0,
        x1: chip_x1 - 2.0,
        y1: chip_y1 - 2.0,
        r: 3.0,
        colour: BG,
    });
    fill(
        &mut ops,
        chip_x0 + 16.0,
        chip_mid - 6.0,
        chip_x0 + 28.0,
        chip_mid + 6.0,
        ACCENT,
    );
    text(
        &mut ops,
        chip_x0 + 40.0,
        chip_mid + tag_cap / 2.0,
        &content.kind,
        tag,
        TEXT,
    );

    // The hairline across, the accent under the mark as under the page
    // picked in the top bar.
    let rule = 132.0;
    fill(&mut ops, LEFT, rule, RIGHT, rule + 1.5, HAIRLINE);
    fill(&mut ops, LEFT, rule - 1.0, mark_end, rule + 3.0, ACCENT);

    // The average, large, with its label over it.
    let label = caps(16.0);
    let mut y = 186.0;
    let left_room = SPEC_LEFT - LEFT - 48.0;
    if let Some(big) = &content.big {
        text(&mut ops, LEFT, y, &big.label, label, WEAK);
        let unit = Style::new(faces::DISP_REGULAR, 44.0);
        let unit_w = fonts.width(&unit, big.unit) + 14.0;
        let (figure, value) = fit(
            fonts,
            Style::new(faces::DISP_LIGHT, 176.0).tabular(),
            &big.value,
            left_room - unit_w,
            96.0,
        );
        let cap = fonts.cap(&figure);
        y += 26.0 + cap;
        text(&mut ops, LEFT - figure.size * 0.04, y, &value, figure, TEXT);
        let after = LEFT - figure.size * 0.04 + fonts.width(&figure, &value) + 14.0;
        text(&mut ops, after, y, big.unit, unit, WEAK);
    }
    if let Some(second) = &content.second {
        // The other rate under it, as large as a readout.
        let figure = Style::new(faces::DISP_LIGHT, 64.0).tabular();
        let cap = fonts.cap(&figure);
        y += 30.0 + cap;
        text(&mut ops, LEFT, y, &second.value, figure, TEXT);
        let mut x = LEFT + fonts.width(&figure, &second.value) + 10.0;
        let unit = Style::new(faces::DISP_REGULAR, 26.0);
        text(&mut ops, x, y, second.unit, unit, WEAK);
        x += fonts.width(&unit, second.unit) + 22.0;
        let (style, words) = fit(fonts, caps(15.0), &second.label, SPEC_LEFT - 32.0 - x, 12.0);
        text(&mut ops, x, y, &words, style, SOFT);
    } else if let Some(m) = content.meter {
        y += 46.0;
        meter(&mut ops, fonts, m, LEFT, LEFT + left_room, y);
    }

    // What it ran on, as the Play page lists the card and its settings.
    let rows = content.specs.len().min(6);
    if rows > 0 {
        let row_h = if rows > 5 { 40.0 } else { 46.0 };
        let label_w = 138.0;
        let mut top = 156.0;
        for (i, (name, value)) in content.specs.iter().take(rows).enumerate() {
            fill(&mut ops, SPEC_LEFT, top, RIGHT, top + 1.0, HAIRLINE);
            let style = if i == 0 && *name == "Card" {
                Style::new(faces::UI_SEMIBOLD, 25.0)
            } else {
                Style::new(faces::UI_SEMIBOLD, 21.0)
            };
            let label = caps(13.5);
            let mid = top + row_h / 2.0;
            let label_cap = fonts.cap(&label);
            text(
                &mut ops,
                SPEC_LEFT,
                mid + label_cap / 2.0,
                name,
                label,
                WEAK,
            );
            let (style, value) = fit(fonts, style, value, RIGHT - SPEC_LEFT - label_w, 15.0);
            let cap = fonts.cap(&style);
            text(
                &mut ops,
                SPEC_LEFT + label_w,
                mid + cap / 2.0,
                &value,
                style,
                TEXT,
            );
            top += row_h;
        }
        fill(&mut ops, SPEC_LEFT, top, RIGHT, top + 1.0, HAIRLINE);
    }

    // The readouts: each after a hairline, its label over its figure.
    let tiles_top = 458.0;
    let tile_w = (RIGHT - LEFT) / 3.0;
    for (i, tile) in content.tiles.iter().take(3).enumerate() {
        let x = LEFT + i as f32 * tile_w;
        fill(&mut ops, x, tiles_top, x + 1.5, tiles_top + 92.0, HAIRLINE);
        let tx = x + 26.0;
        let label = caps(14.5);
        let label_base = tiles_top + 4.0 + fonts.cap(&label);
        text(&mut ops, tx, label_base, &tile.label, label, WEAK);
        let figure = Style::new(faces::DISP_LIGHT, 60.0).tabular();
        let base = label_base + 12.0 + fonts.cap(&figure);
        let (figure, value) = fit(fonts, figure, &tile.value, tile_w - 120.0, 36.0);
        text(&mut ops, tx - 2.0, base, &value, figure, TEXT);
        let unit = Style::new(faces::DISP_REGULAR, 24.0);
        let ux = tx - 2.0 + fonts.width(&figure, &value) + 8.0;
        text(&mut ops, ux, base, tile.unit, unit, WEAK);
        if let Some(note) = &tile.note {
            let (style, words) = fit(
                fonts,
                Style::new(faces::UI_REGULAR, 16.0),
                note,
                tile_w - 40.0,
                12.0,
            );
            text(&mut ops, tx, base + 28.0, &words, style, WEAK);
        }
    }

    // The foot: when, how long, which build.
    let foot = 598.0;
    let line = caps(14.0);
    let mut x = LEFT;
    for (i, part) in content.date.iter().chain(&content.duration).enumerate() {
        if i > 0 {
            text(&mut ops, x + 2.0, foot, "·", line, FAINT);
            x += 22.0;
        }
        text(&mut ops, x, foot, part, line, SOFT);
        x += fonts.width(&line, part) + 18.0;
    }
    if let Some(build) = &content.build {
        let hash = Style::new(faces::UI_MONO, 17.0);
        let (hash, build) = fit(fonts, hash, build, 260.0, 12.0);
        let hx = RIGHT - fonts.width(&hash, &build);
        text(&mut ops, hx, foot, &build, hash, SOFT);
        let lx = hx - 14.0 - fonts.width(&line, "Build");
        text(&mut ops, lx, foot, "Build", line, WEAK);
    }
    ops
}

/// The Play page's meter on the card: a hairline scale from 0 to a little
/// past the cap (or the average), the stretch from the 1% low to the
/// average lit, the average a mark in the accent, the cap a dashed tick.
fn meter(ops: &mut Vec<Op>, fonts: &Fonts, m: Meter, left: f32, right: f32, y: f32) {
    let scale = (m.cap.unwrap_or(0.0).max(m.average) * 1.06).max(1.0);
    let x = |v: f64| left + (right - left) * (v / scale).clamp(0.0, 1.0) as f32;
    let fill = |ops: &mut Vec<Op>, x0: f32, y0: f32, x1: f32, y1: f32, colour: [u8; 4]| {
        ops.push(Op::Fill {
            x0,
            y0,
            x1,
            y1,
            colour,
        });
    };
    fill(ops, left, y, right, y + 2.0, HAIRLINE);
    for end in [left, right] {
        fill(ops, end - 1.0, y + 6.0, end + 1.0, y + 14.0, FAINT);
    }
    let (lx, ax) = (x(m.low), x(m.average));
    fill(
        ops,
        lx,
        y - 2.0,
        ax.max(lx + 2.0),
        y + 4.0,
        alpha(palette::AMBER, 140),
    );
    fill(ops, lx - 1.5, y - 12.0, lx + 1.5, y + 14.0, SOFT);
    fill(ops, ax - 2.0, y - 16.0, ax + 2.0, y + 18.0, ACCENT);
    if let Some(cap) = m.cap.filter(|c| *c > 0.0 && *c <= scale) {
        let cx = x(cap);
        for i in 0..4 {
            let y0 = y - 20.0 + i as f32 * 10.0;
            fill(ops, cx - 1.0, y0, cx + 1.0, y0 + 6.0, TEXT);
        }
        let style = caps(13.0);
        let words = format!("{cap:.0} cap");
        let w = fonts.width(&style, &words);
        // Under the scale, ending at the tick: over it the average's mark
        // would cross it when the average is near the cap.
        ops.push(Op::Text {
            x: (cx + 1.0 - w).max(left),
            baseline: y + 38.0,
            text: words,
            style,
            colour: WEAK,
        });
    }
}

/// Draws `ops` at `scale` pixels a card unit.
pub fn paint(ops: &[Op], fonts: &Fonts, scale: f32) -> Canvas {
    let w = (WIDTH * scale).round() as u32;
    let h = (HEIGHT * scale).round() as u32;
    let mut canvas = Canvas::new(w, h, palette::BG);
    for op in ops {
        match op {
            Op::Fill {
                x0,
                y0,
                x1,
                y1,
                colour,
            } => canvas.fill_rect(x0 * scale, y0 * scale, x1 * scale, y1 * scale, *colour),
            Op::Round {
                x0,
                y0,
                x1,
                y1,
                r,
                colour,
            } => canvas.fill(
                &Path::round_rect(x0 * scale, y0 * scale, x1 * scale, y1 * scale, r * scale),
                *colour,
            ),
            Op::Text {
                x,
                baseline,
                text,
                style,
                colour,
            } => fonts.draw(&mut canvas, style, text, (*x, *baseline), *colour, scale),
        }
    }
    canvas
}

/// The card for `content`, `scale` pixels a unit.
pub fn render(content: &Content, fonts: &Fonts, scale: f32) -> Canvas {
    paint(&layout(content, fonts), fonts, scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::FrameReport;

    const SAMPLE: &str = "version=1\nstarted=2026-12-11T20:15:03Z\nbuild=1054c9e9\ngpu=AMD Radeon RX 9070\n\
                          resolution=2560x1440\nupscaler=FSR balanced\nframe_generation=FSR 2x\nframe_cap=120\n\
                          scene=auto-drive, clear, 12:00\nseconds=60.0\ngame_frames=7080\nshown_frames=14160\n\
                          avg_fps=236.0\ngame_fps=118.0\nlow1_fps=96.4\np99_ms=10.37\nlongest_ms=41.2\nover_50ms=0\n";

    /// Every run of digits the card writes, each of which must come from
    /// `source` (a figure, a name, the date's day and year).
    fn digits(content: &Content) -> Vec<String> {
        let mut out = Vec::new();
        for t in content.texts() {
            let mut run = String::new();
            for c in t.chars().chain([' ']) {
                if c.is_ascii_digit() || (c == '.' && !run.is_empty()) {
                    run.push(c);
                } else if !run.is_empty() {
                    out.push(run.trim_end_matches('.').to_owned());
                    run.clear();
                }
            }
        }
        out
    }

    fn texts_of(ops: &[Op]) -> Vec<&str> {
        ops.iter()
            .filter_map(|op| match op {
                Op::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn figures_are_worded_as_the_launcher_words_them() {
        assert_eq!(fps(236.0), "236.0");
        assert_eq!(fps(96.44), "96.4");
        assert_eq!(fps(96.45), "96.5");
        assert_eq!(fps(999.94), "999.9");
        assert_eq!(fps(999.96), "1000");
        assert_eq!(fps(1240.4), "1240");
        assert_eq!(ms(41.2), "41.2");
        assert_eq!(ms(8.333), "8.3");
        assert_eq!(resolution("2560x1440"), "2560 × 1440");
        assert_eq!(resolution(" 3440 X 1440 "), "3440 × 1440");
        assert_eq!(resolution("native"), "native");
        assert_eq!(resolution("x1440"), "x1440");
        assert_eq!(capture_length(60.0), "60 s");
        assert_eq!(capture_length(119.4), "119 s");
        assert_eq!(capture_length(125.0), "2 min 05 s");
    }

    #[test]
    fn a_benchmark_card_says_what_the_file_says() {
        let c = Content::from_bench(&Bench::parse(SAMPLE));
        assert_eq!(c.kind, "Benchmark");
        let big = c.big.as_ref().unwrap();
        assert_eq!(
            (big.label.as_str(), big.value.as_str()),
            ("Average · shown on screen", "236.0")
        );
        // Frame generation on: the game's own rate is written beside it.
        let second = c.second.as_ref().unwrap();
        assert_eq!(
            (second.label.as_str(), second.value.as_str()),
            ("The game's own frames", "118.0")
        );
        assert_eq!(c.meter, None);
        assert_eq!(
            c.specs,
            [
                ("Card", "AMD Radeon RX 9070".to_owned()),
                ("Resolution", "2560 × 1440".to_owned()),
                ("Upscaler", "FSR balanced".to_owned()),
                ("Frame gen", "FSR 2x".to_owned()),
                ("Scene", "auto-drive, clear, 12:00".to_owned()),
            ]
        );
        let tiles: Vec<(&str, &str)> = c
            .tiles
            .iter()
            .map(|t| (t.label.as_str(), t.value.as_str()))
            .collect();
        assert_eq!(tiles, [("1% low", "96.4"), ("Longest freeze", "41.2")]);
        assert_eq!(c.tiles[0].note.as_deref(), Some("of the game's own frames"));
        assert_eq!(c.tiles[1].note.as_deref(), Some("0 frames over 50 ms"));
        assert_eq!(c.date.as_deref(), Some("11 Dec 2026"));
        assert_eq!(c.duration.as_deref(), Some("60 s measured"));
        assert_eq!(c.build.as_deref(), Some("1054c9e9"));
        for d in digits(&c) {
            assert!(SAMPLE.contains(&d), "{d} is not in the file");
        }
    }

    #[test]
    fn a_sparse_file_leaves_its_missing_values_out() {
        let source = "avg_fps=88.5\nframe_generation=off\n";
        let c = Content::from_bench(&Bench::parse(source));
        assert_eq!(c.big.as_ref().map(|b| b.value.as_str()), Some("88.5"));
        assert_eq!(c.big.as_ref().map(|b| b.label.as_str()), Some("Average"));
        assert_eq!((c.second.is_none(), c.meter.is_none()), (true, true));
        assert_eq!(c.specs, [("Frame gen", "Off".to_owned())]);
        assert!(c.tiles.is_empty());
        assert_eq!(
            (c.date.clone(), c.duration.clone(), c.build.clone()),
            (None, None, None)
        );
        assert_eq!(digits(&c), ["88.5"]);
        let ops = layout(&c, &Fonts::bundled_only());
        let words = texts_of(&ops);
        assert!(words.contains(&"88.5"));
        for absent in ["1% low", "Longest freeze", "Build", "Card", "Scene"] {
            assert!(!words.contains(&absent), "{absent} drawn: {words:?}");
        }
        // No 0, no dash, no placeholder anywhere.
        for w in &words {
            assert!(!w.contains('-') && *w != "0" && *w != "0.0", "{w}");
        }
    }

    #[test]
    fn with_frame_generation_off_the_meter_shows_the_low_and_the_cap() {
        let c = Content::from_bench(&Bench::parse(
            "avg_fps=117.6\ngame_fps=117.6\nlow1_fps=88.1\nframe_cap=120\nframe_generation=off\n",
        ));
        assert_eq!(c.second, None);
        assert_eq!(
            c.meter,
            Some(Meter {
                low: 88.1,
                average: 117.6,
                cap: Some(120.0)
            })
        );
        assert_eq!(c.tiles[0].note, None);
        let ops = layout(&c, &Fonts::bundled_only());
        assert!(texts_of(&ops).contains(&"120 cap"));
    }

    fn run() -> Run {
        Run {
            number: 41,
            ended: 1_797_020_103,
            seconds: 2520,
            report: FrameReport {
                average_fps: 125.7,
                p99_ms: 11.4,
                low1_fps: 84.1,
                on_screen_fps: Some(251.0),
                compiled: None,
                card_busy: None,
                card_at_limit: None,
                card_memory: None,
            },
            switches: vec![
                ("frame_rate".into(), "120".into()),
                ("resolution".into(), "2560x1440".into()),
                ("upscaler".into(), "fsr".into()),
                ("upscaler_scale".into(), "balanced".into()),
                ("frame_generation".into(), "2x".into()),
                ("frame_generator".into(), "fsr".into()),
            ],
        }
    }

    #[test]
    fn a_run_card_uses_what_the_run_kept() {
        let r = run();
        let c = Content::from_run(&r, Some("AMD Radeon RX 9070"));
        assert_eq!(c.kind, "Run 41");
        assert_eq!(c.big.as_ref().map(|b| b.value.as_str()), Some("125.7"));
        assert_eq!(
            c.big.as_ref().map(|b| b.label.as_str()),
            Some("Average · the game's own frames")
        );
        assert_eq!(
            c.second
                .as_ref()
                .map(|b| (b.label.as_str(), b.value.as_str())),
            Some(("On screen, about", "251"))
        );
        assert_eq!(
            c.specs,
            [
                ("Card", "AMD Radeon RX 9070".to_owned()),
                ("Resolution", "2560 × 1440".to_owned()),
                ("Upscaler", "AMD FSR balanced".to_owned()),
                ("Frame gen", "AMD FSR 2x".to_owned()),
            ]
        );
        // A run keeps no longest frame and no build: neither is shown.
        assert_eq!(c.tiles.len(), 1);
        assert_eq!(c.build, None);
        assert_eq!(c.date.as_deref(), Some("11 Dec 2026"));
        assert_eq!(c.duration.as_deref(), Some("42 min played"));
        let source = format!(
            "{} 125.7 251 84.1 2560x1440 2x 9070 2026-12-11 42",
            r.to_line()
        );
        for d in digits(&c) {
            assert!(source.contains(&d), "{d} is not the run's");
        }
        // Switches left to the game ("default") and an unknown card say nothing.
        let mut plain = run();
        plain.report.on_screen_fps = None;
        plain.switches = vec![
            ("upscaler".into(), "default".into()),
            ("resolution".into(), "default".into()),
        ];
        let c = Content::from_run(&plain, None);
        assert!(c.specs.is_empty(), "{:?}", c.specs);
        assert_eq!(c.second, None);
        assert_eq!(c.meter.map(|m| m.cap), Some(None));
    }

    #[test]
    fn the_layout_stays_on_the_card_and_its_words_do_not_collide() {
        let fonts = Fonts::bundled_only();
        let full = Content::from_bench(&Bench::parse(SAMPLE));
        let sparse = Content::from_bench(&Bench::parse("low1_fps=50\n"));
        let long = Content::from_bench(&Bench::parse(
            "gpu=NVIDIA GeForce RTX 4070 Ti SUPER Laptop GPU with a very long name\navg_fps=1240.5\n\
             upscaler=A very long upscaler name that will not fit in its row at all\nscene=x\nlongest_ms=12345.6\n",
        ));
        for c in [
            full,
            sparse,
            long,
            Content::from_run(&run(), Some("AMD Radeon RX 9070")),
        ] {
            let ops = layout(&c, &fonts);
            let mut boxes = Vec::new();
            for op in &ops {
                if let Op::Text {
                    x,
                    baseline,
                    text,
                    style,
                    ..
                } = op
                {
                    let w = fonts.width(style, text);
                    let cap = fonts.cap(style);
                    let b = (*x, baseline - cap, x + w, *baseline);
                    assert!(
                        b.0 >= LEFT - 10.0 && b.2 <= RIGHT + 0.5,
                        "{text:?} off the sides: {b:?}"
                    );
                    assert!(
                        b.1 >= 0.0 && b.3 <= HEIGHT - 20.0,
                        "{text:?} off the top or foot: {b:?}"
                    );
                    boxes.push((text.clone(), b));
                }
            }
            for (i, (ta, a)) in boxes.iter().enumerate() {
                for (tb, b) in &boxes[i + 1..] {
                    let apart = a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1;
                    assert!(apart, "{ta:?} {a:?} and {tb:?} {b:?} overlap");
                }
            }
        }
    }

    #[test]
    fn the_card_renders_at_twice_its_size_and_encodes() {
        let fonts = Fonts::bundled_only();
        let c = Content::from_bench(&Bench::parse(SAMPLE));
        let canvas = render(&c, &fonts, EXPORT_SCALE);
        assert_eq!((canvas.width, canvas.height), (2400, 1260));
        // The corner is the background; the mark's middle bar is the accent.
        assert_eq!(canvas.pixel(4, 4), [0x0E, 0x0D, 0x0C, 255]);
        assert_eq!(
            canvas.pixel(((LEFT + 13.0) * 2.0) as u32, (90.0 * 2.0) as u32),
            ACCENT
        );
        // The large figure is drawn: light pixels where it stands.
        let lit = (380..500)
            .flat_map(|y| (130..1200).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.pixel(x, y)[0] > 200)
            .count();
        assert!(lit > 5_000, "{lit}");
        let png = super::super::png::encode(&canvas);
        let (w, h, rgb) = super::super::png::tests::decode(&png).unwrap();
        assert_eq!((w, h, rgb.len()), (2400, 1260, 2400 * 1260 * 3));
        assert!(png.len() < 2_000_000, "{} bytes", png.len());
        // Drawn twice, the same pixels.
        assert_eq!(render(&c, &fonts, EXPORT_SCALE), canvas);
    }
}
