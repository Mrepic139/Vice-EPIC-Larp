//! The game's output fitted to a 2560x1440 or 1920x1080 screen.
//!
//! Left at "Game default", the game makes its window and back buffers at
//! 3840x2160 whatever the screen, so on a 1440p or 1080p screen the
//! upscaler, the post passes and frame generation all work on 4K's pixels
//! and Windows squeezes the result down (an oversized swap chain: no
//! tearing, no VRR). Output at the screen's own size draws the same scene
//! from the same number of rendered pixels for less work.
//!
//! Once per `launcher.ini` ([`fit`]): where the launcher and the F10 file
//! both leave the resolution to the game, it is set to the screen's, and
//! the upscaler's render size moves up to keep about the rendered pixels
//! the 4K output had ([`scale_at`]), so the picture is not softer. A later
//! "Game default" stays: `screen_fit` records that the fit was decided.
//! The profiles pick the same output and render sizes on such a screen
//! (`crate::perfprofile::targets`). Never on Series S, whose own output is
//! already 1920x1080 or less, and where native has no room (the boot
//! crash at +0x2219650).

use crate::config::Settings;
use crate::holdswitch::value_of;

/// The output height the game uses when its resolution is left to it.
pub const GAME_DEFAULT_HEIGHT: u32 = 2160;

/// The resolution choice that fits `display`: a 2560x1440 or 1920x1080
/// screen. Other screens (4K, ultrawides, laptops) keep what they have.
pub fn fits(display: Option<(u32, u32)>) -> Option<&'static str> {
    match display? {
        (2560, 1440) => Some("2560x1440"),
        (1920, 1080) => Some("1920x1080"),
        _ => None,
    }
}

/// The height of a fitted resolution choice.
fn height_of(resolution: &str) -> Option<u32> {
    resolution.split_once('x')?.1.parse().ok()
}

/// The render sizes, each side as a part of the output's
/// (`larp_game::settings`, `upscaler_mode`).
const SCALES: [(&str, f64); 6] = [
    ("native", 1.0),
    ("ultra quality", 0.77),
    ("quality", 2.0 / 3.0),
    ("balanced", 0.58),
    ("performance", 0.5),
    ("ultra performance", 1.0 / 3.0),
];

/// The game's render size when none is set (`Target::UpscalerScale`'s
/// layer default).
pub const DEFAULT_SCALE: &str = "performance";

/// The render size at an output `to_h` tall that renders about the rows
/// `scale` rendered at an output `from_h` tall: the nearest, never past
/// native. `scale` is a name or a number, as the game reads it; anything
/// else reads as the default.
pub fn scale_at(scale: &str, from_h: u32, to_h: u32) -> &'static str {
    let scale = scale.trim().to_ascii_lowercase();
    let part = SCALES
        .iter()
        .find(|(name, _)| *name == scale)
        .map(|&(_, p)| p)
        .or_else(|| scale.parse::<f64>().ok().filter(|p| (0.33..=1.0).contains(p)))
        .unwrap_or(0.5);
    let want = (part * f64::from(from_h) / f64::from(to_h.max(1))).min(1.0);
    SCALES
        .iter()
        .min_by(|a, b| (a.1 - want).abs().total_cmp(&(b.1 - want).abs()))
        .map_or("native", |&(name, _)| name)
}

/// What [`fit`] changed, for the player's note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fitted {
    pub resolution: &'static str,
    /// The render size before and after.
    pub scale: Option<(String, &'static str)>,
}

/// The variables that fix the output or the render size over the
/// launcher's rows: `LARP_NATIVE_OUTPUT` and `LARP_NATIVE_SIZE` win over
/// `LARP_RESOLUTION`, and a player's own line of any of them (More
/// variables, or set before the launcher started) over the launcher's.
pub const FIXING_VARIABLES: &[&str] =
    &["LARP_RESOLUTION", "LARP_NATIVE_OUTPUT", "LARP_NATIVE_SIZE", "LARP_UPSCALER", "LARP_UPSCALER_SCALE"];

/// Whether a variable `set` says is set fixes the output or render size.
pub fn fixed_by(set: impl Fn(&str) -> bool) -> bool {
    FIXING_VARIABLES.iter().any(|v| set(v))
}

/// What [`fit`] reads around the launcher's own settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around<'a> {
    /// The F10 menu's settings file (`settings.ini`), none before the
    /// game's first start.
    pub f10: Option<&'a str>,
    /// The menu's own file beside it (`menu_style.ini`), where F10's
    /// console switch and `larp setup` keep the console.
    pub menu: Option<&'a str>,
    /// The card's own memory, which picks the console left at Auto.
    pub vram_mb: Option<u64>,
    /// A player's variable fixes the output or render size ([`fixed_by`]).
    pub fixed: bool,
}

