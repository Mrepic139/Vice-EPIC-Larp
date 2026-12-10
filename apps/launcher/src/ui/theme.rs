//! Colours, fonts and the painted gradients and glows the launcher's look
//! is made of.

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect,
    Stroke, TextureHandle, TextureOptions, Vec2, epaint::RectShape, pos2,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(10, 11, 16);
pub const PANEL: Color32 = Color32::from_rgb(14, 16, 23);
pub const CARD: Color32 = Color32::from_rgb(20, 23, 32);
pub const CARD_HI: Color32 = Color32::from_rgb(27, 31, 43);
pub const CARD_EDGE: Color32 = Color32::from_rgb(34, 39, 53);
pub const LINE: Color32 = Color32::from_rgb(28, 32, 44);
pub const TEXT: Color32 = Color32::from_rgb(236, 238, 244);
pub const SOFT: Color32 = Color32::from_rgb(178, 185, 201);
pub const WEAK: Color32 = Color32::from_rgb(124, 133, 153);
pub const FAINT: Color32 = Color32::from_rgb(78, 86, 105);
pub const ACCENT: Color32 = Color32::from_rgb(255, 46, 99);
pub const ACCENT_2: Color32 = Color32::from_rgb(255, 138, 0);
pub const VIOLET: Color32 = Color32::from_rgb(124, 58, 237);
pub const GOOD: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const BAD: Color32 = Color32::from_rgb(248, 81, 89);
pub const AMD_RED: Color32 = Color32::from_rgb(237, 28, 36);
pub const NVIDIA_GREEN: Color32 = Color32::from_rgb(118, 185, 0);
pub const INTEL_BLUE: Color32 = Color32::from_rgb(0, 113, 197);

const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";

/// Body text in the launcher's regular face.
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Labels and titles.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Headlines, the wordmark and the Play button.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// The faces Windows ships (Segoe UI and Consolas), read from the Fonts
/// folder at start so none are bundled; elsewhere (the preview) Inter and
/// JetBrains Mono when installed. Whatever is missing falls back to egui's
/// own fonts, so every family is always defined.
pub fn install_fonts(ctx: &egui::Context) {
    let windows = std::env::var_os("WINDIR")
        .map(|w| std::path::PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows\\Fonts"));
    let win = |name: &str| windows.join(name);
    let unix = std::path::PathBuf::from;
    let faces: [(&str, Vec<std::path::PathBuf>); 4] = [
        (
            "ui-regular",
            vec![
                win("segoeui.ttf"),
                unix("/usr/share/fonts/opentype/inter/Inter-Regular.otf"),
            ],
        ),
        (
            "ui-semibold",
            vec![
                win("seguisb.ttf"),
                unix("/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"),
            ],
        ),
        (
            "ui-bold",
            vec![
                win("segoeuib.ttf"),
                unix("/usr/share/fonts/opentype/inter/Inter-Bold.otf"),
            ],
        ),
        (
            "ui-mono",
            vec![
                win("CascadiaMono.ttf"),
                win("consola.ttf"),
                unix("/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf"),
            ],
        ),
    ];

    let mut fonts = FontDefinitions::default();
    let fallback_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut loaded = std::collections::HashMap::new();
    for (name, paths) in faces {
        if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            loaded.insert(name, ());
        }
    }
    let family = |first: &[&str], fallback: &[String]| -> Vec<String> {
        first
            .iter()
            .filter(|n| loaded.contains_key(*n))
            .map(|n| (*n).to_owned())
            .chain(fallback.iter().cloned())
            .collect()
    };
    fonts.families.insert(
        FontFamily::Proportional,
        family(&["ui-regular"], &fallback_prop),
    );
    fonts.families.insert(
        FontFamily::Name(SEMIBOLD.into()),
        family(&["ui-semibold", "ui-regular"], &fallback_prop),
    );
    fonts.families.insert(
        FontFamily::Name(BOLD.into()),
        family(&["ui-bold", "ui-semibold", "ui-regular"], &fallback_prop),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, family(&["ui-mono"], &fallback_mono));
    ctx.set_fonts(fonts);
}

