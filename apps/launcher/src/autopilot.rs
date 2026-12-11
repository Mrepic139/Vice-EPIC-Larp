//! Autopilot: when a run ends, it reads how (the exit code, the end of the
//! run's output and its frame-time figures), names the cause, and offers at
//! most one change for the next start: the next fix of that cause's ladder,
//! mildest first. By default nothing changes until the player clicks Apply;
//! making the change by itself is a switch on the Tools page, off by
//! default. Either way it says what changed in plain words, and every change
//! can be undone to the exact value before it.
//!
//! The rules:
//! - one change a run at most;
//! - a fix is never made twice for the same cause (an undone one counts);
//! - the next rung only when the same cause comes back;
//! - when a cause's ladder is used up it stops and says so;
//! - output it cannot read is no reading: never a guess, never a panic.
//!
//! A rung changes only a setting that exists: one of the launcher's own
//! (`launcher.ini`, the pages' controls) or a documented `LARP_*` variable
//! as a line of the Tools page's extra variables. A rung already in effect,
//! or one a line of the player's own overrides, is passed over. The cache is
//! never deleted: it is renamed aside on the same volume (instant), and at
//! most one copy is kept aside.
//!
//! What is kept, under `[autopilot]` in `launcher.ini`: the switch, the
//! larp build and driver of the last run that ended well, and the fixes
//! made ([`KEPT`] at most).

use std::path::{Path, PathBuf};

use crate::advice;
use crate::config::{self, Settings};
use crate::gpu;
use crate::run::{CARD_HELD, FrameReport};
use crate::runs::{self, Run};

/// Fixes kept in `launcher.ini`; the oldest goes first.
pub const KEPT: usize = 12;

/// A clean run shorter than this says little: it is mostly the start and the
/// first loading screen, so its figures are not acted on.
pub const MIN_SECONDS: u64 = 180;

/// Without a cap, the frame rate the game was made for
/// (`Settings::frame_rate_above_sixty`): below it a card at its limit is low.
const MADE_FOR_FPS: f64 = 60.0;

/// The variables a rung may write as an extra line, and nothing else: an
/// edited `launcher.ini` cannot make an undo write any other.
const VARS: &[&str] = &[TEXTURE_DETAIL, PIPELINE_WAIT];

/// `LARP_TEXTURE_DETAIL` (`docs/environment-variables.md`): streamed
/// textures one or two levels coarser than the title asks for, at every
/// distance, "for a card whose memory fills"; each level down takes about
/// three quarters off the nearest textures' memory on the card.
const TEXTURE_DETAIL: &str = "LARP_TEXTURE_DETAIL";

/// `LARP_PIPELINE_WAIT_MS` (the F10 Problems tab's "Pipeline wait"): a
/// frame waits at most this long for a graphics pipeline still being made;
/// past it that draw is left out of the frame once instead of the frame
/// standing still (`larp_gpu::pipeline::make::budgeted_wait`). Documented
/// "to eliminate shader-compilation hitches while driving".
const PIPELINE_WAIT: &str = "LARP_PIPELINE_WAIT_MS";
const PIPELINE_WAIT_MS: &str = "8";

// ------------------------------------------------------------- causes ---

/// How a run ended, as Autopilot names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The driver took the card from the game: device removed, hung or reset
    /// (`0x887A0005`/`0x887A0006`/`0x887A0007`).
    DeviceRemoved,
    /// The card's memory was full: `E_OUTOFMEMORY` (`0x8007000E`) in the
    /// failure, or the card's own memory at or over its budget when the
    /// device was removed.
    OutOfMemory,
    /// AMD's shader compiler (`amdxc64.dll`) crashed: the compiler guard's
    /// fatal lines, or an unhandled exception in it (larp #208).
    CompilerCrash,
    /// An unhandled exception in the graphics driver itself.
    DriverCrash,
    /// The cache was read stale or not at all: a crash in the GPU's driver or
    /// device in the first run since larp or the driver changed (the
    /// troubleshooting guide: "Delete `Larp\cache` after updating drivers or
    /// `larp.exe`"), or `shader cache: cannot be opened`.
    Cache,
    /// Windows found no DLL larp.exe needs (`0xC0000135`).
    MissingFile,
    /// larp stopped at its start (its own `Error:`, or exit 78).
    StartFailed,
    /// Windows ended larp.exe after it stopped responding (`0xCFFFFFFF`).
    Hang,
    /// Known ends of the title (the crash report's `what helps:` line,
    /// `larp_loader::hooks::KNOWN_ENDS`):
    /// `+0x2473e88`, the render-target alias pool is full.
    RenderTargets,
    /// `+0x247af2d`, an output size with no UI render-target pool.
    ResolutionPool,
    /// `+0x2219650`, native render size on the Series S profile.
    NativeSeriesS,
    /// `+0x2279daa`, the title's streaming deadlock check.
    Streaming,
    /// `+0x2215c35`/`+0x23cf683`, the title's 30-second watchdog.
    Watchdog,
    /// A game file missing or damaged (ttdb, packages, `.rpf`).
    GameFiles,
    /// No playback device for the title's audio.
    AudioDevice,
    /// Any other crash.
    Crash,
    /// A clean run that compiled most of its shaders (`COMPILE_RUN` and up):
    /// the first such run, which the next one finds cached.
    FirstCompiles,
    /// A compile run after another: the hitches did not go by themselves.
    CompileHitches,
    /// The card was at its limit and the frame rate fell short of the cap.
    CardLimit,
    /// Uneven frames: long frames standing out at a cap, or generated
    /// pictures left out.
    Pacing,
}

const CAUSES: &[(Cause, &str)] = &[
    (Cause::DeviceRemoved, "device-removed"),
    (Cause::OutOfMemory, "out-of-memory"),
    (Cause::CompilerCrash, "compiler"),
    (Cause::DriverCrash, "driver"),
    (Cause::Cache, "cache"),
    (Cause::MissingFile, "missing-file"),
    (Cause::StartFailed, "start"),
    (Cause::Hang, "hang"),
    (Cause::RenderTargets, "render-targets"),
    (Cause::ResolutionPool, "resolution"),
    (Cause::NativeSeriesS, "native-series-s"),
    (Cause::Streaming, "streaming"),
    (Cause::Watchdog, "watchdog"),
    (Cause::GameFiles, "game-files"),
    (Cause::AudioDevice, "audio"),
    (Cause::Crash, "crash"),
    (Cause::FirstCompiles, "first-compiles"),
    (Cause::CompileHitches, "compiles"),
    (Cause::CardLimit, "card-limit"),
    (Cause::Pacing, "pacing"),
];

impl Cause {
    fn key(self) -> &'static str {
        CAUSES
            .iter()
            .find(|(c, _)| *c == self)
            .map_or("crash", |(_, k)| k)
    }

    fn parse(key: &str) -> Option<Cause> {
        CAUSES.iter().find(|(_, k)| *k == key).map(|(c, _)| *c)
    }

    /// The run ended badly (not a clean run's figures).
    pub fn is_crash(self) -> bool {
        !matches!(
            self,
            Cause::FirstCompiles | Cause::CompileHitches | Cause::CardLimit | Cause::Pacing
        )
    }

    /// What happened, as the notice's title says it.
    pub fn title(self) -> &'static str {
        match self {
            Cause::DeviceRemoved => "The graphics card stopped responding",
            Cause::OutOfMemory => "The graphics card ran out of memory",
            Cause::CompilerCrash => "The driver's shader compiler crashed",
            Cause::DriverCrash => "The graphics driver crashed",
            Cause::Cache => "The shader cache did not fit this version",
            Cause::MissingFile => "A file larp.exe needs is missing",
            Cause::StartFailed => "The game stopped at its start",
            Cause::Hang => "The game stopped responding",
            Cause::RenderTargets => "The game ran out of room for its render targets",
            Cause::ResolutionPool => "This resolution has no screen buffers in the game",
            Cause::NativeSeriesS => "Native render size does not fit the Series S profile",
            Cause::Streaming => "The game's texture streaming got stuck",
            Cause::Watchdog => "The game's main loop stood still for 30 seconds",
            Cause::GameFiles => "A game file is missing or damaged",
            Cause::AudioDevice => "The game could not set up the sound device",
            Cause::Crash => "The game crashed",
            Cause::FirstCompiles => "Shader compiles made this run's hitches",
            Cause::CompileHitches => "Shaders compiled again this run",
            Cause::CardLimit => "The graphics card held the frame rate down",
            Cause::Pacing => "Frames came unevenly",
        }
    }

    /// The rungs, mildest first. Each is a documented step for the cause;
    /// what each changes is on [`Step`].
    fn ladder(self, pc: &Pc) -> &'static [Step] {
        use Step::*;
        match self {
            // The guide's exit-code table: "AMD / Low VRAM: use series-s"
            // first; section 2A's world-entry hangs are "VRAM eviction",
            // which less texture memory eases. On NVIDIA the documented fix
            // is the driver's shader heap (Tools > Fixes, as Administrator),
            // which Autopilot cannot set by itself.
            Cause::DeviceRemoved if pc.amd || pc.low_memory() => &[SeriesS, TextureDetail],
            Cause::DeviceRemoved => &[],
            // Less of the card's memory a step at a time: textures, the
            // render size, then the smaller console profile.
            Cause::OutOfMemory => &[TextureDetail, RenderSize, SeriesS],
            // Fewer compiles at once: amdxc64 "crashes under heavy parallel
            // load" (larp #208, `LARP_PRELOAD_THREADS`).
            Cause::CompilerCrash => &[FewerThreads, FewerThreadsAgain],
            Cause::Cache => &[CacheAside],
            // `+0x2473e88`: "lower the render size".
            Cause::RenderTargets => &[RenderSize],
            // `+0x247af2d`: a size this build has no pool for; the launcher's
            // own resolution back to the game's default.
            Cause::ResolutionPool => &[GameResolution],
            // `+0x2219650`: "set upscaler_mode to quality ... or start with
            // series-x".
            Cause::NativeSeriesS => &[NotNative, SeriesX],
            // `+0x2279daa`: "lower Texture Detail ... start with series-s".
            Cause::Streaming => &[TextureDetail, SeriesS],
            // The hitches of shaders made while driving.
            Cause::CompileHitches => &[PipelineWait],
            // The Runs page's own first steps for a card at its limit
            // (`advice::card_held`).
            Cause::CardLimit => &[RenderSize, FrameGeneration],
            // `LARP_EVEN_PACING`: a frame begins at least one frame interval
            // after the last, never early to catch up after a late one.
            Cause::Pacing => &[EvenPacing],
            _ => &[],
        }
    }

    /// What helps when Autopilot has nothing (more) to change.
    fn help(self, pc: &Pc) -> &'static str {
        match self {
            Cause::DeviceRemoved if pc.vendor == Some(gpu::NVIDIA) => {
                "On NVIDIA cards this is almost always the driver's shader heap filling up: set it on the \
                 Tools page, under Fixes (needs Administrator)."
            }
            Cause::DeviceRemoved | Cause::OutOfMemory | Cause::DriverCrash => {
                "Update the graphics driver, close other programs that use the card, and send the zipped \
                 logs with a report if it keeps happening."
            }
            Cause::CompilerCrash => {
                "Use the newest AMD build of LarpCity: it avoids the shaders known to crash this compiler."
            }
            Cause::Cache => {
                "If it keeps crashing after an update, clear the cache on the Tools page and send the zipped \
                 logs with a report."
            }
            Cause::MissingFile => {
                "Install the Microsoft Visual C++ 2015-2022 Redistributable (x64), then start again."
            }
            Cause::StartFailed => {
                "Run Check folders on the Tools page: it says what larp.exe could not find."
            }
            Cause::Hang => {
                "Next time, wait about 30 seconds before closing it: the game's own watchdog then ends it \
                 and says what stood still."
            }
            Cause::Watchdog => "Start again: the shaders compiled so far are kept.",
            Cause::FirstCompiles => {
                "The next run takes them from the cache. Autopilot steps in if it compiles as much again."
            }
            Cause::CompileHitches => {
                "If every run compiles this much, the cache is not kept between runs: start from the same \
                 folder each time, and add the Defender exclusion on the Tools page."
            }
            Cause::CardLimit => {
                "What is left costs much of the picture: ray tracing off, or F10 > Shadows a level lower."
            }
            Cause::Pacing => {
                "Turn on \"Where frame time goes\" for one run (Graphics page): the Runs page then names \
                 what the long frames are."
            }
            _ => "No setting is known to fix this: send the zipped logs with a report.",
        }
    }
}

