//! The graphics rows the launcher and the F10 menu share: the frame-rate
//! cap, the upscaler and its render size, frame generation and its
//! generator. Each changes while the game runs, and a variable would fix
//! its F10 row for the run, so the launcher passes none of them: before a
//! start it writes its picks into the F10 menu's settings file (the title's
//! `settings.ini`, as "Hold my frame rate" is kept), where they are the
//! values the run starts with and F10 changes freely.
//!
//! Who wins, row by row ([`read_back`], [`merged`]):
//! - A variable set outside the launcher, or a line of Tools > More
//!   variables, wins over the file and fixes the F10 row, as documented.
//! - Safe mode passes its own variables and writes nothing.
//! - A row left at "F10 menu decides" is never written: the file's value
//!   stands.
//! - A row with a pick is written at Play when the file says otherwise.
//! - When the game closes, and when the launcher opens: a row whose value
//!   in the file is no longer what the launcher last wrote or saw
//!   (`f10_synced`) was changed in F10 (or by hand), and the launcher's row
//!   takes it; `default` there makes the row "F10 menu decides". A row the
//!   file still holds as synced keeps the launcher's pick.
//! - Changed in both since the last start, the file's (F10's) wins.
//! - With no synced values yet (a `launcher.ini` from before this), nothing
//!   is read back: the launcher's picks go into the file at the next Play,
//!   as its variables won before.
//! - Where the file cannot be written (the title has no folder before its
//!   first start, or the file cannot be read or replaced), that one start
//!   passes the rows as variables, as before, and says so in its log.
//!
//! HDR10 follows the same rules beside the rows, as a switch: the file's
//! `hdr` (`on` / `off`; `default` or no line is off, said by nobody) and
//! the launcher's toggle, kept in `f10_synced` as `hdr=on|off`. On is also
//! passed as `LARP_HDR=1`, as before. A launcher.ini from before this
//! takes F10's `on` (it ran on), and keeps its own on over F10's off.
//!
//! Also here: the rows as the next start takes them ([`Seen`]), so a page
//! can say what will run and not only what was picked.

use std::time::{Duration, Instant};

use crate::config::{self, Choice, Layout, Settings};
use crate::holdswitch::{value_of, with_entry};

/// A row of the Graphics page that F10 changes while the game runs.
pub struct Row {
    /// Its key in the F10 menu's settings file (`larp_game::settings`).
    pub key: &'static str,
    /// The variable that sets the same thing, and fixes the F10 row.
    pub var: &'static str,
    /// The launcher's values, which are the file's own words.
    pub choices: &'static [Choice],
    pub get: fn(&Settings) -> &String,
    pub set: fn(&mut Settings, String),
}

pub const ROWS: &[Row] = &[
    Row {
        key: "frame_rate",
        var: "LARP_FRAME_RATE",
        choices: config::FRAME_RATES,
        get: |s| &s.frame_rate,
        set: |s, v| s.frame_rate = v,
    },
    Row {
        key: "upscaler",
        var: "LARP_UPSCALER",
        choices: config::UPSCALERS,
        get: |s| &s.upscaler,
        set: |s, v| s.upscaler = v,
    },
    Row {
        key: "upscaler_mode",
        var: "LARP_UPSCALER_SCALE",
        choices: config::UPSCALER_SCALES,
        get: |s| &s.upscaler_scale,
        set: |s, v| s.upscaler_scale = v,
    },
    Row {
        key: "frame_generation",
        var: "LARP_FRAME_GENERATION",
        choices: config::FRAME_GENERATIONS,
        get: |s| &s.frame_generation,
        set: |s, v| s.frame_generation = v,
    },
    Row {
        key: "frame_generator",
        var: "LARP_FRAME_GENERATOR",
        choices: config::FRAME_GENERATORS,
        get: |s| &s.frame_generator,
        set: |s, v| s.frame_generator = v,
    },
];

/// The launcher's pick for the variable `var`, when it is one of [`ROWS`]
/// and picked: what the next start's file will hold.
pub fn pick_for_var(settings: &Settings, var: &str) -> Option<String> {
    let row = ROWS.iter().find(|r| r.var.eq_ignore_ascii_case(var))?;
    Some((row.get)(settings).clone()).filter(|v| !v.is_empty())
}

