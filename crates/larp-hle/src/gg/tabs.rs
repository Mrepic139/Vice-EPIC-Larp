//! What the GG Engine menu holds: its tabs, each a list of entries (a
//! setting of the F10 menu by the key its layout uses, one of the GG menu's
//! own preferences, an action, a mod's control), and the menu's preferences
//! with their values.

/// A row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// A setting, by the key `settings::gg_bridge` takes: an option of the
    /// tested page by its key, `+key` a start option, `*name` one of the F10
    /// menu's own rows.
    Setting(&'static str),
    Pref(Pref),
    Act(Act),
    /// The performance panel's size (F2's).
    Perf,
    /// A mod's name over its controls.
    ModHeader(usize),
    /// A mod's control, by its id.
    Mod(usize),
    /// A DLL from the mods folders that registered nothing.
    Loaded(usize),
    /// A mod's controls on the GG Mod menu's pages (F9), by the mod's index.
    InGgMod(usize),
}

impl Entry {
    /// The id it is pinned under in Favorites; none for a row that cannot be pinned.
    pub fn id(self, mod_key: impl Fn(usize) -> Option<String>) -> Option<String> {
        Some(match self {
            Entry::Setting(k) => format!("s:{k}"),
            Entry::Pref(p) => format!("p:{}", p.key()),
            Entry::Act(a) => format!("a:{}", a.key()),
            Entry::Perf => "x:perf".to_owned(),
            Entry::Mod(id) => format!("m:{}", mod_key(id)?),
            Entry::ModHeader(_) | Entry::Loaded(_) | Entry::InGgMod(_) => return None,
        })
    }

    /// The entry pinned as `id`, of those that do not change from run to run (a mod's is looked up apart).
    pub fn from_id(id: &str) -> Option<Entry> {
        let (kind, key) = id.split_once(':')?;
        match kind {
            "s" => SETTING_KEYS
                .iter()
                .find(|&&k| k == key)
                .map(|&k| Entry::Setting(k)),
            "p" => PREFS
                .iter()
                .find(|p| p.key() == key)
                .map(|&p| Entry::Pref(p)),
            "a" => ACTS.iter().find(|a| a.key() == key).map(|&a| Entry::Act(a)),
            "x" if key == "perf" => Some(Entry::Perf),
            _ => None,
        }
    }
}

/// Something the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Opens the F10 menu (the GG menu closes).
    OpenF10,
    /// Starts the game again (asked twice).
    Restart,
    /// The GG menu's preferences back to their defaults (asked twice).
    ResetPrefs,
    /// Unpins every favorite (asked twice).
    ClearFavorites,
    /// The analog trigger keys on or off: their own key is F11, which opens
    /// this menu by default (`gameinput::mouse`).
    AnalogTriggers,
}

const ACTS: [Act; 5] = [
    Act::OpenF10,
    Act::Restart,
    Act::ResetPrefs,
    Act::ClearFavorites,
    Act::AnalogTriggers,
];

impl Act {
    pub fn key(self) -> &'static str {
        match self {
            Act::OpenF10 => "open_f10",
            Act::Restart => "restart",
            Act::ResetPrefs => "reset_prefs",
            Act::ClearFavorites => "clear_favorites",
            Act::AnalogTriggers => "analog_triggers",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Act::OpenF10 => "Full settings (F10)",
            Act::Restart => "Restart the game",
            Act::ResetPrefs => "Reset GG Engine preferences",
            Act::ClearFavorites => "Clear favorites",
            Act::AnalogTriggers => "Analog trigger keys (minigames)",
        }
    }

    pub fn button(self) -> &'static str {
        match self {
            Act::OpenF10 => "Open",
            Act::Restart => "Restart",
            Act::ResetPrefs | Act::ClearFavorites => "Reset",
            Act::AnalogTriggers if crate::modules::gameinput::mouse::analog_triggers_on() => "Turn off",
            Act::AnalogTriggers => "Turn on",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Act::OpenF10 => {
                "Every setting larp has, in the F10 menu: language, resolution, the untested page, controls and keybinds, import and export."
            }
            Act::Restart => {
                "Starts the game again with the same command line, so settings that apply at the next start take effect. Press twice: the first press asks."
            }
            Act::ResetPrefs => {
                "The GG Engine menu's own look and keys back to their defaults (the game's settings are left as they are). Press twice."
            }
            Act::ClearFavorites => "Unpins every row from Favorites. Press twice.",
            Act::AnalogTriggers => {
                "For minigames that want a trigger held part of the way: move right / left raise and lower the left trigger, D-pad up / down the right one. Off at every start; F11 does the same when no GG menu has F11."
            }
        }
    }

    /// Whether it asks for a second press first.
    pub fn asks(self) -> bool {
        !matches!(self, Act::OpenF10 | Act::AnalogTriggers)
    }
}

