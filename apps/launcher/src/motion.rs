//! The launcher's motion as plain functions: four durations, the easing
//! curves, how rows stagger in as a page opens, and how a figure counts
//! to a new value. The window (`ui::anim`) reads every animation through
//! these, and "Reduce motion" (Tools page) turns each duration into none.

/// Hover and press: the quickest answer to the pointer.
pub const FAST: f32 = 0.09;
/// Focus rings, colours and fades.
pub const QUICK: f32 = 0.16;
/// What travels: the page indicator, a switch's knob, a page coming in.
pub const MOVE: f32 = 0.26;
/// What draws itself: gauges, bars, charts, and figures counting.
pub const SLOW: f32 = 0.42;
/// A page coming in from the side of the tab picked: one movement, short
/// enough that a quick walk along the tabs never waits on it.
pub const PAGE: f32 = 0.24;

/// Between one row (or section) of a page coming in and the next.
pub const STAGGER: f32 = 0.024;
/// Rows past this many come in with the last staggered one, so that a long
/// page is never still arriving.
pub const STAGGER_ROWS: usize = 14;
/// How far (in points) a page's content rises as it comes in.
pub const RISE: f32 = 10.0;
/// How far (in points) a page comes in from the side of the tab picked.
pub const SLIDE: f32 = 26.0;
/// An indicator gliding to a new tab: its front edge takes this share of
/// the move's time and its back edge [`TRAIL`], so it stretches toward the
/// pick and settles there.
pub const LEAD: f32 = 0.72;
/// The back edge's share (see [`LEAD`]).
pub const TRAIL: f32 = 1.3;

/// `secs`, or none when motion is reduced.
pub fn duration(secs: f32, reduced: bool) -> f32 {
    if reduced { 0.0 } else { secs.max(0.0) }
}

/// How far through an animation of `secs` it is after `elapsed`, 0 to 1
/// (done at once when it lasts no time).
pub fn progress(elapsed: f32, secs: f32) -> f32 {
    if secs <= 0.0 || elapsed.is_nan() {
        return 1.0;
    }
    (elapsed / secs).clamp(0.0, 1.0)
}

fn unit(t: f32) -> f32 {
    if t.is_nan() { 1.0 } else { t.clamp(0.0, 1.0) }
}

/// Fast, then settling: entrances and most changes.
pub fn ease_out(t: f32) -> f32 {
    let t = unit(t);
    1.0 - (1.0 - t).powi(3)
}

/// Sharper than [`ease_out`]: what slides in from the side (toasts).
pub fn ease_out_expo(t: f32) -> f32 {
    let t = unit(t);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2f32.powf(-10.0 * t)
    }
}

/// How springy [`spring`] is: a little under critical damping, so it lands
/// with a settle too small to read as a bounce (well under 1%).
const SPRING_DAMPING: f32 = 0.86;
/// Its natural frequency, in radians per unit of `t`: settled by `t` = 1.
const SPRING_RATE: f32 = 8.6;

/// A spring's step, as iOS moves things in: quick off the mark, easing in
/// with a tiny settle, exactly 1 at the end. What arrives (the welcome's
/// parts, a toast, a page) uses it over 250 to 400 ms.
pub fn spring(t: f32) -> f32 {
    fn raw(t: f32) -> f32 {
        let z = SPRING_DAMPING;
        let w = SPRING_RATE;
        let wd = w * (1.0 - z * z).sqrt();
        1.0 - (-z * w * t).exp() * ((wd * t).cos() + z / (1.0 - z * z).sqrt() * (wd * t).sin())
    }
    let t = unit(t);
    if t >= 1.0 {
        return 1.0;
    }
    // What is left at the end is taken up along the way, so it lands on 1.
    raw(t) + (1.0 - raw(1.0)) * t
}

/// What arrives with [`spring`] grows into place from this much of its
/// size, as it fades in: scale and fade, never from nothing.
pub const ARRIVE_SCALE: f32 = 0.96;

/// The scale of something [`spring`]ing in, `t` (linear) of the way.
pub fn arrive_scale(t: f32) -> f32 {
    lerp(ARRIVE_SCALE, 1.0, spring(t))
}

/// Slow, then fast: what leaves (a toast going, the welcome lifting).
pub fn ease_in(t: f32) -> f32 {
    let t = unit(t);
    t * t * t
}

