//! The launcher's window: a dark, accented egui app with a page per topic
//! (Play, Graphics, Controls, Tools, About) and a Play button that runs the
//! game with what the pages chose.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2,
    ViewportCommand,
};

use crate::config::{self, Choice, Layout as Paths, Settings};
use crate::gpu::{self, Card};
use crate::run::{self, Game, Phase, Tool, Wake};

const BG: Color32 = Color32::from_rgb(11, 13, 18);
const PANEL: Color32 = Color32::from_rgb(16, 19, 26);
const CARD: Color32 = Color32::from_rgb(22, 26, 35);
const CARD_EDGE: Color32 = Color32::from_rgb(36, 42, 56);
const TEXT: Color32 = Color32::from_rgb(230, 233, 239);
const WEAK: Color32 = Color32::from_rgb(138, 147, 166);
const ACCENT: Color32 = Color32::from_rgb(255, 46, 99);
const ACCENT_2: Color32 = Color32::from_rgb(255, 138, 0);
const GOOD: Color32 = Color32::from_rgb(64, 214, 140);
const WARN: Color32 = Color32::from_rgb(255, 196, 64);
const BAD: Color32 = Color32::from_rgb(255, 84, 84);
const AMD_RED: Color32 = Color32::from_rgb(237, 28, 36);
const NVIDIA_GREEN: Color32 = Color32::from_rgb(118, 185, 0);
const INTEL_BLUE: Color32 = Color32::from_rgb(0, 113, 197);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Play,
    Graphics,
    Controls,
    Tools,
    About,
}

const PAGES: [(Page, Icon, &str); 5] = [
    (Page::Play, Icon::Play, "Play"),
    (Page::Graphics, Icon::Display, "Graphics"),
    (Page::Controls, Icon::Pad, "Controls"),
    (Page::Tools, Icon::Tools, "Tools"),
    (Page::About, Icon::Info, "About"),
];

/// The icons the launcher paints (no font in egui's defaults has them).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    Play,
    Stop,
    Display,
    Pad,
    Tools,
    Info,
    Check,
    Cross,
    Warn,
}

pub struct App {
    paths: Paths,
    settings: Settings,
    saved: Settings,
    card: Option<Card>,
    refresh_hz: Option<u32>,
    page: Page,
    game: Arc<Game>,
    tool: Arc<Tool>,
    wake: Wake,
    last_phase: Phase,
    confirm_clear: bool,
    close_blocked: bool,
    show_output: bool,
    save_error: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths) -> Self {
        style(&cc.egui_ctx);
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
            Ok("graphics") => Page::Graphics,
            Ok("controls") => Page::Controls,
            Ok("tools") => Page::Tools,
            Ok("about") => Page::About,
            _ => Page::Play,
        };
        #[cfg(not(feature = "preview"))]
        let page = Page::Play;
        Self {
            saved: Settings {
                game_dir: "\u{0}".into(),
                ..settings.clone()
            },
            settings,
            paths,
            card,
            refresh_hz,
            page,
            game: Arc::new(Game::default()),
            tool: Arc::new(Tool::default()),
            wake,
            last_phase: Phase::Idle,
            confirm_clear: false,
            close_blocked: false,
            show_output: false,
            save_error: None,
        }
    }

    /// Writes `launcher.ini` (and `game-dir.txt` for the batch launchers)
    /// when anything changed.
    fn save_if_changed(&mut self) {
        if self.settings == self.saved {
            return;
        }
        let ini = std::fs::write(self.paths.settings_file(), self.settings.to_ini());
        if self.settings.game_dir != self.saved.game_dir
            && let Some(dir) = config::clean_path(&self.settings.game_dir)
        {
            let _ = std::fs::write(self.paths.game_dir_file(), format!("{dir}\r\n"));
        }
        self.save_error = ini
            .err()
            .map(|e| format!("launcher.ini could not be saved: {e}"));
        self.saved = self.settings.clone();
    }

    fn game_ok(&self) -> bool {
        self.settings.game_exe().is_some_and(|p| p.is_file())
    }

    /// Follows the game's start and end: the window steps aside while it
    /// runs and comes back when it ends.
    fn follow_phase(&mut self, ctx: &egui::Context) {
        let phase = self.game.phase();
        let was_running = matches!(self.last_phase, Phase::Running { .. });
        let running = matches!(phase, Phase::Running { .. });
        if running && !was_running && self.settings.minimize_while_playing {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if !phase.busy() {
            self.close_blocked = false;
        }
        if was_running && !running {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            if matches!(phase, Phase::Ended { code, .. } if code != Some(0)) {
                self.show_output = true;
            }
        }
        if running {
            // The play time on the status line.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.last_phase = phase;
    }

    fn apply_recommended(&mut self) {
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
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.follow_phase(&ctx);
        // The game writes to the launcher's pipes: closing the launcher under
        // it would end its output mid-run, so the window waits for the game.
        if ctx.input(|i| i.viewport().close_requested()) && self.game.phase().busy() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            self.close_blocked = true;
        }

        egui::Panel::left("nav")
            .exact_size(232.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                self.nav(ui);
            });

        egui::Panel::bottom("play_bar")
            .exact_size(84.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| self.play_bar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(28, 22)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match self.page {
                        Page::Play => self.play_page(ui),
                        Page::Graphics => self.graphics_page(ui),
                        Page::Controls => self.controls_page(ui),
                        Page::Tools => self.tools_page(ui),
                        Page::About => self.about_page(ui),
                    });
            });

        self.save_if_changed();
    }
}

