//! The Shaders card's work, off the window's thread: what `larp prep
//! --identity` says this PC's cache is for, against the stamp a finished prep
//! left in the cache; a run of `larp prep`, its progress lines read as they
//! come; and the search for older caches (`crate::cachefind`).

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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

/// What the cache needs, as last worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// Not asked yet (no game folder, or larp.exe missing).
    Unknown,
    Checking,
    /// What this PC's larp makes, what that means for the cache, and the
    /// stamp found in it (none: missing or unreadable).
    Known { identity: Identity, need: Need, stamp: Option<Box<Stamp>> },
    /// `larp prep --identity` did not say (no D3D12 device, an old larp.exe).
    Failed(String),
}

/// How a run of `larp prep` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done { summary: Vec<(String, String)>, left: Vec<String> },
    Cancelled,
    Failed(String),
}

/// A run's progress as its lines tell it.
#[derive(Debug, Clone, Default)]
pub struct Progress {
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
            Some(Line::Identity(_)) | None => {}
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

/// The Shaders card's state, shared with the threads doing its work.
#[derive(Default)]
pub struct Prep {
    pub check: Mutex<Option<Check>>,
    pub progress: Mutex<Progress>,
    pub outcome: Mutex<Option<Outcome>>,
    /// A run is going (from its start until `larp prep` has ended).
    pub running: AtomicBool,
    /// When the run started (for its rate) and its child's input.
    started: Mutex<Option<Instant>>,
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Option<Child>>,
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

/// Where the cache this launcher's runs use is, from their environment.
pub fn cache_root(env: &[(String, String)], layout: &Layout) -> PathBuf {
    env.iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case("LARP_CACHE_DIR"))
        .map_or_else(|| layout.cache(), |(_, v)| PathBuf::from(v.trim().trim_matches('"')))
}

/// The pipelines' folder runs use: `LARP_PIPELINE_CACHE_DIR`, else the
/// title's `pipeline_cache_dir`, else `<cache>\pipelines` (as larp's `run`).
pub fn pipelines_dir(env: &[(String, String)], layout: &Layout) -> PathBuf {
    let var = env
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case("LARP_PIPELINE_CACHE_DIR"))
        .map(|(_, v)| v.trim().trim_matches('"').to_owned())
        .filter(|v| !v.is_empty());
    let data = env
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case("LARP_DATA_DIR"))
        .map_or_else(|| layout.data(), |(_, v)| PathBuf::from(v.trim().trim_matches('"')));
    let setting = || {
        std::fs::read_dir(&data)
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read(e.path().join("settings.ini")).ok())
            .find_map(|b| cachefind::setting_value(&String::from_utf8_lossy(&b), "pipeline_cache_dir"))
    };
    var.or_else(setting).map_or_else(|| cache_root(env, layout).join("pipelines"), PathBuf::from)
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

    /// Sets the state as the preview shows it (no larp.exe runs).
    #[cfg(feature = "preview")]
    pub fn stand_in(&self, check: Check, running: Option<Progress>, found: Option<Findings>) {
        *lock(&self.check) = Some(check);
        if let Some(p) = running {
            *lock(&self.progress) = p;
            self.running.store(true, Ordering::Relaxed);
            *lock(&self.started) = Instant::now().checked_sub(Duration::from_secs(46));
        }
        *lock(&self.found) = found;
    }

    /// Works out what the cache needs on a thread: `larp prep --identity`,
    /// then the stamp. False when it can't start now (a check or a run
    /// going): ask again later.
    pub fn start_check(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) -> bool {
        if self.is_running() || matches!(self.check(), Some(Check::Checking)) {
            return false;
        }
        let Some(exe) = settings.game_exe().filter(|e| e.is_file() && layout.larp_exe.is_file()) else {
            *lock(&self.check) = Some(Check::Unknown);
            return true;
        };
        *lock(&self.check) = Some(Check::Checking);
        let env = settings.environment(layout);
        let (me, layout, wake) = (Arc::clone(self), layout.clone(), wake.clone());
        let _ = std::thread::Builder::new().name("prep-check".into()).spawn(move || {
            let args: Vec<OsString> = vec!["prep".into(), exe.into_os_string(), "--identity".into()];
            let (code, out) = crate::run::capture(&layout.larp_exe, &args, &env, &layout.root);
            let identity = out.lines().find_map(|l| match protocol::parse_line(l) {
                Some(Line::Identity(identity)) => Some(identity),
                _ => None,
            });
            let check = match identity {
                Some(identity) => known(identity, &cache_root(&env, &layout)),
                None => Check::Failed(failure(code, &out)),
            };
            *lock(&me.check) = Some(check);
            wake();
        });
        true
    }

    /// Reads the stamp again after a run (on a thread), for the identity known.
    pub fn recheck_stamp(self: &Arc<Self>, layout: &Layout, settings: &Settings, wake: &Wake) {
        let Some(identity) = self.identity() else { return };
        let root = cache_root(&settings.environment(layout), layout);
        let (me, wake) = (Arc::clone(self), wake.clone());
        let _ = std::thread::Builder::new().name("prep-stamp".into()).spawn(move || {
            let check = known(identity, &root);
            let mut slot = lock(&me.check);
            // A check started since knows better.
            if matches!(*slot, Some(Check::Known { .. })) {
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
        let env = settings.environment(layout);
        let mut cmd = quiet(&layout.larp_exe, low_priority);
        cmd.arg("prep").arg(&exe).arg("--control-stdin");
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
        *lock(&self.stdin) = child.stdin.take();
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        *lock(&self.child) = Some(child);
        let log_path = layout.logs().join("prep.log");
        let _ = std::fs::rename(&log_path, layout.logs().join("prep.prev.log"));
        let log = std::fs::File::create(&log_path).ok().map(|f| Arc::new(Mutex::new(f)));
        let err_reader = stderr.map(|e| {
            let log = log.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(e).lines().map_while(Result::ok) {
                    if let Some(log) = &log {
                        let _ = writeln!(lock(log), "{line}");
                    }
                }
            })
        });
        let (me, wake) = (Arc::clone(self), wake.clone());
        let _ = std::thread::Builder::new().name("prep-run".into()).spawn(move || {
            let began = Instant::now();
            if let Some(out) = stdout {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Some(log) = &log {
                        let _ = writeln!(lock(log), "{line}");
                    }
                    let line = crate::run::strip_ansi(&line);
                    lock(&me.progress).take(&line, began.elapsed().as_secs_f64());
                    wake();
                }
            }
            if let Some(r) = err_reader {
                let _ = r.join();
            }
            let code = loop {
                let mut child = lock(&me.child);
                match child.as_mut().map(Child::try_wait) {
                    Some(Ok(Some(status))) => break status.code(),
                    Some(Ok(None)) => {}
                    _ => break None,
                }
                drop(child);
                std::thread::sleep(Duration::from_millis(100));
            };
            *lock(&me.child) = None;
            *lock(&me.stdin) = None;
            let p = me.progress();
            let outcome = match (&p.summary, code) {
                (Some(summary), Some(0)) => Outcome::Done { summary: summary.clone(), left: p.left.clone() },
                _ if p.cancelled || code == Some(3) => Outcome::Cancelled,
                _ => Outcome::Failed(p.error.clone().unwrap_or_else(|| match code {
                    Some(code) => format!("larp.exe ended with code {code}; see logs\\prep.log"),
                    None => "larp.exe was stopped; see logs\\prep.log".to_owned(),
                })),
            };
            *lock(&me.outcome) = Some(outcome);
            me.running.store(false, Ordering::Relaxed);
            wake();
        });
        Ok(())
    }

    /// Asks the run to stop (it finishes what it writes), and stops it
    /// outright if it has not ended in half a minute.
    pub fn cancel(self: &Arc<Self>) {
        if let Some(mut stdin) = lock(&self.stdin).take() {
            let _ = writeln!(stdin, "cancel");
            let _ = stdin.flush();
        }
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new().name("prep-cancel".into()).spawn(move || {
            let began = Instant::now();
            while me.is_running() && began.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(200));
            }
            if me.is_running()
                && let Some(child) = lock(&me.child).as_mut()
            {
                let _ = child.kill();
            }
        });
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
        let _ = std::thread::Builder::new().name("cache-find".into()).spawn(move || {
            let found = cachefind::find(&places, &ours, &me.cancel_find, &me.looked);
            *lock(&me.found) = Some(found);
            me.finding.store(false, Ordering::Relaxed);
            wake();
        });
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
        let (me, wake, layout, settings) = (Arc::clone(self), wake.clone(), layout.clone(), settings.clone());
        let _ = std::thread::Builder::new().name("cache-import".into()).spawn(move || {
            let text = work(&found, &ours, &me.cancel_find, &me.moved);
            *lock(&me.moved_result) = Some(text);
            me.moving.store(false, Ordering::Relaxed);
            // What is left to find (and the stamp, unchanged) after the copy.
            me.start_find(&layout, &settings, &wake);
            wake();
        });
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
        assert_eq!(pipelines_dir(&e, &layout), PathBuf::from("/b").join("pipelines"));
        let e = env(&[("LARP_CACHE_DIR", "/a"), ("LARP_PIPELINE_CACHE_DIR", "/p")]);
        assert_eq!(pipelines_dir(&e, &layout), PathBuf::from("/p"));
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
    fn the_stamp_decides_what_the_card_says() {
        let dir = std::env::temp_dir().join(format!("larp-prep-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let identity = Identity {
            translator: "1".repeat(64),
            build: "2".repeat(64),
            card: format!("blobs-windows-v1-{}-{:016x}-plain", "3".repeat(64), 7),
            place: "4".repeat(16),
            gpu: "a card".into(),
        };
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
    }
}
