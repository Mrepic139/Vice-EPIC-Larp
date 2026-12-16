//! The test's report as a person reads it: plain text in sections, a name
//! and its value a line. Every value from the PC or its logs passes through
//! [`strip`] on its way in; the report's own words hold nothing of the
//! player's, so they are left as written.

use std::fmt::Write as _;

use super::collect::LogFacts;
use super::strip::{Private, strip};
use super::{End, Running, steps};
use crate::bench::{Bench, Cap};
use crate::fmt;
use crate::runs::{self, HEAVIEST_SHOWN};

/// What the launcher knows of this PC itself, for what the log does not
/// say (a run the launcher did not see to its end, an older larp).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pc {
    pub card: Option<crate::gpu::Card>,
    pub refresh_hz: Option<u32>,
    pub ram_gib: Option<u64>,
    pub cpu: Option<String>,
    /// Windows as its registry names it: `Windows 11 24H2, build 26100.2605`.
    pub windows: Option<String>,
    /// The launcher's version, and its commit when the build has one.
    pub launcher: String,
    /// What the Tools page's "This PC" reads besides (`crate::telemetry::
    /// report_rows`): cores and threads, Wine, the power plan.
    pub more: Vec<(String, String)>,
}

/// Everything the report says.
#[derive(Debug, Clone)]
pub struct Facts<'a> {
    /// When it is written, in seconds since 1970.
    pub written: u64,
    pub run: &'a Running,
    /// The play log of the run (`logs\play.log`), when one was found.
    pub log: Option<String>,
    pub lines: LogFacts,
    /// The run's benchmarks, the newest first: the first is the result.
    pub benches: Vec<Bench>,
    pub pc: Pc,
}

/// Where a value starts on its line.
const VALUE_AT: usize = 20;

/// The report as it is built: its own words as written, every value
/// stripped of personal details.
struct Out<'a> {
    text: String,
    private: &'a Private,
}

impl Out<'_> {
    fn section(&mut self, title: &str) {
        let _ = write!(self.text, "\n[{title}]\n");
    }

    /// `name:` and its value, at [`VALUE_AT`].
    fn row(&mut self, name: &str, value: &str) {
        let name = format!("{name}:");
        let value = strip(value, self.private);
        // A long name keeps a space before its value.
        let width = VALUE_AT.max(name.chars().count() + 1);
        let _ = writeln!(self.text, "{name:<width$}{value}");
    }

    /// A line of the report's own words.
    fn note(&mut self, words: &str) {
        self.text.push_str(words);
        self.text.push('\n');
    }

    /// A line of values.
    fn line(&mut self, value: &str) {
        let value = strip(value, self.private);
        self.note(&value);
    }
}

/// The parts of larp's `gpu` line: the card's name, the driver, and the
/// card's own memory in MB.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub driver: Option<String>,
    pub vram_mb: Option<u64>,
}

/// larp's `gpu` line after its name: `AMD Radeon RX 9070 XT (vendor
/// 0x1002, device 0x7550), driver 32.0.21001.9005, 16304 MB of its own
/// memory, ...`.
pub fn gpu(line: &str) -> Gpu {
    let name = line.split(" (vendor ").next().unwrap_or(line).trim().to_owned();
    let driver = line
        .split(", driver ")
        .nth(1)
        .map(|rest| rest.split(", ").next().unwrap_or(rest).trim().to_owned())
        .filter(|d| !d.is_empty() && !d.starts_with("version not given"));
    let vram_mb = line
        .find(" MB of its own memory")
        .and_then(|at| line[..at].rsplit([' ', ',']).next()?.parse().ok());
    Gpu { name, driver, vram_mb }
}

/// `16,304 MB (15.9 GB)`.
fn megabytes(mb: u64) -> String {
    format!("{} MB ({:.1} GB)", fmt::count(mb), mb as f64 / 1024.0)
}

/// How the game ended, in words.
fn ended(end: &End) -> String {
    let how = match (end.stopped, end.code) {
        (true, _) => "stopped from the launcher".to_owned(),
        (false, Some(0)) => "closed normally".to_owned(),
        (false, Some(code)) => format!("ended with an error (code {code})"),
        (false, None) => "ended without an exit code".to_owned(),
    };
    format!("{}, after {}, {how}", runs::when(end.at), fmt::play_time(end.seconds))
}

/// A bar of `#` as long as `share` of [`BAR`] characters, one at least.
fn bar(share: f64) -> String {
    const BAR: usize = 20;
    let n = ((share.clamp(0.0, 1.0) * BAR as f64).round() as usize).max(1);
    format!("{:<BAR$}", "#".repeat(n))
}

