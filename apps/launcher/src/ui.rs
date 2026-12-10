//! The launcher's window: a dark, accented egui app with a page per topic
//! (Play, Runs, Graphics, Controls, Tools, About), a sidebar whose highlight
//! slides to the page picked, pages that fade in, toasts, and a Play button
//! that runs the game with what the pages chose.

mod pages;
mod runspage;
mod savebanner;
mod theme;
mod widgets;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, Id, Key, Margin, Modifiers, Rect, Sense, Stroke, StrokeKind,
    ViewportCommand, pos2, vec2,
};

use crate::cardtimes;
use crate::config::{self, Layout as Paths, Settings};
use crate::detect::{self, Candidate};
use crate::fmt;
use crate::modman::{self, ModEntry};
use crate::gpu::{self, Card};
use crate::ready;
use crate::run::{self, Game, Phase, Tool, Wake};
use crate::runs;
use theme::*;
use widgets::{Icon, PlayState, glide, paint_icon};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Play,
    Runs,
    Graphics,
    Controls,
    Tools,
    About,
}

const PAGES: [(Page, Icon, &str, &str); 6] = [
    (Page::Play, Icon::Play, "Play", "Ctrl+1"),
    (Page::Runs, Icon::Gauge, "Runs", "Ctrl+2"),
    (Page::Graphics, Icon::Display, "Graphics", "Ctrl+3"),
    (Page::Controls, Icon::Pad, "Controls", "Ctrl+4"),
    (Page::Tools, Icon::Tools, "Tools", "Ctrl+5"),
    (Page::About, Icon::Info, "About", "Ctrl+6"),
];

/// A note that slides in at the bottom right and fades after a while.
struct Toast {
    text: String,
    icon: Icon,
    colour: Color32,
    born: f64,
}

const TOAST_SECS: f64 = 3.2;

/// How big the cache folder is, counted on a thread of its own.
#[derive(Clone, Copy, Default)]
pub struct CacheStats {
    pub bytes: u64,
    pub files: u64,
}

pub struct App {
    paths: Paths,
    settings: Settings,
    saved: Settings,
    card: Option<Card>,
    refresh_hz: Option<u32>,
    page: Page,
    page_since: f64,
    game: Arc<Game>,
    tool: Arc<Tool>,
    wake: Wake,
    last_phase: Phase,
    confirm_clear: bool,
    close_blocked: bool,
    show_output: bool,
    save_error: Option<String>,
    grads: Gradients,
    cjk: LateFont,
    toasts: Vec<Toast>,
    saved_at: f64,
    cache: Arc<Mutex<Option<CacheStats>>>,
    cache_busy: Arc<AtomicBool>,
    /// The ready check's result and what it was worked out for.
    ready: Arc<Mutex<Option<(String, Vec<ready::Check>)>>>,
    ready_busy: Arc<AtomicBool>,
    /// When the ready check last started (seconds of the window's clock).
    ready_at: f64,
    tool_was_busy: bool,
    window_now: Option<[f32; 4]>,
    started_at: Option<std::time::Instant>,
    /// Auto-detect: the candidates found (None until a sweep finishes), the
    /// sweep's busy flag, and whether its result has been acted on (so a
    /// found folder is filled in and announced only once).
    detected: Arc<Mutex<Option<Vec<Candidate>>>>,
    detect_busy: Arc<AtomicBool>,
    detect_seen: bool,
    /// Directories read so far by the running sweep, for a live count.
    detect_progress: Arc<std::sync::atomic::AtomicUsize>,
    /// The mods found in the mods folders, and whether they have been read yet.
    mods: Vec<ModEntry>,
    mods_scanned: bool,
    /// Moving in from the folder played from (`crate::migrate`), while its
    /// shaders and mods are copied, and until the result is shown.
    moving: Option<Moving>,
    /// The switches the running game started with, kept with its figures
    /// when it ends.
    run_switches: Option<Vec<(String, String)>>,
    /// The kept run the Runs page compares the latest with, by its place
    /// (none: the one before the latest).
    compare_with: Option<usize>,
    /// The card's time a timing run logged, read from the logs on a thread
    /// of its own (none: not found, or not read yet).
    card_times: Arc<Mutex<Option<cardtimes::Found>>>,
    card_times_busy: Arc<AtomicBool>,
    /// "Find my saves": the Play page's notice and its search (`savebanner`).
    savefind: crate::savefind::Finder,
}

