//! Potato mode: one switch for a weak PC (a card with 4 GB of its own
//! memory, a processor with few cores), smooth over sharp.
//!
//! It only sets what the launcher already has. Graphics settings only move
//! downward; the legacy compatibility switch is enabled only when the card
//! check says the fallback is needed. The player's own values are kept in
//! `launcher.ini` and put back when it is turned off, except where the player
//! changed one since (theirs stays).
//! On top, streamed textures go two levels coarser (`LARP_TEXTURE_DETAIL`,
//! the game's own variable) while it is on.
//!
//! Off by default. The page turns it on in two clicks: the first shows
//! what changes ([`changes`]), the second applies it ([`apply`]).

use crate::config::{self, Choice, Settings};

/// The texture detail potato mode asks for (`LARP_TEXTURE_DETAIL`).
pub const TEXTURE_DETAIL: &str = "2 levels down";

/// The frame-rate cap potato mode holds.
const FRAME_RATE: &str = "30";

/// The output size potato mode lowers to.
const RESOLUTION: &str = "1664x936";

/// The render size potato mode lowers to (half the output on each side).
const RENDER_SIZE: &str = "performance";

/// A launcher setting potato mode can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Console,
    Resolution,
    FrameRate,
    Upscaler,
    UpscalerScale,
    FrameGeneration,
    CompileThreads,
    EvenPacing,
    CardTimes,
    OldCard,
}

/// Every field, in the order the page lists them.
pub const FIELDS: &[Field] = &[
    Field::Console,
    Field::Resolution,
    Field::Upscaler,
    Field::UpscalerScale,
    Field::FrameGeneration,
    Field::FrameRate,
    Field::EvenPacing,
    Field::CompileThreads,
    Field::CardTimes,
    Field::OldCard,
];

/// Output sizes from the smallest, for "only ever lowers".
const SIZES_UP: &[&str] = &["1280x720", "1664x936", "1920x1080", "2560x1440", "3440x1440", "3840x2160", "5120x1440"];

/// Render sizes from the smallest.
const SCALES_UP: &[&str] = &["ultra performance", "performance", "balanced", "quality", "ultra quality", "native"];

