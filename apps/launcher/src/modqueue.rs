//! The mod changes asked for in the game's GG Mod menu (F9, the Mods page),
//! made here: a loaded mod cannot be taken out of a running game, so the
//! menu only notes what the player wants in `mod-queue.ini`
//! ([`larp_core::modqueue`]) and the launcher makes the changes while the
//! game is not running, at its start and when a run ends.
//!
//! Each change goes the way its button on the Mods page goes: a mod on the
//! trial record is switched with all its files ([`trial::set_on`]), and one
//! a crash had turned off starts its trial over; any other mod is renamed
//! ([`modman::set_enabled`]); a file from the release's `extras\` is copied
//! in ([`modman::add_copy`]). Nothing is deleted. A change that cannot be
//! made is said and dropped, and the queue is removed once it was read, so
//! a change is never made twice against the player's later wishes.

use std::path::Path;

use larp_core::modqueue::{self, Loaded, Want};

use crate::modget::leaf;
use crate::modman;
use crate::trial::{self, Presence};

/// What making the changes did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// What was done, or could not be, for the player to read.
    pub notes: Vec<String>,
    /// The trial record changed and is to be written.
    pub trial_changed: bool,
    /// A file in the mods folders was renamed or added.
    pub mods_changed: bool,
}

fn word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Turns the mod whose file is `name` on or off. `Ok(true)`: done;
/// `Ok(false)`: it was so already.
fn switch(root: &Path, state: &mut trial::State, name: &str, on: bool, out: &mut Applied) -> Result<bool, String> {
    let mods_dir = root.join("mods");
    let on_record = state.mods.iter().position(|r| r.mod_files().any(|f| leaf(f).eq_ignore_ascii_case(name)));
    if let Some(i) = on_record {
        let r = state.mods[i].clone();
        match trial::presence(&mods_dir, &r) {
            Presence::Gone => return Err(format!("{name} is no longer in your mods folder, so it was not turned {}.", word(on))),
            now if (now == Presence::On) == on => return Ok(false),
            _ => {}
        }
        trial::set_on(&mods_dir, &r, on)?;
        if on && r.crashed_off {
            // As "Turn it on again" on the Play page: its trial starts over.
            state.turned_on_again(i);
            out.trial_changed = true;
        }
        return Ok(true);
    }
    let mods = modman::scan(root);
    let Some(entry) = modman::find(&mods, name) else {
        return Err(format!("{name} is no longer in your mods folder, so it was not turned {}.", word(on)));
    };
    if entry.enabled == on {
        return Ok(false);
    }
    modman::set_enabled(entry, on)
        .map(|_| true)
        .map_err(|e| format!("{name} could not be turned {} ({e}).", word(on)))
}

/// Copies the file at `rel` under `extras\` into `mods\`, on.
fn add(root: &Path, rel: &str) -> Result<bool, String> {
    let name = modqueue::leaf(rel);
    let mods = modman::scan(root);
    if let Some(entry) = modman::find(&mods, name) {
        if entry.enabled {
            return Ok(false);
        }
        return modman::set_enabled(entry, true).map(|_| true).map_err(|e| format!("{name} could not be turned on ({e})."));
    }
    let src = rel.split('/').fold(root.join("extras"), |p, part| p.join(part));
    if !src.is_file() {
        return Err(format!("{name} is no longer in the extras folder, so it was not added."));
    }
    modman::add_copy(&src, &root.join("mods"))
        .map(|_| true)
        .map_err(|e| format!("{name} could not be added to your mods folder ({e})."))
}