struct Moving {
    from: std::path::PathBuf,
    progress: Arc<crate::migrate::Progress>,
    result: Arc<Mutex<Option<String>>>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths) -> Self {
        install_fonts(&cc.egui_ctx);
        style(&cc.egui_ctx);
        #[cfg(windows)]
        title_bar::dark(cc);
        // Saves, settings and the root files of the folder played from come first,
        // so the settings read below are the player's own (`crate::migrate`).
        let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
        let moved = crate::migrate::source(&paths, local.as_deref()).map(|src| {
            let first = crate::migrate::quick(&src, &paths);
            (src, first)
        });
        let mut settings = std::fs::read_to_string(paths.settings_file())
            .map(|t| Settings::parse(&t))
            .unwrap_or_default();
        if settings.game_dir.is_empty()
            && let Ok(text) = std::fs::read_to_string(paths.game_dir_file())
            && let Some(dir) = text.lines().next().and_then(config::clean_path)
        {
            settings.game_dir = dir;
        }
        let (card, refresh_hz) = gpu::detect();
        let ctx = cc.egui_ctx.clone();
        let wake: Wake = Arc::new(move || ctx.request_repaint());
        // The preview opens on the page it is asked for, for screenshots.
        #[cfg(feature = "preview")]
        let page = match std::env::var("LARPCITY_PREVIEW_PAGE").as_deref() {
            Ok("runs") => Page::Runs,
            Ok("graphics") => Page::Graphics,
            Ok("controls") => Page::Controls,
            Ok("tools") => Page::Tools,
            Ok("about") => Page::About,
            _ => Page::Play,
        };
        #[cfg(not(feature = "preview"))]
        let page = Page::Play;
        let mut app = Self {
            saved: Settings {
                game_dir: "\u{0}".into(),
                ..settings.clone()
            },
            settings,
            paths,
            card,
            refresh_hz,
            page,
            page_since: -10.0,
            game: Arc::new(Game::default()),
            tool: Arc::new(Tool::default()),
            wake,
            last_phase: Phase::Idle,
            confirm_clear: false,
            close_blocked: false,
            show_output: false,
            save_error: None,
            grads: Gradients::new(&cc.egui_ctx),
            cjk: LateFont::default(),
            toasts: Vec::new(),
            saved_at: -10.0,
            cache: Arc::new(Mutex::new(None)),
            cache_busy: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(Mutex::new(None)),
            ready_busy: Arc::new(AtomicBool::new(false)),
            ready_at: f64::NEG_INFINITY,
            tool_was_busy: false,
            window_now: None,
            started_at: None,
            detected: Arc::new(Mutex::new(None)),
            detect_busy: Arc::new(AtomicBool::new(false)),
            detect_seen: false,
            detect_progress: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            mods: Vec::new(),
            mods_scanned: false,
            moving: None,
            run_switches: None,
            compare_with: None,
            card_times: Arc::new(Mutex::new(None)),
            card_times_busy: Arc::new(AtomicBool::new(false)),
            savefind: crate::savefind::Finder::default(),
        };
        if let Some((src, first)) = moved {
            app.start_moving(&cc.egui_ctx, src, first);
        }
        app.count_cache();
        app.read_card_times();
        // No saves here (and none moved in above)? Look for them on every drive.
        app.saves_at_start();
        // Nothing picked yet? Start sweeping the drives straight away, so a
        // suggestion is ready by the time the player looks at the Play page.
        if config::clean_path(&app.settings.game_dir).is_none() {
            app.start_detect();
        }
        app
    }

    /// Sweeps every drive for the game on a thread of its own, newest result
    /// replacing any earlier one. Cheap to call again (the button, or Play
    /// with no folder); a sweep already running is left to finish.
    fn start_detect(&mut self) {
        if self.detect_busy.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Ok(mut d) = self.detected.lock() {
            *d = None;
        }
        self.detect_seen = false;
        self.detect_progress.store(0, Ordering::Relaxed);
        let slot = Arc::clone(&self.detected);
        let busy = Arc::clone(&self.detect_busy);
        let progress = Arc::clone(&self.detect_progress);
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new()
            .name("game-detect".into())
            .spawn(move || {
                let found = detect::find_on_disk(&detect::ScanOpts::default(), &progress);
                if let Ok(mut d) = slot.lock() {
                    *d = Some(found);
                }
                busy.store(false, Ordering::Relaxed);
                wake();
            });
    }

    fn detect_busy(&self) -> bool {
        self.detect_busy.load(Ordering::Relaxed)
    }

    /// Directories the running sweep has read so far.
    fn detect_scanned(&self) -> usize {
        self.detect_progress.load(Ordering::Relaxed)
    }

    /// Re-read the mods folders into `self.mods`.
    fn refresh_mods(&mut self) {
        self.mods = modman::scan(&self.paths.root);
        self.mods_scanned = true;
    }

    /// The primary mods folder (`<root>\mods`), made if it is missing, so
    /// "Open folder" always lands somewhere and the loader has a place to look.
    fn mods_folder(&self) -> std::path::PathBuf {
        let dir = self.paths.root.join("mods");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// Open a folder in the system file browser (Windows Explorer).
    #[cfg(windows)]
    fn open_folder(path: &std::path::Path) {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    fn open_folder(_path: &std::path::Path) {}

    /// The candidates from the last finished sweep (None while the first is
    /// still running).
    fn detected(&self) -> Option<Vec<Candidate>> {
        self.detected.lock().ok().and_then(|d| d.clone())
    }

    /// When a sweep finishes: if nothing is picked yet, fill in the best match
    /// and announce it (once); if the sweep found nothing, say so (once).
    fn poll_detect(&mut self, ctx: &egui::Context) {
        if self.detect_busy() || self.detect_seen {
            return;
        }
        let Some(found) = self.detected() else {
            return;
        };
        self.detect_seen = true;
        let empty = config::clean_path(&self.settings.game_dir).is_none();
        match detect::best(found) {
            Some(best) if empty => {
                self.settings.game_dir = best.dir.to_string_lossy().into_owned();
                self.toast(
                    ctx,
                    Icon::Spark,
                    GOOD,
                    format!("Found your game: {}", best.dir.display()),
                );
            }
            Some(_) => {}
            None if empty => self.toast(
                ctx,
                Icon::Info,
                WEAK,
                "No game found on your drives — pick the folder yourself.",
            ),
            None => {}
        }
    }

    /// Counts the cache folder's files and bytes on a thread of its own.
    fn count_cache(&self) {
        if self.cache_busy.swap(true, Ordering::Relaxed) {
            return;
        }
        let dir = self.paths.cache();
        let slot = Arc::clone(&self.cache);
        let busy = Arc::clone(&self.cache_busy);
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new()
            .name("cache-size".into())
            .spawn(move || {
                let mut stats = CacheStats::default();
                let mut stack = vec![dir];
                while let Some(dir) = stack.pop() {
                    let Ok(entries) = std::fs::read_dir(&dir) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        let Ok(kind) = entry.file_type() else { continue };
                        if kind.is_dir() {
                            stack.push(entry.path());
                        } else if let Ok(meta) = entry.metadata() {
                            stats.files += 1;
                            stats.bytes += meta.len();
                        }
                    }
                }
                if let Ok(mut s) = slot.lock() {
                    *s = Some(stats);
                }
                busy.store(false, Ordering::Relaxed);
                wake();
            });
    }

    /// Finds the card's time of the last timing run in the logs on a thread
    /// of its own: a long play.log takes a moment to read through.
    fn read_card_times(&self) {
        if self.card_times_busy.swap(true, Ordering::Relaxed) {
            return;
        }
        let logs = self.paths.logs();
        let slot = Arc::clone(&self.card_times);
        let busy = Arc::clone(&self.card_times_busy);
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new()
            .name("card-times".into())
            .spawn(move || {
                let found = cardtimes::find(&logs);
                if let Ok(mut s) = slot.lock() {
                    *s = found;
                }
                busy.store(false, Ordering::Relaxed);
                wake();
            });
    }

    fn found_card_times(&self) -> Option<cardtimes::Found> {
        self.card_times.lock().ok().and_then(|f| f.clone())
    }

    /// What the ready check depends on among the settings.
    fn ready_key(&self) -> String {
        let s = &self.settings;
        [&s.game_dir, &s.upscaler, &s.frame_generator, &s.console, &s.extra_env].map(|v| v.as_str()).join("\u{1f}")
    }

    /// Runs the ready check on a thread of its own when the settings it
    /// reads changed, every 20 s otherwise (a file put in place by hand),
    /// or at once with `now_please`.
    fn refresh_ready(&mut self, now: f64, now_please: bool) {
        let key = self.ready_key();
        let fresh = self.ready.lock().ok().is_some_and(|r| r.as_ref().is_some_and(|(k, _)| *k == key));
        if (fresh && !now_please && now - self.ready_at < 20.0) || self.ready_busy.swap(true, Ordering::Relaxed) {
            return;
        }
        self.ready_at = now;
        let (settings, layout) = (self.settings.clone(), self.paths.clone());
        let amd = self.card.as_ref().is_some_and(|c| c.vendor == gpu::AMD);
        let slot = Arc::clone(&self.ready);
        let busy = Arc::clone(&self.ready_busy);
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new()
            .name("ready-check".into())
            .spawn(move || {
                let checks = ready::checks(&ready::gather(&settings, &layout, amd));
                if let Ok(mut r) = slot.lock() {
                    *r = Some((key, checks));
                }
                busy.store(false, Ordering::Relaxed);
                wake();
            });
    }

    fn cache_stats(&self) -> Option<CacheStats> {
        self.cache.lock().ok().and_then(|s| *s)
    }

    fn toast(&mut self, ctx: &egui::Context, icon: Icon, colour: Color32, text: impl Into<String>) {
        let born = ctx.input(|i| i.time);
        self.toasts.push(Toast {
            text: text.into(),
            icon,
            colour,
            born,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        ctx.request_repaint();
    }

    /// Writes `launcher.ini` (and `game-dir.txt` for the batch launchers)
    /// when anything changed.
    fn save_if_changed(&mut self, ctx: &egui::Context) {
        if self.settings == self.saved {
            return;
        }
        let first = self.saved.game_dir == "\u{0}";
        let ini = std::fs::write(self.paths.settings_file(), self.settings.to_ini());
        if self.settings.game_dir != self.saved.game_dir
            && let Some(dir) = config::clean_path(&self.settings.game_dir)
        {
            let _ = std::fs::write(self.paths.game_dir_file(), format!("{dir}\r\n"));
        }
        self.save_error = ini
            .err()
            .map(|e| format!("launcher.ini could not be saved: {e}"));
        if !first && self.save_error.is_none() {
            self.saved_at = ctx.input(|i| i.time);
        }
        self.saved = self.settings.clone();
    }

    fn game_ok(&self) -> bool {
        self.settings.game_exe().is_some_and(|p| p.is_file())
    }

    fn ready(&self) -> bool {
        self.game_ok() && self.paths.larp_exe.is_file()
    }

    /// Announces the first part of a move and copies the rest (shaders, mods)
    /// on a thread.
    fn start_moving(
        &mut self,
        ctx: &egui::Context,
        src: crate::migrate::Source,
        first: std::io::Result<crate::migrate::Brought>,
    ) {
        match first {
            Ok(b) => {
                let text = if b.titles > 0 {
                    format!(
                        "Your saves are here: brought over from {}. Copying your compiled shaders next.",
                        src.shown.display()
                    )
                } else {
                    format!("Copying the rest from {}", src.shown.display())
                };
                self.toast(ctx, Icon::Disk, GOOD, text);
            }
            Err(e) => {
                self.toast(ctx, Icon::Warn, WARN, format!("Could not bring your saves over from {}: {e}", src.shown.display()));
                return;
            }
        }
        let progress = Arc::new(crate::migrate::Progress::default());
        let result = Arc::new(Mutex::new(None));
        let (paths, wake) = (self.paths.clone(), self.wake.clone());
        let (p, r, from) = (Arc::clone(&progress), Arc::clone(&result), src.shown.clone());
        let spawned = std::thread::Builder::new().name("move-in".into()).spawn(move || {
            let text = match crate::migrate::slow(&src, &paths, &p) {
                Ok(b) => b.describe(&src.shown),
                Err(e) => format!("Your compiled shaders could not all be copied ({e}); the game compiles what is missing."),
            };
            p.finished.store(true, Ordering::Relaxed);
            if let Ok(mut slot) = r.lock() {
                *slot = Some(text);
            }
            wake();
        });
        if spawned.is_ok() {
            self.moving = Some(Moving { from, progress, result });
        }
    }

    /// Shows a finished move once, and keeps the window drawing while one runs.
    fn poll_moving(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.moving else { return };
        if m.progress.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        let text = m.result.lock().ok().and_then(|mut r| r.take());
        self.moving = None;
        self.count_cache();
        if let Some(text) = text {
            self.toast(ctx, Icon::Check, GOOD, text);
        }
    }

    /// While a move copies shaders: how far it is.
    fn moving_percent(&self) -> Option<u32> {
        self.moving.as_ref().filter(|m| m.progress.busy()).map(|m| m.progress.percent())
    }

    fn start_game(&mut self, ctx: &egui::Context) {
        if let Some(pct) = self.moving_percent() {
            self.toast(ctx, Icon::Disk, WARN, format!("One moment: still copying your compiled shaders ({pct}%)"));
            return;
        }
        if !self.ready() || self.game.phase().busy() {
            return;
        }
        // Read now, as larp.exe takes them at its start: what the F10 menu
        // changes during the run counts for the next one.
        self.run_switches = Some(runs::switches_at_start(&self.settings, &self.paths, |k| {
            std::env::var(k).ok()
        }));
        run::start(
            Arc::clone(&self.game),
            self.paths.clone(),
            self.settings.clone(),
            self.wake.clone(),
        );
        self.toast(ctx, Icon::Play, GOOD, "Starting the game");
    }

    fn go(&mut self, page: Page, ctx: &egui::Context) {
        if self.page != page {
            self.page = page;
            self.page_since = ctx.input(|i| i.time);
            self.confirm_clear = false;
            if page == Page::Runs {
                // A play.log put in place by hand (or another launcher's run).
                self.read_card_times();
            }
        }
    }

    /// Follows the game's start and end: the window steps aside while it
    /// runs and comes back when it ends, and the play time is kept.
    fn follow_phase(&mut self, ctx: &egui::Context) {
        let phase = self.game.phase();
        let was_running = matches!(self.last_phase, Phase::Running { .. });
        let running = matches!(phase, Phase::Running { .. });
        if running && !was_running {
            self.started_at = Some(std::time::Instant::now());
            if self.settings.minimize_while_playing {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        if !phase.busy() {
            self.close_blocked = false;
        }
        if was_running && !running {
            let mut played = 0;
            if let Some(since) = self.started_at.take() {
                played = since.elapsed().as_secs();
                self.settings.play_seconds += played;
                self.settings.sessions += 1;
                self.settings.last_played = fmt::now();
            }
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            // The run's frame times as larp last logged them (its average,
            // 99th percentile and 1% low), kept for the Play page, and kept
            // whole with the switches it started with for the Runs page.
            let figures = self.game.report();
            let switches = self.run_switches.take().unwrap_or_default();
            if let Some(report) = figures {
                runs::keep(
                    &mut self.settings.runs,
                    runs::Run {
                        number: self.settings.sessions,
                        ended: fmt::now(),
                        seconds: played,
                        report,
                        switches,
                    },
                );
                self.compare_with = None;
            }
            let report = figures.map(|r| r.short());
            if let Some(text) = &report {
                self.settings.last_report = text.clone();
            }
            // A diagnostic run is one run: its timings are in play.log, and
            // the next start is a normal one again.
            let timed = std::mem::take(&mut self.settings.card_times);
            self.read_card_times();
            match &phase {
                Phase::Ended { code: Some(0), .. } if timed => self.toast(
                    ctx,
                    Icon::Check,
                    GOOD,
                    "Game closed. Where the frame time went is on the Runs page (timing turned off again).",
                ),
                Phase::Ended { code: Some(0), .. } => match report {
                    Some(text) => self.toast(ctx, Icon::Check, GOOD, format!("Game closed. {text}")),
                    None => self.toast(ctx, Icon::Check, GOOD, "Game closed. See you soon."),
                },
                Phase::Ended { zip: Some(_), .. } => {
                    self.show_output = true;
                    self.toast(ctx, Icon::Warn, WARN, "The game ended with an error: logs zipped");
                }
                Phase::Ended { .. } => {
                    self.show_output = true;
                    self.toast(ctx, Icon::Warn, WARN, "The game ended with an error");
                }
                _ => {}
            }
            self.count_cache();
        }
        if matches!(phase, Phase::Failed(_)) && !matches!(self.last_phase, Phase::Failed(_)) {
            self.toast(ctx, Icon::Cross, BAD, "The game could not start");
        }
        if running {
            // The play time on the status line.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.last_phase = phase;
    }

    fn follow_tool(&mut self, ctx: &egui::Context) {
        let busy = self.tool.is_busy();
        if self.tool_was_busy && !busy {
            let (title, _) = self.tool.snapshot();
            if title == "Clear cache" {
                self.count_cache();
            }
            if title.starts_with("Get ") {
                self.refresh_ready(ctx.input(|i| i.time), true);
            }
            if title == "Get Kerosene" || title == "Back up saves" {
                self.refresh_mods();
            }
            self.toast(ctx, Icon::Check, GOOD, format!("{title}: done"));
        }
        self.tool_was_busy = busy;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |ctx: &egui::Context, m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6]
            .into_iter()
            .enumerate()
        {
            if pressed(ctx, Modifiers::COMMAND, key) {
                self.go(PAGES[i].0, ctx);
            }
        }
        if pressed(ctx, Modifiers::NONE, Key::F5) || pressed(ctx, Modifiers::COMMAND, Key::Enter) {
            self.start_game(ctx);
        }
        if pressed(ctx, Modifiers::NONE, Key::Escape) {
            self.confirm_clear = false;
        }
    }

    fn apply_recommended(&mut self, ctx: &egui::Context) {
        let Some(card) = &self.card else { return };
        let s = &mut self.settings;
        s.console = String::new();
        s.upscaler = card.recommended_upscaler().into();
        s.upscaler_scale = if card.vram_mb >= gpu::SERIES_X_FROM_MB {
            "quality"
        } else {
            "balanced"
        }
        .into();
        s.frame_rate = match self.refresh_hz {
            Some(hz) if hz >= 120 => "120".into(),
            _ => "60".into(),
        };
        s.compile_threads = "high".into();
        s.display_mode = "borderless".into();
        self.toast(ctx, Icon::Spark, ACCENT_2, "Recommended settings applied");
    }

    /// The window's place and size this frame, kept for the next start.
    fn track_window(&mut self, ctx: &egui::Context) {
        let (minimized, outer, inner) = ctx.input(|i| {
            let v = i.viewport();
            (v.minimized.unwrap_or(false), v.outer_rect, v.inner_rect)
        });
        if minimized {
            return;
        }
        if let (Some(outer), Some(inner)) = (outer, inner) {
            self.window_now = Some([outer.min.x, outer.min.y, inner.width(), inner.height()]);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.cjk.poll(&ctx);
        self.follow_phase(&ctx);
        self.poll_moving(&ctx);
        self.follow_tool(&ctx);
        self.poll_detect(&ctx);
        self.poll_saves(&ctx);
        self.shortcuts(&ctx);
        self.track_window(&ctx);
        // The game writes to the launcher's pipes: closing the launcher under
        // it would end its output mid-run, so the window waits for the game.
        if ctx.input(|i| i.viewport().close_requested()) && self.game.phase().busy() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            self.close_blocked = true;
        }

        egui::Panel::left("nav")
            .exact_size(244.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(16, 18)),
            )
            .show(ui, |ui| self.nav(ui));

        egui::Panel::bottom("play_bar")
            .exact_size(92.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(26, 16)),
            )
            .show(ui, |ui| self.play_bar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                backdrop(ui.painter(), ui.max_rect());
                let now = ui.input(|i| i.time);
                let t = ease_out(((now - self.page_since) / 0.28) as f32);
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
                egui::ScrollArea::vertical()
                    .id_salt(("page", self.page as u8))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin {
                                left: 34,
                                right: 34,
                                top: 26 + ((1.0 - t) * 14.0) as i8,
                                bottom: 26,
                            })
                            .show(ui, |ui| {
                                ui.set_opacity(t.max(0.02));
                                // Wide windows keep a readable column.
                                let w = ui.available_width().min(980.0);
                                ui.set_max_width(w);
                                match self.page {
                                    Page::Play => self.play_page(ui),
                                    Page::Runs => self.runs_page(ui),
                                    Page::Graphics => self.graphics_page(ui),
                                    Page::Controls => self.controls_page(ui),
                                    Page::Tools => self.tools_page(ui),
                                    Page::About => self.about_page(ui),
                                }
                            });
                    });
            });

        self.paint_toasts(&ctx);
        self.save_if_changed(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some([x, y, w, h]) = self.window_now {
            self.settings.window = format!("{x:.0},{y:.0},{w:.0},{h:.0}");
            let _ = std::fs::write(self.paths.settings_file(), self.settings.to_ini());
        }
    }
}