/// egui's widgets in the launcher's colours.
pub fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD_HI;
    v.window_stroke = Stroke::new(1.0, CARD_EDGE);
    v.window_corner_radius = CornerRadius::same(12);
    v.window_shadow = egui::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = Color32::from_rgb(8, 9, 13);
    v.faint_bg_color = CARD;
    v.hyperlink_color = ACCENT_2;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    let radius = CornerRadius::same(9);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.fg_stroke = Stroke::new(1.0, SOFT);
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.corner_radius = radius;
    w.inactive.bg_fill = Color32::from_rgb(28, 32, 44);
    w.inactive.weak_bg_fill = Color32::from_rgb(28, 32, 44);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 52, 70));
    w.inactive.corner_radius = radius;
    w.hovered.bg_fill = Color32::from_rgb(36, 41, 56);
    w.hovered.weak_bg_fill = Color32::from_rgb(36, 41, 56);
    w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.75));
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = Color32::from_rgb(44, 50, 68);
    w.active.weak_bg_fill = Color32::from_rgb(44, 50, 68);
    w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;
    w.open.bg_fill = Color32::from_rgb(36, 41, 56);
    w.open.weak_bg_fill = Color32::from_rgb(36, 41, 56);
    w.open.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.75));
    w.open.corner_radius = radius;
    // Dark pinned, and both slots in the launcher's colours: `set_visuals`
    // fills only the system's theme, so Windows in light mode drew egui's
    // stock light combo boxes and text fields under the launcher's light text.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.combo_height = 320.0;
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating: true,
            ..egui::style::ScrollStyle::floating()
        };
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = 0.14;
        for (style, font) in [
            (egui::TextStyle::Body, regular(14.5)),
            (egui::TextStyle::Button, semibold(14.0)),
            (egui::TextStyle::Heading, bold(26.0)),
            (egui::TextStyle::Small, regular(11.5)),
            (egui::TextStyle::Monospace, mono(12.5)),
        ] {
            s.text_styles.insert(style, font);
        }
    });
}

/// The gradients the launcher fills with, as small textures stretched over
/// rounded rectangles (so their corners keep egui's anti-aliasing).
pub struct Gradients {
    /// Pink to orange, left to right: the brand.
    pub brand: TextureHandle,
    /// Violet through pink to orange, corner to corner: the hero banner.
    pub hero: TextureHandle,
    /// Clear to black, top to bottom: shade over pictures.
    pub shade: TextureHandle,
}

impl Gradients {
    pub fn new(ctx: &egui::Context) -> Self {
        let brand = horizontal(&[(0.0, ACCENT), (1.0, ACCENT_2)], 256);
        let hero = diagonal(
            &[
                (0.0, Color32::from_rgb(38, 16, 82)),
                (0.45, Color32::from_rgb(150, 22, 84)),
                (0.8, Color32::from_rgb(232, 64, 72)),
                (1.0, Color32::from_rgb(255, 140, 30)),
            ],
            96,
        );
        let shade = ColorImage::new(
            [1, 64],
            (0..64)
                .map(|y| {
                    let t = y as f32 / 63.0;
                    Color32::from_black_alpha((t * t * 210.0) as u8)
                })
                .collect(),
        );
        let opts = TextureOptions::LINEAR;
        Self {
            brand: ctx.load_texture("brand-gradient", brand, opts),
            hero: ctx.load_texture("hero-gradient", hero, opts),
            shade: ctx.load_texture("shade-gradient", shade, opts),
        }
    }
}

fn sample(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        if t <= t1 {
            let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            return lerp_colour(a, b, f);
        }
    }
    stops.last().map_or(Color32::WHITE, |s| s.1)
}

fn horizontal(stops: &[(f32, Color32)], w: usize) -> ColorImage {
    ColorImage::new(
        [w, 1],
        (0..w)
            .map(|x| sample(stops, x as f32 / (w - 1) as f32))
            .collect(),
    )
}

fn diagonal(stops: &[(f32, Color32)], n: usize) -> ColorImage {
    let mut px = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let t = (x as f32 * 0.75 + y as f32 * 0.25) / (n - 1) as f32;
            px.push(sample(stops, t));
        }
    }
    ColorImage::new([n, n], px)
}

