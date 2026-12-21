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
/// The speaker names option's key, beside it.
pub const NAMES_KEY: &str = "game_text_names";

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

/// A name only a larp.exe that reads the Arabic pack holds
/// (`larp_hle::gametext::STRINGS_FILE`).
const PACK_MARK: &[u8] = b"ar_strings_packed.bin";

type Seen = Option<((PathBuf, u64, Option<std::time::SystemTime>), bool)>;
static READS_PACK: std::sync::Mutex<Seen> = std::sync::Mutex::new(None);

fn file_key(larp_exe: &Path) -> Option<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let meta = std::fs::metadata(larp_exe).ok()?;
    Some((larp_exe.to_owned(), meta.len(), meta.modified().ok()))
}

/// Whether `larp_exe` is a build that reads the Arabic pack (one built
/// before it shows the game in English whatever is picked); none when it
/// cannot be read. Reads the whole file once per size and time: call it off
/// the window's thread (the ready checks do), and [`larp_reads_pack_seen`]
/// on it.
pub fn larp_reads_pack(larp_exe: &Path) -> Option<bool> {
    let key = file_key(larp_exe)?;
    if let Some(seen) = larp_reads_pack_seen(larp_exe) {
        return Some(seen);
    }
    let found = holds(&std::fs::read(larp_exe).ok()?, PACK_MARK);
    *READS_PACK.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, found));
    Some(found)
}

/// [`larp_reads_pack`]'s last answer, while the file is still the one it read.
pub fn larp_reads_pack_seen(larp_exe: &Path) -> Option<bool> {
    let key = file_key(larp_exe)?;
    match &*READS_PACK.lock().unwrap_or_else(|e| e.into_inner()) {
        Some((seen, found)) if *seen == key => Some(*found),
        _ => None,
    }
}

fn holds(hay: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else { return true };
    let mut at = 0;
    while let Some(i) = hay[at..].iter().position(|&b| b == first) {
        let start = at + i;
        if hay.get(start + 1..start + needle.len()) == Some(rest) {
            return true;
        }
        at = start + 1;
    }
    false
}

/// The choice the title's `settings.ini` holds now (0, English, without one).
pub fn picked(settings: &Settings, layout: &Layout) -> usize {
    crate::runs::title_folder_at_start(settings, layout)
        .map(|dir| dir.join("settings.ini"))
        .map_or(0, |file| choice_of(value_of(&crate::runs::read_text(&file), KEY)))
}

#[derive(Default)]
pub struct GameText {
    file: Option<PathBuf>,
    choice: usize,
    read_at: Option<Instant>,
    error: Option<String>,
    /// The Arabic font chosen last (none yet: the pack's default).
    last_arabic: Option<usize>,
    names: Names,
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
        let text = self.file.as_deref().map(crate::runs::read_text).unwrap_or_default();
        self.choice = choice_of(value_of(&text, KEY));
        self.names = names_of(value_of(&text, NAMES_KEY));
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

    /// Arabic in the font chosen last, for switching Arabic back on.
    pub fn last_arabic(&self) -> usize {
        self.last_arabic.unwrap_or(1)
    }

    /// Where Arabic subtitles name who speaks (`game_text_names`: after
    /// the first line unless the file says off or above).
    pub fn names(&self) -> Names {
        self.names
    }

    /// Choice `i` in the file. A file that is there but cannot be read is
    /// left alone.
    pub fn set(&mut self, i: usize) {
        let Some((word, _)) = CHOICES.get(i) else { return };
        if self.write(KEY, word) {
            self.choice = i;
            if i > 0 {
                self.last_arabic = Some(i);
            }
        }
    }

    pub fn set_names(&mut self, names: Names) {
        if self.write(NAMES_KEY, names.word()) {
            self.names = names;
        }
    }