/// Two soft glows of the brand colours behind the pages.
fn backdrop(p: &egui::Painter, rect: Rect) {
    glow(
        p,
        Rect::from_center_size(rect.right_top() + vec2(-120.0, 40.0), vec2(520.0, 300.0)),
        200.0,
        260.0,
        ACCENT.gamma_multiply(0.10),
    );
    glow(
        p,
        Rect::from_center_size(rect.left_bottom() + vec2(180.0, -60.0), vec2(460.0, 260.0)),
        200.0,
        260.0,
        VIOLET.gamma_multiply(0.08),
    );
}

// ---------------------------------------------------------------- frame ---

impl App {
    fn nav(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        logo(ui, &self.grads);
        ui.add_space(26.0);
        ui.label(
            egui::RichText::new("MENU")
                .font(semibold(11.0))
                .color(FAINT),
        );
        ui.add_space(6.0);

        // Lay the items out first, so the highlight can glide under them.
        let rows: Vec<(Rect, egui::Response)> = PAGES
            .iter()
            .map(|_| {
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                ui.add_space(4.0);
                r
            })
            .collect();
        let picked = PAGES.iter().position(|p| p.0 == self.page).unwrap_or(0);
        let y = glide(&ctx, Id::unique("nav-pill"), rows[picked].0.top(), 0.26);
        let pill = Rect::from_min_size(pos2(rows[picked].0.left(), y), rows[picked].0.size());
        let p = ui.painter().clone();
        p.rect_filled(pill, 12.0, CARD_HI);
        p.rect_stroke(pill, 12.0, Stroke::new(1.0, CARD_EDGE), StrokeKind::Inside);
        textured(
            &p,
            Rect::from_min_size(pill.left_top() + vec2(0.0, 11.0), vec2(3.0, pill.height() - 22.0)),
            2,
            &self.grads.brand,
            Color32::WHITE,
        );

        for ((page, icon, name, keys), (rect, response)) in PAGES.iter().zip(rows) {
            let selected = self.page == *page;
            let hover = glide(
                &ctx,
                response.id.with("hover"),
                if response.hovered() && !selected { 1.0 } else { 0.0 },
                0.12,
            );
            if hover > 0.0 {
                p.rect_filled(rect, 12.0, Color32::from_white_alpha((hover * 6.0) as u8));
            }
            let colour = if selected {
                TEXT
            } else {
                lerp_colour(WEAK, SOFT, hover)
            };
            paint_icon(
                &p,
                *icon,
                rect.left_center() + vec2(26.0 + hover * 2.0, 0.0),
                16.0,
                if selected { ACCENT } else { colour },
            );
            p.text(
                rect.left_center() + vec2(50.0 + hover * 2.0, 0.0),
                Align2::LEFT_CENTER,
                *name,
                if selected { semibold(15.0) } else { regular(15.0) },
                colour,
            );
            if hover > 0.01 {
                p.text(
                    rect.right_center() - vec2(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    *keys,
                    regular(11.0),
                    FAINT.gamma_multiply(hover),
                );
            }
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                self.go(*page, &ctx);
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("v{}", crate::VERSION))
                        .font(regular(11.0))
                        .color(FAINT),
                );
                // A tick that brightens when a change was just written.
                let now = ui.input(|i| i.time);
                let fresh = (1.0 - ((now - self.saved_at) / 1.6) as f32).clamp(0.0, 1.0);
                if fresh > 0.0 {
                    ui.ctx().request_repaint();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let colour = lerp_colour(FAINT, GOOD, fresh);
                    ui.label(
                        egui::RichText::new(if self.save_error.is_some() {
                            "Not saved"
                        } else {
                            "Saved"
                        })
                        .font(regular(11.0))
                        .color(if self.save_error.is_some() { BAD } else { colour }),
                    );
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    paint_icon(
                        ui.painter(),
                        if self.save_error.is_some() {
                            Icon::Cross
                        } else {
                            Icon::Check
                        },
                        r.center(),
                        9.0,
                        if self.save_error.is_some() { BAD } else { colour },
                    );
                });
            })
            .response
            .on_hover_text("Changes are written to launcher.ini as you make them");
            ui.add_space(8.0);
            if let Some(card) = &self.card {
                gpu_chip(ui, card, self.refresh_hz);
            }
        });
    }

    fn play_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let phase = self.game.phase();
        let time = ui.input(|i| i.time);
        let bar = ui.max_rect().expand2(vec2(26.0, 16.0));
        let p = ui.painter().clone();
        // The bar's top edge: a hairline, and a light that runs along it while
        // the game starts.
        p.rect_filled(
            Rect::from_min_size(bar.left_top(), vec2(bar.width(), 1.0)),
            0.0,
            LINE,
        );
        if matches!(phase, Phase::Preparing) {
            let w = bar.width() * 0.28;
            let x = bar.left() + ((time * 0.6).fract() as f32) * (bar.width() + w) - w;
            let run = Rect::from_min_size(pos2(x, bar.top()), vec2(w, 2.0)).intersect(bar);
            textured(&p, run, 1, &self.grads.brand, Color32::WHITE);
            ctx.request_repaint();
        }

        ui.horizontal_centered(|ui| {
            let (dot, status) = status_line(&phase);
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            if matches!(phase, Phase::Running { .. } | Phase::Preparing) {
                let pulse = ((time * 2.4).sin() as f32 + 1.0) / 2.0;
                p.circle_filled(r.center(), 5.0 + pulse * 4.0, dot.gamma_multiply(0.25 * (1.0 - pulse)));
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
            p.circle_filled(r.center(), 5.0, dot);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                // Clear of the play button; a long reason (a path) is cut
                // to one line here and shown whole on hover.
                ui.set_max_width((ui.available_width() - 214.0 - 36.0).max(160.0));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(status).font(semibold(15.5)).color(TEXT));
                let detail = match &phase {
                    _ if self.close_blocked && phase.busy() => {
                        "The launcher stays open while the game runs: stop the game, or close it in game, first.".into()
                    }
                    Phase::Ended { zip: Some(zip), .. } => format!("Logs zipped: {}", zip.display()),
                    Phase::Failed(e) => e.clone(),
                    _ if !self.game_ok() => "Pick the game folder on the Play page.".into(),
                    _ if !self.paths.larp_exe.is_file() => "bin\\larp.exe is missing next to LarpCity.exe.".into(),
                    _ => format!(
                        "{}  ·  {}  ·  {}",
                        short_console(&self.settings.console),
                        short_controls(&self.settings.controls),
                        frame_rate_words(&self.settings.frame_rate)
                    ),
                };
                ui.add(egui::Label::new(egui::RichText::new(detail).font(regular(12.5)).color(WEAK)).truncate());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &phase {
                    Phase::Running { .. } => {
                        if widgets::stop_button(ui).clicked() {
                            self.game.stop();
                        }
                    }
                    Phase::Preparing => {
                        widgets::play_button(ui, &self.grads, PlayState::Starting, true);
                    }
                    _ => {
                        let ready = self.ready();
                        let animate = ctx.input(|i| i.focused);
                        let state = if ready { PlayState::Ready } else { PlayState::NotReady };
                        if widgets::play_button(ui, &self.grads, state, animate).clicked() {
                            self.start_game(&ctx);
                        }
                        if let Phase::Ended { zip: Some(zip), .. } = &phase {
                            ui.add_space(6.0);
                            if widgets::button(ui, Some(Icon::Folder), "Open logs", false, true).clicked() {
                                run::open(zip.parent().unwrap_or(&self.paths.logs()));
                            }
                        }
                    }
                }
            });
        });
    }

    fn paint_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| now - t.born < TOAST_SECS);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint();
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("toasts")));
        let mut y = screen.bottom() - 92.0 - 18.0;
        for toast in self.toasts.iter().rev() {
            let age = (now - toast.born) as f32;
            let enter = ease_out(age / 0.32);
            let leave = ((TOAST_SECS as f32 - age) / 0.4).clamp(0.0, 1.0);
            let alpha = enter.min(leave);
            let galley = p.layout_no_wrap(toast.text.clone(), semibold(13.5), TEXT);
            let size = vec2(galley.size().x + 64.0, 46.0);
            let x = screen.right() - 22.0 - size.x + (1.0 - enter) * 40.0;
            let rect = Rect::from_min_size(pos2(x, y - size.y), size);
            shadow(&p, rect, 14.0, 2.0, (120.0 * alpha) as u8);
            p.rect_filled(rect, 14.0, CARD_HI.gamma_multiply(alpha));
            p.rect_stroke(
                rect,
                14.0,
                Stroke::new(1.0, toast.colour.gamma_multiply(0.45 * alpha)),
                StrokeKind::Inside,
            );
            let badge = Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(26.0, 26.0));
            p.rect_filled(badge, 8.0, toast.colour.gamma_multiply(0.18 * alpha));
            paint_icon(&p, toast.icon, badge.center(), 12.0, toast.colour.gamma_multiply(alpha));
            p.galley(
                pos2(rect.left() + 46.0, rect.center().y - galley.size().y / 2.0),
                galley,
                TEXT.gamma_multiply(alpha),
            );
            y -= size.y + 10.0;
        }
    }
}

