//! `LarpCity.exe` is `ViceLarp.exe` now. Copying the new package over a Larp
//! folder leaves the old exe beside the new one, and both read and write the
//! same `launcher.ini`: the old one drops every key it does not know (the
//! newer settings) when it saves. So ViceLarp renames an old `LarpCity.exe`
//! beside it to `LarpCity.exe.old` when it starts, once; that file can go.

use std::path::Path;

/// The launcher's name before ViceLarp.
pub const OLD: &str = "LarpCity.exe";
/// What [`OLD`] is renamed to.
pub const ASIDE: &str = "LarpCity.exe.old";

/// Renames `dir\LarpCity.exe` to `LarpCity.exe.old`, unless `me` (the
/// running exe's file name) is that very file. Whether it did.
pub fn retire(dir: &Path, me: &str) -> bool {
    if me.eq_ignore_ascii_case(OLD) {
        return false;
    }
    let old = dir.join(OLD);
    if !old.is_file() {
        return false;
    }
    // An older aside is older still.
    let aside = dir.join(ASIDE);
    if aside.is_file() {
        let _ = std::fs::remove_file(&aside);
    }
    std::fs::rename(&old, &aside).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vicelarp-oldname-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_old_larpcity_exe_beside_vicelarp_is_set_aside_once() {
        let dir = folder("aside");
        std::fs::write(dir.join(OLD), b"old").unwrap();
        std::fs::write(dir.join(ASIDE), b"older").unwrap();
        assert!(retire(&dir, "ViceLarp.exe"));
        assert!(!dir.join(OLD).exists());
        assert_eq!(std::fs::read(dir.join(ASIDE)).unwrap(), b"old");
        // Nothing left to do the next time.
        assert!(!retire(&dir, "ViceLarp.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_launcher_still_named_larpcity_exe_keeps_its_name() {
        let dir = folder("self");
        std::fs::write(dir.join(OLD), b"me").unwrap();
        assert!(!retire(&dir, "larpcity.exe"));
        assert!(dir.join(OLD).is_file());
        // And a folder without one is left as it is.
        let empty = folder("empty");
        assert!(!retire(&empty, "ViceLarp.exe"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&empty);
    }
}
