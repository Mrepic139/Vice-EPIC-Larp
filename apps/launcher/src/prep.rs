//! The Shaders card's work, off the window's thread: what `larp prep
//! --identity` says this PC's cache is for, against the stamp a finished prep
//! left in the cache; a run of `larp prep`, its progress lines read as they
//! come; and the search for older caches (`crate::cachefind`).
//!
//! Nothing here starts by itself: the card asks for each when the player
//! presses one of its buttons, has Play prepare first, or is away from a PC
//! whose driver or larp is new (`crate::idleprep`).

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::autopilot::UNSUPPORTED_GPU;
use crate::cachefind::{self, Findings, Ours, Places};
use crate::config::{Layout, Settings};
use crate::run::Wake;

/// `larp_core`'s prep words, the one definition both sides share.
#[allow(dead_code)]
#[path = "../../../crates/larp-core/src/prep.rs"]
pub mod protocol;

use protocol::{Found, Identity, Line, Need, Stage, Stamp};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The longest `larp prep --identity` is waited for. It makes the host's
/// device and reads larp.exe, a second or two; a driver that hangs making
/// the device must not hold Play.
pub const CHECK_LIMIT: Duration = Duration::from_secs(20);

/// How long a cancelled run is given to stop by itself before it is ended:
/// it waits up to 30 s for the pipelines being made and 10 s for the blobs'
/// writer, then says so and stops.
pub const CANCEL_LIMIT: Duration = Duration::from_secs(60);

/// How long a run Play stops is given to stop by itself before it is ended
/// (a run started while the player was away: he waits for nothing he did
/// not ask for).
pub const PLAY_STOP_LIMIT: Duration = Duration::from_secs(3);

/// How long a run ended outright is given to be gone before the card stops
/// waiting for it (a process stuck in the driver may outlive its end).
const KILL_LIMIT: Duration = Duration::from_secs(10);

/// What the cache needs, as last worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// Not asked yet (no game folder, or larp.exe missing).
    Unknown,
    Checking,
    /// What this PC's larp makes, what that means for the cache, and the
    /// stamp found in it (none: missing or unreadable).
    Known { identity: Identity, need: Need, stamp: Option<Box<Stamp>> },
    /// `larp prep --identity` did not say (no D3D12 device, an old larp.exe,
    /// no answer in [`CHECK_LIMIT`]).
    Failed(String),
}

/// Why a prep before the game's first run leaves the cache unprepared: it
/// has no list of pipelines to make yet. Not a failure: once the game has
/// run, Play may prepare again by itself.
pub const BEFORE_FIRST_RUN: &str = "translations done; the pipelines come after the first start";

/// How a run of `larp prep` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done { summary: Vec<(String, String)>, left: Vec<String> },
    Cancelled,
    Failed(String),
}

impl Outcome {
    /// Why the cache is not prepared after this run, when it ran to its end
    /// or failed: a failure, or a run that stamped nothing (no list of
    /// earlier runs yet, files that could not be written). `None` when it
    /// prepared the cache, or was cancelled.
    pub fn not_ready(&self) -> Option<String> {
        match self {
            Outcome::Failed(e) => Some(e.clone()),
            Outcome::Cancelled => None,
            Outcome::Done { summary, left } => {
                if protocol::value(summary, "stamped") != Some("0") {
                    return None;
                }
                if protocol::value(summary, "listed") == Some("0") {
                    return Some(BEFORE_FIRST_RUN.to_owned());
                }
                Some(
                    left.iter()
                        .find(|l| l.contains("could not be written") || l.contains("waiting for the disk"))
                        .cloned()
                        .unwrap_or_else(|| "it did not finish everything".to_owned()),
                )
            }
        }
    }
}

/// A run's progress as its lines tell it.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// What the run prepares for (its first line).
    pub identity: Option<Identity>,
    pub stage: Option<Stage>,
    pub done: u64,
    pub total: u64,
    /// `(seconds since the start, done)` of the stage, for its rate.
    samples: Vec<(f64, u64)>,
    pub left: Vec<String>,
    pub notes: Vec<String>,
    pub summary: Option<Vec<(String, String)>>,
    pub cancelled: bool,
    pub error: Option<String>,
}

impl Progress {
    /// Takes in one line of `larp prep`'s output, `at` seconds after its start.
    pub fn take(&mut self, line: &str, at: f64) {
        match protocol::parse_line(line) {
            Some(Line::Stage { stage, done, total }) => {
                if self.stage != Some(stage) {
                    self.samples.clear();
                }
                self.stage = Some(stage);
                self.done = done;
                self.total = total;
                self.samples.push((at, done));
                // A minute of samples is enough for the rate.
                let from = self.samples.iter().position(|&(t, _)| at - t <= 60.0).unwrap_or(0);
                self.samples.drain(..from);
            }
            Some(Line::Left(text)) => self.left.push(text),
            Some(Line::Note(text)) => self.notes.push(text),
            Some(Line::Done(pairs)) => self.summary = Some(pairs),
            Some(Line::Cancelled) => self.cancelled = true,
            Some(Line::Error(text)) => self.error = Some(text),
            Some(Line::Identity(identity)) => self.identity = Some(identity),
            None => {}
        }
    }

    /// Seconds left in this stage at the rate of the last minute: none until
    /// three seconds of it are measured and something was done in them.
    pub fn eta(&self) -> Option<f64> {
        eta(&self.samples, self.total)
    }

    /// How far the stage is, 0 to 1.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32 }
    }
}

/// Seconds to `total` at the rate `samples` show (`(seconds, done)`, oldest first).
pub fn eta(samples: &[(f64, u64)], total: u64) -> Option<f64> {
    let (&(t0, d0), &(t1, d1)) = (samples.first()?, samples.last()?);
    let (span, made) = (t1 - t0, d1.saturating_sub(d0));
    if span < 3.0 || made == 0 {
        return None;
    }
    Some(total.saturating_sub(d1) as f64 * span / made as f64)
}

