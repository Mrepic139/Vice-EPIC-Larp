//! The FSR pre-check: which FSR versions AMD's runtime offers on this PC's
//! card, asked before the game ever starts, so the Ready check and the
//! Graphics page's AMD FSR card can say it (the run report only says which
//! version answered, after a whole session).
//!
//! The launcher asks itself: `ViceLarp.exe --fsr-probe <fsr folder>`
//! ([`ARG`]) is handled at the very top of `main`, before the single-instance
//! guard and any window. That process ([`probe_main`], Windows only) makes a
//! Direct3D 12 device with Windows' own `d3d12.dll` on the card the launcher
//! shows (`crate::gpu::first_adapter`), loads AMD's loader from the folder,
//! asks it for the upscaler's and frame generation's versions on that device
//! (`ffxQuery` with `ffxQueryDescGetVersions`, as larp does), prints them as
//! plain lines ([`listing`]) and ends. The launcher runs it with no window,
//! ends it after [`LIMIT`] and reads its lines ([`parse`]): a crash, a hang or
//! garbage is "could not ask", and AMD's code never runs in the launcher's
//! own process.
//!
//! The answer is kept in `launcher.ini` ([`Cached`]) with what it was asked
//! for ([`Key`]: the FSR files' sums, the card and its driver), so it is asked
//! again only when one of them changes, or on "Check again". Nothing is asked
//! while the game runs: Play ends a probe going ([`Asker::stop`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::ready::Level;

/// The launcher's argument that makes it the probe.
pub const ARG: &str = "--fsr-probe";

/// The longest the probe is given: a device and a look-up, a second or two.
pub const LIMIT: Duration = Duration::from_secs(15);

/// The most versions of one effect taken: a runtime listing more is not
/// trusted.
const MAX_VERSIONS: usize = 32;

/// The longest version name and card name kept.
const NAME_MAX: usize = 40;
const CARD_MAX: usize = 128;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ----------------------------------------------------------------- lines ---

/// What AMD's runtime offers on the card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// The card that answered, as Windows names it.
    pub adapter: String,
    /// The upscaler's versions, newest first as the runtime lists them.
    pub upscaler: Vec<String>,
    /// Frame generation's versions, newest first.
    pub framegen: Vec<String>,
}

impl Offered {
    /// The newest upscaler is FSR 4 or later.
    pub fn fsr4(&self) -> bool {
        self.upscaler.first().and_then(|v| major(v)).is_some_and(|m| m >= 4)
    }
}

/// The pre-check's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Offered(Offered),
    /// It could not ask: why, in a few words.
    CouldNotAsk(String),
}

/// How the probe's process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Code(i32),
    /// It had not ended after [`LIMIT`] and was ended.
    TimedOut,
    /// No exit code: it could not be started or waited for.
    Lost,
}

