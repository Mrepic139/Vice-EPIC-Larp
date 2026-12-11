//! The game's frame rate now, as larp writes it to `logs\live.txt` every
//! 5 s while the title runs (`larp_core::live`), read back for the Play page
//! and the Discord status.
//!
//! A file is believed only while it is fresh: written in the last
//! [`STALE`] by a process that is still running. One a crash left behind,
//! or one from an earlier run, says nothing. The launcher reads it only
//! while the game it started runs.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// The file's name in the logs folder.
pub const FILE: &str = "live.txt";
/// A file not rewritten for this long is left unread (larp writes it every
/// 5 s).
pub const STALE: Duration = Duration::from_secs(15);
/// larp's file is a few lines; anything larger is not its.
const LARGEST: u64 = 4096;

/// What the file says; a figure it does not hold is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub pid: Option<u32>,
    /// The title's own frames a second.
    pub game_fps: Option<f64>,
    /// On screen: with frame generation, the title's times what it shows
    /// for each.
    pub fps: Option<f64>,
    /// Pictures shown for each of the title's frames, 2 and up (absent:
    /// frame generation off).
    pub frame_generation: Option<u32>,
    /// The card, short (`RX 9070`).
    pub gpu: Option<String>,
}

/// A frame rate a game could have.
fn rate(v: &str) -> Option<f64> {
    v.parse::<f64>()
        .ok()
        .filter(|r| r.is_finite() && (0.0..100_000.0).contains(r))
}

impl Live {
    /// Reads the file's text; unknown keys and values that are not numbers
    /// are skipped, each on its own.
    pub fn parse(text: &str) -> Live {
        let mut live = Live::default();
        for line in text.lines().map(str::trim) {
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "pid" => live.pid = value.parse().ok().filter(|p| *p != 0),
                "game_fps" => live.game_fps = rate(value),
                "fps" => live.fps = rate(value),
                "frame_generation" => {
                    live.frame_generation = value
                        .trim_end_matches(['x', 'X'])
                        .parse()
                        .ok()
                        .filter(|n| (2..=16).contains(n));
                }
                "gpu" => {
                    let name: String = value.chars().filter(|c| !c.is_control()).take(40).collect();
                    live.gpu = (!name.trim().is_empty()).then(|| name.trim().to_owned());
                }
                _ => {}
            }
        }
        live
    }

    /// The title's own rate rounded as a status line writes it: `118`;
    /// none when it is not known or the title shows nothing (paused, a
    /// loading screen that does not present).
    pub fn game_fps_whole(&self) -> Option<u32> {
        whole(self.game_fps)
    }

    /// The rate on screen rounded: `236`.
    pub fn fps_whole(&self) -> Option<u32> {
        whole(self.fps)
    }
}

fn whole(v: Option<f64>) -> Option<u32> {
    v.map(f64::round).filter(|r| *r >= 1.0).map(|r| r as u32)
}

/// Whether a file `age` old, written by `pid`, is believed: written in the
/// last [`STALE`] by a process `alive` says still runs. A file without a pid
/// or a time is not.
pub fn fresh(pid: Option<u32>, age: Option<Duration>, alive: impl Fn(u32) -> bool) -> bool {
    match (pid, age) {
        (Some(pid), Some(age)) => age <= STALE && alive(pid),
        _ => false,
    }
}

/// The file in `logs` if it is fresh. `game` is the larp.exe the launcher
/// started and waits on: running, so its pid is alive without asking.
pub fn read(logs: &Path, game: u32, now: SystemTime) -> Option<Live> {
    let path = logs.join(FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > LARGEST {
        return None;
    }
    // A time a little ahead of the clock (another clock, a rounding) is
    // taken as now.
    let age = meta
        .modified()
        .ok()
        .map(|written| now.duration_since(written).unwrap_or(Duration::ZERO));
    let live = Live::parse(&std::fs::read_to_string(&path).ok()?);
    fresh(live.pid, age, |pid| pid == game || alive(pid)).then_some(live)
}

/// Whether process `pid` runs.
#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is asked only for its exit code and closed here.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let running =
            GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        running
    }
}

/// Whether process `pid` runs (Linux: its `/proc` entry is there).
#[cfg(not(windows))]
pub fn alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// larp-core's file, as `larp_core::live::text` writes it.
    const WRITTEN: &str = "# LarpCity V2: the game's frame rate now, rewritten every 5 s while it runs\nversion=1\n\
                           pid=4242\nseconds=5.0\ngame_fps=118.0\nfps=236.0\nframe_generation=2x\ngpu=RX 9070\n";

    #[test]
    fn the_file_is_read_as_larp_writes_it() {
        let live = Live::parse(WRITTEN);
        assert_eq!(
            live,
            Live {
                pid: Some(4242),
                game_fps: Some(118.0),
                fps: Some(236.0),
                frame_generation: Some(2),
                gpu: Some("RX 9070".into()),
            }
        );
        assert_eq!(
            (live.game_fps_whole(), live.fps_whole()),
            (Some(118), Some(236))
        );
    }

    #[test]
    fn a_bad_value_drops_that_figure_only() {
        let live =
            Live::parse("pid=12\ngame_fps=fast\nfps=NaN\nframe_generation=1x\ngpu=\nnew_key=1\n");
        assert_eq!(
            live,
            Live {
                pid: Some(12),
                ..Live::default()
            }
        );
        assert_eq!(
            Live::parse("pid=0\ngame_fps=-3\nfps=inf\n"),
            Live::default()
        );
        // A paused title presents nothing: no rate rather than 0 fps.
        assert_eq!(
            Live::parse("game_fps=0.0\nfps=0.4\n").game_fps_whole(),
            None
        );
        assert_eq!(Live::parse("fps=0.4\n").fps_whole(), None);
    }

    #[test]
    fn a_stale_file_or_a_gone_process_is_not_believed() {
        let alive = |pid: u32| pid == 7;
        let secs = |s| Some(Duration::from_secs(s));
        assert!(fresh(Some(7), secs(0), alive));
        assert!(fresh(Some(7), secs(15), alive));
        assert!(!fresh(Some(7), secs(16), alive), "older than 15 s");
        assert!(!fresh(Some(8), secs(1), alive), "its process is gone");
        assert!(!fresh(None, secs(1), alive), "no pid");
        assert!(!fresh(Some(7), None, alive), "no time");
    }

    #[test]
    fn the_file_on_disk_is_read_only_while_fresh() {
        let dir = std::env::temp_dir().join(format!("larpcity-live-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        assert_eq!(read(&dir, 4242, now), None, "no file");
        std::fs::write(dir.join(FILE), WRITTEN).unwrap();
        // The launcher's own game: believed without asking the system.
        assert_eq!(read(&dir, 4242, now).and_then(|l| l.pid), Some(4242));
        // Another pid that is not running (u32::MAX never is).
        std::fs::write(
            dir.join(FILE),
            WRITTEN.replace("4242", &u32::MAX.to_string()),
        )
        .unwrap();
        assert_eq!(read(&dir, 4242, now), None);
        // Written long before `now`.
        std::fs::write(dir.join(FILE), WRITTEN).unwrap();
        assert_eq!(read(&dir, 4242, now + Duration::from_secs(60)), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn this_process_is_alive() {
        assert!(alive(std::process::id()));
        assert!(!alive(u32::MAX));
    }
}