#[cfg(windows)]
fn elevated(program: &str, params: &str, dir: &std::path::Path) -> String {
    match run::elevated(program, params, dir) {
        Ok(0) => "Done.".into(),
        Ok(code) => format!("Ended with code {code}."),
        Err(e) => e,
    }
}

#[cfg(not(windows))]
fn elevated(_program: &str, _params: &str, _dir: &std::path::Path) -> String {
    "Runs as Administrator on Windows only.".into()
}

#[cfg(windows)]
fn pick_folder() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title("Pick the game folder (game_scarlett_master.exe)")
        .pick_folder()
}

#[cfg(not(windows))]
fn pick_folder() -> Option<std::path::PathBuf> {
    None
}

/// The title bar in the launcher's colours: dark, with the panel's colour on
/// Windows 11 (Windows 10 takes the dark mode only).
#[cfg(windows)]
mod title_bar {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };

    fn rgb(c: eframe::egui::Color32) -> COLORREF {
        COLORREF(u32::from(c.r()) | (u32::from(c.g()) << 8) | (u32::from(c.b()) << 16))
    }

    pub fn dark(cc: &eframe::CreationContext<'_>) {
        let Ok(handle) = cc.window_handle() else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
        let set = |attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: u32| {
            // SAFETY: `hwnd` is the live window eframe made; the value is a
            // 4-byte attribute DWM reads and does not keep.
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    attr,
                    std::ptr::from_ref(&value).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_CAPTION_COLOR, rgb(super::PANEL).0);
        set(DWMWA_BORDER_COLOR, rgb(super::CARD_EDGE).0);
        set(DWMWA_TEXT_COLOR, rgb(super::TEXT).0);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    }
}