/// Exit code 78 ([`UNSUPPORTED_GPU`]) in words.
const NOT_THIS_CARD: &str = "this graphics card or its driver lacks something the game needs";

/// How a run ended, from what it printed (`p`), its exit code, and whether
/// it was asked to stop: a run asked to stop that did not finish was
/// cancelled, however it ended (it may have been ended outright).
fn outcome_of(p: &Progress, code: Option<i32>, asked_to_stop: bool) -> Outcome {
    match (&p.summary, code) {
        (Some(summary), Some(0)) => Outcome::Done { summary: summary.clone(), left: p.left.clone() },
        _ if p.cancelled || code == Some(protocol::CANCELLED_EXIT) || asked_to_stop => Outcome::Cancelled,
        _ => Outcome::Failed(p.error.clone().unwrap_or_else(|| match code {
            Some(UNSUPPORTED_GPU) => format!("{NOT_THIS_CARD}; see logs\\prep.log"),
            Some(code) => format!("larp.exe ended with code {code}; see logs\\prep.log"),
            None => "larp.exe was stopped; see logs\\prep.log".to_owned(),
        })),
    }
}

/// One run of `larp prep`: its process and its input, apart from any other
/// run's, so that a cancel or an end reaches this run and no other.
#[derive(Default)]
struct Run {
    /// The process, until its end is known (or it was taken to be ended).
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    /// Asked to stop (Cancel, Skip, the launcher closing).
    cancelled: AtomicBool,
    /// Its end is told: what it prints after is not read.
    over: AtomicBool,
}

impl Run {
    /// Waits up to `limit` for the process to be gone; whether it is.
    fn wait_gone(&self, limit: Duration) -> bool {
        let began = Instant::now();
        loop {
            if self.over.load(Ordering::Relaxed) || lock(&self.child).is_none() {
                return true;
            }
            if began.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Ends the process outright (each file it writes is written whole under
    /// a temporary name, and its stamp last, so this is safe).
    fn kill(&self) {
        if let Some(child) = lock(&self.child).as_mut() {
            let _ = child.kill();
        }
    }

    /// Asks it to stop: a `cancel` line, and the end of its input.
    fn ask_to_stop(&self) -> bool {
        if self.cancelled.swap(true, Ordering::Relaxed) {
            return false;
        }
        if let Some(mut stdin) = lock(&self.stdin).take() {
            let _ = writeln!(stdin, "cancel");
            let _ = stdin.flush();
        }
        true
    }
}

/// The Shaders card's state, shared with the threads doing its work.
#[derive(Default)]
pub struct Prep {
    pub check: Mutex<Option<Check>>,
    pub progress: Mutex<Progress>,
    pub outcome: Mutex<Option<Outcome>>,
    /// A run is going (from its start until `larp prep` has ended).
    pub running: AtomicBool,
    /// When the run started (for its rate), and the run.
    started: Mutex<Option<Instant>>,
    run: Mutex<Option<Arc<Run>>>,
    /// The identity check's process while it runs.
    check_child: Mutex<Option<Child>>,
    /// The older caches found, and the search's state.
    pub found: Mutex<Option<Findings>>,
    pub finding: AtomicBool,
    pub looked: AtomicU64,
    /// An import or a deletion under way: files gone through, and the result.
    pub moving: AtomicBool,
    pub moved: AtomicU64,
    pub moved_result: Mutex<Option<String>>,
    cancel_find: AtomicBool,
}

/// Where the cache this launcher's runs use is, from their environment
/// (larp takes a relative folder from its working folder, the root).
pub fn cache_root(env: &[(String, String)], layout: &Layout) -> PathBuf {
    env.iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case("LARP_CACHE_DIR"))
        .map(|(_, v)| unquoted(v))
        .filter(|v| !v.is_empty())
        .map_or_else(|| layout.cache(), |v| layout.root.join(v))
}

/// The pipelines' folder runs use: `LARP_PIPELINE_CACHE_DIR` (the run's
/// variables', else the one the launcher itself was started with, which the
/// run inherits), else the title's `pipeline_cache_dir`, else
/// `<cache>\pipelines`, as larp's `run` and `prep` take it.
pub fn pipelines_dir(env: &[(String, String)], layout: &Layout) -> PathBuf {
    pipelines_dir_with(env, std::env::var_os("LARP_PIPELINE_CACHE_DIR").as_deref(), layout)
}

fn pipelines_dir_with(env: &[(String, String)], inherited: Option<&OsStr>, layout: &Layout) -> PathBuf {
    let var: Option<PathBuf> = match env.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case("LARP_PIPELINE_CACHE_DIR")) {
        Some((_, v)) => Some(PathBuf::from(unquoted(v))),
        // A value that is no Unicode is taken as it is, as larp does.
        None => inherited.map(|v| v.to_str().map_or_else(|| PathBuf::from(v), |s| PathBuf::from(unquoted(s)))),
    }
    .filter(|p| !p.as_os_str().is_empty());
    let data = env
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case("LARP_DATA_DIR"))
        .map(|(_, v)| unquoted(v))
        .filter(|v| !v.is_empty())
        .map_or_else(|| layout.data(), |v| layout.root.join(v));
    let setting = || {
        std::fs::read_dir(&data)
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read(e.path().join("settings.ini")).ok())
            .find_map(|b| cachefind::setting_value(&String::from_utf8_lossy(&b), "pipeline_cache_dir"))
            .map(PathBuf::from)
    };
    var.or_else(setting).map_or_else(|| cache_root(env, layout).join("pipelines"), |dir| layout.root.join(dir))
}