/// What Autopilot read of a run that ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub cause: Cause,
    /// What told, in a sentence: the log's words or the run's own figures.
    pub what: String,
    /// What helps, from the crash report's own line when it has one.
    pub help: Option<String>,
}

impl Reading {
    fn new(cause: Cause, what: impl Into<String>) -> Self {
        Self {
            cause,
            what: what.into(),
            help: None,
        }
    }
}

/// How a run ended, as the launcher saw it.
pub struct Ended<'a> {
    /// larp.exe's exit code (none: not known).
    pub code: Option<i32>,
    /// The Stop button ended it.
    pub stopped: bool,
    /// The run's output, oldest first (the window keeps its last lines).
    pub lines: &'a [String],
    /// Seconds played.
    pub seconds: u64,
    /// This run as kept with its figures, and the one kept before it.
    pub latest: Option<&'a Run>,
    pub previous: Option<&'a Run>,
    /// This run's larp build and driver ([`versions`]), and those of the
    /// last run that ended well (`Settings::autopilot_clean`).
    pub versions: Option<String>,
    pub clean: &'a str,
    /// The fixes made so far: a cache set aside for this build and driver
    /// is not suspected again.
    pub fixes: &'a [Fix],
}

/// Exit codes, as `i32` the way `ExitStatus::code` gives them.
const DEVICE_REMOVED: u32 = 0x887A_0005;
const DEVICE_HUNG: u32 = 0x887A_0006;
const DEVICE_RESET: u32 = 0x887A_0007;
const DLL_NOT_FOUND: u32 = 0xC000_0135;
const NOT_RESPONDING: u32 = 0xCFFF_FFFF;
/// larp's own stop for a card without a capability it needs.
const UNSUPPORTED_GPU: i32 = 78;

/// The graphics drivers' own modules (AMD, NVIDIA, Intel), as the crash
/// report names them (`larp: unhandled exception 0x... at <module>+0x...`).
/// `amdxc64.dll` is AMD's, but its crashes are its shader compiler's.
const DRIVER_MODULES: &[&str] = &[
    "amdxx64.dll",
    "atidxx64.dll",
    "nvwgf2umx.dll",
    "igd12umd64.dll",
];
const COMPILER_MODULE: &str = "amdxc64.dll";

/// Reads how the run ended; none when it ended well with nothing to act on.
pub fn read(e: &Ended) -> Option<Reading> {
    let clean = e.code == Some(0) || e.stopped;
    if clean {
        return read_figures(e);
    }
    let code = e.code.map(|c| c as u32);
    let lines: Vec<&str> = e
        .lines
        .iter()
        .map(String::as_str)
        // A first-chance exception may still be handled: never the end.
        .filter(|l| !l.contains("first-chance exception"))
        .collect();
    let stale = || stale_cache(e);

    if code == Some(DLL_NOT_FOUND) {
        return Some(Reading::new(
            Cause::MissingFile,
            "Windows could not find a DLL larp.exe needs to start (0xC0000135).",
        ));
    }
    if let Some(reading) = known_end(&lines) {
        return Some(reading);
    }
    if lines.iter().any(|l| {
        l.contains("the driver's compiler crashed")
            && (l.contains(" times in this run") || l.contains("none created in"))
    }) {
        return Some(Reading::new(
            Cause::CompilerCrash,
            "AMD's shader compiler crashed while making shaders, and the run was ended.",
        ));
    }
    if let Some(module) = crashed_in(&lines) {
        if module == COMPILER_MODULE {
            return Some(Reading::new(
                Cause::CompilerCrash,
                "The game ended inside AMD's shader compiler (amdxc64.dll).",
            ));
        }
        if DRIVER_MODULES.contains(&module.as_str()) {
            if let Some(r) = stale() {
                return Some(r);
            }
            return Some(Reading::new(
                Cause::DriverCrash,
                format!("The game ended inside the graphics driver ({module})."),
            ));
        }
    }
    let failures: Vec<&str> = lines.iter().copied().filter(|l| failure_line(l)).collect();
    if failures
        .iter()
        .any(|l| l.to_ascii_uppercase().contains("0X8007000E"))
    {
        return Some(Reading::new(
            Cause::OutOfMemory,
            "The card's memory was full: the failure says E_OUTOFMEMORY (0x8007000E).",
        ));
    }
    let removed = matches!(code, Some(DEVICE_REMOVED | DEVICE_HUNG | DEVICE_RESET))
        || failures.iter().any(|l| l.contains("device removed"));
    if removed {
        if let Some((used, budget)) = card_memory(&lines).filter(|(u, b)| u >= b) {
            return Some(Reading::new(
                Cause::OutOfMemory,
                format!(
                    "The driver removed the card from the game with its own memory full: {used} MB in use \
                     of a budget of {budget} MB."
                ),
            ));
        }
        if let Some(r) = stale() {
            return Some(r);
        }
        let how = match removed_reason(&failures).or(code) {
            Some(DEVICE_HUNG) => "the card hung (0x887A0006)",
            Some(DEVICE_RESET) => "the card was reset (0x887A0007)",
            _ => "device removed (0x887A0005)",
        };
        return Some(Reading::new(
            Cause::DeviceRemoved,
            format!("The driver took the card from the game: {how}."),
        ));
    }
    if lines
        .iter()
        .any(|l| l.contains("larp: panic on thread") || l.contains("larp: unhandled exception"))
    {
        return Some(Reading::new(Cause::Crash, crash_words(e.code)));
    }
    if e.code == Some(UNSUPPORTED_GPU) {
        let line = lines.iter().rev().find(|l| l.contains("unsupported GPU"));
        return Some(Reading {
            help: Some(
                "This card lacks a feature larp needs; nothing in the settings changes that."
                    .into(),
            ),
            ..Reading::new(
                Cause::StartFailed,
                line.map_or(
                    "The card lacks a feature larp needs (exit 78).".into(),
                    |l| sentence(l),
                ),
            )
        });
    }
    if let Some(error) = crate::run::setup_error(&e.lines.join("\n")) {
        return Some(Reading::new(Cause::StartFailed, sentence(&error)));
    }
    if lines
        .iter()
        .any(|l| l.contains("shader cache: cannot be opened"))
    {
        return Some(Reading::new(
            Cause::Cache,
            "The game ended with an error, and the shader cache could not be opened in this run.",
        ));
    }
    if code == Some(NOT_RESPONDING) {
        return Some(Reading::new(
            Cause::Hang,
            "Windows ended larp.exe after it stopped responding (0xCFFFFFFF): a hang, not a crash.",
        ));
    }
    Some(Reading::new(Cause::Crash, crash_words(e.code)))
}

/// A crash whose larp build or driver is not the last clean run's, and
/// whose cache was not already set aside for them.
fn stale_cache(e: &Ended) -> Option<Reading> {
    let now = e.versions.as_deref()?;
    if e.clean.is_empty()
        || now == e.clean
        || e.fixes
            .iter()
            .any(|f| f.knob == Knob::Cache && f.from == now)
    {
        return None;
    }
    Some(Reading::new(
        Cause::Cache,
        format!(
            "The graphics card failed in the first run since larp or the driver changed (now {now}; the \
             last run that ended well had {}). Shaders kept from before can do that.",
            e.clean
        ),
    ))
}

fn crash_words(code: Option<i32>) -> String {
    match code {
        Some(c) => format!("larp.exe ended with exit code {c} ({:#010X}).", c as u32),
        None => "larp.exe ended without an exit code.".into(),
    }
}

/// A log line as a sentence: its time, level and target left off, a
/// capital first and a full stop last.
fn sentence(line: &str) -> String {
    let text = line
        .split_once(": ")
        .filter(|(head, _)| {
            head.contains("ERROR") || head.contains("WARN") || head.contains("INFO")
        })
        .map_or(line, |(_, rest)| rest)
        .trim();
    let mut chars = text.chars();
    let mut out: String = chars
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    out.extend(chars.take(239));
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// A line that tells of the failure that ended the run, not of one handled.
fn failure_line(l: &str) -> bool {
    let l = l.trim_start();
    l.contains("host GPU failure")
        || l.contains(" ERROR ")
        || l.starts_with("ERROR")
        || l.starts_with("larp: ")
}

/// The module the run's unhandled exception was in, lower case.
fn crashed_in(lines: &[&str]) -> Option<String> {
    let line = lines
        .iter()
        .rev()
        .find(|l| l.contains("larp: unhandled exception"))?;
    let at = &line[line.find(" at ")? + 4..];
    let module = at.split('+').next()?.trim();
    (!module.is_empty() && module.contains('.')).then(|| module.to_ascii_lowercase())
}

/// The removal reason's code in `; device removed: <text> (0x887A0006)`.
fn removed_reason(failures: &[&str]) -> Option<u32> {
    failures.iter().rev().find_map(|l| {
        let rest = &l[l.find("device removed: ")?..];
        let open = rest.find("(0x").or_else(|| rest.find("(0X"))? + 3;
        let hex: String = rest[open..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        u32::from_str_radix(&hex, 16).ok()
    })
}

/// The last `card memory, the system's count` line: the card's own memory
/// in use and its budget, in MB (`larp_gpu::host::card_memory_line`).
fn card_memory(lines: &[&str]) -> Option<(u64, u64)> {
    const IN_USE: &str = "the card's own in use ";
    const BUDGET: &str = " MB of a budget of ";
    lines.iter().rev().find_map(|l| {
        if !l.contains("card memory, the system's count") {
            return None;
        }
        let rest = &l[l.find(IN_USE)? + IN_USE.len()..];
        let (used, rest) = rest.split_once(BUDGET)?;
        let budget: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some((used.trim().parse().ok()?, budget.parse().ok()?))
    })
}

/// A known end of the title: the crash report's `what helps:` line, which
/// ends with the place, `(docs/troubleshooting-and-crashes.md, +0x2473e88)`.
fn known_end(lines: &[&str]) -> Option<Reading> {
    const HELPS: &str = "what helps: ";
    const DOCS: &str = " (docs/troubleshooting-and-crashes.md, +0x";
    let line = lines
        .iter()
        .rev()
        .find(|l| l.contains(HELPS) && l.contains(DOCS))?;
    let start = line.find(HELPS)? + HELPS.len();
    let docs = line.rfind(DOCS)?;
    let help = line.get(start..docs)?.trim();
    let hex: String = line[docs + DOCS.len()..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    let rva = u32::from_str_radix(&hex, 16).ok()?;
    let cause = match rva {
        0x2473e88 => Cause::RenderTargets,
        0x247af2d => Cause::ResolutionPool,
        0x2219650 => Cause::NativeSeriesS,
        0x2279daa => Cause::Streaming,
        0x2215c35 | 0x23cf683 => Cause::Watchdog,
        0x3e42541 | 0x2237178 | 0x2237320 | 0x1ce6e13 | 0x29defb1 => Cause::GameFiles,
        0x4dcbc9d => Cause::AudioDevice,
        _ => Cause::Crash,
    };
    let known = lines
        .iter()
        .rev()
        .find_map(|l| l.split_once("known cause: ").map(|(_, c)| c.trim()));
    let what = match known {
        Some(c) => format!(
            "The crash report names the cause: {}.",
            c.trim_end_matches('.')
        ),
        None => format!("The crash report names a known place in the game (+{rva:#x})."),
    };
    let mut help = help.trim_end_matches('.').to_owned();
    if let Some(first) = help.get(..1) {
        help = first.to_ascii_uppercase() + &help[1..];
    }
    help.push('.');
    Some(Reading {
        help: Some(help),
        ..Reading::new(cause, what)
    })
}

/// A clean run's figures: compiles, a card at its limit, uneven frames.
fn read_figures(e: &Ended) -> Option<Reading> {
    let run = e.latest?;
    if e.seconds < MIN_SECONDS || run.timing_run() {
        return None;
    }
    let r = &run.report;
    if run.compile_run() {
        let n = crate::fmt::count(r.compiled.unwrap_or(0));
        return Some(if e.previous.is_some_and(Run::compile_run) {
            Reading::new(
                Cause::CompileHitches,
                format!("This run compiled {n} shaders, and the run before it compiled as many."),
            )
        } else {
            Reading::new(
                Cause::FirstCompiles,
                format!("This run compiled {n} shaders; their compiles were its hitches."),
            )
        });
    }
    // Figures that are not numbers say nothing.
    if run.switches.is_empty() || !r.average_fps.is_finite() || r.average_fps <= 0.0 {
        return None;
    }
    let cap = run
        .switch("frame_rate")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&c| c > 0);
    let shown = r
        .on_screen_fps
        .filter(|f| f.is_finite())
        .unwrap_or(r.average_fps);
    if let Some(words) = uneven(run, cap.is_some()) {
        return Some(Reading::new(Cause::Pacing, words));
    }
    let target = cap.map_or(MADE_FOR_FPS, f64::from);
    let limit = r.card_at_limit.unwrap_or(0.0);
    if limit >= CARD_HELD && shown < advice::AT_CAP * target {
        let against = match cap {
            Some(c) => format!("the {c} fps cap"),
            None => "the 60 fps the game was made for".into(),
        };
        return Some(Reading::new(
            Cause::CardLimit,
            format!(
                "The card was at its limit in {limit:.0}% of the run's seconds, and about {shown:.0} fps \
                 reached the screen against {against}."
            ),
        ));
    }
    None
}

/// Uneven frames, by the Runs page's own rules (`advice`): generated
/// pictures left out, or long frames standing out at a cap.
fn uneven(run: &Run, capped: bool) -> Option<String> {
    let r: &FrameReport = &run.report;
    if advice::generating(run) == Some(true)
        && let Some(shown) = r.on_screen_fps
        && shown < advice::SHOWN_EACH * r.average_fps
    {
        return Some(format!(
            "With frame generation about {shown:.0} pictures a second reached the screen for the game's \
             {:.1} fps: generated pictures were left out.",
            r.average_fps
        ));
    }
    if capped && advice::stutters(r) {
        return Some(format!(
            "The 1% low was {:.1} fps against a {:.1} fps average, and the longest 1% of frames took \
             {:.2} ms or more.",
            r.low1_fps, r.average_fps, r.p99_ms
        ));
    }
    None
}

/// The larp build and driver a run's output names (its header:
/// `larp           build v1.3.0-amd (AMD build), commit ...` and `gpu ...,
/// driver 32.0.21001.9005, ...`), as `v1.3.0-amd, driver 32.0.21001.9005`.
/// Both or none.
pub fn versions<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let (mut build, mut driver) = (None, None);
    for line in lines {
        let l = line.trim_start();
        if build.is_none()
            && let Some(rest) = l.strip_prefix("larp ")
            && let Some(rest) = rest.trim_start().strip_prefix("build ")
        {
            build = rest.split_whitespace().next().map(str::to_owned);
        }
        if driver.is_none()
            && l.starts_with("gpu ")
            && let Some(at) = l.find(", driver ")
        {
            let v: String = l[at + ", driver ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !v.is_empty() {
                driver = Some(v);
            }
        }
        if build.is_some() && driver.is_some() {
            break;
        }
    }
    Some(format!("{}, driver {}", build?, driver?))
}

// -------------------------------------------------------------- rungs ---

/// A rung of a ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// `LARP_TEXTURE_DETAIL=1`: textures one level down.
    TextureDetail,
    /// Render size one step faster (`advice::faster_render_size`).
    RenderSize,
    /// Render size off Native, to Quality.
    NotNative,
    /// Frame generation 2x where it was off.
    FrameGeneration,
    /// Even frame pacing on.
    EvenPacing,
    /// Shader compile threads a level lower, where that is fewer on this PC;
    /// and once more.
    FewerThreads,
    FewerThreadsAgain,
    /// The Series S console profile ("Series S (8-12 GB cards)": smaller
    /// heaps and ray-tracing pools than Series X, the guide's section 2A).
    SeriesS,
    /// The Series X profile, on a card with its memory.
    SeriesX,
    /// The launcher's resolution back to the game's default.
    GameResolution,
    /// `LARP_PIPELINE_WAIT_MS=8`.
    PipelineWait,
    /// The cache renamed aside (never deleted).
    CacheAside,
}

