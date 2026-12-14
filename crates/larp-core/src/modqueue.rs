//! Mod changes asked for while the game runs, for the launcher to make at
//! the next start.
//!
//! A mod the game has loaded cannot be unloaded, and one it has not cannot
//! be loaded safely mid-run. So the GG Mod menu's Mods page (F9) only notes
//! what the player wants in [`FILE`], beside `launcher.ini`: a mod turned on
//! or off, or a mod file of the release's `extras\` folder added. The
//! launcher makes the changes while the game is not running (at its start
//! and when a run ends), with its own trial and checkpoint rules, and
//! removes the file.
//!
//! The launcher alone writes `mod-trial.ini` ([`TRIAL_FILE`]): it holds
//! those notes in memory while the game runs and writes them when the run
//! ends, so a second writer would be written over. The game only reads them
//! ([`trial_marks`]) to say which mods are on trial.
//!
//! Everything here but [`load`], [`save`] and [`write_replacing`] is pure.

use std::path::{Path, PathBuf};

/// The changes waiting, beside `launcher.ini`.
pub const FILE: &str = "mod-queue.ini";
/// The launcher's trial notes, beside `launcher.ini`.
pub const TRIAL_FILE: &str = "mod-trial.ini";
/// The file's format: another is not read.
const VERSION: &str = "1";
/// Changes kept at most.
pub const MAX: usize = 64;
/// The longest file name a change may name.
const MAX_NAME: usize = 120;

/// Is this file name a mod, and if so its enabled name and whether it is on?
/// `trainer.dll` → on; `trainer.asi` → on; `trainer.dll.off` → off; anything
/// else → not a mod.
pub fn classify(name: &str) -> Option<(String, bool)> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".dll") || lower.ends_with(".asi") {
        return Some((name.to_owned(), true));
    }
    if let Some(stem) = lower.strip_suffix(".off")
        && (stem.ends_with(".dll") || stem.ends_with(".asi"))
    {
        // Keep the original case of the enabled name.
        let enabled = &name[..name.len() - ".off".len()];
        return Some((enabled.to_owned(), false));
    }
    None
}

/// A mod file found in one of the mods folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The file name as it is (or would be) when enabled, e.g. `trainer.dll`.
    pub display: String,
    /// The file on disk right now (ends in `.off` when disabled).
    pub path: PathBuf,
    pub enabled: bool,
}

/// Several folders' listings merged into one view, deduplicated by the
/// enabled name (case-insensitively), sorted by name. `folders` is `(dir,
/// file-names-in-it)`. A copy that is on wins over one turned off (it is the
/// one that loads), then the first folder (the order the runtime loads them).
pub fn collect(folders: &[(PathBuf, Vec<String>)]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (dir, names) in folders {
        for n in names {
            let Some((display, enabled)) = classify(n) else {
                continue;
            };
            let e = Found { display, path: dir.join(n), enabled };
            match out.iter_mut().find(|k| k.display.eq_ignore_ascii_case(&e.display)) {
                None => out.push(e),
                Some(k) if !k.enabled && e.enabled => *k = e,
                Some(_) => {}
            }
        }
    }
    out.sort_by_key(|e| e.display.to_ascii_lowercase());
    out
}

/// Whether `name` is a mod's enabled file name and nothing else: no folder,
/// no drive, no control character, not a name Windows keeps for itself.
pub fn name_ok(name: &str) -> bool {
    name.len() <= MAX_NAME
        && classify(name).is_some_and(|(_, on)| on)
        && !name.starts_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '='))
}

/// Whether `rel` is a place under the release's `extras\` folder a mod file
/// may be added from: the folder itself or its `mods\`, `/` between parts.
pub fn extras_rel_ok(rel: &str) -> bool {
    name_ok(rel.strip_prefix("mods/").unwrap_or(rel))
}

/// The file name of a place under `extras\`.
pub fn leaf(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// One change the player asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Want {
    /// The mod of this enabled file name turned on.
    On(String),
    /// Turned off.
    Off(String),
    /// The file at this place under `extras\` copied into `mods\`.
    Add(String),
}

impl Want {
    /// The mod file's name.
    pub fn name(&self) -> &str {
        match self {
            Want::On(n) | Want::Off(n) => n,
            Want::Add(rel) => leaf(rel),
        }
    }
}

/// What a press on a row did to the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flip {
    /// The change now waits for the next start.
    Queued,
    /// A change that waited was taken back: things stay as they are.
    TakenBack,
}