// ---------------------------------------------------------------- frame ---

impl App {
    fn nav(&mut self, ui: &mut egui::Ui) {
        logo(ui);
        ui.add_space(22.0);
        for (page, icon, name) in PAGES {
            let selected = self.page == page;
            let colour = if selected { TEXT } else { WEAK };
            let (rect, r) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
            let fill = if selected {
                CARD
            } else if r.hovered() {
                Color32::from_rgb(22, 26, 35).linear_multiply(0.6)
            } else {
                Color32::TRANSPARENT
            };
            let p = ui.painter();
            p.rect_filled(rect, 10.0, fill);
            if selected {
                p.rect_stroke(
                    rect,
                    10.0,
                    Stroke::new(1.0, CARD_EDGE),
                    egui::StrokeKind::Inside,
                );
                let bar = egui::Rect::from_min_size(
                    rect.left_top() + Vec2::new(0.0, 9.0),
                    Vec2::new(3.0, rect.height() - 18.0),
                );
                p.rect_filled(bar, 2.0, ACCENT);
            }
            paint_icon(
                p,
                icon,
                rect.left_center() + Vec2::new(26.0, 0.0),
                16.0,
                if selected { ACCENT } else { colour },
            );
            p.text(
                rect.left_center() + Vec2::new(48.0, 0.0),
                egui::Align2::LEFT_CENTER,
                name,
                FontId::proportional(16.0),
                colour,
            );
            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                self.page = page;
            }
            ui.add_space(4.0);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("Launcher {}", env!("CARGO_PKG_VERSION")))
                    .size(11.0)
                    .color(WEAK),
            );
            if let Some(card) = &self.card {
                let (colour, vendor) = vendor_colour(card);
                ui.horizontal(|ui| {
                    badge(ui, vendor, colour);
                    ui.label(RichText::new(short(&card.name, 22)).size(11.0).color(WEAK));
                });
            }
        });
    }

    fn play_bar(&mut self, ui: &mut egui::Ui) {
        let phase = self.game.phase();
        ui.horizontal_centered(|ui| {
            let (dot, status) = status_line(&phase);
            ui.painter().circle_filled(ui.cursor().left_center() + Vec2::new(6.0, 0.0), 5.0, dot);
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(status).size(15.0).color(TEXT));
                let detail = match &phase {
                    _ if self.close_blocked && phase.busy() => {
                        "The launcher stays open while the game runs: stop the game, or close it in game, first.".into()
                    }
                    Phase::Ended { zip: Some(zip), .. } => format!("Logs zipped: {}", zip.display()),
                    Phase::Failed(e) => e.clone(),
                    _ if !self.game_ok() => "Pick the game folder on the Play page.".into(),
                    _ => format!(
                        "{}  ·  {}  ·  {}",
                        config::label(config::CONSOLES, &self.settings.console),
                        config::label(config::CONTROLS, &self.settings.controls),
                        frame_rate_words(&self.settings.frame_rate)
                    ),
                };
                ui.label(RichText::new(detail).size(12.0).color(WEAK));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if phase.busy() {
                    if stop_button(ui).clicked() {
                        self.game.stop();
                    }
                } else {
                    let ready = self.game_ok();
                    if play_button(ui, ready).clicked() && ready {
                        run::start(Arc::clone(&self.game), self.paths.clone(), self.settings.clone(), self.wake.clone());
                    }
                    if let Phase::Ended { zip: Some(zip), .. } = &phase
                        && ui.button("Open logs folder").clicked()
                    {
                        run::open(zip.parent().unwrap_or(&self.paths.logs()));
                    }
                }
            });
        });
    }
}

// ----------------------------------------------------------------- pages ---