/// Spaces and quotes off, as cmd keeps them and larp takes them off.
fn unquoted(value: &str) -> &str {
    value.trim().trim_matches('"').trim()
}

/// A command with no console window of its own, below normal priority if `low`.
fn quiet(program: &Path, low: bool) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | if low { BELOW_NORMAL_PRIORITY_CLASS } else { 0 });
    }
    #[cfg(not(windows))]
    let _ = low;
    cmd
}

/// Calls `each` with every line of `stream`, without its line end, until
/// the stream ends. A line that is not UTF-8 is taken with its bad bytes
/// replaced and the reading goes on: a reader that stopped would leave the
/// pipe to fill and the writer stuck.
pub fn each_line(stream: impl Read, mut each: impl FnMut(&str)) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        each(String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']));
    }
}

/// Waits up to `limit` for `child` to end; its exit code if it did (`None`
/// inside for an end with no code).
fn wait_for(child: &mut Child, limit: Duration) -> Option<Option<i32>> {
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code()),
            Ok(None) if began.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) | Err(_) => return None,
        }
    }
}

/// What a process said and how it ended.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Captured {
    pub code: Option<i32>,
    /// Its output, then its errors, read whatever their encoding.
    pub out: String,
    /// It had not ended after the limit, and was ended.
    pub timed_out: bool,
}

/// Runs `cmd` to its end, or for `limit` at most and then ends it. Its
/// process is in `slot` meanwhile, for the launcher's end to reach it (taken
/// from there, it is taken as ended).
pub fn capture_within(mut cmd: Command, limit: Duration, slot: &Mutex<Option<Child>>) -> Captured {
    let program = cmd.get_program().to_owned();
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            return Captured { out: format!("could not start {}: {e}", Path::new(&program).display()), ..Captured::default() };
        }
    };
    let (sender, said) = std::sync::mpsc::channel::<(usize, String)>();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for (i, stream) in streams.into_iter().enumerate() {
        let Some(stream) = stream else { continue };
        let sender = sender.clone();
        let _ = std::thread::Builder::new().name("prep-check-read".into()).spawn(move || {
            let mut text = String::new();
            each_line(stream, |line| {
                text.push_str(line);
                text.push('\n');
            });
            let _ = sender.send((i, text));
        });
    }
    drop(sender);
    *lock(slot) = Some(child);
    let began = Instant::now();
    let mut timed_out = false;
    let code = loop {
        {
            let mut held = lock(slot);
            let Some(child) = held.as_mut() else { break None };
            match child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if began.elapsed() >= limit => {
                    timed_out = true;
                    let _ = child.kill();
                    break None;
                }
                Ok(None) => {}
                Err(_) => break None,
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Reaped if it goes; one stuck in the driver is left behind, not waited for.
    if let Some(mut child) = lock(slot).take() {
        let _ = wait_for(&mut child, Duration::from_secs(2));
    }
    // Each stream's text once it ends: a moment at most after the process.
    let mut parts = [String::new(), String::new()];
    let until = Instant::now() + Duration::from_secs(2);
    while let Ok((i, text)) = said.recv_timeout(until.saturating_duration_since(Instant::now())) {
        parts[i] = text;
    }
    let [mut out, err] = parts;
    if !err.trim().is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&err);
    }
    Captured { code, out: crate::run::strip_ansi(&out), timed_out }
}

/// Whether `identity` is left unprepared by what starts a prep by itself
/// (Play, the prep while the player is away): its last prep failed
/// (`failed`: `Settings::prep_failed`).
pub fn held_back(identity: &Identity, failed: &str) -> bool {
    !failed.is_empty() && identity_key(identity) == failed
}

