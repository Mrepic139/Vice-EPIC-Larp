//! Which rows the F10 menu shows, in either look: the ones a player needs,
//! and with "Show every option" on all of them.
//!
//! A hidden row is never one that does something unseen: a row with a value
//! of its own, or fixed by the environment, is shown ([`opt`], [`start`]).
//! It then stays until the menu closes ([`keep`]), so that a step through its
//! default does not take the row from under the cursor.

use larp_game::settings::Page;

use super::{State, menu};

/// The switch's key in the menu's own file; no line is off.
const KEY: &str = "all_options";

/// The options shown only with every option on, beside the untested page:
/// those for one problem, a comparison, or a driver. `+key` is a start option.
const RARE: &[&str] = &[
    "draw_scale",
    "game_text_names",
    "motion_blur_limit",
    "motion_blur_scale",
    "nvapi_cvv",
    "scaling_mode",
    "sync_interval",
    "taa",
    "weather_fix",
    "+card_budget",
    "+ds_lightbar",
    "+fg_async",
    "+fg_backend",
    "+font_weight",
    "+fsr_fg_swap_chain",
    "+fsr_fg_version",
    "+fsr_version",
    "+haptics_gain",
    "+host_wave",
    "+panel_color",
    "+panel_corner",
    "+panel_opacity",
    "+panel_small_detail",
    "+pipeline_wait",
    "+potato_preset",
    "+released_slots",
    "+stream_budget",
    "+stretch",
    "+submit_ahead",
    "+swap_buffers",
];

/// The options that do nothing while HDR is off.
const WITH_HDR: &[&str] = &["hdr_paper_white", "hdr_peak_nits"];

/// The hidden rows seen with a value while the menu is open.
#[derive(Default)]
pub(super) struct Kept {
    opts: Vec<usize>,
    starts: Vec<usize>,
}

/// Whether every option is shown.
pub(super) fn all(s: &State) -> bool {
    menu::value(s, KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

pub(super) fn set_all(s: &mut State, on: bool) {
    menu::set_value(s, KEY, on.then_some("on"));
}

/// Whether the option `o` has a row.
pub(super) fn opt(s: &State, o: usize) -> bool {
    let def = s.opts[o].def;
    let hdr = || s.opts.iter().any(|o| o.def.key == "hdr" && (o.wanted == Some(1) || o.env.is_some()));
    let rare = def.page == Page::Untested || RARE.contains(&def.key) || (WITH_HDR.contains(&def.key) && !hdr());
    !rare || all(s) || has_value(s, o) || s.menu.kept.opts.contains(&o)
}

/// Whether the start option `i` has a row.
pub(super) fn start(s: &State, i: usize) -> bool {
    let key = super::extra::STARTS[i].key;
    let rare = RARE.iter().any(|r| r.strip_prefix('+') == Some(key));
    !rare || all(s) || start_has_value(s, i) || s.menu.kept.starts.contains(&i)
}

/// Whether the row of NVIDIA's shader heap is there: only its driver has one.
pub(super) fn heap(s: &State) -> bool {
    all(s) || super::extra::heap().is_some()
}

fn has_value(s: &State, o: usize) -> bool {
    s.opts[o].wanted.is_some() || s.opts[o].env.is_some()
}

fn start_has_value(s: &State, i: usize) -> bool {
    let key = super::extra::STARTS[i].key;
    super::extra::fixed(i)
        || menu::value(s, key).is_some()
        || super::extra::row_preset(key).is_some_and(|preset| super::extra::applied_preset(s) == Some(preset))
}

/// Keeps the rows shown for their value now until the menu closes.
pub(super) fn keep(s: &mut State) {
    if all(s) {
        return;
    }
    for o in 0..s.opts.len() {
        if has_value(s, o) && !s.menu.kept.opts.contains(&o) {
            s.menu.kept.opts.push(o);
        }
    }
    for i in 0..super::extra::STARTS.len() {
        if start_has_value(s, i) && !s.menu.kept.starts.contains(&i) {
            s.menu.kept.starts.push(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(dir: &std::path::Path) -> State {
        std::fs::create_dir_all(dir).expect("a scratch folder");
        State {
            path: dir.join("settings.ini"),
            file: super::super::file::File::parse(""),
            opts: super::super::SETTINGS
                .iter()
                .map(|def| super::super::Opt { def, wanted: None, running: None, queued: None, title: None, env: None })
                .collect(),
            menu: menu::Menu::default(),
            manager: None,
            live: false,
            applied: false,
        }
    }

    /// The text's weight is a row for those who look for it, shown with every option on (or
    /// once it has a value); the font, its size and its shadow stay in sight.
    #[test]
    fn the_text_weight_row_is_rare_and_the_other_text_rows_are_not() {
        assert!(RARE.contains(&"+font_weight"));
        for key in ["+font", "+font_size", "+text_shadow"] {
            assert!(!RARE.contains(&key), "{key}");
        }
    }

    #[test]
    fn every_rare_key_is_an_option() {
        for key in RARE.iter().chain(WITH_HDR) {
            let there = match key.strip_prefix('+') {
                Some(start) => super::super::extra::start(start).is_some(),
                None => super::super::SETTINGS.iter().any(|d| d.key == *key && d.page == Page::Picture),
            };
            assert!(there, "{key}");
        }
    }

    #[test]
    fn a_rare_row_shows_with_every_option_on_or_with_a_value() {
        let _globals = super::super::test_globals();
        let dir = std::env::temp_dir().join(format!("larp-less-rows-{}", std::process::id()));
        let mut s = state(&dir);
        let at = |s: &State, key: &str| s.opts.iter().position(|o| o.def.key == key).expect(key);
        let (grass, taa, rate, nits) = (at(&s, "grass_lod"), at(&s, "taa"), at(&s, "frame_rate"), at(&s, "hdr_peak_nits"));
        let shown = |s: &State| [grass, taa, rate, nits].map(|o| opt(s, o));
        let none = shown(&s);

        set_all(&mut s, true);
        let every = shown(&s);
        set_all(&mut s, false);

        s.opts[grass].wanted = Some(1);
        let with_value = shown(&s);
        keep(&mut s);
        s.opts[grass].wanted = None;
        let back_at_default = shown(&s);
        s.menu.kept = Kept::default();
        let next_time = shown(&s);

        let hdr = at(&s, "hdr");
        s.opts[hdr].wanted = Some(1);
        let with_hdr = shown(&s);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(none, [false, false, true, false]);
        assert_eq!(every, [true; 4]);
        assert_eq!(with_value, [true, false, true, false]);
        assert_eq!(back_at_default, with_value, "not taken from under the cursor");
        assert_eq!(next_time, none);
        assert_eq!(with_hdr, [false, false, true, true]);
    }

    #[test]
    fn a_rare_start_option_shows_with_a_value() {
        let _globals = super::super::test_globals();
        let dir = std::env::temp_dir().join(format!("larp-less-starts-{}", std::process::id()));
        let mut s = state(&dir);
        let i = super::super::extra::start("swap_buffers").unwrap();
        let before = start(&s, i);
        menu::set_value(&mut s, "swap_buffers", Some("3"));
        let after = start(&s, i);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((before, after), (false, true));
    }
}
