//! GG Mod's Mods page: the mods in the mods folders, each with a switch, and
//! the mod files of the release's `extras\` folder that could be added.
//!
//! A mod the game has loaded cannot be unloaded, and one it has not cannot
//! be loaded safely mid-run: nothing here touches a mod's file. A press
//! only notes the change in `mod-queue.ini` beside `launcher.ini`
//! (`larp_core::modqueue`), and the launcher makes it at the next start
//! with its own trial and checkpoint rules. The page says so on every row.
//!
//! The disk is read and the queue written on a thread of its own
//! ("gg-mod-files"), started at the first visit to the page and asleep
//! between jobs: neither the game's input poll nor the painting thread
//! waits for a disk. It reads the folders when the page is opened and after
//! each press, never on a timer. Nothing here uses the network.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, OnceLock};

use larp_core::modqueue::{self, Caution, Flip, Loaded, Queue};

use super::paint::{Control, RowView, ToastKind};

/// A mod in the mods folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DiskMod {
    /// Its file's name when on, e.g. `trainer.asi`.
    pub file: String,
    /// On in its folder now.
    pub on: bool,
    /// What waits for the next start: on or off.
    pub pending: Option<bool>,
    /// The name the launcher's record has for it.
    pub name: Option<String>,
    /// On trial, and the runs that ended well so far.
    pub trial: Option<u32>,
    pub caution: Option<Caution>,
}

impl DiskMod {
    /// On or off once the changes waiting are made.
    pub fn will_be_on(&self) -> bool {
        self.pending.unwrap_or(self.on)
    }
}

/// A mod file in `extras\` that is not in the mods folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Extra {
    /// Its place under `extras\`, `/` between parts.
    pub rel: String,
    /// It waits to be added at the next start.
    pub queued: bool,
}

/// What the page shows, as last read from the disk.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Listing {
    pub mods: Vec<DiskMod>,
    pub extras: Vec<Extra>,
    /// Read at least once.
    pub read: bool,
}

/// A row of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// The heading over the mods, and the one over the extras.
    Installed,
    Ready,
    Mod(usize),
    Extra(usize),
}

/// Something for the file thread to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Job {
    /// Read the folders again.
    Scan,
    /// The switch of this mod file, on (`on_now`) or off in its folder, pressed.
    Flip { file: String, on_now: bool },
    /// The Add button of this place under `extras\` pressed.
    FlipAdd { rel: String },
}

/// The page's rows: the mods under a heading, then the extras under theirs.
pub(super) fn rows(l: &Listing) -> Vec<Row> {
    let mut out = Vec::with_capacity(l.mods.len() + l.extras.len() + 2);
    if !l.mods.is_empty() {
        out.push(Row::Installed);
        out.extend((0..l.mods.len()).map(Row::Mod));
    }
    if !l.extras.is_empty() {
        out.push(Row::Ready);
        out.extend((0..l.extras.len()).map(Row::Extra));
    }
    out
}

/// What a press on `row` asks of the file thread. `left` and `right` ask for
/// off and on, `confirm` for the other of what it will be, `reset` takes
/// back a change that waits.
pub(super) fn job_for(row: Row, l: &Listing, left: bool, right: bool, confirm: bool, reset: bool) -> Option<Job> {
    match row {
        Row::Mod(i) => {
            let m = l.mods.get(i)?;
            let will = m.will_be_on();
            let flips = confirm || (left && will) || (right && !will) || (reset && m.pending.is_some());
            flips.then(|| Job::Flip { file: m.file.clone(), on_now: m.on })
        }
        Row::Extra(i) => {
            let e = l.extras.get(i)?;
            let flips = confirm || (right && !e.queued) || ((left || reset) && e.queued);
            flips.then(|| Job::FlipAdd { rel: e.rel.clone() })
        }
        Row::Installed | Row::Ready => None,
    }
}

/// The line at the top of the page.
pub(super) fn count_text(l: &Listing) -> String {
    let waiting = l.mods.iter().filter(|m| m.pending.is_some()).count() + l.extras.iter().filter(|e| e.queued).count();
    match waiting {
        0 => "Changes apply at the next start".to_owned(),
        1 => "1 change waits for the next start".to_owned(),
        n => format!("{n} changes wait for the next start"),
    }
}

/// What the page says while it has no rows.
pub(super) fn empty_text(l: &Listing) -> String {
    if l.read {
        "No mods in your mods folder yet. Get some on the launcher's Mods page; they load at the next start.".to_owned()
    } else {
        "Looking in your mods folder…".to_owned()
    }
}