/// A version's or card's name as a line and `launcher.ini` can hold it:
/// printable, without the separators the kept answer uses, at most `max`
/// characters.
fn clean(raw: &str, max: usize) -> String {
    raw.chars()
        .map(|c| if c.is_control() || c == ',' || c == ';' { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

/// The probe's lines for what it found (without the closing `done`, printed
/// once everything is released): `adapter`, then each `upscaler` and
/// `framegen` version as the runtime lists them, id and name.
pub fn listing(adapter: &str, upscaler: &[(u64, &str)], framegen: &[(u64, &str)]) -> String {
    let mut out = format!("adapter\t{}\n", clean(adapter, CARD_MAX));
    for (kind, list) in [("upscaler", upscaler), ("framegen", framegen)] {
        for (id, name) in list {
            out.push_str(&format!("{kind}\t{id:#x}\t{}\n", clean(name, NAME_MAX)));
        }
    }
    out
}

/// The probe's line when something failed: what, in a few words.
pub fn error_line(what: &str) -> String {
    format!("error\t{}\n", clean(what, 160))
}

fn parse_id(text: &str) -> Option<u64> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// What the probe's output `out` and its end say. Its own lines only count
/// up to `done`; a line of another kind (a runtime's own output) is passed
/// over, but one of its own that does not read right spoils the answer.
pub fn parse(out: &str, ended: Ended) -> Answer {
    let mut offered = Offered::default();
    let (mut adapter, mut done, mut garbled, mut error) = (None, false, false, None);
    for line in out.lines() {
        let mut parts = line.trim_end_matches('\r').split('\t');
        match parts.next() {
            Some("done") if parts.next().is_none() => {
                done = true;
                break;
            }
            Some("error") => {
                let what = clean(&parts.collect::<Vec<_>>().join(" "), 160);
                error.get_or_insert(if what.is_empty() { "the check failed".to_owned() } else { what });
            }
            Some("adapter") => match (parts.next().map(|n| clean(n, CARD_MAX)), parts.next()) {
                (Some(name), None) if !name.is_empty() => {
                    adapter.get_or_insert(name);
                }
                _ => garbled = true,
            },
            Some(kind @ ("upscaler" | "framegen")) => {
                let (id, name) = (parts.next().and_then(parse_id), parts.next().map(|n| clean(n, NAME_MAX)));
                let list = if kind == "upscaler" { &mut offered.upscaler } else { &mut offered.framegen };
                match (id, name, parts.next()) {
                    (Some(_), Some(name), None) if !name.is_empty() && list.len() < MAX_VERSIONS => list.push(name),
                    _ => garbled = true,
                }
            }
            _ => {}
        }
    }
    let could_not = |why: &str| Answer::CouldNotAsk(why.to_owned());
    if let Some(what) = error {
        return Answer::CouldNotAsk(what);
    }
    match ended {
        Ended::TimedOut => {
            return Answer::CouldNotAsk(format!("the check did not finish within {} s", LIMIT.as_secs()));
        }
        Ended::Lost => return could_not("the check could not be run"),
        // Windows' exception codes (an access violation is 0xC0000005).
        Ended::Code(code) if code as u32 >= 0xC000_0000 => {
            return Answer::CouldNotAsk(format!("the check crashed with code 0x{:08X}", code as u32));
        }
        Ended::Code(code) if code != 0 => return Answer::CouldNotAsk(format!("the check ended with code {code}")),
        Ended::Code(_) => {}
    }
    if !done {
        return could_not("the check stopped before it finished");
    }
    match adapter {
        Some(adapter) if !garbled => Answer::Offered(Offered { adapter, ..offered }),
        _ => could_not("the check's answer could not be read"),
    }
}

/// The folder `ViceLarp.exe --fsr-probe <folder>` names: `None` when the
/// launcher was not started as the probe, `Some(None)` when it was without a
/// folder.
pub fn probe_folder(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<Option<std::ffi::OsString>> {
    let mut args = args.into_iter().skip(1);
    (args.next()? == ARG).then(|| args.next())
}

// ------------------------------------------------------------- the words ---

/// `4` of `4.1.2`.
fn major(version: &str) -> Option<u32> {
    version.split('.').next()?.trim().parse().ok()
}

/// `3.1` of `3.1.6`.
fn series(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// What is known for the card, the files and the driver as they are now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// Nothing to say: not looked at yet, or not asked here (the preview).
    #[default]
    Nothing,
    /// AMD's FSR files are not in place: nothing to ask.
    NoFiles,
    /// The probe is asking.
    Asking,
    Known(Answer),
}

/// [`Shown`] for the files and card the last look found (`files`: none
/// before the first look, `Some(None)` no files), the answer kept in
/// `launcher.ini` and whether the probe is asking now. A kept answer for
/// other files, another card or another driver says nothing.
pub fn shown(files: Option<Option<&Key>>, kept: Option<&Cached>, asking: bool) -> Shown {
    if asking {
        return Shown::Asking;
    }
    match files {
        None => Shown::Nothing,
        Some(None) => Shown::NoFiles,
        Some(Some(key)) => match kept {
            Some(c) if c.key == *key => Shown::Known(c.answer.clone()),
            _ => Shown::Nothing,
        },
    }
}

/// The Ready check's line for what is known (`crate::ready::FSR_VERSIONS`),
/// on an RX 9000 (`rdna4`), with FSR picked or not: a note while it asks,
/// none while nothing is known or there is nothing to ask.
pub fn ready_line(shown: &Shown, rdna4: bool, picked: bool) -> Option<(Level, String)> {
    let answer = match shown {
        Shown::Known(answer) => answer,
        Shown::Asking => {
            return Some((Level::Note, "Asking AMD's runtime which FSR versions your card is offered…".into()));
        }
        Shown::Nothing | Shown::NoFiles => return None,
    };
    Some(match answer {
        Answer::Offered(o) => {
            let card = &o.adapter;
            let Some(up) = o.upscaler.first() else {
                return Some((
                    if picked { Level::Warn } else { Level::Note },
                    format!(
                        "AMD's FSR runtime offers no FSR upscaling on your {card}, so the game runs without \
                         FSR. Update the graphics driver, then press Check again."
                    ),
                ));
            };
            let said = match o.framegen.first() {
                Some(fg) => format!("FSR {up} upscaling and FSR frame generation {fg} are offered on your {card}"),
                None => format!("FSR {up} upscaling is offered on your {card}, FSR frame generation is not"),
            };
            if rdna4 && !o.fsr4() {
                (
                    Level::Note,
                    format!(
                        "{said}: this driver offers FSR {} only. FSR 4 needs a newer AMD Adrenalin driver; \
                         update it, then press Check again.",
                        series(up)
                    ),
                )
            } else {
                (Level::Ok, format!("{said}."))
            }
        }
        Answer::CouldNotAsk(why) => (
            Level::Note,
            format!(
                "Could not ask AMD's runtime which FSR versions your card is offered ({why}). The game \
                 asks it again when it starts; Check again tries now."
            ),
        ),
    })
}

/// A line under a version row of the Graphics page's AMD FSR card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Ok(String),
    Note(String),
    Quiet(String),
}

/// What the AMD FSR card says under its upscaler (`framegen` false) or
/// frame generation version row: what is offered here, on an RX 9000
/// (`rdna4`) or not. None while nothing is known.
pub fn card_row(shown: &Shown, framegen: bool, rdna4: bool) -> Option<Row> {
    Some(match shown {
        Shown::Nothing => return None,
        Shown::NoFiles => Row::Quiet("Offered here: known once AMD's FSR files are in place (Ready check)".into()),
        Shown::Asking => Row::Quiet("Offered here: asking AMD's runtime…".into()),
        Shown::Known(Answer::CouldNotAsk(why)) => Row::Quiet(format!("Offered here: not known ({why})")),
        Shown::Known(Answer::Offered(o)) => {
            let list = if framegen { &o.framegen } else { &o.upscaler };
            if list.is_empty() {
                Row::Note(if framegen {
                    "Offered here: no FSR frame generation on this card".into()
                } else {
                    "Offered here: no FSR upscaling on this card".into()
                })
            } else if !framegen && rdna4 && !o.fsr4() {
                Row::Note(format!(
                    "Offered here: {} only. FSR 4 needs a newer AMD Adrenalin driver.",
                    list.join(", ")
                ))
            } else {
                Row::Ok(format!("Offered here: {}", list.join(", ")))
            }
        }
    })
}

// ----------------------------------------------------------- kept answer ---

/// What an answer was asked for: the FSR files, the card and its driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The FidelityFX files' sums folded into one
    /// (`crate::ready::fsr_files_identity`, 64 hex digits).
    pub files: String,
    /// The card as the launcher names it.
    pub card: String,
    /// Its driver as Windows shows it, empty when not known.
    pub driver: String,
}

/// An answer and what it was asked for, as `launcher.ini` keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cached {
    pub key: Key,
    pub answer: Answer,
}

/// The kept answer's layout in `launcher.ini`: another is asked again.
const FORMAT: &str = "1";

/// The `launcher.ini` keys of the kept answer (its `[fsr]` section).
pub const INI_KEYS: [&str; 5] =
    ["fsr_probe_for", "fsr_probe_card", "fsr_probe_upscaler", "fsr_probe_framegen", "fsr_probe_failed"];

impl Cached {
    /// Its `launcher.ini` lines, `(key, value)`.
    pub fn ini_lines(&self) -> Vec<(&'static str, String)> {
        let k = &self.key;
        let mut out = vec![(INI_KEYS[0], format!("{FORMAT};{};{};{}", k.files, k.driver, k.card))];
        match &self.answer {
            Answer::Offered(o) => {
                out.push((INI_KEYS[1], o.adapter.clone()));
                out.push((INI_KEYS[2], o.upscaler.join(",")));
                out.push((INI_KEYS[3], o.framegen.join(",")));
            }
            Answer::CouldNotAsk(why) => out.push((INI_KEYS[4], why.clone())),
        }
        out
    }

    /// Read back from the values `value` gives for [`INI_KEYS`]: `None` for
    /// anything this build did not write or cannot trust (another layout, a
    /// broken line, an answer half there), which is then asked again.
    pub fn from_ini<'a>(value: impl Fn(&str) -> Option<&'a str>) -> Option<Cached> {
        let mut parts = value(INI_KEYS[0])?.splitn(4, ';');
        let (format, files, driver, card) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let card = clean(card, CARD_MAX);
        if format != FORMAT
            || files.len() != 64
            || !files.bytes().all(|b| b.is_ascii_hexdigit())
            || card.is_empty()
        {
            return None;
        }
        let key = Key { files: files.to_ascii_lowercase(), card, driver: clean(driver, NAME_MAX) };
        let list = |v: &str| -> Option<Vec<String>> {
            let names: Vec<String> =
                v.split(',').map(|n| clean(n, NAME_MAX)).filter(|n| !n.is_empty()).collect();
            (names.len() <= MAX_VERSIONS).then_some(names)
        };
        let answer = match (value(INI_KEYS[4]), value(INI_KEYS[1]), value(INI_KEYS[2]), value(INI_KEYS[3])) {
            (Some(why), None, None, None) if !clean(why, 160).is_empty() => Answer::CouldNotAsk(clean(why, 160)),
            (None, Some(adapter), Some(up), Some(fg)) if !clean(adapter, CARD_MAX).is_empty() => {
                Answer::Offered(Offered { adapter: clean(adapter, CARD_MAX), upscaler: list(up)?, framegen: list(fg)? })
            }
            _ => return None,
        };
        Some(Cached { key, answer })
    }
}