/// Why a file's text is not a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged(pub String);

/// The changes waiting, in the order they were asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Queue {
    pub wants: Vec<Want>,
}

impl Queue {
    /// What is asked of the mod `name`: on (`true`) or off; none when nothing is.
    pub fn pending(&self, name: &str) -> Option<bool> {
        self.wants.iter().rev().find_map(|w| match w {
            Want::On(n) if n.eq_ignore_ascii_case(name) => Some(true),
            Want::Off(n) if n.eq_ignore_ascii_case(name) => Some(false),
            _ => None,
        })
    }

    /// Whether the file at `rel` under `extras\` waits to be added.
    pub fn adding(&self, rel: &str) -> bool {
        self.wants.iter().any(|w| matches!(w, Want::Add(r) if r.eq_ignore_ascii_case(rel)))
    }

    /// The switch of the mod `name`, which is on (`on_now`) or off in its
    /// folder, pressed: a change that waited is taken back, else the
    /// opposite of how it is now is asked for. `Err` when the name is not a
    /// mod's or the queue is full; the queue is then as it was.
    pub fn flip(&mut self, name: &str, on_now: bool) -> Result<Flip, &'static str> {
        if !name_ok(name) {
            return Err("That is not a mod file's name.");
        }
        let before = self.wants.len();
        self.wants
            .retain(|w| !matches!(w, Want::On(n) | Want::Off(n) if n.eq_ignore_ascii_case(name)));
        if self.wants.len() != before {
            return Ok(Flip::TakenBack);
        }
        if self.wants.len() >= MAX {
            return Err("Too many changes are waiting already. Start the game again from ViceLarp first.");
        }
        self.wants.push(if on_now { Want::Off(name.to_owned()) } else { Want::On(name.to_owned()) });
        Ok(Flip::Queued)
    }

    /// The Add button of the file at `rel` under `extras\` pressed: asked
    /// for, or taken back when it was.
    pub fn flip_add(&mut self, rel: &str) -> Result<Flip, &'static str> {
        if !extras_rel_ok(rel) {
            return Err("That is not a mod file's name.");
        }
        let before = self.wants.len();
        self.wants.retain(|w| !matches!(w, Want::Add(r) if r.eq_ignore_ascii_case(rel)));
        if self.wants.len() != before {
            return Ok(Flip::TakenBack);
        }
        if self.wants.len() >= MAX {
            return Err("Too many changes are waiting already. Start the game again from ViceLarp first.");
        }
        self.wants.push(Want::Add(rel.to_owned()));
        Ok(Flip::Queued)
    }

    pub fn to_text(&self) -> String {
        let mut text = String::from(
            "# Mod changes asked for in the game's GG Mod menu (F9). The launcher makes them\n\
             # at the next start and removes this file. Not to be edited.\n",
        );
        text.push_str("version=");
        text.push_str(VERSION);
        text.push('\n');
        for w in &self.wants {
            let (key, value) = match w {
                Want::On(n) => ("on", n),
                Want::Off(n) => ("off", n),
                Want::Add(rel) => ("add", rel),
            };
            text.push_str(key);
            text.push('=');
            text.push_str(value);
            text.push('\n');
        }
        text
    }

    /// The queue read back; anything not as [`Self::to_text`] writes it is
    /// an error, and nothing of the file is then done.
    pub fn parse(text: &str) -> Result<Queue, Damaged> {
        let mut version = None;
        let mut q = Queue::default();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim_end_matches('\r').trim_start_matches('\u{feff}');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = || Damaged(format!("line {} is not one of its own", n + 1));
            let (key, value) = line.split_once('=').ok_or_else(bad)?;
            let want = match key {
                "version" if version.is_none() && q.wants.is_empty() => {
                    version = Some(value.to_owned());
                    continue;
                }
                "on" if name_ok(value) => Want::On(value.to_owned()),
                "off" if name_ok(value) => Want::Off(value.to_owned()),
                "add" if extras_rel_ok(value) => Want::Add(value.to_owned()),
                _ => return Err(bad()),
            };
            if q.wants.len() >= MAX {
                return Err(Damaged("too many changes".into()));
            }
            q.wants.push(want);
        }
        if version.as_deref() != Some(VERSION) {
            return Err(Damaged("not this version's format".into()));
        }
        Ok(q)
    }
}