fn on_off(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

fn index(list: &[&str], v: &str) -> Option<usize> {
    list.iter().position(|x| *x == v)
}

impl Field {
    /// The key kept in the backup line (the `launcher.ini` key).
    pub fn key(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Resolution => "resolution",
            Self::FrameRate => "frame_rate",
            Self::Upscaler => "upscaler",
            Self::UpscalerScale => "upscaler_scale",
            Self::FrameGeneration => "frame_generation",
            Self::CompileThreads => "compile_threads",
            Self::EvenPacing => "even_pacing",
            Self::CardTimes => "card_times",
            Self::OldCard => "old_card",
        }
    }

    /// The setting's name on the page.
    pub fn name(self) -> &'static str {
        match self {
            Self::Console => "Console profile",
            Self::Resolution => "Resolution",
            Self::FrameRate => "Frame-rate cap",
            Self::Upscaler => "Upscaler",
            Self::UpscalerScale => "Render size",
            Self::FrameGeneration => "Frame generation",
            Self::CompileThreads => "Shader compile threads",
            Self::EvenPacing => "Even frame pacing",
            Self::CardTimes => "Where frame time goes",
            Self::OldCard => "Old graphics card compatibility",
        }
    }

    fn choices(self) -> Option<&'static [Choice]> {
        Some(match self {
            Self::Console => config::CONSOLES,
            Self::Resolution => config::RESOLUTIONS,
            Self::FrameRate => config::FRAME_RATES,
            Self::Upscaler => config::UPSCALERS,
            Self::UpscalerScale => config::UPSCALER_SCALES,
            Self::FrameGeneration => config::FRAME_GENERATIONS,
            Self::CompileThreads => config::COMPILE_THREADS,
            Self::EvenPacing | Self::CardTimes | Self::OldCard => return None,
        })
    }

    /// The value as `launcher.ini` keeps it (`1` / `0` for a switch).
    pub fn get(self, s: &Settings) -> String {
        match self {
            Self::Console => s.console.clone(),
            Self::Resolution => s.resolution.clone(),
            Self::FrameRate => s.frame_rate.clone(),
            Self::Upscaler => s.upscaler.clone(),
            Self::UpscalerScale => s.upscaler_scale.clone(),
            Self::FrameGeneration => s.frame_generation.clone(),
            Self::CompileThreads => s.compile_threads.clone(),
            Self::EvenPacing => on_off(s.even_pacing).into(),
            Self::CardTimes => on_off(s.card_times).into(),
            Self::OldCard => on_off(s.old_card).into(),
        }
    }

    /// Sets the value if it is one the launcher could have set itself (a
    /// hand-edited backup cannot hand `larp.exe` anything else).
    fn set(self, s: &mut Settings, v: &str) -> bool {
        let v = v.trim();
        if let Some(choices) = self.choices() {
            if !choices.iter().any(|c| c.0 == v) {
                return false;
            }
        } else if !matches!(v, "0" | "1") {
            return false;
        }
        let v = v.to_owned();
        match self {
            Self::Console => s.console = v,
            Self::Resolution => s.resolution = v,
            Self::FrameRate => s.frame_rate = v,
            Self::Upscaler => s.upscaler = v,
            Self::UpscalerScale => s.upscaler_scale = v,
            Self::FrameGeneration => s.frame_generation = v,
            Self::CompileThreads => s.compile_threads = v,
            Self::EvenPacing => s.even_pacing = v == "1",
            Self::CardTimes => s.card_times = v == "1",
            Self::OldCard => s.old_card = v == "1",
        }
        true
    }

    /// The value in words.
    pub fn words(self, v: &str) -> String {
        match self.choices() {
            Some(choices) => config::label(choices, v),
            None => if v == "1" { "On" } else { "Off" }.into(),
        }
    }

    /// What Potato mode sets this field to from `now`; `None` keeps it
    /// (already at or below the profile value, or already enabled).
    pub fn potato(self, now: &str) -> Option<&'static str> {
        let to = match self {
            // The console's smaller memory profile.
            Self::Console => "series-s",
            // "Game default" may be any size: lowered too.
            Self::Resolution => match index(SIZES_UP, now) {
                Some(i) if i <= index(SIZES_UP, RESOLUTION).unwrap_or(0) => return None,
                _ => RESOLUTION,
            },
            Self::FrameRate => match now.parse::<u32>() {
                Ok(n) if n <= 30 => return None,
                _ => FRAME_RATE,
            },
            // An upscaler the player picked stays; none (or the game's own)
            // becomes FSR, which runs on every card.
            Self::Upscaler => match now {
                "fsr" | "dlss" | "dittosr" => return None,
                _ => "fsr",
            },
            Self::UpscalerScale => match index(SCALES_UP, now) {
                Some(i) if i <= index(SCALES_UP, RENDER_SIZE).unwrap_or(0) => return None,
                _ => RENDER_SIZE,
            },
            // Generated frames take memory on the card, and from 30 they
            // look and feel worse than none.
            Self::FrameGeneration => "off",
            // Automatic sizes the compilers by the processor and the PC's
            // memory (`larp_gpu::pipeline::make`); "high" asks for three
            // quarters of the threads whatever the memory. "Low" is lighter
            // still and stays.
            Self::CompileThreads => match now {
                "low" => return None,
                _ => "",
            },
            Self::EvenPacing => "1",
            Self::CardTimes => "0",
            Self::OldCard => {
                if now == "1" {
                    return None;
                }
                "1"
            }
        };
        (to != now).then_some(to)
    }
}

/// One line of what potato mode changes: the setting, from, to (in words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: &'static str,
    pub from: String,
    pub to: String,
}