// --------------------------------------------------------------- pieces ---

fn logo(ui: &mut egui::Ui, grads: &Gradients) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    let p = ui.painter();
    // The mark: a rounded tile in the brand gradient with a skyline cut out.
    let tile = Rect::from_min_size(rect.left_top() + vec2(2.0, 5.0), vec2(48.0, 48.0));
    glow(p, tile.expand(2.0), 14.0, 18.0, ACCENT.gamma_multiply(0.35));
    textured(p, tile, 14, &grads.brand, Color32::WHITE);
    let base = tile.left_bottom() + vec2(9.0, -10.0);
    for (i, h) in [12.0, 22.0, 16.0, 26.0, 10.0].iter().enumerate() {
        let x = base.x + i as f32 * 6.2;
        p.rect_filled(
            Rect::from_min_max(pos2(x, base.y - h), pos2(x + 4.6, base.y)),
            1.0,
            Color32::from_rgba_premultiplied(20, 8, 24, 150),
        );
    }
    p.text(
        tile.right_center() + vec2(14.0, -9.0),
        Align2::LEFT_CENTER,
        "LarpCity",
        bold(22.0),
        Color32::WHITE,
    );
    let sub = tile.right_center() + vec2(15.0, 13.0);
    let pill = Rect::from_min_size(sub - vec2(0.0, 8.0), vec2(26.0, 16.0));
    textured(p, pill, 5, &grads.brand, Color32::WHITE);
    p.text(pill.center(), Align2::CENTER_CENTER, "V2", bold(10.5), Color32::WHITE);
    p.text(
        pill.right_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        "AMD EDITION",
        semibold(10.5),
        SOFT,
    );
}