/// One of the GG menu's own preferences, kept as `gg_*` in the menu's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pref {
    Accent,
    Anim,
    Side,
    Scale,
    Opacity,
    Stats,
    Hints,
    Toasts,
    Key,
    Chord,
    Remember,
    StartHint,
}

pub(super) const PREFS: [Pref; 12] = [
    Pref::Accent,
    Pref::Anim,
    Pref::Side,
    Pref::Scale,
    Pref::Opacity,
    Pref::Stats,
    Pref::Hints,
    Pref::Toasts,
    Pref::Key,
    Pref::Chord,
    Pref::Remember,
    Pref::StartHint,
];

/// The accents: a name, the colour the menu is drawn with, and a second
/// kept with it. The first is the launcher's amber.
pub(super) const ACCENTS: [(&str, (u8, u8, u8), (u8, u8, u8)); 7] = [
    ("Sunset", (0xF5, 0xA5, 0x24), (255, 138, 0)),
    ("Violet", (124, 58, 237), (236, 72, 153)),
    ("Ocean", (14, 165, 233), (34, 211, 238)),
    ("Lime", (132, 204, 22), (16, 185, 129)),
    ("Gold", (250, 204, 21), (245, 158, 11)),
    ("Crimson", (237, 28, 36), (255, 98, 0)),
    ("Ice", (148, 163, 184), (226, 232, 240)),
];

/// The keys the menu can open on, and their virtual-key codes.
pub(super) const KEYS: [(&str, u8); 4] = [
    ("F11", 0x7A),
    ("Insert", 0x2D),
    ("Home", 0x24),
    ("F6", 0x75),
];

/// The controller chords that open the menu, by name (`gg_chord`). Not L3 +
/// R3 by default: clicking both sticks is the game's Focus, which the menu
/// would take from it. A file from before the choice says "on" (L3 + R3,
/// then the only chord): it reads as the default, so Focus is the game's
/// again; "off" stays off.
pub(super) const CHORDS: [&str; 3] = ["RB + D-pad Up", "L3 + R3", "Off"];

/// The animation speeds: their names and how long an animation takes against normal (0: none).
pub(super) const SPEEDS: [(&str, f32); 4] = [
    ("Smooth", 1.4),
    ("Normal", 1.0),
    ("Fast", 0.6),
    ("Off", 0.0),
];

const ON_OFF: &[&str] = &["On", "Off"];