impl App {
    fn play_page(&mut self, ui: &mut egui::Ui) {
        header(ui, "Play", "Pick the game, check your card, and go.");

        card(ui, "Game folder", |ui| {
            ui.label(RichText::new("The folder that holds game_scarlett_master.exe.").color(WEAK));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.game_dir)
                        .desired_width(w)
                        .hint_text("D:\\Games\\...\\Content"),
                );
                if ui
                    .add(egui::Button::new("Browse...").min_size(Vec2::new(100.0, 28.0)))
                    .clicked()
                    && let Some(dir) = pick_folder()
                {
                    self.settings.game_dir = dir.to_string_lossy().into_owned();
                }
            });
            ui.add_space(4.0);
            match self.settings.game_exe() {
                Some(exe) if exe.is_file() => ok_line(ui, &format!("Found {}", exe.display())),
                Some(exe) => bad_line(ui, &format!("{} is not there", exe.display())),
                None => bad_line(ui, "No folder picked yet"),
            }
            if !self.paths.larp_exe.is_file() {
                bad_line(
                    ui,
                    &format!(
                        "{} is missing: keep LarpCity.exe in the Larp folder next to bin\\",
                        self.paths.larp_exe.display()
                    ),
                );
            }
        });

        card(ui, "Your system", |ui| match &self.card {
            Some(c) => {
                ui.horizontal(|ui| {
                    let (colour, vendor) = vendor_colour(c);
                    badge(ui, vendor, colour);
                    if let Some(generation) = c.amd_generation() {
                        badge(ui, generation, ACCENT_2);
                    }
                    ui.label(RichText::new(c.summary()).color(TEXT));
                });
                ui.add_space(4.0);
                let hz = self
                    .refresh_hz
                    .map_or_else(|| "unknown".into(), |hz| format!("{hz} Hz"));
                ui.label(
                    RichText::new(format!(
                        "Display: {hz}   ·   Recommended console: {}",
                        config::label(config::CONSOLES, c.recommended_console())
                    ))
                    .color(WEAK),
                );
                for note in c.notes() {
                    ui.label(RichText::new(format!("•  {note}")).size(13.0).color(WEAK));
                }
                ui.add_space(6.0);
                if ui.button("Use recommended settings").on_hover_text("Console by memory, the card's upscaler, a frame cap that fits your display").clicked() {
                        self.apply_recommended();
                    }
            }
            None => warn_line(
                ui,
                "No DirectX 12 card was found. The game needs one with shader model 6.6 and ray tracing.",
            ),
        });

        card(ui, "This session", |ui| {
            egui::Grid::new("session")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Console",
                        "session_console",
                        &mut self.settings.console,
                        config::CONSOLES,
                    );
                    row(
                        ui,
                        "Controls",
                        "session_controls",
                        &mut self.settings.controls,
                        config::CONTROLS,
                    );
                    row(
                        ui,
                        "Frame-rate cap",
                        "session_fps",
                        &mut self.settings.frame_rate,
                        config::FRAME_RATES,
                    );
                });
            ui.add_space(4.0);
            ui.checkbox(
                &mut self.settings.minimize_while_playing,
                "Minimize the launcher while playing",
            );
        });

        let lines = self
            .game
            .lines
            .lock()
            .map(|l| l.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        if !lines.is_empty() {
            card(ui, "Game output", |ui| {
                ui.horizontal(|ui| {
                    let label = if self.show_output { "Hide" } else { "Show" };
                    if ui.button(label).clicked() {
                        self.show_output = !self.show_output;
                    }
                    if let Some(log) = self.game.log.lock().ok().and_then(|l| l.clone())
                        && ui.button("Open log file").clicked()
                    {
                        run::open(&log);
                    }
                    ui.label(RichText::new(format!("{} lines", lines.len())).color(WEAK));
                });
                if self.show_output {
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .stick_to_bottom(true)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for line in &lines {
                                ui.label(
                                    RichText::new(line)
                                        .font(FontId::monospace(12.0))
                                        .color(line_colour(line)),
                                );
                            }
                        });
                }
            });
        }
    }

    fn graphics_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Graphics",
            "\"F10 menu decides\" keeps what you set in game; anything else wins over it at every start.",
        );

        card(ui, "Display", |ui| {
            egui::Grid::new("display")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Window",
                        "display_mode",
                        &mut self.settings.display_mode,
                        config::DISPLAY_MODES,
                    );
                    row(
                        ui,
                        "Resolution",
                        "resolution",
                        &mut self.settings.resolution,
                        config::RESOLUTIONS,
                    );
                });
            ui.add_space(4.0);
            ui.checkbox(&mut self.settings.hdr, "HDR10 (when Windows HDR is on)");
            ui.checkbox(
                &mut self.settings.no_tearing,
                "No tearing (turn on if you see a tear band; leave off for VRR)",
            );
        });

        card(ui, "Frame rate", |ui| {
            egui::Grid::new("fps")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Frame-rate cap",
                        "frame_rate",
                        &mut self.settings.frame_rate,
                        config::FRAME_RATES,
                    );
                });
            if let Some(hz) = self.refresh_hz {
                ui.label(RichText::new(format!("Your display runs at {hz} Hz.")).color(WEAK));
            }
            if self.settings.frame_rate_above_sixty() {
                warn_line(
                    ui,
                    "Above 60 is past what the game was made for. V2's frame clock and display modes follow the cap; if physics or animation act up, go back to 60. Pair it with frame generation for smooth 120+.",
                );
            }
            ui.checkbox(
                &mut self.settings.even_pacing,
                "Even frame pacing (steadier with frame generation)",
            );
        });

        card(ui, "Upscaling and frame generation", |ui| {
            egui::Grid::new("upscale")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Upscaler",
                        "upscaler",
                        &mut self.settings.upscaler,
                        config::UPSCALERS,
                    );
                    row(
                        ui,
                        "Render size",
                        "upscaler_scale",
                        &mut self.settings.upscaler_scale,
                        config::UPSCALER_SCALES,
                    );
                    row(
                        ui,
                        "Frame generation",
                        "frame_generation",
                        &mut self.settings.frame_generation,
                        config::FRAME_GENERATIONS,
                    );
                    row(
                        ui,
                        "Frame generator",
                        "frame_generator",
                        &mut self.settings.frame_generator,
                        config::FRAME_GENERATORS,
                    );
                });
            if let Some(c) = &self.card
                && c.vendor == gpu::AMD
                && self.settings.upscaler == "dlss"
            {
                warn_line(ui, "DLSS needs an NVIDIA card; on your AMD card pick FSR.");
            }
            if !matches!(self.settings.frame_generation.as_str(), "" | "off")
                && self.settings.upscaler == "off"
            {
                warn_line(ui, "Frame generation needs DLSS, FSR or DittoSR upscaling.");
            }
        });

        card(ui, "Start-up", |ui| {
            egui::Grid::new("startup")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Shader compile threads",
                        "threads",
                        &mut self.settings.compile_threads,
                        config::COMPILE_THREADS,
                    );
                });
            ui.checkbox(&mut self.settings.skip_intro, "Skip the intro movie");
        });
    }

    fn controls_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "Controls",
            "Keyboard and mouse, or a controller with matching button prompts.",
        );
        card(ui, "Input", |ui| {
            egui::Grid::new("input")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Play with",
                        "controls",
                        &mut self.settings.controls,
                        config::CONTROLS,
                    );
                });
            ui.add_space(4.0);
            match self.settings.controls.as_str() {
                "kbm" => {
                    ui.checkbox(&mut self.settings.direct_mouse, "Direct 1:1 mouse camera");
                    ui.checkbox(
                        &mut self.settings.keyboard_driving,
                        "Keyboard driving (W/S gas and brake, A/D steer)",
                    );
                    ui.checkbox(
                        &mut self.settings.vehicle_auto_center,
                        "Vehicle camera re-centers by itself",
                    );
                }
                "playstation" => {
                    ui.checkbox(
                        &mut self.settings.adaptive_triggers,
                        "DualSense adaptive triggers and light bar",
                    );
                    ui.label(RichText::new("DualSense and DualShock 4 work over USB and Bluetooth; no DS4Windows needed.").color(WEAK));
                }
                "xbox" => {
                    ui.label(
                        RichText::new("Pure controller mode: the mouse cursor stays free.")
                            .color(WEAK),
                    );
                }
                _ => {
                    ui.label(RichText::new("The F10 menu's Controls tab decides (keyboard and mouse until a controller is used).").color(WEAK));
                }
            }
            ui.add_space(6.0);
            let ini = self.paths.root.join("controls.ini");
            if ui.button("Edit key bindings (controls.ini)").clicked() {
                run::edit(&ini);
            }
        });
        card(ui, "In game", |ui| {
            egui::Grid::new("keys")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for (key, what) in [
                        (
                            "F10",
                            "Settings menu (graphics, controls, console, frame rate)",
                        ),
                        ("F9", "Overlay: frame rate, frame times, memory"),
                        ("F7", "First-person camera"),
                        ("Alt + Enter", "Fullscreen on and off"),
                    ] {
                        ui.label(RichText::new(key).strong().color(ACCENT));
                        ui.label(RichText::new(what).color(TEXT));
                        ui.end_row();
                    }
                });
        });
    }

    fn tools_page(&mut self, ui: &mut egui::Ui) {
        header(ui, "Tools", "Checks, fixes and logs for a report.");
        let wake = self.wake.clone();
        let paths = self.paths.clone();
        let env = self.settings.environment(&self.paths);
        let exe = self.settings.game_exe();
        let busy = self.tool.is_busy();

        card(ui, "Check", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Check folders"))
                    .on_hover_text("larp.exe config")
                    .clicked()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("larp.exe config", wake.clone(), move || {
                        run::capture(&p.larp_exe, &["config".into()], &e, &p.root).1
                    });
                }
                if ui
                    .add_enabled(
                        !busy && exe.is_some(),
                        egui::Button::new("Which console fits my card"),
                    )
                    .on_hover_text("larp.exe setup --dry-run")
                    .clicked()
                    && let Some(exe) = exe.clone()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool
                        .spawn("larp.exe setup --dry-run", wake.clone(), move || {
                            run::capture(
                                &p.larp_exe,
                                &["setup".into(), exe.into_os_string(), "--dry-run".into()],
                                &e,
                                &p.root,
                            )
                            .1
                        });
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Zip logs for a report"))
                    .clicked()
                {
                    let (p, e) = (paths.clone(), env.clone());
                    self.tool.spawn("larp.exe zip-logs", wake.clone(), move || {
                        let out = run::capture(&p.larp_exe, &["zip-logs".into()], &e, &p.root).1;
                        if let Some(zip) = run::zip_path(&out) {
                            run::open(zip.parent().unwrap_or(&p.logs()));
                        }
                        out + "\nReview the zip for personal information before you share it."
                    });
                }
            });
        });

        card(ui, "Folders", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, dir) in [
                    ("Logs", paths.logs()),
                    ("Cache", paths.cache()),
                    ("Data and saves", paths.data()),
                    ("Larp folder", paths.root.clone()),
                ] {
                    if ui.button(format!("Open {name}")).clicked() {
                        let _ = std::fs::create_dir_all(&dir);
                        run::open(&dir);
                    }
                }
            });
            ui.add_space(6.0);
            if !self.confirm_clear {
                if ui
                    .add_enabled(
                        !busy && !self.game.phase().busy(),
                        egui::Button::new("Clear cache..."),
                    )
                    .on_hover_text(
                        "The documented fix after a driver or larp update that keeps crashing",
                    )
                    .clicked()
                {
                    self.confirm_clear = true;
                }
            } else {
                warn_line(
                    ui,
                    "This deletes Larp\\cache. The next start compiles every shader again (several minutes). Saves and settings are in data\\ and stay.",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Delete the cache").color(Color32::WHITE),
                            )
                            .fill(BAD),
                        )
                        .clicked()
                    {
                        self.confirm_clear = false;
                        let cache = paths.cache();
                        self.tool
                            .spawn("Clear cache", wake.clone(), move || {
                                match run::empty_dir(&cache) {
                                    (n, None) => {
                                        format!("Deleted {n} entries from {}.", cache.display())
                                    }
                                    (n, Some(e)) => format!("Deleted {n} entries; stopped at {e}"),
                                }
                            });
                    }
                    if ui.button("Keep it").clicked() {
                        self.confirm_clear = false;
                    }
                });
            }
        });

        let nvidia = self.card.as_ref().is_some_and(|c| c.vendor == gpu::NVIDIA);
        card(ui, "Fixes (need Administrator)", |ui| {
            if nvidia {
                let mb = if self.card.as_ref().is_some_and(|c| c.vram_mb >= 11 * 1024) {
                    2048
                } else {
                    1024
                };
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!("Fix NVIDIA shader heap ({mb} MiB)")),
                    )
                    .on_hover_text("Prevents 0x887A0005 device-lost crashes")
                    .clicked()
                {
                    let p = paths.clone();
                    let e = env.clone();
                    self.tool
                        .spawn("NVIDIA shader heap", wake.clone(), move || {
                            let larp = p.larp_exe.to_string_lossy().into_owned();
                            let ran = elevated(&larp, &format!("nv-profile --mb {mb}"), &p.root);
                            let check =
                                run::capture(&p.larp_exe, &["nv-profile".into()], &e, &p.root).1;
                            format!("{ran}\n\n{check}")
                        });
                }
            } else {
                ui.label(
                    RichText::new("The NVIDIA shader heap fix is only for NVIDIA cards.")
                        .color(WEAK),
                );
            }
            let pipelines = paths.cache().join("pipelines");
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new("Windows Defender: skip scanning cache\\pipelines"),
                )
                .on_hover_text("The first start writes about 75,000 small files there")
                .clicked()
            {
                let p = paths.clone();
                self.tool.spawn("Defender exclusion", wake.clone(), move || {
                    let _ = std::fs::create_dir_all(&pipelines);
                    let path = pipelines.to_string_lossy().replace('\'', "''");
                    let ps = format!("-NoProfile -ExecutionPolicy Bypass -Command \"Add-MpPreference -ExclusionPath '{path}'\"");
                    elevated("powershell.exe", &ps, &p.root)
                });
            }
        });

        card(ui, "Advanced", |ui| {
            egui::Grid::new("adv")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Language",
                        "language",
                        &mut self.settings.language,
                        config::LANGUAGES,
                    );
                });
            ui.add_space(6.0);
            ui.label(RichText::new("More variables for larp.exe, one NAME=value a line (they win over the pages above):").color(WEAK));
            ui.add(
                egui::TextEdit::multiline(&mut self.settings.extra_env)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("LARP_HDR_PAPER_WHITE=200"),
            );
        });

        let (title, output) = self.tool.snapshot();
        if !title.is_empty() {
            card(ui, &title, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(output)
                                    .font(FontId::monospace(12.0))
                                    .color(TEXT),
                            )
                            .selectable(true),
                        );
                    });
            });
        }
    }

    fn about_page(&mut self, ui: &mut egui::Ui) {
        header(
            ui,
            "About",
            "LarpCity V2: an unofficial build of LarpCity tuned for AMD Radeon, with a launcher.",
        );
        card(ui, "What V2 adds", |ui| {
            for line in [
                "RX 9000 (RDNA 4) support: the larp-amd fixes for amdxc64 shader crashes, page faults after tile copies and the frame-rate collapse after respawn at 4K.",
                "Over 60 fps: caps of 90 to 240 and Uncapped drive larp's frame clock and offer high-refresh display modes.",
                "Faster starts: input held only for the pipelines the first frames draw, kept world-load pipelines, merged DirectStorage reads, intro skipped, and controls or frame-rate changes no longer re-check every shader.",
                "This launcher: the card's console, FSR or DLSS, frame generation, controls and fixes in one window, with logs zipped when a run ends badly.",
            ] {
                ui.label(RichText::new(format!("•  {line}")).color(TEXT));
                ui.add_space(2.0);
            }
        });
        card(ui, "Credits and license", |ui| {
            for line in [
                "LarpCity (github.com/larpcity/larp) and its contributors: the compatibility layer V2 is built on.",
                "iceboerg00/larp-amd: the RDNA 4 fixes.",
                "VIctory and the projects LarpCity credits.",
                "GPL-3.0-or-later. Not affiliated with or endorsed by the game's publisher, AMD or NVIDIA. You need your own copy of the game.",
            ] {
                ui.label(RichText::new(format!("•  {line}")).color(WEAK));
            }
        });
        if let Some(e) = &self.save_error {
            bad_line(ui, e);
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

// --------------------------------------------------------------- widgets ---

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, CARD_EDGE);
    v.extreme_bg_color = Color32::from_rgb(9, 11, 15);
    v.faint_bg_color = CARD;
    v.hyperlink_color = ACCENT_2;
    v.selection.bg_fill = ACCENT.linear_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    let radius = CornerRadius::same(8);
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, CARD_EDGE);
    v.widgets.inactive.bg_fill = Color32::from_rgb(30, 35, 47);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 35, 47);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(58, 66, 86));
    v.widgets.inactive.corner_radius = radius;
    v.widgets.hovered.bg_fill = Color32::from_rgb(42, 48, 64);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(42, 48, 64);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.linear_multiply(0.7));
    v.widgets.hovered.corner_radius = radius;
    v.widgets.active.bg_fill = ACCENT.linear_multiply(0.8);
    v.widgets.active.weak_bg_fill = ACCENT.linear_multiply(0.8);
    v.widgets.active.corner_radius = radius;
    v.widgets.open.corner_radius = radius;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        for (style, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Heading, 26.0),
            (egui::TextStyle::Small, 11.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size;
            }
        }
    });
}

