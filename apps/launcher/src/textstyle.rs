//! V2's text as the Language page sets it (`larp_core::uifont`: the font,
//! its size, the digits and the shadow, and the weight and the shadow's
//! strength of `uifont::More`), kept where the F10 menu keeps it:
//! the menu's own file in the title's folder (`larp_core::menufile`). The
//! launcher passes none of it to `larp.exe` as a variable.
//!
//! The file is the one place the choice lives once it is there: the page
//! shows what the file holds (a change made in F10 included) and writes a
//! change into it at once. A choice made before the title's folder exists
//! is kept in `launcher.ini` and written at the next start, before the game
//! makes the folder; the weight and the strong edge are kept only in the
//! menu's file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use larp_core::menufile;
use larp_core::uifont::{self, Choice, More};

use crate::config::{Layout, Settings};

/// The menu's own file for this game: in the title's folder named by the
/// game's manifest (which may not be there yet), else in the title's folder
/// whose menu files were written last; none without either.
pub fn menu_file(settings: &Settings, layout: &Layout) -> Option<PathBuf> {
    let data = crate::saves::data_dir(&settings.environment(layout), layout);
    let manifest = crate::runs::manifest(settings);
    let folder = match manifest.as_deref().and_then(crate::runs::title_id) {
        Some(id) => data.join(format!("{id:08X}")),
        None => crate::runs::title_folder(&data, None)?,
    };
    Some(folder.join(menufile::NAME))
}

/// The choice the menu's file at `path` holds; none when there is no file.
pub fn read(path: &Path) -> Option<Choice> {
    if !path.is_file() {
        return None;
    }
    let values = menufile::values(&crate::runs::read_text(path));
    Some(Choice::from_values(|key| values.get(key).cloned()))
}

/// The weight and the shadow's strength the menu's file at `path` holds;
/// none when there is no file.
pub fn read_more(path: &Path) -> Option<More> {
    if !path.is_file() {
        return None;
    }
    let values = menufile::values(&crate::runs::read_text(path));
    Some(More::from_values(|key| values.get(key).cloned()))
}

/// The menu file's `text` with `choice` put in: its keys set, or taken out
/// where the choice is the default; every other value as it was. The
/// weight and a strong edge the file holds stay (the shadow switched off
/// turns the edge off).
pub fn merged(text: &str, choice: &Choice) -> String {
    let values = menufile::values(text);
    let more = More::from_values(|key| values.get(key).cloned());
    put(values, choice, &more)
}

/// [`merged`] with the weight and the shadow's strength of `more` put in
/// too.
pub fn merged_more(text: &str, choice: &Choice, more: &More) -> String {
    put(menufile::values(text), choice, more)
}

fn put(mut values: BTreeMap<String, String>, choice: &Choice, more: &More) -> String {
    for (key, value) in uifont::kept(choice, more) {
        match value {
            Some(v) => values.insert(key.to_owned(), v),
            None => values.remove(key),
        };
    }
    menufile::text(&values)
}

/// Puts `choice` into the menu's file at `path`, making its folder only
/// when `make_folder`; nothing written where the folder is not there.
/// Whether the file was written.
pub fn write(path: &Path, choice: &Choice, make_folder: bool) -> std::io::Result<bool> {
    write_with(path, make_folder, |text| merged(text, choice))
}

/// [`write`] with the weight and the shadow's strength of `more` too.
pub fn write_more(path: &Path, choice: &Choice, more: &More, make_folder: bool) -> std::io::Result<bool> {
    write_with(path, make_folder, |text| merged_more(text, choice, more))
}