/// A switch the run started with, in words, if it was kept.
fn switch(run: &Running, key: &str) -> Option<String> {
    run.switches
        .iter()
        .find(|(k, _)| k == key)
        .map(|(k, v)| runs::words(k, v))
}

/// The report's text.
pub fn text(f: &Facts, private: &Private) -> String {
    let mut out = Out {
        text: String::new(),
        private,
    };
    let r = f.run;
    out.note("ViceLarp PC test report");
    out.note(&format!(
        "Written {}. User name, computer name, folders and e-mail addresses are taken out: it can be sent as it is.",
        runs::when(f.written)
    ));

    out.section("Test");
    out.row("game started", &runs::when(r.launched));
    match &r.end {
        Some(end) => out.row("game closed", &ended(end)),
        None => out.row(
            "game closed",
            "not seen: the launcher was closed during the test, so its log may stop early",
        ),
    }
    out.row("shaders", if r.shaders.is_empty() { "not known" } else { &r.shaders });
    out.row("log", f.log.as_deref().unwrap_or("none found for this run"));

    out.section("Benchmark");
    match f.benches.first() {
        Some(b) => bench(&mut out, b, &f.benches[1..]),
        None => {
            out.note("benchmark: not run");
            if r.menu {
                let s = steps(&r.key, r.chord);
                out.note("No benchmark result was saved while the test's game ran. Next time, in free roam:");
                out.line(&format!("  {}", s[1]));
                out.line(&format!("  {}", s[2]));
            } else {
                out.note("The in-game menus were off (the Mod Menu switch was off), and the benchmark is in GG Mod.");
            }
        }
    }

    out.section("Whole run");
    match &f.lines.frames {
        Some(w) => {
            out.note("The game's own figures over the whole run. \"Where frame time goes\" was on for it, which costs a few fps.");
            out.row("average", &format!("{:.1} fps", w.average_fps));
            out.row("99th percentile", &format!("{:.2} ms", w.p99_ms));
            out.row("1% low", &format!("{:.1} fps", w.low1_fps));
            if let Some(shown) = w.on_screen_fps {
                out.row("on screen", &format!("about {shown:.0} fps"));
            }
            if let Some(busy) = w.card_busy {
                let limit = w.card_at_limit.map(|l| format!(", at its limit {l:.0}% of the time")).unwrap_or_default();
                out.row("card busy", &format!("{busy:.0}%{limit}"));
            }
            if let Some(n) = w.compiled {
                out.row("compiled", &format!("{} pipelines during the run", fmt::count(n)));
            }
        }
        None => out.row(
            "whole run",
            "not in the log (the game logs it as it closes; a run cut short or a launcher closed meanwhile has none)",
        ),
    }

    out.section("What ran");
    let b = f.benches.first();
    out.row(
        "upscaler version",
        &f.lines
            .upscaler
            .as_ref()
            .map_or_else(|| "none answered the game in this run".to_owned(), |v| format!("{v}, the one that answered the game")),
    );
    let pick = |from_bench: Option<String>, key: &str| {
        from_bench.or_else(|| switch(r, key)).unwrap_or_else(|| "not known".to_owned())
    };
    out.row("upscaler", &pick(b.and_then(|b| b.upscaler.clone()), "upscaler"));
    out.row(
        "frame generation",
        &pick(b.and_then(|b| b.frame_generation.clone()), "frame_generation"),
    );
    out.row("resolution", &pick(b.and_then(|b| b.resolution.clone()), "resolution"));
    let cap = b.and_then(|b| b.frame_cap).map(|c| match c {
        Cap::Uncapped => "uncapped".to_owned(),
        Cap::Fps(n) => format!("{n} fps"),
    });
    out.row("frame cap", &pick(cap, "frame_rate"));
    if !r.switches.is_empty() {
        out.note("Settings the run started with:");
        for (key, value) in &r.switches {
            out.line(&format!("  {}: {}", runs::switch_label(key), runs::words(key, value)));
        }
    }

    out.section("Where frame time goes");
    match &f.lines.card_times {
        Some(t) => {
            if let Some(frames) = t.frames {
                out.note(&format!("The card's time per frame over {} frames, by kind of work.", fmt::count(frames as u64)));
            }
            for (name, q) in [("graphics queue", t.graphics), ("compute queue", t.compute)] {
                if let Some((ms, kinds)) = q {
                    out.row(name, &format!("{ms:.2} ms in {kinds} kinds"));
                }
            }
            let shown: Vec<_> = t.heaviest.iter().take(HEAVIEST_SHOWN).collect();
            let most = shown.iter().map(|e| e.ms).fold(0.0, f64::max);
            if !shown.is_empty() {
                out.note("The heaviest, in ms a frame:");
            }
            for e in shown {
                let share = if most > 0.0 { e.ms / most } else { 0.0 };
                let mut line = format!("  {:>7.3} ms  {}  {}", e.ms, bar(share), e.name);
                if let Some(words) = crate::cardtimes::explain(&e.name) {
                    let _ = write!(line, ": {words}");
                }
                out.line(&line);
            }
        }
        None => out.row(
            "where frame time goes",
            "not in the log (it is logged as the game closes; a run cut short or a launcher closed meanwhile has none)",
        ),
    }

    out.section("This PC");
    let g = f.lines.gpu.as_deref().map(gpu);
    let card = &f.pc.card;
    let name = g.as_ref().map(|g| g.name.clone()).filter(|n| !n.is_empty()).or_else(|| card.as_ref().map(|c| c.name.clone()));
    let generation = card
        .as_ref()
        .filter(|c| name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&c.name)))
        .and_then(|c| c.amd_generation());
    match (name, generation) {
        (Some(n), Some(gen_)) => out.row("graphics card", &format!("{n} ({gen_})")),
        (Some(n), None) => out.row("graphics card", &n),
        (None, _) => out.row("graphics card", "not known"),
    }
    let vram = g.as_ref().and_then(|g| g.vram_mb).or_else(|| card.as_ref().map(|c| c.vram_mb));
    out.row("video memory", &vram.map_or_else(|| "not known".to_owned(), megabytes));
    out.row(
        "driver",
        g.as_ref().and_then(|g| g.driver.as_deref()).unwrap_or("not in the log"),
    );
    out.row(
        "processor",
        f.lines.cpu.as_deref().or(f.pc.cpu.as_deref()).unwrap_or("not known"),
    );
    match (&f.lines.memory, f.pc.ram_gib) {
        (Some(m), _) => out.row("memory", m),
        (None, Some(gib)) => out.row("memory", &format!("{gib} GB of RAM")),
        (None, None) => out.row("memory", "not known"),
    }
    match (&f.pc.windows, &f.lines.os) {
        (Some(w), Some(os)) => {
            out.row("windows", w);
            out.row("as the game saw it", os);
        }
        (Some(w), None) | (None, Some(w)) => out.row("windows", w),
        (None, None) => out.row("windows", "not known"),
    }
    if let Some(hz) = f.pc.refresh_hz {
        out.row("display", &format!("{hz} Hz"));
    }
    for (name, value) in &f.pc.more {
        out.row(name, value);
    }
    out.row("larp", f.lines.larp.as_deref().unwrap_or("not in the log"));
    out.row("launcher", &f.pc.launcher);
    out.text
}

