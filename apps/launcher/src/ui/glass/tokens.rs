//! Glass's tokens: one palette, a hierarchy of radii, four elevation
//! levels, the type scale and the rhythm. Every Glass surface reads its
//! numbers from here, so a change is one edit.
//!
//! Classic's colours are re-coloured into this palette as the frame is
//! handed to the GPU (`recolour`): [`CLASSIC_TO_GLASS`] is that table.

use eframe::egui::{Color32, FontFamily, FontId};

use super::super::theme;

// ---------------------------------------------------------------- colour ---

/// The window's base: a deep blue-violet night, not grey-black.
pub const BAY_NIGHT: Color32 = Color32::from_rgb(0x0D, 0x0A, 0x1C);
/// The one accent in content (as picked, [`accent`]; Sodium by default):
/// the primary action (Play, a section's one main button) and what is
/// picked or in focus.
pub const SODIUM: Color32 = Color32::from_rgb(0xFF, 0xB5, 0x47);
/// Sodium under the pointer.
pub const SODIUM_HI: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x6A);
/// Text on Sodium.
pub const SODIUM_INK: Color32 = Color32::from_rgb(0x1E, 0x12, 0x04);
/// The wordmark only; never on controls or labels.
pub const NEON: Color32 = Color32::from_rgb(0xFF, 0x3E, 0xA5);
/// Links and figures, at a lower weight than the accent.
pub const TIDE: Color32 = Color32::from_rgb(0x3E, 0xC7, 0xF2);
/// Switches that are on, and good, ready states.
pub const SIGNAL: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
/// Errors only (and Stop).
pub const ALERT: Color32 = Color32::from_rgb(0xFF, 0x62, 0x6B);
/// Text: primary, secondary, tertiary.
pub const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF2, 0xFA);
pub const TEXT_2: Color32 = Color32::from_rgb(0xAB, 0xA5, 0xC2);
pub const TEXT_3: Color32 = Color32::from_rgb(0x6F, 0x6A, 0x86);

/// The main action's colour (Play, a section's one main button) and its
/// lit tone, as the player picks it (`crate::prefs::ACCENTS`, in that
/// order): Sodium, the default, Tide, Neon or Signal. Warnings stay
/// Sodium whatever is picked.
pub const ACCENTS: [(Color32, Color32); 4] = [
    (SODIUM, SODIUM_HI),
    (TIDE, Color32::from_rgb(0x66, 0xD4, 0xF5)),
    (NEON, Color32::from_rgb(0xFF, 0x66, 0xB8)),
    (SIGNAL, Color32::from_rgb(0x5C, 0xDD, 0xAD)),
];

static ACCENT_PICKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The accent's place in [`ACCENTS`].
pub fn accent_index() -> usize {
    ACCENT_PICKED.load(std::sync::atomic::Ordering::Relaxed).min(ACCENTS.len() - 1)
}