const STEPS: &[(Step, &str)] = &[
    (Step::TextureDetail, "texture-detail"),
    (Step::RenderSize, "render-size"),
    (Step::NotNative, "not-native"),
    (Step::FrameGeneration, "frame-generation"),
    (Step::EvenPacing, "even-pacing"),
    (Step::FewerThreads, "fewer-threads"),
    (Step::FewerThreadsAgain, "fewer-threads-again"),
    (Step::SeriesS, "series-s"),
    (Step::SeriesX, "series-x"),
    (Step::GameResolution, "game-resolution"),
    (Step::PipelineWait, "pipeline-wait"),
    (Step::CacheAside, "cache-aside"),
];

impl Step {
    fn key(self) -> &'static str {
        STEPS
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("", |(_, k)| k)
    }

    fn parse(key: &str) -> Option<Step> {
        STEPS.iter().find(|(_, k)| *k == key).map(|(s, _)| *s)
    }

    /// Why it helps, in a sentence.
    pub fn why(self) -> &'static str {
        match self {
            Step::TextureDetail => {
                "Each level down takes about three quarters off the nearest textures' memory on the card."
            }
            Step::RenderSize | Step::NotNative => {
                "The card draws fewer pixels and the upscaler makes up the rest, so the picture is a little \
                 softer."
            }
            Step::FrameGeneration => {
                "A generated picture goes between each of the game's own, so more reach the screen."
            }
            Step::EvenPacing => {
                "Each frame starts at least one frame interval after the last, so a late frame is not \
                 followed by a rushed one."
            }
            Step::FewerThreads | Step::FewerThreadsAgain => {
                "Fewer shaders compile at once: AMD's compiler crashes under heavy parallel load. The first \
                 start after a change compiles a little slower."
            }
            Step::SeriesS => {
                "The Series S profile uses smaller memory pools than Series X: the guide's first step on AMD \
                 and lower-memory cards."
            }
            Step::SeriesX => {
                "Native render size fits the Series X profile, which this card has the memory for."
            }
            Step::GameResolution => "The game picks a size it has screen buffers for.",
            Step::PipelineWait => {
                "A shader still being made gets up to 8 ms of a frame; past that, its object skips that \
                 one frame instead of the whole frame waiting. Fewer hitches while driving."
            }
            Step::CacheAside => {
                "The shaders kept from before are set aside, not deleted. The next start compiles them \
                 again, which takes several minutes."
            }
        }
    }
}

/// The PC, as the rungs need it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pc {
    pub amd: bool,
    pub vendor: Option<u32>,
    /// The card's own memory in MB (none: not known).
    pub vram_mb: Option<u64>,
    pub logical: usize,
}

impl Pc {
    /// A card the launcher's console list puts under Series S (8-12 GB).
    fn low_memory(&self) -> bool {
        self.vram_mb.is_some_and(|mb| mb < gpu::SERIES_X_FROM_MB)
    }
}

/// What a fix changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Knob {
    /// The Graphics page's settings.
    RenderSize,
    FrameGeneration,
    EvenPacing,
    CompileThreads,
    Console,
    Resolution,
    /// A line of the Tools page's extra variables.
    Var(&'static str),
    /// The cache folder.
    Cache,
}

impl Knob {
    fn key(&self) -> String {
        match self {
            Knob::RenderSize => "upscaler_scale".into(),
            Knob::FrameGeneration => "frame_generation".into(),
            Knob::EvenPacing => "even_pacing".into(),
            Knob::CompileThreads => "compile_threads".into(),
            Knob::Console => "console".into(),
            Knob::Resolution => "resolution".into(),
            Knob::Var(v) => format!("env:{v}"),
            Knob::Cache => "cache".into(),
        }
    }

    fn parse(key: &str) -> Option<Knob> {
        Some(match key {
            "upscaler_scale" => Knob::RenderSize,
            "frame_generation" => Knob::FrameGeneration,
            "even_pacing" => Knob::EvenPacing,
            "compile_threads" => Knob::CompileThreads,
            "console" => Knob::Console,
            "resolution" => Knob::Resolution,
            "cache" => Knob::Cache,
            _ => {
                let name = key.strip_prefix("env:")?;
                Knob::Var(VARS.iter().find(|v| **v == name)?)
            }
        })
    }

    /// Its value in `s` (`on`/`off` for a switch; empty: unset).
    pub fn get(&self, s: &Settings) -> String {
        match self {
            Knob::RenderSize => s.upscaler_scale.clone(),
            Knob::FrameGeneration => s.frame_generation.clone(),
            Knob::EvenPacing => if s.even_pacing { "on" } else { "off" }.into(),
            Knob::CompileThreads => s.compile_threads.clone(),
            Knob::Console => s.console.clone(),
            Knob::Resolution => s.resolution.clone(),
            Knob::Var(v) => line_value(&s.extra_env, v).unwrap_or_default(),
            Knob::Cache => String::new(),
        }
    }

    /// Sets it as its page's control does; a value its control does not
    /// offer is left alone.
    fn set(&self, s: &mut Settings, value: &str) {
        let pick = |choices: &[config::Choice], field: &mut String| {
            if choices.iter().any(|c| c.0 == value) {
                *field = value.to_owned();
            }
        };
        match self {
            Knob::RenderSize => pick(config::UPSCALER_SCALES, &mut s.upscaler_scale),
            Knob::FrameGeneration => pick(config::FRAME_GENERATIONS, &mut s.frame_generation),
            Knob::EvenPacing => s.even_pacing = value == "on",
            Knob::CompileThreads => pick(config::COMPILE_THREADS, &mut s.compile_threads),
            Knob::Console => pick(config::CONSOLES, &mut s.console),
            Knob::Resolution => pick(config::RESOLUTIONS, &mut s.resolution),
            Knob::Var(v) => set_line(&mut s.extra_env, v, value),
            Knob::Cache => {}
        }
    }

    /// Its name, as the notice says it.
    pub fn label(&self) -> &'static str {
        match self {
            Knob::RenderSize => "Render size",
            Knob::FrameGeneration => "Frame generation",
            Knob::EvenPacing => "Even frame pacing",
            Knob::CompileThreads => "Shader compile threads",
            Knob::Console => "Console",
            Knob::Resolution => "Resolution",
            Knob::Var(TEXTURE_DETAIL) => "Texture detail",
            Knob::Var(PIPELINE_WAIT) => "Pipeline wait",
            Knob::Var(_) => "Extra variable",
            Knob::Cache => "Shader cache",
        }
    }

    /// A value, as the notice says it.
    pub fn words(&self, value: &str) -> String {
        match self {
            Knob::RenderSize | Knob::FrameGeneration if value.is_empty() => {
                "the F10 menu's choice".into()
            }
            Knob::RenderSize => config::label(config::UPSCALER_SCALES, value),
            Knob::FrameGeneration | Knob::EvenPacing => value.into(),
            Knob::CompileThreads => config::label(config::COMPILE_THREADS, value),
            Knob::Console => runs::words("console", value),
            Knob::Resolution => config::label(config::RESOLUTIONS, value),
            Knob::Var(TEXTURE_DETAIL) => match value {
                "" | "0" | "full" => "full".into(),
                "1" => "1 level down".into(),
                "2" => "2 levels down".into(),
                v => v.into(),
            },
            Knob::Var(PIPELINE_WAIT) => match value {
                "" | "0" => "off".into(),
                v => format!("{v} ms"),
            },
            Knob::Var(_) | Knob::Cache => value.into(),
        }
    }
}

/// The value of the last extra line naming `var` (none: no line).
fn line_value(extra: &str, var: &str) -> Option<String> {
    config::extra_vars(extra)
        .into_iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case(var))
        .map(|(_, v)| v)
}

/// Whether a line is `var=...` (not a comment).
fn names(line: &str, var: &str) -> bool {
    let l = line.trim();
    !l.starts_with('#')
        && l.split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(var))
}

/// Sets `var` among the extra lines: its last line's value, a new line, or
/// (empty) no line.
fn set_line(extra: &mut String, var: &str, value: &str) {
    let mut lines: Vec<String> = extra.lines().map(str::to_owned).collect();
    if value.is_empty() {
        lines.retain(|l| !names(l, var));
    } else if let Some(l) = lines.iter_mut().rev().find(|l| names(l, var)) {
        let name = l.split_once('=').map_or(var, |(k, _)| k.trim()).to_owned();
        *l = format!("{name}={value}");
    } else {
        lines.push(format!("{var}={value}"));
    }
    *extra = lines.join("\n");
}

