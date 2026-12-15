//! A dead zone and a response curve for each stick of a host pad, from
//! `controls.ini`, applied before the title reads the pad (under the
//! title's own dead zone, which still applies after it):
//!
//! - `left_stick_dead_zone`, `right_stick_dead_zone`: percent of the
//!   stick's travel that reads as centred, 0 to 40. For a worn stick that
//!   drifts with nothing touching it.
//! - `left_stick_curve`, `right_stick_curve`: the power the travel past
//!   the dead zone is raised to, 0.5 to 3. 1 is straight; above 1 turns
//!   slowly near the middle (small aim moves) and as fast at full tilt.
//!
//! Unset, or 0 and 1: the pad's own values, as before. Only host pads are
//! shaped: the keyboard's stand-in, the mouse's stick and the keys mapped
//! onto a pad are not, and the in-game menus read the pad as it is.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use super::PadState;

/// The widest dead zone `controls.ini` can set.
pub(super) const MOST_DEAD: f32 = 0.4;
/// The flattest and the steepest curve.
pub(super) const CURVES: (f32, f32) = (0.5, 3.0);

/// One stick's dead zone (part of its travel, 0 to [`MOST_DEAD`]) and curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stick {
    pub dead: f32,
    pub curve: f32,
}

impl Stick {
    /// The pad's own values.
    pub const RAW: Stick = Stick { dead: 0.0, curve: 1.0 };

    pub fn is_raw(self) -> bool {
        self == Self::RAW
    }

