//! The Glass welcome's tip: one thing ViceLarp or the game can do, from a
//! pool of over fifty, a different one each start (never one of the last
//! [`super::TIPS_KEPT`] shown while another can be). Each names a key, a
//! page or a row as the launcher or the game names it, and where it can,
//! says where to see it ([`Show`]): "Show me" opens that page, and lights
//! the row.

/// Where a tip's "Show me" goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// A page, by its key (`crate::prefs::PAGES`).
    Page(&'static str),
    /// An option row of a page, by the page's key and the row's name as
    /// the page writes it: the page opens and the row is lit.
    Row(&'static str, &'static str),
    /// The sheet of the launcher's keys (F1).
    Shortcuts,
}

/// What a tip needs of this PC to be worth saying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    /// The in-game menus are on (`mod_menu`).
    ModMenu,
    /// An AMD Radeon card.
    Radeon,
    /// An RX 9000 (RDNA 4), which runs FSR 4.
    Rdna4,
    /// At least this many runs kept.
    Runs(usize),
    /// Save backups are on (`backup_saves`).
    Backups,
}

/// A tip: its id (kept in `welcome_recent`), its words, where "Show me"
/// goes, and what it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tip {
    pub id: &'static str,
    pub text: &'static str,
    pub show: Option<Show>,
    pub needs: Needs,
}

/// What the tips need to know of this PC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TipFacts {
    pub mod_menu: bool,
    pub radeon: bool,
    pub rdna4: bool,
    pub runs: usize,
    pub backups: bool,
}

const fn tip(id: &'static str, text: &'static str, show: Option<Show>, needs: Needs) -> Tip {
    Tip {
        id,
        text,
        show,
        needs,
    }
}

use Needs::*;
use Show::*;

