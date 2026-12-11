//! The launcher's look: a warm near-black instrument panel, three tones of
//! text, one accent (sodium-streetlight amber), green and red only for
//! figures and status, and the faces Windows ships: Segoe UI for text,
//! Bahnschrift (DIN) for figures and labels, Cascadia Mono for output.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Rect, Stroke,
    Vec2, epaint::text::VariationCoords, pos2,
};
use std::sync::Arc;

use crate::motion;
use crate::palette::{self, Rgb};

const fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub const BG: Color32 = rgb(palette::BG);
pub const PANEL: Color32 = rgb(palette::PANEL);
pub const RAISED: Color32 = rgb(palette::RAISED);
pub const HAIRLINE: Color32 = rgb(palette::HAIRLINE);
pub const EDGE: Color32 = rgb(palette::EDGE);
/// An outline under the pointer.
pub const EDGE_HI: Color32 = Color32::from_rgb(0x5C, 0x56, 0x4E);
/// Wells: text fields and logs, a step below the background.
pub const WELL: Color32 = Color32::from_rgb(0x0A, 0x09, 0x08);
pub const TEXT: Color32 = rgb(palette::TEXT);
pub const SOFT: Color32 = rgb(palette::SOFT);
pub const WEAK: Color32 = rgb(palette::WEAK);
pub const FAINT: Color32 = rgb(palette::FAINT);
pub const ACCENT: Color32 = rgb(palette::AMBER);
/// The accent under the pointer.
pub const ACCENT_HI: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x45);
/// Text on the accent.
pub const INK: Color32 = rgb(palette::BG);
pub const GOOD: Color32 = rgb(palette::GREEN);
pub const BAD: Color32 = rgb(palette::RED);
/// Worth a look: the accent, as a sodium lamp is.
pub const WARN: Color32 = ACCENT;

// The names the pages were written with, on the new palette, so code from
// before (and from other branches) keeps building and keeps to one accent.
#[allow(dead_code)]
pub const CARD: Color32 = PANEL;
#[allow(dead_code)]
pub const CARD_HI: Color32 = RAISED;
#[allow(dead_code)]
pub const CARD_EDGE: Color32 = EDGE;
#[allow(dead_code)]
pub const ACCENT_2: Color32 = ACCENT;
#[allow(dead_code)]
pub const VIOLET: Color32 = SOFT;
#[allow(dead_code)]
pub const AMD_RED: Color32 = TEXT;
#[allow(dead_code)]
pub const NVIDIA_GREEN: Color32 = TEXT;
#[allow(dead_code)]
pub const INTEL_BLUE: Color32 = TEXT;

const SEMIBOLD: &str = "semibold";
const DISPLAY: &str = "display";
const DISPLAY_LIGHT: &str = "display-light";
const DISPLAY_STRONG: &str = "display-strong";

/// Body text in the launcher's regular face.
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Setting names and titles.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Figures and labels: Bahnschrift, the DIN face Windows ships.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Large figures: Bahnschrift Light.
pub fn display_light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_LIGHT.into()))
}

/// Labels in capitals, page names, the Play button: Bahnschrift SemiBold.
pub fn display_strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_STRONG.into()))
}

/// One face to load: the first of `files` that is there, at a weight when
/// the file is a variable font (`wght` is ignored by a static one).
struct Face {
    name: &'static str,
    files: Vec<(std::path::PathBuf, Option<f32>)>,
}