fn logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::hover());
    let p = ui.painter();
    gradient(p, rect, ACCENT, ACCENT_2, 12.0);
    // A small skyline in the corner.
    let base = rect.right_bottom() - Vec2::new(14.0, 10.0);
    for (i, h) in [14.0, 24.0, 18.0, 30.0, 12.0].iter().enumerate() {
        let x = base.x - (5 - i) as f32 * 9.0;
        p.rect_filled(
            egui::Rect::from_min_max(egui::pos2(x, base.y - h), egui::pos2(x + 7.0, base.y)),
            1.0,
            Color32::from_black_alpha(70),
        );
    }
    p.text(
        rect.left_center() + Vec2::new(14.0, -8.0),
        egui::Align2::LEFT_CENTER,
        "LARPCITY",
        FontId::proportional(24.0),
        Color32::WHITE,
    );
    p.text(
        rect.left_center() + Vec2::new(15.0, 16.0),
        egui::Align2::LEFT_CENTER,
        "V2  ·  AMD EDITION",
        FontId::proportional(11.0),
        Color32::from_white_alpha(220),
    );
}

/// A rounded rectangle filled left to right from `a` to `b`.
fn gradient(p: &egui::Painter, rect: egui::Rect, a: Color32, b: Color32, radius: f32) {
    p.rect_filled(rect, radius, a);
    let steps = 24;
    let inner = rect.shrink2(Vec2::new(radius, 0.0));
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let x0 = egui::lerp(inner.x_range(), t0);
        let x1 = egui::lerp(inner.x_range(), t1);
        let colour = lerp_colour(a, b, (t0 + t1) / 2.0);
        p.rect_filled(
            egui::Rect::from_x_y_ranges(x0..=x1 + 0.5, rect.y_range()),
            0.0,
            colour,
        );
    }
    let right = egui::Rect::from_x_y_ranges(inner.max.x..=rect.max.x, rect.y_range());
    p.rect_filled(
        right,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: radius as u8,
            se: radius as u8,
        },
        b,
    );
}

