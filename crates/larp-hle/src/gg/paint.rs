//! The GG Engine menu's picture: a [`Model`] (what the menu shows at one
//! moment of its animation, plain data) painted into straight RGBA pixels
//! for the overlay (`larp_gpu::overlay::show_gg`).
//!
//! Shapes are drawn here, by their signed distance, smoothed over a pixel;
//! letters come from a [`Glyphs`] as coverage masks (GDI on Windows,
//! `super::gdi`), so text is blended like any shape: over translucent glass,
//! in a gradient, faded with the rest. The pixels are kept premultiplied in
//! f32 while drawing and made straight 8-bit at the end, faded by the
//! menu's opening.
//!
//! Every measure is in reference pixels (a 1080-line output at 100 %) times
//! the model's `k`.

#![allow(clippy::too_many_arguments)] // drawing calls name their box, ink and alpha

use std::collections::HashMap;

pub(super) type Rgb = (u8, u8, u8);

/// The panel's size in reference pixels, without its shadow.
pub(super) const W: f32 = 540.0;
pub(super) const H: f32 = 724.0;
/// The shadow's room on every side.
pub(super) const PAD: f32 = 24.0;
/// A list row's height and the step from one to the next.
const ROW_H: f32 = 40.0;
pub(super) const ROW_STEP: f32 = 44.0;
/// The list's room: from below the section title to above the description.
const LIST_TOP: f32 = 170.0;
const LIST_BOTTOM: f32 = H - 156.0;
/// The Home tab's stats card, above its list.
const CARD_H: f32 = 84.0;
/// The boxes' inset from the panel's sides (the tab track, the highlight,
/// the card, the description), and the text's inset inside a box.
const EDGE: f32 = 16.0;
const INSET: f32 = 16.0;

/// How many rows the list shows at once (with the Home tab's card or without).
pub(super) fn visible_rows(card: bool) -> usize {
    let room = LIST_BOTTOM - LIST_TOP - if card { CARD_H + 4.0 } else { 0.0 };
    ((room + (ROW_STEP - ROW_H)) / ROW_STEP).floor().max(1.0) as usize
}

pub(super) const TEXT: Rgb = (236, 238, 244);
pub(super) const SOFT: Rgb = (178, 185, 201);
pub(super) const WEAK: Rgb = (124, 133, 153);
pub(super) const FAINT: Rgb = (78, 86, 105);
pub(super) const GOOD: Rgb = (52, 211, 153);
pub(super) const WARN: Rgb = (251, 191, 36);
pub(super) const BAD: Rgb = (248, 81, 89);
const BG_TOP: Rgb = (19, 21, 31);
const BG_BOTTOM: Rgb = (10, 11, 16);
/// The GG Mod menu's glass: near black with a breath of violet.
const MOD_TOP: Rgb = (16, 10, 24);
const MOD_BOTTOM: Rgb = (4, 3, 7);

/// Which menu a picture is of: the GG Engine's (F11) or the GG Mod menu's
/// (F9), each with its own glass, wordmark and subtitle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Theme {
    #[default]
    Engine,
    Mod,
}

impl Theme {
    /// The glass's colour at its top and its bottom.
    fn glass(self) -> (Rgb, Rgb) {
        match self {
            Theme::Engine => (BG_TOP, BG_BOTTOM),
            Theme::Mod => (MOD_TOP, MOD_BOTTOM),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Theme::Engine => "GG ENGINE",
            Theme::Mod => "GG MOD",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Theme::Engine => "modding menu",
            Theme::Mod => "game mod menu",
        }
    }
}

/// A typeface the menu uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Face {
    /// The wordmark and big figures (a condensed semibold).
    Title,
    Body,
    Semi,
    /// The icon font (tab icons, stars, checks).
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Font {
    pub face: Face,
    pub px: u32,
}

/// Letters as coverage: one byte for each pixel of the text's box.
pub(super) struct Mask {
    pub w: usize,
    pub h: usize,
    /// From the box's top to the visual middle of the letters.
    pub center: f32,
    pub cov: Vec<u8>,
}

/// Where letters come from.
pub(super) trait Glyphs {
    /// How wide `text` is.
    fn width(&mut self, text: &str, font: Font) -> f32;
    /// `text`'s coverage, its box's left edge at the pen.
    fn mask(&mut self, text: &str, font: Font) -> Option<Mask>;
    /// Whether the icon font is there (else a letter stands for each icon).
    fn icons(&mut self) -> bool;
}

/// Masks drawn once and kept (the menu paints the same words frame after frame).
pub(super) struct Cached<G> {
    pub glyphs: G,
    masks: HashMap<(String, Font), std::rc::Rc<Mask>>,
    widths: HashMap<(String, Font), f32>,
    /// The text's look the masks were made for ([`look_now`]).
    look: (u64, bool),
}

/// What changes every letter's look: the choice of V2's text (font, size, digits) and the
/// language's direction.
fn look_now() -> (u64, bool) {
    (larp_gpu::overlay::text::changes(), larp_core::i18n::is_rtl())
}

impl<G: Glyphs> Cached<G> {
    pub fn new(glyphs: G) -> Self {
        Cached {
            glyphs,
            masks: HashMap::new(),
            widths: HashMap::new(),
            look: look_now(),
        }
    }

    /// Forgets what was made for another look of the text.
    fn renew(&mut self) {
        let now = look_now();
        if now != self.look {
            self.look = now;
            self.masks.clear();
            self.widths.clear();
        }
    }

    fn width(&mut self, text: &str, font: Font) -> f32 {
        self.renew();
        if self.widths.len() > 4096 {
            self.widths.clear();
        }
        if let Some(&w) = self.widths.get(&(text.to_owned(), font)) {
            return w;
        }
        let w = self.glyphs.width(text, font);
        self.widths.insert((text.to_owned(), font), w);
        w
    }

    fn mask(&mut self, text: &str, font: Font) -> Option<std::rc::Rc<Mask>> {
        self.renew();
        if self.masks.len() > 1024 {
            self.masks.clear();
        }
        let key = (text.to_owned(), font);
        if let Some(m) = self.masks.get(&key) {
            return Some(m.clone());
        }
        let m = std::rc::Rc::new(self.glyphs.mask(text, font)?);
        self.masks.insert(key, m.clone());
        Some(m)
    }
}

/// A fill: one colour, or a gradient from left to right over `x0..x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ink {
    Solid(Rgb),
    Across(Rgb, Rgb, f32, f32),
    Down(Rgb, Rgb, f32, f32),
}

impl Ink {
    fn at(self, x: f32, y: f32) -> [f32; 3] {
        let (c, t) = match self {
            Ink::Solid(c) => return lin(c),
            Ink::Across(a, b, x0, x1) => ((a, b), ((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0)),
            Ink::Down(a, b, y0, y1) => ((a, b), ((y - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0)),
        };
        let (a, b) = (lin(c.0), lin(c.1));
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    }
}

fn lin((r, g, b): Rgb) -> [f32; 3] {
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    ]
}

pub(super) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |a: u8, b: u8| {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0)).round() as u8
    };
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Premultiplied pixels being drawn, and the rectangle drawing is kept to.
#[derive(Clone)]
pub(super) struct Px {
    pub w: i32,
    pub h: i32,
    pub px: Vec<[f32; 4]>,
    clip: (i32, i32, i32, i32),
}

impl Px {
    pub fn new(w: u32, h: u32) -> Px {
        let (w, h) = (w.max(1) as i32, h.max(1) as i32);
        Px {
            w,
            h,
            px: vec![[0.0; 4]; (w * h) as usize],
            clip: (0, 0, w, h),
        }
    }

    fn clip_to(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.clip = (
            (x0.floor() as i32).max(0),
            (y0.floor() as i32).max(0),
            (x1.ceil() as i32).min(self.w),
            (y1.ceil() as i32).min(self.h),
        );
    }

    fn unclip(&mut self) {
        self.clip = (0, 0, self.w, self.h);
    }

    /// `c` over pixel `(x, y)` by `a`.
    #[inline]
    fn put(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        if x < cx0 || y < cy0 || x >= cx1 || y >= cy1 || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let p = &mut self.px[(y * self.w + x) as usize];
        let keep = 1.0 - a;
        p[0] = c[0] * a + p[0] * keep;
        p[1] = c[1] * a + p[1] * keep;
        p[2] = c[2] * a + p[2] * keep;
        p[3] = a + p[3] * keep;
    }

