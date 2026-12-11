//! "Game text" on the Language page: the F10 menu's `game_text` option
//! (`larp_game::settings`), read from and written to the title's
//! `settings.ini` like the frame-rate hold (`crate::holdswitch`), and
//! whether the Arabic pack it reads is in `arabic\` (`ready::Fetch::Arabic`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::{Layout, Settings};
use crate::holdswitch::{value_of, with_entry};

/// The option's key in `settings.ini`.
pub const KEY: &str = "game_text";

/// The option's values as the file spells them, with what the page calls
/// them: the game's English, then Arabic in each of the pack's fonts (the
/// order of `larp_hle::gametext::FONTS`).
pub const CHOICES: [(&str, &str); 5] = [
    ("english", "English (the game's own)"),
    ("arabic", "Arabic · IBM Plex Arabic"),
    ("arabic-sans", "Arabic · Thmanyah Sans"),
    ("arabic-serif", "Arabic · Thmanyah Serif"),
    ("arabic-tahoma", "Arabic · Tahoma"),
];

const READ_AGAIN: Duration = Duration::from_secs(2);

/// Which of [`CHOICES`] a file's value is (anything else is English, as the
/// game reads it).
pub fn choice_of(value: Option<&str>) -> usize {
    value
        .and_then(|v| CHOICES.iter().position(|(word, _)| word.eq_ignore_ascii_case(v.trim())))
        .unwrap_or(0)
}

#[derive(Default)]
pub struct GameText {
    file: Option<PathBuf>,
    choice: usize,
    read_at: Option<Instant>,
    error: Option<String>,
    /// The Arabic font chosen last (none yet: the pack's default).
    last_arabic: Option<usize>,
}

impl GameText {
    /// The file read again, when the last reading is older than
    /// [`READ_AGAIN`].
    pub fn refresh(&mut self, settings: &Settings, layout: &Layout) {
        if self.read_at.is_some_and(|at| at.elapsed() < READ_AGAIN) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.file = crate::runs::title_folder_at_start(settings, layout).map(|dir| dir.join("settings.ini"));
        self.choice = self.file.as_deref().map_or(0, |f| choice_of(value_of(&crate::runs::read_text(f), KEY)));
        if self.choice > 0 {
            self.last_arabic = Some(self.choice);
        }
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn choice(&self) -> usize {
        self.choice
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Choice `i` in the file. A file that is there but cannot be read is
    /// left alone.
    /// Arabic in the font chosen last, for switching Arabic back on.
    pub fn last_arabic(&self) -> usize {
        self.last_arabic.unwrap_or(1)
    }

    pub fn set(&mut self, i: usize) {
        let (Some(file), Some((word, _))) = (self.file.clone(), CHOICES.get(i)) else { return };
        let text = match std::fs::read(&file) {
            Ok(bytes) => crate::runs::decode_text(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                self.error = Some(format!("{} could not be read ({e}); nothing was changed.", file.display()));
                return;
            }
        };
        match crate::config::write_replacing(&file, with_entry(&text, KEY, word)) {
            Ok(()) => {
                self.choice = i;
                self.error = None;
                if i > 0 {
                    self.last_arabic = Some(i);
                }
            }
            Err(e) => self.error = Some(format!("{} could not be written ({e}).", file.display())),
        }
        self.read_at = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_value_names_a_choice_and_anything_else_is_english() {
        assert_eq!(choice_of(None), 0);
        assert_eq!(choice_of(Some("default")), 0);
        assert_eq!(choice_of(Some("english")), 0);
        assert_eq!(choice_of(Some("arabic")), 1);
        assert_eq!(choice_of(Some(" ARABIC-Tahoma ")), 4);
    }

    #[test]
    fn picking_writes_one_line_in_picture_and_keeps_the_rest() {
        let text = "[picture]\nframe_rate = 120\n\n[untested]\ngrass_lod = default\n";
        let out = with_entry(text, KEY, CHOICES[2].0);
        assert_eq!(out, "[picture]\nframe_rate = 120\ngame_text = arabic-sans\n\n[untested]\ngrass_lod = default\n");
        assert_eq!(choice_of(value_of(&out, KEY)), 2);
        let back = with_entry(&out, KEY, CHOICES[0].0);
        assert_eq!(choice_of(value_of(&back, KEY)), 0);
        assert_eq!(back.matches("game_text").count(), 1);
    }

    #[test]
    fn the_choices_are_the_options_words() {
        // larp_game::settings::GAME_TEXT, in its order.
        let words: Vec<_> = CHOICES.iter().map(|(w, _)| *w).collect();
        assert_eq!(words, ["english", "arabic", "arabic-sans", "arabic-serif", "arabic-tahoma"]);
    }
}