fn lerp_colour(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn play_button(ui: &mut egui::Ui, ready: bool) -> egui::Response {
    let size = Vec2::new(200.0, 54.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if ready {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    if ready {
        let lift = if response.hovered() { 1.0 } else { 0.0 };
        p.rect_filled(
            rect.translate(Vec2::new(0.0, 3.0)),
            14.0,
            Color32::from_black_alpha(90),
        );
        let rect = rect.translate(Vec2::new(0.0, -lift));
        gradient(p, rect, ACCENT, ACCENT_2, 14.0);
        paint_icon(
            p,
            Icon::Play,
            rect.center() - Vec2::new(38.0, 0.0),
            18.0,
            Color32::WHITE,
        );
        p.text(
            rect.center() + Vec2::new(12.0, 0.0),
            egui::Align2::CENTER_CENTER,
            "PLAY",
            FontId::proportional(22.0),
            Color32::WHITE,
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        p.rect_filled(rect, 14.0, Color32::from_rgb(40, 45, 58));
        paint_icon(
            p,
            Icon::Play,
            rect.center() - Vec2::new(38.0, 0.0),
            18.0,
            WEAK,
        );
        p.text(
            rect.center() + Vec2::new(12.0, 0.0),
            egui::Align2::CENTER_CENTER,
            "PLAY",
            FontId::proportional(22.0),
            WEAK,
        );
        response.on_hover_text("Pick the game folder first")
    }
}

fn stop_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(170.0, 54.0), Sense::click());
    let p = ui.painter();
    let fill = if response.hovered() {
        Color32::from_rgb(52, 58, 76)
    } else {
        Color32::from_rgb(40, 45, 58)
    };
    p.rect_filled(rect, 14.0, fill);
    p.rect_stroke(
        rect,
        14.0,
        Stroke::new(1.0, BAD.linear_multiply(0.8)),
        egui::StrokeKind::Inside,
    );
    paint_icon(
        p,
        Icon::Stop,
        rect.center() - Vec2::new(34.0, 0.0),
        14.0,
        BAD,
    );
    p.text(
        rect.center() + Vec2::new(12.0, 0.0),
        egui::Align2::CENTER_CENTER,
        "STOP",
        FontId::proportional(20.0),
        TEXT,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Paints `icon` centred on `c`, about `size` across.
fn paint_icon(p: &egui::Painter, icon: Icon, c: egui::Pos2, size: f32, colour: Color32) {
    use egui::{Shape, pos2, vec2};
    let h = size / 2.0;
    let thin = Stroke::new((size / 9.0).max(1.4), colour);
    match icon {
        Icon::Play => {
            let pts = vec![
                pos2(c.x - h * 0.7, c.y - h),
                pos2(c.x + h, c.y),
                pos2(c.x - h * 0.7, c.y + h),
            ];
            p.add(Shape::convex_polygon(pts, colour, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(
                egui::Rect::from_center_size(c, vec2(size, size)),
                2.0,
                colour,
            );
        }
        Icon::Display => {
            let screen =
                egui::Rect::from_center_size(c - vec2(0.0, h * 0.2), vec2(size, size * 0.66));
            p.rect_stroke(screen, 2.0, thin, egui::StrokeKind::Middle);
            p.line_segment([pos2(c.x, screen.max.y), pos2(c.x, c.y + h)], thin);
            p.line_segment(
                [pos2(c.x - h * 0.5, c.y + h), pos2(c.x + h * 0.5, c.y + h)],
                thin,
            );
        }
        Icon::Pad => {
            let body = egui::Rect::from_center_size(c, vec2(size * 1.15, size * 0.7));
            p.rect_stroke(body, size * 0.3, thin, egui::StrokeKind::Middle);
            let l = c - vec2(h * 0.55, 0.0);
            p.line_segment([l - vec2(h * 0.25, 0.0), l + vec2(h * 0.25, 0.0)], thin);
            p.line_segment([l - vec2(0.0, h * 0.25), l + vec2(0.0, h * 0.25)], thin);
            p.circle_filled(c + vec2(h * 0.45, -h * 0.12), size * 0.07, colour);
            p.circle_filled(c + vec2(h * 0.7, h * 0.14), size * 0.07, colour);
        }
        Icon::Tools => {
            for (i, knob) in [0.35, -0.3, 0.1].iter().enumerate() {
                let y = c.y - h * 0.7 + i as f32 * h * 0.7;
                p.line_segment([pos2(c.x - h, y), pos2(c.x + h, y)], thin);
                p.circle_filled(pos2(c.x + knob * size, y), size * 0.13, colour);
            }
        }
        Icon::Info => {
            p.circle_stroke(c, h, thin);
            p.circle_filled(c - vec2(0.0, h * 0.42), size * 0.07, colour);
            p.line_segment([c - vec2(0.0, h * 0.12), c + vec2(0.0, h * 0.5)], thin);
        }
        Icon::Check => {
            let s = Stroke::new((size / 6.0).max(1.6), colour);
            p.line(
                vec![
                    pos2(c.x - h * 0.8, c.y),
                    pos2(c.x - h * 0.2, c.y + h * 0.6),
                    pos2(c.x + h * 0.85, c.y - h * 0.6),
                ],
                s,
            );
        }
        Icon::Cross => {
            let s = Stroke::new((size / 6.0).max(1.6), colour);
            p.line_segment([c - vec2(h * 0.7, h * 0.7), c + vec2(h * 0.7, h * 0.7)], s);
            p.line_segment(
                [c + vec2(-h * 0.7, h * 0.7), c + vec2(h * 0.7, -h * 0.7)],
                s,
            );
        }
        Icon::Warn => {
            let pts = vec![
                pos2(c.x, c.y - h),
                pos2(c.x + h, c.y + h * 0.8),
                pos2(c.x - h, c.y + h * 0.8),
            ];
            p.add(Shape::convex_polygon(pts, colour, Stroke::NONE));
            let dark = Color32::from_rgb(30, 24, 8);
            p.line_segment(
                [pos2(c.x, c.y - h * 0.35), pos2(c.x, c.y + h * 0.25)],
                Stroke::new((size / 8.0).max(1.4), dark),
            );
            p.circle_filled(pos2(c.x, c.y + h * 0.52), size * 0.06, dark);
        }
    }
}

fn header(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(TEXT));
    ui.label(RichText::new(sub).size(14.0).color(WEAK));
    ui.add_space(14.0);
}

fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_EDGE))
        .corner_radius(14)
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title.to_uppercase())
                    .size(12.0)
                    .strong()
                    .color(ACCENT_2),
            );
            ui.add_space(6.0);
            add(ui);
        });
    ui.add_space(14.0);
}