/// Picks the accent by its place in [`ACCENTS`] (anything else: Sodium).
pub fn set_accent(i: usize) {
    ACCENT_PICKED.store(if i < ACCENTS.len() { i } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

fn picked() -> (Color32, Color32) {
    ACCENTS[accent_index()]
}

/// The main action's colour now.
pub fn accent() -> Color32 {
    picked().0
}

/// The main action's colour under the pointer.
pub fn accent_hi() -> Color32 {
    picked().1
}

/// White at `percent` of full (premultiplied): Dusk Glass is 5 to 9%.
pub const fn white(percent: u8) -> Color32 {
    let a = (percent as u16 * 255 / 100) as u8;
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// The glass surface at rest, a step up (hover, a raised control), and
/// the rim along a surface's top edge.
pub const GLASS: Color32 = white(6);
pub const GLASS_HI: Color32 = white(9);
/// A hairline between rows, inset from the left.
pub const SEPARATOR: Color32 = white(7);
/// The page under a sheet.
pub const DIM: Color32 = Color32::from_rgba_premultiplied(2, 1, 6, 150);

/// Shadows are tinted, never neutral grey: rgba(4, 2, 14, a).
pub fn shadow(alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(4, 2, 14, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// `c` at `t` of its opacity (premultiplied).
pub fn fade(c: Color32, t: f32) -> Color32 {
    c.gamma_multiply(t.clamp(0.0, 1.0))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    theme::lerp_colour(a, b, t)
}

/// Classic's colours and what Glass paints in their place. Every page drawn
/// for Classic reads in Glass's palette without a branch of its own.
pub const CLASSIC_TO_GLASS: [(Color32, Color32); 15] = [
    (theme::BG, BAY_NIGHT),
    (theme::PANEL, Color32::from_rgb(0x1B, 0x18, 0x2B)),
    (theme::RAISED, Color32::from_rgb(0x23, 0x20, 0x33)),
    (theme::HAIRLINE, Color32::from_rgb(0x2A, 0x27, 0x3C)),
    (theme::EDGE, Color32::from_rgb(0x3A, 0x36, 0x50)),
    (theme::EDGE_HI, Color32::from_rgb(0x5A, 0x55, 0x76)),
    (theme::WELL, Color32::from_rgb(0x09, 0x07, 0x15)),
    (theme::TEXT, TEXT),
    (theme::SOFT, Color32::from_rgb(0xCF, 0xCA, 0xDF)),
    (theme::WEAK, TEXT_2),
    (theme::FAINT, TEXT_3),
    (theme::ACCENT, SODIUM),
    (theme::ACCENT_HI, SODIUM_HI),
    (theme::GOOD, SIGNAL),
    (theme::BAD, ALERT),
];

/// Glass's colour for one of Classic's (premultiplied, at any opacity:
/// `TEXT.gamma_multiply(0.5)` becomes Glass's text at half); anything not
/// Classic's comes back as it was.
pub fn recolour(c: Color32) -> Color32 {
    let a = c.a();
    if a < 6 {
        return c;
    }
    // Back to straight colour; the rounding grows as the opacity falls.
    let un = |v: u8| (v as f32 * 255.0 / a as f32).min(255.0);
    let (r, g, b) = (un(c.r()), un(c.g()), un(c.b()));
    let tol = 1.0 + 255.0 / a as f32 * 0.6;
    let mut best: Option<(f32, Color32)> = None;
    for (from, to) in CLASSIC_TO_GLASS {
        let d = (r - from.r() as f32)
            .abs()
            .max((g - from.g() as f32).abs())
            .max((b - from.b() as f32).abs());
        if d <= tol && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, to));
        }
    }
    match best {
        Some((_, to)) if a == 255 => to,
        Some((_, to)) => to.gamma_multiply(a as f32 / 255.0),
        None => c,
    }
}

// ----------------------------------------------------------------- radii ---

/// Window sheets and the hero.
pub const R_SHEET: f32 = 22.0;
/// Grouped lists and tiles.
pub const R_GROUP: f32 = 14.0;
/// Buttons, fields, drop-downs.
pub const R_CONTROL: f32 = 10.0;
/// A focus ring sits this far out, on the control's radius plus this.
pub const R_FOCUS_OUT: f32 = 3.0;

/// A pill's radius: half its height.
pub fn pill(height: f32) -> f32 {
    height / 2.0
}

/// egui's corner radius from points (it keeps whole points).
pub fn corner(r: f32) -> eframe::egui::CornerRadius {
    eframe::egui::CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

// ------------------------------------------------------------- elevation ---

/// One elevation: a key shadow close under it and an ambient one wide
/// around it (both tinted), the rim's brightness and the inner bottom shade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elevation {
    pub key_blur: f32,
    pub key_y: f32,
    pub key_alpha: f32,
    pub ambient_blur: f32,
    pub ambient_y: f32,
    pub ambient_alpha: f32,
    pub rim: f32,
    pub shade: f32,
}

/// Levels 0 (pressed, flat on the page) to 4 (a sheet).
const LEVELS: [Elevation; 5] = [
    Elevation { key_blur: 0.0, key_y: 0.0, key_alpha: 0.0, ambient_blur: 0.0, ambient_y: 0.0, ambient_alpha: 0.0, rim: 0.55, shade: 0.0 },
    Elevation { key_blur: 3.0, key_y: 1.0, key_alpha: 0.35, ambient_blur: 14.0, ambient_y: 4.0, ambient_alpha: 0.28, rim: 1.0, shade: 0.18 },
    Elevation { key_blur: 6.0, key_y: 3.0, key_alpha: 0.42, ambient_blur: 26.0, ambient_y: 9.0, ambient_alpha: 0.34, rim: 1.25, shade: 0.22 },
    Elevation { key_blur: 10.0, key_y: 5.0, key_alpha: 0.48, ambient_blur: 40.0, ambient_y: 15.0, ambient_alpha: 0.40, rim: 1.45, shade: 0.24 },
    Elevation { key_blur: 16.0, key_y: 8.0, key_alpha: 0.55, ambient_blur: 64.0, ambient_y: 24.0, ambient_alpha: 0.48, rim: 1.6, shade: 0.26 },
];

/// The elevation at `level` (0 to 4), between levels by the fraction, so
/// hover can glide from one to the next.
pub fn elevation(level: f32) -> Elevation {
    let level = if level.is_nan() { 0.0 } else { level.clamp(0.0, 4.0) };
    let i = (level.floor() as usize).min(3);
    let t = level - i as f32;
    let (a, b) = (LEVELS[i], LEVELS[i + 1]);
    let l = |x: f32, y: f32| x + (y - x) * t;
    Elevation {
        key_blur: l(a.key_blur, b.key_blur),
        key_y: l(a.key_y, b.key_y),
        key_alpha: l(a.key_alpha, b.key_alpha),
        ambient_blur: l(a.ambient_blur, b.ambient_blur),
        ambient_y: l(a.ambient_y, b.ambient_y),
        ambient_alpha: l(a.ambient_alpha, b.ambient_alpha),
        rim: l(a.rim, b.rim),
        shade: l(a.shade, b.shade),
    }
}

// ------------------------------------------------------------------ type ---

pub const LARGE_TITLE: f32 = 34.0;
/// The large title once it has shrunk into the top bar.
pub const BAR_TITLE: f32 = 17.0;
pub const TITLE: f32 = 22.0;
pub const HEADLINE: f32 = 17.0;
pub const BODY: f32 = 15.0;
pub const FOOTNOTE: f32 = 13.0;
pub const CAPTION: f32 = 12.0;

/// The families Glass installs (`glass::install_fonts`): Segoe UI Variable
/// Display for large titles, and its Text cut for the rest (the regular
/// family and `semibold` are re-pointed at it).
pub const DISPLAY_FAMILY: &str = "glass-display";

/// Large titles: Segoe UI Variable Display, semibold.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_FAMILY.into()))
}

pub fn body(size: f32) -> FontId {
    theme::regular(size)
}

pub fn strong(size: f32) -> FontId {
    theme::semibold(size)
}

// ---------------------------------------------------------------- layout ---

pub const SIDEBAR_W: f32 = 232.0;
pub const SIDEBAR_ROW_H: f32 = 36.0;
pub const TOP_BAR_H: f32 = 52.0;
pub const PLAY_BAR_H: f32 = 84.0;
/// The page's margin and the space between groups.
pub const GUTTER: f32 = 32.0;
pub const RHYTHM: f32 = 24.0;
/// The widest the page's column grows (about 80 characters of body text
/// beside a control).
pub const COLUMN: f32 = 1040.0;
/// A grouped list's inner margin, and the inset of its separators.
pub const GROUP_PAD: f32 = 16.0;
pub const ROW_MIN_H: f32 = 44.0;

static COMPACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's density: compact draws the grouped lists' rows closer.
pub fn set_compact(on: bool) {
    COMPACT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `normal` in the usual density, `tight` in compact.
pub fn dense(normal: f32, tight: f32) -> f32 {
    if COMPACT.load(std::sync::atomic::Ordering::Relaxed) { tight } else { normal }
}

// ---------------------------------------------------------------- motion ---

/// Hover answers in 120 to 180 ms, state changes in 220 to 320, sheets and
/// page turns in 350 to 450 (all on `motion::spring`).
pub const HOVER: f32 = 0.15;
pub const PRESS: f32 = 0.12;
pub const STATE: f32 = 0.28;
pub const SHEET: f32 = 0.42;
/// A pressed control's scale.
pub const PRESS_SCALE: f32 = 0.97;

const _: () = assert!(0.12 <= HOVER && HOVER <= 0.18);
const _: () = assert!(0.22 <= STATE && STATE <= 0.32);
const _: () = assert!(0.35 <= SHEET && SHEET <= 0.45);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_colours_become_glass_ones_at_any_opacity() {
        assert_eq!(recolour(theme::BG), BAY_NIGHT);
        assert_eq!(recolour(theme::TEXT), TEXT);
        assert_eq!(recolour(theme::WEAK), TEXT_2);
        assert_eq!(recolour(theme::ACCENT), SODIUM);
        assert_eq!(recolour(theme::GOOD), SIGNAL);
        // At half: Glass's text at half.
        let half = recolour(theme::TEXT.gamma_multiply(0.5));
        let want = TEXT.gamma_multiply(0.5);
        assert!((half.r() as i32 - want.r() as i32).abs() <= 1, "{half:?} {want:?}");
        assert!((half.a() as i32 - want.a() as i32).abs() <= 1);
        // Glass's own colours and plain white pass through.
        for c in [BAY_NIGHT, TEXT, TEXT_2, TEXT_3, TIDE, SODIUM, SIGNAL, NEON, Color32::WHITE, GLASS, GLASS_HI] {
            assert_eq!(recolour(c), c, "{c:?}");
        }
        // Nearly clear: left alone.
        assert_eq!(recolour(Color32::TRANSPARENT), Color32::TRANSPARENT);
    }

    #[test]
    fn elevation_grows_with_level_and_glides_between_levels() {
        let (a, b) = (elevation(1.0), elevation(2.0));
        assert!(b.key_blur > a.key_blur && b.ambient_y > a.ambient_y && b.rim > a.rim);
        let mid = elevation(1.5);
        assert!((mid.key_blur - (a.key_blur + b.key_blur) / 2.0).abs() < 1e-4);
        // Pressed is below rest: no shadow at all.
        assert_eq!(elevation(0.0).key_alpha, 0.0);
        assert!(elevation(-3.0) == elevation(0.0) && elevation(9.0) == elevation(4.0));
        assert_eq!(elevation(f32::NAN), elevation(0.0));
        for i in 0..4 {
            let (lo, hi) = (elevation(i as f32), elevation(i as f32 + 1.0));
            assert!(hi.ambient_blur > lo.ambient_blur && hi.key_alpha > lo.key_alpha);
        }
    }

    #[test]
    fn every_accent_carries_its_dark_ink_and_sodium_is_the_default() {
        fn lum(c: Color32) -> f64 {
            let ch = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        for (base, hi) in ACCENTS {
            for c in [base, hi] {
                let ratio = (lum(c) + 0.05) / (lum(SODIUM_INK) + 0.05);
                assert!(ratio >= 4.5, "{c:?}: {ratio:.2}");
            }
            assert!(lum(hi) > lum(base), "{hi:?} lights {base:?}");
        }
        assert_eq!(ACCENTS[0], (SODIUM, SODIUM_HI));
        assert_eq!(crate::prefs::ACCENTS.len(), ACCENTS.len());
        assert_eq!(accent(), SODIUM);
    }

    #[test]
    fn the_usual_density_is_the_default() {
        // Read only: `set_compact` is the player's, at every frame.
        assert_eq!(dense(ROW_MIN_H, 36.0), ROW_MIN_H);
    }

    #[test]
    fn shadows_are_tinted_and_radii_have_a_hierarchy() {
        let s = shadow(1.0);
        assert!(s.b() > s.r() && s.r() > s.g(), "{s:?}");
        const { assert!(R_SHEET > R_GROUP && R_GROUP > R_CONTROL) };
        assert_eq!(pill(31.0), 15.5);
        assert_eq!(white(100), Color32::WHITE);
        assert_eq!((GLASS.a(), GLASS_HI.a()), (white(6).a(), white(9).a()));
    }
}