/// Slow at both ends: what moves from one place to another.
pub fn ease_in_out(t: f32) -> f32 {
    let t = unit(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Past the end by a little (about 7%) and back: a switch's knob only.
pub fn overshoot(t: f32) -> f32 {
    const PULL: f32 = 1.4;
    let t = unit(t) - 1.0;
    1.0 + (PULL + 1.0) * t * t * t + PULL * t * t
}

/// When the `index`th row of a page starts to come in.
pub fn stagger(index: usize) -> f32 {
    index.min(STAGGER_ROWS) as f32 * STAGGER
}

/// How far the `index`th row of a page has come in, `elapsed` seconds after
/// the page opened: 0 (not yet) to 1 (in place).
pub fn entrance(elapsed: f32, index: usize, reduced: bool) -> f32 {
    if reduced {
        return 1.0;
    }
    ease_out(progress(elapsed - stagger(index), MOVE))
}

// The tokens go from quick to slow.
const _: () = assert!(FAST < QUICK && QUICK < MOVE && MOVE < SLOW);
const _: () = assert!(QUICK < PAGE && PAGE < MOVE);

/// How lit a lamp that marks something going (the game running) is in its
/// `second`th second: a quiet beat, full on the even seconds and dimmed on
/// the odd ones, so it can follow a once-a-second redraw and needs no
/// frames of its own. Steady with motion reduced.
pub fn beat(second: u64, reduced: bool) -> f32 {
    if reduced || second.is_multiple_of(2) { 1.0 } else { 0.45 }
}

/// A figure `t` of the way through its count from zero: the number shown
/// at that moment, eased out like every count (`tween_figure`).
pub fn count_up(value: f64, t: f32) -> f64 {
    value * f64::from(ease_out(t))
}

/// From `a` to `b` by `t`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A number inside a figure's text, with how it is written.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Number {
    value: f64,
    decimals: usize,
    /// Digits before the point when written with leading zeros (`05`), so
    /// a count keeps them; 0 otherwise.
    pad: usize,
    /// Thousands apart with commas (`75,312`).
    grouped: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Piece<'a> {
    Text(&'a str),
    Number(Number),
}

/// `text` cut into its numbers and the words between them. A number is
/// digits, with commas only between groups of three and one point before
/// a digit; a sign is left with the words.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut words) = (0, 0);
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        if words < i {
            out.push(Piece::Text(&text[words..i]));
        }
        let (mut int, mut grouped) = (String::new(), false);
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                int.push(bytes[i] as char);
                i += 1;
            } else if bytes[i] == b','
                && bytes.len() >= i + 4
                && bytes[i + 1..i + 4].iter().all(u8::is_ascii_digit)
                && !bytes.get(i + 4).is_some_and(u8::is_ascii_digit)
            {
                grouped = true;
                i += 1;
            } else {
                break;
            }
        }
        let mut frac = String::new();
        if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                frac.push(bytes[i] as char);
                i += 1;
            }
        }
        let value = format!("{int}.{frac}0").parse::<f64>().unwrap_or(0.0);
        let pad = if int.len() > 1 && int.starts_with('0') {
            int.len()
        } else {
            0
        };
        out.push(Piece::Number(Number {
            value,
            decimals: frac.len(),
            pad,
            grouped,
        }));
        words = i;
    }
    if words < text.len() {
        out.push(Piece::Text(&text[words..]));
    }
    out
}

fn write_number(n: Number, value: f64) -> String {
    let decimals = n.decimals;
    let text = format!("{:.decimals$}", value.max(0.0));
    let (int, frac) = text
        .split_once('.')
        .map_or((text.as_str(), None), |(i, f)| (i, Some(f)));
    let mut int = int.to_owned();
    if n.grouped {
        let digits = int.clone();
        int.clear();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                int.push(',');
            }
            int.push(c);
        }
    }
    while int.len() < n.pad {
        int.insert(0, '0');
    }
    match frac {
        Some(f) => format!("{int}.{f}"),
        None => int,
    }
}

