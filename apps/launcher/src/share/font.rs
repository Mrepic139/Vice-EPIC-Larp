//! The share card's type: the launcher's own faces (`crate::faces`, read
//! from the Windows Fonts folder, with the preview's stand-ins), measured
//! and drawn through `skrifa`, which the window's text engine reads fonts
//! with too. A face that is not there falls back to egui's bundled one, so
//! the card always has letters, and tests draw with that one alone.

use std::collections::HashMap;
use std::sync::Arc;

use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use super::raster::{Canvas, Path, pt};
use crate::faces;

/// One face: its file's bytes and where on its variation axes it is cut.
#[derive(Clone)]
struct Face {
    bytes: Arc<[u8]>,
    weight: Option<f32>,
}

impl Face {
    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.bytes, 0).ok()
    }

    fn location(&self, font: &FontRef<'_>) -> Location {
        match self.weight {
            Some(w) => font.axes().location([("wght", w)]),
            None => Location::default(),
        }
    }
}

/// The faces the card draws with, by the launcher's names for them.
#[derive(Clone)]
pub struct Fonts {
    faces: HashMap<&'static str, Face>,
    /// egui's bundled face: for a face not found, and a letter a face lacks.
    fallback: Face,
}

impl Fonts {
    /// The launcher's faces as this machine has them.
    pub fn launcher() -> Fonts {
        let mut read: HashMap<std::path::PathBuf, Option<Arc<[u8]>>> = HashMap::new();
        let mut faces = HashMap::new();
        for face in faces::launcher_faces() {
            for (path, weight) in &face.files {
                let bytes = read
                    .entry(path.clone())
                    .or_insert_with(|| std::fs::read(path).ok().map(Arc::from))
                    .clone();
                let Some(bytes) = bytes else { continue };
                let candidate = Face {
                    bytes,
                    weight: *weight,
                };
                if candidate.font().is_some() {
                    faces.insert(face.name, candidate);
                    break;
                }
            }
        }
        Fonts {
            faces,
            fallback: Self::bundled(),
        }
    }

    /// egui's bundled face alone, for every name: the same letters on every
    /// machine, for tests.
    #[cfg(test)]
    pub fn bundled_only() -> Fonts {
        Fonts {
            faces: HashMap::new(),
            fallback: Self::bundled(),
        }
    }

    fn bundled() -> Face {
        Face {
            bytes: Arc::from(epaint_default_fonts::UBUNTU_LIGHT),
            weight: None,
        }
    }

    fn face(&self, name: &str) -> &Face {
        self.faces.get(name).unwrap_or(&self.fallback)
    }
}

/// How a piece of text is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// One of `crate::faces`' names.
    pub face: &'static str,
    /// The em size, in the card's units.
    pub size: f32,
    /// Extra space after every letter, in the card's units.
    pub spacing: f32,
    /// Digits in cells of one width, so figures line up.
    pub tabular: bool,
    /// In capitals.
    pub caps: bool,
}

impl Style {
    pub const fn new(face: &'static str, size: f32) -> Self {
        Self {
            face,
            size,
            spacing: 0.0,
            tabular: false,
            caps: false,
        }
    }

    /// In spaced capitals, as the launcher's labels are (`widgets::caps_job`).
    pub fn caps(self) -> Self {
        Self {
            caps: true,
            spacing: (self.size * 0.11).max(0.8),
            ..self
        }
    }

    pub fn tabular(self) -> Self {
        Self {
            tabular: true,
            ..self
        }
    }

    pub fn sized(self, size: f32) -> Self {
        let spacing = if self.caps {
            (size * 0.11).max(0.8)
        } else {
            self.spacing
        };
        Self {
            size,
            spacing,
            ..self
        }
    }
}

/// A glyph placed: which face, which glyph, at what x (card units, from the
/// text's start).
struct Placed {
    fallback: bool,
    glyph: GlyphId,
    x: f32,
}

/// Text laid out on one line.
pub struct Line {
    glyphs: Vec<Placed>,
    /// From the start to the end of the last letter (the spacing after it
    /// is not part of the text).
    pub width: f32,
}

/// The vertical measures of a style, in card units.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct Measures {
    pub ascent: f32,
    pub descent: f32,
    /// The height of a capital (an estimate from the ascent when the font
    /// does not say).
    pub cap: f32,
}

impl Fonts {
    /// The height of a capital in `style`, in card units (an estimate from
    /// the ascent when the font does not say).
    pub fn cap(&self, style: &Style) -> f32 {
        let face = self.face(style.face);
        let Some(font) = face.font() else {
            return style.size * 0.7;
        };
        let m = font.metrics(Size::new(style.size), &face.location(&font));
        m.cap_height.filter(|c| *c > 0.0).unwrap_or(m.ascent * 0.72)
    }

    #[cfg(test)]
    pub fn measures(&self, style: &Style) -> Measures {
        let face = self.face(style.face);
        let Some(font) = face.font() else {
            return Measures {
                ascent: style.size * 0.8,
                descent: style.size * 0.2,
                cap: style.size * 0.7,
            };
        };
        let loc = face.location(&font);
        let m = font.metrics(Size::new(style.size), &loc);
        Measures {
            ascent: m.ascent,
            descent: -m.descent,
            cap: self.cap(style),
        }
    }

