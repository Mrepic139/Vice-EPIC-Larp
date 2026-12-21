//! Where the game's photos are kept: `Pictures\LarpCity V2\` (the Pictures
//! folder from the known-folder API, so a moved Pictures folder is
//! followed), and the other folders Windows keeps for the player.

use std::path::PathBuf;

/// The folder in Pictures the photos go to.
pub const FOLDER: &str = "LarpCity V2";

/// `Pictures\LarpCity V2`, as it would be (not made here).
pub fn where_kept() -> Result<PathBuf, String> {
    pictures().map(|p| p.join(FOLDER))
}

/// The Pictures folder, as Windows keeps it.
#[cfg(windows)]
fn pictures() -> Result<PathBuf, String> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures, "Pictures")
}

/// A folder Windows keeps for the player (`FOLDERID_*`): Pictures,
/// Downloads. `what` names it in the error.
#[cfg(windows)]
pub(crate) fn known_folder(id: &windows::core::GUID, what: &str) -> Result<PathBuf, String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the path Windows hands back is read once and freed with the
    // allocator it came from.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)
            .map_err(|e| format!("the {what} folder was not found: {e}"))?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as *const _));
        text.map(PathBuf::from)
            .map_err(|e| format!("the {what} folder's name could not be read: {e}"))
    }
}

/// Elsewhere (the preview): `~/Pictures`.
#[cfg(not(windows))]
fn pictures() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Pictures"))
        .ok_or_else(|| "no home folder".to_owned())
}