/// How the changes are made, as every row's description ends.
const HOW: &str = "The launcher makes the change when the game has closed: a mod cannot be taken out of or put into a running game.";

/// A row as painted.
pub(super) fn view(row: Row, l: &Listing, v: &mut RowView) {
    v.live = false;
    match row {
        Row::Installed => {
            let on = l.mods.iter().filter(|m| m.on).count();
            v.label = "In your mods folder".to_owned();
            v.value = format!("{on} on  ·  {} off", l.mods.len() - on);
            v.control = Control::Header;
        }
        Row::Ready => {
            v.label = "Ready to add".to_owned();
            v.value = "from the extras folder".to_owned();
            v.control = Control::Header;
        }
        Row::Mod(i) => {
            let Some(m) = l.mods.get(i) else { return };
            v.label = m.file.clone();
            v.control = Control::Switch;
            v.knob = f32::from(u8::from(m.will_be_on()));
            v.pending = m.pending.is_some();
            v.warn = m.caution.is_some();
            let now = if m.on { "On" } else { "Off" };
            v.value = match m.pending {
                Some(true) => "On at the next start".to_owned(),
                Some(false) => "Off at the next start".to_owned(),
                None => now.to_owned(),
            };
            let mut about = String::new();
            if let Some(name) = m.name.as_ref().filter(|n| !n.eq_ignore_ascii_case(&m.file)) {
                about.push_str(name);
                about.push_str(". ");
            }
            about.push_str(match m.pending {
                Some(true) => "Off now, on at the next start. ",
                Some(false) => "On now, off at the next start. ",
                None if m.on => "On. ",
                None => "Off. ",
            });
            if let Some(c) = m.caution {
                about.push_str(c.words());
                about.push(' ');
            }
            about.push_str(HOW);
            v.about = about;
            if let Some(clean) = m.trial {
                v.notes.push(format!("On trial: {clean} of 2 clean runs. A crash with it on turns it off."));
            }
        }
        Row::Extra(i) => {
            let Some(e) = l.extras.get(i) else { return };
            v.label = modqueue::leaf(&e.rel).to_owned();
            v.control = Control::Button;
            v.pending = e.queued;
            v.value = if e.queued { "Queued".to_owned() } else { "Add".to_owned() };
            v.about = format!(
                "{} It comes with this release (extras folder) and is copied into your mods folder. {HOW}",
                if e.queued { "Added at the next start. Press again to take that back." } else { "Not in your mods folder." }
            );
        }
    }
}

// --------------------------------------------------------------- the disk ---

/// The names of the files in `dir` (none for a folder that is not there).
fn names_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .take(4096)
                .collect()
        })
        .unwrap_or_default()
}

/// The mods folders, in the order the runtime loads them (`apps/larp`'s
/// `mods.rs`): beside the Larp folder, in `bin\`, and under the user's
/// local app data.
fn mod_dirs(root: &Path, local: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("mods"), root.join("bin").join("mods")];
    if let Some(local) = local {
        dirs.push(local.join("larp").join("mods"));
    }
    dirs
}

/// Reads the page off the disk: the mods folders, the queue, the launcher's
/// trial notes and `extras\`. A file that is missing or cannot be read
/// leaves its part out; nothing is written.
pub(super) fn scan(root: &Path, local: Option<&Path>) -> Listing {
    let folders: Vec<(PathBuf, Vec<String>)> = mod_dirs(root, local)
        .into_iter()
        .map(|dir| {
            let names = names_in(&dir);
            (dir, names)
        })
        .collect();
    let found = modqueue::collect(&folders);
    let queue = match modqueue::load(&modqueue::file(root)) {
        Loaded::Queue(q) => q,
        Loaded::Damaged(_) | Loaded::Unreadable(_) => Queue::default(),
    };
    let marks = std::fs::read_to_string(root.join(modqueue::TRIAL_FILE))
        .map(|text| modqueue::trial_marks(&text))
        .unwrap_or_default();
    let extras_dir = root.join("extras");
    let mut extras: Vec<Extra> = names_in(&extras_dir)
        .into_iter()
        .map(|n| (n, String::new()))
        .chain(names_in(&extras_dir.join("mods")).into_iter().map(|n| (n, "mods/".to_owned())))
        .filter(|(n, _)| modqueue::name_ok(n) && !found.iter().any(|f| f.display.eq_ignore_ascii_case(n)))
        .map(|(n, prefix)| {
            let rel = format!("{prefix}{n}");
            Extra { queued: queue.adding(&rel), rel }
        })
        .collect();
    extras.sort_by_key(|e| modqueue::leaf(&e.rel).to_ascii_lowercase());
    extras.dedup_by(|b, a| modqueue::leaf(&a.rel).eq_ignore_ascii_case(modqueue::leaf(&b.rel)));
    let mods = found
        .into_iter()
        .map(|f| {
            let mark = modqueue::mark_of(&marks, &f.display);
            DiskMod {
                // A change that asks for what already is waits for nothing.
                pending: queue.pending(&f.display).filter(|&want| want != f.enabled),
                on: f.enabled,
                name: mark.map(|m| m.name.clone()).filter(|n| !n.is_empty()),
                trial: mark.and_then(|m| m.trial),
                caution: mark.and_then(modqueue::Mark::caution),
                file: f.display,
            }
        })
        .collect();
    Listing { mods, extras, read: true }
}