    /// `key = word` in the file; whether it was written.
    fn write(&mut self, key: &str, word: &str) -> bool {
        let Some(file) = self.file.clone() else { return false };
        let text = match std::fs::read(&file) {
            Ok(bytes) => crate::runs::decode_text(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                self.error = Some(format!("{} could not be read ({e}); nothing was changed.", file.display()));
                return false;
            }
        };
        self.read_at = Some(Instant::now());
        match crate::config::write_replacing(&file, with_entry(&text, key, word)) {
            Ok(()) => {
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(format!("{} could not be written ({e}).", file.display()));
                false
            }
        }
    }
}

/// Where an Arabic subtitle names who speaks: the F10 option
/// `game_text_names` (`larp_game::settings`), its words in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Names {
    /// The line alone.
    Off,
    /// On the right after the first line (as before).
    #[default]
    After,
    /// On a line of its own above.
    Above,
}

impl Names {
    /// The word the file keeps it as.
    pub fn word(self) -> &'static str {
        match self {
            Names::Off => "off",
            Names::After => "on",
            Names::Above => "above",
        }
    }
}

/// A `game_text_names` value's place: off for an off word, above for
/// `above`, after the first line for anything else, as the game reads it.
pub fn names_of(value: Option<&str>) -> Names {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("off" | "0" | "false" | "no") => Names::Off,
        Some("above") => Names::Above,
        _ => Names::After,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_names_follow_the_first_line_unless_the_file_says_off_or_above() {
        assert_eq!(names_of(None), Names::After);
        assert_eq!(names_of(Some("on")), Names::After);
        assert_eq!(names_of(Some("whatever")), Names::After);
        assert_eq!(names_of(Some(" OFF ")), Names::Off);
        assert_eq!(names_of(Some("0")), Names::Off);
        assert_eq!(names_of(Some(" Above ")), Names::Above);
        // Written in the F10 option's words (larp_game::settings), and read back.
        let all = [Names::Off, Names::After, Names::Above];
        assert_eq!(all.map(Names::word), ["off", "on", "above"]);
        for n in all {
            assert_eq!(names_of(Some(n.word())), n);
        }
    }

    #[test]
    fn a_names_place_is_written_as_one_line_and_the_rest_stays() {
        let dir = std::env::temp_dir().join(format!("vicelarp-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.ini");
        std::fs::write(&file, "[picture]\nframe_rate = 120\n").unwrap();
        let mut text = GameText { file: Some(file.clone()), ..GameText::default() };
        text.set_names(Names::Above);
        assert_eq!(text.names(), Names::Above);
        let kept = std::fs::read_to_string(&file).unwrap();
        assert_eq!(kept, "[picture]\nframe_rate = 120\ngame_text_names = above\n");
        text.set_names(Names::After);
        assert_eq!(names_of(value_of(&std::fs::read_to_string(&file).unwrap(), NAMES_KEY)), Names::After);
        let _ = std::fs::remove_dir_all(&dir);
    }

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

    #[test]
    fn a_larp_exe_that_reads_the_pack_is_told_by_its_name() {
        assert!(holds(b"xxar_strings_packed.binyy", PACK_MARK));
        assert!(!holds(b"ar_strings_packed.bi", PACK_MARK));
        assert!(!holds(b"", PACK_MARK));
        assert!(holds(b"aaar_strings_packed.bin", PACK_MARK));
        let dir = std::env::temp_dir().join(format!("vicelarp-readspack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("larp.exe");
        std::fs::write(&exe, b"MZ old build").unwrap();
        assert_eq!(larp_reads_pack(&exe), Some(false));
        assert_eq!(larp_reads_pack_seen(&exe), Some(false));
        std::fs::write(&exe, b"MZ new build with ar_strings_packed.bin in it").unwrap();
        assert_eq!(larp_reads_pack_seen(&exe), None, "a new file is read again");
        assert_eq!(larp_reads_pack(&exe), Some(true));
        assert_eq!(larp_reads_pack(&dir.join("missing.exe")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
