//! The in-game benchmark's results: `benchmark-YYYYMMDD-HHMMSS.txt` in
//! `logs\`, beside the run's other logs, one `key=value` a line (the shared
//! format: `version`, `started`, `build`, `gpu`, `driver`, `cpu`,
//! `resolution`, `upscaler`, `frame_generation`, `frame_cap`, `scene`,
//! `seconds`, `game_frames`, `shown_frames`, `avg_fps`, `game_fps`,
//! `low1_fps`, `p99_ms`, `longest_ms`, `over_50ms`).
//!
//! Read leniently: `#` lines and keys it does not know are skipped, and a
//! value that does not read as its kind (a number that is not one, a
//! negative count) drops that field alone. A key that is missing stays
//! missing: nothing here fills it in.

use std::path::{Path, PathBuf};

/// The most results the Runs page lists, the newest first.
pub const LISTED: usize = 8;

/// A frame-rate cap as the file gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cap {
    Fps(u32),
    Uncapped,
}

/// One benchmark result; every field is what the file said, or none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bench {
    /// The file it was read from (its name, for the list).
    pub file: PathBuf,
    pub version: Option<u32>,
    /// When the capture started, in seconds since 1970 (UTC).
    pub started: Option<u64>,
    pub build: Option<String>,
    pub gpu: Option<String>,
    pub driver: Option<String>,
    pub cpu: Option<String>,
    pub resolution: Option<String>,
    pub upscaler: Option<String>,
    pub frame_generation: Option<String>,
    pub frame_cap: Option<Cap>,
    pub scene: Option<String>,
    /// The measured window, in seconds.
    pub seconds: Option<f64>,
    pub game_frames: Option<u64>,
    pub shown_frames: Option<u64>,
    /// Frames presented a second (with frame generation, the shown ones).
    pub avg_fps: Option<f64>,
    /// The game's own frames a second.
    pub game_fps: Option<f64>,
    pub low1_fps: Option<f64>,
    pub p99_ms: Option<f64>,
    pub longest_ms: Option<f64>,
    pub over_50ms: Option<u64>,
}

/// A figure: finite and not negative.
fn figure(v: &str) -> Option<f64> {
    v.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

/// Words: without control characters, at most 96 characters, none when
/// empty.
fn words(v: &str) -> Option<String> {
    let w: String = v.chars().filter(|c| !c.is_control()).take(96).collect();
    let w = w.trim();
    (!w.is_empty()).then(|| w.to_owned())
}

impl Bench {
    /// A result from a file's text.
    pub fn parse(text: &str) -> Bench {
        let mut b = Bench::default();
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "version" => b.version = value.parse().ok(),
                "started" => b.started = rfc3339(value),
                "build" => b.build = words(value),
                "gpu" => b.gpu = words(value),
                "driver" => b.driver = words(value),
                "cpu" => b.cpu = words(value),
                "resolution" => b.resolution = words(value),
                "upscaler" => b.upscaler = words(value),
                "frame_generation" => b.frame_generation = words(value),
                "frame_cap" => {
                    b.frame_cap = match value.to_ascii_lowercase().as_str() {
                        "uncapped" | "uncap" | "off" => Some(Cap::Uncapped),
                        v => v.parse().ok().filter(|&n: &u32| n > 0).map(Cap::Fps),
                    }
                }
                "scene" => b.scene = words(value),
                "seconds" => b.seconds = figure(value).filter(|&s| s > 0.0),
                "game_frames" => b.game_frames = value.parse().ok(),
                "shown_frames" => b.shown_frames = value.parse().ok(),
                "avg_fps" => b.avg_fps = figure(value),
                "game_fps" => b.game_fps = figure(value),
                "low1_fps" => b.low1_fps = figure(value),
                "p99_ms" => b.p99_ms = figure(value),
                "longest_ms" => b.longest_ms = figure(value),
                "over_50ms" => b.over_50ms = value.parse().ok(),
                _ => {}
            }
        }
        b
    }

    /// Whether frame generation was on, as the file says (none: it does
    /// not say).
    pub fn frame_generation_on(&self) -> Option<bool> {
        let fg = self.frame_generation.as_deref()?;
        Some(!matches!(
            fg.trim().to_ascii_lowercase().as_str(),
            "off" | "none" | "0" | "1x"
        ))
    }

    /// The list's name for it: `Benchmark · auto-drive, clear, 12:00`.
    pub fn title(&self) -> String {
        match &self.scene {
            Some(scene) => format!("Benchmark · {scene}"),
            None => "Benchmark".into(),
        }
    }

    /// Its figures in one line, as many as the file holds.
    pub fn figures_line(&self) -> String {
        let mut parts = Vec::new();
        let fg = self.frame_generation_on() == Some(true);
        if let Some(v) = self.avg_fps {
            parts.push(if fg {
                format!("{v:.1} fps shown")
            } else {
                format!("{v:.1} fps")
            });
        }
        if let Some(v) = self.game_fps.filter(|_| fg) {
            parts.push(format!("{v:.1} game fps"));
        }
        if let Some(v) = self.low1_fps {
            parts.push(format!("1% low {v:.1} fps"));
        }
        if let Some(v) = self.longest_ms {
            parts.push(format!("longest {v:.1} ms"));
        }
        parts.join(" · ")
    }

    /// The file's stamp (`20261211-201503`), for ordering results whose
    /// start is not given.
    fn stamp(&self) -> String {
        self.file
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("benchmark-"))
            .unwrap_or("")
            .to_owned()
    }
}