impl Pref {
    pub fn key(self) -> &'static str {
        match self {
            Pref::Accent => "gg_accent",
            Pref::Anim => "gg_animation",
            Pref::Side => "gg_side",
            Pref::Scale => "gg_scale",
            Pref::Opacity => "gg_opacity",
            Pref::Stats => "gg_stats",
            Pref::Hints => "gg_hints",
            Pref::Toasts => "gg_toasts",
            Pref::Key => "gg_key",
            Pref::Chord => "gg_chord",
            Pref::Remember => "gg_remember_tab",
            Pref::StartHint => "gg_start_hint",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Pref::Accent => "Accent colour",
            Pref::Anim => "Animation",
            Pref::Side => "Dock to",
            Pref::Scale => "Menu size",
            Pref::Opacity => "Glass opacity",
            Pref::Stats => "FPS and GPU chips",
            Pref::Hints => "Key hints",
            Pref::Toasts => "Change notices",
            Pref::Key => "Open with",
            Pref::Chord => "Controller: open with",
            Pref::Remember => "Reopen on the last tab",
            Pref::StartHint => "Hint at start",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Pref::Accent => {
                "The gradient the menu is drawn with: the tab pill, switches, sliders and the highlight."
            }
            Pref::Anim => {
                "How the menu moves: opening, the highlight gliding, switches and sliders. Off draws every change at once."
            }
            Pref::Side => "Which edge of the screen the menu stands against, from top to bottom, or the middle.",
            Pref::Scale => "The size of the menu's text and rows, and with it the panel's width (its height is the screen's).",
            Pref::Opacity => "How much of the game shows through the menu's panel.",
            Pref::Stats => "The live frame rate and GPU load in the menu's header.",
            Pref::Hints => "The keys (or buttons) along the bottom of the menu.",
            Pref::Toasts => {
                "A short notice for each change: its new value and whether it applies now or at the next start."
            }
            Pref::Key => "The key that opens and closes the menu. The game never sees it.",
            Pref::Chord => {
                "The buttons that open and close the menu on a controller: the right bumper held with d-pad up, or both sticks clicked (also the game's Focus, which the menu then takes)."
            }
            Pref::Remember => "Open on the tab and row the menu was closed on, after the next start too; else on Home.",
            Pref::StartHint => {
                "A notice at the top of the screen when the game starts, naming the key that opens the menu."
            }
        }
    }

    pub fn values(self) -> Vec<&'static str> {
        match self {
            Pref::Accent => ACCENTS.iter().map(|a| a.0).collect(),
            Pref::Anim => SPEEDS.iter().map(|s| s.0).collect(),
            Pref::Side => vec!["Left", "Right", "Middle"],
            Pref::Scale => vec!["80%", "90%", "100%", "110%", "125%", "150%"],
            Pref::Opacity => vec!["100%", "96%", "92%", "88%", "80%", "70%"],
            Pref::Key => KEYS.iter().map(|k| k.0).collect(),
            Pref::Chord => CHORDS.to_vec(),
            Pref::Stats | Pref::Hints | Pref::Toasts | Pref::Remember | Pref::StartHint => {
                ON_OFF.to_vec()
            }
        }
    }

    pub fn default(self) -> usize {
        match self {
            Pref::Scale => 2,
            Pref::Opacity => 1,
            Pref::Anim => 1,
            // The right edge, as GG Mod.
            Pref::Side => 1,
            _ => 0,
        }
    }

    /// Off-or-on preferences show as a switch (their values are On, Off).
    pub fn switch(self) -> bool {
        self.values() == ON_OFF
    }

    /// Value `i` as the file keeps it.
    pub fn stored(self, i: usize) -> String {
        self.values()
            .get(i)
            .map(|v| v.trim_end_matches('%').to_ascii_lowercase())
            .unwrap_or_default()
    }

    /// The value the file's text names, if any.
    pub fn parse(self, text: &str) -> Option<usize> {
        let t = text.trim().trim_end_matches('%').to_ascii_lowercase();
        (0..self.values().len()).find(|&i| self.stored(i) == t)
    }
}

pub(super) fn scale(i: usize) -> f32 {
    [0.8, 0.9, 1.0, 1.1, 1.25, 1.5]
        .get(i)
        .copied()
        .unwrap_or(1.0)
}

pub(super) fn opacity(i: usize) -> f32 {
    [1.0, 0.96, 0.92, 0.88, 0.80, 0.70]
        .get(i)
        .copied()
        .unwrap_or(0.96)
}