/// What turning potato mode on changes from `s`, the texture line last
/// (it changes whatever the settings are).
pub fn changes(s: &Settings) -> Vec<Change> {
    changes_with_legacy(s, false)
}

/// The changes for a card that needs the legacy graphics path: its switch
/// is included in the same review as the lower graphics settings.
pub fn changes_with_legacy(s: &Settings, legacy_gpu: bool) -> Vec<Change> {
    let mut out: Vec<Change> = FIELDS
        .iter()
        .filter_map(|&f| {
            if f == Field::OldCard && !legacy_gpu {
                return None;
            }
            let now = f.get(s);
            f.potato(&now).map(|to| Change {
                name: f.name(),
                from: f.words(&now),
                to: f.words(to),
            })
        })
        .collect();
    if !texture_set_by_hand(s) {
        out.push(Change {
            name: "Texture detail",
            from: "Full".into(),
            to: "2 levels down".into(),
        });
    }
    out
}

/// Whether the extra variables set the texture detail themselves (they win).
fn texture_set_by_hand(s: &Settings) -> bool {
    config::extra_vars(&s.extra_env)
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("LARP_TEXTURE_DETAIL"))
}

/// Turns potato mode on: the values it changes are kept in
/// `s.potato_backup` first. Nothing happens if it is on already.
pub fn apply(s: &mut Settings) {
    apply_with_legacy(s, false);
}

/// Applies Potato mode and, only for a card that needs it, enables the
/// legacy graphics fallback in the same undoable settings backup.
pub fn apply_with_legacy(s: &mut Settings, legacy_gpu: bool) {
    if s.potato {
        if legacy_gpu && !s.old_card {
            // Newer backups already hold the original value. Older ones do
            // not; in that case, the current off value is the restore point.
            if !s.potato_backup.split('|').any(|part| part.starts_with("old_card:")) {
                let separator = if s.potato_backup.is_empty() { "" } else { "|" };
                s.potato_backup.push_str(&format!("{separator}old_card:0"));
            }
            s.old_card = true;
        }
        return;
    }
    let mut backup = Vec::new();
    for &f in FIELDS {
        let now = f.get(s);
        if f == Field::OldCard {
            // Keep the original switch value even when this card does not
            // need the fallback. A later manual enable while Potato is on
            // can then be undone without losing a value the player had.
            backup.push(format!("{}:{now}", f.key()));
            if legacy_gpu && now == "0" {
                f.set(s, "1");
            }
            continue;
        }
        if let Some(to) = f.potato(&now) {
            backup.push(format!("{}:{now}", f.key()));
            f.set(s, to);
        }
    }
    s.potato_backup = backup.join("|");
    s.potato = true;
}

/// Turns potato mode off and puts the kept values back; a setting the
/// player changed since it went on keeps the player's newer choice. Returns
/// how many settings were put back.
pub fn undo(s: &mut Settings) -> usize {
    let mut put = 0;
    for part in s.potato_backup.clone().split('|') {
        let Some((key, was)) = part.split_once(':') else {
            continue;
        };
        let Some(f) = FIELDS.iter().copied().find(|f| f.key() == key) else {
            continue;
        };
        // Still what potato set (from the value kept): put the old one back.
        let now = f.get(s);
        if f.potato(was) == Some(now.as_str()) && f.set(s, was) {
            put += 1;
        }
    }
    s.potato = false;
    s.potato_backup.clear();
    put
}

/// The two-click switch on the page: the first click shows what changes,
/// the second applies it. Anything else (another page, Escape, Cancel)
/// takes the first click back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Confirm {
    #[default]
    Idle,
    Asked,
}

impl Confirm {
    /// The switch was clicked while off: the first click only asks.
    pub fn click(&mut self) {
        *self = Self::Asked;
    }

    /// "Apply potato mode": true (apply it) only after the first click.
    pub fn confirm(&mut self) -> bool {
        let asked = *self == Self::Asked;
        *self = Self::Idle;
        asked
    }

