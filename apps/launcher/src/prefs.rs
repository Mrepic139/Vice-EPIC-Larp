//! The launcher's own conveniences kept in `launcher.ini`: the window's
//! maximized state, the page it opens on, Glass's accent and density,
//! and the text size. Launcher settings only: nothing here is passed to the game. A key is written only when it differs from
//! its default, so a `launcher.ini` from before them reads the same.

/// The keys [`Prefs`] reads and writes (`config::Settings::parse` hands
/// them over).
pub const KEYS: &[&str] = &["window_maximized", "last_page", "start_on_play", "accent", "text_size", "density", "all_options"];

/// The pages a start can open on, by their key.
pub const PAGES: [&str; 8] = ["play", "mods", "runs", "graphics", "controls", "language", "tools", "about"];

/// Glass's accent: the colour of the main action (Play, a section's main
/// button), by key and name. Sodium is the default.
pub const ACCENTS: [(&str, &str); 4] = [("sodium", "Sodium"), ("tide", "Tide"), ("neon", "Neon"), ("signal", "Signal")];

/// The launcher's text size, in percent of the size it was made at.
pub const TEXT_SIZES: [u32; 4] = [90, 100, 115, 130];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// The window was maximized when the launcher last closed.
    pub maximized: bool,
    /// The page shown when the launcher last closed ([`PAGES`]).
    pub last_page: String,
    /// Open on Play every start instead of the last page. Off by default.
    pub start_on_play: bool,
    /// Glass's accent ([`ACCENTS`]).
    pub accent: String,
    /// The launcher's text size ([`TEXT_SIZES`]), in both looks.
    pub text_size: u32,
    /// Glass's grouped lists with their rows closer together.
    pub compact: bool,
    /// Every row of the Graphics page shown, the rare ones too.
    pub all_options: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            maximized: false,
            last_page: "play".into(),
            start_on_play: false,
            accent: "sodium".into(),
            text_size: 100,
            compact: false,
            all_options: false,
        }
    }
}

