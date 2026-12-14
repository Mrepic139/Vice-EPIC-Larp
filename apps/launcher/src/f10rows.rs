//! The graphics rows the launcher and the F10 menu share, as the next start
//! takes them: what a launcher row leaves to F10 is read from the menu's
//! file (`crate::runs::switches_at_start`), so a page can say what will
//! run and not only what was picked here.

use std::time::{Duration, Instant};

use crate::config::{Layout, Settings};

/// How long a reading is used while a page shows it (the F10 menu, or a
/// hand, may change the file meanwhile).
const READ_AGAIN: Duration = Duration::from_secs(2);

/// The switches the next start takes, read at most every [`READ_AGAIN`]
/// and again at once when the launcher's own rows change.
#[derive(Default)]
pub struct Seen {
    read_at: Option<Instant>,
    /// What of the launcher's settings the reading was made for.
    made_for: String,
    switches: Vec<(String, String)>,
}

/// What a reading depends on of the launcher's own settings.
fn key(settings: &Settings) -> String {
    [
        settings.game_dir.as_str(),
        settings.frame_rate.as_str(),
        settings.upscaler.as_str(),
        settings.upscaler_scale.as_str(),
        settings.frame_generation.as_str(),
        settings.frame_generator.as_str(),
        settings.extra_env.as_str(),
    ]
    .join("\u{1f}")
}

impl Seen {
    /// Reads again when the last reading is old or was made for other
    /// settings. Only a page that shows it calls this: nothing is read
    /// while no such page is drawn.
    pub fn refresh(&mut self, settings: &Settings, layout: &Layout) {
        let key = key(settings);
        if self.made_for == key && self.read_at.is_some_and(|at| at.elapsed() < READ_AGAIN) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.made_for = key;
        self.switches = crate::runs::switches_at_start(settings, layout, |k| std::env::var(k).ok());
    }

    /// The next reading is made anew (the game closed, a file was written).
    pub fn forget(&mut self) {
        self.read_at = None;
    }

    /// A switch of `crate::runs::SWITCHES` as the next start takes it;
    /// empty before the first reading.
    pub fn switch(&self, key: &str) -> &str {
        self.switches.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str())
    }

    /// What frame generation runs at the next start on a card of `vendor`.
    pub fn runs(&self, vendor: Option<u32>) -> crate::fgtruth::Runs {
        crate::fgtruth::runs(self.switch("frame_generation"), self.switch("frame_generator"), vendor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_made_again_for_changed_rows() {
        let mut a = Settings::default();
        let before = key(&a);
        a.frame_generator = "mvfg".into();
        assert_ne!(key(&a), before);
        let mut b = Settings::default();
        b.extra_env = "LARP_FRAME_GENERATION=6x".into();
        assert_ne!(key(&b), before);
        // A row that no switch here depends on does not ask for a reading.
        let mut c = Settings::default();
        c.skip_intro = !c.skip_intro;
        assert_eq!(key(&c), before);
    }

    #[test]
    fn nothing_read_yet_is_off() {
        let seen = Seen::default();
        assert_eq!(seen.switch("frame_generation"), "");
        assert_eq!(seen.runs(Some(crate::gpu::AMD)), crate::fgtruth::Runs::Off);
    }
}