/// Does `job`'s change to the queue: what to tell the player, or why it was
/// not done (the queue file is then as it was).
pub(super) fn press(root: &Path, job: &Job) -> Result<Option<(String, ToastKind)>, String> {
    let file = modqueue::file(root);
    let mut queue = match modqueue::load(&file) {
        Loaded::Queue(q) => q,
        // A damaged queue held nothing the launcher would have done.
        Loaded::Damaged(_) => Queue::default(),
        Loaded::Unreadable(e) => return Err(format!("Not noted: the list of changes cannot be read ({e}). Nothing was changed.")),
    };
    let (name, flip, on) = match job {
        Job::Scan => return Ok(None),
        Job::Flip { file, on_now } => (file.as_str(), queue.flip(file, *on_now), !*on_now),
        Job::FlipAdd { rel } => (modqueue::leaf(rel), queue.flip_add(rel), true),
    };
    let flip = flip.map_err(str::to_owned)?;
    modqueue::save(&file, &queue).map_err(|e| format!("Not noted: the list of changes could not be written ({e}). Nothing was changed."))?;
    Ok(Some(match (flip, job) {
        (Flip::Queued, Job::FlipAdd { .. }) => (format!("{name} is added at the next start"), ToastKind::Later),
        (Flip::Queued, _) => (format!("{name} turns {} at the next start", if on { "on" } else { "off" }), ToastKind::Later),
        (Flip::TakenBack, _) => (format!("{name} stays as it is"), ToastKind::Info),
    }))
}

/// The Larp folder: `larp.exe` is in its `bin\`.
fn root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.to_path_buf())
}

static JOBS: OnceLock<Option<Sender<Job>>> = OnceLock::new();