/// The card in a chip at the foot of the sidebar.
fn gpu_chip(ui: &mut egui::Ui, card: &Card, hz: Option<u32>) {
    let (colour, vendor) = vendor_colour(card);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 12.0, Color32::from_rgb(18, 20, 28));
    p.rect_stroke(rect, 12.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    p.rect_filled(
        Rect::from_min_size(rect.left_top() + vec2(0.0, 12.0), vec2(3.0, rect.height() - 24.0)),
        2.0,
        colour,
    );
    let badge = Rect::from_min_size(rect.left_top() + vec2(14.0, 13.0), vec2(36.0, 36.0));
    p.rect_filled(badge, 10.0, colour.gamma_multiply(0.16));
    paint_icon(p, Icon::Chip, badge.center(), 18.0, colour);
    p.text(
        pos2(badge.right() + 10.0, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        short(&card.name.replace("AMD ", "").replace("NVIDIA ", ""), 20),
        semibold(12.5),
        TEXT,
    );
    let mut line = format!("{vendor} · {} GB", (card.vram_mb + 512) / 1024);
    if let Some(generation) = card.amd_generation() {
        line = format!("{generation} · {} GB", (card.vram_mb + 512) / 1024);
    }
    if let Some(hz) = hz {
        line.push_str(&format!(" · {hz} Hz"));
    }
    p.text(
        pos2(badge.right() + 10.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        line,
        regular(11.5),
        WEAK,
    );
    response.on_hover_text(card.summary());
}

fn vendor_colour(card: &Card) -> (Color32, &'static str) {
    match card.vendor {
        gpu::AMD => (AMD_RED, "AMD"),
        gpu::NVIDIA => (NVIDIA_GREEN, "NVIDIA"),
        gpu::INTEL => (INTEL_BLUE, "Intel"),
        _ => (WEAK, card.vendor_name()),
    }
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut s: String = text.chars().take(max - 1).collect();
    s.push('…');
    s
}

fn short_console(console: &str) -> &'static str {
    match console {
        "series-x" => "Series X",
        "series-s" => "Series S",
        _ => "Console by card",
    }
}

fn short_controls(controls: &str) -> &'static str {
    match controls {
        "kbm" => "Keyboard + mouse",
        "xbox" => "Xbox controller",
        "playstation" => "PlayStation controller",
        _ => "Controls from F10",
    }
}