/// The queue's place: beside `launcher.ini`, in the Larp folder.
pub fn file(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// What reading the queue found.
#[derive(Debug)]
pub enum Loaded {
    Queue(Queue),
    /// Not as [`Queue::to_text`] writes it.
    Damaged(String),
    /// There, but not readable now.
    Unreadable(std::io::Error),
}

/// Reads the queue; no file is an empty queue.
pub fn load(file: &Path) -> Loaded {
    match std::fs::read(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::Queue(Queue::default()),
        Err(e) => Loaded::Unreadable(e),
        Ok(bytes) => match String::from_utf8(bytes) {
            Err(_) => Loaded::Damaged("it is not text".into()),
            Ok(text) => match Queue::parse(&text) {
                Ok(q) => Loaded::Queue(q),
                Err(Damaged(why)) => Loaded::Damaged(why),
            },
        },
    }
}

/// Writes the queue whole or not at all; an empty one removes the file.
pub fn save(file: &Path, q: &Queue) -> std::io::Result<()> {
    if q.wants.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    write_replacing(file, q.to_text())
}

/// Writes `bytes` to `path` whole or not at all: into `<name>.new` beside
/// it, flushed to the disk, then renamed over it, so a crash, a power cut or
/// a full disk mid-write leaves the old file, never half of the new one.
pub fn write_replacing(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut name = path.file_name().map(std::ffi::OsString::from).unwrap_or_default();
    name.push(".new");
    let tmp = path.with_file_name(name);
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes.as_ref())?;
        f.sync_all()
    });
    match written.and_then(|()| std::fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// ------------------------------------------------------- the trial notes ---

/// Why a mod on the launcher's record carries a warning sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caution {
    /// The game crashed with it on, and the launcher turned it off.
    Crashed,
    /// It can read saved passwords.
    Passwords,
    /// Its code is packed: what it does cannot be seen from outside.
    Packed,
}

impl Caution {
    pub fn words(self) -> &'static str {
        match self {
            Caution::Crashed => "The game crashed with it on, so the launcher turned it off.",
            Caution::Passwords => "It can read saved passwords.",
            Caution::Packed => "Its code is packed: what it does cannot be seen from outside.",
        }
    }
}

/// What the launcher's trial notes say of one mod, as far as the game shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mark {
    /// Its shown name.
    pub name: String,
    /// Its `.asi` and `.dll` files' names.
    pub files: Vec<String>,
    /// On trial, and the runs that ended well so far.
    pub trial: Option<u32>,
    pub crashed_off: bool,
    /// What its look inside found (the notes' `can` line).
    can: String,
}

impl Mark {
    /// Why it carries a warning sign, the gravest first; none when nothing does.
    pub fn caution(&self) -> Option<Caution> {
        let has = |word: &str| self.can.split(',').any(|w| w.trim() == word);
        if self.crashed_off {
            Some(Caution::Crashed)
        } else if has("passwords") {
            Some(Caution::Passwords)
        } else if has("packed") {
            Some(Caution::Packed)
        } else {
            None
        }
    }
}

/// The mods of the launcher's trial notes (`mod-trial.ini`'s text). A
/// glance, not the launcher's strict reading: lines it does not know are
/// passed over, and text that is not the notes gives no marks.
pub fn trial_marks(text: &str) -> Vec<Mark> {
    let mut out: Vec<Mark> = Vec::new();
    let mut stage_trial = false;
    let mut clean = 0u32;
    let close = |out: &mut Vec<Mark>, stage_trial: bool, clean: u32| {
        if let Some(m) = out.last_mut() {
            m.trial = stage_trial.then_some(clean);
        }
    };
    for raw in text.lines().take(20_000) {
        let line = raw.trim_end_matches('\r').trim_start_matches('\u{feff}');
        if line == "[mod]" {
            close(&mut out, stage_trial, clean);
            if out.len() >= 400 {
                return out;
            }
            out.push(Mark::default());
            stage_trial = false;
            clean = 0;
            continue;
        }
        let (Some(m), Some((key, value))) = (out.last_mut(), line.split_once('=')) else {
            continue;
        };
        match key {
            "name" => m.name = value.chars().filter(|c| !c.is_control()).take(80).collect(),
            "stage" => stage_trial = value == "trial",
            "clean" => clean = value.parse().unwrap_or(0),
            "crashed-off" => m.crashed_off = value == "1",
            "can" => m.can = value.chars().take(200).collect(),
            "file" if name_ok(leaf(value)) && m.files.len() < 64 => m.files.push(leaf(value).to_owned()),
            _ => {}
        }
    }
    close(&mut out, stage_trial, clean);
    out
}

