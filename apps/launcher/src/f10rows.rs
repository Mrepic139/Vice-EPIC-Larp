//! The options the launcher and the F10 menu share: the rows of [`ROWS`].
//! A variable (or `--console`) would fix its F10 row for the run, so the
//! launcher passes none of them: before a start it writes its picks into the
//! F10 menu's two files, where they are the values the run starts with and
//! F10 changes them freely. The title's `settings.ini` keeps most (as "Hold
//! my frame rate" is kept); the menu's own `menu_style.ini` keeps the
//! console and the options of the next start ([`Kept`]).
//!
//! Who wins, row by row ([`read_back`], [`merged`]):
//! - A variable set outside the launcher, or a line of Tools > More
//!   variables, wins over the file and fixes the F10 row, as documented.
//!   Autopilot's own line is no such line: it is written into the file as a
//!   pick, and a change made in F10 takes it out ([`Row::line`]).
//! - Safe mode passes its own variables and writes nothing.
//! - A row left at "F10 menu decides" is never written: the file's value
//!   stands. A row whose empty choice names a value instead ("Game default",
//!   "System language", the console's Auto) has what the launcher wrote
//!   there before taken out again ([`Row::clears`]).
//! - A row with a pick is written at Play when the file says otherwise.
//! - When the game closes, and when the launcher opens: a row whose value
//!   in the file is no longer what the launcher last wrote or saw
//!   (`f10_synced`) was changed in F10 (or by hand), and the launcher's row
//!   takes it; `default` there makes the row "F10 menu decides". A row the
//!   file still holds as synced keeps the launcher's pick.
//! - Changed in both since the last start, the file's (F10's) wins.
//! - With no synced value yet for a row (a `launcher.ini` from before it was
//!   shared), nothing is read back: the launcher's pick goes into the file
//!   at the next Play, as its variable won before.
//! - Where a file cannot be written (the title has no folder before its
//!   first start, or the file cannot be read or replaced), that one start
//!   passes the rows as variables, as before, and says so in its log.
//!
//! HDR10 follows the same rules beside the rows, as a switch: the file's
//! `hdr` (`on` / `off`; `default` or no line is off, said by nobody) and
//! the launcher's toggle, kept in `f10_synced` as `hdr=on|off`. On is also
//! passed as `LARP_HDR=1`, as before. A launcher.ini from before this
//! takes F10's `on` (it ran on), and keeps its own on over F10's off.
//!
//! The game's motion blur is the other switch ([`FLAGS`]): on in the game,
//! so a file that says nothing is on, and off here until asked for. An `on`
//! said in F10 before the launcher had the switch is kept.
//!
//! Also here: the rows as the next start takes them ([`Seen`]), so a page
//! can say what will run and not only what was picked.

use std::time::{Duration, Instant};

use larp_core::menufile;

use crate::config::{self, Choice, Layout, Settings};
use crate::holdswitch::{value_of, with_entry};

/// Which of the F10 menu's files keeps a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The title's `settings.ini`; a row at its default says `default`.
    Settings,
    /// The menu's own `menu_style.ini`, which has no line for a row at its
    /// default. Its options count from the next start.
    Menu,
}

/// An option both the launcher and F10 change.
pub struct Row {
    /// Its key in the file that keeps it (`larp_game::settings`,
    /// `larp_hle::settings`).
    pub key: &'static str,
    /// The variable (or argument) that sets the same thing, and fixes the
    /// F10 row.
    pub var: &'static str,
    /// The launcher's values.
    pub choices: &'static [Choice],
    pub kept: Kept,
    /// The launcher's values the file has another word for: the launcher's,
    /// then the file's.
    words: &'static [(&'static str, &'static str)],
    /// The launcher's value for a file with no line of it.
    unsaid: &'static str,
    /// The empty choice names a value itself, so what the launcher wrote
    /// before goes out of the file when the row is left empty.
    clears: bool,
    /// Autopilot's line of More variables is this row's pick.
    line: bool,
    get: fn(&Settings) -> String,
    set: fn(&mut Settings, String),
}

impl Row {
    /// The launcher's pick; empty when the row is left to F10.
    pub fn pick(&self, settings: &Settings) -> String {
        (self.get)(settings)
    }

    /// A value of the file as a launcher row holds it: empty for `default`
    /// or a value the row does not offer.
    fn read(&self, value: Option<&str>) -> String {
        let v = value.unwrap_or("").trim();
        if v.is_empty() || (self.kept == Kept::Settings && v.eq_ignore_ascii_case("default")) {
            return self.unsaid.to_owned();
        }
        let v = self.words.iter().find(|(_, file)| file.eq_ignore_ascii_case(v)).map_or(v, |(ours, _)| ours);
        self.choices.iter().find(|c| c.0.eq_ignore_ascii_case(v)).map_or(String::new(), |c| c.0.to_owned())
    }

    /// The file's word for the launcher's `pick`.
    fn word<'a>(&self, pick: &'a str) -> &'a str
    where
        'static: 'a,
    {
        self.words.iter().find(|(ours, _)| *ours == pick).map_or(pick, |(_, file)| file)
    }

    /// What the file's `text` holds for the row.
    fn held(&self, text: &str) -> String {
        match self.kept {
            Kept::Settings => self.read(value_of(text, self.key)),
            Kept::Menu => self.read(menufile::values(text).get(self.key).map(String::as_str)),
        }
    }

    /// `text` with the row at `pick` (none: at its default).
    fn put(&self, text: &str, pick: Option<&str>) -> String {
        match self.kept {
            Kept::Settings => with_entry(text, self.key, pick.map_or("default", |p| self.word(p))),
            Kept::Menu => {
                let mut values = menufile::values(text);
                match pick.filter(|p| *p != self.unsaid) {
                    Some(p) => values.insert(self.key.to_owned(), self.word(p).to_owned()),
                    None => values.remove(self.key),
                };
                menufile::text(&values)
            }
        }
    }
}