/// The faces Windows ships, read from its Fonts folder at start so none are
/// bundled: Segoe UI, Bahnschrift (a variable font, at three weights) and
/// Cascadia Mono or Consolas. Elsewhere (the preview) Inter, Inter Display
/// and JetBrains Mono stand in when installed. Whatever is missing falls
/// back along each family and then to egui's own fonts, so every family is
/// always defined.
pub fn install_fonts(ctx: &egui::Context) {
    let windows = std::env::var_os("WINDIR")
        .map(|w| std::path::PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows\\Fonts"));
    let win = |name: &str, weight: Option<f32>| (windows.join(name), weight);
    let inter = |name: &str| {
        (
            std::path::PathBuf::from("/usr/share/fonts/opentype/inter").join(name),
            None,
        )
    };
    let faces = [
        Face {
            name: "ui-regular",
            files: vec![win("segoeui.ttf", None), inter("Inter-Regular.otf")],
        },
        Face {
            name: "ui-semibold",
            files: vec![win("seguisb.ttf", None), inter("Inter-SemiBold.otf")],
        },
        Face {
            name: "ui-mono",
            files: vec![
                win("CascadiaMono.ttf", None),
                win("consola.ttf", None),
                (
                    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf".into(),
                    None,
                ),
            ],
        },
        Face {
            name: "disp-regular",
            files: vec![
                win("bahnschrift.ttf", Some(400.0)),
                inter("InterDisplay-Regular.otf"),
            ],
        },
        Face {
            name: "disp-light",
            files: vec![
                win("bahnschrift.ttf", Some(300.0)),
                inter("InterDisplay-Light.otf"),
            ],
        },
        Face {
            name: "disp-strong",
            files: vec![
                win("bahnschrift.ttf", Some(600.0)),
                inter("InterDisplay-SemiBold.otf"),
            ],
        },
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
    // One read a file, shared by the faces cut from it.
    let mut read: std::collections::HashMap<std::path::PathBuf, Option<egui::epaint::text::Blob>> =
        std::collections::HashMap::new();
    let mut loaded = std::collections::HashSet::new();
    for face in faces {
        for (path, weight) in &face.files {
            let blob = read
                .entry(path.clone())
                .or_insert_with(|| {
                    std::fs::read(path)
                        .ok()
                        .map(|b| Arc::new(b) as egui::epaint::text::Blob)
                })
                .clone();
            let Some(blob) = blob else { continue };
            let mut data = FontData::from_blob(blob, 0);
            if let Some(w) = weight {
                data.tweak.coords = VariationCoords::new([(b"wght", *w)]);
            }
            fonts.font_data.insert(face.name.into(), Arc::new(data));
            loaded.insert(face.name);
            break;
        }
    }
    let family = |first: &[&str], fallback: &[String]| -> Vec<String> {
        first
            .iter()
            .filter(|n| loaded.contains(*n))
            .map(|n| (*n).to_owned())
            .chain(fallback.iter().cloned())
            .collect()
    };
    let named = |name: &str| FontFamily::Name(name.into());
    for (family_name, faces) in [
        (FontFamily::Proportional, &["ui-regular"][..]),
        (named(SEMIBOLD), &["ui-semibold", "ui-regular"][..]),
        (named(DISPLAY), &["disp-regular", "ui-regular"][..]),
        (
            named(DISPLAY_LIGHT),
            &["disp-light", "disp-regular", "ui-regular"][..],
        ),
        (
            named(DISPLAY_STRONG),
            &["disp-strong", "disp-regular", "ui-semibold"][..],
        ),
    ] {
        fonts
            .families
            .insert(family_name, family(faces, &fallback_prop));
    }
    fonts
        .families
        .insert(FontFamily::Monospace, family(&["ui-mono"], &fallback_mono));
    ctx.set_fonts(fonts);
}

/// egui's own widgets (drop-downs, text fields, scroll bars, popups and
/// tooltips) in the launcher's colours: hairline outlines, small radii, the
/// accent for focus and for what is open.
pub fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = RAISED;
    v.window_stroke = Stroke::new(1.0, EDGE);
    v.window_corner_radius = CornerRadius::same(3);
    v.window_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.menu_corner_radius = CornerRadius::same(3);
    v.extreme_bg_color = WELL;
    v.faint_bg_color = PANEL;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    v.warn_fg_color = ACCENT;
    v.error_fg_color = BAD;
    let radius = CornerRadius::same(3);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.fg_stroke = Stroke::new(1.0, SOFT);
    w.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    w.noninteractive.corner_radius = radius;
    w.inactive.bg_fill = RAISED;
    w.inactive.weak_bg_fill = PANEL;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_stroke = Stroke::new(1.0, EDGE);
    w.inactive.corner_radius = radius;
    w.hovered.bg_fill = RAISED;
    w.hovered.weak_bg_fill = RAISED;
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.bg_stroke = Stroke::new(1.0, EDGE_HI);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = RAISED;
    w.active.weak_bg_fill = RAISED;
    w.active.fg_stroke = Stroke::new(1.0, TEXT);
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;
    w.open.bg_fill = RAISED;
    w.open.weak_bg_fill = RAISED;
    w.open.fg_stroke = Stroke::new(1.0, TEXT);
    w.open.bg_stroke = Stroke::new(1.0, ACCENT);
    w.open.corner_radius = radius;
    // Dark pinned, and both slots in the launcher's colours: `set_visuals`
    // fills only the system's theme, so Windows in light mode drew egui's
    // stock light combo boxes and text fields under the launcher's light text.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Light, v.clone());
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.combo_height = 320.0;
        s.spacing.menu_margin = egui::Margin::same(4);
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            floating: true,
            ..egui::style::ScrollStyle::floating()
        };
        s.interaction.tooltip_delay = 0.35;
        // Popups and tooltips fade in over this (none with Reduce motion,
        // which `anim::configure` sets).
        s.animation_time = motion::QUICK;
        for (style, font) in [
            (egui::TextStyle::Body, regular(14.0)),
            (egui::TextStyle::Button, semibold(13.0)),
            (egui::TextStyle::Heading, display(28.0)),
            (egui::TextStyle::Small, regular(11.5)),
            (egui::TextStyle::Monospace, mono(12.5)),
        ] {
            s.text_styles.insert(style, font);
        }
    });
}