/// A tab: its icon (Segoe MDL2 Assets), the letter for it without that font, its name.
pub(super) struct Tab {
    pub icon: char,
    pub letter: char,
    pub label: &'static str,
    pub about: &'static str,
    pub kind: TabKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabKind {
    /// Its entries never change.
    Fixed(&'static [Entry]),
    Favorites,
    Mods,
}

use Entry::{Act as A, Pref as P, Setting as S};

const HOME: &[Entry] = &[
    S("frame_rate"),
    S("frame_generation"),
    S("upscaler"),
    S("upscaler_mode"),
    S("+graphics_preset"),
    S("first_person"),
    S("motion_blur"),
    Entry::Perf,
    A(Act::OpenF10),
    A(Act::Restart),
];

const VISUALS: &[Entry] = &[
    S("gamma"),
    S("exposure"),
    S("upscaler_sharpening"),
    S("taa"),
    S("motion_blur"),
    S("motion_blur_limit"),
    S("motion_blur_scale"),
    S("texture_detail"),
    S("ray_tracing"),
    S("+graphics_preset"),
    S("hud_placement"),
    S("hud_scale"),
    S("+display_mode"),
    S("+stretch"),
];

const PERFORMANCE: &[Entry] = &[
    S("frame_rate"),
    S("sync_interval"),
    S("frame_generation"),
    S("frame_generator"),
    S("+fg_backend"),
    S("+fsr_version"),
    S("+fsr_fg_version"),
    S("+fsr_fg_swap_chain"),
    S("+fg_async"),
    S("+mfg_unlocker"),
    S("upscaler"),
    S("upscaler_mode"),
    S("scaling_mode"),
    S("resolution"),
    S("reflex"),
    S("antilag2"),
    S("+swap_buffers"),
    S("+pipeline_wait"),
    S("+submit_ahead"),
    S("+stream_budget"),
    S("+card_budget"),
    S("*heap"),
    S("*console"),
    S("+host_wave"),
    S("+released_slots"),
];

const DRIVING: &[Entry] = &[
    S("first_person"),
    S("+vehicle_auto_center"),
    S("+sensitivity"),
    S("+invert_y"),
    S("+wheel_invert"),
    S("*keyboard_driving"),
];

const CONTROLLER: &[Entry] = &[
    S("+controls"),
    S("+prompts"),
    S("+ds_lightbar"),
    S("+ds_triggers"),
    S("+ds_trigger_strength"),
    S("+ds_haptics"),
    S("+haptics_gain"),
    A(Act::AnalogTriggers),
];

const OVERLAY: &[Entry] = &[
    Entry::Perf,
    S("+perf_overlay"),
    S("+panel_shown"),
    S("+panel_corner"),
    S("+panel_scale"),
    S("+panel_opacity"),
    S("+panel_color"),
    S("+panel_small_detail"),
    S("+advisor"),
    S("*style"),
    S("*text"),
    S("*see"),
    S("*clock"),
];

const ENGINE: &[Entry] = &[
    P(Pref::Accent),
    P(Pref::Anim),
    P(Pref::Side),
    P(Pref::Scale),
    P(Pref::Opacity),
    P(Pref::Stats),
    P(Pref::Hints),
    P(Pref::Toasts),
    P(Pref::Key),
    P(Pref::Chord),
    P(Pref::Remember),
    P(Pref::StartHint),
    A(Act::ClearFavorites),
    A(Act::ResetPrefs),
    A(Act::OpenF10),
];

pub(super) const TABS: [Tab; 9] = [
    Tab {
        icon: '\u{E80F}',
        letter: 'H',
        label: "Home",
        about: "The settings changed most while playing, and the frame rate as it is now.",
        kind: TabKind::Fixed(HOME),
    },
    Tab {
        icon: '\u{E706}',
        letter: 'V',
        label: "Visuals",
        about: "How the picture looks: brightness, sharpening, anti-aliasing, motion blur, texture detail and the HUD.",
        kind: TabKind::Fixed(VISUALS),
    },
    Tab {
        icon: '\u{EC4A}',
        letter: 'P',
        label: "Performance",
        about: "Frame rate and pacing, frame generation, upscaling, latency, and the memory larp keeps for the game.",
        kind: TabKind::Fixed(PERFORMANCE),
    },
    Tab {
        icon: '\u{E804}',
        letter: 'D',
        label: "Camera & driving",
        about: "First person, the camera's pull behind cars, mouse sensitivity and inversion, and keyboard driving.",
        kind: TabKind::Fixed(DRIVING),
    },
    Tab {
        icon: '\u{E7FC}',
        letter: 'C',
        label: "Controller",
        about: "Which pad and prompts the game uses, and the DualSense's lightbar, adaptive triggers and haptics.",
        kind: TabKind::Fixed(CONTROLLER),
    },
    Tab {
        icon: '\u{E7F4}',
        letter: 'O',
        label: "Overlay",
        about: "larp's own panels over the game: the performance panel, the corner panel, notices and the F10 menu's look.",
        kind: TabKind::Fixed(OVERLAY),
    },
    Tab {
        icon: '\u{E735}',
        letter: 'F',
        label: "Favorites",
        about: "Rows pinned from any tab (F, or Y on a controller), all in one place.",
        kind: TabKind::Favorites,
    },
    Tab {
        icon: '\u{EA86}',
        letter: 'M',
        label: "Mods",
        about: "Mods that registered with GG Engine, each with its own controls, and every DLL larp loaded from the mods folders.",
        kind: TabKind::Mods,
    },
    Tab {
        icon: '\u{E713}',
        letter: 'S',
        label: "GG settings",
        about: "The GG Engine menu's own look, keys and behaviour. The game's settings are left as they are.",
        kind: TabKind::Fixed(ENGINE),
    },
];

/// Every setting key a tab names (Favorites pins only these).
const SETTING_KEYS: &[&str] = &[
    "frame_rate",
    "frame_generation",
    "upscaler",
    "upscaler_mode",
    "+graphics_preset",
    "first_person",
    "motion_blur",
    "gamma",
    "exposure",
    "upscaler_sharpening",
    "taa",
    "motion_blur_limit",
    "motion_blur_scale",
    "texture_detail",
    "ray_tracing",
    "hud_placement",
    "hud_scale",
    "+display_mode",
    "+stretch",
    "sync_interval",
    "frame_generator",
    "+fg_backend",
    "+fsr_version",
    "+fsr_fg_version",
    "+fsr_fg_swap_chain",
    "+fg_async",
    "+mfg_unlocker",
    "scaling_mode",
    "resolution",
    "reflex",
    "antilag2",
    "+swap_buffers",
    "+pipeline_wait",
    "+submit_ahead",
    "+stream_budget",
    "+card_budget",
    "*heap",
    "*console",
    "+host_wave",
    "+released_slots",
    "+vehicle_auto_center",
    "+sensitivity",
    "+invert_y",
    "+wheel_invert",
    "*keyboard_driving",
    "+controls",
    "+prompts",
    "+ds_lightbar",
    "+ds_triggers",
    "+ds_trigger_strength",
    "+ds_haptics",
    "+haptics_gain",
    "+perf_overlay",
    "+panel_shown",
    "+panel_corner",
    "+panel_scale",
    "+panel_opacity",
    "+panel_color",
    "+panel_small_detail",
    "+advisor",
    "*style",
    "*text",
    "*see",
    "*clock",
];

/// Whether the values are numbers in order (drawn as a slider). The first may be the
/// game's own value (a word) and stays out of it.
pub(super) fn numeric(values: &[String]) -> bool {
    fn number(v: &str) -> Option<f64> {
        let t: String = v
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
            .collect();
        t.parse::<f64>().ok()
    }
    let nums: Vec<f64> = match values.first().map(|v| number(v)) {
        Some(Some(_)) => values.iter().filter_map(|v| number(v)).collect(),
        _ => values.iter().skip(1).filter_map(|v| number(v)).collect(),
    };
    let expected = if values.first().is_some_and(|v| number(v).is_some()) {
        values.len()
    } else {
        values.len().saturating_sub(1)
    };
    nums.len() >= 3
        && nums.len() == expected
        && (nums.windows(2).all(|w| w[1] > w[0]) || nums.windows(2).all(|w| w[1] < w[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_setting_is_one_favorites_knows_and_every_key_is_in_a_tab() {
        let mut in_tabs = Vec::new();
        for t in &TABS {
            if let TabKind::Fixed(list) = t.kind {
                for e in list {
                    if let Entry::Setting(k) = e {
                        assert!(SETTING_KEYS.contains(k), "{k} is not pinnable");
                        in_tabs.push(*k);
                    }
                }
            }
        }
        for k in SETTING_KEYS {
            assert!(in_tabs.contains(k), "{k} is in no tab");
        }
    }

    #[test]
    fn ids_round_trip() {
        for e in [
            Entry::Setting("gamma"),
            Entry::Pref(Pref::Accent),
            Entry::Act(Act::Restart),
            Entry::Act(Act::AnalogTriggers),
            Entry::Perf,
        ] {
            let id = e.id(|_| None).unwrap();
            assert_eq!(Entry::from_id(&id), Some(e));
        }
        assert_eq!(Entry::from_id("s:not_a_key"), None);
        assert_eq!(Entry::ModHeader(0).id(|_| None), None);
    }

    #[test]
    fn preferences_store_and_read_back_their_values() {
        for p in PREFS {
            assert!(p.default() < p.values().len());
            for i in 0..p.values().len() {
                assert_eq!(p.parse(&p.stored(i)), Some(i), "{p:?} {i}");
            }
        }
        assert_eq!(Pref::Scale.parse("125%"), Some(4));
        assert_eq!(Pref::Key.parse("INSERT"), Some(1));
        assert!(Pref::Hints.switch() && !Pref::Accent.switch());
    }

    #[test]
    fn numbers_in_order_make_a_slider() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(numeric(&v(&["Game", "30", "60", "120", "144"])));
        assert!(numeric(&v(&["50 %", "75 %", "100 %"])));
        assert!(!numeric(&v(&["1", "0.25", "0.5", "0.75"])));
        assert!(!numeric(&v(&["Off", "On"])));
        assert!(!numeric(&v(&["Auto", "Xbox", "PlayStation"])));
    }
}