/// A row of the Graphics page in the title's settings file, under the
/// launcher's own words.
const fn graphics(
    key: &'static str,
    var: &'static str,
    choices: &'static [Choice],
    get: fn(&Settings) -> String,
    set: fn(&mut Settings, String),
) -> Row {
    Row { key, var, choices, kept: Kept::Settings, words: &[], unsaid: "", clears: false, line: false, get, set }
}

/// A row of the next start in the menu's own file; `unsaid` is its default
/// there.
const fn start(
    key: &'static str,
    var: &'static str,
    choices: &'static [Choice],
    unsaid: &'static str,
    get: fn(&Settings) -> String,
    set: fn(&mut Settings, String),
) -> Row {
    Row { key, var, choices, kept: Kept::Menu, words: &[], unsaid, clears: false, line: false, get, set }
}

/// `LARP_TEXTURE_DETAIL`'s values and `LARP_PIPELINE_WAIT_MS`'s, which the
/// launcher sets only by Autopilot's line.
const TEXTURE_DETAILS: &[Choice] = &[("full", "Full"), ("1", "1 level down"), ("2", "2 levels down")];
const PIPELINE_WAITS: &[Choice] = &[("0", "Off"), ("4", "4 ms"), ("8", "8 ms"), ("16", "16 ms")];
/// The file's word for the runtime's own FSR version.
const FSR_WORDS: &[(&str, &str)] = &[("default", "newest")];

pub const ROWS: &[Row] = &[
    graphics("frame_rate", "LARP_FRAME_RATE", config::FRAME_RATES, |s| s.frame_rate.clone(), |s, v| s.frame_rate = v),
    graphics("upscaler", "LARP_UPSCALER", config::UPSCALERS, |s| s.upscaler.clone(), |s, v| s.upscaler = v),
    graphics(
        "upscaler_mode",
        "LARP_UPSCALER_SCALE",
        config::UPSCALER_SCALES,
        |s| s.upscaler_scale.clone(),
        |s, v| s.upscaler_scale = v,
    ),
    graphics(
        "frame_generation",
        "LARP_FRAME_GENERATION",
        config::FRAME_GENERATIONS,
        |s| s.frame_generation.clone(),
        |s, v| s.frame_generation = v,
    ),
    graphics(
        "frame_generator",
        "LARP_FRAME_GENERATOR",
        config::FRAME_GENERATORS,
        |s| s.frame_generator.clone(),
        |s, v| s.frame_generator = v,
    ),
    Row {
        clears: true,
        ..graphics("resolution", "LARP_RESOLUTION", config::RESOLUTIONS, |s| s.resolution.clone(), |s, v| s.resolution = v)
    },
    Row {
        clears: true,
        ..graphics("language", "LARP_LANGUAGE", config::LANGUAGES, |s| s.language.clone(), |s, v| s.language = v)
    },
    Row {
        words: &[("1", "1 level down"), ("2", "2 levels down")],
        clears: true,
        line: true,
        ..graphics(
            "texture_detail",
            "LARP_TEXTURE_DETAIL",
            TEXTURE_DETAILS,
            |s| line_pick(s, "LARP_TEXTURE_DETAIL", TEXTURE_DETAILS),
            |s, v| take_line(s, "LARP_TEXTURE_DETAIL", &v),
        )
    },
    Row {
        clears: true,
        ..start("console", CONSOLE, config::CONSOLES, "", |s| s.console.clone(), |s, v| s.console = v)
    },
    start(
        "display_mode",
        "LARP_DISPLAY_MODE",
        config::DISPLAY_MODES,
        "windowed",
        |s| s.display_mode.clone(),
        |s, v| s.display_mode = v,
    ),
    Row {
        words: FSR_WORDS,
        ..start(
            "fsr_version",
            "LARP_FSR_VERSION",
            config::FSR_VERSIONS,
            "default",
            |s| s.fsr_version.clone(),
            |s, v| s.fsr_version = v,
        )
    },
    Row {
        words: FSR_WORDS,
        ..start(
            "fsr_fg_version",
            "LARP_FSR_FG_VERSION",
            config::FSR_FG_VERSIONS,
            "default",
            |s| s.fsr_fg_version.clone(),
            |s, v| s.fsr_fg_version = v,
        )
    },
    start(
        "fsr_fg_swap_chain",
        "LARP_FSR_FG_PROXY",
        config::FSR_SWITCHES,
        "0",
        |s| s.fsr_fg_pacing.clone(),
        |s, v| s.fsr_fg_pacing = v,
    ),
    start("fg_async", "LARP_FG_ASYNC", config::FSR_SWITCHES, "0", |s| s.fg_async.clone(), |s, v| s.fg_async = v),
    Row {
        clears: true,
        line: true,
        ..start(
            "pipeline_wait",
            "LARP_PIPELINE_WAIT_MS",
            PIPELINE_WAITS,
            "0",
            |s| line_pick(s, "LARP_PIPELINE_WAIT_MS", PIPELINE_WAITS),
            |s, v| take_line(s, "LARP_PIPELINE_WAIT_MS", &v),
        )
    },
];

/// The console's row is fixed by an argument of `larp run`, not a variable.
const CONSOLE: &str = "--console";

/// Autopilot's own line of `var`, where it is one of `choices`. Potato mode
/// sets the texture detail by a variable of its own, which a line goes over
/// as before.
fn line_pick(settings: &Settings, var: &str, choices: &[Choice]) -> String {
    if settings.potato && var == "LARP_TEXTURE_DETAIL" {
        return String::new();
    }
    crate::autopilot::own_line(settings, var).filter(|v| choices.iter().any(|c| c.0 == v)).unwrap_or_default()
}