/// Whether `name` is a result's file name.
pub fn is_result(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("benchmark-") && lower.ends_with(".txt")
}

/// The results in `dir`, the newest first, at most [`LISTED`].
pub fn find(dir: &Path) -> Vec<Bench> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Bench> = entries
        .flatten()
        .filter(|e| is_result(&e.file_name().to_string_lossy()))
        .filter(|e| {
            e.metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 64 * 1024)
        })
        .filter_map(|e| {
            let text = std::fs::read(e.path()).ok()?;
            let mut b = Bench::parse(&String::from_utf8_lossy(&text));
            b.file = e.path();
            Some(b)
        })
        .collect();
    found.sort_by(|a, b| {
        (b.started.unwrap_or(0), b.stamp()).cmp(&(a.started.unwrap_or(0), a.stamp()))
    });
    found.truncate(LISTED);
    found
}

/// Seconds since 1970 for an RFC 3339 time (`2026-12-11T20:15:03Z`, with
/// `+hh:mm` instead of `Z`, or fractions of a second); none for anything
/// else.
pub fn rfc3339(text: &str) -> Option<u64> {
    let t = text.trim();
    let b = t.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = t.get(r)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let mut rest = &t[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &frac[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let o = rest.get(1..)?;
            if o.len() != 5 || o.as_bytes()[2] != b':' {
                return None;
            }
            let (oh, om): (i64, i64) = (o[..2].parse().ok()?, o[3..].parse().ok()?);
            if oh > 23 || om > 59 {
                return None;
            }
            sign * (oh * 3600 + om * 60)
        }
    };
    // Howard Hinnant's days_from_civil.
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + s - offset;
    u64::try_from(secs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared format's own example, word for word.
    pub const SAMPLE: &str = "version=1
started=2026-12-11T20:15:03Z
build=1054c9e9
gpu=AMD Radeon RX 9070
resolution=2560x1440
upscaler=FSR balanced
frame_generation=FSR 2x
frame_cap=120
scene=auto-drive, clear, 12:00
seconds=60.0
game_frames=7080
shown_frames=14160
avg_fps=236.0
game_fps=118.0
low1_fps=96.4
p99_ms=10.37
longest_ms=41.2
over_50ms=0
";

    #[test]
    fn the_formats_example_reads_whole() {
        let b = Bench::parse(SAMPLE);
        assert_eq!(b.version, Some(1));
        assert_eq!(b.started, Some(1_797_020_103));
        assert_eq!(b.build.as_deref(), Some("1054c9e9"));
        assert_eq!(b.gpu.as_deref(), Some("AMD Radeon RX 9070"));
        assert_eq!((b.driver.as_deref(), b.cpu.as_deref()), (None, None));
        assert_eq!(b.resolution.as_deref(), Some("2560x1440"));
        assert_eq!(b.upscaler.as_deref(), Some("FSR balanced"));
        assert_eq!(b.frame_generation.as_deref(), Some("FSR 2x"));
        assert_eq!(b.frame_generation_on(), Some(true));
        assert_eq!(b.frame_cap, Some(Cap::Fps(120)));
        assert_eq!(b.scene.as_deref(), Some("auto-drive, clear, 12:00"));
        assert_eq!(b.seconds, Some(60.0));
        assert_eq!((b.game_frames, b.shown_frames), (Some(7080), Some(14160)));
        assert_eq!((b.avg_fps, b.game_fps), (Some(236.0), Some(118.0)));
        assert_eq!((b.low1_fps, b.p99_ms), (Some(96.4), Some(10.37)));
        assert_eq!((b.longest_ms, b.over_50ms), (Some(41.2), Some(0)));
        assert_eq!(b.title(), "Benchmark · auto-drive, clear, 12:00");
        assert_eq!(
            b.figures_line(),
            "236.0 fps shown · 118.0 game fps · 1% low 96.4 fps · longest 41.2 ms"
        );
    }

    #[test]
    fn a_bad_value_drops_its_field_alone_and_unknown_keys_are_skipped() {
        let b = Bench::parse(
            "# a comment\nversion=2\nfuture_key=7\navg_fps=fast\nlow1_fps=-3\nlongest_ms=NaN\np99_ms=inf\n\
             game_frames=1.5\nover_50ms=-1\nseconds=0\nframe_cap=lots\nno equals sign\n=\ngame_fps= 59.9 \n\
             scene=\u{7}  manual drive  \ngpu=\nstarted=yesterday\n",
        );
        assert_eq!(b.version, Some(2));
        assert_eq!(b.game_fps, Some(59.9));
        assert_eq!(b.scene.as_deref(), Some("manual drive"));
        for missing in [b.avg_fps, b.low1_fps, b.longest_ms, b.p99_ms, b.seconds] {
            assert_eq!(missing, None);
        }
        assert_eq!(
            (b.game_frames, b.over_50ms, b.frame_cap),
            (None, None, None)
        );
        assert_eq!((b.gpu.as_deref(), b.started), (None, None));
        // Nothing said about frame generation: not "off", not "on".
        assert_eq!(b.frame_generation_on(), None);
        assert_eq!(b.title(), "Benchmark · manual drive");
    }

    #[test]
    fn caps_and_frame_generation_read_their_words() {
        let b = Bench::parse("frame_cap=uncapped\nframe_generation=off\n");
        assert_eq!(b.frame_cap, Some(Cap::Uncapped));
        assert_eq!(b.frame_generation_on(), Some(false));
        assert_eq!(Bench::parse("frame_cap=0").frame_cap, None);
        let empty = Bench::parse("");
        assert_eq!(empty, Bench::default());
        assert_eq!(empty.title(), "Benchmark");
        assert_eq!(empty.figures_line(), "");
    }

    #[test]
    fn rfc3339_times_read_as_utc_seconds() {
        assert_eq!(rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339("2026-12-11T20:15:03Z"), Some(1_797_020_103));
        assert_eq!(rfc3339("2026-12-11T20:15:03.250Z"), Some(1_797_020_103));
        assert_eq!(rfc3339("2026-12-11T21:15:03+01:00"), Some(1_797_020_103));
        assert_eq!(rfc3339("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        for bad in [
            "",
            "2026-12-11",
            "2026-13-11T20:15:03Z",
            "2026-12-11T20:15:03",
            "2026-12-11T20:15:03+1",
            "2026-12-11T2x:15:03Z",
            "2026-12-11T20:15:03.Z",
        ] {
            assert_eq!(rfc3339(bad), None, "{bad}");
        }
        // The launcher's own clock reads it back the same.
        assert_eq!(crate::config::stamp(1_797_020_103), "20261211-201503");
    }

    #[test]
    fn results_are_found_newest_first() {
        let dir = std::env::temp_dir().join(format!("larp-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("benchmark-20261210-100000.txt"), "avg_fps=60\n").unwrap();
        std::fs::write(
            dir.join("benchmark-20261211-201503.txt"),
            "started=2026-12-11T20:15:03Z\navg_fps=120\n",
        )
        .unwrap();
        std::fs::write(dir.join("play.log"), "not a result").unwrap();
        std::fs::write(dir.join("benchmark-notes.md"), "not a result").unwrap();
        let found = find(&dir);
        assert_eq!(
            found.iter().map(|b| b.avg_fps).collect::<Vec<_>>(),
            [Some(120.0), Some(60.0)]
        );
        assert!(found[0].file.ends_with("benchmark-20261211-201503.txt"));
        assert!(find(&dir.join("nowhere")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