/// Shader compile workers a named level starts on a PC of `logical`
/// processors, as larp counts them (`larp_gpu::pipeline::make`,
/// `asked_workers` and `worker_count`): `low` a quarter (at least 1),
/// `medium` half (at least 2), `high` three quarters (2 to 24), `max` all
/// (2 to 32), and on AMD at most 8 (`AMD_WORKER_CAP`, larp #208).
/// Automatic counts by processors and memory, never more than `high`.
pub fn compile_workers(level: &str, logical: usize, amd: bool) -> usize {
    let n = match level {
        "low" => (logical / 4).max(1),
        "medium" => (logical / 2).max(2),
        "max" => logical.clamp(2, 32),
        _ => (logical * 3 / 4).clamp(2, 24),
    };
    if amd { n.min(8) } else { n }
}

/// The next named level below `level` that starts fewer workers on this PC.
fn fewer_threads(level: &str, pc: &Pc) -> Option<&'static str> {
    const LEVELS: [&str; 4] = ["max", "high", "medium", "low"];
    let now = compile_workers(level, pc.logical, pc.amd);
    let below = LEVELS.iter().position(|l| *l == level).map_or(2, |i| i + 1);
    LEVELS[below..]
        .iter()
        .find(|l| compile_workers(l, pc.logical, pc.amd) < now)
        .copied()
}

// -------------------------------------------------------------- fixes ---

/// A change Autopilot made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// When, in seconds since 1970.
    pub at: u64,
    pub cause: Cause,
    pub step: Step,
    pub knob: Knob,
    /// The value before and after. For the cache: the larp build and driver
    /// it was set aside under, and `aside`.
    pub from: String,
    pub to: String,
    /// Undone since (it still counts as tried).
    pub undone: bool,
}

/// A value as a line keeps it: no `|` and no line break.
fn clean(v: &str) -> String {
    v.chars()
        .filter(|c| *c != '|' && *c != '\n' && *c != '\r')
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Fix {
    /// The fix as `launcher.ini` keeps it: `key=value` pairs apart by `|`.
    pub fn to_line(&self) -> String {
        format!(
            "at={}|cause={}|step={}|knob={}|from={}|to={}|undone={}",
            self.at,
            self.cause.key(),
            self.step.key(),
            self.knob.key(),
            clean(&self.from),
            clean(&self.to),
            u8::from(self.undone)
        )
    }

    /// A line [`Fix::to_line`] wrote; none for one this build cannot read.
    pub fn parse_line(line: &str) -> Option<Fix> {
        let mut fix = Fix {
            at: 0,
            cause: Cause::Crash,
            step: Step::CacheAside,
            knob: Knob::Cache,
            from: String::new(),
            to: String::new(),
            undone: false,
        };
        let (mut cause, mut step, mut knob) = (false, false, false);
        for part in line.split('|') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            match k.trim() {
                "at" => fix.at = v.trim().parse().ok()?,
                "cause" => (fix.cause, cause) = (Cause::parse(v.trim())?, true),
                "step" => (fix.step, step) = (Step::parse(v.trim())?, true),
                "knob" => (fix.knob, knob) = (Knob::parse(v.trim())?, true),
                "from" => fix.from = v.trim().to_owned(),
                "to" => fix.to = v.trim().to_owned(),
                "undone" => fix.undone = v.trim() == "1",
                _ => {}
            }
        }
        (cause && step && knob).then_some(fix)
    }

    /// Sets it in `s` (the cache is set aside by [`set_aside`]).
    pub fn apply(&self, s: &mut Settings) {
        self.knob.set(s, &self.to);
    }

    /// Puts back the value before it (the cache by [`put_back`]).
    pub fn undo(&self, s: &mut Settings) {
        self.knob.set(s, &self.from);
    }

    /// What changed, in a sentence: `Console from Auto to Series S.`
    pub fn change(&self) -> String {
        match self.knob {
            Knob::Cache => {
                "Shader cache set aside: the next start compiles the shaders again.".into()
            }
            _ => format!(
                "{} from {} to {}.",
                self.knob.label(),
                self.knob.words(&self.from),
                self.knob.words(&self.to)
            ),
        }
    }

    /// What its undo did, in a sentence.
    pub fn undone_words(&self) -> String {
        match self.knob {
            Knob::Cache => "The shader cache from before is back in place.".into(),
            _ => format!(
                "{} is {} again.",
                self.knob.label(),
                self.knob.words(&self.from)
            ),
        }
    }
}

/// Keeps `fix` with the others, the oldest going past [`KEPT`].
pub fn keep(fixes: &mut Vec<Fix>, fix: Fix) {
    fixes.push(fix);
    let extra = fixes.len().saturating_sub(KEPT);
    fixes.drain(..extra);
}

/// Whether the fix at `i` can be undone: not undone yet, the latest of its
/// knob not undone (an older one would undo the newer too), and for the
/// cache, its copy still aside.
pub fn undoable(fixes: &[Fix], i: usize, aside_exists: bool) -> bool {
    let Some(fix) = fixes.get(i) else {
        return false;
    };
    !fix.undone
        && !fixes[i + 1..]
            .iter()
            .any(|f| !f.undone && f.knob == fix.knob)
        && (fix.knob != Knob::Cache || aside_exists)
}

/// What Autopilot does about a reading.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// One change: offered (made by Apply, [`ready`]), or made at once when
    /// the player lets Autopilot make its changes by itself.
    Change(Fix),
    /// Nothing to change for this cause: what helps is in the reading or the
    /// cause.
    NoFix,
    /// The cause came back with its ladder used up: the fixes tried.
    LadderEnd(Vec<Fix>),
    /// Nothing worth a word.
    Quiet,
}

/// What the rungs read: the settings, the switches the run started with,
/// the PC, and whether there is a cache to set aside.
pub struct Context<'a> {
    pub settings: &'a Settings,
    pub switches: &'a [(String, String)],
    pub pc: Pc,
    pub cache_present: bool,
    /// The run's larp build and driver ([`versions`]).
    pub versions: Option<&'a str>,
}

impl Context<'_> {
    /// A setting's value: the launcher's own, else what the run started with.
    fn current(&self, own: &str, switch: &str) -> String {
        if own.is_empty() {
            self.switches
                .iter()
                .find(|(k, _)| k == switch)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        } else {
            own.to_owned()
        }
    }

    /// A line of the player's own names `var`: it wins over the launcher's.
    fn overridden(&self, var: &str) -> bool {
        line_value(&self.settings.extra_env, var).is_some()
    }
}

/// The change `step` makes now (knob, from, to); none when it is in effect
/// already, overridden, or not for this PC.
fn plan(step: Step, cx: &Context, fixes: &[Fix]) -> Option<(Knob, String, String)> {
    let s = cx.settings;
    let own_upscaler = cx.current(&s.upscaler, "upscaler") == "off";
    let setting = |knob: Knob, to: &str| {
        let from = knob.get(s);
        (from != to).then(|| (knob, from, to.to_owned()))
    };
    match step {
        Step::TextureDetail => var_rung(cx, fixes, TEXTURE_DETAIL, "1", |v| {
            matches!(v, "1" | "2" | "1 level down" | "2 levels down")
        }),
        Step::PipelineWait => {
            let on = cx.current("", "pipeline_wait");
            if !on.is_empty() && on != "0" && on != "off" {
                return None;
            }
            var_rung(cx, fixes, PIPELINE_WAIT, PIPELINE_WAIT_MS, |v| {
                v.parse::<u32>().is_ok_and(|n| n > 0)
            })
        }
        Step::RenderSize | Step::NotNative => {
            if own_upscaler || cx.overridden("LARP_UPSCALER_SCALE") {
                return None;
            }
            let now = cx.current(&s.upscaler_scale, "upscaler_scale");
            let to = match step {
                Step::NotNative => (now == "native").then_some("quality")?,
                _ => advice::faster_render_size(&now)?,
            };
            setting(Knob::RenderSize, to)
        }
        Step::FrameGeneration => {
            let now = cx.current(&s.frame_generation, "frame_generation");
            if own_upscaler || now != "off" || cx.overridden("LARP_FRAME_GENERATION") {
                return None;
            }
            setting(Knob::FrameGeneration, "2x")
        }
        Step::EvenPacing => {
            let on = s.even_pacing || cx.current("", "even_pacing") == "on";
            if on || cx.overridden("LARP_EVEN_PACING") {
                return None;
            }
            setting(Knob::EvenPacing, "on")
        }
        Step::FewerThreads | Step::FewerThreadsAgain => {
            if cx.overridden("LARP_PRELOAD_THREADS") || cx.overridden("LARP_PRELOAD_CPU") {
                return None;
            }
            setting(
                Knob::CompileThreads,
                fewer_threads(&s.compile_threads, &cx.pc)?,
            )
        }
        Step::SeriesS => {
            let now = cx.current(&s.console, "console");
            if now == "series-s" || !(cx.pc.amd || cx.pc.low_memory()) {
                return None;
            }
            setting(Knob::Console, "series-s")
        }
        Step::SeriesX => {
            let now = cx.current(&s.console, "console");
            if now == "series-x" || cx.pc.vram_mb.is_none_or(|mb| mb < gpu::SERIES_X_FROM_MB) {
                return None;
            }
            setting(Knob::Console, "series-x")
        }
        Step::GameResolution => {
            if cx.overridden("LARP_RESOLUTION") {
                return None;
            }
            setting(Knob::Resolution, "")
        }
        Step::CacheAside => cx.cache_present.then(|| {
            (
                Knob::Cache,
                cx.versions.unwrap_or_default().to_owned(),
                "aside".to_owned(),
            )
        }),
    }
}

/// A rung that writes `var=to` as an extra line: none when the value in
/// effect is there already (`done`), or a line of the player's own names it
/// (one Autopilot did not write).
fn var_rung(
    cx: &Context,
    fixes: &[Fix],
    var: &'static str,
    to: &str,
    done: impl Fn(&str) -> bool,
) -> Option<(Knob, String, String)> {
    let knob = Knob::Var(var);
    let now = line_value(&cx.settings.extra_env, var);
    if let Some(v) = &now {
        let ours = fixes
            .iter()
            .rev()
            .find(|f| f.knob == knob && !f.undone)
            .is_some_and(|f| f.to == *v);
        if done(v) || !ours {
            return None;
        }
    }
    Some((knob, now.unwrap_or_default(), to.to_owned()))
}

/// What to do about `reading`: the next rung of its cause's ladder not yet
/// tried for it and not in effect; else that the ladder is used up (when it
/// was tried for this cause before), or that there is nothing to change.
pub fn decide(reading: &Reading, fixes: &[Fix], cx: &Context, now: u64) -> Outcome {
    let cause = reading.cause;
    let tried: Vec<Fix> = fixes.iter().filter(|f| f.cause == cause).cloned().collect();
    for &step in cause.ladder(&cx.pc) {
        if tried.iter().any(|f| f.step == step) {
            continue;
        }
        if let Some((knob, from, to)) = plan(step, cx, fixes) {
            return Outcome::Change(Fix {
                at: now,
                cause,
                step,
                knob,
                from,
                to,
                undone: false,
            });
        }
    }
    match (tried.is_empty(), cause.is_crash()) {
        (false, _) => Outcome::LadderEnd(tried),
        (true, true) => Outcome::NoFix,
        // A clean run's cause with nothing to change: no word, but the
        // first compiles are said once, so the next run's step is expected.
        (true, false) if cause == Cause::FirstCompiles => Outcome::NoFix,
        (true, false) => Outcome::Quiet,
    }
}

/// An offered fix, ready to make now: planned again against the settings as
/// they are (the player may have changed them since it was offered), so its
/// `from` is the exact value Undo puts back. None when its step was tried for
/// the cause since, or it would no longer make the change offered.
pub fn ready(offered: &Fix, fixes: &[Fix], cx: &Context, now: u64) -> Option<Fix> {
    if fixes
        .iter()
        .any(|f| f.cause == offered.cause && f.step == offered.step)
    {
        return None;
    }
    let (knob, from, to) = plan(offered.step, cx, fixes)?;
    (knob == offered.knob && to == offered.to).then(|| Fix {
        at: now,
        from,
        undone: false,
        ..offered.clone()
    })
}