/// The benchmark's section: its figures, and the others of the run in a
/// line each.
fn bench(out: &mut Out, b: &Bench, others: &[Bench]) {
    let fg = b.frame_generation_on() == Some(true);
    let file = b
        .file
        .file_name()
        .map(|n| format!("logs\\{}", n.to_string_lossy()))
        .unwrap_or_default();
    let mut what = format!("{} s, you drive", b.seconds.map_or_else(|| "60".to_owned(), |s| format!("{s:.0}")));
    if let Some(scene) = &b.scene {
        let _ = write!(what, " ({scene})");
    }
    out.row("benchmark", &what);
    if let Some(v) = b.avg_fps {
        out.row("average", &format!("{v:.1} fps{}", if fg { " shown" } else { "" }));
    }
    if let Some(v) = b.game_fps.filter(|_| fg) {
        out.row("game frames", &format!("{v:.1} fps (frame generation on)"));
    }
    let figure = |v: Option<f64>, unit: &str, places: usize| {
        v.map_or_else(|| "not in the file".to_owned(), |v| format!("{v:.places$} {unit}"))
    };
    out.row("1% low", &figure(b.low1_fps, "fps", 1));
    out.row("99th percentile", &figure(b.p99_ms, "ms", 2));
    out.row("longest freeze", &figure(b.longest_ms, "ms", 1));
    out.row(
        "frames over 50 ms",
        &b.over_50ms.map_or_else(|| "not in the file".to_owned(), fmt::count),
    );
    if let Some(n) = b.shown_frames.or(b.game_frames) {
        out.row("frames measured", &fmt::count(n));
    }
    out.row("file", &file);
    for other in others {
        let name = other.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.row("earlier in the run", &format!("{} (logs\\{name})", other.figures_line()));
    }
}