fn frame_rate_words(rate: &str) -> String {
    match rate {
        "" => "frame rate from F10".into(),
        "uncap" => "uncapped".into(),
        r => format!("{r} fps cap"),
    }
}

fn status_line(phase: &Phase) -> (Color32, String) {
    match phase {
        Phase::Idle => (WEAK, "Ready".into()),
        Phase::Preparing => (WARN, "Starting the game...".into()),
        Phase::Running { pid, since } => {
            let s = since.elapsed().as_secs();
            (
                GOOD,
                format!("Playing  ·  {}:{:02}:{:02}  ·  pid {pid}", s / 3600, (s / 60) % 60, s % 60),
            )
        }
        Phase::Ended {
            code: Some(0),
            after,
            ..
        } => (
            WEAK,
            format!("Game closed after {}", fmt::play_time(after.as_secs())),
        ),
        Phase::Ended { code, .. } => (
            BAD,
            format!(
                "The game ended with an error ({})",
                code.map_or("no code".into(), |c| format!("code {c}"))
            ),
        ),
        Phase::Failed(_) => (BAD, "Could not start".into()),
    }
}

/// The window's icon: the brand tile with its skyline, 64 x 64.
pub fn icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    let radius = 14.0f32;
    let heights = [18.0f32, 32.0, 24.0, 40.0, 14.0];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square coverage.
            let dx = (fx - (N as f32 / 2.0)).abs() - (N as f32 / 2.0 - radius);
            let dy = (fy - (N as f32 / 2.0)).abs() - (N as f32 / 2.0 - radius);
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() - radius;
            let cover = (0.5 - outside).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let t = (fx * 0.75 + fy * 0.25) / N as f32;
            let mut c = lerp_colour(ACCENT, ACCENT_2, t);
            // The skyline, dark against the gradient.
            let base = N as f32 - 13.0;
            for (i, h) in heights.iter().enumerate() {
                let x0 = 12.0 + i as f32 * 8.4;
                if fx >= x0 && fx < x0 + 6.2 && fy >= base - h && fy < base {
                    c = lerp_colour(c, Color32::from_rgb(28, 10, 30), 0.62);
                }
            }
            let at = (y * N + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[c.r(), c.g(), c.b(), (cover * 255.0) as u8]);
        }
    }
    egui::IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
}