/// Every tip. Ids are kept in `launcher.ini`: an id, once given, keeps its
/// meaning.
pub const TIPS: &[Tip] = &[
    // In game: the menus.
    tip(
        "f9-ggmod",
        "F9 in game opens GG Mod: player, vehicle, weapons, teleport, world and fun pages.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "ggmod-pad",
        "On a controller, RB + D-pad Down opens GG Mod.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "ggmod-search",
        "In GG Mod, press / to search every page at once.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "ggmod-pin",
        "In GG Mod, press F on a row (Y on a controller) to pin it to Quick.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "ggmod-benchmark",
        "The game's benchmark is in GG Mod: Benchmark, then Run benchmark.",
        Some(Page("runs")),
        ModMenu,
    ),
    tip(
        "f11-engine",
        "F11 in game opens GG Engine, the performance and settings menu.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "ggengine-pad",
        "On a controller, RB + D-pad Up opens GG Engine.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "f10-menu",
        "F10 in game opens the settings menu: graphics, controls, console and frame rate.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "f3-kerosene",
        "With Kerosene on, F3 opens its menu in game.",
        Some(Page("controls")),
        ModMenu,
    ),
    tip(
        "f2-overlay",
        "F2 in game shows the frame rate. Press it again for the full panel, once more to hide it.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "f7-first-person",
        "F7 in game switches to the first-person camera.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "f6-cursor",
        "F6 in game frees the mouse cursor, and takes it back.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "f8-vehicle-camera",
        "F8 in game steps the vehicle camera's centring: auto, off, on.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "f5-wheel-keys",
        "At the wheel, F5 turns the on-foot keys on and off.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "mouse-sensitivity",
        "In game, [ and ] turn the mouse sensitivity down and up.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "alt-enter",
        "Alt+Enter in game switches fullscreen on and off.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "pad-settings",
        "On a controller, View + Menu opens the settings menu in game.",
        Some(Page("controls")),
        Nothing,
    ),
    // The launcher's keys.
    tip(
        "ctrl-k",
        "Ctrl+K searches every page, setting and action of the launcher.",
        Some(Shortcuts),
        Nothing,
    ),
    tip(
        "f1-keys",
        "F1 shows every launcher shortcut.",
        Some(Shortcuts),
        Nothing,
    ),
    tip(
        "f5-play",
        "F5, or Ctrl+Enter, starts the game from any page.",
        Some(Shortcuts),
        Nothing,
    ),
    tip(
        "ctrl-pages",
        "Ctrl+1 to Ctrl+8 go straight to each page.",
        Some(Shortcuts),
        Nothing,
    ),
    tip(
        "ctrl-z",
        "Changed a Graphics setting by mistake? Ctrl+Z undoes it while its note shows.",
        Some(Page("graphics")),
        Nothing,
    ),
    tip(
        "drop-zip",
        "Drop a ViceLarp zip on this window and it offers to install it.",
        Some(Page("tools")),
        Nothing,
    ),
    tip(
        "graphics-search",
        "The box at the top of Graphics narrows the page to the settings you type.",
        Some(Page("graphics")),
        Nothing,
    ),
    // Starting, and when something goes wrong.
    tip(
        "safe-mode",
        "Safe mode, beside Play, starts once with every mod off and plain graphics.",
        Some(Page("play")),
        Nothing,
    ),
    tip(
        "repair",
        "Repair install puts back any file of this build that is missing or damaged.",
        Some(Page("tools")),
        Nothing,
    ),
    tip(
        "copy-setup",
        "Copy my setup puts your build, card and settings on the clipboard, for a post or a report.",
        Some(Page("tools")),
        Nothing,
    ),
    tip(
        "test-my-pc",
        "Test my PC, on Runs, makes one benchmark run and a report you can send.",
        Some(Page("runs")),
        Nothing,
    ),
    tip(
        "autopilot",
        "After a crash or a slow run, Autopilot offers one change for the next start, with Undo.",
        Some(Row("tools", "Make changes without asking")),
        Nothing,
    ),
    tip(
        "windows-check",
        "Windows check looks for settings in Windows that cost frames.",
        Some(Page("tools")),
        Nothing,
    ),
    tip(
        "this-pc",
        "This PC, on Tools, shows your card's memory, temperature and clocks.",
        Some(Page("tools")),
        Nothing,
    ),
    tip(
        "all-updates",
        "All updates, on About, lists what changed in each ViceLarp build.",
        Some(Page("about")),
        Nothing,
    ),
    // Backups.
    tip(
        "save-backups",
        "Your saves are copied before every start and after every new save.",
        Some(Row("tools", "Back up saves before every start and after every new save")),
        Backups,
    ),
    tip(
        "save-restore",
        "Save backups keeps copies of your saves, newest first: Restore puts one back.",
        Some(Page("tools")),
        Backups,
    ),
    tip(
        "settings-backups",
        "Back up my settings copies every settings file of ViceLarp, to put back later.",
        Some(Row("tools", "Back up my settings")),
        Nothing,
    ),
    // Graphics.
    tip(
        "perf-profile",
        "A performance profile sets a whole group of graphics values in one step, with Undo.",
        Some(Row("graphics", "Performance profile")),
        Nothing,
    ),
    tip(
        "section-reset",
        "Reset, by a Graphics section's name, puts that section back to ViceLarp's defaults.",
        Some(Page("graphics")),
        Nothing,
    ),
    tip(
        "potato",
        "Weak PC? Potato mode picks smooth over sharp.",
        Some(Row("graphics", "Potato mode")),
        Nothing,
    ),
    tip(
        "hold-fps",
        "Hold my frame rate lowers a few details when frames fall behind the cap, and raises them after.",
        Some(Row("graphics", "Hold my frame rate")),
        Nothing,
    ),
    tip(
        "render-size",
        "A lower render size renders faster and upscales more.",
        Some(Row("graphics", "Render size")),
        Nothing,
    ),
    tip(
        "frame-generation",
        "Frame generation adds generated frames between the rendered ones.",
        Some(Row("graphics", "Frame generation")),
        Nothing,
    ),
    tip(
        "even-pacing",
        "Even frame pacing steadies frame times with frame generation, for a little latency.",
        Some(Row("graphics", "Even frame pacing")),
        Nothing,
    ),
    tip(
        "frame-time-log",
        "The frame-time log writes every frame's time to logs\\frametimes.csv, for graphs.",
        Some(Row("graphics", "Frame-time log")),
        Nothing,
    ),
    tip(
        "where-time-goes",
        "Where frame time goes logs the card's time by kind of work for one run, to find stutter.",
        Some(Row("graphics", "Where frame time goes (one run)")),
        Nothing,
    ),
    tip(
        "skip-intro",
        "Skip the intro movie goes straight to the title screen.",
        Some(Row("graphics", "Skip the intro movie")),
        Nothing,
    ),
    tip(
        "compile-threads",
        "More shader compile threads finish the first start sooner, with the PC busier.",
        Some(Row("graphics", "Shader compile threads")),
        Nothing,
    ),
    tip(
        "fsr-version",
        "On a Radeon, pick the FSR and frame generation versions under AMD FSR.",
        Some(Row("graphics", "FSR version")),
        Radeon,
    ),
    tip(
        "fsr4",
        "On your RX 9000, FSR version Newest runs FSR 4, AMD's machine-learning upscaler.",
        Some(Row("graphics", "FSR version")),
        Rdna4,
    ),
    // Shaders and the next start.
    tip(
        "prep-shaders",
        "Prepare automatically before Play readies the shaders after a driver or ViceLarp update.",
        Some(Row("play", "Prepare automatically before Play")),
        Nothing,
    ),
    tip(
        "prep-away",
        "After a driver update, shaders can be prepared while you are away from the PC.",
        Some(Row("play", "Prepare after a driver update while I'm away")),
        Nothing,
    ),
    tip(
        "power-plan",
        "Power plan can keep the processor's clocks up while the game runs, then put yours back.",
        Some(Row("play", "Power plan")),
        Nothing,
    ),
    tip(
        "minimize",
        "Minimize while playing: the launcher steps aside and comes back when the game closes.",
        Some(Row("play", "Minimize while playing")),
        Nothing,
    ),
    tip(
        "phone-map",
        "Your phone can be the map: open a link on it, on the same Wi-Fi.",
        Some(Row("play", "Your phone becomes the map")),
        ModMenu,
    ),
    tip(
        "resume",
        "With GG Extras, the next start can offer to put you back where you left off.",
        Some(Row("play", "Offer to resume where I left off")),
        ModMenu,
    ),
    // Runs.
    tip(
        "stutter-map",
        "Runs has a stutter map: where the last run hitched, and what caused each one.",
        Some(Page("runs")),
        Runs(1),
    ),
    tip(
        "compare-runs",
        "Compare, on Runs, puts the latest run beside an earlier one, with what changed.",
        Some(Page("runs")),
        Runs(2),
    ),
    tip(
        "share-run",
        "Share, on Runs, makes a picture of a run's figures to post.",
        Some(Page("runs")),
        Runs(1),
    ),
    tip(
        "kept-runs",
        "Runs keeps the figures of your last eight runs, each with the settings it ran with.",
        Some(Page("runs")),
        Nothing,
    ),
    // Controls.
    tip(
        "key-bindings",
        "Key bindings, on Controls: click an action's key, press the new one, then Save.",
        Some(Page("controls")),
        Nothing,
    ),
    tip(
        "keyboard-driving",
        "Keyboard driving: W and S for gas and brake, A and D to steer.",
        Some(Row("controls", "Keyboard driving")),
        Nothing,
    ),
    tip(
        "adaptive-triggers",
        "DualSense and DualShock 4 get adaptive triggers and the light bar, no DS4Windows needed.",
        Some(Row("controls", "Adaptive triggers and light bar")),
        Nothing,
    ),
    // The launcher itself.
    tip(
        "look",
        "Prefer the old look? Pick Classic under Look, on Tools.",
        Some(Row("tools", "Look")),
        Nothing,
    ),
    tip(
        "accent",
        "Accent sets the colour of Play and of each section's main button.",
        Some(Row("about", "Accent")),
        Nothing,
    ),
    tip(
        "density",
        "Compact density draws the rows of every list closer together.",
        Some(Row("about", "Density")),
        Nothing,
    ),
    tip(
        "open-on-play",
        "The launcher opens on the page you left; Open on Play every start changes that.",
        Some(Row("about", "Open on Play every start")),
        Nothing,
    ),
    tip(
        "launcher-text",
        "Launcher text size makes everything in this window bigger.",
        Some(Row("about", "Launcher text size")),
        Nothing,
    ),
    tip(
        "reduce-motion",
        "Reduce motion stills the launcher's animations.",
        Some(Row("tools", "Reduce motion")),
        Nothing,
    ),
    tip(
        "discord",
        "Show what I play lets Discord friends see your card, frame rate and time played.",
        Some(Row("tools", "Show what I play")),
        Nothing,
    ),
    // Language.
    tip(
        "game-language",
        "Subtitles and menus can be in Arabic: see Language.",
        Some(Row("language", "Subtitles and menus")),
        Nothing,
    ),
    tip(
        "game-text-size",
        "Picked a font for the game's text? Language also sets its size and shadow.",
        Some(Row("language", "Text size")),
        Nothing,
    ),
];