// ----------------------------------------------------------------- asker ---

/// What a look found.
#[derive(Debug)]
enum Outcome {
    /// AMD's FSR files are not all in place.
    NoFiles,
    /// The answer kept is for these files, this card and its driver.
    Kept(Key),
    Asked(Key, Answer),
    /// Play or the launcher's end stopped it: asked again later.
    Stopped(Key),
    /// Not asked here (the preview without a stand-in).
    NotHere(Key),
}

#[derive(Default)]
struct Shared {
    /// A look is going.
    busy: AtomicBool,
    /// Its probe is asking.
    asking: AtomicBool,
    /// Play or the launcher's end asked it to stop.
    stopped: AtomicBool,
    /// The probe's process while it runs, for [`Asker::stop`] to end.
    child: Mutex<Option<std::process::Child>>,
    done: Mutex<Option<Outcome>>,
}

/// The pre-check as the window keeps it: the look going on a thread of its
/// own, what the last one found, and whether another is wanted.
pub struct Asker {
    shared: Arc<Shared>,
    /// A look is wanted: at the start, after a ready check (files put in
    /// place by hand, a download), after a game that stopped one, on Check
    /// again.
    want: bool,
    /// Ask even when the answer kept is for these files (Check again).
    force: bool,
    /// What the last finished look found: none before the first,
    /// `Some(None)` no files in place.
    files: Option<Option<Key>>,
}