/// Gives `jobs` to the file thread, starting it at the first. `done` is
/// called on that thread after each: the page as it is on the disk now, and
/// what to tell the player.
pub(super) fn send(jobs: impl IntoIterator<Item = Job>, done: fn(Arc<Listing>, Option<(String, ToastKind)>)) {
    let tx = JOBS.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("gg-mod-files".into())
            .spawn(move || {
                let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
                for job in rx {
                    let Some(root) = root() else {
                        done(Arc::new(Listing { read: true, ..Listing::default() }), None);
                        continue;
                    };
                    let said = match press(&root, &job) {
                        Ok(said) => said,
                        Err(why) => {
                            tracing::warn!(%why, "gg mod: a mod change was not noted");
                            Some((why, ToastKind::Warn))
                        }
                    };
                    done(Arc::new(scan(&root, local.as_deref())), said);
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = tx {
        for job in jobs {
            let _ = tx.send(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-gg-modpage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(root: &Path, rel: &str, bytes: &str) {
        let path = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn disk(file: &str, on: bool, pending: Option<bool>) -> DiskMod {
        DiskMod { file: file.into(), on, pending, name: None, trial: None, caution: None }
    }

    fn blank() -> RowView {
        RowView {
            label: String::new(),
            value: String::new(),
            control: Control::Info,
            dim: false,
            pending: false,
            live: true,
            star: false,
            warn: false,
            knob: 0.0,
            fill: 0.0,
            flash: 0.0,
            about: String::new(),
            notes: Vec::new(),
        }
    }

    const TRIAL: &str = "version=1\n\n[mod]\nrepo=maker/palm\nname=Palm Menu\nstage=trial\nclean=1\ncrashed-off=0\ncan=packed\nfile=Palm.asi\n";

    #[test]
    fn the_page_reads_the_folders_the_queue_the_trial_notes_and_the_extras() {
        let root = temp("scan");
        let local = root.join("local");
        put(&root, "mods/Palm.asi", "p");
        put(&root, "mods/Old.dll.off", "o");
        put(&root, "mods/readme.txt", "r");
        put(&root, "bin/mods/Bin.asi", "b");
        put(&local, "larp/mods/Far.dll", "f");
        put(&root, "extras/GG-Extras.asi", "g");
        put(&root, "extras/mods/nocrashcam.asi", "n");
        put(&root, "extras/mods/Old.dll", "already in mods, though off");
        put(&root, "extras/notes.txt", "t");
        put(&root, modqueue::TRIAL_FILE, TRIAL);
        put(&root, modqueue::FILE, "version=1\noff=Palm.asi\non=Bin.asi\nadd=mods/nocrashcam.asi\n");
        let l = scan(&root, Some(&local));
        assert!(l.read);
        assert_eq!(
            l.mods,
            vec![
                // Asked on, and on already: nothing waits.
                disk("Bin.asi", true, None),
                disk("Far.dll", true, None),
                disk("Old.dll", false, None),
                DiskMod {
                    file: "Palm.asi".into(),
                    on: true,
                    pending: Some(false),
                    name: Some("Palm Menu".into()),
                    trial: Some(1),
                    caution: Some(Caution::Packed),
                },
            ]
        );
        assert_eq!(
            l.extras,
            vec![
                Extra { rel: "GG-Extras.asi".into(), queued: false },
                Extra { rel: "mods/nocrashcam.asi".into(), queued: true },
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_empty_or_damaged_larp_folder_reads_as_an_empty_page() {
        let root = temp("scan-empty");
        assert_eq!(scan(&root, None), Listing { read: true, ..Listing::default() });
        put(&root, modqueue::FILE, "junk");
        put(&root, modqueue::TRIAL_FILE, "junk");
        put(&root, "mods/A.asi", "a");
        assert_eq!(scan(&root, None).mods, vec![disk("A.asi", true, None)]);
        assert_eq!(scan(&root.join("not-there"), None).mods, vec![]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_press_notes_the_change_and_a_second_takes_it_back_and_no_mod_file_moves() {
        let root = temp("press");
        put(&root, "mods/A.asi", "a");
        put(&root, "extras/E.asi", "e");
        let flip = Job::Flip { file: "A.asi".into(), on_now: true };
        assert_eq!(press(&root, &flip), Ok(Some(("A.asi turns off at the next start".into(), ToastKind::Later))));
        assert_eq!(scan(&root, None).mods, vec![disk("A.asi", true, Some(false))]);
        assert!(root.join("mods").join("A.asi").is_file(), "the file stays where the game loaded it from");
        let add = Job::FlipAdd { rel: "E.asi".into() };
        assert_eq!(press(&root, &add), Ok(Some(("E.asi is added at the next start".into(), ToastKind::Later))));
        assert!(scan(&root, None).extras[0].queued);
        assert!(!root.join("mods").join("E.asi").exists());
        assert_eq!(press(&root, &flip), Ok(Some(("A.asi stays as it is".into(), ToastKind::Info))));
        assert_eq!(press(&root, &add), Ok(Some(("E.asi stays as it is".into(), ToastKind::Info))));
        assert!(!modqueue::file(&root).exists(), "nothing waits: no file");
        assert_eq!(press(&root, &Job::Scan), Ok(None));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_press_that_cannot_be_written_says_so_and_leaves_the_queue_as_it_was() {
        let root = temp("press-fail");
        put(&root, "mods/A.asi", "a");
        put(&root, "mods/B.asi", "b");
        assert!(press(&root, &Job::Flip { file: "A.asi".into(), on_now: true }).is_ok());
        let before = std::fs::read(modqueue::file(&root)).unwrap();
        // A name that is no mod's.
        assert!(press(&root, &Job::Flip { file: "..\\x.asi".into(), on_now: true }).is_err());
        assert_eq!(std::fs::read(modqueue::file(&root)).unwrap(), before);
        // The Larp folder gone (a drive unplugged): nothing can be written.
        let gone = root.join("gone");
        let why = press(&gone, &Job::Flip { file: "B.asi".into(), on_now: true }).unwrap_err();
        assert!(why.starts_with("Not noted:"), "{why}");
        assert!(!gone.exists());
        // A folder in the queue's place: it cannot be read as a file, so nothing is done.
        let blocked = temp("press-blocked");
        std::fs::create_dir_all(modqueue::file(&blocked).join("x")).unwrap();
        assert!(press(&blocked, &Job::Flip { file: "B.asi".into(), on_now: true }).is_err());
        assert!(modqueue::file(&blocked).join("x").is_dir());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&blocked);
    }

    fn listing() -> Listing {
        Listing {
            mods: vec![disk("A.asi", true, None), disk("B.asi", false, Some(true))],
            extras: vec![Extra { rel: "mods/E.asi".into(), queued: false }, Extra { rel: "F.asi".into(), queued: true }],
            read: true,
        }
    }

    #[test]
    fn the_rows_are_the_mods_then_the_extras_each_under_a_heading() {
        assert_eq!(
            rows(&listing()),
            vec![Row::Installed, Row::Mod(0), Row::Mod(1), Row::Ready, Row::Extra(0), Row::Extra(1)]
        );
        assert!(rows(&Listing::default()).is_empty());
        let only_extras = Listing { mods: vec![], ..listing() };
        assert_eq!(rows(&only_extras), vec![Row::Ready, Row::Extra(0), Row::Extra(1)]);
    }

    #[test]
    fn a_press_asks_only_for_what_would_change() {
        let l = listing();
        let a = Some(Job::Flip { file: "A.asi".into(), on_now: true });
        let b = Some(Job::Flip { file: "B.asi".into(), on_now: false });
        // A is on and stays on: left (off) and confirm change it, right and reset do not.
        assert_eq!(job_for(Row::Mod(0), &l, true, false, false, false), a);
        assert_eq!(job_for(Row::Mod(0), &l, false, false, true, false), a);
        assert_eq!(job_for(Row::Mod(0), &l, false, true, false, false), None);
        assert_eq!(job_for(Row::Mod(0), &l, false, false, false, true), None);
        // B is off and will be on: left and reset take that back, right does nothing.
        assert_eq!(job_for(Row::Mod(1), &l, true, false, false, false), b);
        assert_eq!(job_for(Row::Mod(1), &l, false, false, false, true), b);
        assert_eq!(job_for(Row::Mod(1), &l, false, true, false, false), None);
        let e = Some(Job::FlipAdd { rel: "mods/E.asi".into() });
        let f = Some(Job::FlipAdd { rel: "F.asi".into() });
        assert_eq!(job_for(Row::Extra(0), &l, false, true, false, false), e);
        assert_eq!(job_for(Row::Extra(0), &l, true, false, false, false), None);
        assert_eq!(job_for(Row::Extra(1), &l, false, false, true, false), f);
        assert_eq!(job_for(Row::Extra(1), &l, false, false, false, true), f);
        assert_eq!(job_for(Row::Extra(1), &l, false, true, false, false), None);
        assert_eq!(job_for(Row::Installed, &l, false, false, true, false), None);
        assert_eq!(job_for(Row::Mod(9), &l, false, false, true, false), None);
    }

    #[test]
    fn every_row_says_when_its_change_is_made() {
        let mut l = listing();
        l.mods[0].name = Some("Alpha Menu".into());
        l.mods[0].trial = Some(1);
        l.mods[0].caution = Some(Caution::Crashed);
        let mut v = blank();
        view(Row::Mod(0), &l, &mut v);
        assert_eq!((v.label.as_str(), v.value.as_str()), ("A.asi", "On"));
        assert_eq!(v.control, Control::Switch);
        assert!(v.warn && !v.pending && !v.live);
        assert_eq!(v.knob, 1.0);
        assert!(v.about.starts_with("Alpha Menu. On. The game crashed with it on"), "{}", v.about);
        assert!(v.about.ends_with(HOW));
        assert_eq!(v.notes, vec!["On trial: 1 of 2 clean runs. A crash with it on turns it off.".to_owned()]);
        let mut v = blank();
        view(Row::Mod(1), &l, &mut v);
        assert_eq!(v.value, "On at the next start");
        assert!(v.pending && !v.warn && !v.live);
        assert_eq!(v.knob, 1.0, "the switch shows what it will be");
        assert!(v.about.starts_with("Off now, on at the next start."));
        let mut v = blank();
        view(Row::Extra(1), &l, &mut v);
        assert_eq!((v.label.as_str(), v.value.as_str(), v.pending), ("F.asi", "Queued", true));
        assert_eq!(v.control, Control::Button);
        assert!(v.about.ends_with(HOW));
        let mut v = blank();
        view(Row::Installed, &l, &mut v);
        assert_eq!((v.control.clone(), v.value.as_str()), (Control::Header, "1 on  ·  1 off"));
    }

    #[test]
    fn the_top_line_counts_what_waits_and_the_empty_page_says_where_mods_come_from() {
        assert_eq!(count_text(&listing()), "2 changes wait for the next start");
        let mut l = listing();
        l.extras[1].queued = false;
        assert_eq!(count_text(&l), "1 change waits for the next start");
        assert_eq!(count_text(&Listing::default()), "Changes apply at the next start");
        assert!(empty_text(&Listing::default()).starts_with("Looking"));
        assert!(empty_text(&Listing { read: true, ..Listing::default() }).starts_with("No mods"));
    }
}