    pub fn cancel(&mut self) {
        *self = Self::Idle;
    }

    pub fn asked(self) -> bool {
        self == Self::Asked
    }
}

/// Whether the card is one potato mode is made for: 6 GB of its own
/// memory or less (0: not known).
pub fn suits(vram_mb: u64) -> bool {
    vram_mb > 0 && vram_mb <= 6 * 1024
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine() -> Settings {
        Settings {
            console: "series-x".into(),
            resolution: "2560x1440".into(),
            frame_rate: "120".into(),
            upscaler: "fsr".into(),
            upscaler_scale: "balanced".into(),
            frame_generation: "2x".into(),
            compile_threads: "high".into(),
            even_pacing: false,
            card_times: true,
            ..Settings::default()
        }
    }

    #[test]
    fn off_by_default_and_kept_off_through_the_file() {
        let s = Settings::default();
        assert!(!s.potato);
        assert!(s.potato_backup.is_empty());
        let back = Settings::parse(&s.to_ini());
        assert!(!back.potato);
        assert!(!back.environment(&test_layout()).iter().any(|(k, _)| k == "LARP_TEXTURE_DETAIL"));
    }

    #[test]
    fn one_click_does_not_apply_two_do() {
        let mut c = Confirm::default();
        assert!(!c.confirm(), "Apply without the first click does nothing");
        c.click();
        assert!(c.asked());
        c.cancel();
        assert!(!c.confirm(), "a cancelled first click does not count");
        c.click();
        assert!(c.confirm());
        assert!(!c.asked(), "each apply needs its own first click");
        assert!(!c.confirm());
    }

    #[test]
    fn apply_lowers_and_undo_puts_every_value_back() {
        let before = mine();
        let mut s = before.clone();
        apply(&mut s);
        assert!(s.potato);
        assert_eq!(s.console, "series-s");
        assert_eq!(s.resolution, "1664x936");
        assert_eq!(s.frame_rate, "30");
        assert_eq!(s.upscaler, "fsr");
        assert_eq!(s.upscaler_scale, "performance");
        assert_eq!(s.frame_generation, "off");
        assert_eq!(s.compile_threads, "");
        assert!(s.even_pacing);
        assert!(!s.card_times);
        let env = s.environment(&test_layout());
        assert!(env.contains(&("LARP_TEXTURE_DETAIL".into(), TEXTURE_DETAIL.into())));

        // Kept across a restart of the launcher.
        let mut s = Settings::parse(&s.to_ini());
        assert!(s.potato);
        assert_eq!(undo(&mut s), 8, "the upscaler was FSR already");
        assert!(!s.potato);
        assert!(s.potato_backup.is_empty());
        assert_eq!(s, before);
    }

    #[test]
    fn only_ever_lowers() {
        let mut s = Settings {
            resolution: "1280x720".into(),
            frame_rate: "30".into(),
            upscaler: "dlss".into(),
            upscaler_scale: "ultra performance".into(),
            compile_threads: "low".into(),
            ..Settings::default()
        };
        apply(&mut s);
        assert_eq!(s.resolution, "1280x720");
        assert_eq!(s.frame_rate, "30");
        assert_eq!(s.upscaler, "dlss");
        assert_eq!(s.upscaler_scale, "ultra performance");
        assert_eq!(s.compile_threads, "low");
        // "Game default" sizes and "F10 menu decides" are lowered too.
        let mut s = Settings::default();
        apply(&mut s);
        assert_eq!((s.resolution.as_str(), s.upscaler_scale.as_str()), ("1664x936", "performance"));
        assert_eq!((s.frame_rate.as_str(), s.upscaler.as_str()), ("30", "fsr"));
    }

    #[test]
    fn a_setting_changed_while_on_keeps_the_newer_choice() {
        let mut s = mine();
        apply(&mut s);
        s.frame_rate = "40".into();
        undo(&mut s);
        assert_eq!(s.frame_rate, "40");
        assert_eq!(s.resolution, "2560x1440");
    }

    #[test]
    fn a_hand_edited_backup_cannot_set_what_the_launcher_would_not() {
        let mut s = Settings::default();
        apply(&mut s);
        s.potato_backup = "frame_rate:9999|console:../x|even_pacing:yes|nonsense".into();
        undo(&mut s);
        assert_eq!(s.frame_rate, "30");
        assert_eq!(s.console, "series-s");
        assert!(s.even_pacing);
        assert!(!s.potato);
    }

    #[test]
    fn changes_lists_only_what_moves_and_the_textures() {
        let c = changes(&mine());
        assert_eq!(c.len(), 9);
        assert_eq!(c.last().unwrap().name, "Texture detail");
        let fps = c.iter().find(|c| c.name == "Frame-rate cap").unwrap();
        assert_eq!((fps.from.as_str(), fps.to.as_str()), ("120 fps", "30 fps"));
        // The extra variables' own texture detail wins, so it is not promised.
        let mut s = mine();
        s.extra_env = "LARP_TEXTURE_DETAIL=full".into();
        assert!(changes(&s).iter().all(|c| c.name != "Texture detail"));
        // Applying twice changes nothing more.
        let mut s = mine();
        apply(&mut s);
        let kept = s.potato_backup.clone();
        apply(&mut s);
        assert_eq!(s.potato_backup, kept);
    }

    #[test]
    fn legacy_compatibility_is_opt_in_and_restored_with_potato_mode() {
        let before = mine();

        let mut ordinary = before.clone();
        apply(&mut ordinary);
        assert!(!ordinary.old_card, "ordinary Potato mode must not enable the legacy path");
        undo(&mut ordinary);
        assert_eq!(ordinary, before);

        let changes = changes_with_legacy(&before, true);
        assert!(changes.iter().any(|c| {
            c.name == "Old graphics card compatibility" && c.from == "Off" && c.to == "On"
        }));

        let mut legacy = before.clone();
        apply_with_legacy(&mut legacy, true);
        assert!(legacy.old_card);
        assert!(legacy.potato_backup.split('|').any(|part| part == "old_card:0"));
        assert_eq!(undo(&mut legacy), 9);
        assert_eq!(legacy, before);
    }

    #[test]
    fn legacy_compatibility_can_join_an_already_active_potato_backup() {
        let before = mine();
        let mut s = before.clone();
        apply(&mut s);
        assert!(!s.old_card);

        apply_with_legacy(&mut s, true);
        assert!(s.old_card);
        assert!(s.potato_backup.split('|').any(|part| part == "old_card:0"));
        assert_eq!(undo(&mut s), 9);
        assert_eq!(s, before);
    }

    #[test]
    fn old_card_value_is_kept_for_later_manual_changes() {
        let mut before = mine();
        let mut s = before.clone();
        apply(&mut s);
        assert!(s.potato);
        assert!(s.potato_backup.split('|').any(|part| part == "old_card:0"));

        // A manual enable while Potato is active belongs to the profile's
        // restore point, and is put back when the profile is undone.
        s.old_card = true;
        undo(&mut s);
        assert!(!s.old_card);

        // A switch that was already on before Potato remains the player's
        // choice, even if it is toggled while the profile is active.
        before.old_card = true;
        let mut s = before.clone();
        apply(&mut s);
        assert!(s.old_card);
        assert!(s.potato_backup.split('|').any(|part| part == "old_card:1"));
        s.old_card = false;
        s.old_card = true;
        undo(&mut s);
        assert!(s.old_card);
    }

    #[test]
    fn suits_small_cards_only() {
        assert!(suits(4096));
        assert!(suits(6144));
        assert!(!suits(8192));
        assert!(!suits(0));
    }

    fn test_layout() -> config::Layout {
        config::Layout::find(std::path::Path::new("L"), |_| true)
    }
}