/// A value of the file as a launcher row holds it: lower case, and empty
/// for `default`, nothing, or a value the row does not offer.
fn as_row(row: &Row, value: Option<&str>) -> String {
    let v = value.unwrap_or("").trim().to_ascii_lowercase();
    if v == "default" || !row.choices.iter().any(|c| c.0 == v) { String::new() } else { v }
}

/// `f10_synced` read: the rows by key.
fn synced(text: &str) -> Vec<(&str, &str)> {
    text.split('|').filter_map(|part| part.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect()
}

/// The rows picked in `settings`, as `f10_synced` keeps them.
pub fn synced_of(settings: &Settings) -> String {
    ROWS.iter()
        .filter(|r| !(r.get)(settings).is_empty())
        .map(|r| format!("{}={}", r.key, (r.get)(settings)))
        .collect::<Vec<_>>()
        .join("|")
}

/// The HDR10 key of the F10 menu's file.
const HDR: &str = "hdr";

fn hdr_word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// The file's `hdr` where it says `on` or `off`; none for `default`, no
/// line or another word (off, said by nobody).
fn hdr_said(text: &str) -> Option<bool> {
    match value_of(text, HDR)?.trim().to_ascii_lowercase().as_str() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// `f10_synced` after a start whose file was written: the rows picked and
/// HDR10.
pub fn synced_at_start(settings: &Settings) -> String {
    let rows = synced_of(settings);
    let hdr = format!("{HDR}={}", hdr_word(settings.hdr));
    if rows.is_empty() { hdr } else { format!("{rows}|{hdr}") }
}

/// The settings file's `text` with the launcher's picks put in: each row
/// picked whose value the file does not already hold. Every other line
/// stays. None when nothing changes.
pub fn merged(text: &str, settings: &Settings) -> Option<String> {
    let mut out: Option<String> = None;
    for row in ROWS {
        let pick = (row.get)(settings);
        if pick.is_empty() {
            continue;
        }
        let now = out.as_deref().unwrap_or(text);
        if value_of(now, row.key).is_some_and(|v| v.trim().eq_ignore_ascii_case(pick)) {
            continue;
        }
        out = Some(with_entry(now, row.key, pick));
    }
    let now = out.as_deref().unwrap_or(text);
    if hdr_said(now).unwrap_or(false) != settings.hdr {
        out = Some(with_entry(now, HDR, hdr_word(settings.hdr)));
    }
    out
}

/// Takes into `settings` the rows the file's `text` holds otherwise than
/// `settings.f10_synced` says: changed in F10 or by hand since the launcher
/// last wrote or saw them. The labels of the rows taken. A row never
/// synced is not read (see the module's rules), HDR10 as they say.
pub fn read_back(settings: &mut Settings, text: &str) -> Vec<&'static str> {
    let was = settings.f10_synced.clone();
    let was = synced(&was);
    let mut taken = Vec::new();
    for row in ROWS {
        let Some((_, seen)) = was.iter().find(|(k, _)| *k == row.key) else { continue };
        let file = as_row(row, value_of(text, row.key));
        if file != *seen && file != *(row.get)(settings) {
            (row.set)(settings, file);
            taken.push(row.key);
        }
    }
    // What the file holds now is what was seen, for the rows still picked.
    let mut next: Vec<String> = ROWS
        .iter()
        .filter(|r| !(r.get)(settings).is_empty() && was.iter().any(|(k, _)| *k == r.key))
        .map(|r| format!("{}={}", r.key, as_row(r, value_of(text, r.key))))
        .collect();
    // HDR10: F10's word since the launcher last saw another is taken; with
    // none seen yet, only `on` (as it ran). A file that says nothing keeps
    // what was seen.
    let seen = was.iter().find(|(k, _)| *k == HDR).map(|(_, v)| *v);
    let said = hdr_said(text);
    if let Some(on) = said
        && on != settings.hdr
        && seen.map_or(on, |w| w != hdr_word(on))
    {
        settings.hdr = on;
        taken.push(HDR);
    }
    if let Some(word) = said.map(hdr_word).or(seen) {
        next.push(format!("{HDR}={word}"));
    }
    settings.f10_synced = next.join("|");
    taken
}

/// The F10 menu's settings file the next start with `settings` reads; none
/// while the title has no folder yet.
pub fn file(settings: &Settings, layout: &Layout) -> Option<std::path::PathBuf> {
    crate::runs::title_folder_at_start(settings, layout).map(|dir| dir.join("settings.ini"))
}

/// What [`write_at_start`] did: its words for the run's log, and whether the
/// file now holds the launcher's values (written, or already there), so
/// `f10_synced` may record them as seen in it.
pub struct Done {
    pub said: String,
    pub holds: bool,
}

/// Before a start: the launcher's picks written into the F10 menu's file.
/// `Ok` with what was done, for the run's log; `Err` with why the file was
/// left as it is (the start then passes the rows as variables).
pub fn write_at_start(settings: &Settings, layout: &Layout) -> Result<Done, String> {
    // With no row picked, only HDR10 may need the file, and where it cannot
    // be had HDR needs nothing of it: off is the game's own, on goes as
    // `LARP_HDR=1`. Nothing is then recorded as seen in it.
    let left = || Ok(Done { said: "graphics rows: all left to the F10 menu".into(), holds: false });
    let picked = !synced_of(settings).is_empty();
    let Some(path) = file(settings, layout) else {
        return if picked { Err("the game has no settings folder before its first start".into()) } else { left() };
    };
    // A file that is there but cannot be read is left alone: written from
    // nothing, it would lose the player's other settings.
    let text = match std::fs::read(&path) {
        Ok(bytes) => crate::runs::decode_text(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) if !picked => return left(),
        Err(e) => return Err(format!("{} could not be read ({e})", path.display())),
    };
    match merged(&text, settings) {
        None => Ok(Done { said: format!("graphics rows: {} already holds them; F10 can change them", path.display()), holds: true }),
        Some(new) => config::write_replacing(&path, new)
            .map(|()| Done {
                said: format!("graphics rows written to {}: {}; F10 can change them", path.display(), synced_at_start(settings)),
                holds: true,
            })
            .map_err(|e| format!("{} could not be written ({e})", path.display())),
    }
}

/// At Play, before the rows are read or written: what F10 (or a hand)
/// changed since the launcher last read the file (a run it did not read
/// back: a mod hunt's round, a start without the launcher). Changed in
/// both, F10's wins, as at a game's close.
pub fn take_changes(settings: &mut Settings, layout: &Layout) -> Vec<&'static str> {
    read_back_file(settings, layout)
}