#[cfg(test)]
mod tests {
    use super::super::strip::{COMPUTER, EMAIL, GAME_FOLDER, LARP_FOLDER, USER, USER_FOLDER};
    use super::*;
    use crate::cardtimes::{CardTimes, Entry};
    use crate::run::FrameReport;

    const WRITTEN: u64 = 1_796_775_400;

    fn private() -> Private {
        Private {
            folders: vec![
                (r"C:\Users\Alex Smith".into(), USER_FOLDER),
                (r"D:\Games\The Game".into(), GAME_FOLDER),
                (r"C:\Users\Alex Smith\Desktop\Vice Larp".into(), LARP_FOLDER),
            ],
            user: Some("Alex Smith".into()),
            computer: Some("DESKTOP-AB12CD3".into()),
        }
    }

    fn running() -> Running {
        Running {
            launched: 1_796_774_399,
            card_times_before: false,
            shaders: "Prepared just before the test: every pipeline was built before play.".into(),
            key: "F9".into(),
            chord: true,
            menu: true,
            switches: vec![
                ("frame_rate".into(), "uncap".into()),
                ("upscaler".into(), "fsr".into()),
                ("frame_generation".into(), "2x".into()),
            ],
            end: Some(End { at: 1_796_775_299, code: Some(0), seconds: 900, stopped: false }),
        }
    }

    fn bench() -> Bench {
        Bench {
            // The folder above as this system writes one: only the name is reported.
            file: std::path::Path::new("Vice Larp").join("logs").join("benchmark-20261209-000459.txt"),
            started: Some(1_796_774_699),
            gpu: Some("AMD Radeon RX 9070 XT".into()),
            resolution: Some("2560x1440".into()),
            upscaler: Some("FSR 4 (Quality)".into()),
            frame_generation: Some("2x".into()),
            frame_cap: Some(Cap::Uncapped),
            scene: Some("manual drive".into()),
            seconds: Some(60.0),
            shown_frames: Some(8556),
            avg_fps: Some(142.6),
            game_fps: Some(71.3),
            low1_fps: Some(98.4),
            p99_ms: Some(11.42),
            longest_ms: Some(38.7),
            over_50ms: Some(0),
            ..Bench::default()
        }
    }

    fn lines() -> LogFacts {
        LogFacts {
            larp: Some("build v1.3.0-amd (AMD build), commit 0123456789ab".into()),
            os: Some("Windows 10.0 build 26100".into()),
            cpu: Some("AMD Ryzen 7 9700X 8-Core Processor, 16 logical processors".into()),
            memory: Some("32768 MB of RAM; commit limit 40960 MB (RAM and page file)".into()),
            gpu: Some(
                "AMD Radeon RX 9070 XT (vendor 0x1002, device 0x7550), driver 32.0.21001.9005, 16304 MB of its own \
                 memory, the system's budget for this process 15600 MB"
                    .into(),
            ),
            card_times: Some(CardTimes {
                frames: Some(10234.0),
                graphics: Some((6.12, 41)),
                compute: Some((1.05, 3)),
                heaviest: vec![
                    Entry { name: "draws".into(), ms: 2.41, stretches: Some(310.0), longest_ms: Some(0.9) },
                    Entry { name: "layer: upscaling".into(), ms: 1.203, stretches: None, longest_ms: None },
                ],
            }),
            upscaler: Some("FSR 4.0.2".into()),
            frames: Some(FrameReport {
                average_fps: 118.2,
                p99_ms: 14.8,
                low1_fps: 76.3,
                on_screen_fps: Some(236.0),
                compiled: Some(12),
                card_busy: Some(97.0),
                card_at_limit: Some(88.0),
                card_memory: None,
            }),
        }
    }

    fn pc() -> Pc {
        Pc {
            card: Some(crate::gpu::Card {
                name: "AMD Radeon RX 9070 XT".into(),
                vendor: crate::gpu::AMD,
                device: 0x7550,
                vram_mb: 16_304,
                driver: None,
            }),
            refresh_hz: Some(165),
            ram_gib: Some(31),
            cpu: Some("AMD Ryzen 7 9700X 8-Core Processor".into()),
            windows: Some("Windows 11 24H2, build 26100.2605".into()),
            launcher: "1.4.2, commit abcdef123456".into(),
            more: Vec::new(),
        }
    }

