//! "Offer to resume where I left off": the launcher's half. GG Extras keeps
//! `resume.txt` in `%LOCALAPPDATA%\larp\quick-resume` while you play and,
//! when the `on` file the launcher writes there is present, offers it at the
//! next start. The launcher only writes that switch and reads when the spot
//! was kept, for the Play page.
//!
//! `resume.txt`, as GG Extras writes it about every ten seconds:
//!
//! ```text
//! larp-quick-resume 1
//! saved 1765400000
//! spot -1210.5 342.0 31.2 1.571
//! vehicle 00000000a1b2c3d4
//! clock 21 40
//! weather 1a2b3c4d
//! end
//! ```

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_BYTES: u64 = 4096;

static OFFERED: AtomicBool = AtomicBool::new(false);

/// The switch on the Play page as it is now; the window sets it every
/// frame, the run reads it when it writes the flag.
pub fn set_offered(on: bool) {
    OFFERED.store(on, Ordering::Relaxed);
}

pub fn offered() -> bool {
    OFFERED.load(Ordering::Relaxed)
}

/// The folder the launcher and GG Extras share for Quick Resume.
pub fn folder() -> Option<PathBuf> {
    crate::phonemap::local_folder("quick-resume")
}

/// Turns the offer on (the `on` file there) or off (no file).
pub fn write_flag(on: bool) -> std::io::Result<()> {
    let Some(dir) = folder() else {
        return Ok(());
    };
    let flag = dir.join("on");
    if on {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(flag, b"larp-quick-resume on\n")
    } else {
        match std::fs::remove_file(flag) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// When the spot in `text` was kept (seconds since 1970), for a whole file.
fn saved_at(text: &str) -> Option<u64> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()? != "larp-quick-resume 1" {
        return None;
    }
    let mut saved = None;
    let mut spot = false;
    for line in lines {
        let mut parts = line.split_ascii_whitespace();
        match parts.next()? {
            "saved" => saved = parts.next()?.parse::<u64>().ok().filter(|&t| t > 0),
            "spot" => {
                spot = parts
                    .filter_map(|p| p.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .count()
                    == 4
            }
            "end" => return saved.filter(|_| spot),
            _ => {}
        }
    }
    None
}

/// When GG Extras last kept a spot, if it has one.
pub fn last_saved() -> Option<u64> {
    let path = folder()?.join("resume.txt");
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    saved_at(&std::fs::read_to_string(path).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn the_kept_spots_time_is_read_from_a_whole_file_only() {
        let good = "larp-quick-resume 1\nsaved 1765400000\nspot -1210.5 342.0 31.2 1.571\n\
                    vehicle 00000000a1b2c3d4\nclock 21 40\nweather 1a2b3c4d\nend\n";
        assert_eq!(saved_at(good), Some(1_765_400_000));
        assert_eq!(saved_at(&good.replace('\n', "\r\n")), Some(1_765_400_000));
        assert_eq!(saved_at(&good[..good.len() - 4]), None, "half written");
        assert_eq!(
            saved_at(&good.replace("spot -1210.5 342.0 31.2 1.571", "spot 1 2 3")),
            None
        );
        assert_eq!(
            saved_at(&good.replace("saved 1765400000", "saved soon")),
            None
        );
        assert_eq!(
            saved_at(&good.replace("quick-resume 1", "quick-resume 2")),
            None
        );
        assert_eq!(saved_at(""), None);
    }

    #[test]
    fn both_switches_are_kept_in_launcher_ini_and_start_off() {
        let off = Settings::default();
        assert!(!off.phone_map && !off.offer_resume);
        let on = Settings {
            phone_map: true,
            offer_resume: true,
            ..Settings::default()
        };
        let back = Settings::parse(&on.to_ini());
        assert!(back.phone_map && back.offer_resume);
        assert!(!Settings::parse(&off.to_ini()).phone_map);
    }
}