fn write_with(path: &Path, make_folder: bool, merge: impl FnOnce(&str) -> String) -> std::io::Result<bool> {
    let Some(folder) = path.parent() else {
        return Ok(false);
    };
    if !folder.is_dir() {
        if !make_folder {
            return Ok(false);
        }
        std::fs::create_dir_all(folder)?;
    }
    // A file that is there but cannot be read is left as it is: written
    // over, every other value in it would be lost.
    let text = match std::fs::read(path) {
        Ok(bytes) => crate::runs::decode_text(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    // As the game writes it: a new file put in its place (and taken away
    // again when that fails).
    crate::config::write_replacing(path, merge(&text))?;
    Ok(true)
}

/// Before a start: the launcher's choice written into the menu's file when
/// there is no file yet and the choice is not the default. What was done,
/// for the run's log.
pub fn at_start(settings: &Settings, layout: &Layout) -> Option<String> {
    if settings.text == Choice::default() {
        return None;
    }
    let path = menu_file(settings, layout)?;
    if path.is_file() {
        return None;
    }
    Some(match write(&path, &settings.text, true) {
        Ok(true) => format!("ViceLarp's text (font, size, digits, shadow) written to {}", path.display()),
        Ok(false) => return None,
        Err(e) => format!("ViceLarp's text not written to {}: {e}", path.display()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_core::i18n::Numerals;
    use larp_core::uifont::{self, More, Shadow, Weight};

    fn picked() -> Choice {
        Choice { family: uifont::family("Amiri"), size: 120, numerals: Numerals::ArabicIndic, shadow: false }
    }

    #[test]
    fn the_choice_goes_into_the_menu_file_and_its_other_values_stay() {
        let before = "console = series-x\nfont = Changa\nstyle = new\n";
        let after = merged(before, &picked());
        assert_eq!(
            after,
            "console = series-x\nfont = Amiri\nfont_size = 120\nnumerals = arabic\nstyle = new\ntext_shadow = 0\n"
        );
        // The default takes the keys out again, as the F10 menu does.
        assert_eq!(merged(&after, &Choice::default()), "console = series-x\nstyle = new\n");
        assert_eq!(merged("", &Choice::default()), "");
    }

    #[test]
    fn the_strong_edge_and_the_weight_stay_when_the_choice_is_written() {
        let before = "font_weight = bold\ntext_shadow = 2\n";
        let bigger = Choice { size: 120, ..Choice::default() };
        assert_eq!(merged(before, &bigger), "font_size = 120\nfont_weight = bold\ntext_shadow = 2\n");
        // The shadow switched off: off, the weight kept.
        let off = Choice { shadow: false, ..Choice::default() };
        assert_eq!(merged(before, &off), "font_weight = bold\ntext_shadow = 0\n");
        // On again from off: the soft edge, the default, so its key goes.
        assert_eq!(merged("text_shadow = 0\n", &Choice::default()), "");
    }

    #[test]
    fn the_more_options_are_written_with_the_choice_and_read_back() {
        let more = More { weight: Weight::Bold, shadow: Shadow::Strong };
        let text = merged_more("console = series-x\n", &Choice::default(), &more);
        assert_eq!(text, "console = series-x\nfont_weight = bold\ntext_shadow = 2\n");
        // Back to the defaults: both keys out, the rest as it was.
        assert_eq!(merged_more(&text, &Choice::default(), &More::default()), "console = series-x\n");
        // A choice with its shadow off turns the strong edge off too.
        let off = Choice { shadow: false, ..Choice::default() };
        assert_eq!(merged_more("", &off, &more), "font_weight = bold\ntext_shadow = 0\n");

        let dir = scratch("more");
        let path = dir.join("4D4E2B7A").join(menufile::NAME);
        assert_eq!(read_more(&path), None, "no file: nothing to show");
        assert!(!write_more(&path, &picked(), &more, false).unwrap(), "no folder, none made");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(write_more(&path, &Choice::default(), &more, false).unwrap());
        assert_eq!(read_more(&path), Some(more));
        assert_eq!(read(&path), Some(Choice::default()), "a strong edge is still the switch on");
        // The page's other rows written after: the strong edge stays.
        assert!(write(&path, &Choice { size: 110, ..Choice::default() }, false).unwrap());
        assert_eq!(read_more(&path), Some(more));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_menu_file_that_cannot_be_read_is_not_written_over() {
        let dir = scratch("unreadable");
        // A folder where the file would be: there, and no file to read.
        let path = dir.join(menufile::NAME);
        std::fs::create_dir_all(&path).unwrap();
        assert!(write(&path, &picked(), false).is_err());
        assert!(write_more(&path, &picked(), &More::default(), false).is_err());
        assert!(!path.with_extension("ini.new").exists(), "nothing written beside it");
        assert!(path.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of the test's own, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larpcity-textstyle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_file_written_reads_back_and_no_folder_is_made_unless_asked() {
        let dir = scratch("write");
        let path = dir.join("4D4E2B7A").join(menufile::NAME);
        assert_eq!(read(&path), None, "no file: nothing to show");
        assert!(!write(&path, &picked(), false).unwrap(), "no folder, none made");
        assert!(!path.parent().unwrap().exists());
        assert!(write(&path, &picked(), true).unwrap());
        assert_eq!(read(&path), Some(picked()));
        // A file F10 wrote, with the default font again: shown as it is.
        std::fs::write(&path, "console = series-s\nfont_size = 90\n").unwrap();
        let shown = read(&path).unwrap();
        assert_eq!((shown.family, shown.size, shown.shadow), (None, 90, true));
        assert!(!path.with_extension("ini.new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn at_start_the_choice_is_written_only_where_there_is_no_menu_file() {
        let dir = scratch("start");
        let layout = Layout { root: dir.clone(), larp_exe: dir.join("bin").join("larp.exe") };
        let data = dir.join("data").join("0000ABCD");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.ini"), "").unwrap();
        let mut settings = Settings::default();
        assert_eq!(at_start(&settings, &layout), None, "the default: nothing to write");
        settings.text = picked();
        let path = data.join(menufile::NAME);
        assert_eq!(menu_file(&settings, &layout), Some(path.clone()));
        assert!(at_start(&settings, &layout).is_some());
        assert_eq!(read(&path), Some(picked()));
        // There now: F10 (or the page) decides from here on.
        std::fs::write(&path, "font = Changa\n").unwrap();
        assert_eq!(at_start(&settings, &layout), None);
        assert_eq!(read(&path).and_then(|c| c.family).map(|f| f.name), Some("Changa"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