/// `to` with each of its numbers `t` of the way there from `from`'s (or
/// from zero, when `from` holds a different count of numbers): a figure
/// counting up as its page opens, or to a new value. Everything but the
/// numbers is `to`'s, and at `t` = 1 it is `to` exactly.
pub fn tween_figure(from: &str, to: &str, t: f32) -> String {
    let t = unit(t);
    if t >= 1.0 {
        return to.to_owned();
    }
    let target = pieces(to);
    let numbers = |p: &[Piece<'_>]| -> Vec<f64> {
        p.iter()
            .filter_map(|p| match p {
                Piece::Number(n) => Some(n.value),
                Piece::Text(_) => None,
            })
            .collect()
    };
    let mut starts = numbers(&pieces(from));
    let count = numbers(&target).len();
    if starts.len() != count {
        starts = vec![0.0; count];
    }
    let mut starts = starts.into_iter();
    let mut out = String::with_capacity(to.len());
    for piece in &target {
        match piece {
            Piece::Text(s) => out.push_str(s),
            Piece::Number(n) => {
                let from = starts.next().unwrap_or(0.0);
                out.push_str(&write_number(*n, from + (n.value - from) * f64::from(t)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURVES: [fn(f32) -> f32; 6] = [ease_out, ease_out_expo, ease_in_out, overshoot, ease_in, spring];

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for curve in CURVES {
            assert!(curve(0.0).abs() < 1e-6);
            assert!((curve(1.0) - 1.0).abs() < 1e-6);
            // Out of range and NaN land on an end, never off the screen.
            assert!(curve(-3.0).abs() < 1e-6);
            assert!((curve(7.0) - 1.0).abs() < 1e-6);
            assert!((curve(f32::NAN) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn entrances_and_moves_never_go_back() {
        for curve in [ease_out, ease_out_expo, ease_in_out, ease_in] {
            let mut last = 0.0;
            for i in 0..=100 {
                let v = curve(i as f32 / 100.0);
                assert!(v >= last - 1e-6, "{i}: {v} < {last}");
                assert!(v <= 1.0 + 1e-6);
                last = v;
            }
        }
        // Ease-out is past half way well before half the time.
        assert!(ease_out(0.3) > 0.5);
        // Ease-in-out is symmetric about the middle.
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        assert!((ease_in_out(0.2) + ease_in_out(0.8) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_spring_is_quick_and_settles_with_barely_a_wobble() {
        assert!(spring(0.25) > 0.6, "{}", spring(0.25));
        let peak = (0..=400).map(|i| spring(i as f32 / 400.0)).fold(0.0, f32::max);
        assert!(peak >= 1.0 && peak < 1.01, "{peak}");
        assert_eq!(spring(1.0), 1.0);
        assert!((arrive_scale(0.0) - ARRIVE_SCALE).abs() < 1e-6);
        assert_eq!(arrive_scale(1.0), 1.0);
    }

    #[test]
    fn leaving_starts_slowly_and_a_page_is_quicker_than_a_move() {
        assert!(ease_in(0.3) < 0.1);
        assert!((ease_in(0.5) - 0.125).abs() < 1e-6);
        assert!((0.18..=0.24).contains(&PAGE));
        assert_eq!(duration(PAGE, true), 0.0);
    }

    #[test]
    fn a_count_up_is_eased_from_zero_and_lands_on_its_value() {
        assert_eq!(count_up(104.2, 0.0), 0.0);
        assert!((count_up(104.2, 1.0) - 104.2).abs() < 1e-9);
        // Eased out: most of the way there by half the time.
        assert!((count_up(100.0, 0.5) - 87.5).abs() < 1e-4);
        let mut last = 0.0;
        for i in 0..=20 {
            let v = count_up(71.3, i as f32 / 20.0);
            assert!(v >= last && v <= 71.3 + 1e-9, "{i}: {v}");
            last = v;
        }
        // The figure as written follows the same curve.
        assert_eq!(tween_figure("", "100 fps", ease_out(0.5)), "88 fps");
    }

    #[test]
    fn the_running_lamp_beats_once_a_second_and_holds_when_reduced() {
        assert_eq!(beat(0, false), 1.0);
        assert!(beat(1, false) < 0.6);
        assert_eq!(beat(2, false), 1.0);
        assert_eq!(beat(1, true), 1.0);
    }

    #[test]
    fn the_switch_overshoot_is_light() {
        let peak = (0..=200)
            .map(|i| overshoot(i as f32 / 200.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.03 && peak < 1.1, "{peak}");
    }

    #[test]
    fn reduce_motion_takes_every_duration_to_none() {
        for secs in [FAST, QUICK, MOVE, SLOW] {
            assert_eq!(duration(secs, false), secs);
            assert_eq!(duration(secs, true), 0.0);
            // Nothing to wait for: done at the first frame.
            assert_eq!(progress(0.0, duration(secs, true)), 1.0);
        }
        assert_eq!(entrance(0.0, 9, true), 1.0);
    }

    #[test]
    fn progress_runs_from_zero_to_one_over_the_duration() {
        assert_eq!(progress(0.0, MOVE), 0.0);
        assert!((progress(MOVE / 2.0, MOVE) - 0.5).abs() < 1e-6);
        assert_eq!(progress(MOVE * 3.0, MOVE), 1.0);
        assert_eq!(progress(-1.0, MOVE), 0.0);
        assert_eq!(progress(f32::NAN, MOVE), 1.0);
    }

    #[test]
    fn rows_come_in_one_after_another_and_a_long_page_is_in_soon() {
        assert_eq!(entrance(0.0, 0, false), 0.0);
        let at = 0.1;
        let rows: Vec<f32> = (0..6).map(|i| entrance(at, i, false)).collect();
        assert!(rows.windows(2).all(|w| w[0] > w[1]), "{rows:?}");
        // Spaced 20 to 30 ms apart.
        assert!((0.02..=0.03).contains(&(stagger(1) - stagger(0))));
        // The hundredth row waits no longer than the last staggered one,
        // and every row is in well under a second.
        assert_eq!(stagger(100), stagger(STAGGER_ROWS));
        assert_eq!(entrance(stagger(STAGGER_ROWS) + MOVE, 100, false), 1.0);
        assert!(stagger(STAGGER_ROWS) + MOVE < 0.75);
    }

    #[test]
    fn figures_count_up_from_zero_keeping_how_they_are_written() {
        assert_eq!(tween_figure("", "104.2 fps", 0.5), "52.1 fps");
        assert_eq!(tween_figure("", "104.2 fps", 0.0), "0.0 fps");
        assert_eq!(tween_figure("", "21.50 ms", 0.5), "10.75 ms");
        assert_eq!(tween_figure("", "24 h 00 min", 0.5), "12 h 00 min");
        assert_eq!(tween_figure("", "3 h 05 min", 0.0), "0 h 00 min");
        assert_eq!(tween_figure("", "75,312 files", 0.5), "37,656 files");
        assert_eq!(tween_figure("", "1,000", 0.0), "0");
        assert_eq!(tween_figure("", "16 GB", 0.25), "4 GB");
        // Signs and words are the target's.
        assert_eq!(
            tween_figure("", "-6.1 fps (-5.5%)", 0.4),
            "-2.4 fps (-2.2%)"
        );
        assert_eq!(tween_figure("", "Empty", 0.5), "Empty");
    }

    #[test]
    fn a_changed_figure_tweens_from_its_old_value() {
        assert_eq!(tween_figure("10.0 fps", "20.0 fps", 0.5), "15.0 fps");
        assert_eq!(
            tween_figure("1,200 files", "1,800 files", 0.5),
            "1,500 files"
        );
        // A different shape counts from zero instead.
        assert_eq!(tween_figure("Counting...", "4.0 GB", 0.5), "2.0 GB");
        // Done is exactly the target, whatever rounding did on the way.
        assert_eq!(tween_figure("1.25", "2.50 ms", 1.0), "2.50 ms");
    }

    #[test]
    fn a_figure_is_read_as_numbers_and_words() {
        assert_eq!(
            pieces("v2.1, 1,234 and 5."),
            vec![
                Piece::Text("v"),
                Piece::Number(Number {
                    value: 2.1,
                    decimals: 1,
                    pad: 0,
                    grouped: false
                }),
                Piece::Text(", "),
                Piece::Number(Number {
                    value: 1234.0,
                    decimals: 0,
                    pad: 0,
                    grouped: true
                }),
                Piece::Text(" and "),
                Piece::Number(Number {
                    value: 5.0,
                    decimals: 0,
                    pad: 0,
                    grouped: false
                }),
                Piece::Text("."),
            ]
        );
    }
}