/// The console the next start runs as is Series X: the launcher's pick,
/// else the menu's (F10's switch, or an earlier `larp setup`), else the
/// card's memory as `larp setup` draws the line. Series S's own output is
/// already 1920x1080 or less, and has no room for native there.
fn series_x(s: &Settings, around: Around<'_>) -> bool {
    match s.console.as_str() {
        "series-x" => return true,
        "series-s" => return false,
        _ => {}
    }
    let menu = around.menu.map(larp_core::menufile::values).unwrap_or_default();
    match menu.get("console").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("series-x") => true,
        Some("series-s") => false,
        _ => around.vram_mb.is_some_and(|mb| mb >= crate::gpu::SERIES_X_FROM_MB),
    }
}

/// Once: the resolution fitted to `display` where nothing chose one.
/// Decided (`screen_fit` set) once the display is known, so a later
/// "Game default" stays; nothing is decided without a display. Never on
/// Series S, under a player's variable that fixes the output or render
/// size, or with the game's own upscaler (which renders at two thirds of
/// the output, so a smaller output would render fewer rows).
pub fn fit(s: &mut Settings, display: Option<(u32, u32)>, around: Around<'_>) -> Option<Fitted> {
    let (w, h) = display?;
    if !s.screen_fit.is_empty() {
        return None;
    }
    s.screen_fit = format!("{w}x{h}");
    let resolution = fits(display)?;
    let f10_value = |key: &str| {
        around
            .f10
            .and_then(|t| value_of(t, key))
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty() && v != "default")
    };
    if around.fixed || !s.resolution.is_empty() || f10_value("resolution").is_some() || !series_x(s, around) {
        return None;
    }
    let upscaler = if s.upscaler.is_empty() { f10_value("upscaler").unwrap_or_default() } else { s.upscaler.clone() };
    if upscaler == "off" {
        return None;
    }
    let was = if s.upscaler_scale.is_empty() {
        f10_value("upscaler_mode").unwrap_or_else(|| DEFAULT_SCALE.to_owned())
    } else {
        s.upscaler_scale.clone()
    };
    let now = scale_at(&was, GAME_DEFAULT_HEIGHT, height_of(resolution).unwrap_or(GAME_DEFAULT_HEIGHT));
    s.resolution = resolution.to_owned();
    s.upscaler_scale = now.to_owned();
    Some(Fitted { resolution, scale: Some((was, now)) })
}