fn flag(v: &str) -> Option<bool> {
    match v.trim() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

impl Prefs {
    /// From `launcher.ini`'s values (`get` gives a key's last value); a
    /// value out of range keeps the default.
    pub fn from_ini<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let mut p = Self::default();
        if let Some(v) = get("window_maximized").and_then(flag) {
            p.maximized = v;
        }
        if let Some(v) = get("last_page").map(str::trim)
            && PAGES.contains(&v)
        {
            p.last_page = v.to_owned();
        }
        if let Some(v) = get("start_on_play").and_then(flag) {
            p.start_on_play = v;
        }
        if let Some(v) = get("accent").map(str::trim)
            && ACCENTS.iter().any(|a| a.0 == v)
        {
            p.accent = v.to_owned();
        }
        if let Some(v) = get("text_size").and_then(|v| v.trim().trim_end_matches('%').parse::<u32>().ok())
            && TEXT_SIZES.contains(&v)
        {
            p.text_size = v;
        }
        if let Some(v) = get("density") {
            p.compact = v.trim() == "compact";
        }
        if let Some(v) = get("all_options").and_then(flag) {
            p.all_options = v;
        }
        p
    }

    /// Its lines for `launcher.ini`: only what differs from the default.
    pub fn write(&self, put: &mut impl FnMut(&str, &str)) {
        let d = Self::default();
        if self.maximized != d.maximized {
            put("window_maximized", "1");
        }
        if self.last_page != d.last_page {
            put("last_page", &self.last_page);
        }
        if self.start_on_play != d.start_on_play {
            put("start_on_play", "1");
        }
        if self.accent != d.accent {
            put("accent", &self.accent);
        }
        if self.text_size != d.text_size {
            put("text_size", &self.text_size.to_string());
        }
        if self.compact != d.compact {
            put("density", "compact");
        }
        if self.all_options != d.all_options {
            put("all_options", "1");
        }
    }

    /// The accent's place in [`ACCENTS`].
    pub fn accent_index(&self) -> usize {
        ACCENTS.iter().position(|a| a.0 == self.accent).unwrap_or(0)
    }

    /// The text size as egui's zoom factor.
    pub fn zoom(&self) -> f32 {
        self.text_size as f32 / 100.0
    }

    /// The page a start opens on, by its key: Play when asked for, else the
    /// last one.
    pub fn start_page(&self) -> &str {
        if self.start_on_play { "play" } else { &self.last_page }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[(&str, &str)]) -> Prefs {
        Prefs::from_ini(|k| lines.iter().rev().find(|(key, _)| *key == k).map(|(_, v)| *v))
    }

    fn written(p: &Prefs) -> Vec<(String, String)> {
        let mut out = Vec::new();
        p.write(&mut |k, v| out.push((k.to_owned(), v.to_owned())));
        out
    }

    #[test]
    fn defaults_write_nothing_and_read_back_the_same() {
        assert!(written(&Prefs::default()).is_empty());
        assert_eq!(read(&[]), Prefs::default());
        assert_eq!(Prefs::default().start_page(), "play");
    }

    #[test]
    fn every_value_round_trips() {
        let p = Prefs {
            maximized: true,
            last_page: "graphics".into(),
            start_on_play: true,
            accent: "tide".into(),
            text_size: 130,
            compact: true,
            all_options: true,
        };
        let lines = written(&p);
        let pairs: Vec<(&str, &str)> = lines.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(read(&pairs), p);
        for (k, _) in &lines {
            assert!(KEYS.contains(&k.as_str()), "{k}");
        }
    }

    #[test]
    fn values_out_of_range_keep_the_default() {
        let p = read(&[("last_page", "C:\\Users"), ("window_maximized", "maybe"), ("start_on_play", "2"), ("accent", "purple"), ("text_size", "250"), ("density", "tight")]);
        assert_eq!(p, Prefs::default());
    }

    #[test]
    fn launcher_ini_keeps_them_and_knows_their_keys() {
        let ini = "[launcher]\nwindow=10,20,1280,800\nwindow_maximized=1\nlast_page=tools\nstart_on_play=1\n";
        let s = crate::config::Settings::parse(ini);
        assert!(s.prefs.maximized && s.prefs.start_on_play);
        assert_eq!(s.prefs.last_page, "tools");
        assert!(s.unknown.is_empty(), "{:?}", s.unknown);
        let again = crate::config::Settings::parse(&s.to_ini());
        assert_eq!(again.prefs, s.prefs);
        // A file without them reads the defaults and writes none of them.
        let plain = crate::config::Settings::parse("[launcher]\nhdr=1\n");
        assert_eq!(plain.prefs, Prefs::default());
        assert!(!plain.to_ini().contains("last_page"));
    }

    #[test]
    fn the_start_page_is_the_last_unless_play_is_asked_for() {
        let mut p = Prefs { last_page: "tools".into(), ..Prefs::default() };
        assert_eq!(p.start_page(), "tools");
        p.start_on_play = true;
        assert_eq!(p.start_page(), "play");
    }

    #[test]
    fn the_accent_is_one_of_four_and_sodium_by_default() {
        assert_eq!(Prefs::default().accent_index(), 0);
        for (i, (key, _)) in ACCENTS.iter().enumerate() {
            assert_eq!(read(&[("accent", key)]).accent_index(), i);
        }
    }

    #[test]
    fn the_text_size_is_one_of_four_steps_and_a_zoom() {
        assert_eq!(read(&[("text_size", "115%")]).text_size, 115);
        assert_eq!(read(&[("text_size", "120")]).text_size, 100);
        assert!((Prefs::default().zoom() - 1.0).abs() < 1e-6);
        assert!((Prefs { text_size: 90, ..Prefs::default() }.zoom() - 0.9).abs() < 1e-6);
        assert!(!written(&Prefs::default()).iter().any(|(k, _)| k == "text_size"));
    }

    #[test]
    fn density_is_comfortable_unless_compact_is_written() {
        assert!(read(&[("density", " compact ")]).compact);
        assert!(!read(&[("density", "comfortable")]).compact);
        let compact = Prefs { compact: true, ..Prefs::default() };
        assert_eq!(written(&compact), vec![("density".to_owned(), "compact".to_owned())]);
    }
}