/// What helps next, for the notice.
pub fn help(reading: &Reading, pc: &Pc) -> String {
    reading
        .help
        .clone()
        .unwrap_or_else(|| reading.cause.help(pc).to_owned())
}

// -------------------------------------------------------------- cache ---

/// The cache's copy set aside: beside it, on the same volume.
pub fn aside_of(cache: &Path) -> PathBuf {
    let name = cache
        .file_name()
        .map_or_else(|| "cache".into(), |n| n.to_string_lossy().into_owned());
    cache.with_file_name(format!("{name}.aside"))
}

/// Renames the cache aside (instant on one volume; nothing is deleted).
/// An older copy aside is renamed out of the way first and given back, for
/// the caller to delete on a thread of its own, so at most one copy stays
/// aside.
pub fn set_aside(cache: &Path, stamp: u64) -> std::io::Result<Option<PathBuf>> {
    if !cache.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no cache folder",
        ));
    }
    let aside = aside_of(cache);
    let old = aside
        .exists()
        .then(|| aside.with_file_name(format!("{}.old-{stamp}", file_name(&aside))));
    if let Some(old) = &old {
        std::fs::rename(&aside, old)?;
    }
    if let Err(e) = std::fs::rename(cache, &aside) {
        // Put the older copy back as it was.
        if let Some(old) = &old {
            let _ = std::fs::rename(old, &aside);
        }
        return Err(e);
    }
    Ok(old)
}