/// The player's note of a fit.
pub fn words(f: &Fitted) -> String {
    let size = f.resolution.replace('x', " x ");
    match &f.scale {
        Some((was, now)) if was != now => format!(
            "The game now outputs at your screen's {size}, not 4K squeezed down: same detail, less work for the card. Render size {was} → {now} keeps the rendered pixels. Graphics > Resolution can put it back."
        ),
        _ => format!(
            "The game now outputs at your screen's {size}, not 4K squeezed down: same detail, less work for the card. Graphics > Resolution can put it back."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QHD: Option<(u32, u32)> = Some((2560, 1440));
    const FHD: Option<(u32, u32)> = Some((1920, 1080));

    #[test]
    fn only_a_1440p_or_1080p_screen_is_fitted() {
        assert_eq!(fits(QHD), Some("2560x1440"));
        assert_eq!(fits(FHD), Some("1920x1080"));
        for other in [(3840, 2160), (3440, 1440), (2560, 1600), (1366, 768)] {
            assert_eq!(fits(Some(other)), None, "{other:?}");
        }
        assert_eq!(fits(None), None);
    }

    #[test]
    fn the_render_size_keeps_the_rows_the_4k_output_rendered() {
        // 1440p: 4K's rows times 1.5.
        let at_1440 = |s| scale_at(s, 2160, 1440);
        assert_eq!(at_1440("native"), "native");
        assert_eq!(at_1440("ultra quality"), "native");
        assert_eq!(at_1440("quality"), "native");
        assert_eq!(at_1440("balanced"), "ultra quality");
        assert_eq!(at_1440("performance"), "ultra quality");
        assert_eq!(at_1440("ultra performance"), "performance");
        // 1080p: times 2.
        let at_1080 = |s| scale_at(s, 2160, 1080);
        assert_eq!(at_1080("performance"), "native");
        assert_eq!(at_1080("balanced"), "native");
        assert_eq!(at_1080("ultra performance"), "quality");
        // The same height changes nothing.
        for (name, _) in SCALES {
            assert_eq!(scale_at(name, 1440, 1440), name);
        }
        assert_eq!(scale_at("", 2160, 1440), "ultra quality");
    }

    #[test]
    fn a_default_resolution_on_a_1440p_screen_is_fitted_once() {
        let mut s = Settings { upscaler: "fsr".into(), upscaler_scale: "balanced".into(), ..Settings::default() };
        let f = fit(&mut s, QHD, BIG).expect("fitted");
        assert_eq!(f.resolution, "2560x1440");
        assert_eq!(f.scale, Some(("balanced".into(), "ultra quality")));
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("2560x1440", "ultra quality"));
        assert_eq!(s.screen_fit, "2560x1440");
        // Put back to Game default: it stays.
        s.resolution.clear();
        assert_eq!(fit(&mut s, QHD, BIG), None);
        assert!(s.resolution.is_empty());
    }

    #[test]
    fn the_render_size_left_to_f10_is_read_from_its_file_or_the_default() {
        let mut s = Settings::default();
        let f = fit(&mut s, QHD, Around { f10: Some("[picture]\nupscaler_mode = quality\n"), ..BIG }).expect("fitted");
        assert_eq!(f.scale, Some(("quality".into(), "native")));
        let mut s = Settings::default();
        let f = fit(&mut s, FHD, Around { f10: Some("[picture]\nframe_rate = 120\n"), ..BIG }).expect("fitted");
        assert_eq!((f.resolution, f.scale), ("1920x1080", Some(("performance".into(), "native"))));
    }

    #[test]
    fn a_resolution_chosen_anywhere_is_never_changed() {
        let mut s = Settings { resolution: "3840x2160".into(), upscaler_scale: "quality".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, BIG), None);
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("3840x2160", "quality"));
        assert_eq!(s.screen_fit, "2560x1440", "decided");
        // Picked in F10: the file's value stands.
        let mut s = Settings { upscaler_scale: "quality".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, Around { f10: Some("[picture]\nresolution = 1920x1080\n"), ..BIG }), None);
        assert!(s.resolution.is_empty());
        assert_eq!(s.upscaler_scale, "quality");
    }

    #[test]
    fn other_screens_and_an_unknown_screen_change_nothing() {
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, Some((3840, 2160)), BIG), None);
        assert!(s.resolution.is_empty());
        assert_eq!(s.screen_fit, "3840x2160");
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, None, BIG), None);
        assert!(s.screen_fit.is_empty(), "decided only once the screen is known");
    }

    const BIG: Around<'static> = Around { f10: None, menu: None, vram_mb: Some(16_304), fixed: false };

    /// Series S's "Game default" is already 1920x1080 or less, and native
    /// there has no room (the known boot crash +0x2219650): never fitted.
    #[test]
    fn series_s_is_never_fitted() {
        // Auto on a 12 GB card is Series S.
        let mut s = Settings { upscaler_scale: "balanced".into(), ..Settings::default() };
        let small = Around { vram_mb: Some(12_282), ..BIG };
        assert_eq!(fit(&mut s, FHD, small), None);
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("", "balanced"));
        // Picked in the launcher, or in F10's console switch, on a big card.
        let mut s = Settings { console: "series-s".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, BIG), None);
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, QHD, Around { menu: Some("console = series-s\n"), ..BIG }), None);
        // Series X picked on a small card is fitted; memory unknown is not.
        let mut s = Settings { console: "series-x".into(), ..Settings::default() };
        assert!(fit(&mut s, QHD, Around { vram_mb: Some(12_282), ..BIG }).is_some());
        let mut s = Settings::default();
        assert!(fit(&mut s, QHD, Around { menu: Some("console = series-x\n"), vram_mb: None, ..BIG }).is_some());
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, QHD, Around { vram_mb: None, ..BIG }), None);
    }

    /// A variable of the player's (More variables, or set before the
    /// launcher started) that fixes the output or the render size wins
    /// over the launcher's rows: nothing is fitted under it.
    #[test]
    fn a_variable_that_fixes_the_output_or_render_size_stops_the_fit() {
        for var in FIXING_VARIABLES {
            assert!(fixed_by(|v| v == *var), "{var}");
        }
        assert!(!fixed_by(|v| v == "LARP_FRAME_RATE"));
        let mut s = Settings { upscaler_scale: "performance".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, Around { fixed: true, ..BIG }), None);
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("", "performance"));
    }

    /// The game's own upscaler renders at two thirds of the output: a
    /// smaller output would render fewer rows, so it is left at 4K.
    #[test]
    fn the_game_own_upscaler_is_not_fitted() {
        let mut s = Settings { upscaler: "off".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, BIG), None);
        assert!(s.resolution.is_empty());
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, QHD, Around { f10: Some("[picture]\nupscaler = OFF\n"), ..BIG }), None);
    }

    /// F10's file is read as the game reads it: any case, and a render size
    /// given as a number.
    #[test]
    fn the_f10_render_size_in_any_case_or_as_a_number() {
        let mut s = Settings::default();
        let f = fit(&mut s, QHD, Around { f10: Some("[picture]\nupscaler_mode = Quality\n"), ..BIG }).expect("fitted");
        assert_eq!(f.scale, Some(("quality".into(), "native")));
        assert_eq!(scale_at("0.667", 2160, 1440), "native");
        assert_eq!(scale_at("0.5", 2160, 1440), "ultra quality");
    }

    #[test]
    fn the_note_says_what_changed() {
        let f = Fitted { resolution: "2560x1440", scale: Some(("performance".into(), "ultra quality")) };
        let w = words(&f);
        assert!(w.contains("2560 x 1440") && w.contains("performance → ultra quality"), "{w}");
        assert!(!words(&Fitted { resolution: "1920x1080", scale: None }).contains('→'));
    }
}