impl TipFacts {
    fn allows(&self, needs: Needs) -> bool {
        match needs {
            Nothing => true,
            ModMenu => self.mod_menu,
            Radeon => self.radeon,
            Rdna4 => self.rdna4,
            Runs(n) => self.runs >= n,
            Backups => self.backups,
        }
    }
}

/// This start's tip: one this PC allows, not among `recent` (newest last)
/// while another is allowed; when all were shown lately, the one shown
/// longest ago. `seed` picks among equals.
pub fn pick(facts: &TipFacts, recent: &[String], seed: u64) -> &'static Tip {
    let allowed: Vec<&'static Tip> = TIPS.iter().filter(|t| facts.allows(t.needs)).collect();
    let weights: Vec<u32> = allowed
        .iter()
        .map(|t| u32::from(!recent.iter().any(|r| r == t.id)))
        .collect();
    if let Some(i) = super::weighted(&weights, seed) {
        return allowed[i];
    }
    allowed
        .iter()
        .min_by_key(|t| recent.iter().position(|r| r == t.id).unwrap_or(usize::MAX))
        .copied()
        .unwrap_or(&TIPS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: TipFacts = TipFacts {
        mod_menu: true,
        radeon: true,
        rdna4: true,
        runs: 8,
        backups: true,
    };

    #[test]
    fn there_are_over_fifty_tips_each_short_with_its_own_id() {
        assert!(TIPS.len() >= 50, "{}", TIPS.len());
        let mut ids: Vec<_> = TIPS.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TIPS.len(), "an id is used twice");
        for t in TIPS {
            assert!(t.text.len() <= 96, "{}: {}", t.id, t.text);
            assert!(t.text.ends_with('.'), "{}", t.id);
            assert!(
                t.text
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_uppercase() || !c.is_alphabetic()),
                "{}",
                t.id
            );
            let mut r = super::super::Recent::default();
            r.note(None, Some(t.id));
            assert_eq!(r.tips, vec![t.id.to_owned()], "{} would not be kept", t.id);
        }
    }

    #[test]
    fn no_tip_points_at_what_the_launcher_no_longer_has() {
        // The sidebar's foot (its Look switch, card and tip) is gone, and
        // the welcome no longer plays.
        for t in TIPS {
            let words = t.text.to_lowercase();
            for gone in ["sidebar", "this welcome", "welcome at start"] {
                assert!(!words.contains(gone), "{}: {}", t.id, t.text);
            }
            assert_ne!(t.show, Some(Show::Row("tools", "Welcome at start")), "{}", t.id);
        }
    }

    #[test]
    fn the_figures_a_tip_names_are_the_launchers() {
        // "Runs keeps the figures of your last eight runs".
        assert_eq!(crate::runs::KEPT, 8);
        let kept = TIPS.iter().find(|t| t.id == "kept-runs").map(|t| t.text);
        assert!(kept.is_some_and(|t| t.contains("last eight runs")), "{kept:?}");
        // An RX 9000 tip only on one.
        let radeon = TipFacts { radeon: true, ..TipFacts::default() };
        for seed in 0..400 {
            assert_ne!(pick(&radeon, &[], seed).id, "fsr4");
        }
    }

    #[test]
    fn every_page_a_tip_shows_exists() {
        for t in TIPS {
            match t.show {
                Some(Show::Page(p) | Show::Row(p, _)) => {
                    assert!(crate::prefs::PAGES.contains(&p), "{}: {p}", t.id)
                }
                Some(Show::Shortcuts) | None => {}
            }
        }
    }

    #[test]
    fn a_tip_is_only_said_where_it_applies() {
        let none = TipFacts::default();
        for seed in 0..400 {
            let t = pick(&none, &[], seed);
            assert_eq!(t.needs, Needs::Nothing, "{}", t.id);
        }
        let one_run = TipFacts {
            runs: 1,
            ..TipFacts::default()
        };
        for seed in 0..400 {
            assert_ne!(pick(&one_run, &[], seed).id, "compare-runs");
        }
        // With everything allowed every tip comes up sooner or later.
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..20_000 {
            seen.insert(pick(&ALL, &[], super::super::seed(seed, 0)).id);
        }
        assert_eq!(seen.len(), TIPS.len());
    }

    #[test]
    fn a_tip_never_comes_back_while_it_is_among_the_last_shown() {
        let mut recent = super::super::Recent::default();
        let mut shown: Vec<&str> = Vec::new();
        for start in 0..300u64 {
            let t = pick(
                &TipFacts::default(),
                &recent.tips,
                super::super::seed(1_797_000_000 + start * 3_600, 7),
            );
            let last = &shown[shown.len().saturating_sub(super::super::TIPS_KEPT)..];
            assert!(
                !last.contains(&t.id),
                "start {start}: {} again within {} starts",
                t.id,
                super::super::TIPS_KEPT
            );
            shown.push(t.id);
            recent.note(None, Some(t.id));
            assert!(recent.tips.len() <= super::super::TIPS_KEPT);
        }
        // All shown lately: the one shown longest ago.
        let allowed: Vec<String> = TIPS
            .iter()
            .filter(|t| t.needs == Needs::Nothing)
            .map(|t| t.id.to_owned())
            .collect();
        assert_eq!(pick(&TipFacts::default(), &allowed, 5).id, allowed[0]);
    }
}