/// Undoes [`set_aside`]: the copy aside goes back in place, and the cache
/// made since (if any) goes aside in its stead.
pub fn put_back(cache: &Path, stamp: u64) -> std::io::Result<()> {
    let aside = aside_of(cache);
    if !aside.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no cache set aside",
        ));
    }
    if !cache.exists() {
        return std::fs::rename(&aside, cache);
    }
    let swap = cache.with_file_name(format!("{}.swap-{stamp}", file_name(cache)));
    std::fs::rename(cache, &swap)?;
    if let Err(e) = std::fs::rename(&aside, cache) {
        let _ = std::fs::rename(&swap, cache);
        return Err(e);
    }
    std::fs::rename(&swap, &aside)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::COMPILE_RUN;

    /// A log's lines, each written after a `|` margin.
    fn lines(text: &str) -> Vec<String> {
        text.lines()
            .map(|l| {
                let l = l.trim_start();
                l.strip_prefix('|').unwrap_or(l).to_owned()
            })
            .collect()
    }

    fn crash(code: i32, text: &str) -> Option<Reading> {
        crash_with(code, text, None, "")
    }

    fn crash_with(code: i32, text: &str, versions: Option<&str>, clean: &str) -> Option<Reading> {
        crash_after(code, text, versions, clean, &[])
    }

    fn crash_after(
        code: i32,
        text: &str,
        versions: Option<&str>,
        clean: &str,
        fixes: &[Fix],
    ) -> Option<Reading> {
        let lines = lines(text);
        read(&Ended {
            code: Some(code),
            stopped: false,
            lines: &lines,
            seconds: 900,
            latest: None,
            previous: None,
            versions: versions.map(str::to_owned),
            clean,
            fixes,
        })
    }

    fn cause(r: Option<Reading>) -> Cause {
        r.expect("a reading").cause
    }

    /// Exit codes as `ExitStatus::code` gives them.
    const REMOVED: i32 = 0x887A_0005_u32 as i32;
    const ACCESS: i32 = 0xC000_0005_u32 as i32;

    const HEADER: &str = "\
        |larp           build v1.3.0-amd (AMD build), commit 0123456789ab
        |os             Windows 10.0 build 26100
        |cpu            AMD Ryzen 7 7700X 8-Core Processor, 16 logical processors
        |gpu            AMD Radeon RX 9070 (vendor 0x1002, device 0x7550), driver 32.0.21001.9005, 16304 MB of its own memory";

    const REMOVED_TAIL: &str = "\
        |2026-12-10T21:14:03.120Z  INFO larp_gpu::host: frame 41230: 16.6 ms
        |  card memory, the system's count: the card's own in use 9012 MB of a budget of 15100 MB, the PC's shared with the card in use 312 MB of 15000 MB
        |2026-12-10T21:14:05.877Z ERROR larp_gpu::host: host GPU device removed after a submission of 3 lists
        |larp: host GPU failure: host GPU device removed after a submission of 3 lists; device removed: The GPU will not respond to more commands, most likely because some other application submitted invalid commands. (0x887A0006)";

    #[test]
    fn a_device_removal_is_named_with_its_reason() {
        let r = crash(REMOVED, &format!("{HEADER}\n{REMOVED_TAIL}")).unwrap();
        assert_eq!(r.cause, Cause::DeviceRemoved);
        assert_eq!(
            r.what,
            "The driver took the card from the game: the card hung (0x887A0006)."
        );
        // The exit code alone says it too.
        assert_eq!(
            cause(crash(REMOVED, "larp.exe ended")),
            Cause::DeviceRemoved
        );
    }

    #[test]
    fn full_card_memory_or_e_outofmemory_is_out_of_memory() {
        let full = REMOVED_TAIL.replace(
            "in use 9012 MB of a budget of 15100",
            "in use 15388 MB of a budget of 15100",
        );
        let r = crash(REMOVED, &full).unwrap();
        assert_eq!(r.cause, Cause::OutOfMemory);
        assert!(
            r.what.contains("15388 MB in use of a budget of 15100 MB"),
            "{}",
            r.what
        );
        let oom = "\
            |2026-12-10T21:14:05.877Z ERROR larp_gpu::host: placed resource refused
            |larp: host GPU failure: a committed resource for the title's stream pool was refused: Not enough memory resources are available to complete this operation. (0x8007000E)";
        assert_eq!(cause(crash(REMOVED, oom)), Cause::OutOfMemory);
        // A refusal that was handled (a warning) is not the end.
        let handled = "2026-12-10T21:00:00.000Z  WARN larp_gpu::cardmem: an allocation was refused (0x8007000E), retried smaller";
        assert_eq!(cause(crash(ACCESS, handled)), Cause::Crash);
    }

    #[test]
    fn the_compiler_is_named_before_the_device_removal_it_ends_with() {
        let fatal = "\
            |2026-12-10T21:02:11.004Z ERROR larp_gpu::pipeline::make: the driver's compiler crashed making a pipeline: it is left out, the worker is replaced (larp #208; LARP_COMPILER_GUARD=0: not caught)
            |larp: host GPU failure: pipelines: none created in 20 s since the driver's compiler crashed, with 3 in the making: the driver is stuck where the crash left it.";
        assert_eq!(cause(crash(REMOVED, fatal)), Cause::CompilerCrash);
        let unguarded = "larp: unhandled exception 0xc0000005 at amdxc64.dll+0x1c3f2a0 (read 0x0: nothing mapped there)";
        assert_eq!(cause(crash(ACCESS, unguarded)), Cause::CompilerCrash);
        // One caught crash, then another end: that end names the run.
        let caught = "\
            |2026-12-10T21:02:11.004Z ERROR larp_gpu::pipeline::make: the driver's compiler crashed making a pipeline: it is left out, the worker is replaced (larp #208; LARP_COMPILER_GUARD=0: not caught)";
        let r = crash(REMOVED, &format!("{caught}\n{REMOVED_TAIL}"));
        assert_eq!(cause(r), Cause::DeviceRemoved);
    }

    #[test]
    fn a_crash_in_the_driver_after_an_update_points_at_the_cache() {
        let tail = "\
            |larp: first-chance exception 0xc0000005 at amdxc64.dll+0x88 (read 0x0)
            |larp: unhandled exception 0xc0000005 at amdxx64.dll+0x4f2a10 (read 0x18: nothing mapped there)
            |  #0  amdxx64.dll+0x4f2a10";
        let r = crash(ACCESS, tail).unwrap();
        assert_eq!(
            r.cause,
            Cause::DriverCrash,
            "the first-chance line is not the end"
        );
        assert_eq!(
            r.what,
            "The game ended inside the graphics driver (amdxx64.dll)."
        );
        let now = versions(lines(HEADER).iter().map(String::as_str));
        assert_eq!(now.as_deref(), Some("v1.3.0-amd, driver 32.0.21001.9005"));
        // The last clean run had another driver: the cache is the suspect.
        let r = crash_with(
            ACCESS,
            tail,
            now.as_deref(),
            "v1.3.0-amd, driver 32.0.15000.1000",
        )
        .unwrap();
        assert_eq!(r.cause, Cause::Cache);
        assert!(
            r.what
                .contains("the last run that ended well had v1.3.0-amd, driver 32.0.15000.1000")
        );
        // The same as the last clean run, or no clean run known: not the cache.
        assert_eq!(
            cause(crash_with(
                ACCESS,
                tail,
                now.as_deref(),
                now.as_deref().unwrap()
            )),
            Cause::DriverCrash
        );
        assert_eq!(
            cause(crash_with(REMOVED, REMOVED_TAIL, now.as_deref(), "")),
            Cause::DeviceRemoved
        );
        let older = "v1.2.9-amd, driver 32.0.21001.9005";
        assert_eq!(
            cause(crash_with(REMOVED, REMOVED_TAIL, now.as_deref(), older)),
            Cause::Cache
        );
        // Once the cache was set aside for this build and driver, the crash
        // is the device's again, and its own ladder goes on.
        let aside = Fix {
            at: 1,
            cause: Cause::Cache,
            step: Step::CacheAside,
            knob: Knob::Cache,
            from: now.clone().unwrap(),
            to: "aside".into(),
            undone: false,
        };
        let r = crash_after(REMOVED, REMOVED_TAIL, now.as_deref(), older, &[aside]);
        assert_eq!(cause(r), Cause::DeviceRemoved);
    }

    #[test]
    fn a_known_end_carries_the_crash_reports_own_words() {
        let tail = "\
            |larp: unhandled exception 0x80000003 at larp-image-1.0.2.1.dll+0x2473e88
            |  known cause: the title's render-target alias pool is full: the render targets it needs at one step (rax) are more than the pool holds (rcx)
            |  what helps: lower the render size (`upscaler_mode = quality` or `balanced`), or set the [untested] quality options in settings.ini back to `default` (docs/troubleshooting-and-crashes.md, +0x2473e88)
            |  rax 0x9 rbx 0x0";
        let r = crash(0x8000_0003_u32 as i32, tail).unwrap();
        assert_eq!(r.cause, Cause::RenderTargets);
        assert!(r.what.starts_with(
            "The crash report names the cause: the title's render-target alias pool is full"
        ));
        assert_eq!(
            r.help.as_deref(),
            Some(
                "Lower the render size (`upscaler_mode = quality` or `balanced`), or set the [untested] quality \
                 options in settings.ini back to `default`."
            )
        );
        for (rva, want) in [
            ("2215c35", Cause::Watchdog),
            ("23cf683", Cause::Watchdog),
            ("2279daa", Cause::Streaming),
            ("247af2d", Cause::ResolutionPool),
            ("2219650", Cause::NativeSeriesS),
            ("1ce6e13", Cause::GameFiles),
            ("4dcbc9d", Cause::AudioDevice),
            ("1234567", Cause::Crash),
        ] {
            let line = format!(
                "  what helps: start again (docs/troubleshooting-and-crashes.md, +0x{rva})"
            );
            assert_eq!(cause(crash(0x8000_0003_u32 as i32, &line)), want, "{rva}");
        }
    }

    #[test]
    fn start_failures_missing_files_hangs_and_plain_crashes() {
        assert_eq!(cause(crash(0xC000_0135_u32 as i32, "")), Cause::MissingFile);
        let error = "\
            |Error: the D3D12 runtime could not be loaded
            |
            |Caused by:
            |    bin\\D3D12\\D3D12Core.dll is missing";
        let r = crash(1, error).unwrap();
        assert_eq!(r.cause, Cause::StartFailed);
        assert_eq!(
            r.what,
            "The D3D12 runtime could not be loaded: bin\\D3D12\\D3D12Core.dll is missing."
        );
        let unsupported = "2026-12-10T21:00:00.000Z ERROR larp_gpu::host: host device: unsupported GPU: it does not support SV_Barycentrics and mesh shaders (SM 6.6)";
        let r = crash(78, unsupported).unwrap();
        assert_eq!(r.cause, Cause::StartFailed);
        assert_eq!(
            r.what,
            "Host device: unsupported GPU: it does not support SV_Barycentrics and mesh shaders (SM 6.6)."
        );
        assert_eq!(cause(crash(0xCFFF_FFFF_u32 as i32, "")), Cause::Hang);
        let panic = "\
            |larp: panic on thread Some(\"main\"): index out of bounds
            |Error: title main thread panicked";
        assert_eq!(
            cause(crash(101, panic)),
            Cause::Crash,
            "a panic is a crash, not a failed start"
        );
        let r = crash(
            ACCESS,
            "larp: unhandled exception 0xc0000005 at larp-image-1.0.2.1.dll+0x56edab (read 0xe)",
        )
        .unwrap();
        assert_eq!(
            (r.cause, r.what.as_str()),
            (
                Cause::Crash,
                "larp.exe ended with exit code -1073741819 (0xC0000005)."
            )
        );
        let unopened = "\
            |2026-12-10T21:00:00.000Z  WARN larp_gpu::shader_cache: shader cache: cannot be opened, every shader is translated afresh error=Access is denied. (os error 5)";
        assert_eq!(cause(crash(1, unopened)), Cause::Cache);
    }

    fn run(average: f64, compiled: u64, limit: f64, switches: &[(&str, &str)]) -> Run {
        Run {
            number: 7,
            ended: 1_796_941_236,
            seconds: 1500,
            report: FrameReport {
                average_fps: average,
                p99_ms: 1000.0 / average * 1.4,
                low1_fps: average * 0.8,
                on_screen_fps: None,
                compiled: Some(compiled),
                card_busy: Some(90.0),
                card_at_limit: Some(limit),
            },
            switches: switches
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    const USUAL: &[(&str, &str)] = &[
        ("frame_rate", "120"),
        ("upscaler", "fsr"),
        ("upscaler_scale", "balanced"),
        ("frame_generation", "off"),
        ("even_pacing", "off"),
        ("console", "auto"),
        ("pipeline_wait", "0"),
        ("card_times", "off"),
    ];

    fn clean(latest: &Run, previous: Option<&Run>, seconds: u64) -> Option<Reading> {
        read(&Ended {
            code: Some(0),
            stopped: false,
            lines: &[],
            seconds,
            latest: Some(latest),
            previous,
            versions: None,
            clean: "",
            fixes: &[],
        })
    }

    #[test]
    fn clean_runs_are_read_by_their_figures() {
        // Nothing to say.
        let fine = run(117.0, 12, 10.0, USUAL);
        assert_eq!(clean(&fine, None, 1500), None);
        // The card at its limit, under the cap.
        let held = run(84.0, 12, 82.0, USUAL);
        let r = clean(&held, None, 1500).unwrap();
        assert_eq!(r.cause, Cause::CardLimit);
        assert_eq!(
            r.what,
            "The card was at its limit in 82% of the run's seconds, and about 84 fps reached the screen \
             against the 120 fps cap."
        );
        // At its limit, but at the cap: nothing.
        assert_eq!(clean(&run(115.0, 12, 82.0, USUAL), None, 1500), None);
        // Too short, or stopped too soon, or a timing run: nothing.
        assert_eq!(clean(&held, None, MIN_SECONDS - 1), None);
        let mut timed = held.clone();
        timed.switches.push(("card_times".into(), "on".into()));
        timed
            .switches
            .retain(|(k, v)| k != "card_times" || v == "on");
        assert_eq!(clean(&timed, None, 1500), None);
        // Compiles: the first run says so; a second in a row is the cause.
        let compiling = run(70.0, COMPILE_RUN + 2900, 90.0, USUAL);
        assert_eq!(
            clean(&compiling, Some(&fine), 1500).unwrap().cause,
            Cause::FirstCompiles
        );
        let r = clean(&compiling, Some(&compiling), 1500).unwrap();
        assert_eq!(r.cause, Cause::CompileHitches);
        assert_eq!(
            r.what,
            "This run compiled 3,400 shaders, and the run before it compiled as many."
        );
        // Generated pictures left out, and long frames at a cap.
        let mut dropping = run(100.0, 12, 20.0, USUAL);
        dropping.report.on_screen_fps = Some(140.0);
        assert_eq!(clean(&dropping, None, 1500).unwrap().cause, Cause::Pacing);
        let mut spiky = run(100.0, 12, 20.0, USUAL);
        spiky.report.low1_fps = 38.0;
        let r = clean(&spiky, None, 1500).unwrap();
        assert_eq!(r.cause, Cause::Pacing);
        assert!(
            r.what
                .starts_with("The 1% low was 38.0 fps against a 100.0 fps average")
        );
        // Long frames without a cap: even pacing has no interval to keep.
        let uncapped: Vec<(&str, &str)> = USUAL
            .iter()
            .copied()
            .filter(|(k, _)| *k != "frame_rate")
            .collect();
        let mut spiky = run(100.0, 12, 20.0, &uncapped);
        spiky.report.low1_fps = 38.0;
        assert_eq!(clean(&spiky, None, 1500), None);
        // The Stop button: a clean end for the reading, never a crash.
        let lines = lines(REMOVED_TAIL);
        let stopped = read(&Ended {
            code: Some(1),
            stopped: true,
            lines: &lines,
            seconds: 1500,
            latest: Some(&held),
            previous: None,
            versions: None,
            clean: "",
            fixes: &[],
        });
        assert_eq!(stopped.unwrap().cause, Cause::CardLimit);
    }

    // ------------------------------------------------------------ ladders ---

    const AMD_16: Pc = Pc {
        amd: true,
        vendor: Some(gpu::AMD),
        vram_mb: Some(16_304),
        logical: 16,
    };

    fn context<'a>(s: &'a Settings, switches: &'a [(String, String)], pc: Pc) -> Context<'a> {
        Context {
            settings: s,
            switches,
            pc,
            cache_present: true,
            versions: Some("v1.3.0-amd, driver 32.0.21001.9005"),
        }
    }

    fn switches(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn reading(cause: Cause) -> Reading {
        Reading::new(cause, "test")
    }

    /// Plays `causes` one run after another, applying each change as the
    /// window does, and gives what each run's outcome was.
    fn play(s: &mut Settings, fixes: &mut Vec<Fix>, pc: Pc, causes: &[Cause]) -> Vec<Outcome> {
        let sw = switches(USUAL);
        causes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let out = decide(&reading(c), fixes, &context(s, &sw, pc), 1000 + i as u64);
                if let Outcome::Change(fix) = &out {
                    let before = s.clone();
                    fix.apply(s);
                    assert!(changed(&before, s) <= 1, "one change a run: {fix:?}");
                    keep(fixes, fix.clone());
                }
                out
            })
            .collect()
    }

    /// How many settings differ.
    fn changed(a: &Settings, b: &Settings) -> usize {
        let knobs = [
            Knob::RenderSize,
            Knob::FrameGeneration,
            Knob::EvenPacing,
            Knob::CompileThreads,
            Knob::Console,
            Knob::Resolution,
            Knob::Var(TEXTURE_DETAIL),
            Knob::Var(PIPELINE_WAIT),
        ];
        let n = knobs.iter().filter(|k| k.get(a) != k.get(b)).count();
        let mut rest = b.clone();
        for k in &knobs {
            k.set(&mut rest, &k.get(a));
        }
        assert_eq!(&rest, a, "nothing but the knobs changed");
        n
    }

    fn steps(outcomes: &[Outcome]) -> Vec<Option<Step>> {
        outcomes
            .iter()
            .map(|o| match o {
                Outcome::Change(f) => Some(f.step),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_cause_climbs_its_ladder_one_rung_each_time_it_comes_back_then_says_so() {
        let mut s = Settings::default();
        let mut fixes = Vec::new();
        let out = play(
            &mut s,
            &mut fixes,
            AMD_16,
            &[
                Cause::DeviceRemoved,
                Cause::DeviceRemoved,
                Cause::DeviceRemoved,
                Cause::DeviceRemoved,
            ],
        );
        assert_eq!(
            steps(&out),
            [Some(Step::SeriesS), Some(Step::TextureDetail), None, None]
        );
        assert_eq!(
            (s.console.as_str(), s.extra_env.as_str()),
            ("series-s", "LARP_TEXTURE_DETAIL=1")
        );
        let Outcome::LadderEnd(tried) = &out[2] else {
            panic!("{:?}", out[2]);
        };
        assert_eq!(
            tried.iter().map(|f| f.step).collect::<Vec<_>>(),
            [Step::SeriesS, Step::TextureDetail]
        );
        assert_eq!(
            out[3], out[2],
            "it keeps saying so, and changes nothing more"
        );
        assert_eq!(
            fixes[0].change(),
            "Console from Auto to Series S.",
            "the notice's words"
        );
        assert_eq!(
            fixes[1].change(),
            "Texture detail from full to 1 level down."
        );
    }

    #[test]
    fn another_cause_starts_its_own_ladder_and_a_rung_in_effect_is_passed_over() {
        let mut s = Settings::default();
        let mut fixes = Vec::new();
        let out = play(
            &mut s,
            &mut fixes,
            AMD_16,
            &[Cause::DeviceRemoved, Cause::OutOfMemory, Cause::OutOfMemory],
        );
        // Out of memory's first rung is its own; Series S is set already, so
        // its third is passed over and its ladder ends after two.
        assert_eq!(
            steps(&out),
            [
                Some(Step::SeriesS),
                Some(Step::TextureDetail),
                Some(Step::RenderSize)
            ]
        );
        assert_eq!(
            s.upscaler_scale, "performance",
            "one step from the run's Balanced"
        );
        let more = play(&mut s, &mut fixes, AMD_16, &[Cause::OutOfMemory]);
        assert!(
            matches!(&more[0], Outcome::LadderEnd(t) if t.len() == 2),
            "{more:?}"
        );
    }

    #[test]
    fn a_fix_is_never_made_twice_for_a_cause_even_once_undone() {
        let mut s = Settings::default();
        let before = s.clone();
        let mut fixes = Vec::new();
        play(&mut s, &mut fixes, AMD_16, &[Cause::CardLimit]);
        assert_eq!(s.upscaler_scale, "performance");
        assert_eq!(
            fixes[0].change(),
            "Render size from the F10 menu's choice to Performance."
        );
        // Undo puts back the exact value before: the F10 menu decides again.
        assert_eq!(
            fixes[0].undone_words(),
            "Render size is the F10 menu's choice again."
        );
        assert!(undoable(&fixes, 0, false));
        fixes[0].undo(&mut s);
        fixes[0].undone = true;
        assert_eq!(s, before);
        assert!(!undoable(&fixes, 0, false), "once");
        // The card held it down again: the next rung (frame generation, off
        // for the run), not the undone one; then the ladder is used up.
        let out = play(
            &mut s,
            &mut fixes,
            AMD_16,
            &[Cause::CardLimit, Cause::CardLimit],
        );
        assert_eq!(steps(&out), [Some(Step::FrameGeneration), None]);
        assert_eq!(
            (s.upscaler_scale.as_str(), s.frame_generation.as_str()),
            ("", "2x")
        );
        assert!(
            matches!(&out[1], Outcome::LadderEnd(t) if t.len() == 2),
            "{out:?}"
        );
        // Frame generation already on for the run: that rung is in effect.
        let on = switches(&[
            ("frame_generation", "2x"),
            ("upscaler_scale", "performance"),
        ]);
        let none = decide(
            &reading(Cause::CardLimit),
            &[],
            &context(&Settings::default(), &on, AMD_16),
            5,
        );
        assert_eq!(
            none,
            Outcome::Quiet,
            "a clean run's cause with nothing to change says nothing"
        );
    }

    #[test]
    fn rungs_the_players_own_lines_override_are_passed_over() {
        let mut s = Settings {
            extra_env: "# mine\nLARP_UPSCALER_SCALE=quality\nlarp_texture_detail=0".into(),
            ..Settings::default()
        };
        let mut fixes = Vec::new();
        // Texture detail is the player's own line; render size too: Series S.
        let out = play(&mut s, &mut fixes, AMD_16, &[Cause::OutOfMemory]);
        assert_eq!(steps(&out), [Some(Step::SeriesS)]);
        assert_eq!(
            s.extra_env, "# mine\nLARP_UPSCALER_SCALE=quality\nlarp_texture_detail=0",
            "untouched"
        );
    }

    #[test]
    fn an_undo_restores_the_exact_value_before_for_every_kind_of_knob() {
        let base = Settings {
            extra_env: "LARP_HDR_PAPER_WHITE=200".into(),
            resolution: "3440x1440".into(),
            compile_threads: "high".into(),
            ..Settings::default()
        };
        let sw = switches(&[
            ("upscaler_scale", "native"),
            ("pipeline_wait", "0"),
            ("frame_generation", "off"),
        ]);
        let cases = [
            (Cause::NativeSeriesS, Step::NotNative),
            (Cause::ResolutionPool, Step::GameResolution),
            (Cause::CompilerCrash, Step::FewerThreads),
            (Cause::Streaming, Step::TextureDetail),
            (Cause::CompileHitches, Step::PipelineWait),
            (Cause::Pacing, Step::EvenPacing),
            (Cause::DeviceRemoved, Step::SeriesS),
        ];
        for (cause, want) in cases {
            let mut s = base.clone();
            let Outcome::Change(fix) = decide(&reading(cause), &[], &context(&s, &sw, AMD_16), 9)
            else {
                panic!("{cause:?}");
            };
            assert_eq!(fix.step, want, "{cause:?}");
            fix.apply(&mut s);
            assert_eq!(changed(&base, &s), 1, "{cause:?}");
            // Kept in launcher.ini and read back, it undoes the same.
            let kept = Fix::parse_line(&fix.to_line()).unwrap();
            assert_eq!(kept, fix);
            let mut s = Settings::parse(&s.to_ini());
            kept.undo(&mut s);
            assert_eq!(
                Settings::parse(&s.to_ini()),
                Settings::parse(&base.to_ini()),
                "{cause:?}"
            );
        }
    }

    #[test]
    fn var_rungs_pass_over_a_value_in_effect_and_the_players_own_lines() {
        let mut s = Settings::default();
        let fixes = vec![Fix {
            at: 1,
            cause: Cause::Streaming,
            step: Step::TextureDetail,
            knob: Knob::Var(TEXTURE_DETAIL),
            from: String::new(),
            to: "1".into(),
            undone: false,
        }];
        fixes[0].apply(&mut s);
        assert_eq!(s.extra_env, "LARP_TEXTURE_DETAIL=1");
        // Its own line at 1 is in effect: no second texture rung for another cause.
        let cx = context(&s, &[], AMD_16);
        assert_eq!(plan(Step::TextureDetail, &cx, &fixes), None);
        // A line that is not Autopilot's is never moved.
        let mine = Settings {
            extra_env: "LARP_PIPELINE_WAIT_MS=0".into(),
            ..Settings::default()
        };
        assert_eq!(
            plan(Step::PipelineWait, &context(&mine, &[], AMD_16), &fixes),
            None
        );
        // The run's F10 setting already waits: nothing to set.
        let waits = switches(&[("pipeline_wait", "16")]);
        assert_eq!(
            plan(
                Step::PipelineWait,
                &context(&Settings::default(), &waits, AMD_16),
                &[]
            ),
            None
        );
    }

    #[test]
    fn fewer_compile_threads_counts_workers_as_larp_does() {
        // A 16-thread Ryzen with an AMD card: high is capped at 8, medium
        // too, so the step goes to low (4); none below.
        assert_eq!(compile_workers("high", 16, true), 8);
        assert_eq!(compile_workers("medium", 16, true), 8);
        assert_eq!(fewer_threads("high", &AMD_16), Some("low"));
        assert_eq!(
            fewer_threads("", &AMD_16),
            Some("low"),
            "Automatic counts as high at most"
        );
        assert_eq!(fewer_threads("low", &AMD_16), None);
        // 32 threads on AMD: every named level is 8; nothing lower to name.
        let big = Pc {
            logical: 32,
            ..AMD_16
        };
        assert_eq!(fewer_threads("high", &big), None);
        // NVIDIA, 16 threads: 12, then 8, then 4.
        let nv = Pc {
            amd: false,
            vendor: Some(gpu::NVIDIA),
            ..AMD_16
        };
        assert_eq!(fewer_threads("high", &nv), Some("medium"));
        assert_eq!(fewer_threads("medium", &nv), Some("low"));
        // The compiler's ladder: one level, then the next, then the end.
        let mut s = Settings::default();
        let mut fixes = Vec::new();
        let out = play(
            &mut s,
            &mut fixes,
            nv,
            &[
                Cause::CompilerCrash,
                Cause::CompilerCrash,
                Cause::CompilerCrash,
            ],
        );
        assert_eq!(
            steps(&out),
            [
                Some(Step::FewerThreads),
                Some(Step::FewerThreadsAgain),
                None
            ]
        );
        assert_eq!(s.compile_threads, "low");
        assert!(matches!(out[2], Outcome::LadderEnd(_)));
    }

    #[test]
    fn amd_only_and_memory_rungs_are_gated() {
        let nv = Pc {
            amd: false,
            vendor: Some(gpu::NVIDIA),
            vram_mb: Some(16_376),
            logical: 16,
        };
        let s = Settings::default();
        let sw = switches(USUAL);
        // NVIDIA with its memory: nothing to change, and the shader heap is what helps.
        assert_eq!(
            decide(
                &reading(Cause::DeviceRemoved),
                &[],
                &context(&s, &sw, nv),
                1
            ),
            Outcome::NoFix
        );
        assert!(help(&reading(Cause::DeviceRemoved), &nv).contains("shader heap"));
        // An 8 GB NVIDIA card: Series S, as the guide says for lower memory.
        let small = Pc {
            vram_mb: Some(8_188),
            ..nv
        };
        let out = decide(
            &reading(Cause::DeviceRemoved),
            &[],
            &context(&s, &sw, small),
            1,
        );
        assert!(
            matches!(
                out,
                Outcome::Change(Fix {
                    step: Step::SeriesS,
                    ..
                })
            ),
            "{out:?}"
        );
        // Series X only on a card with its memory.
        let native = switches(&[("upscaler_scale", "quality"), ("console", "series-s")]);
        let out = decide(
            &reading(Cause::NativeSeriesS),
            &[],
            &context(&s, &native, small),
            1,
        );
        assert_eq!(out, Outcome::NoFix);
        let out = decide(
            &reading(Cause::NativeSeriesS),
            &[],
            &context(&s, &native, nv),
            1,
        );
        assert!(
            matches!(
                out,
                Outcome::Change(Fix {
                    step: Step::SeriesX,
                    ..
                })
            ),
            "{out:?}"
        );
    }

    #[test]
    fn causes_without_a_setting_say_what_helps_and_change_nothing() {
        let s = Settings::default();
        let sw = switches(USUAL);
        for cause in [
            Cause::Watchdog,
            Cause::MissingFile,
            Cause::Hang,
            Cause::Crash,
            Cause::GameFiles,
            Cause::StartFailed,
        ] {
            assert_eq!(
                decide(&reading(cause), &[], &context(&s, &sw, AMD_16), 1),
                Outcome::NoFix,
                "{cause:?}"
            );
        }
        // A clean run's cause with nothing to change is quiet; the first
        // compiles are said once.
        let paced = Settings {
            even_pacing: true,
            ..Settings::default()
        };
        assert_eq!(
            decide(
                &reading(Cause::Pacing),
                &[],
                &context(&paced, &sw, AMD_16),
                1
            ),
            Outcome::Quiet
        );
        assert_eq!(
            decide(
                &reading(Cause::FirstCompiles),
                &[],
                &context(&s, &sw, AMD_16),
                1
            ),
            Outcome::NoFix
        );
        // The crash report's own words win.
        let mut r = reading(Cause::GameFiles);
        r.help = Some("Restore that file.".into());
        assert_eq!(help(&r, &AMD_16), "Restore that file.");
    }

    #[test]
    fn the_fixes_survive_launcher_ini_and_only_the_latest_of_a_knob_undoes() {
        let mut s = Settings::default();
        let mut fixes = Vec::new();
        play(
            &mut s,
            &mut fixes,
            AMD_16,
            &[Cause::Streaming, Cause::Streaming, Cause::Cache],
        );
        assert_eq!(fixes.len(), 3);
        s.autopilot_fixes = fixes.clone();
        s.autopilot_clean = "v1.3.0-amd, driver 32.0.21001.9005".into();
        let ini = s.to_ini();
        assert!(ini.contains("\n[autopilot]\n"), "{ini}");
        assert!(
            ini.contains("autopilot_fix=at=1000|cause=streaming|step=texture-detail|knob=env:LARP_TEXTURE_DETAIL|from=|to=1|undone=0"),
            "{ini}"
        );
        let back = Settings::parse(&ini);
        assert_eq!(back.autopilot_fixes, fixes);
        assert_eq!(back.autopilot_clean, s.autopilot_clean);
        assert!(
            !back.autopilot_apply,
            "offering, not making, is the default"
        );
        // Making its changes by itself is kept once turned on; the default
        // needs no section.
        let by_itself = Settings {
            autopilot_apply: true,
            ..Settings::default()
        };
        assert!(Settings::parse(&by_itself.to_ini()).autopilot_apply);
        assert!(!Settings::default().autopilot_apply);
        assert!(!Settings::default().to_ini().contains("[autopilot]"));
        // The cache fix undoes only while its copy is aside.
        assert_eq!(fixes[2].knob, Knob::Cache);
        assert_eq!(fixes[2].from, "v1.3.0-amd, driver 32.0.21001.9005");
        assert!(undoable(&fixes, 2, true) && !undoable(&fixes, 2, false));
        // Many fixes: the oldest go.
        let first = fixes[0].clone();
        for i in 0..KEPT + 3 {
            keep(
                &mut fixes,
                Fix {
                    at: i as u64,
                    ..first.clone()
                },
            );
        }
        assert_eq!(fixes.len(), KEPT);
        // A line this build cannot read is skipped, and an unknown variable
        // can never be written by an undo.
        assert_eq!(
            Fix::parse_line(
                "at=1|cause=nope|step=series-s|knob=console|from=|to=series-s|undone=0"
            ),
            None
        );
        assert_eq!(
            Fix::parse_line(
                "at=1|cause=crash|step=series-s|knob=env:LARP_ANYTHING|from=|to=1|undone=0"
            ),
            None
        );
    }

    const NV_16: Pc = Pc {
        amd: false,
        vendor: Some(gpu::NVIDIA),
        vram_mb: Some(16_376),
        logical: 16,
    };
    const NV_8: Pc = Pc {
        vram_mb: Some(8_188),
        ..NV_16
    };

    /// Every cause's rungs, as each comes back run after run on three PCs,
    /// from settings a player could have: each rung changes one setting at
    /// most, and its Undo (kept in launcher.ini and read back) gives the
    /// exact launcher.ini before it.
    #[test]
    fn every_cause_climbs_its_own_rungs_and_each_undoes_exactly() {
        use Step::*;
        let base = Settings {
            extra_env: "# mine\nLARP_HDR_PAPER_WHITE=200".into(),
            resolution: "3440x1440".into(),
            compile_threads: "high".into(),
            ..Settings::default()
        };
        let native: Vec<(&str, &str)> = USUAL
            .iter()
            .map(|&(k, v)| match k {
                "upscaler_scale" => (k, "native"),
                "console" => (k, "series-s"),
                _ => (k, v),
            })
            .collect();
        // (cause, rungs on AMD 16 GB, on NVIDIA 16 GB, on NVIDIA 8 GB)
        let table: &[(Cause, &[Step], &[Step], &[Step])] = &[
            (
                Cause::DeviceRemoved,
                &[SeriesS, TextureDetail],
                &[],
                &[SeriesS, TextureDetail],
            ),
            (
                Cause::OutOfMemory,
                &[TextureDetail, RenderSize, SeriesS],
                &[TextureDetail, RenderSize],
                &[TextureDetail, RenderSize, SeriesS],
            ),
            // AMD caps high and medium at 8 workers: one level, to low.
            (
                Cause::CompilerCrash,
                &[FewerThreads],
                &[FewerThreads, FewerThreadsAgain],
                &[FewerThreads, FewerThreadsAgain],
            ),
            (Cause::DriverCrash, &[], &[], &[]),
            (Cause::Cache, &[CacheAside], &[CacheAside], &[CacheAside]),
            (Cause::MissingFile, &[], &[], &[]),
            (Cause::StartFailed, &[], &[], &[]),
            (Cause::Hang, &[], &[], &[]),
            (
                Cause::RenderTargets,
                &[RenderSize],
                &[RenderSize],
                &[RenderSize],
            ),
            (
                Cause::ResolutionPool,
                &[GameResolution],
                &[GameResolution],
                &[GameResolution],
            ),
            (
                Cause::NativeSeriesS,
                &[NotNative, SeriesX],
                &[NotNative, SeriesX],
                &[NotNative],
            ),
            (
                Cause::Streaming,
                &[TextureDetail, SeriesS],
                &[TextureDetail],
                &[TextureDetail, SeriesS],
            ),
            (Cause::Watchdog, &[], &[], &[]),
            (Cause::GameFiles, &[], &[], &[]),
            (Cause::AudioDevice, &[], &[], &[]),
            (Cause::Crash, &[], &[], &[]),
            (Cause::FirstCompiles, &[], &[], &[]),
            (
                Cause::CompileHitches,
                &[PipelineWait],
                &[PipelineWait],
                &[PipelineWait],
            ),
            (
                Cause::CardLimit,
                &[RenderSize, FrameGeneration],
                &[RenderSize, FrameGeneration],
                &[RenderSize, FrameGeneration],
            ),
            (Cause::Pacing, &[EvenPacing], &[EvenPacing], &[EvenPacing]),
        ];
        assert_eq!(table.len(), CAUSES.len(), "every cause is in the table");
        for &(cause, amd, nv, nv8) in table {
            let run = switches(if cause == Cause::NativeSeriesS {
                &native
            } else {
                USUAL
            });
            for (pc, want) in [(AMD_16, amd), (NV_16, nv), (NV_8, nv8)] {
                let mut s = base.clone();
                let mut fixes = Vec::new();
                let mut made = Vec::new();
                for n in 0..4 {
                    let out = decide(&reading(cause), &fixes, &context(&s, &run, pc), 100 + n);
                    let Outcome::Change(fix) = out else {
                        // Used up: it says so with what it tried; nothing
                        // tried: what helps, or (a clean run) nothing.
                        match (&out, made.is_empty()) {
                            (Outcome::LadderEnd(tried), false) => {
                                assert_eq!(tried.len(), made.len())
                            }
                            (Outcome::NoFix, true) => {
                                assert!(cause.is_crash() || cause == Cause::FirstCompiles)
                            }
                            (Outcome::Quiet, true) => assert!(!cause.is_crash()),
                            _ => panic!("{cause:?} on {pc:?}: {out:?}"),
                        }
                        break;
                    };
                    let before = s.to_ini();
                    let was = s.clone();
                    fix.apply(&mut s);
                    let n = changed(&was, &s);
                    assert_eq!(
                        n,
                        usize::from(fix.knob != Knob::Cache),
                        "{cause:?} {fix:?}: one setting"
                    );
                    let mut back = Settings::parse(&s.to_ini());
                    Fix::parse_line(&fix.to_line())
                        .expect("kept")
                        .undo(&mut back);
                    assert_eq!(
                        back.to_ini(),
                        before,
                        "{cause:?} {fix:?}: Undo gives the exact launcher.ini"
                    );
                    made.push(fix.step);
                    keep(&mut fixes, fix);
                }
                assert_eq!(made, want, "{cause:?} on {pc:?}");
            }
        }
    }

    #[test]
    fn an_offered_fix_is_planned_again_when_applied() {
        let sw = switches(USUAL);
        let s = Settings::default();
        let Outcome::Change(offered) = decide(
            &reading(Cause::DeviceRemoved),
            &[],
            &context(&s, &sw, AMD_16),
            10,
        ) else {
            panic!("an offer");
        };
        assert_eq!(
            (
                offered.knob.clone(),
                offered.from.as_str(),
                offered.to.as_str()
            ),
            (Knob::Console, "", "series-s")
        );
        // Applied as offered, at the time of the click.
        let fix = ready(&offered, &[], &context(&s, &sw, AMD_16), 20).expect("ready");
        assert_eq!(
            fix,
            Fix {
                at: 20,
                ..offered.clone()
            }
        );
        // The player chose Series X on the Graphics page since: Undo puts
        // back Series X, not the value at the offer.
        let x = Settings {
            console: "series-x".into(),
            ..Settings::default()
        };
        let moved = ready(&offered, &[], &context(&x, &sw, AMD_16), 20).expect("ready");
        assert_eq!(
            (moved.from.as_str(), moved.to.as_str()),
            ("series-x", "series-s")
        );
        // Set to Series S since: nothing to make.
        let done = Settings {
            console: "series-s".into(),
            ..Settings::default()
        };
        assert_eq!(ready(&offered, &[], &context(&done, &sw, AMD_16), 20), None);
        // Made already for this cause (another click, or by itself): not twice.
        assert_eq!(ready(&offered, &[fix], &context(&s, &sw, AMD_16), 30), None);
        // Only the change offered: Balanced to Performance was offered, and
        // the player chose Quality since, whose next step is Balanced.
        let Outcome::Change(faster) = decide(
            &reading(Cause::CardLimit),
            &[],
            &context(&s, &sw, AMD_16),
            10,
        ) else {
            panic!("an offer");
        };
        assert_eq!(faster.to, "performance");
        let quality = Settings {
            upscaler_scale: "quality".into(),
            ..Settings::default()
        };
        assert_eq!(
            ready(&faster, &[], &context(&quality, &sw, AMD_16), 20),
            None
        );
    }

    /// Output Autopilot cannot make sense of: no reading or a plain one,
    /// never a panic; kept lines it cannot read are skipped.
    #[test]
    fn unreadable_output_and_figures_never_panic() {
        let odd = [
            "",
            "larp: unhandled exception",
            "larp: unhandled exception 0xc0000005 at ",
            "larp: unhandled exception 0xc0000005 at +0x",
            "larp: unhandled exception 0xc0000005 at \u{e9}\u{fc}.dll+\u{e9}",
            "larp: host GPU failure; device removed: (0x",
            "larp: host GPU failure; device removed: \u{fc}(0xZZ)",
            "larp: host GPU failure; device removed: (0xFFFFFFFFFFFFFFFFFF)",
            "  card memory, the system's count: the card's own in use ",
            "  card memory, the system's count: the card's own in use \u{e9} MB of a budget of \u{fc} MB",
            "  card memory, the system's count: the card's own in use 99999999999999999999999 MB of a budget of 1 MB",
            "  what helps:  (docs/troubleshooting-and-crashes.md, +0x",
            "(docs/troubleshooting-and-crashes.md, +0x2473e88)  what helps: x",
            "  what helps: \u{e9}t\u{e9} (docs/troubleshooting-and-crashes.md, +0x\u{e9}",
            "  what helps: \u{e9}t\u{e9} (docs/troubleshooting-and-crashes.md, +0x2473e88)",
            "  known cause: ",
            "larp build",
            "larp           build ",
            "gpu x, driver ",
            "gpu \u{e9}, driver \u{e9}",
            "Error:",
            "Error: \u{e9}",
            "Caused by:",
            "\u{1b}[",
            "\u{0}\u{ffff}\u{10ffff}",
            "pipelines: the driver's compiler crashed",
            "shader cache: cannot be opened",
        ];
        let all = odd.join("\n");
        let codes = [
            None,
            Some(0),
            Some(1),
            Some(-1),
            Some(i32::MIN),
            Some(i32::MAX),
            Some(REMOVED),
            Some(ACCESS),
            Some(78),
        ];
        let mut figures = run(f64::NAN, 0, f64::NAN, USUAL);
        figures.report.on_screen_fps = Some(f64::INFINITY);
        let inf = run(f64::INFINITY, 0, f64::INFINITY, USUAL);
        let negative = run(-5.0, 0, -1.0, &[("frame_rate", "\u{e9}")]);
        let mut compiled = run(f64::NAN, u64::MAX, f64::NAN, USUAL);
        compiled.report.compiled = Some(u64::MAX);
        for text in odd.iter().copied().chain([all.as_str()]) {
            let lines = lines(text);
            for code in codes {
                for stopped in [false, true] {
                    for latest in [
                        None,
                        Some(&figures),
                        Some(&inf),
                        Some(&negative),
                        Some(&compiled),
                    ] {
                        let r = read(&Ended {
                            code,
                            stopped,
                            lines: &lines,
                            seconds: u64::MAX,
                            latest,
                            previous: latest,
                            versions: versions(lines.iter().map(String::as_str)),
                            clean: "\u{e9}",
                            fixes: &[],
                        });
                        if let Some(r) = r {
                            assert!(
                                !r.what.is_empty() && !r.what.contains("NaN"),
                                "{text:?}: {r:?}"
                            );
                        }
                    }
                }
            }
        }
        // Figures that are not numbers give no reading.
        assert_eq!(clean(&figures, None, 1500), None);
        assert_eq!(clean(&inf, None, 1500), None);
        // Kept lines it cannot read, and a garbled launcher.ini.
        for line in [
            "",
            "|||",
            "at=|cause=|step=|knob=",
            "at=99999999999999999999|cause=crash|step=series-s|knob=console",
            "at=1|cause=crash|step=series-s|knob=env:",
            "at=1|cause=crash|step=series-s|knob=env:LARP_ANYTHING",
            "=|=|=",
        ] {
            assert_eq!(Fix::parse_line(line), None, "{line:?}");
        }
        let s = Settings::parse(
            "[autopilot]\nautopilot_fix=|||\nautopilot_fix=at=18446744073709551615|cause=crash|step=series-s|knob=console|from=\u{e9}|to=series-s\nautopilot_apply=maybe\nautopilot_clean=\u{e9}",
        );
        assert!(!s.autopilot_apply);
        assert_eq!(s.autopilot_fixes.len(), 1);
        // Its words, its date and its Undo stay sane: an unknown value is
        // never written.
        let odd_fix = &s.autopilot_fixes[0];
        assert!(!odd_fix.change().is_empty() && !crate::fmt::date(odd_fix.at).is_empty());
        let mut after = s.clone();
        odd_fix.undo(&mut after);
        assert_eq!(after, s, "a value no control offers is left alone");
    }

    /// A folder of its own under the system's temporary folder.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("larp-autopilot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(dir: &Path, file: &str, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    }

    fn get(dir: &Path, file: &str) -> Option<String> {
        std::fs::read_to_string(dir.join(file)).ok()
    }

    #[test]
    fn the_cache_is_set_aside_never_deleted_and_one_copy_is_kept() {
        let root = scratch("aside");
        let cache = root.join("cache");
        put(&cache.join("pipelines"), "a.bin", "first");
        let old = set_aside(&cache, 1).unwrap();
        assert_eq!(old, None, "nothing was aside before");
        assert!(!cache.exists());
        assert_eq!(
            get(&aside_of(&cache).join("pipelines"), "a.bin").as_deref(),
            Some("first")
        );
        // The next run made a new cache; a second set-aside moves the older
        // copy out of the way for deleting, never the live one.
        put(&cache.join("pipelines"), "b.bin", "second");
        let old = set_aside(&cache, 2).unwrap().expect("the older copy");
        assert_eq!(
            get(&old.join("pipelines"), "a.bin").as_deref(),
            Some("first")
        );
        assert_eq!(
            get(&aside_of(&cache).join("pipelines"), "b.bin").as_deref(),
            Some("second")
        );
        // Undo: the copy aside comes back, and the cache made since goes aside.
        put(&cache.join("pipelines"), "c.bin", "third");
        put_back(&cache, 3).unwrap();
        assert_eq!(
            get(&cache.join("pipelines"), "b.bin").as_deref(),
            Some("second")
        );
        assert_eq!(
            get(&aside_of(&cache).join("pipelines"), "c.bin").as_deref(),
            Some("third")
        );
        // With no cache made since, it simply comes back.
        std::fs::remove_dir_all(&cache).unwrap();
        put_back(&cache, 4).unwrap();
        assert_eq!(
            get(&cache.join("pipelines"), "c.bin").as_deref(),
            Some("third")
        );
        assert!(!aside_of(&cache).exists());
        // No cache: nothing to set aside, and nothing aside to put back.
        assert!(set_aside(&root.join("none"), 5).is_err());
        assert!(put_back(&root.join("none"), 5).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