/// A change made in F10 to a row Autopilot's line picked: the line goes, and
/// the file's value stands.
fn take_line(settings: &mut Settings, var: &str, value: &str) {
    if crate::autopilot::own_line(settings, var).is_some_and(|v| v != value) {
        crate::autopilot::drop_line(settings, var);
    }
}

/// Whether the extra line of `var` is a pick written into F10's file, and so
/// no variable of the start.
pub fn line_in_file(settings: &Settings, var: &str) -> bool {
    ROWS.iter().any(|r| r.line && r.var.eq_ignore_ascii_case(var) && !r.pick(settings).is_empty())
}

/// The variables of the rows picked, for a start whose files do not hold
/// them.
pub fn variables(settings: &Settings) -> impl Iterator<Item = (&'static str, String)> {
    ROWS.iter().filter(|r| r.var != CONSOLE).map(|r| (r.var, r.pick(settings))).filter(|(_, v)| !v.is_empty())
}

/// The launcher's pick for the variable `var`, when it is one of [`ROWS`]
/// and picked: what the next start's file will hold.
pub fn pick_for_var(settings: &Settings, var: &str) -> Option<String> {
    ROWS.iter().find(|r| r.var.eq_ignore_ascii_case(var)).map(|r| r.pick(settings)).filter(|v| !v.is_empty())
}

/// `f10_synced` read: the rows by key.
fn synced(text: &str) -> Vec<(&str, &str)> {
    text.split('|').filter_map(|part| part.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect()
}

/// The rows picked in `settings`, as `f10_synced` keeps them.
pub fn synced_of(settings: &Settings) -> String {
    ROWS.iter()
        .map(|r| (r.key, r.pick(settings)))
        .filter(|(_, pick)| !pick.is_empty())
        .map(|(key, pick)| format!("{key}={pick}"))
        .collect::<Vec<_>>()
        .join("|")
}

/// A switch of the launcher kept in the F10 menu's file beside the rows.
struct Flag {
    key: &'static str,
    /// What the game does while the file does not say (`default`, no line
    /// or another word).
    unsaid: bool,
    /// F10's own word for the game's (`default`) is taken as a change too,
    /// once a value has been seen: from off, one step back in F10 says it.
    default_counts: bool,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
}

const FLAGS: [Flag; 2] = [
    Flag { key: "hdr", unsaid: false, default_counts: false, get: |s| s.hdr, set: |s, on| s.hdr = on },
    Flag { key: "motion_blur", unsaid: true, default_counts: true, get: |s| s.motion_blur, set: |s, on| s.motion_blur = on },
];

fn flag_word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

impl Flag {
    /// The file's word where it says `on` or `off`.
    fn said(&self, text: &str) -> Option<bool> {
        match value_of(text, self.key)?.trim().to_ascii_lowercase().as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }
    }
}

/// `f10_synced` after a start whose file was written: the rows picked and
/// the switches.
pub fn synced_at_start(settings: &Settings) -> String {
    let rows = synced_of(settings);
    let flags = FLAGS.iter().map(|f| format!("{}={}", f.key, flag_word((f.get)(settings))));
    Some(rows).filter(|r| !r.is_empty()).into_iter().chain(flags).collect::<Vec<_>>().join("|")
}

/// The `text` of one of the menu's files with the launcher's picks put in:
/// each row kept there whose pick the file does not already hold, and none
/// for a row that clears what the launcher wrote before. Every other value
/// stays. None when nothing changes.
pub fn merged(text: &str, settings: &Settings, kept: Kept) -> Option<String> {
    let was = synced(&settings.f10_synced);
    let mut out: Option<String> = None;
    for row in ROWS.iter().filter(|r| r.kept == kept) {
        let pick = row.pick(settings);
        let now = out.as_deref().unwrap_or(text);
        let held = row.held(now);
        let new = if !pick.is_empty() {
            (held != pick).then(|| row.put(now, Some(&pick)))
        } else {
            // Only what the launcher itself put there.
            let ours = row.clears && was.iter().any(|(k, v)| *k == row.key && !v.is_empty() && *v == held);
            (ours && held != row.unsaid).then(|| row.put(now, None))
        };
        if new.is_some() {
            out = new;
        }
    }
    for flag in FLAGS.iter().filter(|_| kept == Kept::Settings) {
        let now = out.as_deref().unwrap_or(text);
        let on = (flag.get)(settings);
        if flag.said(now).unwrap_or(flag.unsaid) != on {
            out = Some(with_entry(now, flag.key, flag_word(on)));
        }
    }
    out
}

/// The texts of the F10 menu's two files; none for one that is not there
/// or cannot be read, whose rows are then not read back.
#[derive(Clone, Copy, Debug, Default)]
pub struct Texts<'a> {
    pub settings: Option<&'a str>,
    pub menu: Option<&'a str>,
}

impl<'a> Texts<'a> {
    fn of(self, kept: Kept) -> Option<&'a str> {
        match kept {
            Kept::Settings => self.settings,
            Kept::Menu => self.menu,
        }
    }
}