    /// The value of `name`'s row.
    fn row<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        let head = format!("{name}:");
        text.lines().find(|l| l.starts_with(&head)).map(|l| l[head.len()..].trim())
    }

    #[test]
    fn a_full_report_has_every_figure_asked_for() {
        let run = running();
        let f = Facts {
            written: WRITTEN,
            run: &run,
            log: Some("logs\\play.log".into()),
            lines: lines(),
            benches: vec![bench()],
            pc: pc(),
        };
        let text = text(&f, &private());
        for (name, value) in [
            ("game started", "2026-12-08 23:59 UTC"),
            ("game closed", "2026-12-09 00:14 UTC, after 15 min, closed normally"),
            ("benchmark", "60 s, you drive (manual drive)"),
            ("average", "142.6 fps shown"),
            ("game frames", "71.3 fps (frame generation on)"),
            ("1% low", "98.4 fps"),
            ("99th percentile", "11.42 ms"),
            ("longest freeze", "38.7 ms"),
            ("frames over 50 ms", "0"),
            ("file", "logs\\benchmark-20261209-000459.txt"),
            ("upscaler version", "FSR 4.0.2, the one that answered the game"),
            ("upscaler", "FSR 4 (Quality)"),
            ("frame generation", "2x"),
            ("resolution", "2560x1440"),
            ("frame cap", "uncapped"),
            ("graphics queue", "6.12 ms in 41 kinds"),
            ("graphics card", "AMD Radeon RX 9070 XT (RDNA 4)"),
            ("video memory", "16,304 MB (15.9 GB)"),
            ("driver", "32.0.21001.9005"),
            ("processor", "AMD Ryzen 7 9700X 8-Core Processor, 16 logical processors"),
            ("windows", "Windows 11 24H2, build 26100.2605"),
            ("as the game saw it", "Windows 10.0 build 26100"),
            ("display", "165 Hz"),
            ("larp", "build v1.3.0-amd (AMD build), commit 0123456789ab"),
            ("launcher", "1.4.2, commit abcdef123456"),
        ] {
            assert_eq!(row(&text, name), Some(value), "{name} in\n{text}");
        }
        // The whole run's figures follow the benchmark's, under their own heading.
        let whole = text.split("[Whole run]").nth(1).unwrap();
        assert_eq!(row(whole, "average"), Some("118.2 fps"));
        assert_eq!(row(whole, "card busy"), Some("97%, at its limit 88% of the time"));
        // The card's time as bars, the heaviest the longest.
        assert!(text.contains("    2.410 ms  ####################  draws: "), "{text}");
        assert!(text.contains("    1.203 ms  ##########            layer: upscaling"), "{text}");
        assert!(text.contains("  Frame-rate cap: uncapped"), "{text}");
        assert!(!text.contains("benchmark: not run"));
    }

    #[test]
    fn a_report_without_a_benchmark_says_so_and_how() {
        let run = Running { end: None, ..running() };
        let f = Facts {
            written: WRITTEN,
            run: &run,
            log: None,
            lines: LogFacts::default(),
            benches: Vec::new(),
            pc: pc(),
        };
        let text = text(&f, &private());
        assert!(text.contains("\n[Benchmark]\nbenchmark: not run\n"), "{text}");
        assert!(text.contains("Press F9 (RB + D-pad Down on a controller) to open GG Mod"), "{text}");
        assert!(row(&text, "game closed").is_some_and(|v| v.starts_with("not seen")));
        assert_eq!(row(&text, "log"), Some("none found for this run"));
        // What the log would have said comes from the launcher, or says it is not known.
        assert_eq!(row(&text, "graphics card"), Some("AMD Radeon RX 9070 XT (RDNA 4)"));
        assert_eq!(row(&text, "driver"), Some("not in the log"));
        assert_eq!(row(&text, "memory"), Some("31 GB of RAM"));
        assert_eq!(row(&text, "upscaler"), Some("AMD FSR"));
        assert_eq!(row(&text, "frame cap"), Some("uncapped"));
        assert!(row(&text, "whole run").is_some_and(|v| v.starts_with("not in the log")));
        // A name longer than the column keeps a space before its value.
        assert!(text.contains("\nwhere frame time goes: not in the log"), "{text}");

        let off = Running { menu: false, ..running() };
        let f = Facts { run: &off, ..f };
        let text = super::text(&f, &private());
        assert!(text.contains("The in-game menus were off"), "{text}");
    }

    #[test]
    fn nothing_personal_reaches_the_report() {
        let mut run = running();
        run.shaders = r"Preparing failed (C:\Users\Alex Smith\AppData\Local\Temp is full; mail alex@example.com)".into();
        run.switches.push(("resolution".into(), r"D:\Games\The Game".into()));
        let mut l = lines();
        l.cpu = Some("CPU of DESKTOP-AB12CD3".into());
        l.os = Some(r"Wine 9.0 on C:\Users\Alex Smith".into());
        if let Some(t) = l.card_times.as_mut() {
            t.heaviest[0].name = r"draws from D:\Games\The Game\shaders".into();
        }
        let mut b = bench();
        b.scene = Some("Alex Smith's drive".into());
        let mut other = bench();
        other.file = std::path::Path::new("Alex Smith").join("benchmark-20261209-000100.txt");
        let f = Facts {
            written: WRITTEN,
            run: &run,
            log: Some(r"C:\Users\Alex Smith\Desktop\Vice Larp\logs\play.log".into()),
            lines: l,
            benches: vec![b, other],
            pc: Pc { launcher: "1.4.2 for alex@example.com".into(), ..pc() },
        };
        let text = text(&f, &private());
        for secret in ["Alex", "Smith", "DESKTOP-AB12CD3", "alex@example.com", r"D:\Games", "Vice Larp"] {
            assert!(!text.to_lowercase().contains(&secret.to_lowercase()), "{secret} in\n{text}");
        }
        for word in [USER_FOLDER, GAME_FOLDER, LARP_FOLDER, USER, COMPUTER, EMAIL] {
            assert!(text.contains(word), "{word} in\n{text}");
        }
    }

    #[test]
    fn larps_gpu_line_gives_name_driver_and_memory() {
        let g = gpu(
            "NVIDIA GeForce RTX 5060 Laptop GPU (vendor 0x10de, device 0x2d19), driver 32.0.15.9144 (NVIDIA 591.44), \
             7899 MB of its own memory, the system's budget for this process 7131 MB",
        );
        assert_eq!(g.name, "NVIDIA GeForce RTX 5060 Laptop GPU");
        assert_eq!(g.driver.as_deref(), Some("32.0.15.9144 (NVIDIA 591.44)"));
        assert_eq!(g.vram_mb, Some(7899));
        let g = gpu(
            "AMD Radeon RX 7800 XT (vendor 0x1002, device 0x747e), driver version not given by the system, 16368 MB \
             of its own memory, budget not given by the system",
        );
        assert_eq!((g.driver, g.vram_mb), (None, Some(16_368)));
        let g = gpu("the adapter of the host device is not named by the system");
        assert_eq!((g.driver, g.vram_mb), (None, None));
    }

    #[test]
    fn how_the_game_ended_is_said() {
        let end = |code, stopped| End { at: 1_796_775_299, code, seconds: 61, stopped };
        assert!(ended(&end(Some(0), false)).ends_with("after 1 min, closed normally"));
        assert!(ended(&end(Some(3), false)).ends_with("ended with an error (code 3)"));
        assert!(ended(&end(None, true)).ends_with("stopped from the launcher"));
        assert!(ended(&end(None, false)).ends_with("ended without an exit code"));
    }

    #[test]
    fn bars_are_never_empty_and_never_too_long() {
        assert_eq!(bar(0.0).trim_end(), "#");
        assert_eq!(bar(1.0), "#".repeat(20));
        assert_eq!(bar(7.0), "#".repeat(20));
        assert_eq!(bar(0.5).len(), 20);
    }

    #[test]
    fn the_this_pc_facts_follow_the_display() {
        let run = running();
        let mut with_more = pc();
        with_more.more = vec![
            ("processor cores".into(), "8 cores, 16 threads".into()),
            ("power plan".into(), "Balanced".into()),
        ];
        let f = Facts { written: WRITTEN, run: &run, log: None, lines: lines(), benches: Vec::new(), pc: with_more };
        let out = text(&f, &private());
        assert_eq!(row(&out, "processor cores"), Some("8 cores, 16 threads"));
        assert_eq!(row(&out, "power plan"), Some("Balanced"));
        let display = out.find("display:").unwrap();
        assert!(out.find("processor cores:").unwrap() > display);
        // None known: no rows.
        let f = Facts { written: WRITTEN, run: &run, log: None, lines: lines(), benches: Vec::new(), pc: pc() };
        assert_eq!(row(&text(&f, &private()), "power plan"), None);
    }
}
