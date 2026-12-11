//! The F10 menu's own file, `menu_style.ini` beside the title's
//! `settings.ini`: one `key = value` a line, written whole in the keys'
//! order. The runtime's menu and setup, and the launcher's Language page,
//! read and write it through these, so it reads the same to all of them.

use std::collections::BTreeMap;

/// The file's name, in the title's folder.
pub const NAME: &str = "menu_style.ini";

/// The file's text as key and value: every line with a `=`, both sides
/// trimmed; a line with no key or no value is left out.
pub fn values(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_owned(), v.trim().to_owned()))
        })
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect()
}

/// The text the file is written with: `key = value` lines in key order.
pub fn text(values: &BTreeMap<String, String>) -> String {
    values.iter().map(|(k, v)| format!("{k} = {v}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_reads_back_as_it_was_written() {
        let read = values("style = new\n console=series-s \nnot a value\nsee =\n= 20\nfont = Readex Pro\n");
        assert_eq!(read.len(), 3);
        assert_eq!(read["console"], "series-s");
        assert_eq!(read["font"], "Readex Pro");
        let written = text(&read);
        assert_eq!(written, "console = series-s\nfont = Readex Pro\nstyle = new\n");
        assert_eq!(values(&written), read);
    }
}