/// A label and a drop-down of `choices` in a two-column grid.
fn row(ui: &mut egui::Ui, name: &str, id: &str, value: &mut String, choices: &[Choice]) {
    ui.label(RichText::new(name).color(TEXT));
    egui::ComboBox::from_id_salt(id)
        .width(280.0)
        .selected_text(config::label(choices, value))
        .show_ui(ui, |ui| {
            for (v, words) in choices {
                ui.selectable_value(value, (*v).to_owned(), *words);
            }
        });
    ui.end_row();
}

fn badge(ui: &mut egui::Ui, text: &str, colour: Color32) {
    egui::Frame::new()
        .fill(colour.linear_multiply(0.25))
        .stroke(Stroke::new(1.0, colour))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(colour));
        });
}

/// A line of `text` after a painted `icon`, wrapping under itself.
fn icon_line(ui: &mut egui::Ui, icon: Icon, text: &str, colour: Color32) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::hover());
        paint_icon(ui.painter(), icon, rect.center(), 11.0, colour);
        ui.add(egui::Label::new(RichText::new(text).color(colour)).wrap());
    });
}

fn ok_line(ui: &mut egui::Ui, text: &str) {
    icon_line(ui, Icon::Check, text, GOOD);
}

fn bad_line(ui: &mut egui::Ui, text: &str) {
    icon_line(ui, Icon::Cross, text, BAD);
}