impl Default for Asker {
    fn default() -> Self {
        Self { shared: Arc::default(), want: true, force: false, files: None }
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Asker {
    /// The files may have changed (a ready check ran): looked at again.
    pub fn want(&mut self) {
        self.want = true;
    }

    /// "Check again": the runtime is asked even if the answer kept is for
    /// these files.
    pub fn again(&mut self) {
        self.want = true;
        self.force = true;
    }

    /// A look is going.
    pub fn busy(&self) -> bool {
        self.shared.busy.load(Ordering::Acquire)
    }

    /// A look is wanted and none is going: [`Asker::start`] would start one.
    pub fn wanted(&self) -> bool {
        self.want && !self.busy()
    }

    /// What is known now, with the answer `kept` in `launcher.ini`.
    pub fn shown(&self, kept: Option<&Cached>) -> Shown {
        shown(self.files.as_ref().map(Option::as_ref), kept, self.shared.asking.load(Ordering::Acquire))
    }

    /// Takes in a finished look: an answer to keep in `launcher.ini`, if it
    /// asked.
    pub fn take(&mut self) -> Option<Cached> {
        let outcome = lock(&self.shared.done).take()?;
        match outcome {
            Outcome::NoFiles => self.files = Some(None),
            Outcome::Kept(key) | Outcome::NotHere(key) => self.files = Some(Some(key)),
            Outcome::Asked(key, answer) => {
                self.files = Some(Some(key.clone()));
                return Some(Cached { key, answer });
            }
            Outcome::Stopped(key) => {
                self.files = Some(Some(key));
                // Asked again once the game has ended.
                self.want = true;
            }
        }
        None
    }

    /// Starts a look on a thread of its own when one is wanted and none is
    /// going: the sums of the FSR files in `dir`, then, unless `kept` is the
    /// answer for them, this card and its driver, the probe. The caller sees
    /// that nothing else has the card or the files (no game, no download).
    pub fn start(&mut self, dir: PathBuf, card: &crate::gpu::Card, kept: Option<Cached>, wake: crate::run::Wake) {
        if !self.wanted() {
            return;
        }
        self.want = false;
        let force = std::mem::take(&mut self.force);
        let shared = Arc::clone(&self.shared);
        shared.stopped.store(false, Ordering::Release);
        shared.busy.store(true, Ordering::Release);
        let (name, driver) = (card.name.clone(), card.driver_text().unwrap_or_default());
        let spawned = std::thread::Builder::new().name("fsr-probe".into()).spawn(move || {
            let outcome = look(&dir, name, driver, kept, force, &shared, &wake);
            *lock(&shared.done) = Some(outcome);
            shared.asking.store(false, Ordering::Release);
            shared.busy.store(false, Ordering::Release);
            wake();
        });
        if spawned.is_err() {
            self.shared.busy.store(false, Ordering::Release);
        }
    }

    /// Stops a probe going (Play, the launcher's end): its process is ended
    /// and its look ends without an answer, asked again once the game is
    /// over. Cheap: called on every frame while the game runs.
    pub fn stop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        if let Some(mut child) = lock(&self.shared.child).take() {
            let _ = child.kill();
        }
    }
}

fn look(
    dir: &Path,
    card: String,
    driver: String,
    kept: Option<Cached>,
    force: bool,
    shared: &Shared,
    wake: &crate::run::Wake,
) -> Outcome {
    let Some(files) = crate::ready::fsr_files_identity(dir) else {
        return Outcome::NoFiles;
    };
    let key = Key { files, card, driver };
    // The preview's stand-in answers every time it is asked for.
    #[cfg(not(windows))]
    let force = force || std::env::var_os("LARPCITY_PREVIEW_FSRPROBE").is_some();
    if !force && kept.is_some_and(|k| k.key == key) {
        return Outcome::Kept(key);
    }
    if shared.stopped.load(Ordering::Acquire) {
        return Outcome::Stopped(key);
    }
    shared.asking.store(true, Ordering::Release);
    wake();
    match ask(dir, &key.card, shared) {
        Some(answer) => Outcome::Asked(key, answer),
        None if shared.stopped.load(Ordering::Acquire) => Outcome::Stopped(key),
        None => Outcome::NotHere(key),
    }
}

/// Runs the probe on the files in `dir`: `None` when it was stopped.
#[cfg(windows)]
fn ask(dir: &Path, _card: &str, shared: &Shared) -> Option<Answer> {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return Some(Answer::CouldNotAsk(format!("the launcher's own file is not known ({e})"))),
    };
    let mut cmd = crate::run::quiet(&exe);
    cmd.arg(ARG).arg(dir);
    let done = crate::prep::capture_within(cmd, LIMIT, &shared.child);
    if shared.stopped.load(Ordering::Acquire) {
        return None;
    }
    let ended = match (done.timed_out, done.code) {
        (true, _) => Ended::TimedOut,
        (false, Some(code)) => Ended::Code(code),
        (false, None) => Ended::Lost,
    };
    Some(parse(&done.out, ended))
}

/// The preview's stand-in (`LARPCITY_PREVIEW_FSRPROBE`): `rdna4-new`,
/// `only-3.1`, `failed` or `asking` (it never answers), read through the
/// same lines a probe prints. None without one: nothing is asked.
#[cfg(not(windows))]
fn ask(_dir: &Path, card: &str, _shared: &Shared) -> Option<Answer> {
    let out = match std::env::var("LARPCITY_PREVIEW_FSRPROBE").ok()?.as_str() {
        "rdna4-new" => listing(card, &[(0x40, "4.1.2"), (0x31, "3.1.6")], &[(0x40, "4.0.2"), (0x31, "3.1.6")]),
        "only-3.1" => listing(card, &[(0x31, "3.1.6")], &[(0x31, "3.1.6")]),
        "failed" => return Some(parse(&format!("adapter\t{card}\n"), Ended::TimedOut)),
        "asking" => loop {
            std::thread::sleep(Duration::from_secs(3600));
        },
        _ => return None,
    };
    Some(parse(&(out + "done\n"), Ended::Code(0)))
}

// ------------------------------------------------------------- the probe ---

/// The probe's process (`ViceLarp.exe --fsr-probe <folder>`): asks AMD's
/// runtime in `folder`, prints what it offers ([`listing`], then `done`) or
/// what failed ([`error_line`]), and returns the exit code. No window, no
/// message box, nothing waits on input.
#[cfg(windows)]
pub fn probe_main(folder: Option<&std::ffi::OsStr>) -> i32 {
    use std::io::Write as _;
    use windows::Win32::System::Diagnostics::Debug::{
        EXCEPTION_EXECUTE_HANDLER, EXCEPTION_POINTERS, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
        SEM_NOOPENFILEERRORBOX, SetErrorMode, SetUnhandledExceptionFilter,
    };
    /// A crash ends the process there and then, with the crash's code.
    unsafe extern "system" fn end_here(_: *const EXCEPTION_POINTERS) -> i32 {
        EXCEPTION_EXECUTE_HANDLER
    }
    // A crash or a missing DLL ends the process with its code, never with a
    // box of Windows' own waiting for a click, nor with a crash report or a
    // debugger being started first: the launcher reads the code.
    // SAFETY: a switch of this process's error mode, no pointers; the filter
    // reads nothing.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        SetUnhandledExceptionFilter(Some(end_here));
    }
    let (text, code) = match folder {
        None => (error_line("no FSR folder named"), 2),
        Some(folder) => match probe::run(Path::new(folder)) {
            Ok(listing) => (listing + "done\n", 0),
            Err(what) => (error_line(&what), 2),
        },
    };
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
    code
}