    /// `side` (`left`, `right`) as `controls.ini` sets it; anything
    /// unreadable is that half left as the pad has it.
    pub fn from_entries(entries: &HashMap<String, String>, side: &str) -> Stick {
        let number = |key: String| {
            entries
                .get(&key)
                .and_then(|v| v.trim().trim_end_matches('%').trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
        };
        Stick {
            dead: number(format!("{side}_stick_dead_zone")).map_or(0.0, |p| (p / 100.0).clamp(0.0, MOST_DEAD)),
            curve: number(format!("{side}_stick_curve")).map_or(1.0, |c| c.clamp(CURVES.0, CURVES.1)),
        }
    }

    /// The stick at `x`, `y` (-1 to 1) as the title is given it: radial, so
    /// the direction stays; past the dead zone the travel starts again
    /// from 0, raised to the curve.
    pub fn shape(self, x: f32, y: f32) -> (f32, f32) {
        if self.is_raw() {
            return (x, y);
        }
        let length = x.hypot(y);
        // (Also a reading that is not a number.)
        if !(length > self.dead) {
            return (0.0, 0.0);
        }
        let past = (length - self.dead) / (1.0 - self.dead);
        let k = past.powf(self.curve) / length;
        ((x * k).clamp(-1.0, 1.0), (y * k).clamp(-1.0, 1.0))
    }
}

static LEFT_DEAD: AtomicU32 = AtomicU32::new(0);
static LEFT_CURVE: AtomicU32 = AtomicU32::new(0x3f80_0000);
static RIGHT_DEAD: AtomicU32 = AtomicU32::new(0);
static RIGHT_CURVE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// Takes the sticks from `controls.ini`'s entries (at its read, and each
/// time the F10 menu saves it).
pub(super) fn set(entries: &HashMap<String, String>) {
    let (left, right) = (Stick::from_entries(entries, "left"), Stick::from_entries(entries, "right"));
    if (left, right) != current() && !(left.is_raw() && right.is_raw()) {
        tracing::info!(
            left_dead_zone = left.dead,
            left_curve = left.curve,
            right_dead_zone = right.dead,
            right_curve = right.curve,
            "controller sticks shaped (controls.ini)"
        );
    }
    LEFT_DEAD.store(left.dead.to_bits(), Ordering::Relaxed);
    LEFT_CURVE.store(left.curve.to_bits(), Ordering::Relaxed);
    RIGHT_DEAD.store(right.dead.to_bits(), Ordering::Relaxed);
    RIGHT_CURVE.store(right.curve.to_bits(), Ordering::Relaxed);
}

/// The left and right sticks as set now.
pub(super) fn current() -> (Stick, Stick) {
    let get = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    (
        Stick { dead: get(&LEFT_DEAD), curve: get(&LEFT_CURVE) },
        Stick { dead: get(&RIGHT_DEAD), curve: get(&RIGHT_CURVE) },
    )
}

/// `pad` with both sticks shaped; buttons and triggers as they are.
pub(super) fn apply(pad: PadState, left: Stick, right: Stick) -> PadState {
    let (left_x, left_y) = left.shape(pad.left_x, pad.left_y);
    let (right_x, right_y) = right.shape(pad.right_x, pad.right_y);
    PadState { left_x, left_y, right_x, right_y, ..pad }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[test]
    fn unset_and_straight_leave_every_reading_as_the_pad_gave_it() {
        let none = Stick::from_entries(&HashMap::new(), "left");
        assert!(none.is_raw());
        let zero = Stick::from_entries(&entries(&[("left_stick_dead_zone", "0"), ("left_stick_curve", "1")]), "left");
        assert!(zero.is_raw());
        for (x, y) in [(0.0, 0.0), (0.03, -0.02), (0.7, 0.7), (-1.0, 1.0), (f32::NAN, 0.5)] {
            let (sx, sy) = zero.shape(x, y);
            assert!(sx.to_bits() == x.to_bits() && sy.to_bits() == y.to_bits(), "{x} {y}");
        }
        // Unreadable halves are the pad's own.
        let junk = Stick::from_entries(&entries(&[("right_stick_dead_zone", "lots"), ("right_stick_curve", "inf")]), "right");
        assert!(junk.is_raw());
    }

    #[test]
    fn the_dead_zone_centres_drift_and_the_travel_past_it_starts_again_from_zero() {
        let s = Stick::from_entries(&entries(&[("left_stick_dead_zone", "15%")]), "left");
        assert_eq!(s, Stick { dead: 0.15, curve: 1.0 });
        // Drift inside it: centred.
        assert_eq!(s.shape(0.1, -0.08), (0.0, 0.0));
        assert_eq!(s.shape(0.15, 0.0), (0.0, 0.0));
        // Half way past it: half.
        assert!(near(s.shape(0.575, 0.0), (0.5, 0.0)));
        // Full tilt stays full tilt, the direction kept.
        assert!(near(s.shape(0.0, -1.0), (0.0, -1.0)));
        let (x, y) = s.shape(0.4, 0.3);
        assert!((y / x - 0.75).abs() < 1e-5);
        // Wider than the most is the most.
        let wide = Stick::from_entries(&entries(&[("left_stick_dead_zone", "90")]), "left");
        assert_eq!(wide.dead, MOST_DEAD);
    }

    #[test]
    fn a_curve_above_one_is_finer_near_the_middle_and_the_same_at_full_tilt() {
        let s = Stick::from_entries(&entries(&[("right_stick_curve", "2")]), "right");
        assert_eq!(s, Stick { dead: 0.0, curve: 2.0 });
        assert!(near(s.shape(0.5, 0.0), (0.25, 0.0)));
        assert!(near(s.shape(-1.0, 0.0), (-1.0, 0.0)));
        // A corner past the unit circle is clamped to the axes' range.
        let (x, y) = s.shape(1.0, 1.0);
        assert!(x <= 1.0 && y <= 1.0 && x > 0.99 && y > 0.99);
        let flat = Stick::from_entries(&entries(&[("right_stick_curve", "0.1")]), "right");
        assert_eq!(flat.curve, CURVES.0);
    }

    #[test]
    fn only_the_sticks_change_and_each_by_its_own_setting() {
        let pad = PadState {
            buttons: 0x30,
            left_trigger: 0.4,
            right_trigger: 1.0,
            left_x: 0.1,
            left_y: 0.0,
            right_x: 0.5,
            right_y: 0.0,
        };
        let left = Stick { dead: 0.2, curve: 1.0 };
        let right = Stick { dead: 0.0, curve: 2.0 };
        let out = apply(pad, left, right);
        assert_eq!((out.buttons, out.left_trigger, out.right_trigger), (0x30, 0.4, 1.0));
        assert_eq!((out.left_x, out.left_y), (0.0, 0.0));
        assert!(near((out.right_x, out.right_y), (0.25, 0.0)));
        assert_eq!(apply(pad, Stick::RAW, Stick::RAW), pad);
    }
}