fn warn_line(ui: &mut egui::Ui, text: &str) {
    icon_line(ui, Icon::Warn, text, WARN);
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

fn frame_rate_words(rate: &str) -> String {
    match rate {
        "" => "frame rate from F10".into(),
        r => config::label(config::FRAME_RATES, r),
    }
}

fn status_line(phase: &Phase) -> (Color32, String) {
    match phase {
        Phase::Idle => (WEAK, "Ready".into()),
        Phase::Preparing => (WARN, "Starting...".into()),
        Phase::Running { pid, since } => {
            let s = since.elapsed().as_secs();
            (
                GOOD,
                format!("Playing  ·  {}:{:02}  ·  pid {pid}", s / 60, s % 60),
            )
        }
        Phase::Ended {
            code: Some(0),
            after,
            ..
        } => (
            WEAK,
            format!("Game closed after {} min", after.as_secs() / 60),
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

fn line_colour(line: &str) -> Color32 {
    if line.contains("ERROR") || line.contains("panicked") {
        BAD
    } else if line.contains("WARN") {
        WARN
    } else if line.starts_with("[launcher]")
        || line.starts_with("[setup]")
        || line.starts_with("[zip-logs]")
    {
        ACCENT_2
    } else {
        WEAK
    }
}

/// The window's icon: the launcher's gradient with a skyline, drawn here so
/// the executable needs no image file.
pub fn icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let towers = [(6, 20, 34), (20, 30, 18), (32, 42, 28), (44, 56, 40)];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 / (N - 1) as f32, y as f32 / (N - 1) as f32);
            // Rounded square.
            let r = 12.0;
            let dx = (x as f32).min((N - 1 - x) as f32);
            let dy = (y as f32).min((N - 1 - y) as f32);
            let inside = dx >= r || dy >= r || (r - dx).hypot(r - dy) <= r;
            if !inside {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let c = lerp_colour(ACCENT, ACCENT_2, (fx + fy) / 2.0);
            let tower = towers
                .iter()
                .any(|&(x0, x1, top)| x >= x0 && x < x1 && y >= top && y < 54);
            let c = if tower {
                lerp_colour(c, Color32::from_rgb(20, 10, 30), 0.75)
            } else {
                c
            };
            rgba.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
        }
    }
    egui::IconData {
        rgba,
        width: N,
        height: N,
    }
}
