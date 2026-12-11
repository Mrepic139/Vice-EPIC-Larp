//! The launcher's colours as plain RGB, so that their contrast is checked
//! by the tests without a window: a warm near-black, three tones of text,
//! one accent (the amber of a sodium streetlight), and green and red kept
//! for figures that got better or worse and for status.

pub type Rgb = [u8; 3];

/// The window behind everything.
pub const BG: Rgb = [0x0E, 0x0D, 0x0C];
/// The play bar, a notice, a table of figures.
pub const PANEL: Rgb = [0x16, 0x15, 0x13];
/// A control's fill, a popup, a toast.
pub const RAISED: Rgb = [0x1F, 0x1D, 0x1A];
/// The rules between sections and rows.
pub const HAIRLINE: Rgb = [0x2A, 0x27, 0x24];
/// A control's outline: a step above the hairline, so it reads as a thing
/// to press rather than a rule.
pub const EDGE: Rgb = [0x3B, 0x37, 0x32];

pub const TEXT: Rgb = [0xED, 0xE8, 0xE0];
pub const SOFT: Rgb = [0xC9, 0xC3, 0xB9];
pub const WEAK: Rgb = [0xA3, 0x9D, 0x93];
/// Only for what is not read as text: indices, disabled controls, ticks.
pub const FAINT: Rgb = [0x6E, 0x69, 0x60];

pub const AMBER: Rgb = [0xF5, 0xA5, 0x24];
pub const GREEN: Rgb = [0x5B, 0xD1, 0x8B];
pub const RED: Rgb = [0xFF, 0x5D, 0x5D];

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2's relative luminance of an sRGB colour.
    fn luminance(c: Rgb) -> f64 {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn body_text_reaches_wcag_aa_on_every_surface() {
        for surface in [BG, PANEL, RAISED] {
            for text in [TEXT, SOFT, WEAK] {
                let ratio = contrast(text, surface);
                assert!(ratio >= 4.5, "{text:?} on {surface:?}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn the_accent_and_the_status_colours_are_readable_as_text() {
        // Deltas, the status of a check and links are written in them.
        for surface in [BG, PANEL, RAISED] {
            for colour in [AMBER, GREEN, RED] {
                let ratio = contrast(colour, surface);
                assert!(ratio >= 4.5, "{colour:?} on {surface:?}: {ratio:.2}");
            }
        }
        // The Play button's label: the background's own colour on amber.
        assert!(contrast(BG, AMBER) >= 4.5);
    }

    #[test]
    fn the_faint_tone_is_for_large_text_and_marks_only() {
        // WCAG's 3:1 for large text and for parts of controls.
        let ratio = contrast(FAINT, BG);
        assert!((3.0..4.5).contains(&ratio), "{ratio:.2}");
    }

    #[test]
    fn surfaces_step_up_from_the_background() {
        let l = [BG, PANEL, RAISED, HAIRLINE, EDGE].map(luminance);
        assert!(l.windows(2).all(|w| w[0] < w[1]), "{l:?}");
    }
}