pub fn lerp_colour(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// `rect` filled with `texture`, tinted (and faded) by `tint`.
pub fn textured(
    p: &egui::Painter,
    rect: Rect,
    radius: impl Into<CornerRadius>,
    texture: &TextureHandle,
    tint: Color32,
) {
    p.add(
        RectShape::filled(rect, radius, tint).with_texture(
            texture.id(),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        ),
    );
}

/// A soft blurred blob of `colour`, for glows behind things.
pub fn glow(p: &egui::Painter, rect: Rect, radius: f32, blur: f32, colour: Color32) {
    p.add(RectShape::filled(rect, radius, colour).with_blur_width(blur));
}

/// A soft shadow under a card or button.
pub fn shadow(p: &egui::Painter, rect: Rect, radius: f32, lift: f32, alpha: u8) {
    p.add(
        RectShape::filled(
            rect.translate(Vec2::new(0.0, 4.0 + lift)),
            radius,
            Color32::from_black_alpha(alpha),
        )
        .with_blur_width(14.0 + lift * 4.0),
    );
}

/// Ease-out over the last stretch of an animation.
pub fn ease_out(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t.clamp(0.0, 1.0))
}

/// A value that glides from where it was to a new target.
#[derive(Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start: f64,
    secs: f32,
}

impl Tween {
    pub fn new(value: f32, secs: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: 0.0,
            secs,
        }
    }

    pub fn value(&self, now: f64) -> f32 {
        let t = ((now - self.start) as f32 / self.secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * ease_out(t)
    }

    /// Glides to `to` from wherever it is now.
    pub fn set(&mut self, to: f32, now: f64) {
        if (to - self.to).abs() > f32::EPSILON {
            self.from = self.value(now);
            self.to = to;
            self.start = now;
        }
    }

    /// Jumps to `to` (the first time a value is known).
    pub fn snap(&mut self, to: f32) {
        self.from = to;
        self.to = to;
    }

    pub fn moving(&self, now: f64) -> bool {
        ((now - self.start) as f32) < self.secs
    }
}

/// The CJK face the language list's Chinese names need (Microsoft YaHei, about
/// 20 MB): read in the background the first time a page asks, then added
/// behind the other faces, so the launcher does not carry it from the start.
#[derive(Default)]
pub struct LateFont {
    asked: std::sync::atomic::AtomicBool,
    bytes: Arc<std::sync::Mutex<Option<Vec<u8>>>>,
    added: std::sync::atomic::AtomicBool,
}

impl LateFont {
    /// Starts reading the face (once).
    pub fn request(&self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        if self.asked.swap(true, Ordering::Relaxed) {
            return;
        }
        let slot = Arc::clone(&self.bytes);
        let ctx = ctx.clone();
        let windows = std::env::var_os("WINDIR")
            .map(|w| std::path::PathBuf::from(w).join("Fonts"))
            .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows\\Fonts"));
        let candidates = [
            windows.join("msyh.ttc"),
            windows.join("msjh.ttc"),
            windows.join("simsun.ttc"),
            std::path::PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc"),
        ];
        let _ = std::thread::Builder::new()
            .name("cjk-font".into())
            .spawn(move || {
                if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok())
                    && let Ok(mut s) = slot.lock()
                {
                    *s = Some(bytes);
                    ctx.request_repaint();
                }
            });
    }

    /// Adds the face once it has been read.
    pub fn poll(&self, ctx: &egui::Context) {
        use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
        use std::sync::atomic::Ordering;
        if self.added.load(Ordering::Relaxed) {
            return;
        }
        let Some(bytes) = self.bytes.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        self.added.store(true, Ordering::Relaxed);
        let families = [
            FontFamily::Proportional,
            FontFamily::Name(SEMIBOLD.into()),
            FontFamily::Name(BOLD.into()),
        ]
        .into_iter()
        .map(|family| InsertFontFamily {
            family,
            priority: FontPriority::Lowest,
        })
        .collect();
        ctx.add_font(FontInsert::new(
            "ui-cjk",
            FontData::from_owned(bytes),
            families,
        ));
    }
}
