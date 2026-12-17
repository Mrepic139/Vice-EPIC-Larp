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
//! (`crate::perfprofile::targets`).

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
/// native. An unknown `scale` reads as the default.
pub fn scale_at(scale: &str, from_h: u32, to_h: u32) -> &'static str {
    let part = SCALES.iter().find(|(name, _)| *name == scale).map_or(0.5, |&(_, p)| p);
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
    /// The render size before and after, where the upscaler's was moved.
    pub scale: Option<(String, &'static str)>,
}

/// Once: the resolution fitted to `display` where nothing chose one.
/// `f10` is the F10 menu's settings file as it is now (none where there
/// is none yet). Decided (`screen_fit` set) once the display is known, so
/// a later "Game default" stays; nothing is decided without a display.
pub fn fit(s: &mut Settings, display: Option<(u32, u32)>, f10: Option<&str>) -> Option<Fitted> {
    let (w, h) = display?;
    if !s.screen_fit.is_empty() {
        return None;
    }
    s.screen_fit = format!("{w}x{h}");
    let resolution = fits(display)?;
    let f10_value = |key: &str| f10.and_then(|t| value_of(t, key)).map(str::trim).filter(|v| !v.is_empty() && *v != "default");
    if !s.resolution.is_empty() || f10_value("resolution").is_some() {
        return None;
    }
    s.resolution = resolution.to_owned();
    let upscaler = if s.upscaler.is_empty() { f10_value("upscaler").unwrap_or("") } else { s.upscaler.as_str() };
    let scale = if upscaler == "off" {
        None
    } else {
        let was = if s.upscaler_scale.is_empty() {
            f10_value("upscaler_mode").unwrap_or(DEFAULT_SCALE).to_owned()
        } else {
            s.upscaler_scale.clone()
        };
        let now = scale_at(&was, GAME_DEFAULT_HEIGHT, height_of(resolution).unwrap_or(GAME_DEFAULT_HEIGHT));
        s.upscaler_scale = now.to_owned();
        Some((was, now))
    };
    Some(Fitted { resolution, scale })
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
        let f = fit(&mut s, QHD, None).expect("fitted");
        assert_eq!(f.resolution, "2560x1440");
        assert_eq!(f.scale, Some(("balanced".into(), "ultra quality")));
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("2560x1440", "ultra quality"));
        assert_eq!(s.screen_fit, "2560x1440");
        // Put back to Game default: it stays.
        s.resolution.clear();
        assert_eq!(fit(&mut s, QHD, None), None);
        assert!(s.resolution.is_empty());
    }

    #[test]
    fn the_render_size_left_to_f10_is_read_from_its_file_or_the_default() {
        let mut s = Settings::default();
        let f = fit(&mut s, QHD, Some("[picture]\nupscaler_mode = quality\n")).expect("fitted");
        assert_eq!(f.scale, Some(("quality".into(), "native")));
        let mut s = Settings::default();
        let f = fit(&mut s, FHD, Some("[picture]\nframe_rate = 120\n")).expect("fitted");
        assert_eq!((f.resolution, f.scale), ("1920x1080", Some(("performance".into(), "native"))));
    }

    #[test]
    fn a_resolution_chosen_anywhere_is_never_changed() {
        let mut s = Settings { resolution: "3840x2160".into(), upscaler_scale: "quality".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, None), None);
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("3840x2160", "quality"));
        assert_eq!(s.screen_fit, "2560x1440", "decided");
        // Picked in F10: the file's value stands.
        let mut s = Settings { upscaler_scale: "quality".into(), ..Settings::default() };
        assert_eq!(fit(&mut s, QHD, Some("[picture]\nresolution = 1920x1080\n")), None);
        assert!(s.resolution.is_empty());
        assert_eq!(s.upscaler_scale, "quality");
    }

    #[test]
    fn other_screens_and_an_unknown_screen_change_nothing() {
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, Some((3840, 2160)), None), None);
        assert!(s.resolution.is_empty());
        assert_eq!(s.screen_fit, "3840x2160");
        let mut s = Settings::default();
        assert_eq!(fit(&mut s, None, None), None);
        assert!(s.screen_fit.is_empty(), "decided only once the screen is known");
    }

    #[test]
    fn the_game_own_upscaler_keeps_its_render_size() {
        let mut s = Settings { upscaler: "off".into(), ..Settings::default() };
        let f = fit(&mut s, QHD, None).expect("fitted");
        assert_eq!(f.scale, None);
        assert!(s.upscaler_scale.is_empty());
        let mut s = Settings::default();
        let f = fit(&mut s, QHD, Some("[picture]\nupscaler = off\n")).expect("fitted");
        assert_eq!(f.scale, None);
    }

    #[test]
    fn the_note_says_what_changed() {
        let f = Fitted { resolution: "2560x1440", scale: Some(("performance".into(), "ultra quality")) };
        let w = words(&f);
        assert!(w.contains("2560 x 1440") && w.contains("performance → ultra quality"), "{w}");
        assert!(!words(&Fitted { resolution: "1920x1080", scale: None }).contains('→'));
    }
}