/// A short name for what a cache is for: what [`protocol::need`] compares
/// (FNV-1a of the translator, build, card and place), for `launcher.ini`.
pub fn identity_key(identity: &Identity) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in [&identity.translator, &identity.build, &identity.card, &identity.place] {
        for b in part.bytes().chain(*b"\n") {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

impl Prep {
    pub fn check(&self) -> Option<Check> {
        lock(&self.check).clone()
    }

    pub fn identity(&self) -> Option<Identity> {
        match self.check() {
            Some(Check::Known { identity, .. }) => Some(identity),
            _ => None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn progress(&self) -> Progress {
        lock(&self.progress).clone()
    }

    /// The run's outcome, taken once.
    pub fn take_outcome(&self) -> Option<Outcome> {
        lock(&self.outcome).take()
    }

    /// Forgets what the last check found (what it depends on changed, or the
    /// cache was cleared): "Not checked yet" until the next. Not while a
    /// check or a run is going.
    pub fn forget_check(&self) {
        let mut check = lock(&self.check);
        if !self.is_running() && !matches!(*check, Some(Check::Checking)) {
            *check = None;
        }
    }

    /// Sets the state as the preview shows it (no larp.exe runs).
    #[cfg(feature = "preview")]
    pub fn stand_in(&self, check: Option<Check>, running: Option<Progress>, found: Option<Findings>) {
        *lock(&self.check) = check;
        if let Some(p) = running {
            *lock(&self.progress) = p;
            self.running.store(true, Ordering::Relaxed);
            *lock(&self.started) = Instant::now().checked_sub(Duration::from_secs(46));
        }
        *lock(&self.found) = found;
    }

    /// The preview's run, asked to stop (no process).
    #[cfg(feature = "preview")]
    pub fn stand_in_stopping(&self) {
        *lock(&self.run) = Some(Arc::new(Run { cancelled: AtomicBool::new(true), ..Run::default() }));
    }

    /// Works out what the cache needs on a thread: `larp prep --identity`
    /// ([`CHECK_LIMIT`] at most), then the stamp. False when it can't start
    /// now (a check or a run going): ask again later.
    pub fn start_check(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) -> bool {
        if self.is_running() || matches!(self.check(), Some(Check::Checking)) {
            return false;
        }
        let Some(exe) = settings.game_exe().filter(|e| e.is_file() && layout.larp_exe.is_file()) else {
            *lock(&self.check) = Some(Check::Unknown);
            return true;
        };
        *lock(&self.check) = Some(Check::Checking);
        let env = settings.prep_environment(layout);
        let root = cache_root(&env, layout);
        let mut cmd = quiet(&layout.larp_exe, false);
        cmd.arg("prep").arg(exe).arg("--identity").args(settings.lang_args()).envs(env.iter().map(|(k, v)| (k, v))).current_dir(&layout.root);
        let (me, wake) = (Arc::clone(self), wake.clone());
        let spawned = std::thread::Builder::new().name("prep-check".into()).spawn(move || {
            let ran = capture_within(cmd, CHECK_LIMIT, &me.check_child);
            let identity = ran.out.lines().find_map(|l| match protocol::parse_line(l) {
                Some(Line::Identity(identity)) => Some(identity),
                _ => None,
            });
            let check = match identity {
                Some(identity) => known(identity, &root),
                None if ran.timed_out => {
                    Check::Failed(format!("larp.exe did not answer in {} s; Play goes ahead", CHECK_LIMIT.as_secs()))
                }
                None => Check::Failed(failure(ran.code, &ran.out)),
            };
            *lock(&me.check) = Some(check);
            wake();
        });
        if let Err(e) = spawned {
            *lock(&self.check) = Some(Check::Failed(format!("no thread to check on: {e}")));
        }
        true
    }

    /// Reads the stamp again after a run (on a thread), for what the run
    /// said it prepared for, else the identity known.
    pub fn recheck_stamp(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) {
        let Some(identity) = self.progress().identity.or_else(|| self.identity()) else { return };
        let root = cache_root(&settings.environment(layout), layout);
        let (me, wake) = (Arc::clone(self), wake.clone());
        let _ = std::thread::Builder::new().name("prep-stamp".into()).spawn(move || {
            let check = known(identity, &root);
            let mut slot = lock(&me.check);
            // A check started since knows better.
            if !matches!(*slot, Some(Check::Checking)) {
                *slot = Some(check);
            }
            drop(slot);
            wake();
        });
    }

    /// Starts `larp prep` for the game. Never while the game runs: the
    /// caller checks.
    pub fn start(self: &Arc<Self>, layout: &Layout, settings: &Settings, low_priority: bool, wake: &Wake) -> Result<(), String> {
        let exe = settings.game_exe().filter(|e| e.is_file()).ok_or("Pick the game folder first.")?;
        if !layout.larp_exe.is_file() {
            return Err(format!("{} is missing.", layout.larp_exe.display()));
        }
        if self.running.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        let _ = std::fs::create_dir_all(layout.logs());
        let env = settings.prep_environment(layout);
        let mut cmd = quiet(&layout.larp_exe, low_priority);
        cmd.arg("prep").arg(&exe).arg("--control-stdin").args(settings.lang_args());
        if low_priority {
            cmd.arg("--low-priority");
        }
        let spawned = cmd
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(&layout.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                self.running.store(false, Ordering::Relaxed);
                return Err(format!("larp.exe did not start: {e}"));
            }
        };
        *lock(&self.progress) = Progress::default();
        *lock(&self.outcome) = None;
        *lock(&self.started) = Some(Instant::now());
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let run = Arc::new(Run { child: Mutex::new(Some(child)), stdin: Mutex::new(stdin), ..Run::default() });
        *lock(&self.run) = Some(Arc::clone(&run));
        let log_path = layout.logs().join("prep.log");
        let _ = std::fs::rename(&log_path, layout.logs().join("prep.prev.log"));
        let log = std::fs::File::create(&log_path).ok().map(|f| Arc::new(Mutex::new(f)));
        let err_reader = stderr.map(|e| {
            let log = log.clone();
            std::thread::spawn(move || {
                each_line(e, |line| {
                    if let Some(log) = &log {
                        let _ = writeln!(lock(log), "{line}");
                    }
                });
            })
        });
        let (me, wake) = (Arc::clone(self), wake.clone());
        let reader = Arc::clone(&run);
        let spawned = std::thread::Builder::new().name("prep-run".into()).spawn(move || {
            let run = reader;
            let began = Instant::now();
            if let Some(out) = stdout {
                each_line(out, |line| {
                    if let Some(log) = &log {
                        let _ = writeln!(lock(log), "{line}");
                    }
                    if !run.over.load(Ordering::Relaxed) {
                        let line = crate::run::strip_ansi(line);
                        lock(&me.progress).take(&line, began.elapsed().as_secs_f64());
                        wake();
                    }
                });
            }
            if let Some(r) = err_reader {
                let _ = r.join();
            }
            let code = loop {
                let mut child = lock(&run.child);
                match child.as_mut().map(Child::try_wait) {
                    Some(Ok(Some(status))) => break status.code(),
                    Some(Ok(None)) => {}
                    _ => break None,
                }
                drop(child);
                std::thread::sleep(Duration::from_millis(100));
            };
            *lock(&run.child) = None;
            *lock(&run.stdin) = None;
            let outcome = outcome_of(&me.progress(), code, run.cancelled.load(Ordering::Relaxed));
            if me.finish(&run, outcome) {
                wake();
            }
        });
        if let Err(e) = spawned {
            // Nothing would read it: it is ended, and the run with it.
            run.kill();
            let _ = self.finish(&run, Outcome::Failed(format!("no thread to follow larp.exe: {e}")));
        }
        Ok(())
    }

    /// Tells `run`'s end, once, if it is still the run going; whether it did.
    fn finish(&self, run: &Arc<Run>, outcome: Outcome) -> bool {
        let mut current = lock(&self.run);
        if !current.as_ref().is_some_and(|r| Arc::ptr_eq(r, run)) || run.over.swap(true, Ordering::Relaxed) {
            return false;
        }
        *current = None;
        drop(current);
        *lock(&self.outcome) = Some(outcome);
        self.running.store(false, Ordering::Relaxed);
        true
    }

    /// Asks the run going to stop (it finishes what it writes), and ends
    /// that run's process if it has not stopped in [`CANCEL_LIMIT`]. If even
    /// that does not end it, the card stops waiting for it.
    pub fn cancel(self: &Arc<Self>, wake: &Wake) {
        self.cancel_within(CANCEL_LIMIT, wake);
    }

    /// [`Prep::cancel`], with the run ended once `limit` has passed. A
    /// shorter limit holds even when a stop was asked already (Play pressed
    /// after Stop).
    pub fn cancel_within(self: &Arc<Self>, limit: Duration, wake: &Wake) {
        let Some(run) = lock(&self.run).clone() else { return };
        if !run.ask_to_stop() && limit >= CANCEL_LIMIT {
            return;
        }
        let (me, wake) = (Arc::clone(self), wake.clone());
        let _ = std::thread::Builder::new().name("prep-cancel".into()).spawn(move || {
            if run.wait_gone(limit) {
                return;
            }
            run.kill();
            if !run.wait_gone(KILL_LIMIT) && me.finish(&run, Outcome::Cancelled) {
                wake();
            }
        });
    }

    /// Whether a cancel was asked of the run going.
    pub fn cancelling(&self) -> bool {
        lock(&self.run).as_ref().is_some_and(|r| r.cancelled.load(Ordering::Relaxed))
    }

    /// The launcher is closing: the run going is asked to stop and ended a
    /// moment after (what it wrote is whole either way), and a check going is
    /// ended. Nothing the card started outlives the launcher.
    pub fn end_now(&self) {
        let run = lock(&self.run).clone();
        if let Some(run) = run {
            run.ask_to_stop();
            let child = lock(&run.child).take();
            if let Some(mut child) = child
                && wait_for(&mut child, Duration::from_secs(2)).is_none()
            {
                let _ = child.kill();
                let _ = wait_for(&mut child, Duration::from_secs(2));
            }
        }
        if let Some(mut child) = lock(&self.check_child).take() {
            let _ = child.kill();
            let _ = wait_for(&mut child, Duration::from_secs(1));
        }
        self.stop_find();
    }

    /// Seconds since the run started.
    pub fn running_for(&self) -> f64 {
        lock(&self.started).map_or(0.0, |t| t.elapsed().as_secs_f64())
    }

    /// Looks for older caches on a thread, once the identity is known.
    pub fn start_find(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) {
        let Some(identity) = self.identity() else { return };
        if self.finding.swap(true, Ordering::Relaxed) {
            return;
        }
        let env = settings.environment(layout);
        let ours = Ours {
            root: cache_root(&env, layout),
            pipelines: pipelines_dir(&env, layout),
            translator: identity.translator,
            card: identity.card,
        };
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let mut named: Vec<PathBuf> = crate::config::extra_vars(&settings.extra_env)
            .into_iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("LARP_CACHE_DIR") || k.eq_ignore_ascii_case("LARP_PIPELINE_CACHE_DIR"))
            .map(|(_, v)| PathBuf::from(v.trim_matches('"')))
            .collect();
        for var in ["LARP_CACHE_DIR", "LARP_PIPELINE_CACHE_DIR"] {
            if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                named.push(PathBuf::from(v));
            }
        }
        let places = Places {
            data_dirs: [Some(layout.data()), crate::savefind::larp_default(local.as_deref())].into_iter().flatten().collect(),
            local_app_data: local,
            launcher_root: Some(layout.root.clone()),
            game_dir: settings.game_exe().and_then(|e| e.parent().map(Path::to_owned)),
            named,
            drives: crate::savefind::fixed_drives(),
        };
        self.cancel_find.store(false, Ordering::Relaxed);
        self.looked.store(0, Ordering::Relaxed);
        let (me, wake) = (Arc::clone(self), wake.clone());
        let spawned = std::thread::Builder::new().name("cache-find".into()).spawn(move || {
            let found = cachefind::find(&places, &ours, &me.cancel_find, &me.looked);
            *lock(&me.found) = Some(found);
            me.finding.store(false, Ordering::Relaxed);
            wake();
        });
        if spawned.is_err() {
            self.finding.store(false, Ordering::Relaxed);
        }
    }

    /// Stops a search (the game starting: its disk is the game's).
    pub fn stop_find(&self) {
        self.cancel_find.store(true, Ordering::Relaxed);
    }

    /// Copies the reusable parts found into the active cache, on a thread.
    pub fn start_import(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) {
        self.start_moving(layout, settings, wake, |found, ours, cancel, done| {
            let i = cachefind::import(found, ours, cancel, done);
            let mut text = format!("Imported {} files ({})", i.copied, crate::fmt::bytes(i.bytes));
            if i.present > 0 {
                text += &format!(", {} were here already", i.present);
            }
            if i.rejected + i.failed > 0 {
                text += &format!(", {} not whole or unreadable, left out", i.rejected + i.failed);
            }
            text
        });
    }

    /// Deletes the stale blob folders found, on a thread.
    pub fn start_free(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) {
        self.start_moving(layout, settings, wake, |found, ours, _, _| {
            format!("Freed {}", crate::fmt::bytes(cachefind::free(found, ours)))
        });
    }

    fn start_moving(
        self: &Arc<Self>,
        layout: &Layout,
        settings: &Settings,
        wake: &Wake,
        work: impl FnOnce(&Findings, &Ours, &AtomicBool, &AtomicU64) -> String + Send + 'static,
    ) {
        let (Some(identity), Some(found)) = (self.identity(), lock(&self.found).clone()) else { return };
        if self.moving.swap(true, Ordering::Relaxed) {
            return;
        }
        let env = settings.environment(layout);
        let ours = Ours {
            root: cache_root(&env, layout),
            pipelines: pipelines_dir(&env, layout),
            translator: identity.translator,
            card: identity.card,
        };
        self.moved.store(0, Ordering::Relaxed);
        self.cancel_find.store(false, Ordering::Relaxed);
        let (me, wake, layout, settings) = (Arc::clone(self), wake.clone(), layout.clone(), settings.clone());
        let spawned = std::thread::Builder::new().name("cache-import".into()).spawn(move || {
            let text = work(&found, &ours, &me.cancel_find, &me.moved);
            *lock(&me.moved_result) = Some(text);
            me.moving.store(false, Ordering::Relaxed);
            // What is left to find (and the stamp, unchanged) after the copy.
            me.start_find(&layout, &settings, &wake);
            wake();
        });
        if spawned.is_err() {
            self.moving.store(false, Ordering::Relaxed);
        }
    }
}

/// The check for `identity`, by the stamp in the cache at `root`.
fn known(identity: Identity, root: &Path) -> Check {
    let found = protocol::read_stamp(root);
    let need = protocol::need(&found, &identity);
    let stamp = match found {
        Found::Stamp(stamp) => Some(Box::new(stamp)),
        Found::Missing | Found::Damaged => None,
    };
    Check::Known { identity, need, stamp }
}

/// Why `larp prep --identity` said nothing usable.
fn failure(code: Option<i32>, out: &str) -> String {
    let said = out.lines().find_map(|l| match protocol::parse_line(l) {
        Some(Line::Error(text)) => Some(text),
        _ => None,
    });
    match (said, code) {
        (Some(text), _) => text,
        (None, Some(2)) => "this larp.exe has no prep command (an older build)".to_owned(),
        (None, Some(UNSUPPORTED_GPU)) => NOT_THIS_CARD.to_owned(),
        (None, Some(code)) => format!("larp.exe ended with code {code}"),
        (None, None) => out.lines().last().unwrap_or("larp.exe could not be started").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_follows_the_lines_and_measures_its_rate() {
        let mut p = Progress::default();
        p.take("gpu            AMD Radeon RX 9070", 0.0);
        assert_eq!(p.stage, None);
        p.take("prep: stage=translate done=0 total=1000", 0.0);
        assert_eq!(p.eta(), None, "nothing measured yet");
        p.take("prep: stage=translate done=100 total=1000", 2.0);
        assert_eq!(p.eta(), None, "under three seconds");
        p.take("prep: stage=translate done=200 total=1000", 4.0);
        // 200 in 4 s: 800 more take 16 s.
        assert_eq!(p.eta(), Some(16.0));
        assert!((p.fraction() - 0.2).abs() < 1e-6);
        // A new stage starts its own rate.
        p.take("prep: stage=pipelines done=10 total=50", 5.0);
        assert_eq!(p.stage, Some(Stage::Pipelines));
        assert_eq!(p.eta(), None);
        p.take("prep: left 7 pipelines whose shader the list does not store", 6.0);
        p.take("prep: done translations=1000 pipelines=50", 9.0);
        assert_eq!(p.left.len(), 1);
        assert_eq!(protocol::value(p.summary.as_deref().unwrap(), "pipelines"), Some("50"));
        assert!(!p.cancelled);
        p.take("prep: cancelled", 10.0);
        assert!(p.cancelled);
    }

    #[test]
    fn a_rate_needs_progress_and_old_samples_go() {
        assert_eq!(eta(&[], 10), None);
        assert_eq!(eta(&[(0.0, 5), (10.0, 5)], 10), None);
        assert_eq!(eta(&[(0.0, 0), (10.0, 10)], 10), Some(0.0));
        let mut p = Progress::default();
        for i in 0..=100 {
            p.take(&format!("prep: stage=fill done={i} total=200"), f64::from(i));
        }
        assert!(p.samples.first().is_some_and(|&(t, _)| t >= 40.0), "a minute kept");
        assert_eq!(p.eta(), Some(100.0));
    }

    #[test]
    fn the_cache_and_pipelines_folders_follow_the_runs_variables() {
        let layout = Layout { root: PathBuf::from("/nowhere/Larp"), larp_exe: PathBuf::from("/nowhere/Larp/bin/larp.exe") };
        let env = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect::<Vec<_>>();
        assert_eq!(cache_root(&env(&[]), &layout), layout.cache());
        let e = env(&[("LARP_CACHE_DIR", "/a"), ("LARP_CACHE_DIR", "\"/b\"")]);
        assert_eq!(cache_root(&e, &layout), PathBuf::from("/b"), "the last one wins, as in the extra lines");
        assert_eq!(pipelines_dir_with(&e, None, &layout), PathBuf::from("/b").join("pipelines"));
        let e = env(&[("LARP_CACHE_DIR", "/a"), ("LARP_PIPELINE_CACHE_DIR", "/p")]);
        assert_eq!(pipelines_dir_with(&e, None, &layout), PathBuf::from("/p"));
        // Relative folders are larp's working folder's, the launcher's root.
        let e = env(&[("LARP_CACHE_DIR", "c2")]);
        assert_eq!(cache_root(&e, &layout), layout.root.join("c2"));
    }

    /// larp's own `pipelines_dir` takes `LARP_PIPELINE_CACHE_DIR` from its
    /// environment, which a run inherits from the launcher's unless the run's
    /// variables set it.
    #[test]
    fn an_inherited_pipelines_variable_counts_as_larp_counts_it() {
        let layout = Layout { root: PathBuf::from("/nowhere/Larp"), larp_exe: PathBuf::from("/nowhere/Larp/bin/larp.exe") };
        let env = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect::<Vec<_>>();
        let base = env(&[("LARP_CACHE_DIR", "/c")]);
        let inherited = Some(OsStr::new(" \"/inherited\" "));
        assert_eq!(pipelines_dir_with(&base, inherited, &layout), PathBuf::from("/inherited"));
        // The run's own variable wins over the inherited one.
        let own = env(&[("LARP_CACHE_DIR", "/c"), ("LARP_PIPELINE_CACHE_DIR", "/own")]);
        assert_eq!(pipelines_dir_with(&own, inherited, &layout), PathBuf::from("/own"));
        // Set empty by the run's variables: none, as larp reads it (not the inherited one).
        let empty = env(&[("LARP_CACHE_DIR", "/c"), ("LARP_PIPELINE_CACHE_DIR", "")]);
        assert_eq!(pipelines_dir_with(&empty, inherited, &layout), PathBuf::from("/c").join("pipelines"));
        // An inherited empty one is none too.
        assert_eq!(pipelines_dir_with(&base, Some(OsStr::new("")), &layout), PathBuf::from("/c").join("pipelines"));
    }

    #[test]
    fn prep_before_play_is_off_by_default_low_priority_on_and_both_kept() {
        let s = Settings::default();
        assert!(!s.prep_before_play && s.prep_low_priority);
        let off = Settings { prep_before_play: false, prep_low_priority: false, ..Settings::default() };
        let back = Settings::parse(&off.to_ini());
        assert!(!back.prep_before_play && !back.prep_low_priority);
        let on = Settings { prep_before_play: true, ..Settings::default() };
        let back = Settings::parse(&on.to_ini());
        assert!(back.prep_before_play && back.prep_low_priority);
        // An older launcher.ini without them: Play does not wait.
        assert!(!Settings::parse("game_dir = D:\\Games\n").prep_before_play);
    }

    #[test]
    fn a_failed_identity_is_kept_in_the_settings() {
        let failed = Settings {
            prep_failed: "0123456789abcdef".into(),
            prep_failed_why: "larp.exe ended with code 1\non two lines".into(),
            ..Settings::default()
        };
        let back = Settings::parse(&failed.to_ini());
        assert_eq!(back.prep_failed, "0123456789abcdef");
        assert_eq!(back.prep_failed_why, "larp.exe ended with code 1 on two lines");
        assert!(Settings::parse(&Settings::default().to_ini()).prep_failed.is_empty());
    }

    fn identity() -> Identity {
        Identity {
            translator: "1".repeat(64),
            build: "2".repeat(64),
            card: format!("blobs-windows-v1-{}-{:016x}-plain", "3".repeat(64), 7),
            place: "4".repeat(16),
            gpu: "a card".into(),
        }
    }

    #[test]
    fn the_identity_key_follows_what_is_compared() {
        let a = identity();
        assert_eq!(identity_key(&a).len(), 16);
        assert_eq!(identity_key(&a), identity_key(&Identity { gpu: "renamed".into(), ..a.clone() }));
        for other in [
            Identity { translator: "5".repeat(64), ..a.clone() },
            Identity { build: "5".repeat(64), ..a.clone() },
            Identity { card: format!("blobs-windows-v1-{}-{:016x}-plain", "3".repeat(64), 8), ..a.clone() },
            Identity { place: "5".repeat(16), ..a.clone() },
        ] {
            assert_ne!(identity_key(&a), identity_key(&other), "{other:?}");
        }
    }

    #[test]
    fn the_stamp_decides_what_the_card_says() {
        let dir = std::env::temp_dir().join(format!("larp-prep-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let identity = identity();
        assert!(matches!(known(identity.clone(), &dir), Check::Known { need: Need::Never, stamp: None, .. }));
        std::fs::write(dir.join(protocol::STAMP_FILE), "torn").unwrap();
        assert!(matches!(known(identity.clone(), &dir), Check::Known { need: Need::Stale(_), stamp: None, .. }));
        let stamp = Stamp { identity: identity.clone(), finished: 1, translations: 2, pipelines: 3 };
        protocol::write_stamp(&dir, &stamp).unwrap();
        match known(identity.clone(), &dir) {
            Check::Known { need: Need::Ready, stamp: Some(s), .. } => assert_eq!(*s, stamp),
            other => panic!("{other:?}"),
        }
        let newer = Identity { card: format!("blobs-windows-v1-{}-{:016x}-plain", "3".repeat(64), 8), ..identity };
        assert_eq!(
            match known(newer, &dir) {
                Check::Known { need, .. } => need.text(),
                other => panic!("{other:?}"),
            },
            "Needs preparing (new driver)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_silent_identity_check_says_why() {
        assert_eq!(failure(Some(1), "prep: error no D3D12 device on this PC\n"), "no D3D12 device on this PC");
        assert!(failure(Some(2), "error: unrecognized subcommand 'prep'").contains("older build"));
        assert_eq!(failure(Some(5), ""), "larp.exe ended with code 5");
        let card = failure(Some(78), "");
        assert!(card.contains("graphics card") && !card.contains("78"), "{card}");
        assert!(matches!(outcome_of(&Progress::default(), Some(78), false), Outcome::Failed(e) if e.starts_with(&card)));
    }

    #[test]
    fn how_a_run_ended_is_told_by_its_lines_its_code_and_a_cancel() {
        let mut done = Progress::default();
        done.take("prep: done translations=4 listed=1 stamped=1", 1.0);
        assert!(matches!(outcome_of(&done, Some(0), false), Outcome::Done { .. }));
        // A cancel line, the cancel code, or a cancel asked of a run that did not finish.
        let mut said = Progress::default();
        said.take("prep: cancelled", 1.0);
        assert_eq!(outcome_of(&said, Some(protocol::CANCELLED_EXIT), false), Outcome::Cancelled);
        assert_eq!(outcome_of(&Progress::default(), Some(protocol::CANCELLED_EXIT), false), Outcome::Cancelled);
        assert_eq!(outcome_of(&Progress::default(), Some(1), true), Outcome::Cancelled, "ended after a cancel");
        // Code 3 is an abort, not a cancel.
        assert!(matches!(outcome_of(&Progress::default(), Some(3), false), Outcome::Failed(e) if e.contains("code 3")));
        let mut error = Progress::default();
        error.take("prep: error no D3D12 device", 1.0);
        assert_eq!(outcome_of(&error, Some(1), false), Outcome::Failed("no D3D12 device".into()));
        assert!(matches!(outcome_of(&Progress::default(), None, false), Outcome::Failed(e) if e.contains("stopped")));
    }

    #[test]
    fn a_run_that_stamped_nothing_is_not_ready_and_says_why() {
        let done = |summary: &str, left: &[&str]| {
            let mut p = Progress::default();
            p.take(&format!("prep: done {summary}"), 1.0);
            for l in left {
                p.take(&format!("prep: left {l}"), 1.0);
            }
            outcome_of(&p, Some(0), false)
        };
        assert_eq!(done("translations=4 listed=1 stamped=1", &[]).not_ready(), None);
        // An older larp.exe that does not say: its stamp is read again anyway.
        assert_eq!(done("translations=4", &[]).not_ready(), None);
        assert_eq!(done("translations=4 listed=0 stamped=0", &[]).not_ready().as_deref(), Some(BEFORE_FIRST_RUN));
        let full = done("translations=4 write_failed=3 listed=1 stamped=0", &["7 amd", "3 pipeline files could not be written"]);
        assert_eq!(full.not_ready().as_deref(), Some("3 pipeline files could not be written"));
        assert_eq!(Outcome::Failed("boom".into()).not_ready().as_deref(), Some("boom"));
        assert_eq!(Outcome::Cancelled.not_ready(), None);
    }

    #[test]
    fn lines_are_read_whatever_their_encoding() {
        let bytes: &[u8] = b"prep: stage=scan done=1 total=2\r\ngpu \xff\xfe card\nprep: stage=scan done=2 total=2";
        let mut lines = Vec::new();
        each_line(bytes, |l| lines.push(l.to_owned()));
        assert_eq!(lines, ["prep: stage=scan done=1 total=2", "gpu \u{fffd}\u{fffd} card", "prep: stage=scan done=2 total=2"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_check_that_does_not_answer_is_ended_at_its_limit() {
        let slot = Mutex::new(None);
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo started; exec sleep 30"]);
        let began = Instant::now();
        let ran = capture_within(cmd, Duration::from_millis(300), &slot);
        assert!(ran.timed_out);
        assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
        assert!(lock(&slot).is_none(), "the process is not left in the slot");
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf 'prep: \\377 one\\n'; echo two >&2; exit 4"]);
        let ran = capture_within(cmd, Duration::from_secs(10), &slot);
        assert_eq!(ran, Captured { code: Some(4), out: "prep: \u{fffd} one\ntwo\n".into(), timed_out: false });
        let ran = capture_within(Command::new("/nowhere/larp.exe"), Duration::from_secs(1), &slot);
        assert!(ran.out.starts_with("could not start /nowhere/larp.exe"), "{}", ran.out);
    }

    /// A cancel reaches the run it was asked of: a later run is not ended by it.
    #[cfg(unix)]
    #[test]
    fn a_cancel_ends_its_own_run_only() {
        let spawn = |script: &str| {
            Command::new("sh").args(["-c", script]).stdin(Stdio::piped()).spawn().unwrap()
        };
        let old = Arc::new(Run { child: Mutex::new(Some(spawn("exec sleep 30"))), ..Run::default() });
        let new = Arc::new(Run { child: Mutex::new(Some(spawn("exec sleep 30"))), ..Run::default() });
        assert!(old.ask_to_stop());
        assert!(!old.ask_to_stop(), "asked once");
        assert!(!old.wait_gone(Duration::from_millis(100)));
        old.kill();
        let code = lock(&old.child).as_mut().map(|c| wait_for(c, Duration::from_secs(5)));
        assert!(matches!(code, Some(Some(_))), "the old run ended");
        assert!(lock(&new.child).as_mut().unwrap().try_wait().unwrap().is_none(), "the new run goes on");
        assert!(!new.cancelled.load(Ordering::Relaxed));
        let mut child = lock(&new.child).take().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Only the run going tells its end: an older run's thread, done late,
    /// changes nothing.
    #[test]
    fn a_run_no_longer_going_tells_nothing() {
        let prep = Prep::default();
        let (old, new) = (Arc::new(Run::default()), Arc::new(Run::default()));
        *lock(&prep.run) = Some(Arc::clone(&new));
        prep.running.store(true, Ordering::Relaxed);
        assert!(!prep.finish(&old, Outcome::Cancelled));
        assert!(prep.is_running() && prep.take_outcome().is_none());
        assert!(prep.finish(&new, Outcome::Failed("x".into())));
        assert!(!prep.is_running());
        assert_eq!(prep.take_outcome(), Some(Outcome::Failed("x".into())));
        assert!(!prep.finish(&new, Outcome::Cancelled), "told once");
    }
}