/// [`read_back`] from the file the next start reads. Nothing where there is
/// no file.
pub fn read_back_file(settings: &mut Settings, layout: &Layout) -> Vec<&'static str> {
    let Some(bytes) = file(settings, layout).and_then(|path| std::fs::read(path).ok()) else {
        return Vec::new();
    };
    read_back(settings, &crate::runs::decode_text(&bytes))
}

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
        let before = key(&Settings::default());
        let a = Settings { frame_generator: "mvfg".into(), ..Settings::default() };
        assert_ne!(key(&a), before);
        let b = Settings { extra_env: "LARP_FRAME_GENERATION=6x".into(), ..Settings::default() };
        assert_ne!(key(&b), before);
        // A row that no switch here depends on does not ask for a reading.
        let c = Settings { skip_intro: !Settings::default().skip_intro, ..Settings::default() };
        assert_eq!(key(&c), before);
    }

    fn picked() -> Settings {
        Settings {
            frame_rate: "144".into(),
            upscaler: "fsr".into(),
            upscaler_scale: "quality".into(),
            frame_generation: "6x".into(),
            ..Settings::default()
        }
    }

    #[test]
    fn the_rows_are_not_variables_unless_the_file_could_not_be_written() {
        let layout = Layout::find(std::path::Path::new("C:\\Larp"), |_| false);
        let mut s = picked();
        let env = s.environment(&layout);
        for row in ROWS {
            assert!(!env.iter().any(|(k, _)| k == row.var), "{}", row.var);
        }
        s.live_as_env = true;
        let env = s.environment(&layout);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("LARP_FRAME_RATE"), Some("144"));
        assert_eq!(get("LARP_FRAME_GENERATION"), Some("6x"));
        assert_eq!(get("LARP_UPSCALER_SCALE"), Some("quality"));
        // A row left to F10 is no variable either way.
        assert_eq!(get("LARP_FRAME_GENERATOR"), None);
        // The player's own line still goes, and wins.
        s.live_as_env = false;
        s.extra_env = "LARP_FRAME_RATE=90".into();
        let env = s.environment(&layout);
        assert_eq!(env.iter().filter(|(k, _)| k == "LARP_FRAME_RATE").map(|(_, v)| v.as_str()).collect::<Vec<_>>(), ["90"]);
        // Safe mode keeps its variables.
        let safe = picked().safe_environment(&layout);
        assert!(safe.contains(&("LARP_FRAME_GENERATION".to_owned(), "off".to_owned())));
        assert!(safe.contains(&("LARP_FRAME_RATE".to_owned(), "60".to_owned())));
        // The switch is never kept.
        s.live_as_env = true;
        assert!(!Settings::parse(&s.to_ini()).live_as_env);
    }

    #[test]
    fn picks_go_into_the_file_and_every_other_line_stays() {
        let text = "; mine\n[picture]\nframe_rate = 60 ; cap\nreflex = on\nframe_generator = mvfg\n\n[untested]\ngrass_lod = 1\n";
        let new = merged(text, &picked()).unwrap();
        assert_eq!(
            new,
            "; mine\n[picture]\nframe_rate = 144 ; cap\nreflex = on\nframe_generator = mvfg\nupscaler = fsr\nupscaler_mode = quality\nframe_generation = 6x\n\n[untested]\ngrass_lod = 1\n"
        );
        // Written once, there is nothing more to write; the generator row,
        // left to F10, was not touched.
        assert_eq!(merged(&new, &picked()), None);
        assert_eq!(merged(text, &Settings::default()), None);
        // No file yet.
        let fresh = merged("", &Settings { frame_rate: "uncap".into(), ..Settings::default() }).unwrap();
        assert_eq!(fresh, "[picture]\nframe_rate = uncap\n");
    }

    #[test]
    fn every_pick_is_a_word_the_file_takes() {
        // What `larp_game::settings` offers under these keys (its table is
        // not linked here): a pick outside it would be ignored by the game.
        let file: [(&str, &[&str]); 5] = [
            ("frame_rate", &["30", "40", "60", "70", "80", "90", "120", "144", "165", "240", "uncap"]),
            ("upscaler", &["off", "dlss", "fsr", "dittosr"]),
            ("upscaler_mode", &["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"]),
            ("frame_generation", &["off", "2x", "3x", "4x", "5x", "6x"]),
            ("frame_generator", &["dlss", "fsr", "mvfg", "ditto"]),
        ];
        for row in ROWS {
            let (_, takes) = file.iter().find(|(k, _)| *k == row.key).expect(row.key);
            for (value, _) in row.choices.iter().filter(|c| !c.0.is_empty()) {
                assert!(takes.contains(value), "{}={value}", row.key);
            }
        }
    }

    #[test]
    fn a_change_made_in_f10_comes_back_and_the_launchers_own_stays() {
        let mut s = picked();
        s.f10_synced = synced_of(&s);
        assert_eq!(s.f10_synced, "frame_rate=144|upscaler=fsr|upscaler_mode=quality|frame_generation=6x");
        let file = merged("", &s).unwrap();
        // Nothing changed in F10: nothing taken.
        assert!(read_back(&mut s, &file).is_empty());
        assert_eq!(s, Settings { f10_synced: s.f10_synced.clone(), ..picked() });
        // F10 set the cap to 90 and frame generation to default; the player
        // meanwhile picked Balanced here. F10's two come back, his stays.
        let file = with_entry(&with_entry(&file, "frame_rate", "90"), "frame_generation", "default");
        s.upscaler_scale = "balanced".into();
        assert_eq!(read_back(&mut s, &file), ["frame_rate", "frame_generation"]);
        assert_eq!((s.frame_rate.as_str(), s.frame_generation.as_str(), s.upscaler_scale.as_str()), ("90", "", "balanced"));
        assert_eq!(s.f10_synced, "frame_rate=90|upscaler=fsr|upscaler_mode=quality");
        // Changed in both: F10's wins.
        let file = with_entry(&file, "frame_rate", "120");
        s.frame_rate = "30".into();
        assert_eq!(read_back(&mut s, &file), ["frame_rate"]);
        assert_eq!(s.frame_rate, "120");
        // A value the launcher does not offer, or a row never synced, is not taken.
        let file = with_entry(&with_entry(&file, "frame_generator", "mvfg"), "upscaler", "9");
        assert_eq!(read_back(&mut s, &file), ["upscaler"]);
        assert_eq!((s.upscaler.as_str(), s.frame_generator.as_str()), ("", ""));
    }

    #[test]
    fn an_older_launcher_ini_keeps_its_picks_and_writes_them_at_the_next_play() {
        // As written before the rows went into the file: picks, no synced values.
        let old = "[launcher]\nframe_rate=120\nupscaler=fsr\nframe_generation=2x\nframe_generator=\n";
        let mut s = Settings::parse(old);
        assert_eq!((s.frame_rate.as_str(), s.f10_synced.as_str()), ("120", ""));
        // The file still holds what F10 kept while the variable overrode it: not taken.
        let stale = "[picture]\nframe_rate = 60\nframe_generation = off\n";
        assert!(read_back(&mut s, stale).is_empty());
        assert_eq!((s.frame_rate.as_str(), s.frame_generation.as_str()), ("120", "2x"));
        // The next Play writes the launcher's, as its variables won before.
        let new = merged(stale, &s).unwrap();
        assert_eq!(new, "[picture]\nframe_rate = 120\nframe_generation = 2x\nupscaler = fsr\n");
        s.f10_synced = synced_of(&s);
        let back = Settings::parse(&s.to_ini());
        assert_eq!(back.f10_synced, "frame_rate=120|upscaler=fsr|frame_generation=2x");
        assert_eq!(back.frame_rate, "120");
    }

    #[test]
    fn the_file_is_written_and_read_back_on_disk() {
        let root = std::env::temp_dir().join(format!("larp-f10rows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let title = root.join("data").join("1A2B3C4D");
        let layout = Layout::find(&root, |_| false);
        let mut s = picked();
        // No title folder yet: nothing written, and the start is told why.
        assert!(write_at_start(&s, &layout).is_err());
        assert!(!title.exists());
        std::fs::create_dir_all(&title).unwrap();
        std::fs::write(title.join("settings.ini"), "[picture]\nreflex = on\n").unwrap();
        write_at_start(&s, &layout).unwrap();
        let text = std::fs::read_to_string(title.join("settings.ini")).unwrap();
        assert_eq!(text, "[picture]\nreflex = on\nframe_rate = 144\nupscaler = fsr\nupscaler_mode = quality\nframe_generation = 6x\n");
        s.f10_synced = synced_of(&s);
        std::fs::write(title.join("settings.ini"), text.replace("6x", "2x")).unwrap();
        assert_eq!(read_back_file(&mut s, &layout), ["frame_generation"]);
        assert_eq!(s.frame_generation, "2x");
        // All rows left to F10: the file is not touched, missing or not.
        assert!(write_at_start(&Settings::default(), &Layout::find(&root.join("none"), |_| false)).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_launchers_hdr_switch_and_f10s_hdr_row_follow_each_other() {
        let on = "[picture]\nhdr = on\n";
        // Turned off here after it was on in both: the file says off at Play.
        let mut s = Settings { hdr: false, f10_synced: "hdr=on".into(), ..Settings::default() };
        assert!(read_back(&mut s, on).is_empty());
        assert!(!s.hdr);
        assert_eq!(merged(on, &s).as_deref(), Some("[picture]\nhdr = off\n"));
        assert_eq!(synced_at_start(&s), "hdr=off");
        // Turned on in F10 since the launcher saw off: the launcher takes it.
        let mut s = Settings { hdr: false, f10_synced: "hdr=off".into(), ..Settings::default() };
        assert_eq!(read_back(&mut s, on), ["hdr"]);
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        // On in both: nothing taken, nothing written.
        let mut s = Settings { hdr: true, f10_synced: "hdr=on".into(), ..Settings::default() };
        assert!(read_back(&mut s, on).is_empty());
        assert_eq!(merged(on, &s), None);
        // F10's `default` (or no line) is off, said by nobody: the launcher keeps its own.
        let mut s = Settings { hdr: true, f10_synced: "hdr=on".into(), ..Settings::default() };
        assert!(read_back(&mut s, "[picture]\nhdr = default\n").is_empty());
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        assert_eq!(merged("", &Settings::default()), None);
        // The rows keep the HDR entry beside them.
        let mut s = Settings { hdr: true, ..picked() };
        s.f10_synced = synced_at_start(&s);
        assert_eq!(s.f10_synced, "frame_rate=144|upscaler=fsr|upscaler_mode=quality|frame_generation=6x|hdr=on");
        let file = merged("", &s).unwrap();
        assert!(read_back(&mut s, &with_entry(&file, "frame_rate", "90")) == ["frame_rate"]);
        assert_eq!(s.f10_synced, "frame_rate=90|upscaler=fsr|upscaler_mode=quality|frame_generation=6x|hdr=on");
    }

    #[test]
    fn hdr_turned_on_in_f10_before_the_launcher_kept_it_stays_on() {
        // A launcher.ini from before: HDR off here, on in F10, and it ran on.
        let mut s = Settings { hdr: false, ..Settings::default() };
        assert_eq!(read_back(&mut s, "[picture]\nhdr = on\n"), ["hdr"]);
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        assert_eq!(merged("[picture]\nhdr = on\n", &s), None);
        // On here and off in F10 ran on too (the variable won): still on,
        // and the next Play writes it.
        let mut s = Settings { hdr: true, ..Settings::default() };
        assert!(read_back(&mut s, "[picture]\nhdr = off\n").is_empty());
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=off");
        assert_eq!(merged("[picture]\nhdr = off\n", &s).as_deref(), Some("[picture]\nhdr = on\n"));
    }

    #[test]
    fn hdr_is_written_and_read_back_on_disk_with_no_row_picked() {
        let root = std::env::temp_dir().join(format!("larp-f10hdr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let title = root.join("data").join("1A2B3C4D");
        let layout = Layout::find(&root, |_| false);
        std::fs::create_dir_all(&title).unwrap();
        std::fs::write(title.join("settings.ini"), "[picture]\nhdr = on\n").unwrap();
        // Nothing synced yet: F10's on is taken.
        let mut s = Settings::default();
        assert_eq!(read_back_file(&mut s, &layout), ["hdr"]);
        assert!(s.hdr);
        // Turned off here: Play writes it, with no row picked.
        s.hdr = false;
        assert!(write_at_start(&s, &layout).unwrap().holds);
        assert_eq!(std::fs::read_to_string(title.join("settings.ini")).unwrap(), "[picture]\nhdr = off\n");
        // Already held: still recorded.
        assert!(write_at_start(&s, &layout).unwrap().holds);
        // A file that cannot be read, or no folder: left alone, and nothing
        // is recorded as seen in it.
        std::fs::remove_file(title.join("settings.ini")).unwrap();
        std::fs::create_dir(title.join("settings.ini")).unwrap();
        let left = write_at_start(&Settings { hdr: true, ..Settings::default() }, &layout).unwrap();
        assert!(!left.holds, "{}", left.said);
        assert!(!write_at_start(&Settings { hdr: true, ..Settings::default() }, &Layout::find(&root.join("none"), |_| false)).unwrap().holds);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn play_takes_what_f10_changed_in_a_run_not_read_back_before_writing() {
        // HDR turned on in F10 in a mod hunt's round (not read back): the
        // next Play keeps it, and does not write the launcher's off.
        let root = std::env::temp_dir().join(format!("larp-f10play-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let title = root.join("data").join("1A2B3C4D");
        let layout = Layout::find(&root, |_| false);
        std::fs::create_dir_all(&title).unwrap();
        std::fs::write(title.join("settings.ini"), "[picture]\nhdr = on\nframe_rate = 90\n").unwrap();
        let mut s = Settings { hdr: false, frame_rate: "60".into(), f10_synced: "frame_rate=60|hdr=off".into(), ..Settings::default() };
        assert_eq!(take_changes(&mut s, &layout), ["frame_rate", "hdr"]);
        assert!(write_at_start(&s, &layout).unwrap().holds);
        assert!(s.hdr);
        assert_eq!(s.frame_rate, "90");
        assert_eq!(std::fs::read_to_string(title.join("settings.ini")).unwrap(), "[picture]\nhdr = on\nframe_rate = 90\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_read_yet_is_off() {
        let seen = Seen::default();
        assert_eq!(seen.switch("frame_generation"), "");
        assert_eq!(seen.runs(Some(crate::gpu::AMD)), crate::fgtruth::Runs::Off);
    }
}