/// Makes the changes waiting in `<root>\mod-queue.ini` and removes it. With
/// no file nothing is read past it and nothing is written. Never called
/// while the game runs or a mod hunt has the mods folder.
pub fn apply(root: &Path, state: &mut trial::State) -> Applied {
    let mut out = Applied::default();
    let file = modqueue::file(root);
    let queue = match modqueue::load(&file) {
        Loaded::Queue(q) if q.wants.is_empty() => return out,
        Loaded::Queue(q) => q,
        Loaded::Unreadable(e) => {
            out.notes.push(format!(
                "The mod changes you asked for in the game ({}) cannot be read now ({e}). Nothing was changed; they wait for the next start.",
                modqueue::FILE
            ));
            return out;
        }
        Loaded::Damaged(why) => {
            let gone = std::fs::remove_file(&file).is_ok();
            out.notes.push(format!(
                "The mod changes you asked for in the game ({}) were damaged ({why}). Nothing was changed{}.",
                modqueue::FILE,
                if gone { "; ask again on the Mods page here or in the game" } else { "" }
            ));
            return out;
        }
    };
    // The queue goes first: a change that fails is said, not tried again at
    // every start, and a launcher that dies mid-way does not repeat the rest
    // against what the player did since.
    if let Err(e) = modqueue::save(&file, &modqueue::Queue::default()) {
        out.notes.push(format!(
            "The mod changes you asked for in the game ({}) could not be taken off the list ({e}). Nothing was changed.",
            modqueue::FILE
        ));
        return out;
    }
    let (mut done, mut failed): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for want in &queue.wants {
        let made = match want {
            Want::On(name) => switch(root, state, name, true, &mut out).map(|did| did.then(|| format!("{name} on"))),
            Want::Off(name) => switch(root, state, name, false, &mut out).map(|did| did.then(|| format!("{name} off"))),
            Want::Add(rel) => add(root, rel).map(|did| did.then(|| format!("{} added", modqueue::leaf(rel)))),
        };
        match made {
            Ok(Some(what)) => done.push(what),
            Ok(None) => {}
            Err(e) => failed.push(e),
        }
    }
    out.mods_changed = !done.is_empty();
    if !done.is_empty() {
        out.notes.push(format!("As you asked in the game (F9, Mods): {}.", done.join(", ")));
    }
    out.notes.extend(failed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modget::tests::temp;
    use crate::trial::{Record, Stage, State};
    use larp_core::modqueue::Queue;

    fn record(name: &str, files: &[&str]) -> Record {
        Record {
            repo: format!("maker/{name}"),
            id: 0,
            name: name.to_owned(),
            tag: "v1".into(),
            asset: format!("{name}.zip"),
            sha256: "AB".repeat(32),
            installed: 1_800_000_000,
            stage: Stage::Kept,
            clean: 2,
            crashed_off: false,
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            replaced: Vec::new(),
            checkpoint: Vec::new(),
            were_on: Vec::new(),
            can: String::new(),
        }
    }

    fn put(root: &Path, rel: &str, bytes: &str) {
        let path = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn has(root: &Path, rel: &str) -> bool {
        rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part)).is_file()
    }

    fn queue(root: &Path, wants: Vec<Want>) {
        modqueue::save(&modqueue::file(root), &Queue { wants }).unwrap();
    }

    #[test]
    fn no_queue_does_nothing_and_writes_nothing() {
        let root = temp("queue-none");
        let mut state = State::default();
        assert_eq!(apply(&root, &mut state), Applied::default());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_mods_are_renamed_and_an_extra_is_copied_in_and_the_queue_goes() {
        let root = temp("queue-plain");
        put(&root, "mods/A.asi", "a");
        put(&root, "mods/B.dll.off", "b");
        put(&root, "extras/mods/C.asi", "c");
        queue(&root, vec![Want::Off("A.asi".into()), Want::On("B.dll".into()), Want::Add("mods/C.asi".into())]);
        let mut state = State::default();
        let did = apply(&root, &mut state);
        assert!(has(&root, "mods/A.asi.off") && !has(&root, "mods/A.asi"));
        assert!(has(&root, "mods/B.dll") && !has(&root, "mods/B.dll.off"));
        assert!(has(&root, "mods/C.asi") && has(&root, "extras/mods/C.asi"));
        assert!(did.mods_changed && !did.trial_changed);
        assert_eq!(did.notes, vec!["As you asked in the game (F9, Mods): A.asi off, B.dll on, C.asi added.".to_owned()]);
        assert!(!modqueue::file(&root).exists());
        // A second start finds nothing to do.
        assert_eq!(apply(&root, &mut state), Applied::default());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_mod_on_record_is_switched_with_all_its_files_and_a_crashed_one_starts_its_trial_over() {
        let root = temp("queue-record");
        put(&root, "mods/A.asi.off", "a");
        put(&root, "mods/A-helper.dll.off", "h");
        put(&root, "mods/K.asi", "k");
        let mut state = State { mods: vec![record("Alpha", &["A.asi", "A-helper.dll", "a.ini"]), record("Kept", &["K.asi"])] };
        state.mods[0].crashed_off = true;
        queue(&root, vec![Want::On("a.asi".into()), Want::Off("K.asi".into())]);
        let did = apply(&root, &mut state);
        assert!(has(&root, "mods/A.asi") && has(&root, "mods/A-helper.dll"));
        assert!(has(&root, "mods/K.asi.off"));
        assert!(did.trial_changed && did.mods_changed);
        assert_eq!(state.mods[0].stage, Stage::Trial);
        assert!(!state.mods[0].crashed_off);
        assert_eq!(state.mods[0].clean, 0);
        // Turning a kept mod off changes nothing on its record.
        assert_eq!(state.mods[1], record("Kept", &["K.asi"]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_change_already_so_is_passed_over_in_silence() {
        let root = temp("queue-same");
        put(&root, "mods/A.asi", "a");
        put(&root, "mods/C.asi", "c");
        put(&root, "extras/C.asi", "c2");
        queue(&root, vec![Want::On("A.asi".into()), Want::Add("C.asi".into())]);
        let did = apply(&root, &mut State::default());
        assert_eq!(did, Applied::default());
        assert_eq!(std::fs::read_to_string(root.join("mods").join("C.asi")).unwrap(), "c", "never written over");
        assert!(!modqueue::file(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_cannot_be_done_is_said_and_the_rest_is_still_done() {
        let root = temp("queue-fail");
        put(&root, "mods/A.asi", "a");
        // Both names there and different: the switch refuses to write over one.
        put(&root, "mods/D.asi", "one");
        put(&root, "mods/D.asi.off", "two");
        let mut state = State { mods: vec![record("Gone", &["G.asi"])] };
        queue(
            &root,
            vec![
                Want::Off("Missing.asi".into()),
                Want::On("G.asi".into()),
                Want::Add("mods/None.asi".into()),
                Want::Off("D.asi".into()),
                Want::Off("A.asi".into()),
            ],
        );
        let did = apply(&root, &mut state);
        assert!(has(&root, "mods/A.asi.off"));
        assert!(has(&root, "mods/D.asi") && has(&root, "mods/D.asi.off"));
        assert_eq!(did.notes.len(), 5, "{:?}", did.notes);
        assert_eq!(did.notes[0], "As you asked in the game (F9, Mods): A.asi off.");
        assert!(did.notes[1].contains("Missing.asi is no longer in your mods folder"));
        assert!(did.notes[2].contains("G.asi is no longer in your mods folder"));
        assert!(did.notes[3].contains("None.asi is no longer in the extras folder"));
        assert!(did.notes[4].contains("D.asi could not be turned off"));
        assert!(!did.trial_changed);
        assert!(!modqueue::file(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_queue_changes_nothing_and_is_removed() {
        let root = temp("queue-damaged");
        put(&root, "mods/A.asi", "a");
        std::fs::write(modqueue::file(&root), "version=1\noff=A.asi\noff=..\\x.asi\n").unwrap();
        let did = apply(&root, &mut State::default());
        assert!(has(&root, "mods/A.asi"), "none of a damaged queue is done");
        assert_eq!(did.notes.len(), 1);
        assert!(did.notes[0].contains("were damaged"));
        assert!(!did.mods_changed);
        assert!(!modqueue::file(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_game_reads_of_the_notes_what_the_launcher_wrote() {
        let mut a = record("Alpha", &["A.asi", "data/a.ini"]);
        a.stage = Stage::Trial;
        a.clean = 1;
        a.can = "internet,packed".into();
        let mut b = record("Beta", &["sub/B.dll"]);
        b.crashed_off = true;
        let marks = modqueue::trial_marks(&State { mods: vec![a, b] }.to_text());
        assert_eq!(marks.len(), 2);
        assert_eq!((marks[0].name.as_str(), marks[0].trial), ("Alpha", Some(1)));
        assert_eq!(marks[0].files, vec!["A.asi".to_owned()]);
        assert_eq!(marks[0].caution(), Some(modqueue::Caution::Packed));
        assert_eq!((marks[1].trial, marks[1].caution()), (None, Some(modqueue::Caution::Crashed)));
        assert_eq!(modqueue::mark_of(&marks, "b.dll").map(|m| m.name.as_str()), Some("Beta"));
        assert_eq!(modqueue::TRIAL_FILE, trial::FILE);
    }
}