/// The mark of the mod whose file is `name`.
pub fn mark_of<'a>(marks: &'a [Mark], name: &str) -> Option<&'a Mark> {
    marks.iter().find(|m| m.files.iter().any(|f| f.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_files_are_told_from_the_rest_and_off_ones_keep_their_case() {
        assert_eq!(classify("Trainer.ASI"), Some(("Trainer.ASI".into(), true)));
        assert_eq!(classify("Trainer.Dll.OFF"), Some(("Trainer.Dll".into(), false)));
        assert_eq!(classify("readme.txt"), None);
        assert_eq!(classify("x.off"), None);
    }

    #[test]
    fn folders_merge_by_name_and_the_copy_that_is_on_wins() {
        let found = collect(&[
            (PathBuf::from("a"), vec!["b.asi.off".into(), "notes.txt".into(), "Z.dll".into()]),
            (PathBuf::from("b"), vec!["B.asi".into(), "z.dll.off".into()]),
        ]);
        assert_eq!(
            found,
            vec![
                Found { display: "B.asi".into(), path: PathBuf::from("b").join("B.asi"), enabled: true },
                Found { display: "Z.dll".into(), path: PathBuf::from("a").join("Z.dll"), enabled: true },
            ]
        );
    }

    #[test]
    fn only_a_plain_mod_file_name_is_taken() {
        for good in ["a.asi", "My Mod.dll", "GG-Extras.asi"] {
            assert!(name_ok(good), "{good}");
        }
        for bad in [
            "a.asi.off",
            "a.txt",
            "..\\a.asi",
            "x/a.asi",
            "C:a.asi",
            ".asi",
            " a.asi",
            "a\n.asi",
            "a=b.asi",
            "",
        ] {
            assert!(!name_ok(bad), "{bad:?}");
        }
        assert!(!name_ok(&format!("{}.asi", "a".repeat(MAX_NAME))));
        assert!(extras_rel_ok("GG-Extras.asi"));
        assert!(extras_rel_ok("mods/nocrashcam.asi"));
        assert!(!extras_rel_ok("mods/../x.asi"));
        assert!(!extras_rel_ok("other/x.asi"));
        assert!(!extras_rel_ok("mods/mods/x.asi"));
        assert_eq!(leaf("mods/nocrashcam.asi"), "nocrashcam.asi");
    }

    #[test]
    fn a_press_asks_for_the_opposite_and_a_second_press_takes_it_back() {
        let mut q = Queue::default();
        assert_eq!(q.flip("A.asi", true), Ok(Flip::Queued));
        assert_eq!(q.wants, vec![Want::Off("A.asi".into())]);
        assert_eq!(q.pending("a.ASI"), Some(false));
        assert_eq!(q.flip("a.asi", true), Ok(Flip::TakenBack));
        assert_eq!(q, Queue::default());
        assert_eq!(q.flip("B.dll", false), Ok(Flip::Queued));
        assert_eq!(q.pending("B.dll"), Some(true));
        assert_eq!(q.pending("A.asi"), None);
        assert_eq!(q.flip_add("mods/C.asi"), Ok(Flip::Queued));
        assert!(q.adding("mods/c.asi"));
        assert_eq!(q.flip_add("mods/C.asi"), Ok(Flip::TakenBack));
        assert!(!q.adding("mods/C.asi"));
    }

    #[test]
    fn a_bad_name_or_a_full_queue_leaves_the_queue_as_it_was() {
        let mut q = Queue::default();
        assert!(q.flip("..\\evil.asi", true).is_err());
        assert!(q.flip_add("../evil.asi").is_err());
        assert!(q.wants.is_empty());
        for i in 0..MAX {
            assert_eq!(q.flip(&format!("m{i}.asi"), true), Ok(Flip::Queued));
        }
        let full = q.clone();
        assert!(q.flip("one-more.asi", true).is_err());
        assert!(q.flip_add("one-more.asi").is_err());
        assert_eq!(q, full);
        // Taking one back still works when full.
        assert_eq!(q.flip("m0.asi", true), Ok(Flip::TakenBack));
    }

    #[test]
    fn the_queue_round_trips_through_its_text() {
        let q = Queue {
            wants: vec![Want::Off("A.asi".into()), Want::On("B b.dll".into()), Want::Add("mods/C.asi".into())],
        };
        assert_eq!(Queue::parse(&q.to_text()), Ok(q.clone()));
        let crlf = q.to_text().replace('\n', "\r\n");
        assert_eq!(Queue::parse(&format!("\u{feff}{crlf}")), Ok(q));
        assert_eq!(Queue::parse(&Queue::default().to_text()), Ok(Queue::default()));
    }

    #[test]
    fn text_that_is_not_a_queue_is_refused_whole() {
        for bad in [
            "",
            "on=A.asi\n",
            "version=2\non=A.asi\n",
            "version=1\non=..\\A.asi\n",
            "version=1\nadd=C:\\x.asi\n",
            "version=1\nremove=A.asi\n",
            "version=1\njunk\n",
            "version=1\non=A.asi\nversion=1\n",
        ] {
            assert!(Queue::parse(bad).is_err(), "{bad:?}");
        }
        let many = format!("version=1\n{}", "on=A.asi\n".repeat(MAX + 1));
        assert!(Queue::parse(&many).is_err());
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-modqueue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saving_replaces_the_file_whole_and_an_empty_queue_removes_it() {
        let dir = temp("save");
        let f = file(&dir);
        assert!(matches!(load(&f), Loaded::Queue(q) if q.wants.is_empty()));
        let mut q = Queue::default();
        q.flip("A.asi", true).unwrap();
        save(&f, &q).unwrap();
        assert!(!dir.join(format!("{FILE}.new")).exists());
        assert!(matches!(load(&f), Loaded::Queue(read) if read == q));
        save(&f, &Queue::default()).unwrap();
        assert!(!f.exists());
        save(&f, &Queue::default()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_that_fails_leaves_the_old_file_and_no_new_one() {
        let dir = temp("fail");
        // A folder where the file should be: the rename is refused.
        let f = dir.join("taken");
        std::fs::create_dir_all(f.join("inside")).unwrap();
        let mut q = Queue::default();
        q.flip("A.asi", true).unwrap();
        assert!(save(&f, &q).is_err());
        assert!(f.join("inside").is_dir());
        assert!(!dir.join("taken.new").exists());
        // A folder that is not there: nothing can be made.
        assert!(save(&dir.join("none").join(FILE), &q).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_said_to_be_damaged() {
        let dir = temp("damaged");
        let f = file(&dir);
        std::fs::write(&f, "version=1\nwhat\n").unwrap();
        assert!(matches!(load(&f), Loaded::Damaged(_)));
        std::fs::write(&f, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(load(&f), Loaded::Damaged(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_trial_notes_give_each_mods_files_trial_and_warning() {
        let text = "# notes\nversion=1\n\n[mod]\nrepo=maker/A\nname=Alpha\nstage=trial\nclean=1\ncrashed-off=0\ncan=internet\nfile=A.asi\nfile=data/a.ini\nfile=sub/A2.dll\n\n\
                    [mod]\nname=Beta\nstage=kept\nclean=2\ncrashed-off=1\ncan=\nfile=B.asi\n\n\
                    [mod]\nname=Gamma\nstage=kept\ncan=keyboard,passwords,packed\nfile=G.asi\n\n\
                    [mod]\nname=Delta\nstage=trial\ncan=packed\nfile=D.asi\n";
        let marks = trial_marks(text);
        assert_eq!(marks.len(), 4);
        assert_eq!(marks[0].name, "Alpha");
        assert_eq!(marks[0].files, vec!["A.asi".to_owned(), "A2.dll".to_owned()]);
        assert_eq!(marks[0].trial, Some(1));
        assert_eq!(marks[0].caution(), None);
        assert_eq!(marks[1].trial, None);
        assert_eq!(marks[1].caution(), Some(Caution::Crashed));
        assert_eq!(marks[2].caution(), Some(Caution::Passwords));
        assert_eq!(marks[3].trial, Some(0));
        assert_eq!(marks[3].caution(), Some(Caution::Packed));
        assert_eq!(mark_of(&marks, "a2.DLL").map(|m| m.name.as_str()), Some("Alpha"));
        assert!(mark_of(&marks, "a.ini").is_none());
        assert!(trial_marks("not the notes\nname=x\n").is_empty());
        assert!(trial_marks("").is_empty());
    }
}
