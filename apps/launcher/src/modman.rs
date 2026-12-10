//! The launcher's mod manager: list the mods the runtime would load, and turn
//! each on or off, without the player leaving for a file explorer.
//!
//! The runtime (`apps/larp/src/mods.rs`) loads every `.dll` and `.asi` from
//! `<larp-root>\mods`, `<larp-root>\bin\mods` and `%LOCALAPPDATA%\larp\mods`,
//! deduplicated by file name. This mirrors that view, and disables a mod by
//! renaming it to `…​.off` — a name the loader ignores — so turning it off and
//! on again is lossless and needs no list to maintain.
//!
//! The classification is a pure function over file names, tested on any host;
//! only the directory list and the rename touch the disk.

use std::path::{Path, PathBuf};

/// A mod file found in one of the mods folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntry {
    /// The file name as it is (or would be) when enabled, e.g. `trainer.dll`.
    pub display: String,
    /// The file on disk right now (ends in `.off` when disabled).
    pub path: PathBuf,
    pub enabled: bool,
}

/// Is this file name a mod, and if so its enabled name and whether it is on?
/// `trainer.dll` → on; `trainer.asi` → on; `trainer.dll.off` → off; anything
/// else → not a mod.
pub fn classify(name: &str) -> Option<(String, bool)> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".dll") || lower.ends_with(".asi") {
        return Some((name.to_owned(), true));
    }
    if let Some(stem) = lower.strip_suffix(".off") {
        if stem.ends_with(".dll") || stem.ends_with(".asi") {
            // Keep the original case of the enabled name.
            let enabled = &name[..name.len() - ".off".len()];
            return Some((enabled.to_owned(), false));
        }
    }
    None
}

/// The file name a mod takes when turned off.
pub fn disabled_name(enabled: &str) -> String {
    format!("{enabled}.off")
}

/// One directory's file names turned into mod entries (non-mods dropped).
fn entries_of(dir: &Path, names: &[String]) -> Vec<ModEntry> {
    names
        .iter()
        .filter_map(|n| {
            classify(n).map(|(display, enabled)| ModEntry {
                display,
                path: dir.join(n),
                enabled,
            })
        })
        .collect()
}

/// Merge several folders' listings into one view, deduplicated by the enabled
/// name (case-insensitively, first folder wins — the order the runtime loads
/// them), sorted by name. `folders` is `(dir, file-names-in-it)`.
pub fn collect(folders: &[(PathBuf, Vec<String>)]) -> Vec<ModEntry> {
    let mut out: Vec<ModEntry> = Vec::new();
    for (dir, names) in folders {
        for e in entries_of(dir, names) {
            if !out
                .iter()
                .any(|k| k.display.eq_ignore_ascii_case(&e.display))
            {
                out.push(e);
            }
        }
    }
    out.sort_by(|a, b| a.display.to_ascii_lowercase().cmp(&b.display.to_ascii_lowercase()));
    out
}

/// The mods folders, in the order the runtime loads them: beside the Larp
/// root, in `bin\`, and (on Windows) under the user's local app data.
pub fn mod_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("mods"), root.join("bin").join("mods")];
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("larp").join("mods"));
    }
    dirs
}

/// Read the mods folders off the disk and return the merged, sorted view.
pub fn scan(root: &Path) -> Vec<ModEntry> {
    let folders: Vec<(PathBuf, Vec<String>)> = mod_dirs(root)
        .into_iter()
        .map(|dir| {
            let names = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            (dir, names)
        })
        .collect();
    collect(&folders)
}

/// Turn a mod on or off by renaming it (`…​.off` when off). Returns the file's
/// new path. A no-op rename (already in the wanted state) still succeeds.
pub fn set_enabled(entry: &ModEntry, enable: bool) -> std::io::Result<PathBuf> {
    if enable == entry.enabled {
        return Ok(entry.path.clone());
    }
    let dir = entry.path.parent().unwrap_or_else(|| Path::new("."));
    let target = if enable {
        dir.join(&entry.display)
    } else {
        dir.join(disabled_name(&entry.display))
    };
    std::fs::rename(&entry.path, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_knows_dll_asi_and_off() {
        assert_eq!(classify("trainer.dll"), Some(("trainer.dll".into(), true)));
        assert_eq!(classify("hook.asi"), Some(("hook.asi".into(), true)));
        assert_eq!(classify("Trainer.DLL"), Some(("Trainer.DLL".into(), true)));
        assert_eq!(classify("trainer.dll.off"), Some(("trainer.dll".into(), false)));
        assert_eq!(classify("Hook.ASI.off"), Some(("Hook.ASI".into(), false)));
        assert_eq!(classify("readme.txt"), None);
        assert_eq!(classify("notes.off"), None); // .off but not of a mod
        assert_eq!(classify("data.pak"), None);
    }

    #[test]
    fn disabled_name_appends_off() {
        assert_eq!(disabled_name("trainer.dll"), "trainer.dll.off");
    }

    #[test]
    fn collect_dedupes_by_name_first_folder_wins_and_sorts() {
        let a = PathBuf::from("C:/Larp/mods");
        let b = PathBuf::from("C:/Larp/bin/mods");
        let folders = vec![
            (
                a.clone(),
                vec!["zebra.dll".to_owned(), "alpha.asi".to_owned(), "note.txt".to_owned()],
            ),
            (
                b.clone(),
                // alpha.asi repeats (ignored — a wins); beta is new.
                vec!["alpha.asi".to_owned(), "beta.dll.off".to_owned()],
            ),
        ];
        let got = collect(&folders);
        assert_eq!(got.len(), 3, "{got:?}");
        // Sorted: alpha, beta, zebra.
        assert_eq!(got[0].display, "alpha.asi");
        assert_eq!(got[0].path, a.join("alpha.asi"));
        assert!(got[0].enabled);
        assert_eq!(got[1].display, "beta.dll");
        assert!(!got[1].enabled, "beta is the .off copy");
        assert_eq!(got[2].display, "zebra.dll");
    }

    #[test]
    fn mod_dirs_lists_root_and_bin() {
        let dirs = mod_dirs(Path::new("C:/Larp"));
        assert!(dirs.contains(&PathBuf::from("C:/Larp/mods")));
        assert!(dirs.contains(&PathBuf::from("C:/Larp").join("bin").join("mods")));
    }

    #[test]
    fn set_enabled_on_an_already_right_state_is_a_noop() {
        let e = ModEntry {
            display: "x.dll".into(),
            path: PathBuf::from("C:/Larp/mods/x.dll"),
            enabled: true,
        };
        // Wants enabled, already enabled: returns the same path, touches nothing.
        assert_eq!(set_enabled(&e, true).unwrap(), e.path);
    }
}