/// Takes into `settings` the rows the files hold otherwise than
/// `settings.f10_synced` says: changed in F10 or by hand since the launcher
/// last wrote or saw them. The keys of the rows taken. A row never synced is
/// not read (see the module's rules), a switch as they say.
pub fn read_back(settings: &mut Settings, texts: Texts<'_>) -> Vec<&'static str> {
    let was = settings.f10_synced.clone();
    let was = synced(&was);
    let mut taken = Vec::new();
    // What the files hold now is what was seen, for the rows still picked
    // and for those whose earlier pick is yet to go out of them.
    let mut next: Vec<String> = Vec::new();
    for row in ROWS {
        let Some((_, seen)) = was.iter().find(|(k, _)| *k == row.key) else { continue };
        let Some(text) = texts.of(row.kept) else {
            next.push(format!("{}={seen}", row.key));
            continue;
        };
        let file = row.held(text);
        let changed = file != *seen && file != row.pick(settings);
        if changed {
            (row.set)(settings, file.clone());
            taken.push(row.key);
        }
        let to_clear = row.clears && !changed && !file.is_empty() && file == *seen;
        if !row.pick(settings).is_empty() || to_clear {
            next.push(format!("{}={file}", row.key));
        }
    }
    // The switches: F10's word since the launcher last saw another is
    // taken; with none seen yet, only `on` (as it ran). A file that says
    // nothing keeps what was seen.
    for flag in &FLAGS {
        let seen = was.iter().find(|(k, _)| *k == flag.key).map(|(_, v)| *v);
        let said = texts.settings.and_then(|t| {
            let default = || value_of(t, flag.key).is_some_and(|v| v.trim().eq_ignore_ascii_case("default"));
            flag.said(t).or_else(|| (flag.default_counts && seen.is_some() && default()).then_some(flag.unsaid))
        });
        if let Some(on) = said
            && on != (flag.get)(settings)
            && seen.map_or(on, |w| w != flag_word(on))
        {
            (flag.set)(settings, on);
            taken.push(flag.key);
        }
        if let Some(word) = said.map(flag_word).or(seen) {
            next.push(format!("{}={word}", flag.key));
        }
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

/// Before a start: the launcher's picks written into the F10 menu's files.
/// `Ok` with what was done, for the run's log; `Err` with why a file was
/// left as it is (the start then passes the rows as variables).
pub fn write_at_start(settings: &Settings, layout: &Layout) -> Result<Done, String> {
    let path = file(settings, layout).ok_or("the game has no settings folder before its first start")?;
    let mut done = write_one(settings, &path, Kept::Settings)?;
    let menu = write_one(settings, &path.with_file_name(menufile::NAME), Kept::Menu)?;
    done.said = format!("{}; {}", done.said, menu.said);
    Ok(done)
}

/// [`write_at_start`] for the file at `path`, which keeps the rows `kept`.
fn write_one(settings: &Settings, path: &std::path::Path, kept: Kept) -> Result<Done, String> {
    // With no row of the file picked, only the switches may need it, and
    // where it cannot be had they do without: HDR's off is the game's own
    // and its on goes as `LARP_HDR=1`, and motion blur waits for a start
    // that can write it. Nothing is then recorded as seen in it.
    let picked = ROWS.iter().any(|r| r.kept == kept && !r.pick(settings).is_empty());
    // A file that is there but cannot be read is left alone: written from
    // nothing, it would lose the player's other settings.
    let text = match std::fs::read(path) {
        Ok(bytes) => crate::runs::decode_text(&bytes),
        // A menu file made here starts with the launcher's text choice, as
        // one made for it alone does (`crate::textstyle::at_start`).
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match kept {
            Kept::Settings => String::new(),
            Kept::Menu => crate::textstyle::merged("", &settings.text),
        },
        Err(_) if !picked => return Ok(Done { said: format!("{} left as it is", path.display()), holds: false }),
        Err(e) => return Err(format!("{} could not be read ({e})", path.display())),
    };
    match merged(&text, settings, kept) {
        None => Ok(Done { said: format!("{} already holds the launcher's picks", path.display()), holds: true }),
        Some(new) => config::write_replacing(path, new)
            .map(|()| Done { said: format!("the launcher's picks written to {}", path.display()), holds: true })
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

/// [`read_back`] from the files the next start reads. Nothing where there
/// is no settings file.
pub fn read_back_file(settings: &mut Settings, layout: &Layout) -> Vec<&'static str> {
    let Some(path) = file(settings, layout) else { return Vec::new() };
    let text = |path: &std::path::Path| std::fs::read(path).ok().map(|bytes| crate::runs::decode_text(&bytes));
    let Some(own) = text(&path) else { return Vec::new() };
    let menu = text(&path.with_file_name(menufile::NAME));
    read_back(settings, Texts { settings: Some(&own), menu: menu.as_deref() })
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
    let picks: Vec<String> = ROWS.iter().map(|r| r.pick(settings)).collect();
    [settings.game_dir.as_str(), settings.extra_env.as_str(), settings.f10_synced.as_str(), &picks.join("\u{1e}")].join("\u{1f}")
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

    /// The settings file's part of [`read_back`] and [`merged`].
    fn back(s: &mut Settings, text: &str) -> Vec<&'static str> {
        read_back(s, Texts { settings: Some(text), menu: None })
    }
    fn put(text: &str, s: &Settings) -> Option<String> {
        merged(text, s, Kept::Settings)
    }
    /// The launcher's default display mode, which every start has picked.
    const SHOWN: &str = "display_mode=borderless";

    /// The settings a test starts from: the game's own motion blur, which
    /// the file needs no word for (it has a test of its own).
    fn plain() -> Settings {
        Settings { motion_blur: true, ..Settings::default() }
    }

    /// Play writes the rows and the window reads them back, at its start and when the game closes.
    #[test]
    fn the_window_writes_the_rows_at_play_and_reads_them_back() {
        let ui = include_str!("ui.rs");
        assert!(ui.contains("let rows = crate::f10rows::write_at_start(&self.settings, &self.paths);"));
        assert!(ui.contains("crate::f10rows::take_changes(&mut self.settings, &self.paths);"));
        assert!(ui.contains("crate::f10rows::read_back_file(&mut settings, &paths);"));
        assert!(ui.contains("crate::f10rows::read_back_file(&mut self.settings, &self.paths);"));
    }

    #[test]
    fn a_reading_is_made_again_for_changed_rows() {
        let before = key(&plain());
        let a = Settings { frame_generator: "mvfg".into(), ..plain() };
        assert_ne!(key(&a), before);
        let b = Settings { extra_env: "LARP_FRAME_GENERATION=6x".into(), ..plain() };
        assert_ne!(key(&b), before);
        // A row that no switch here depends on does not ask for a reading.
        let c = Settings { skip_intro: !plain().skip_intro, ..plain() };
        assert_eq!(key(&c), before);
    }

    fn picked() -> Settings {
        Settings {
            frame_rate: "144".into(),
            upscaler: "fsr".into(),
            upscaler_scale: "quality".into(),
            frame_generation: "6x".into(),
            ..plain()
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
        let exe = std::path::Path::new("G\\game.exe");
        s.console = "series-s".into();
        assert!(!s.run_args(exe).iter().any(|a| a == "--console"));
        s.live_as_env = true;
        let env = s.environment(&layout);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("LARP_FRAME_RATE"), Some("144"));
        assert_eq!(get("LARP_FRAME_GENERATION"), Some("6x"));
        assert_eq!(get("LARP_UPSCALER_SCALE"), Some("quality"));
        assert_eq!(get("LARP_DISPLAY_MODE"), Some("borderless"));
        assert!(s.run_args(exe).iter().any(|a| a == "--console"));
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
        let new = put(text, &picked()).unwrap();
        assert_eq!(
            new,
            "; mine\n[picture]\nframe_rate = 144 ; cap\nreflex = on\nframe_generator = mvfg\nupscaler = fsr\nupscaler_mode = quality\nframe_generation = 6x\n\n[untested]\ngrass_lod = 1\n"
        );
        // Written once, there is nothing more to write; the generator row,
        // left to F10, was not touched.
        assert_eq!(put(&new, &picked()), None);
        assert_eq!(put(text, &plain()), None);
        // No file yet.
        let fresh = put("", &Settings { frame_rate: "uncap".into(), ..plain() }).unwrap();
        assert_eq!(fresh, "[picture]\nframe_rate = uncap\n");
    }

    #[test]
    fn every_pick_is_a_word_the_file_takes() {
        // The tables of the game's own side, read as text (neither crate is
        // linked here): a pick outside them would be passed over in silence,
        // and the option run at its default.
        const SETTINGS: &str = include_str!("../../../crates/larp-game/src/settings.rs");
        const MENU: &str = include_str!("../../../crates/larp-hle/src/settings/extra.rs");
        const CONSOLE_WORDS: &str = include_str!("../../../crates/larp-hle/src/settings.rs");
        let entry = |table: &'static str, key: &str| -> &'static str {
            let at = table.find(&format!("        key: \"{key}\",")).unwrap_or_else(|| panic!("F10 has no row {key}"));
            let rest = &table[at..];
            &rest[..rest.find("\n    }").expect("the entry's end")]
        };
        for row in ROWS {
            for (value, _) in row.choices.iter().filter(|c| !c.0.is_empty() && c.0 != row.unsaid) {
                let word = row.word(value);
                let taken = match (row.kept, row.key) {
                    (Kept::Settings, _) => entry(SETTINGS, row.key).contains(&format!("c(\"{word}\", ")),
                    (Kept::Menu, "console") => CONSOLE_WORDS.contains(&format!("\"{word}\" => ")),
                    (Kept::Menu, _) => entry(MENU, row.key).contains(&format!("\"{word}\"")),
                };
                assert!(taken, "{}={word}", row.key);
            }
            // The variable named here is the one that fixes the F10 row.
            if row.kept == Kept::Settings {
                assert!(entry(SETTINGS, row.key).contains(&format!("env: Some(\"{}\")", row.var)), "{}", row.var);
            }
        }
    }

    #[test]
    fn every_word_f10_keeps_is_a_launcher_choice() {
        // The other way: a value F10 offers that the launcher lacks would
        // come back as "F10 menu decides". The caps under 30 are F10's own.
        const SETTINGS: &str = include_str!("../../../crates/larp-game/src/settings.rs");
        for row in ROWS.iter().filter(|r| r.kept == Kept::Settings) {
            let at = SETTINGS.find(&format!("        key: \"{}\",", row.key)).expect(row.key);
            let rest = &SETTINGS[at..];
            let entry = &rest[..rest.find("\n    }").expect("the entry's end")];
            let mut words = 0;
            for word in entry.split("c(\"").skip(1).filter_map(|w| w.split('"').next()) {
                words += 1;
                if row.key == "frame_rate" && ["15", "20", "25"].contains(&word) {
                    continue;
                }
                let read = row.held(&with_entry("", row.key, word));
                assert!(!read.is_empty(), "{}: the launcher has no choice for F10's {word}", row.key);
                assert!(row.word(&read).eq_ignore_ascii_case(word), "{}: {word} came back as {read}", row.key);
            }
            assert!(words > 1, "{}: no choices found", row.key);
        }
    }

    #[test]
    fn a_change_made_in_f10_comes_back_and_the_launchers_own_stays() {
        let mut s = picked();
        s.f10_synced = synced_of(&s);
        assert_eq!(s.f10_synced, format!("frame_rate=144|upscaler=fsr|upscaler_mode=quality|frame_generation=6x|{SHOWN}"));
        let file = put("", &s).unwrap();
        // Nothing changed in F10: nothing taken.
        assert!(back(&mut s, &file).is_empty());
        assert_eq!(s, Settings { f10_synced: s.f10_synced.clone(), ..picked() });
        // F10 set the cap to 90 and frame generation to default; the player
        // meanwhile picked Balanced here. F10's two come back, his stays.
        let file = with_entry(&with_entry(&file, "frame_rate", "90"), "frame_generation", "default");
        s.upscaler_scale = "balanced".into();
        assert_eq!(back(&mut s, &file), ["frame_rate", "frame_generation"]);
        assert_eq!((s.frame_rate.as_str(), s.frame_generation.as_str(), s.upscaler_scale.as_str()), ("90", "", "balanced"));
        assert_eq!(s.f10_synced, format!("frame_rate=90|upscaler=fsr|upscaler_mode=quality|{SHOWN}"));
        // Changed in both: F10's wins.
        let file = with_entry(&file, "frame_rate", "120");
        s.frame_rate = "30".into();
        assert_eq!(back(&mut s, &file), ["frame_rate"]);
        assert_eq!(s.frame_rate, "120");
        // A value the launcher does not offer, or a row never synced, is not taken.
        let file = with_entry(&with_entry(&file, "frame_generator", "mvfg"), "upscaler", "9");
        assert_eq!(back(&mut s, &file), ["upscaler"]);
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
        assert!(back(&mut s, stale).is_empty());
        assert_eq!((s.frame_rate.as_str(), s.frame_generation.as_str()), ("120", "2x"));
        // The next Play writes the launcher's, as its variables won before.
        let new = put(stale, &s).unwrap();
        assert_eq!(new, "[picture]\nframe_rate = 120\nframe_generation = 2x\nupscaler = fsr\nmotion_blur = off\n");
        s.f10_synced = synced_of(&s);
        let back = Settings::parse(&s.to_ini());
        assert_eq!(back.f10_synced, format!("frame_rate=120|upscaler=fsr|frame_generation=2x|{SHOWN}"));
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
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Settings as a start leaves them: every row picked is synced.
    fn started(mut s: Settings) -> Settings {
        s.f10_synced = synced_at_start(&s);
        s
    }

    fn texts<'a>(settings: &'a str, menu: &'a str) -> Texts<'a> {
        Texts { settings: Some(settings), menu: Some(menu) }
    }

    #[test]
    fn the_options_of_the_next_start_go_into_the_menus_own_file_and_come_back() {
        let picks = Settings {
            console: "series-s".into(),
            fsr_version: "3.1".into(),
            fsr_fg_version: "default".into(),
            fsr_fg_pacing: "1".into(),
            fg_async: "0".into(),
            ..plain()
        };
        let before = "console = series-x\nfsr_fg_version = 3.1\npreset_applied = performance\nstyle = new\n";
        let file = merged(before, &picks, Kept::Menu).unwrap();
        // A pick that is F10's default there has no line, as F10 writes it.
        assert_eq!(
            file,
            "console = series-s\ndisplay_mode = borderless\nfsr_fg_swap_chain = 1\nfsr_version = 3.1\npreset_applied = performance\nstyle = new\n"
        );
        assert_eq!(merged(&file, &picks, Kept::Menu), None);
        // None of them goes into the title's settings file.
        assert_eq!(put("", &picks), None);
        // Unchanged in F10: nothing taken.
        let mut s = started(picks.clone());
        assert!(read_back(&mut s, texts("", &file)).is_empty());
        assert_eq!(s.console, "series-s");
        // Changed in F10: the console, the window, and two put back to their defaults.
        let changed = "console = series-x\npreset_applied = performance\nstyle = new\n";
        assert_eq!(read_back(&mut s, texts("", changed)), ["console", "display_mode", "fsr_version", "fsr_fg_swap_chain"]);
        assert_eq!((s.console.as_str(), s.display_mode.as_str()), ("series-x", "windowed"));
        assert_eq!((s.fsr_version.as_str(), s.fsr_fg_pacing.as_str(), s.fg_async.as_str()), ("default", "0", "0"));
        // And the next Play leaves F10's choices as they are.
        assert_eq!(merged(changed, &s, Kept::Menu), None);
        // With the menu's file gone or unreadable, the picks stay.
        let mut s = started(picks);
        assert!(read_back(&mut s, Texts { settings: Some(""), menu: None }).is_empty());
        assert_eq!(s.console, "series-s");
        assert!(s.f10_synced.contains("console=series-s"), "{}", s.f10_synced);
    }

    #[test]
    fn the_resolution_and_language_follow_f10_and_go_out_again_with_the_pick() {
        let mut s = started(Settings { resolution: "1920x1080".into(), language: "ar".into(), ..plain() });
        let file = put("[picture]\nlanguage = en\nresolution = 2560x1440\n", &s).unwrap();
        assert_eq!(file, "[picture]\nlanguage = ar\nresolution = 1920x1080\n");
        let f10 = with_entry(&with_entry(&file, "resolution", "2560x1440"), "language", "pt-BR");
        assert_eq!(back(&mut s, &f10), ["resolution", "language"]);
        assert_eq!((s.resolution.as_str(), s.language.as_str()), ("2560x1440", "pt-BR"));
        assert_eq!(put(&f10, &s), None);
        // "Game default" and "System language" picked here: what the launcher
        // wrote goes out, also when the launcher was opened again in between.
        (s.resolution, s.language) = (String::new(), String::new());
        assert!(back(&mut s, &f10).is_empty());
        assert!(s.resolution.is_empty() && s.language.is_empty());
        assert_eq!(put(&f10, &s).as_deref(), Some("[picture]\nlanguage = default\nresolution = default\n"));
        // A value F10 picked that the launcher never wrote or saw stays.
        let mut s = plain();
        assert!(back(&mut s, &f10).is_empty());
        assert_eq!(put(&f10, &s), None);
        // Left to F10 after a pick, then changed there: F10's stays.
        let mut s = started(Settings { resolution: "1920x1080".into(), ..plain() });
        s.resolution.clear();
        back(&mut s, "[picture]\nresolution = 2560x1440\n");
        assert_eq!(put("[picture]\nresolution = 2560x1440\n", &s), None);
    }

    /// The line Autopilot writes into More variables, with the fix that says so.
    fn autopilots(var: &'static str, to: &str) -> Settings {
        Settings {
            extra_env: format!("LARP_LOG=info\n{var}={to}"),
            autopilot_fixes: vec![crate::autopilot::Fix {
                at: 1,
                cause: crate::autopilot::Cause::Crash,
                step: crate::autopilot::Step::CacheAside,
                knob: crate::autopilot::Knob::Var(var),
                from: String::new(),
                to: to.into(),
                undone: false,
            }],
            ..plain()
        }
    }

    #[test]
    fn autopilots_own_line_is_a_pick_f10_can_change_and_the_players_is_not() {
        let layout = Layout::find(std::path::Path::new("C:\\Larp"), |_| false);
        let passed = |s: &Settings, var: &str| s.environment(&layout).iter().any(|(k, _)| k == var);
        let mut s = started(autopilots("LARP_TEXTURE_DETAIL", "1"));
        assert!(!passed(&s, "LARP_TEXTURE_DETAIL"), "a variable would fix the F10 row");
        assert!(passed(&s, "LARP_LOG"), "the other lines still go");
        let file = put("", &s).unwrap();
        assert_eq!(file, "[picture]\ntexture_detail = 1 level down\n");
        // Full in F10: Autopilot's line goes, and nothing puts it back.
        let full = with_entry(&file, "texture_detail", "default");
        assert_eq!(back(&mut s, &full), ["texture_detail"]);
        assert_eq!(s.extra_env, "LARP_LOG=info");
        assert_eq!(put(&full, &s), None);
        // Undone in the launcher instead: the file's goes out at Play.
        let mut s = started(autopilots("LARP_TEXTURE_DETAIL", "1"));
        s.autopilot_fixes[0].undone = true;
        crate::autopilot::drop_line(&mut s, "LARP_TEXTURE_DETAIL");
        assert_eq!(put(&file, &s).as_deref(), Some("[picture]\ntexture_detail = default\n"));
        // The pipeline wait, in the menu's own file.
        let mut s = started(autopilots("LARP_PIPELINE_WAIT_MS", "8"));
        assert!(!passed(&s, "LARP_PIPELINE_WAIT_MS"));
        assert!(merged("", &s, Kept::Menu).unwrap().contains("pipeline_wait = 8\n"));
        assert_eq!(read_back(&mut s, texts("", "display_mode = borderless\n")), ["pipeline_wait"]);
        assert_eq!(s.extra_env, "LARP_LOG=info");
        // The player's own line, or one he changed, is still a variable.
        for s in [
            Settings { extra_env: "LARP_TEXTURE_DETAIL=1".into(), ..plain() },
            Settings { extra_env: "LARP_TEXTURE_DETAIL=2".into(), ..autopilots("LARP_TEXTURE_DETAIL", "1") },
        ] {
            assert!(passed(&s, "LARP_TEXTURE_DETAIL"), "{}", s.extra_env);
            assert_eq!(put("", &s), None);
        }
        // Where the file cannot be written, the line is the variable it was.
        let s = Settings { live_as_env: true, ..autopilots("LARP_TEXTURE_DETAIL", "1") };
        assert!(passed(&s, "LARP_TEXTURE_DETAIL"));
    }

    #[test]
    fn a_menu_file_made_at_play_keeps_the_players_text_choice() {
        let root = std::env::temp_dir().join(format!("larp-f10menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let title = root.join("data").join("1A2B3C4D");
        let layout = Layout::find(&root, |_| false);
        std::fs::create_dir_all(&title).unwrap();
        let mut s = Settings { console: "series-s".into(), ..plain() };
        s.text.size = 120;
        std::fs::write(title.join("settings.ini"), "[picture]\nhdr = off\n").unwrap();
        assert!(write_at_start(&s, &layout).unwrap().holds);
        let menu = || std::fs::read_to_string(title.join(menufile::NAME)).unwrap();
        assert_eq!(menu(), "console = series-s\ndisplay_mode = borderless\nfont_size = 120\n");
        // Changed in F10, read back, and kept by the next Play.
        s.f10_synced = synced_at_start(&s);
        std::fs::write(title.join(menufile::NAME), menu().replace("series-s", "series-x")).unwrap();
        assert_eq!(read_back_file(&mut s, &layout), ["console"]);
        assert_eq!(s.console, "series-x");
        write_at_start(&s, &layout).unwrap();
        assert!(menu().starts_with("console = series-x\n"), "{}", menu());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_launchers_hdr_switch_and_f10s_hdr_row_follow_each_other() {
        let on = "[picture]\nhdr = on\n";
        // Turned off here after it was on in both: the file says off at Play.
        let mut s = Settings { hdr: false, f10_synced: "hdr=on".into(), ..plain() };
        assert!(back(&mut s, on).is_empty());
        assert!(!s.hdr);
        assert_eq!(put(on, &s).as_deref(), Some("[picture]\nhdr = off\n"));
        assert_eq!(synced_at_start(&s), format!("{SHOWN}|hdr=off|motion_blur=on"));
        // Turned on in F10 since the launcher saw off: the launcher takes it.
        let mut s = Settings { hdr: false, f10_synced: "hdr=off".into(), ..plain() };
        assert_eq!(back(&mut s, on), ["hdr"]);
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        // On in both: nothing taken, nothing written.
        let mut s = Settings { hdr: true, f10_synced: "hdr=on".into(), ..plain() };
        assert!(back(&mut s, on).is_empty());
        assert_eq!(put(on, &s), None);
        // F10's `default` (or no line) is off, said by nobody: the launcher keeps its own.
        let mut s = Settings { hdr: true, f10_synced: "hdr=on".into(), ..plain() };
        assert!(back(&mut s, "[picture]\nhdr = default\n").is_empty());
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        assert_eq!(put("", &plain()), None);
        // The rows keep the HDR entry beside them.
        let mut s = Settings { hdr: true, ..picked() };
        s.f10_synced = synced_at_start(&s);
        assert_eq!(s.f10_synced, format!("frame_rate=144|upscaler=fsr|upscaler_mode=quality|frame_generation=6x|{SHOWN}|hdr=on|motion_blur=on"));
        let file = put("", &s).unwrap();
        assert!(back(&mut s, &with_entry(&file, "frame_rate", "90")) == ["frame_rate"]);
        assert_eq!(s.f10_synced, format!("frame_rate=90|upscaler=fsr|upscaler_mode=quality|frame_generation=6x|{SHOWN}|hdr=on|motion_blur=on"));
    }

    #[test]
    fn hdr_turned_on_in_f10_before_the_launcher_kept_it_stays_on() {
        // A launcher.ini from before: HDR off here, on in F10, and it ran on.
        let mut s = Settings { hdr: false, ..plain() };
        assert_eq!(back(&mut s, "[picture]\nhdr = on\n"), ["hdr"]);
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=on");
        assert_eq!(put("[picture]\nhdr = on\n", &s), None);
        // On here and off in F10 ran on too (the variable won): still on,
        // and the next Play writes it.
        let mut s = Settings { hdr: true, ..plain() };
        assert!(back(&mut s, "[picture]\nhdr = off\n").is_empty());
        assert!(s.hdr);
        assert_eq!(s.f10_synced, "hdr=off");
        assert_eq!(put("[picture]\nhdr = off\n", &s).as_deref(), Some("[picture]\nhdr = on\n"));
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
        let mut s = plain();
        assert_eq!(read_back_file(&mut s, &layout), ["hdr"]);
        assert!(s.hdr);
        // Turned off here: Play writes it, with no row picked.
        s.hdr = false;
        assert!(write_at_start(&s, &layout).unwrap().holds);
        assert_eq!(std::fs::read_to_string(title.join("settings.ini")).unwrap(), "[picture]\nhdr = off\n");
        // Already held: still recorded.
        assert!(write_at_start(&s, &layout).unwrap().holds);
        // A file that cannot be read is left alone, and nothing is recorded
        // as seen in it.
        std::fs::remove_file(title.join("settings.ini")).unwrap();
        std::fs::create_dir(title.join("settings.ini")).unwrap();
        let left = write_at_start(&Settings { hdr: true, ..plain() }, &layout).unwrap();
        assert!(!left.holds, "{}", left.said);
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
        let mut s = Settings { hdr: false, frame_rate: "60".into(), f10_synced: "frame_rate=60|hdr=off".into(), ..plain() };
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

    #[test]
    fn motion_blur_is_off_until_asked_for_and_follows_f10() {
        // A launcher.ini from before the switch, and a file that says
        // nothing (on, in the game): off goes in at the next Play.
        let mut s = Settings::default();
        assert!(!s.motion_blur);
        assert!(back(&mut s, "[picture]\nmotion_blur = default\n").is_empty());
        assert_eq!(put("[picture]\nreflex = on\n", &s).as_deref(), Some("[picture]\nreflex = on\nmotion_blur = off\n"));
        assert!(synced_at_start(&s).ends_with("|motion_blur=off"));
        // Turned on in F10 before the launcher had it: kept, nothing written.
        assert_eq!(back(&mut s, "[picture]\nmotion_blur = on\n"), ["motion_blur"]);
        assert!(s.motion_blur);
        assert_eq!(put("[picture]\nmotion_blur = on\n", &s), None);
        // Off again here, then on in F10 after a run: F10's word is taken.
        s.motion_blur = false;
        assert_eq!(put("[picture]\nmotion_blur = on\n", &s).as_deref(), Some("[picture]\nmotion_blur = off\n"));
        s.f10_synced = synced_at_start(&s);
        assert!(back(&mut s, "[picture]\nmotion_blur = off\n").is_empty());
        assert_eq!(back(&mut s, "[picture]\nmotion_blur = on\n"), ["motion_blur"]);
        assert!(s.motion_blur);
        // One step back in F10 writes `default`, the game's own on: taken.
        s.motion_blur = false;
        s.f10_synced = synced_at_start(&s);
        assert_eq!(back(&mut s, "[picture]\nmotion_blur = default\n"), ["motion_blur"]);
        assert!(s.motion_blur);
        assert_eq!(put("[picture]\nmotion_blur = default\n", &s), None);
        // A settings backup put back is not undone by what F10's file holds.
        let now = Settings { motion_blur: false, frame_rate: "uncap".into(), f10_synced: "frame_rate=uncap|motion_blur=off".into(), ..Settings::default() };
        let mut kept = Settings { motion_blur: true, frame_rate: "120".into(), f10_synced: "frame_rate=120|motion_blur=on".into(), ..Settings::default() };
        kept.keep_records_of(&now);
        let file = "[picture]\nframe_rate = uncap\nmotion_blur = off\n";
        assert!(back(&mut kept, file).is_empty());
        assert_eq!((kept.motion_blur, kept.frame_rate.as_str()), (true, "120"));
        assert_eq!(put(file, &kept).as_deref(), Some("[picture]\nframe_rate = 120\nmotion_blur = on\n"));
        // The rest of the blur (its limit, its strength) is F10's alone.
        s.motion_blur = false;
        let own = "[picture]\nmotion_blur = on\nmotion_blur_scale = 0.5\n";
        assert_eq!(put(own, &s).as_deref(), Some("[picture]\nmotion_blur = off\nmotion_blur_scale = 0.5\n"));
    }
}