/// The probe's work, on Windows. The layouts and numbers are AMD's public
/// FidelityFX API (`ffx_api.h`, `ffx_upscale.h`, `ffx_framegeneration.h`),
/// copied from larp's own use of it: `crates/larp-gpu/src/ffx.rs` (`Header`,
/// `GetVersions`, `QUERY_GET_VERSIONS`, `versions()`) and the create
/// descriptions `crates/larp-gpu/src/fsr.rs` and `fsrfg.rs` ask about
/// (`ffx::CREATE_UPSCALE`, `ffx::CREATE_FRAMEGENERATION`). The launcher does
/// not depend on `larp-gpu`.
#[cfg(windows)]
mod probe {
    use std::ffi::c_void;
    use std::path::Path;

    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_12_0};
    use windows::Win32::Graphics::Direct3D12::ID3D12Device;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    };
    use windows::core::{GUID, HRESULT, HSTRING, Interface, s};

    /// `ffxReturnCode_t`: done.
    const OK: u32 = 0;
    /// `FFX_API_QUERY_DESC_TYPE_GET_VERSIONS`.
    const QUERY_GET_VERSIONS: u64 = 4;
    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE`.
    const CREATE_UPSCALE: u64 = 0x0001_0000;
    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATION`.
    const CREATE_FRAMEGENERATION: u64 = 0x0002_0001;

    /// `ffxApiHeader`.
    #[repr(C)]
    struct Header {
        kind: u64,
        next: *mut Header,
    }

    /// `ffxQueryDescGetVersions`.
    #[repr(C)]
    struct GetVersions {
        header: Header,
        create_desc_type: u64,
        device: *mut c_void,
        count: *mut u64,
        ids: *mut u64,
        names: *mut *const u8,
    }

    /// `ffxQuery(ffxContext*, ffxQueryDescHeader*)`.
    type Query = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;
    /// `D3D12CreateDevice`, taken from Windows' own `d3d12.dll` when it is
    /// needed: the launcher's window never loads Direct3D 12.
    type CreateDevice =
        unsafe extern "system" fn(*mut c_void, D3D_FEATURE_LEVEL, *const GUID, *mut *mut c_void) -> HRESULT;

    /// The effect libraries AMD's loader asks for by name alone (as
    /// `crates/larp-gpu/src/ffx.rs`'s `EFFECTS`).
    const EFFECTS: [&str; 2] = ["amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"];
    const LOADER: &str = "amd_fidelityfx_loader_dx12.dll";

    /// A library loaded here, let go when it is dropped.
    struct Module(HMODULE);

    impl Drop for Module {
        fn drop(&mut self) {
            // SAFETY: a module this process loaded, let go once.
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }

    fn load(path: &Path, flags: windows::Win32::System::LibraryLoader::LOAD_LIBRARY_FLAGS) -> Result<Module, String> {
        // SAFETY: a terminated path; the module is let go by `Module`.
        unsafe { LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, flags) }
            .map(Module)
            .map_err(|e| format!("0x{:08X}", e.code().0 as u32))
    }

    /// Asks the runtime in `folder` what it offers on the launcher's card:
    /// its lines, once the runtime and the device are let go.
    pub fn run(folder: &Path) -> Result<String, String> {
        let (adapter, card) = crate::gpu::first_adapter().ok_or("no graphics card found")?;
        let loader_path = folder.join(LOADER);
        if !loader_path.is_file() {
            return Err(format!("no {LOADER} in the FSR folder"));
        }
        // Windows' own d3d12.dll, never one beside the launcher. It stays
        // loaded: the driver it brought in may still have threads ending.
        // SAFETY: a system library by name.
        let d3d12 = unsafe { LoadLibraryExW(&HSTRING::from("d3d12.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|e| format!("Windows' d3d12.dll could not be loaded (0x{:08X})", e.code().0 as u32))?;
        // SAFETY: a loaded module and a terminated name.
        let create = unsafe { GetProcAddress(d3d12, s!("D3D12CreateDevice")) }.ok_or("d3d12.dll has no D3D12CreateDevice")?;
        // SAFETY: D3D12CreateDevice is of this signature (d3d12.h).
        let create: CreateDevice = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateDevice>(create) };
        let mut last = HRESULT(0);
        let mut device = None;
        for level in [D3D_FEATURE_LEVEL_12_0, D3D_FEATURE_LEVEL_11_0] {
            let mut raw: *mut c_void = std::ptr::null_mut();
            // SAFETY: a live adapter, the device's IID and a slot for it.
            last = unsafe { create(adapter.as_raw(), level, &ID3D12Device::IID, &mut raw) };
            if last.is_ok() && !raw.is_null() {
                // SAFETY: the device just made, owned from here on.
                device = Some(unsafe { ID3D12Device::from_raw(raw) });
                break;
            }
        }
        let device = device.ok_or_else(|| format!("no Direct3D 12 device on {} (0x{:08X})", card.name, last.0 as u32))?;
        // The effects first, from the loader's folder: the loader asks for
        // them by name alone, which would be looked for beside the launcher.
        let effects: Vec<Module> = EFFECTS
            .iter()
            .map(|name| folder.join(name))
            .filter(|path| path.is_file())
            .filter_map(|path| load(&path, LOAD_WITH_ALTERED_SEARCH_PATH).ok())
            .collect();
        let loader =
            load(&loader_path, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|e| format!("AMD's loader could not be loaded ({e})"))?;
        // SAFETY: a loaded module and a terminated name.
        let query = unsafe { GetProcAddress(loader.0, s!("ffxQuery")) }.ok_or("AMD's loader has no ffxQuery")?;
        // SAFETY: ffxQuery is of this signature (`ffx_api.h`).
        let query: Query = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(query) };
        let upscaler = versions(query, device.as_raw(), CREATE_UPSCALE)?;
        let framegen = versions(query, device.as_raw(), CREATE_FRAMEGENERATION)?;
        let lines = super::listing(&card.name, &as_refs(&upscaler), &as_refs(&framegen));
        // AMD's runtime first, then the effects, then the device.
        drop(loader);
        drop(effects);
        drop(device);
        Ok(lines)
    }

    fn as_refs(list: &[(u64, String)]) -> Vec<(u64, &str)> {
        list.iter().map(|(id, name)| (*id, name.as_str())).collect()
    }

    /// The versions the runtime offers for an effect (`kind`) on `device`,
    /// newest first: the count, then the lists (as larp's `ffx::versions`).
    /// A runtime that does not answer offers none, as larp takes it.
    fn versions(query: Query, device: *mut c_void, kind: u64) -> Result<Vec<(u64, String)>, String> {
        let mut count = 0u64;
        let mut q = GetVersions {
            header: Header { kind: QUERY_GET_VERSIONS, next: std::ptr::null_mut() },
            create_desc_type: kind,
            device,
            count: &mut count,
            ids: std::ptr::null_mut(),
            names: std::ptr::null_mut(),
        };
        // SAFETY: the runtime's query with no context; it writes the count.
        if unsafe { query(std::ptr::null_mut(), &mut q.header) } != OK || count == 0 {
            return Ok(Vec::new());
        }
        if count > super::MAX_VERSIONS as u64 {
            return Err(format!("AMD's runtime listed {count} versions"));
        }
        let room = count as usize;
        let mut ids = vec![0u64; room];
        let mut names = vec![std::ptr::null::<u8>(); room];
        q.ids = ids.as_mut_ptr();
        q.names = names.as_mut_ptr();
        // SAFETY: arrays of `count` entries, as the first call said; the
        // count is their room, and the runtime writes how many it filled.
        if unsafe { query(std::ptr::null_mut(), &mut q.header) } != OK {
            return Ok(Vec::new());
        }
        let filled = (count as usize).min(room);
        Ok(ids
            .iter()
            .zip(&names)
            .take(filled)
            .map(|(&id, &name)| {
                let text = if name.is_null() {
                    String::from("?")
                } else {
                    // SAFETY: a terminated string the loaded runtime keeps;
                    // copied before it is let go.
                    unsafe { std::ffi::CStr::from_ptr(name.cast()) }.to_string_lossy().into_owned()
                };
                (id, text)
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(adapter: &str, up: &[&str], fg: &[&str]) -> Offered {
        Offered {
            adapter: adapter.into(),
            upscaler: up.iter().map(|v| v.to_string()).collect(),
            framegen: fg.iter().map(|v| v.to_string()).collect(),
        }
    }

    const CARD: &str = "AMD Radeon RX 9070 XT";

    fn normal() -> String {
        listing(CARD, &[(0x40, "4.1.2"), (0x31, "3.1.6")], &[(0x40, "4.0.2"), (0x31, "3.1.6")]) + "done\n"
    }

    #[test]
    fn a_normal_answer_reads_back_newest_first() {
        let out = normal();
        assert!(out.starts_with("adapter\tAMD Radeon RX 9070 XT\nupscaler\t0x40\t4.1.2\n"), "{out}");
        assert_eq!(
            parse(&out, Ended::Code(0)),
            Answer::Offered(offered(CARD, &["4.1.2", "3.1.6"], &["4.0.2", "3.1.6"]))
        );
        // Windows' line ends, and lines of another kind (a runtime's own) passed over.
        let crlf = format!("fixme: something\r\n{}", out.replace('\n', "\r\n"));
        assert_eq!(parse(&crlf, Ended::Code(0)), parse(&out, Ended::Code(0)));
        // Decimal ids read too; what follows `done` is not the answer's.
        let late = "adapter\tX\nupscaler\t49\t3.1.6\ndone\nupscaler\tbad\nerror\tlate\n";
        assert_eq!(parse(late, Ended::Code(0)), Answer::Offered(offered("X", &["3.1.6"], &[])));
    }

    #[test]
    fn only_fsr_3_1_and_empty_lists_are_answers() {
        let out = listing(CARD, &[(0x31, "3.1.6")], &[(0x31, "3.1.6")]) + "done\n";
        let Answer::Offered(o) = parse(&out, Ended::Code(0)) else { panic!("{out}") };
        assert_eq!(o, offered(CARD, &["3.1.6"], &["3.1.6"]));
        assert!(!o.fsr4());
        assert!(offered(CARD, &["4.1.2"], &[]).fsr4());
        assert!(offered(CARD, &["10.0"], &[]).fsr4());
        assert!(!offered(CARD, &[], &[]).fsr4());
        let none = listing(CARD, &[], &[]) + "done\n";
        assert_eq!(parse(&none, Ended::Code(0)), Answer::Offered(offered(CARD, &[], &[])));
    }

    #[test]
    fn an_error_line_says_what_failed_whatever_the_code() {
        let out = format!("adapter\t{CARD}\n{}", error_line("no Direct3D 12 device on X (0x887A0004)"));
        let want = Answer::CouldNotAsk("no Direct3D 12 device on X (0x887A0004)".into());
        assert_eq!(parse(&out, Ended::Code(2)), want);
        assert_eq!(parse(&out, Ended::Code(0)), want);
        assert_eq!(parse("error\n", Ended::Code(2)), Answer::CouldNotAsk("the check failed".into()));
        // The first error is the one said.
        assert_eq!(parse("error\ta\nerror\tb\n", Ended::Code(2)), Answer::CouldNotAsk("a".into()));
    }

    #[test]
    fn garbage_a_cut_answer_a_crash_and_a_kill_are_could_not_ask() {
        let could_not = |a: Answer| matches!(a, Answer::CouldNotAsk(_));
        // Garbage, with or without `done`.
        assert!(could_not(parse("\u{0}\u{1}xyz\n", Ended::Code(0))));
        assert!(could_not(parse("hello\ndone\n", Ended::Code(0))));
        assert!(could_not(parse("adapter\tX\nupscaler\tnot-a-number\t4.1.2\ndone\n", Ended::Code(0))));
        assert!(could_not(parse("adapter\tX\nupscaler\t0x40\t\ndone\n", Ended::Code(0))));
        assert!(could_not(parse("adapter\tX\nframegen\t0x40\t4.0\textra\ndone\n", Ended::Code(0))));
        assert!(could_not(parse("adapter\t\ndone\n", Ended::Code(0))));
        assert!(could_not(parse("", Ended::Code(0))));
        // Cut short: everything but `done`.
        let cut = normal().replace("done\n", "");
        assert_eq!(parse(&cut, Ended::Code(0)), Answer::CouldNotAsk("the check stopped before it finished".into()));
        assert_eq!(parse(&normal()[..20], Ended::Code(0)), Answer::CouldNotAsk("the check stopped before it finished".into()));
        // A crash (an access violation), another code, a kill after the limit, no code at all.
        assert_eq!(
            parse(&cut, Ended::Code(0xC000_0005_u32 as i32)),
            Answer::CouldNotAsk("the check crashed with code 0xC0000005".into())
        );
        assert_eq!(parse(&normal(), Ended::Code(101)), Answer::CouldNotAsk("the check ended with code 101".into()));
        assert_eq!(parse(&cut, Ended::TimedOut), Answer::CouldNotAsk("the check did not finish within 15 s".into()));
        assert_eq!(parse(&normal(), Ended::TimedOut), Answer::CouldNotAsk("the check did not finish within 15 s".into()));
        assert_eq!(parse("", Ended::Lost), Answer::CouldNotAsk("the check could not be run".into()));
        // More versions than any runtime lists.
        let many: String = (0..40).map(|i| format!("upscaler\t{i}\t3.1.{i}\n")).collect();
        assert!(could_not(parse(&format!("adapter\tX\n{many}done\n"), Ended::Code(0))));
    }

    #[test]
    fn names_are_cleaned_for_a_line_and_the_ini() {
        let out = listing("Card;\tone,\r\ntwo", &[(1, "4.1.2;x,y\n")], &[]) + "done\n";
        assert_eq!(parse(&out, Ended::Code(0)), Answer::Offered(offered("Card one two", &["4.1.2 x y"], &[])));
        let long = "9".repeat(100);
        let out = listing(CARD, &[(1, long.as_str())], &[]) + "done\n";
        let Answer::Offered(o) = parse(&out, Ended::Code(0)) else { panic!() };
        assert_eq!(o.upscaler[0].len(), NAME_MAX);
    }

    #[test]
    fn the_probe_is_the_first_argument_only() {
        let args = |a: &[&str]| a.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(probe_folder(args(&["ViceLarp.exe", ARG, r"C:\Larp\bin\fsr"])), Some(Some(r"C:\Larp\bin\fsr".into())));
        assert_eq!(probe_folder(args(&["ViceLarp.exe", ARG])), Some(None));
        assert_eq!(probe_folder(args(&["ViceLarp.exe"])), None);
        assert_eq!(probe_folder(args(&["ViceLarp.exe", "--updated", ARG])), None);
    }

    fn key() -> Key {
        Key { files: "ab".repeat(32), card: CARD.into(), driver: "32.0.21001.9024".into() }
    }

    fn kept(answer: Answer) -> Cached {
        Cached { key: key(), answer }
    }

    fn from_lines(lines: &[(&'static str, String)]) -> Option<Cached> {
        Cached::from_ini(|k| lines.iter().rev().find(|(key, _)| *key == k).map(|(_, v)| v.as_str()))
    }

    #[test]
    fn a_kept_answer_round_trips_and_a_broken_one_is_asked_again() {
        for c in [
            kept(Answer::Offered(offered(CARD, &["4.1.2", "3.1.6"], &["4.0.2"]))),
            kept(Answer::Offered(offered(CARD, &[], &[]))),
            kept(Answer::CouldNotAsk("the check crashed with code 0xC0000005".into())),
            Cached { key: Key { driver: String::new(), card: "Card; with; semicolons".into(), ..key() }, answer: Answer::CouldNotAsk("x".into()) },
        ] {
            let lines = c.ini_lines();
            let mut want = c.clone();
            want.key.card = clean(&want.key.card, CARD_MAX);
            assert_eq!(from_lines(&lines), Some(want), "{lines:?}");
        }
        let good = kept(Answer::Offered(offered(CARD, &["4.1.2"], &["4.0.2"]))).ini_lines();
        let with = |k: &'static str, v: &str| {
            let mut l = good.clone();
            l.retain(|(key, _)| *key != k);
            l.push((k, v.to_owned()));
            l
        };
        let without = |k: &str| good.iter().filter(|(key, _)| *key != k).cloned().collect::<Vec<_>>();
        // Another layout, sums that are not sums, no card: asked again.
        assert_eq!(from_lines(&with("fsr_probe_for", &format!("2;{};;{CARD}", "ab".repeat(32)))), None);
        assert_eq!(from_lines(&with("fsr_probe_for", &format!("1;{};;{CARD}", "zz".repeat(32)))), None);
        assert_eq!(from_lines(&with("fsr_probe_for", &format!("1;{};;", "ab".repeat(32)))), None);
        assert_eq!(from_lines(&with("fsr_probe_for", "1;abc")), None);
        assert_eq!(from_lines(&with("fsr_probe_for", "")), None);
        // Half an answer, or both kinds at once.
        assert_eq!(from_lines(&without("fsr_probe_framegen")), None);
        assert_eq!(from_lines(&without("fsr_probe_card")), None);
        assert_eq!(from_lines(&without("fsr_probe_for")), None);
        assert_eq!(from_lines(&with("fsr_probe_failed", "x")), None);
        assert_eq!(from_lines(&[]), None);
    }

    #[test]
    fn what_shows_follows_the_files_card_and_driver() {
        let k = key();
        let answer = Answer::Offered(offered(CARD, &["4.1.2"], &["4.0.2"]));
        let c = kept(answer.clone());
        assert_eq!(shown(None, Some(&c), false), Shown::Nothing, "not looked yet");
        assert_eq!(shown(Some(None), Some(&c), false), Shown::NoFiles);
        assert_eq!(shown(Some(Some(&k)), Some(&c), false), Shown::Known(answer));
        assert_eq!(shown(Some(Some(&k)), Some(&c), true), Shown::Asking);
        assert_eq!(shown(Some(Some(&k)), None, false), Shown::Nothing);
        // Other files, another driver or another card: the kept answer is not theirs.
        for other in [
            Key { files: "cd".repeat(32), ..key() },
            Key { driver: "32.0.21001.9999".into(), ..key() },
            Key { card: "AMD Radeon RX 7900 XTX".into(), ..key() },
        ] {
            assert_eq!(shown(Some(Some(&other)), Some(&c), false), Shown::Nothing, "{other:?}");
        }
    }

    #[test]
    fn the_ready_line_names_the_versions_and_the_card() {
        let known = |up: &[&str], fg: &[&str]| Shown::Known(Answer::Offered(offered(CARD, up, fg)));
        assert_eq!(
            ready_line(&known(&["4.1.2", "3.1.6"], &["4.0.2", "3.1.6"]), true, true),
            Some((
                Level::Ok,
                "FSR 4.1.2 upscaling and FSR frame generation 4.0.2 are offered on your AMD Radeon RX 9070 XT."
                    .into()
            ))
        );
        // An RX 9000 offered FSR 3.1 only: a note about the driver.
        let (level, text) = ready_line(&known(&["3.1.6"], &["3.1.6"]), true, true).unwrap();
        assert_eq!(level, Level::Note);
        assert!(text.contains("this driver offers FSR 3.1 only") && text.contains("newer AMD Adrenalin driver"), "{text}");
        // On an older card 3.1 is all there is: nothing to fix.
        assert_eq!(ready_line(&known(&["3.1.6"], &["3.1.6"]), false, true).unwrap().0, Level::Ok);
        let (level, text) = ready_line(&known(&["4.1.2"], &[]), true, true).unwrap();
        assert_eq!(level, Level::Ok);
        assert!(text.contains("frame generation is not"), "{text}");
        // No upscaler offered: the game runs without FSR, a warning where it is picked.
        assert_eq!(ready_line(&known(&[], &[]), true, true).unwrap().0, Level::Warn);
        assert_eq!(ready_line(&known(&[], &[]), true, false).unwrap().0, Level::Note);
        // Could not ask: a quiet note with the reason, never a blocker.
        let (level, text) = ready_line(&Shown::Known(Answer::CouldNotAsk("the check crashed with code 0xC0000005".into())), true, true).unwrap();
        assert_eq!(level, Level::Note);
        assert!(text.contains("(the check crashed with code 0xC0000005)"), "{text}");
        // While it asks, a note says so (Check again pressed, or new files).
        assert!(matches!(ready_line(&Shown::Asking, true, true), Some((Level::Note, t)) if t.starts_with("Asking")));
        for quiet in [Shown::Nothing, Shown::NoFiles] {
            assert_eq!(ready_line(&quiet, true, true), None);
        }
    }

    #[test]
    fn the_card_rows_say_what_is_offered_here() {
        let known = |up: &[&str], fg: &[&str]| Shown::Known(Answer::Offered(offered(CARD, up, fg)));
        let new = known(&["4.1.2", "3.1.6"], &["4.0.2", "3.1.6"]);
        assert_eq!(card_row(&new, false, true), Some(Row::Ok("Offered here: 4.1.2, 3.1.6".into())));
        assert_eq!(card_row(&new, true, true), Some(Row::Ok("Offered here: 4.0.2, 3.1.6".into())));
        let old = known(&["3.1.6"], &["3.1.6"]);
        assert!(matches!(card_row(&old, false, true), Some(Row::Note(t)) if t.contains("3.1.6 only")));
        assert_eq!(card_row(&old, true, true), Some(Row::Ok("Offered here: 3.1.6".into())));
        assert_eq!(card_row(&old, false, false), Some(Row::Ok("Offered here: 3.1.6".into())));
        assert!(matches!(card_row(&known(&[], &[]), false, true), Some(Row::Note(_))));
        assert!(matches!(card_row(&Shown::Asking, false, true), Some(Row::Quiet(_))));
        assert!(matches!(card_row(&Shown::NoFiles, true, true), Some(Row::Quiet(t)) if t.contains("Ready check")));
        assert!(matches!(
            card_row(&Shown::Known(Answer::CouldNotAsk("why".into())), false, true),
            Some(Row::Quiet(t)) if t.ends_with("(why)")
        ));
        assert_eq!(card_row(&Shown::Nothing, false, true), None);
    }

    #[test]
    fn a_look_finds_no_files_or_keeps_the_answer_for_them() {
        let dir = std::env::temp_dir().join(format!("larp-fsrprobe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let card = crate::gpu::Card { name: CARD.into(), vendor: crate::gpu::AMD, device: 0x7550, vram_mb: 16_304, driver: Some(0x0020_0000_5209_2340) };
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        let wake: crate::run::Wake = Arc::new(move || {
            let _ = lock(&tx).send(());
        });
        let finish = |asker: &mut Asker| {
            while asker.busy() {
                let _ = rx.recv_timeout(Duration::from_secs(5));
            }
            asker.take()
        };
        let mut asker = Asker::default();
        assert!(asker.wanted(), "a look at the start");
        asker.start(dir.clone(), &card, None, wake.clone());
        assert_eq!(finish(&mut asker), None);
        assert_eq!(asker.shown(None), Shown::NoFiles);
        assert!(!asker.wanted());
        // The files put in place: their identity with this card and driver.
        for name in crate::ready::FSR_FILES {
            std::fs::write(dir.join(name), name).unwrap();
        }
        let files = crate::ready::fsr_files_identity(&dir).unwrap();
        let answer = Answer::Offered(offered(CARD, &["4.1.2"], &["4.0.2"]));
        let c = Cached { key: Key { files, card: CARD.into(), driver: "32.0.21001.9024".into() }, answer: answer.clone() };
        asker.want();
        asker.start(dir.clone(), &card, Some(c.clone()), wake.clone());
        assert_eq!(finish(&mut asker), None, "the kept answer is for these files: not asked");
        if std::env::var_os("LARPCITY_PREVIEW_FSRPROBE").is_none() {
            assert_eq!(asker.shown(Some(&c)), Shown::Known(answer));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