    /// A shape by its signed distance (negative inside) over its box, smoothed over a pixel.
    fn shape(
        &mut self,
        (x0, y0, x1, y1): (f32, f32, f32, f32),
        ink: Ink,
        a: f32,
        d: impl Fn(f32, f32) -> f32,
    ) {
        if a <= 0.0 {
            return;
        }
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in (y0.floor() as i32 - 1).max(cy0)..(y1.ceil() as i32 + 1).min(cy1) {
            for x in (x0.floor() as i32 - 1).max(cx0)..(x1.ceil() as i32 + 1).min(cx1) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cover = (0.5 - d(fx, fy)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.put(x, y, ink.at(fx, fy), a * cover);
                }
            }
        }
    }

    /// A rounded rectangle.
    pub fn rrect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, ink: Ink, a: f32) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let (cx, cy, hx, hy) = (
            (x0 + x1) / 2.0,
            (y0 + y1) / 2.0,
            (x1 - x0) / 2.0 - r,
            (y1 - y0) / 2.0 - r,
        );
        self.shape((x0, y0, x1, y1), ink, a, |px, py| {
            rrect_d(px - cx, py - cy, hx, hy, r)
        });
    }

    /// A rounded rectangle's outline `t` thick, inside its edge.
    pub fn rrect_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        t: f32,
        ink: Ink,
        a: f32,
    ) {
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let (cx, cy, hx, hy) = (
            (x0 + x1) / 2.0,
            (y0 + y1) / 2.0,
            (x1 - x0) / 2.0 - r,
            (y1 - y0) / 2.0 - r,
        );
        self.shape((x0, y0, x1, y1), ink, a, |px, py| {
            let d = rrect_d(px - cx, py - cy, hx, hy, r);
            d.max(-d - t)
        });
    }

    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, ink: Ink, a: f32) {
        self.shape((cx - r, cy - r, cx + r, cy + r), ink, a, |px, py| {
            ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
        });
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, t: f32, ink: Ink, a: f32) {
        self.shape(
            (cx - r - t, cy - r - t, cx + r + t, cy + r + t),
            ink,
            a,
            |px, py| (((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r).abs() - t / 2.0,
        );
    }

    pub fn line(&mut self, (ax, ay): (f32, f32), (bx, by): (f32, f32), t: f32, ink: Ink, a: f32) {
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let r = t / 2.0;
        let b = (
            ax.min(bx) - r,
            ay.min(by) - r,
            ax.max(bx) + r,
            ay.max(by) + r,
        );
        self.shape(b, ink, a, |px, py| {
            let s = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
            ((px - ax - s * dx).powi(2) + (py - ay - s * dy).powi(2)).sqrt() - r
        });
    }

    /// A chevron pointing left or right, its middle at `(x, y)`, `h` high.
    pub fn chevron(&mut self, x: f32, y: f32, h: f32, right: bool, ink: Ink, a: f32) {
        let w = h * 0.5 * if right { 1.0 } else { -1.0 };
        let t = (h * 0.16).max(1.3);
        self.line((x - w / 2.0, y - h / 2.0), (x + w / 2.0, y), t, ink, a);
        self.line((x + w / 2.0, y), (x - w / 2.0, y + h / 2.0), t, ink, a);
    }

    /// A soft shadow of a rounded rectangle, `a` dark under it, fading out `spread` past its edge.
    pub fn shadow(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, spread: f32, a: f32) {
        let (cx, cy, hx, hy) = (
            (x0 + x1) / 2.0,
            (y0 + y1) / 2.0,
            (x1 - x0) / 2.0 - r,
            (y1 - y0) / 2.0 - r,
        );
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in ((y0 - spread).floor() as i32).max(cy0)..((y1 + spread).ceil() as i32).min(cy1) {
            for x in ((x0 - spread).floor() as i32).max(cx0)..((x1 + spread).ceil() as i32).min(cx1)
            {
                let d = rrect_d(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, r);
                if d >= spread {
                    continue;
                }
                let t = 1.0 - (d.max(0.0) / spread);
                self.put(x, y, [0.0; 3], a * t * t * t);
            }
        }
    }

    /// Letters with their left edge at `x` and their middle at `mid`.
    pub fn text<G: Glyphs>(
        &mut self,
        g: &mut Cached<G>,
        x: f32,
        mid: f32,
        text: &str,
        font: Font,
        ink: Ink,
        a: f32,
    ) {
        if text.is_empty() || a <= 0.0 {
            return;
        }
        let Some(m) = g.mask(text, font) else { return };
        let (ox, oy) = (x.round() as i32, (mid - m.center).round() as i32);
        for my in 0..m.h {
            for mx in 0..m.w {
                let c = m.cov[my * m.w + mx];
                if c == 0 {
                    continue;
                }
                let (px, py) = (ox + mx as i32, oy + my as i32);
                self.put(
                    px,
                    py,
                    ink.at(px as f32 + 0.5, py as f32 + 0.5),
                    a * f32::from(c) / 255.0,
                );
            }
        }
    }

    pub fn text_right<G: Glyphs>(
        &mut self,
        g: &mut Cached<G>,
        right: f32,
        mid: f32,
        text: &str,
        font: Font,
        ink: Ink,
        a: f32,
    ) {
        let w = g.width(text, font);
        self.text(g, right - w, mid, text, font, ink, a);
    }

    pub fn text_center<G: Glyphs>(
        &mut self,
        g: &mut Cached<G>,
        cx: f32,
        mid: f32,
        text: &str,
        font: Font,
        ink: Ink,
        a: f32,
    ) {
        let w = g.width(text, font);
        self.text(g, cx - w / 2.0, mid, text, font, ink, a);
    }

    /// The picture as straight RGBA, every pixel's alpha times `fade`.
    pub fn finish(&self, fade: f32) -> Vec<[u8; 4]> {
        let fade = fade.clamp(0.0, 1.0);
        self.px
            .iter()
            .map(|p| {
                let a = p[3] * fade;
                if a <= 1.0 / 512.0 {
                    return [0, 0, 0, 0];
                }
                let un = |c: f32| ((c / p[3]).clamp(0.0, 1.0) * 255.0).round() as u8;
                [
                    un(p[0]),
                    un(p[1]),
                    un(p[2]),
                    (a.min(1.0) * 255.0).round() as u8,
                ]
            })
            .collect()
    }
}

/// A rounded rectangle's signed distance, from its middle, `hx`/`hy` the half size less `r`.
fn rrect_d(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let (qx, qy) = (px.abs() - hx, py.abs() - hy);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// `text` cut with "…" to fit `room`.
fn fitted<G: Glyphs>(g: &mut Cached<G>, text: &str, font: Font, room: f32) -> String {
    if g.width(text, font) <= room {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (0..chars.len()).rev() {
        let cut = chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
        if g.width(&cut, font) <= room {
            return cut;
        }
    }
    String::new()
}

/// `text` broken into lines no wider than `room`.
fn wrap<G: Glyphs>(g: &mut Cached<G>, text: &str, font: Font, room: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let cjk = text.chars().any(|c| larp_core::i18n::char_width(c) > 1);
    let pieces: Vec<String> = if cjk {
        text.chars().map(String::from).collect()
    } else {
        text.split_whitespace().map(|w| format!("{w} ")).collect()
    };
    for p in pieces {
        let next = format!("{line}{p}");
        if !line.is_empty() && g.width(next.trim_end(), font) > room {
            lines.push(line.trim_end().to_owned());
            line = p;
        } else {
            line = next;
        }
    }
    if !line.trim().is_empty() {
        lines.push(line.trim_end().to_owned());
    }
    lines
}

// ------------------------------------------------------------------ model

/// A row's control.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Control {
    /// Off or on.
    Switch,
    /// One of `n` values, at `at`; `slider` when the values are numbers in order.
    Choice { n: usize, at: usize, slider: bool },
    /// Something to run.
    Button,
    /// Shown, not changed.
    Info,
    /// A heading in the list (a mod's name).
    Header,
}

/// A row as painted.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowView {
    pub label: String,
    pub value: String,
    pub control: Control,
    /// Greyed: not used as things stand, or fixed by the environment.
    pub dim: bool,
    /// A change waits for the next start.
    pub pending: bool,
    /// A change takes effect while the game runs.
    pub live: bool,
    /// Pinned to Favorites.
    pub star: bool,
    /// A warning sign before its name.
    pub warn: bool,
    /// The switch's knob, 0 off to 1 on (animated).
    pub knob: f32,
    /// The slider's fill, 0 to 1 (animated).
    pub fill: f32,
    /// How much the value still glows from its last change, 0 to 1.
    pub flash: f32,
    pub about: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TabView {
    pub icon: char,
    /// The letter for the icon when the icon font is missing.
    pub letter: char,
    pub label: String,
    /// What the tab holds (the description box says it while no row is chosen).
    pub about: String,
}

/// The header's live figures.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chips {
    pub fps: Option<u32>,
    pub gpu: Option<u32>,
}

/// The Home tab's card.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub fps: Option<f32>,
    /// Frames per second, oldest first (the sparkline).
    pub history: Vec<f32>,
    pub lines: Vec<(String, String)>,
}

