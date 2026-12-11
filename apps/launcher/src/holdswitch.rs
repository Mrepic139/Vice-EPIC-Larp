//! "Hold my frame rate" on the Graphics page: the F10 menu's
//! `hold_frame_rate` option, read from and written to the title's
//! `settings.ini`, the file the F10 menu keeps. The launcher and the menu are
//! one switch: no `launcher.ini` key and no variable, and the game reads the
//! file at its start.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::{Layout, Settings};

/// The option's key in `settings.ini` (`larp_game::settings`).
pub const KEY: &str = "hold_frame_rate";
/// The section the F10 menu keeps it in.
const SECTION: &str = "[picture]";
/// How long a reading of the file is used while the page shows (the F10
/// menu may change it meanwhile).
const READ_AGAIN: Duration = Duration::from_secs(2);

/// A value of the option as the game reads it from the file: its choice
/// `on` (any case) or its number 1; anything else (`default`, `off`, `0`)
/// is off.
pub fn says_on(value: &str) -> bool {
    let v = value.trim();
    v.eq_ignore_ascii_case("on") || v.parse::<f64>().is_ok_and(|n| n == 1.0)
}

/// The option's value in the words of the Runs page (`crate::runs`).
pub fn run_word(value: &str) -> Option<String> {
    Some(if says_on(value) { "on" } else { "off" }.into())
}

/// A `key = value` line's key and value (its inline comment left out).
fn entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = t.split_once('=')?;
    let value = value.split([';', '#']).next().unwrap_or("").trim().trim_matches('"');
    Some((key.trim(), value))
}

/// Whether the settings file's `text` has the hold on: its last line of the
/// key decides, as the game reads it; none is off.
pub fn is_on(text: &str) -> bool {
    text.lines()
        .rev()
        .filter_map(entry)
        .find(|(k, _)| *k == KEY)
        .is_some_and(|(_, v)| says_on(v))
}

/// The settings file's `text` with the hold `on` or off: the key's last line
/// replaced (its inline comment kept), else a line after the last entry of
/// the `[picture]` section, else that section at the end. Every other line
/// stays as it is, as the F10 menu's own save keeps them.
pub fn with_value(text: &str, on: bool) -> String {
    with_entry(text, KEY, if on { "on" } else { "off" })
}

/// The value of `key` in the settings file's `text`: its last line, as the
/// game reads it.
pub fn value_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().rev().filter_map(entry).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// [`with_value`] for any key of the `[picture]` section.
pub fn with_entry(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key} = {value}");
    let mut lines: Vec<String> = text.trim_start_matches('\u{FEFF}').lines().map(str::to_owned).collect();
    if let Some(i) = lines.iter().rposition(|l| entry(l).is_some_and(|(k, _)| k == key)) {
        let comment = lines[i].split_once('=').and_then(|(_, v)| v.find([';', '#']).map(|at| v[at..].trim_end().to_owned()));
        lines[i] = match comment {
            Some(c) => format!("{line} {c}"),
            None => line,
        };
    } else if let Some(start) = lines.iter().position(|l| l.trim() == SECTION) {
        let end = lines[start + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |n| start + 1 + n);
        let after = (start + 1..end).rev().find(|&i| entry(&lines[i]).is_some()).unwrap_or(start);
        lines.insert(after + 1, line);
    } else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(SECTION.to_owned());
        lines.push(line);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// The switch as the Graphics page shows it.
#[derive(Default)]
pub struct Switch {
    /// The title's `settings.ini` (none: the title has no folder yet).
    file: Option<PathBuf>,
    on: bool,
    read_at: Option<Instant>,
    error: Option<String>,
}

impl Switch {
    /// The file read again, when the last reading is older than
    /// [`READ_AGAIN`].
    pub fn refresh(&mut self, settings: &Settings, layout: &Layout) {
        if self.read_at.is_some_and(|at| at.elapsed() < READ_AGAIN) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.file = crate::runs::title_folder_at_start(settings, layout).map(|dir| dir.join("settings.ini"));
        self.on = self.file.as_deref().is_some_and(|f| is_on(&crate::runs::read_text(f)));
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// Why the last change was not written.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The hold on or off in the file. A file that is there but cannot be
    /// read is left alone (written from nothing, it would lose the player's
    /// other settings).
    pub fn set(&mut self, on: bool) {
        let Some(file) = self.file.clone() else { return };
        let text = match std::fs::read(&file) {
            Ok(bytes) => crate::runs::decode_text(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                self.error = Some(format!("{} could not be read ({e}); nothing was changed.", file.display()));
                return;
            }
        };
        match crate::config::write_replacing(&file, with_value(&text, on)) {
            Ok(()) => {
                self.on = on;
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{} could not be written ({e}).", file.display())),
        }
        self.read_at = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "; comment\n[picture]\n\nframe_rate = 120\nhold_frame_rate = default ; Hold my frame rate\n\n[untested]\ngrass_lod = default\n";

    #[test]
    fn the_hold_is_on_only_where_the_game_reads_on() {
        assert!(!is_on(""));
        assert!(!is_on(FILE));
        assert!(is_on("[picture]\nhold_frame_rate = on\n"));
        assert!(is_on("[picture]\nhold_frame_rate=ON ; mine\n"));
        assert!(is_on("[picture]\nhold_frame_rate = 1\n"));
        assert!(!is_on("[picture]\nhold_frame_rate = off\n"));
        assert!(!is_on("[picture]\nhold_frame_rate = true\n"));
        // The last line of the key counts, as for the game.
        assert!(!is_on("hold_frame_rate = on\nhold_frame_rate = off\n"));
        // A commented-out line is no line of it.
        assert!(!is_on("; hold_frame_rate = on\n"));
    }

    #[test]
    fn switching_replaces_the_one_line_and_keeps_every_other() {
        let on = with_value(FILE, true);
        assert_eq!(
            on,
            "; comment\n[picture]\n\nframe_rate = 120\nhold_frame_rate = on ; Hold my frame rate\n\n[untested]\ngrass_lod = default\n"
        );
        assert!(is_on(&on));
        let off = with_value(&on, false);
        assert!(!is_on(&off));
        assert_eq!(off.lines().count(), FILE.lines().count());
    }

    #[test]
    fn a_file_without_the_key_gets_it_in_its_picture_section() {
        let text = "[picture]\nframe_rate = 60\n\n[untested]\ngrass_lod = 1\n";
        assert_eq!(
            with_value(text, true),
            "[picture]\nframe_rate = 60\nhold_frame_rate = on\n\n[untested]\ngrass_lod = 1\n"
        );
        // No section: one at the end.
        assert_eq!(with_value("a = 1", true), "a = 1\n\n[picture]\nhold_frame_rate = on\n");
        // No file yet.
        assert_eq!(with_value("", false), "[picture]\nhold_frame_rate = off\n");
    }

    #[test]
    fn the_runs_page_says_on_or_off() {
        assert_eq!(run_word("on").as_deref(), Some("on"));
        assert_eq!(run_word("default").as_deref(), Some("off"));
        assert_eq!(run_word("0").as_deref(), Some("off"));
    }
}