    /// `text` set in `style` on one line.
    pub fn layout(&self, style: &Style, text: &str) -> Line {
        let text = if style.caps {
            text.to_uppercase()
        } else {
            text.to_owned()
        };
        let face = self.face(style.face);
        let fallback = &self.fallback;
        let (Some(font), Some(back)) = (face.font(), fallback.font()) else {
            return Line {
                glyphs: Vec::new(),
                width: 0.0,
            };
        };
        let (loc, back_loc) = (face.location(&font), fallback.location(&back));
        let size = Size::new(style.size);
        let metrics = font.glyph_metrics(size, &loc);
        let back_metrics = back.glyph_metrics(size, &back_loc);
        let (map, back_map) = (font.charmap(), back.charmap());
        let advance = |c: char| -> Option<(bool, GlyphId, f32)> {
            if let Some(g) = map.map(c) {
                return Some((false, g, metrics.advance_width(g).unwrap_or(0.0)));
            }
            let g = back_map.map(c)?;
            Some((true, g, back_metrics.advance_width(g).unwrap_or(0.0)))
        };
        let cell = if style.tabular {
            ('0'..='9')
                .filter_map(|d| advance(d).map(|a| a.2))
                .fold(0.0, f32::max)
        } else {
            0.0
        };
        let mut glyphs = Vec::new();
        let mut x = 0.0f32;
        let mut end = 0.0f32;
        for c in text.chars() {
            let Some((is_fallback, glyph, adv)) = advance(c).or_else(|| advance('?')) else {
                continue;
            };
            let (at, step) = if style.tabular && c.is_ascii_digit() {
                (x + (cell - adv) / 2.0, cell)
            } else {
                (x, adv)
            };
            glyphs.push(Placed {
                fallback: is_fallback,
                glyph,
                x: at,
            });
            end = x + step;
            x += step + style.spacing;
        }
        Line { glyphs, width: end }
    }

    /// The width of `text` in `style`.
    pub fn width(&self, style: &Style, text: &str) -> f32 {
        self.layout(style, text).width
    }

    /// `text` drawn with its baseline's start at `(x, baseline)` (card
    /// units), the canvas being `scale` pixels a unit.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        style: &Style,
        text: &str,
        (x, baseline): (f32, f32),
        colour: [u8; 4],
        scale: f32,
    ) {
        let line = self.layout(style, text);
        let size = Size::new(style.size * scale);
        let face = self.face(style.face);
        let (Some(font), Some(back)) = (face.font(), self.fallback.font()) else {
            return;
        };
        let (loc, back_loc) = (face.location(&font), self.fallback.location(&back));
        let (outlines, back_outlines) = (font.outline_glyphs(), back.outline_glyphs());
        let mut path = Path::new();
        for g in &line.glyphs {
            let (set, location) = if g.fallback {
                (&back_outlines, &back_loc)
            } else {
                (&outlines, &loc)
            };
            let Some(outline) = set.get(g.glyph) else {
                continue;
            };
            let mut pen = Pen {
                path: &mut path,
                x: (x + g.x) * scale,
                y: baseline * scale,
            };
            let _ = outline.draw(DrawSettings::unhinted(size, location), &mut pen);
            pen.path.close();
        }
        canvas.fill(&path, colour);
    }
}

/// Glyph outlines into a path: font units are up from the baseline, the
/// canvas's pixels down from the top.
struct Pen<'a> {
    path: &'a mut Path,
    x: f32,
    y: f32,
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(pt(self.x + x, self.y - y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(pt(self.x + x, self.y - y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path
            .quad_to(pt(self.x + cx0, self.y - cy0), pt(self.x + x, self.y - y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.cubic_to(
            pt(self.x + cx0, self.y - cy0),
            pt(self.x + cx1, self.y - cy1),
            pt(self.x + x, self.y - y),
        );
    }

    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_measured_and_drawn_with_the_bundled_face() {
        let fonts = Fonts::bundled_only();
        let style = Style::new(faces::DISP_LIGHT, 40.0);
        let one = fonts.width(&style, "1");
        let two = fonts.width(&style, "11");
        assert!(one > 5.0 && (two - 2.0 * one).abs() < 0.01, "{one} {two}");
        let m = fonts.measures(&style);
        assert!(m.ascent > m.cap && m.cap > 20.0 && m.descent > 0.0, "{m:?}");
        let mut c = Canvas::new(120, 60, [0, 0, 0]);
        fonts.draw(&mut c, &style, "88", (4.0, 48.0), [255, 255, 255, 255], 1.0);
        let lit = c.rgba.chunks_exact(4).filter(|p| p[0] > 128).count();
        assert!(lit > 100, "{lit} pixels lit");
        // Nothing drawn above the capitals' top or left of the start.
        for y in 0..(48.0 - m.ascent) as u32 {
            for x in 0..120 {
                assert_eq!(c.pixel(x, y)[0], 0, "({x}, {y})");
            }
        }
    }

    #[test]
    fn capitals_are_spaced_and_tabular_digits_line_up() {
        let fonts = Fonts::bundled_only();
        let plain = Style::new(faces::DISP_STRONG, 20.0);
        let caps = plain.caps();
        assert!((caps.spacing - 2.2).abs() < 1e-6);
        let word = fonts.width(&plain, "LOW");
        assert!((fonts.width(&caps, "low") - (word + 2.0 * caps.spacing)).abs() < 0.01);
        let tab = Style::new(faces::DISP_LIGHT, 30.0).tabular();
        assert!((fonts.width(&tab, "111.1") - fonts.width(&tab, "888.8")).abs() < 0.01);
    }

    #[test]
    fn a_letter_the_face_lacks_comes_from_the_fallback_or_is_a_question_mark() {
        let fonts = Fonts::bundled_only();
        let style = Style::new(faces::UI_REGULAR, 20.0);
        assert!(fonts.width(&style, "×") > 0.0);
        assert!(fonts.width(&style, "\u{10FFFD}") > 0.0);
    }
}