/// A key hint of the footer: the keys (each drawn as a cap) and what they do.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hint {
    pub keys: Vec<Cap>,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Cap {
    Key(String),
    /// A controller face button: Xbox letter in its colour, or a PlayStation shape.
    Face(FaceButton),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FaceButton {
    A,
    B,
    X,
    Y,
    Cross,
    Circle,
    Square,
    Triangle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToastKind {
    Done,
    Later,
    Info,
    Warn,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ToastView {
    pub text: String,
    pub kind: ToastKind,
    /// 0 to 1 as it comes in, 1 while it stays, back to 0 as it goes.
    pub shown: f32,
}

/// Everything the menu shows at one moment of its animation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Model {
    pub theme: Theme,
    /// Reference pixels to one.
    pub k: f32,
    pub accent: (Rgb, Rgb),
    /// The glass's opacity.
    pub opacity: f32,
    /// 0 docked left, 1 right, 2 the middle.
    pub side: u8,
    /// The opening, eased, 0 to 1.
    pub open: f32,
    pub tabs: Vec<TabView>,
    pub tab: usize,
    /// The tab pill's place, in tabs (animated).
    pub tab_at: f32,
    /// The list's slide as the tab changes, -1 to 1, 0 at rest.
    pub shift: f32,
    pub title: String,
    pub count: String,
    pub rows: Vec<RowView>,
    pub sel: usize,
    /// The highlight's place, in rows (animated).
    pub sel_at: f32,
    /// The first row shown, in rows (animated).
    pub scroll: f32,
    pub chips: Option<Chips>,
    pub card: Option<Card>,
    pub empty: Option<String>,
    pub hints: Vec<Hint>,
    /// The keys that turn the page, shown beside the page's name.
    pub page_hint: Option<Hint>,
    /// Whether things move on their way (off with the animations switched off).
    pub motion: bool,
    pub toasts: Vec<ToastView>,
    pub version: String,
}

impl Model {
    /// The picture's size: the panel and its shadow's room.
    pub fn size(&self) -> (u32, u32) {
        (
            ((W + 2.0 * PAD) * self.k).round() as u32,
            ((H + 2.0 * PAD) * self.k).round() as u32,
        )
    }
}

/// The parts of the picture that stay while the menu is open: shadow,
/// glass and header frame, for a size, accent and opacity.
pub(super) struct Base {
    key: (u32, u32, [u8; 6], u32, Theme),
    px: Px,
}

fn font(face: Face, px: f32, k: f32) -> Font {
    Font {
        face,
        px: (px * k).round().max(6.0) as u32,
    }
}

/// Paints `m`: the picture's width, height and straight RGBA pixels.
pub(super) fn paint<G: Glyphs>(
    m: &Model,
    g: &mut Cached<G>,
    base: &mut Option<Base>,
) -> (u32, u32, Vec<[u8; 4]>) {
    let (w, h) = m.size();
    let k = m.k;
    let e = ease_out(m.open);
    // The panel slides in from the side it docks to (from below in the middle).
    let slide = (1.0 - e) * PAD * k;
    let (ox, oy) = match m.side {
        0 => (PAD * k - slide, PAD * k),
        1 => (PAD * k + slide, PAD * k),
        _ => (PAD * k, PAD * k + slide),
    };
    let accent_key = [
        m.accent.0.0,
        m.accent.0.1,
        m.accent.0.2,
        m.accent.1.0,
        m.accent.1.1,
        m.accent.1.2,
    ];
    let key = (w, h, accent_key, (m.opacity * 1000.0) as u32, m.theme);
    // The base is drawn at rest; while sliding it moves by whole pixels.
    if base.as_ref().is_none_or(|b| b.key != key) {
        *base = Some(Base {
            key,
            px: draw_base(m, w, h, g),
        });
    }
    let b = base.as_ref().expect("drawn above");
    let mut px = Px::new(w, h);
    let shift_x = (ox - PAD * k).round() as i32;
    let shift_y = (oy - PAD * k).round() as i32;
    blit(&mut px, &b.px, shift_x, shift_y);
    let (ox, oy) = (PAD * k + shift_x as f32, PAD * k + shift_y as f32);
    draw_live(m, &mut px, g, ox, oy);
    (w, h, px.finish(e))
}

/// `from` copied into `to`, moved by `(dx, dy)`.
fn blit(to: &mut Px, from: &Px, dx: i32, dy: i32) {
    for y in 0..to.h {
        let sy = y - dy;
        if sy < 0 || sy >= from.h {
            continue;
        }
        for x in 0..to.w {
            let sx = x - dx;
            if sx < 0 || sx >= from.w {
                continue;
            }
            to.px[(y * to.w + x) as usize] = from.px[(sy * from.w + sx) as usize];
        }
    }
}

fn draw_base<G: Glyphs>(m: &Model, w: u32, h: u32, g: &mut Cached<G>) -> Px {
    let k = m.k;
    let mut px = Px::new(w, h);
    let (x0, y0) = (PAD * k, PAD * k);
    let (x1, y1) = (x0 + W * k, y0 + H * k);
    let r = 18.0 * k;
    let (a0, a1) = m.accent;
    let (bg_top, bg_bottom) = m.theme.glass();
    px.shadow(x0, y0 + 4.0 * k, x1, y1 + 4.0 * k, r, (PAD - 5.0) * k, 0.55);
    // The glass: a dark gradient, a breath of the accent at the top.
    px.rrect(
        x0,
        y0,
        x1,
        y1,
        r,
        Ink::Down(bg_top, bg_bottom, y0, y1),
        m.opacity,
    );
    px.clip_to(x0, y0, x1, y0 + 140.0 * k);
    px.rrect(
        x0,
        y0,
        x1,
        y1,
        r,
        Ink::Down(mix(a0, bg_top, 0.55), bg_top, y0, y0 + 140.0 * k),
        m.opacity * 0.22,
    );
    px.unclip();
    if m.theme == Theme::Mod {
        // The GG Mod glass: the second colour glowing up from the bottom, and
        // a line of it along the bottom edge to answer the one at the top.
        px.clip_to(x0, y1 - 180.0 * k, x1, y1);
        px.rrect(
            x0,
            y0,
            x1,
            y1,
            r,
            Ink::Down(bg_bottom, mix(a1, bg_bottom, 0.45), y1 - 180.0 * k, y1),
            m.opacity * 0.20,
        );
        px.unclip();
        px.clip_to(x0, y1 - 3.0 * k, x1, y1);
        px.rrect(x0, y0, x1, y1, r, Ink::Across(a1, a0, x0, x1), 0.9);
        px.unclip();
    }
    px.rrect_line(
        x0,
        y0,
        x1,
        y1,
        r,
        1.0 * k.max(1.0),
        Ink::Solid((255, 255, 255)),
        0.08,
    );
    // The accent line along the top edge.
    px.clip_to(x0, y0, x1, y0 + 3.0 * k);
    px.rrect(x0, y0, x1, y1, r, Ink::Across(a0, a1, x0, x1), 0.95);
    px.unclip();
    // The wordmark.
    let (lx, ly, ls) = (x0 + 20.0 * k, y0 + 18.0 * k, 40.0 * k);
    px.shadow(
        lx,
        ly + 2.0 * k,
        lx + ls,
        ly + ls + 2.0 * k,
        12.0 * k,
        10.0 * k,
        0.35,
    );
    px.rrect(
        lx,
        ly,
        lx + ls,
        ly + ls,
        12.0 * k,
        Ink::Across(a0, a1, lx, lx + ls),
        1.0,
    );
    px.rrect(
        lx,
        ly,
        lx + ls,
        ly + ls * 0.5,
        12.0 * k,
        Ink::Solid((255, 255, 255)),
        0.10,
    );
    px.text_center(
        g,
        lx + ls / 2.0,
        ly + ls / 2.0 + 0.5 * k,
        "GG",
        font(Face::Title, 21.0, k),
        Ink::Solid((255, 255, 255)),
        1.0,
    );
    let tx = lx + ls + 14.0 * k;
    px.text(
        g,
        tx,
        y0 + 31.0 * k,
        m.theme.title(),
        font(Face::Title, 23.0, k),
        Ink::Across(TEXT, mix(a1, TEXT, 0.35), tx, tx + 150.0 * k),
        1.0,
    );
    let sub = format!("LarpCity V2  ·  {}  ·  {}", m.theme.subtitle(), m.version);
    px.text(
        g,
        tx,
        y0 + 51.0 * k,
        &sub,
        font(Face::Body, 12.0, k),
        Ink::Solid(WEAK),
        1.0,
    );
    // The rule under the header, fading out at both ends.
    let (rx0, rx1, ry) = (x0 + EDGE * k, x1 - EDGE * k, y0 + 72.0 * k);
    let mid = (rx0 + rx1) / 2.0;
    px.rrect(
        rx0,
        ry,
        mid,
        ry + 1.0 * k.max(1.0),
        0.0,
        Ink::Across(bg_top, (60, 66, 84), rx0, mid),
        1.0,
    );
    px.rrect(
        mid,
        ry,
        rx1,
        ry + 1.0 * k.max(1.0),
        0.0,
        Ink::Across((60, 66, 84), bg_top, mid, rx1),
        1.0,
    );
    // The description box and the footer's line.
    let (dx0, dx1) = (x0 + EDGE * k, x1 - EDGE * k);
    let (dy0, dy1) = (y0 + (H - 148.0) * k, y0 + (H - 54.0) * k);
    px.rrect(
        dx0,
        dy0,
        dx1,
        dy1,
        12.0 * k,
        Ink::Solid((255, 255, 255)),
        0.035,
    );
    px.rrect_line(
        dx0,
        dy0,
        dx1,
        dy1,
        12.0 * k,
        1.0 * k.max(1.0),
        Ink::Solid((255, 255, 255)),
        0.06,
    );
    px
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// How far in the row at `slot` of the rows shown has come while the menu
/// is `open` this far (0 to 1): the rows follow the panel in one after the
/// other, and all are in once it is open.
pub(super) fn row_reveal(open: f32, slot: usize) -> f32 {
    if open >= 1.0 {
        return 1.0;
    }
    let delay = 0.25 + 0.05 * slot.min(8) as f32;
    ease_out((open - delay) / (1.0 - delay))
}

/// The highlight's top and bottom rows while it glides from `sel_at` to the
/// chosen row `sel`: it reaches ahead by a part of the way left (never more
/// than half a row), and is one row tall at rest or without motion.
pub(super) fn highlight_span(sel_at: f32, sel: usize, motion: bool) -> (f32, f32) {
    let left = sel as f32 - sel_at;
    if !motion || left.abs() < 0.02 {
        return (sel_at, sel_at);
    }
    let reach = (left * 0.3).clamp(-0.5, 0.5);
    (sel_at + reach.min(0.0), sel_at + reach.max(0.0))
}

/// A value that just changed ticks into place: how far below its line it
/// still is (reference pixels) and how solid, from the row's `flash` (1 at
/// the change, 0 half a second later). At rest, or without motion, in place.
pub(super) fn value_tick(flash: f32, motion: bool) -> (f32, f32) {
    if !motion || flash <= 0.0 {
        return (0.0, 1.0);
    }
    let e = ease_out((1.0 - flash) / 0.4);
    ((1.0 - e) * 6.0, 0.3 + 0.7 * e)
}

/// "`at` / `n`" (the page's place among the pages) written into `buf`:
/// nothing is allocated for it. Numbers past 99 read as 99.
fn page_of(buf: &mut [u8; 7], at: usize, n: usize) -> &str {
    let mut len = 0;
    let mut put = |b: u8| {
        buf[len] = b;
        len += 1;
    };
    for (i, v) in [at.min(99), n.min(99)].into_iter().enumerate() {
        if i == 1 {
            put(b' ');
            put(b'/');
            put(b' ');
        }
        if v >= 10 {
            put(b'0' + (v / 10) as u8);
        }
        put(b'0' + (v % 10) as u8);
    }
    std::str::from_utf8(&buf[..len]).unwrap_or("")
}

/// The face button's colour and what is written or drawn on it.
fn face_button(b: FaceButton) -> (Rgb, &'static str) {
    match b {
        FaceButton::A => ((16, 124, 16), "A"),
        FaceButton::B => ((214, 40, 40), "B"),
        FaceButton::X => ((32, 110, 214), "X"),
        FaceButton::Y => ((230, 170, 20), "Y"),
        FaceButton::Cross => ((124, 178, 232), ""),
        FaceButton::Circle => ((255, 102, 102), ""),
        FaceButton::Square => ((214, 145, 214), ""),
        FaceButton::Triangle => ((64, 226, 160), ""),
    }
}

fn draw_live<G: Glyphs>(m: &Model, px: &mut Px, g: &mut Cached<G>, x0: f32, y0: f32) {
    let k = m.k;
    let x1 = x0 + W * k;
    let (a0, a1) = m.accent;
    let icons = g.glyphs.icons();

    // The header's chips, right to left.
    if let Some(chips) = &m.chips {
        let mut right = x1 - EDGE * k;
        let cy = y0 + 38.0 * k;
        let chip_font = font(Face::Semi, 12.0, k);
        let mut chip = |px: &mut Px, g: &mut Cached<G>, text: &str, dot: Option<Rgb>| {
            let tw = g.width(text, chip_font);
            let w = tw + if dot.is_some() { 30.0 } else { 22.0 } * k;
            let l = right - w;
            px.rrect(
                l,
                cy - 13.0 * k,
                right,
                cy + 13.0 * k,
                13.0 * k,
                Ink::Solid((255, 255, 255)),
                0.07,
            );
            px.rrect_line(
                l,
                cy - 13.0 * k,
                right,
                cy + 13.0 * k,
                13.0 * k,
                1.0,
                Ink::Solid((255, 255, 255)),
                0.06,
            );
            let mut tx = l + 11.0 * k;
            if let Some(c) = dot {
                px.disc(tx + 3.0 * k, cy, 6.0 * k, Ink::Solid(c), 0.18);
                px.disc(tx + 3.0 * k, cy, 3.2 * k, Ink::Solid(c), 1.0);
                tx += 11.0 * k;
            }
            px.text(g, tx, cy, text, chip_font, Ink::Solid(TEXT), 1.0);
            right = l - 8.0 * k;
        };
        let gpu = chips
            .gpu
            .map_or_else(|| "GPU  —".to_owned(), |b| format!("GPU  {b}%"));
        chip(px, g, &gpu, None);
        match chips.fps {
            Some(f) => {
                let c = if f >= 60 {
                    GOOD
                } else if f >= 30 {
                    WARN
                } else {
                    BAD
                };
                chip(px, g, &format!("{f} FPS"), Some(c));
            }
            None => chip(px, g, "— FPS", Some(FAINT)),
        }
    }

    // The tabs: a track of icons, the chosen one in a pill with its name.
    let (tx0, tx1) = (x0 + EDGE * k, x1 - EDGE * k);
    let (ty0, ty1) = (y0 + 86.0 * k, y0 + 124.0 * k);
    let tmid = (ty0 + ty1) / 2.0;
    px.rrect(
        tx0,
        ty0,
        tx1,
        ty1,
        19.0 * k,
        Ink::Solid((255, 255, 255)),
        0.045,
    );
    let n = m.tabs.len().max(1);
    let label_font = font(Face::Semi, 13.0, k);
    let icon_font = font(Face::Icon, 15.0, k);
    let letter_font = font(Face::Semi, 14.0, k);
    let icon_w = 38.0 * k;
    let chosen_label = m
        .tabs
        .get(m.tab)
        .map(|t| t.label.clone())
        .unwrap_or_default();
    let label_w = g.width(&chosen_label, label_font) + 14.0 * k;
    // Tab i's left edge with the pill at `at` (a fraction between two tabs widens both).
    let room = tx1 - tx0 - 8.0 * k;
    let natural = icon_w * n as f32 + label_w;
    let squeeze = (room / natural).min(1.0);
    let widths: Vec<f32> = (0..n)
        .map(|i| {
            let near = (1.0 - (i as f32 - m.tab_at).abs()).clamp(0.0, 1.0);
            (icon_w + label_w * near) * squeeze
        })
        .collect();
    let mut lefts = Vec::with_capacity(n);
    let mut at = tx0 + 4.0 * k + (room - widths.iter().sum::<f32>()).max(0.0) / 2.0;
    for w in &widths {
        lefts.push(at);
        at += w;
    }
    // The pill, between the tabs it is between.
    let lo = (m.tab_at.floor() as usize).min(n - 1);
    let hi = (lo + 1).min(n - 1);
    let f = m.tab_at - lo as f32;
    let lerp = |a: f32, b: f32| a + (b - a) * f;
    let pl = lerp(lefts[lo], lefts[hi]);
    let pr = lerp(lefts[lo] + widths[lo], lefts[hi] + widths[hi]);
    px.shadow(
        pl,
        ty0 + 4.0 * k,
        pr,
        ty1 - 2.0 * k,
        15.0 * k,
        10.0 * k,
        0.45,
    );
    px.rrect(
        pl,
        ty0 + 3.0 * k,
        pr,
        ty1 - 3.0 * k,
        16.0 * k,
        Ink::Across(a0, a1, pl, pr),
        1.0,
    );
    px.rrect(
        pl,
        ty0 + 3.0 * k,
        pr,
        tmid,
        16.0 * k,
        Ink::Solid((255, 255, 255)),
        0.10,
    );
    for (i, t) in m.tabs.iter().enumerate() {
        let near = (1.0 - (i as f32 - m.tab_at).abs()).clamp(0.0, 1.0);
        let c = mix(WEAK, (255, 255, 255), near);
        let ix = lefts[i] + icon_w * squeeze / 2.0;
        if icons {
            px.text_center(
                g,
                ix + 2.0 * k,
                tmid,
                &t.icon.to_string(),
                icon_font,
                Ink::Solid(c),
                1.0,
            );
        } else {
            px.text_center(
                g,
                ix + 2.0 * k,
                tmid,
                &t.letter.to_string(),
                letter_font,
                Ink::Solid(c),
                1.0,
            );
        }
        if near > 0.02 && i == m.tab {
            px.clip_to(lefts[i], ty0, lefts[i] + widths[i], ty1);
            px.text(
                g,
                lefts[i] + icon_w * squeeze - 4.0 * k,
                tmid,
                &t.label,
                label_font,
                Ink::Solid((255, 255, 255)),
                near,
            );
            px.unclip();
        }
    }

    // The section's title.
    let sx = x0 + 20.0 * k;
    let smid = y0 + 150.0 * k;
    let shift = m.shift * 26.0 * k;
    let content_a = 1.0 - m.shift.abs();
    let title_font = font(Face::Semi, 17.0, k);
    let count_font = font(Face::Body, 12.0, k);
    px.text(
        g,
        sx + shift,
        smid,
        &m.title,
        title_font,
        Ink::Solid(TEXT),
        content_a,
    );
    px.text_right(
        g,
        x1 - 20.0 * k + shift,
        smid,
        &m.count,
        count_font,
        Ink::Solid(FAINT),
        content_a,
    );
    // Beside the page's name: its place among the pages and the keys that
    // turn the page (they stay put while the page's own text slides).
    let mut hx = sx + g.width(&m.title, title_font) + 10.0 * k;
    let room = x1 - 20.0 * k - g.width(&m.count, count_font) - 14.0 * k;
    if m.tabs.len() > 1 {
        let mut buf = [0u8; 7];
        let place = page_of(&mut buf, m.tab + 1, m.tabs.len());
        let pw = g.width(place, count_font);
        if hx + pw <= room {
            px.text(
                g,
                hx,
                smid + 1.0 * k,
                place,
                count_font,
                Ink::Solid(WEAK),
                1.0,
            );
            hx += pw + 12.0 * k;
        }
    }
    if let Some(h) = &m.page_hint {
        let cf = font(Face::Semi, 10.0, k);
        let need: f32 = h.keys.iter().map(|c| cap_w(g, c, cf, k) + 4.0 * k).sum();
        if hx + need <= room {
            for c in &h.keys {
                hx += draw_cap(px, g, c, hx, smid + 1.0 * k, cf, k) + 4.0 * k;
            }
        }
    }

    // The Home tab's card.
    let mut list_top = y0 + LIST_TOP * k;
    if let Some(card) = &m.card {
        draw_card(
            card,
            px,
            g,
            (
                x0 + EDGE * k + shift,
                list_top,
                x1 - EDGE * k + shift,
                list_top + CARD_H * k,
            ),
            k,
            m.accent,
            content_a,
        );
        list_top += (CARD_H + 4.0) * k;
    }
    let list_bottom = y0 + LIST_BOTTOM * k;

    // The rows, scrolled, the highlight gliding under them.
    let (lx0, lx1) = (x0 + EDGE * k, x1 - EDGE * k);
    px.clip_to(lx0 - 2.0 * k, list_top, lx1 + 2.0 * k, list_bottom);
    let row_y = |i: f32| list_top + (i - m.scroll) * ROW_STEP * k;
    if let Some(empty) = &m.empty {
        let lines = wrap(g, empty, font(Face::Body, 13.0, k), (W - 120.0) * k);
        let mut y = (list_top + list_bottom) / 2.0 - lines.len() as f32 * 10.0 * k;
        let (icon, icon_face) = match m.tabs.get(m.tab) {
            Some(t) if icons => (t.icon, Face::Icon),
            Some(t) => (t.letter, Face::Semi),
            None => ('i', Face::Semi),
        };
        let cx = (x0 + x1) / 2.0;
        px.disc(
            cx,
            y - 34.0 * k,
            22.0 * k,
            Ink::Across(a0, a1, cx - 22.0 * k, cx + 22.0 * k),
            0.14 * content_a,
        );
        px.text_center(
            g,
            cx,
            y - 34.0 * k,
            &icon.to_string(),
            font(icon_face, 20.0, k),
            Ink::Across(a0, a1, cx - 12.0 * k, cx + 12.0 * k),
            content_a,
        );
        for l in lines {
            px.text_center(
                g,
                (x0 + x1) / 2.0 + shift,
                y,
                &l,
                font(Face::Body, 13.0, k),
                Ink::Solid(WEAK),
                content_a,
            );
            y += 20.0 * k;
        }
    }
    if !m.rows.is_empty() {
        // It reaches towards the row it is gliding to, and comes in with the rows.
        let (top, bottom) = highlight_span(m.sel_at, m.sel, m.motion);
        let (hy, hb) = (row_y(top), row_y(bottom) + ROW_H * k);
        let ha = content_a * row_reveal(m.open, (m.sel_at - m.scroll).max(0.0) as usize);
        px.shadow(
            lx0,
            hy + 2.0 * k,
            lx1,
            hb,
            11.0 * k,
            9.0 * k,
            0.30 * ha,
        );
        px.rrect(
            lx0,
            hy,
            lx1,
            hb,
            11.0 * k,
            Ink::Solid((255, 255, 255)),
            0.075 * ha,
        );
        px.rrect_line(
            lx0,
            hy,
            lx1,
            hb,
            11.0 * k,
            1.0,
            Ink::Across(mix(a0, (255, 255, 255), 0.2), (255, 255, 255), lx0, lx1),
            0.10 * ha,
        );
        px.rrect(
            lx0 + 5.0 * k,
            hy + 10.0 * k,
            lx0 + 8.5 * k,
            hb - 10.0 * k,
            2.0 * k,
            Ink::Down(a0, a1, hy, hb),
            ha,
        );
    }
    let label_font = font(Face::Body, 14.0, k);
    let value_font = font(Face::Semi, 13.0, k);
    let first = m.scroll.floor().max(0.0) as usize;
    let last = (m.scroll + visible_rows(m.card.is_some()) as f32 + 1.0).ceil() as usize;
    for (i, r) in m
        .rows
        .iter()
        .enumerate()
        .take(last.min(m.rows.len()))
        .skip(first)
    {
        // The rows follow the panel in, one after the other.
        let reveal = row_reveal(m.open, i - first);
        let content_a = content_a * reveal;
        let ry = row_y(i as f32) + (1.0 - reveal) * 10.0 * k;
        let mid = ry + ROW_H * k / 2.0;
        let chosen = i == m.sel;
        let near = (1.0 - (i as f32 - m.sel_at).abs()).clamp(0.0, 1.0);
        let a = content_a * if r.dim { 0.45 } else { 1.0 };
        let lx = lx0 + INSET * k + near * 3.0 * k + shift;
        if r.control == Control::Header {
            px.text(
                g,
                lx - 4.0 * k,
                mid + 4.0 * k,
                &r.label.to_uppercase(),
                font(Face::Semi, 11.0, k),
                Ink::Across(a0, a1, lx, lx + 160.0 * k),
                content_a,
            );
            if !r.value.is_empty() {
                px.text_right(
                    g,
                    lx1 - (INSET - 4.0) * k + shift,
                    mid + 4.0 * k,
                    &r.value,
                    font(Face::Body, 11.0, k),
                    Ink::Solid(FAINT),
                    content_a,
                );
            }
            continue;
        }
        let mut label_x = lx;
        if r.star {
            let star = if icons { "\u{E735}" } else { "*" };
            px.text(
                g,
                label_x,
                mid,
                star,
                font(Face::Icon, 11.0, k),
                Ink::Across(a0, a1, label_x, label_x + 12.0 * k),
                a,
            );
            label_x += 17.0 * k;
        }
        if r.warn {
            // A warning sign: an amber disc with a mark in it.
            let cx = label_x + 7.0 * k;
            px.disc(cx, mid, 7.5 * k, Ink::Solid(WARN), 0.22 * a);
            px.text_center(g, cx, mid, "!", font(Face::Semi, 11.0, k), Ink::Solid(WARN), a);
            label_x += 21.0 * k;
        }
        let right = lx1 - (INSET - 4.0) * k + shift;
        // The control first: what it leaves is the label's.
        let control_w = match &r.control {
            Control::Switch => {
                let (sw, sh) = (38.0 * k, 21.0 * k);
                let (sl, st) = (right - sw, mid - sh / 2.0);
                let on = r.knob;
                px.rrect(
                    sl,
                    st,
                    right,
                    st + sh,
                    sh / 2.0,
                    Ink::Solid((255, 255, 255)),
                    0.12 * a * (1.0 - on),
                );
                px.rrect(
                    sl,
                    st,
                    right,
                    st + sh,
                    sh / 2.0,
                    Ink::Across(a0, a1, sl, right),
                    a * on,
                );
                let kx = sl + sh / 2.0 + (sw - sh) * on;
                px.disc(kx, mid + 1.0 * k, 8.5 * k, Ink::Solid((0, 0, 0)), 0.25 * a);
                px.disc(kx, mid, 7.5 * k, Ink::Solid((255, 255, 255)), a);
                sw + 10.0 * k
            }
            Control::Choice { n, at, slider } => {
                let vw = 128.0 * k;
                let vl = right - vw;
                let value_c = mix(if chosen { TEXT } else { SOFT }, mix(a0, a1, 0.5), r.flash);
                if chosen && !r.dim {
                    px.chevron(
                        vl + 6.0 * k,
                        mid,
                        10.0 * k,
                        false,
                        Ink::Solid(if *at > 0 || !*slider { SOFT } else { FAINT }),
                        a * near,
                    );
                    px.chevron(
                        right - 4.0 * k,
                        mid,
                        10.0 * k,
                        true,
                        Ink::Solid(if *at + 1 < *n || !*slider {
                            SOFT
                        } else {
                            FAINT
                        }),
                        a * near,
                    );
                }
                let text = fitted(g, &r.value, value_font, vw - 30.0 * k);
                // A value that just changed ticks up into its place.
                let (drop, solid) = value_tick(r.flash, m.motion);
                px.text_center(
                    g,
                    vl + vw / 2.0,
                    mid + drop * k,
                    &text,
                    value_font,
                    Ink::Solid(value_c),
                    a * solid,
                );
                let mut used = vw + 8.0 * k;
                if *slider && *n > 2 {
                    let (bw, bh) = (74.0 * k, 4.0 * k);
                    let br = vl - 6.0 * k;
                    let bl = br - bw;
                    px.rrect(
                        bl,
                        mid - bh / 2.0,
                        br,
                        mid + bh / 2.0,
                        bh / 2.0,
                        Ink::Solid((255, 255, 255)),
                        0.10 * a,
                    );
                    let fx = bl + bw * r.fill;
                    px.rrect(
                        bl,
                        mid - bh / 2.0,
                        fx.max(bl + bh),
                        mid + bh / 2.0,
                        bh / 2.0,
                        Ink::Across(a0, a1, bl, br),
                        a,
                    );
                    px.disc(
                        fx,
                        mid,
                        6.0 * k * if chosen { 1.0 } else { 0.8 },
                        Ink::Solid((255, 255, 255)),
                        a,
                    );
                    used += bw + 8.0 * k;
                } else if !*slider && *n > 2 && *n <= 8 && chosen {
                    // Dots: which of a few values it is.
                    let step = 8.0 * k;
                    let dl = vl - 6.0 * k - step * (*n as f32 - 1.0);
                    for d in 0..*n {
                        let on = d == *at;
                        px.disc(
                            dl + step * d as f32,
                            mid,
                            if on { 3.0 } else { 2.2 } * k,
                            if on {
                                Ink::Across(a0, a1, dl, vl)
                            } else {
                                Ink::Solid(FAINT)
                            },
                            a,
                        );
                    }
                    used += step * *n as f32 + 4.0 * k;
                }
                used
            }
            Control::Button => {
                let text = if r.value.is_empty() {
                    "Open".to_owned()
                } else {
                    r.value.clone()
                };
                let tw = g.width(&text, value_font);
                let bw = tw + 34.0 * k;
                let bl = right - bw;
                let (bt, bb) = (mid - 13.0 * k, mid + 13.0 * k);
                if chosen {
                    px.rrect(
                        bl,
                        bt,
                        right,
                        bb,
                        13.0 * k,
                        Ink::Across(a0, a1, bl, right),
                        a,
                    );
                } else {
                    px.rrect(
                        bl,
                        bt,
                        right,
                        bb,
                        13.0 * k,
                        Ink::Solid((255, 255, 255)),
                        0.08 * a,
                    );
                }
                px.text(
                    g,
                    bl + 13.0 * k,
                    mid,
                    &text,
                    value_font,
                    Ink::Solid(if chosen { (255, 255, 255) } else { SOFT }),
                    a,
                );
                px.chevron(
                    right - 12.0 * k,
                    mid,
                    8.0 * k,
                    true,
                    Ink::Solid(if chosen { (255, 255, 255) } else { WEAK }),
                    a,
                );
                bw + 10.0 * k
            }
            Control::Info => {
                let tw = g.width(&r.value, value_font).min(220.0 * k);
                let text = fitted(g, &r.value, value_font, 220.0 * k);
                px.text_right(g, right, mid, &text, value_font, Ink::Solid(SOFT), a);
                tw + 10.0 * k
            }
            Control::Header => 0.0,
        };
        let mut room = right - control_w - label_x - 6.0 * k;
        if r.pending {
            room -= 62.0 * k;
        }
        let label = fitted(g, &r.label, label_font, room.max(20.0 * k));
        let lc = if chosen {
            (255, 255, 255)
        } else {
            mix(SOFT, TEXT, near)
        };
        px.text(g, label_x, mid, &label, label_font, Ink::Solid(lc), a);
        if r.pending {
            let bx = label_x + g.width(&label, label_font) + 8.0 * k;
            let t = "RESTART";
            let bf = font(Face::Semi, 9.0, k);
            let bw = g.width(t, bf) + 12.0 * k;
            px.rrect(
                bx,
                mid - 8.0 * k,
                bx + bw,
                mid + 8.0 * k,
                8.0 * k,
                Ink::Solid(WARN),
                0.16 * a,
            );
            px.text(g, bx + 6.0 * k, mid, t, bf, Ink::Solid(WARN), a);
        }
    }
    px.unclip();
    // The list fades under its edges when there is more above or below.
    let rows_shown = visible_rows(m.card.is_some()) as f32;
    let fade_h = 22.0 * k;
    if m.scroll > 0.01 {
        fade_edge(
            px,
            x0,
            x1,
            list_top,
            fade_h,
            true,
            fade_bg(m.theme, (list_top - y0) / k),
            m.opacity,
        );
    }
    if m.scroll + rows_shown < m.rows.len() as f32 - 0.01 {
        fade_edge(
            px,
            x0,
            x1,
            list_bottom - fade_h,
            fade_h,
            false,
            fade_bg(m.theme, LIST_BOTTOM),
            m.opacity,
        );
    }
    // The scroll bar, when the list is longer than its room.
    if m.rows.len() as f32 > rows_shown {
        let track = list_bottom - list_top;
        let thumb = (track * rows_shown / m.rows.len() as f32).max(24.0 * k);
        let at = (m.scroll / (m.rows.len() as f32 - rows_shown)).clamp(0.0, 1.0) * (track - thumb);
        let bx = x1 - 7.0 * k;
        px.rrect(
            bx,
            list_top,
            bx + 3.0 * k,
            list_bottom,
            1.5 * k,
            Ink::Solid((255, 255, 255)),
            0.04,
        );
        px.rrect(
            bx,
            list_top + at,
            bx + 3.0 * k,
            list_top + at + thumb,
            1.5 * k,
            Ink::Down(a0, a1, list_top + at, list_top + at + thumb),
            0.8,
        );
    }

    // The description of the chosen row (of the tab, with none).
    if m.rows
        .get(m.sel)
        .is_none_or(|r| r.control == Control::Header)
        && let Some(t) = m.tabs.get(m.tab)
    {
        let (dx0, dx1) = (x0 + (EDGE + INSET) * k, x1 - (EDGE + INSET - 4.0) * k);
        let bmid = y0 + (H - 128.0) * k;
        px.text(
            g,
            dx0,
            bmid,
            &t.label,
            font(Face::Semi, 13.0, k),
            Ink::Solid(TEXT),
            1.0,
        );
        let body = font(Face::Body, 12.0, k);
        let mut y = bmid + 21.0 * k;
        for l in wrap(g, &t.about, body, dx1 - dx0).into_iter().take(4) {
            px.text(g, dx0, y, &l, body, Ink::Solid(SOFT), 1.0);
            y += 16.0 * k;
        }
    }
    if let Some(r) = m.rows.get(m.sel).filter(|r| r.control != Control::Header) {
        let (dx0, dx1) = (x0 + (EDGE + INSET) * k, x1 - (EDGE + INSET - 4.0) * k);
        let dtop = y0 + (H - 148.0) * k;
        let (badge, bc) = if r.dim {
            ("LOCKED", FAINT)
        } else if r.control == Control::Button {
            ("ACTION", mix(a0, a1, 0.5))
        } else if r.control == Control::Info {
            ("INFO", SOFT)
        } else if r.pending {
            ("AFTER RESTART", WARN)
        } else if r.live {
            ("INSTANT", GOOD)
        } else {
            ("NEXT START", WARN)
        };
        let bf = font(Face::Semi, 9.5, k);
        let bw = g.width(badge, bf) + 14.0 * k;
        let bmid = dtop + 20.0 * k;
        px.rrect(
            dx1 - bw,
            bmid - 9.0 * k,
            dx1,
            bmid + 9.0 * k,
            9.0 * k,
            Ink::Solid(bc),
            0.16,
        );
        px.text_center(g, dx1 - bw / 2.0, bmid, badge, bf, Ink::Solid(bc), 1.0);
        let title_font = font(Face::Semi, 13.0, k);
        let title = fitted(g, &r.label, title_font, dx1 - dx0 - bw - 12.0 * k);
        px.text(g, dx0, bmid, &title, title_font, Ink::Solid(TEXT), 1.0);
        let body = font(Face::Body, 12.0, k);
        let mut text = r.about.clone();
        if text.trim().is_empty() {
            text = r.notes.first().cloned().unwrap_or_default();
        }
        let mut lines = wrap(g, &text, body, dx1 - dx0);
        let max = if r.notes.is_empty() || r.about.trim().is_empty() {
            4
        } else {
            3
        };
        if lines.len() > max {
            lines.truncate(max);
            let lastl = lines.pop().unwrap_or_default();
            lines.push(fitted(g, &(lastl + " …"), body, dx1 - dx0));
        }
        let mut y = bmid + 21.0 * k;
        for l in &lines {
            px.text(g, dx0, y, l, body, Ink::Solid(SOFT), 1.0);
            y += 16.0 * k;
        }
        if max == 3
            && let Some(n) = r.notes.first()
        {
            let n = fitted(g, n, font(Face::Body, 11.0, k), dx1 - dx0);
            px.text(
                g,
                dx0,
                y + 1.0 * k,
                &n,
                font(Face::Body, 11.0, k),
                Ink::Solid(WEAK),
                1.0,
            );
        }
    }

    // The footer's key hints, as many as fit.
    if !m.hints.is_empty() {
        let fy = y0 + (H - 28.0) * k;
        let hf = font(Face::Body, 11.0, k);
        let cf = font(Face::Semi, 10.0, k);
        let mut widths = Vec::new();
        for h in &m.hints {
            let caps: f32 = h.keys.iter().map(|c| cap_w(g, c, cf, k) + 4.0 * k).sum();
            widths.push(caps + g.width(&h.label, hf) + 4.0 * k);
        }
        let gap = 14.0 * k;
        let room = (W - 40.0) * k;
        let mut count = m.hints.len();
        while count > 1 && widths[..count].iter().sum::<f32>() + gap * (count - 1) as f32 > room {
            count -= 1;
        }
        let total = widths[..count].iter().sum::<f32>() + gap * (count - 1) as f32;
        let mut x = (x0 + x1) / 2.0 - total / 2.0;
        for h in &m.hints[..count] {
            for c in &h.keys {
                x += draw_cap(px, g, c, x, fy, cf, k) + 4.0 * k;
            }
            px.text(g, x, fy, &h.label, hf, Ink::Solid(WEAK), 1.0);
            x += g.width(&h.label, hf) + 4.0 * k + gap;
        }
    }

    // Toasts, above the description, the newest lowest.
    let mut ty = y0 + (H - 172.0) * k;
    for t in m.toasts.iter().rev() {
        let e = ease_out(t.shown);
        if e <= 0.01 {
            continue;
        }
        let tf = font(Face::Semi, 12.0, k);
        let text = fitted(g, &t.text, tf, (W - 110.0) * k);
        let tw = g.width(&text, tf) + 48.0 * k;
        let cx = (x0 + x1) / 2.0;
        let mid = ty + (1.0 - e) * 14.0 * k;
        let (l, r) = (cx - tw / 2.0, cx + tw / 2.0);
        let (c, icon, letter) = match t.kind {
            ToastKind::Done => (GOOD, '\u{E73E}', '✓'),
            ToastKind::Later => (WARN, '\u{E72C}', '↻'),
            ToastKind::Info => (mix(a0, a1, 0.5), '\u{E946}', 'i'),
            ToastKind::Warn => (BAD, '\u{E7BA}', '!'),
        };
        px.shadow(
            l,
            mid - 15.0 * k,
            r,
            mid + 17.0 * k,
            16.0 * k,
            12.0 * k,
            0.5 * e,
        );
        px.rrect(
            l,
            mid - 16.0 * k,
            r,
            mid + 16.0 * k,
            16.0 * k,
            Ink::Solid((30, 33, 46)),
            0.97 * e,
        );
        px.rrect_line(
            l,
            mid - 16.0 * k,
            r,
            mid + 16.0 * k,
            16.0 * k,
            1.0,
            Ink::Solid(c),
            0.35 * e,
        );
        let ic = if icons {
            icon.to_string()
        } else {
            letter.to_string()
        };
        px.text_center(
            g,
            l + 19.0 * k,
            mid,
            &ic,
            font(if icons { Face::Icon } else { Face::Semi }, 12.0, k),
            Ink::Solid(c),
            e,
        );
        px.text(g, l + 34.0 * k, mid, &text, tf, Ink::Solid(TEXT), e);
        ty -= 40.0 * k * e;
    }
}

/// The glass's colour at `y` reference pixels down the panel (to fade the list's edges into).
fn fade_bg(theme: Theme, y: f32) -> Rgb {
    let (top, bottom) = theme.glass();
    mix(top, bottom, y / H)
}

/// The glass's colour over the list's edge, solid at the edge, gone `h` in.
fn fade_edge(px: &mut Px, x0: f32, x1: f32, y: f32, h: f32, top: bool, c: Rgb, opacity: f32) {
    let rows = h.ceil() as i32;
    for i in 0..rows {
        let t = (i as f32 + 0.5) / h;
        let a = if top { 1.0 - t } else { t };
        px.rrect(
            x0 + 2.0,
            y + i as f32,
            x1 - 10.0,
            y + i as f32 + 1.0,
            0.0,
            Ink::Solid(c),
            a * a * opacity.max(0.85),
        );
    }
}

fn cap_w<G: Glyphs>(g: &mut Cached<G>, c: &Cap, f: Font, k: f32) -> f32 {
    match c {
        Cap::Key(t) => (g.width(t, f) + 10.0 * k).max(18.0 * k),
        Cap::Face(_) => 17.0 * k,
    }
}

fn draw_cap<G: Glyphs>(
    px: &mut Px,
    g: &mut Cached<G>,
    c: &Cap,
    x: f32,
    mid: f32,
    f: Font,
    k: f32,
) -> f32 {
    let w = cap_w(g, c, f, k);
    match c {
        Cap::Key(t) => {
            px.rrect(
                x,
                mid - 9.0 * k,
                x + w,
                mid + 9.0 * k,
                5.0 * k,
                Ink::Solid((255, 255, 255)),
                0.08,
            );
            px.rrect_line(
                x,
                mid - 9.0 * k,
                x + w,
                mid + 9.0 * k,
                5.0 * k,
                1.0,
                Ink::Solid((255, 255, 255)),
                0.12,
            );
            px.rrect(
                x + 1.0,
                mid + 7.0 * k,
                x + w - 1.0,
                mid + 9.0 * k,
                2.0 * k,
                Ink::Solid((0, 0, 0)),
                0.25,
            );
            px.text_center(g, x + w / 2.0, mid - 0.5 * k, t, f, Ink::Solid(TEXT), 1.0);
        }
        Cap::Face(b) => {
            let (c, letter) = face_button(*b);
            let (cx, r) = (x + w / 2.0, 8.5 * k);
            px.disc(cx, mid, r, Ink::Solid((40, 44, 58)), 1.0);
            px.ring(cx, mid, r - 0.5 * k, 1.0 * k, Ink::Solid(c), 0.6);
            let s = 3.6 * k;
            match b {
                FaceButton::Cross => {
                    px.line(
                        (cx - s, mid - s),
                        (cx + s, mid + s),
                        1.5 * k,
                        Ink::Solid(c),
                        1.0,
                    );
                    px.line(
                        (cx - s, mid + s),
                        (cx + s, mid - s),
                        1.5 * k,
                        Ink::Solid(c),
                        1.0,
                    );
                }
                FaceButton::Circle => px.ring(cx, mid, s, 1.5 * k, Ink::Solid(c), 1.0),
                FaceButton::Square => px.rrect_line(
                    cx - s,
                    mid - s,
                    cx + s,
                    mid + s,
                    0.5 * k,
                    1.5 * k,
                    Ink::Solid(c),
                    1.0,
                ),
                FaceButton::Triangle => {
                    let (t, l, r2) = (
                        (cx, mid - s * 1.05),
                        (cx - s * 1.1, mid + s * 0.8),
                        (cx + s * 1.1, mid + s * 0.8),
                    );
                    px.line(t, l, 1.4 * k, Ink::Solid(c), 1.0);
                    px.line(l, r2, 1.4 * k, Ink::Solid(c), 1.0);
                    px.line(r2, t, 1.4 * k, Ink::Solid(c), 1.0);
                }
                _ => px.text_center(
                    g,
                    cx,
                    mid,
                    letter,
                    font(Face::Semi, 10.0, k),
                    Ink::Solid(c),
                    1.0,
                ),
            }
        }
    }
    w
}

fn draw_card<G: Glyphs>(
    card: &Card,
    px: &mut Px,
    g: &mut Cached<G>,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    k: f32,
    (a0, a1): (Rgb, Rgb),
    a: f32,
) {
    px.rrect(
        x0,
        y0,
        x1,
        y1,
        14.0 * k,
        Ink::Across(mix(a0, BG_TOP, 0.82), mix(a1, BG_TOP, 0.9), x0, x1),
        a,
    );
    px.rrect_line(
        x0,
        y0,
        x1,
        y1,
        14.0 * k,
        1.0,
        Ink::Across(a0, a1, x0, x1),
        0.25 * a,
    );
    // The big figure.
    let fps = card
        .fps
        .map_or_else(|| "—".to_owned(), |f| format!("{}", f.round() as u32));
    let big = font(Face::Title, 34.0, k);
    px.text(
        g,
        x0 + 18.0 * k,
        y0 + 34.0 * k,
        &fps,
        big,
        Ink::Solid((255, 255, 255)),
        a,
    );
    let bw = g.width(&fps, big);
    px.text(
        g,
        x0 + 22.0 * k + bw,
        y0 + 40.0 * k,
        "FPS",
        font(Face::Semi, 11.0, k),
        Ink::Solid(SOFT),
        a,
    );
    let ms = card.fps.filter(|&f| f > 0.5).map_or_else(
        || "frame time —".to_owned(),
        |f| format!("{:.1} ms a frame", 1000.0 / f),
    );
    px.text(
        g,
        x0 + 18.0 * k,
        y0 + 62.0 * k,
        &ms,
        font(Face::Body, 11.0, k),
        Ink::Solid(WEAK),
        a,
    );
    // The sparkline of the last half minute.
    let (sx0, sx1) = (x0 + 130.0 * k, x0 + 290.0 * k);
    let (sy0, sy1) = (y0 + 16.0 * k, y1 - 16.0 * k);
    if card.history.len() >= 2 {
        let top = card.history.iter().copied().fold(30.0f32, f32::max) * 1.1;
        let n = card.history.len();
        let pt = |i: usize| {
            let v = card.history[i].clamp(0.0, top);
            (
                sx0 + (sx1 - sx0) * i as f32 / (n - 1) as f32,
                sy1 - (sy1 - sy0) * v / top,
            )
        };
        // The 60 line.
        if top > 60.0 {
            let y = sy1 - (sy1 - sy0) * 60.0 / top;
            let mut x = sx0;
            while x < sx1 {
                px.rrect(
                    x,
                    y,
                    (x + 4.0 * k).min(sx1),
                    y + 1.0,
                    0.0,
                    Ink::Solid((255, 255, 255)),
                    0.12 * a,
                );
                x += 8.0 * k;
            }
        }
        for i in 1..n {
            px.line(pt(i - 1), pt(i), 2.0 * k, Ink::Across(a0, a1, sx0, sx1), a);
        }
        let (lx, ly) = pt(n - 1);
        px.disc(lx, ly, 6.0 * k, Ink::Solid(a1), 0.25 * a);
        px.disc(lx, ly, 3.0 * k, Ink::Solid((255, 255, 255)), a);
    } else {
        px.text_center(
            g,
            (sx0 + sx1) / 2.0,
            (sy0 + sy1) / 2.0,
            "measuring…",
            font(Face::Body, 11.0, k),
            Ink::Solid(FAINT),
            a,
        );
    }
    // The lines at the right.
    let lf = font(Face::Body, 11.0, k);
    let vf = font(Face::Semi, 11.0, k);
    // Four lines (with ray tracing) sit closer to fit the card's height.
    let (first, step) = if card.lines.len() > 3 { (13.0, 18.0) } else { (20.0, 22.0) };
    let mut y = y0 + first * k;
    for (l, v) in card.lines.iter().take(4) {
        px.text(g, x0 + 306.0 * k, y, l, lf, Ink::Solid(WEAK), a);
        let lw = g.width(l, lf);
        let v = fitted(g, v, vf, x1 - x0 - 306.0 * k - 18.0 * k - lw - 8.0 * k);
        px.text_right(g, x1 - 16.0 * k, y, &v, vf, Ink::Solid(TEXT), a);
        y += step * k;
    }
}

/// A picture of the toasts alone (the menu closed): straight RGBA, its size.
pub(super) fn paint_toasts<G: Glyphs>(
    toasts: &[ToastView],
    k: f32,
    accent: (Rgb, Rgb),
    g: &mut Cached<G>,
) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    let shown: Vec<&ToastView> = toasts.iter().filter(|t| t.shown > 0.01).collect();
    if shown.is_empty() {
        return None;
    }
    let tf = font(Face::Semi, 13.0, k);
    let widths: Vec<f32> = shown
        .iter()
        .map(|t| g.width(&t.text, tf).min(560.0 * k) + 66.0 * k)
        .collect();
    let w = widths.iter().copied().fold(0.0, f32::max) + 2.0 * PAD * k;
    let h = shown.len() as f32 * 44.0 * k + 2.0 * PAD * k;
    let mut px = Px::new(w.ceil() as u32, h.ceil() as u32);
    let icons = g.glyphs.icons();
    let mut y = PAD * k + 18.0 * k;
    for (t, tw) in shown.iter().zip(&widths) {
        let e = ease_out(t.shown);
        let cx = w / 2.0;
        let mid = y - (1.0 - e) * 12.0 * k;
        let (l, r) = (cx - tw / 2.0, cx + tw / 2.0);
        let (c, icon, letter) = match t.kind {
            ToastKind::Done => (GOOD, '\u{E73E}', '✓'),
            ToastKind::Later => (WARN, '\u{E72C}', '↻'),
            ToastKind::Info => (mix(accent.0, accent.1, 0.5), '\u{E946}', 'i'),
            ToastKind::Warn => (BAD, '\u{E7BA}', '!'),
        };
        px.shadow(
            l,
            mid - 16.0 * k,
            r,
            mid + 19.0 * k,
            18.0 * k,
            14.0 * k,
            0.55 * e,
        );
        px.rrect(
            l,
            mid - 18.0 * k,
            r,
            mid + 18.0 * k,
            18.0 * k,
            Ink::Down((30, 33, 46), (20, 22, 31), mid - 18.0 * k, mid + 18.0 * k),
            0.96 * e,
        );
        px.rrect_line(
            l,
            mid - 18.0 * k,
            r,
            mid + 18.0 * k,
            18.0 * k,
            1.0,
            Ink::Across(accent.0, accent.1, l, r),
            0.45 * e,
        );
        let ic = if icons {
            icon.to_string()
        } else {
            letter.to_string()
        };
        px.text_center(
            g,
            l + 22.0 * k,
            mid,
            &ic,
            font(if icons { Face::Icon } else { Face::Semi }, 13.0, k),
            Ink::Solid(c),
            e,
        );
        let text = fitted(g, &t.text, tf, *tw - 66.0 * k);
        px.text(g, l + 40.0 * k, mid, &text, tf, Ink::Solid(TEXT), e);
        y += 44.0 * k;
    }
    Some((px.w as u32, px.h as u32, px.finish(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters as solid boxes, 0.6 of the size wide each.
    struct Boxes;

    impl Glyphs for Boxes {
        fn width(&mut self, text: &str, font: Font) -> f32 {
            text.chars().count() as f32 * font.px as f32 * 0.6
        }
        fn mask(&mut self, text: &str, font: Font) -> Option<Mask> {
            let w = self.width(text, font).ceil() as usize;
            let h = font.px as usize;
            Some(Mask {
                w,
                h,
                center: h as f32 / 2.0,
                cov: vec![255; w * h],
            })
        }
        fn icons(&mut self) -> bool {
            false
        }
    }

    fn row(label: &str, control: Control) -> RowView {
        RowView {
            label: label.into(),
            value: "On".into(),
            control,
            dim: false,
            pending: false,
            live: true,
            star: false,
            warn: false,
            knob: 1.0,
            fill: 0.5,
            flash: 0.0,
            about: "What it does.".into(),
            notes: vec![],
        }
    }

    fn model() -> Model {
        Model {
            theme: Theme::Engine,
            k: 1.0,
            accent: ((255, 46, 99), (255, 138, 0)),
            opacity: 0.94,
            side: 0,
            open: 1.0,
            tabs: vec![
                TabView {
                    icon: 'a',
                    letter: 'H',
                    label: "Home".into(),
                    about: "The most used.".into(),
                },
                TabView {
                    icon: 'b',
                    letter: 'V',
                    label: "Visuals".into(),
                    about: "The picture.".into(),
                },
            ],
            tab: 0,
            tab_at: 0.0,
            shift: 0.0,
            title: "Home".into(),
            count: "3 settings".into(),
            rows: vec![
                row(
                    "Frame rate",
                    Control::Choice {
                        n: 5,
                        at: 2,
                        slider: true,
                    },
                ),
                row("Motion blur", Control::Switch),
                row("Open F10", Control::Button),
            ],
            sel: 1,
            sel_at: 1.0,
            scroll: 0.0,
            chips: Some(Chips {
                fps: Some(144),
                gpu: Some(71),
            }),
            card: None,
            empty: None,
            hints: vec![Hint {
                keys: vec![Cap::Key("F11".into())],
                label: "Close".into(),
            }],
            page_hint: Some(Hint {
                keys: vec![Cap::Key("Q".into()), Cap::Key("E".into())],
                label: "Tabs".into(),
            }),
            motion: true,
            toasts: vec![ToastView {
                text: "Saved".into(),
                kind: ToastKind::Done,
                shown: 1.0,
            }],
            version: "v2".into(),
        }
    }

    /// A picture over a backdrop like a game's frame, as a PNG.
    #[cfg(windows)]
    fn png_over_backdrop(w: u32, h: u32, px: &[[u8; 4]]) -> Vec<u8> {
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for (i, p) in px.iter().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            // Sky into road, with a few bright bands.
            let t = y as f32 / h as f32;
            let band = if (x / 48 + y / 48) % 2 == 0 { 10.0 } else { 0.0 };
            let bg = [90.0 + 60.0 * (1.0 - t) + band, 110.0 + 30.0 * (1.0 - t) + band, 150.0 - 70.0 * t + band];
            let a = f32::from(p[3]) / 255.0;
            for c in 0..3 {
                rgb.push((bg[c] * (1.0 - a) + f32::from(p[c]) * a).round().clamp(0.0, 255.0) as u8);
            }
        }
        larp_core::png::encode_rgb8(w, h, &rgb).expect("a PNG")
    }

    /// The two menus drawn with this machine's fonts at a few moments of
    /// their motion, written as PNGs into the folder named by
    /// `LARPCITY_PREVIEW_GG_OUT` (the temp folder's `gg-preview` without
    /// it), to look at them:
    /// `cargo test -p larp-hle -- --ignored sample_menus`.
    #[cfg(windows)]
    #[test]
    #[ignore = "writes pictures to look at"]
    fn sample_menus() {
        let dir = std::env::var_os("LARPCITY_PREVIEW_GG_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("gg-preview"));
        std::fs::create_dir_all(&dir).unwrap();
        let Some(gdi) = super::super::gdi::Gdi::new(false) else {
            panic!("no GDI device context");
        };
        let mut g = Cached::new(gdi);
        let tab = |letter: char, label: &str| TabView {
            icon: letter,
            letter,
            label: label.into(),
            about: format!("What {label} holds."),
        };
        let mut engine = model();
        engine.tabs = ["Home", "Display", "Visuals", "Frame gen", "Overlay", "Favorites", "Menu"]
            .iter()
            .map(|l| tab(l.chars().next().unwrap(), l))
            .collect();
        engine.tab = 2;
        engine.tab_at = 2.0;
        engine.title = "Visuals".into();
        engine.count = "9 settings".into();
        let mut rows = Vec::new();
        for (label, control, value) in [
            ("Upscaler", Control::Choice { n: 4, at: 1, slider: false }, "FSR 4"),
            ("Sharpness", Control::Choice { n: 11, at: 6, slider: true }, "0.6"),
            ("Motion blur", Control::Switch, "Off"),
            ("Ray-traced reflections", Control::Switch, "On"),
            ("Shadow quality", Control::Choice { n: 4, at: 3, slider: false }, "Ultra"),
            ("Field of view", Control::Choice { n: 21, at: 12, slider: true }, "72"),
            ("Film grain", Control::Switch, "Off"),
            ("Open the F10 settings", Control::Button, "Open"),
            ("Graphics card", Control::Info, "Radeon RX 9070 XT"),
        ] {
            let mut r = row(label, control);
            r.value = value.into();
            r.knob = if value == "On" { 1.0 } else { 0.0 };
            rows.push(r);
        }
        rows[4].pending = true;
        rows[1].star = true;
        engine.rows = rows;
        engine.sel = 1;
        engine.sel_at = 1.0;
        engine.toasts.clear();
        engine.hints = ["Move", "Change", "Default", "Pin", "Close"]
            .iter()
            .zip([&["↑", "↓"][..], &["←", "→"], &["Space"], &["F"], &["F11"]])
            .map(|(label, keys)| Hint {
                keys: keys.iter().map(|k| Cap::Key((*k).into())).collect(),
                label: (*label).into(),
            })
            .collect();

        let mut mods = engine.clone();
        mods.theme = Theme::Mod;
        mods.accent = ((168, 85, 247), (249, 115, 22));
        mods.side = 1;
        mods.tabs = ["Quick", "Player", "Vehicle", "Weapons", "Teleport", "World", "Fun", "Missions", "Photo", "Benchmark", "Addons", "Mods", "Settings"]
            .iter()
            .map(|l| tab(l.chars().next().unwrap(), l))
            .collect();
        mods.tab = 11;
        mods.tab_at = 11.0;
        mods.title = "Mods".into();
        mods.count = "1 change waits for the next start".into();
        let mut rows = Vec::new();
        let mut head = row("In your mods folder", Control::Header);
        head.value = "3 on  ·  1 off".into();
        rows.push(head);
        for (label, on, pending, warn) in [
            ("GG-Extras.asi", true, false, false),
            ("Kerosene.asi", true, false, false),
            ("PalmMenu.asi", false, true, true),
            ("nocrashcam.asi", true, false, false),
        ] {
            let mut r = row(label, Control::Switch);
            r.knob = if on { 1.0 } else { 0.0 };
            r.pending = pending;
            r.warn = warn;
            r.live = false;
            r.about = "On now, off at the next start. The launcher makes the change when the game has closed: a mod cannot be taken out of or put into a running game.".into();
            r.notes = vec!["On trial: 1 of 2 clean runs. A crash with it on turns it off.".into()];
            rows.push(r);
        }
        let mut head = row("Ready to add", Control::Header);
        head.value = "from the extras folder".into();
        rows.push(head);
        let mut add = row("Achievements.dll", Control::Button);
        add.value = "Add".into();
        add.live = false;
        rows.push(add);
        mods.rows = rows;
        mods.sel = 3;
        mods.sel_at = 3.0;
        mods.toasts = vec![ToastView {
            text: "PalmMenu.asi turns off at the next start".into(),
            kind: ToastKind::Later,
            shown: 1.0,
        }];
        mods.hints.last_mut().unwrap().keys = vec![Cap::Key("F9".into())];

        let mut shots: Vec<(String, Model)> = Vec::new();
        for (name, m) in [("engine", &engine), ("mod", &mods)] {
            shots.push((format!("{name}-open"), m.clone()));
            let mut opening = m.clone();
            opening.open = 0.45;
            shots.push((format!("{name}-opening"), opening));
            let mut sliding = m.clone();
            sliding.sel += 2;
            sliding.sel_at = m.sel_at + 0.8;
            sliding.rows[m.sel].flash = 0.7;
            shots.push((format!("{name}-moving"), sliding));
            let mut big = m.clone();
            big.k = 1.5;
            shots.push((format!("{name}-large"), big));
        }
        for (name, m) in &shots {
            let mut base = None;
            let (w, h, px) = paint(m, &mut g, &mut base);
            std::fs::write(dir.join(format!("{name}.png")), png_over_backdrop(w, h, &px)).unwrap();
        }
    }

    #[test]
    fn rows_follow_the_panel_in_one_after_the_other_and_all_are_in_once_it_is_open() {
        for slot in 0..20 {
            assert_eq!(row_reveal(1.0, slot), 1.0);
            assert_eq!(row_reveal(0.0, slot), 0.0);
            let mut was = 0.0;
            for step in 0..=20 {
                let r = row_reveal(step as f32 / 20.0, slot);
                assert!((0.0..=1.0).contains(&r) && r >= was, "slot {slot} step {step}");
                was = r;
            }
        }
        assert!(row_reveal(0.6, 0) > row_reveal(0.6, 3), "the first row leads");
        assert_eq!(row_reveal(0.6, 8), row_reveal(0.6, 30), "the delay has an end");
        assert!(row_reveal(0.97, 30) > 0.0, "the last rows still come in before the end");
    }

    #[test]
    fn the_highlight_reaches_towards_the_row_it_glides_to_and_rests_one_row_tall() {
        assert_eq!(highlight_span(2.0, 2, true), (2.0, 2.0));
        assert_eq!(highlight_span(2.01, 2, true), (2.01, 2.01));
        // Going down: the bottom leads. Going up: the top.
        let (top, bottom) = highlight_span(2.0, 3, true);
        assert_eq!(top, 2.0);
        assert!((bottom - 2.3).abs() < 1e-5);
        let (top, bottom) = highlight_span(3.0, 2, true);
        assert!((top - 2.7).abs() < 1e-5);
        assert_eq!(bottom, 3.0);
        // From the last row round to the first: never more than half a row.
        assert_eq!(highlight_span(11.0, 0, true), (10.5, 11.0));
        // With the animations off it is one row tall wherever it is.
        assert_eq!(highlight_span(2.4, 3, false), (2.4, 2.4));
    }

    #[test]
    fn a_changed_value_ticks_up_into_place_and_stays_put_without_motion() {
        assert_eq!(value_tick(0.0, true), (0.0, 1.0));
        assert_eq!(value_tick(1.0, true), (6.0, 0.3));
        assert_eq!(value_tick(0.6, true), (0.0, 1.0), "in place well before the glow ends");
        let mut was = (6.0, 0.3);
        for step in (0..=10).rev() {
            let now = value_tick(step as f32 / 10.0, true);
            assert!(now.0 <= was.0 && now.1 >= was.1);
            was = now;
        }
        for flash in [0.0, 0.5, 1.0] {
            assert_eq!(value_tick(flash, false), (0.0, 1.0));
        }
    }

    #[test]
    fn the_pages_place_is_written_without_a_string() {
        let mut buf = [0u8; 7];
        assert_eq!(page_of(&mut buf, 3, 7), "3 / 7");
        assert_eq!(page_of(&mut buf, 12, 13), "12 / 13");
        assert_eq!(page_of(&mut buf, 1, 1), "1 / 1");
        assert_eq!(page_of(&mut buf, 0, 0), "0 / 0");
        assert_eq!(page_of(&mut buf, 250, 1000), "99 / 99");
    }

    #[test]
    fn at_rest_the_picture_is_the_same_with_the_animations_on_or_off() {
        let mut m = model();
        let mut g = Cached::new(Boxes);
        let (mut base, mut base2) = (None, None);
        let (_, _, moving) = paint(&m, &mut g, &mut base);
        m.motion = false;
        let (_, _, still) = paint(&m, &mut g, &mut base2);
        assert!(moving == still);
        // Mid-way they differ only with motion: off, a change shows at once.
        m.sel_at = 0.4;
        m.rows[0].flash = 1.0;
        let (_, _, off) = paint(&m, &mut g, &mut base);
        m.motion = true;
        let (_, _, on) = paint(&m, &mut g, &mut base);
        assert!(on != off);
    }

    #[test]
    fn the_header_names_the_page_keys_only_when_they_are_given_and_fit() {
        let mut m = model();
        let mut g = Cached::new(Boxes);
        let mut base = None;
        let (_, _, with) = paint(&m, &mut g, &mut base);
        m.page_hint = None;
        let (_, _, without) = paint(&m, &mut g, &mut base);
        assert!(with != without);
        // A count as wide as the line leaves them no room: nothing is drawn over it.
        m.count = "x".repeat(60);
        let (_, _, crowded) = paint(&m, &mut g, &mut base);
        m.page_hint = model().page_hint;
        let (_, _, crowded_with) = paint(&m, &mut g, &mut base);
        assert!(crowded == crowded_with);
    }

    #[test]
    fn the_picture_is_the_panel_and_its_shadow_and_its_corners_are_clear() {
        let m = model();
        let mut g = Cached::new(Boxes);
        let mut base = None;
        let (w, h, px) = paint(&m, &mut g, &mut base);
        assert_eq!(
            (w, h),
            (
                ((W + 2.0 * PAD).round()) as u32,
                ((H + 2.0 * PAD).round()) as u32
            )
        );
        assert_eq!(px.len(), (w * h) as usize);
        // Outside the shadow nothing is drawn; the glass's middle is near solid.
        assert_eq!(px[0][3], 0);
        let mid = px[(h / 2 * w + w / 2) as usize];
        assert!(mid[3] > 200, "{mid:?}");
    }

    #[test]
    fn a_closed_menu_paints_nothing_visible_and_a_half_open_one_is_faded() {
        let mut m = model();
        let mut g = Cached::new(Boxes);
        let mut base = None;
        m.open = 0.0;
        let (_, _, px) = paint(&m, &mut g, &mut base);
        assert!(px.iter().all(|p| p[3] == 0));
        m.open = 0.5;
        let (w, h, half) = paint(&m, &mut g, &mut base);
        m.open = 1.0;
        let (_, _, full) = paint(&m, &mut g, &mut base);
        let i = (h / 2 * w + w / 2) as usize;
        assert!(half[i][3] < full[i][3]);
    }

    #[test]
    fn the_base_is_kept_until_the_size_or_the_accent_changes() {
        let mut m = model();
        let mut g = Cached::new(Boxes);
        let mut base = None;
        paint(&m, &mut g, &mut base);
        let first = base.as_ref().map(|b| b.key);
        m.sel = 0;
        paint(&m, &mut g, &mut base);
        assert_eq!(base.as_ref().map(|b| b.key), first);
        m.accent = ((124, 58, 237), (236, 72, 153));
        paint(&m, &mut g, &mut base);
        assert_ne!(base.as_ref().map(|b| b.key), first);
    }

    #[test]
    fn the_mod_theme_has_its_own_base_and_a_darker_glass_lit_at_the_bottom() {
        let mut m = model();
        let mut g = Cached::new(Boxes);
        let mut base = None;
        m.rows.clear();
        let (w, h, engine) = paint(&m, &mut g, &mut base);
        let first = base.as_ref().map(|b| b.key);
        m.theme = Theme::Mod;
        m.accent = ((168, 85, 247), (249, 115, 22));
        let (_, _, modded) = paint(&m, &mut g, &mut base);
        assert_ne!(base.as_ref().map(|b| b.key), first);
        // Down the glass's middle, below the rows: the GG Mod glass is darker.
        let at = |px: &[[u8; 4]], y: u32| px[(y * w + w / 2) as usize];
        let y = (PAD + 400.0) as u32;
        let lum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        assert!(lum(at(&modded, y)) < lum(at(&engine, y)), "{:?} {:?}", at(&modded, y), at(&engine, y));
        // Its bottom edge carries a line of the accent: orange-red more than blue.
        let edge = at(&modded, h - (PAD as u32) - 1);
        assert!(edge[0] > edge[2], "{edge:?}");
    }

    #[test]
    fn rows_fit_their_room() {
        assert_eq!(visible_rows(false), 9);
        assert_eq!(visible_rows(true), 7);
    }

    #[test]
    fn toasts_alone_make_a_small_picture_and_none_make_none() {
        let mut g = Cached::new(Boxes);
        assert!(paint_toasts(&[], 1.0, ((255, 0, 0), (0, 0, 255)), &mut g).is_none());
        let t = [ToastView {
            text: "GG Engine: press F11".into(),
            kind: ToastKind::Info,
            shown: 1.0,
        }];
        let (w, h, px) = paint_toasts(&t, 1.0, ((255, 0, 0), (0, 0, 255)), &mut g).unwrap();
        assert!(w < 800 && h < 120);
        assert_eq!(px.len(), (w * h) as usize);
        assert!(px.iter().any(|p| p[3] > 200));
    }

    #[test]
    fn straight_alpha_round_trips_a_solid_colour() {
        let mut p = Px::new(4, 4);
        p.rrect(0.0, 0.0, 4.0, 4.0, 0.0, Ink::Solid((200, 100, 50)), 0.5);
        let out = p.finish(1.0);
        assert_eq!(out[5], [200, 100, 50, 128]);
    }
}