/// Kept for `widgets::play_button`'s signature: the launcher paints its
/// few ramps as meshes ([`ramp`]) and needs no textures, so this holds
/// nothing.
pub struct Gradients;

impl Gradients {
    pub fn new(_ctx: &egui::Context) -> Self {
        Self
    }
}

/// `rect` shaded from `left` to `right`, as a mesh (no texture).
pub fn ramp(p: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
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

/// `rect` scaled about its centre (a press is 0.98).
pub fn scaled(rect: Rect, by: f32) -> Rect {
    Rect::from_center_size(rect.center(), rect.size() * by)
}

/// A value that glides from where it was to a new target, along `ease`.
#[derive(Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start: f64,
    secs: f32,
    ease: fn(f32) -> f32,
}

impl Tween {
    pub fn eased(value: f32, secs: f32, ease: fn(f32) -> f32) -> Self {
        Self {
            from: value,
            to: value,
            start: f64::NEG_INFINITY,
            secs,
            ease,
        }
    }

    pub fn value(&self, now: f64) -> f32 {
        let t = motion::progress((now - self.start) as f32, self.secs);
        motion::lerp(self.from, self.to, (self.ease)(t))
    }

    /// Glides to `to` from wherever it is now, over `secs` (none: jumps).
    pub fn set(&mut self, to: f32, now: f64, secs: f32) {
        self.secs = secs;
        if (to - self.to).abs() > f32::EPSILON {
            self.from = self.value(now);
            self.to = to;
            self.start = now;
        }
        if secs <= 0.0 {
            self.snap(to);
        }
    }

    /// Jumps to `to` (the first time a value is known).
    pub fn snap(&mut self, to: f32) {
        self.from = to;
        self.to = to;
        self.start = f64::NEG_INFINITY;
    }

    pub fn moving(&self, now: f64) -> bool {
        self.secs > 0.0 && ((now - self.start) as f32) < self.secs
    }
}

/// A thin rule across `rect`'s top, `share` of it drawn from the left.
pub fn rule(p: &egui::Painter, left: f32, right: f32, y: f32, share: f32, colour: Color32) {
    let right = left + (right - left) * share.clamp(0.0, 1.0);
    if right > left {
        p.rect_filled(
            Rect::from_min_max(pos2(left, y), pos2(right, y + 1.0)),
            0.0,
            colour,
        );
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
        let families = [FontFamily::Proportional, FontFamily::Name(SEMIBOLD.into())]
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
