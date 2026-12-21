//! The card out of the launcher: saved as a PNG to `Pictures\LarpCity V2\`
//! (the Pictures folder from the known-folder API, so a moved Pictures
//! folder is followed), copied to the clipboard as a device-independent
//! bitmap (CF_DIB), and that folder opened.

use std::path::{Path, PathBuf};

use super::raster::Canvas;

/// The folder in Pictures the cards go to.
pub const FOLDER: &str = "LarpCity V2";

/// A card's file name: `ViceLarp-benchmark-20261211-201503.png`. `what`
/// is kept to letters, digits and dashes.
pub fn file_name(what: &str, unix_secs: u64) -> String {
    let what: String = what
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let what = what
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let what = if what.is_empty() {
        "card".to_owned()
    } else {
        what
    };
    format!("ViceLarp-{what}-{}.png", crate::config::stamp(unix_secs))
}

/// The canvas as CF_DIB wants it: a BITMAPINFOHEADER (40 bytes, 32 bits a
/// pixel, BI_RGB) and the rows bottom-up in blue, green, red, alpha order.
pub fn dib(canvas: &Canvas) -> Vec<u8> {
    let (w, h) = (canvas.width as usize, canvas.height as usize);
    let size = w * h * 4;
    let mut out = Vec::with_capacity(40 + size);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(w as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&(h as i32).to_le_bytes()); // biHeight: bottom-up
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression: BI_RGB
    out.extend_from_slice(&(size as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&2835i32.to_le_bytes()); // 72 dpi across
    out.extend_from_slice(&2835i32.to_le_bytes()); // and down
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
    for y in (0..h).rev() {
        for p in canvas.rgba[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

/// `Pictures\LarpCity V2`, made if it is missing.
pub fn folder() -> Result<PathBuf, String> {
    let dir = pictures()?.join(FOLDER);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    Ok(dir)
}

/// Where [`folder`] is, without making it (the Tools page's Photos
/// folder button, which comes with the Tools page's own changes).
#[allow(dead_code)]
pub fn where_kept() -> Result<PathBuf, String> {
    pictures().map(|p| p.join(FOLDER))
}

/// Saves `png` as `name` in [`folder`]; where it went.
pub fn save(png: &[u8], name: &str) -> Result<PathBuf, String> {
    write_new(&folder()?.join(name), png)
}

/// Writes `bytes` to `path`, or to `name (2).png` and on when that is
/// taken: a file there is never written over, even one made a moment ago.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write as _;
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    for n in 1..1000 {
        let at = if n == 1 { path.to_owned() } else { path.with_file_name(format!("{stem} ({n}).png")) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&at) {
            Ok(mut f) => {
                return f.write_all(bytes).map(|()| at.clone()).map_err(|e| {
                    let _ = std::fs::remove_file(&at);
                    format!("{} could not be written: {e}", at.display())
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{} could not be written: {e}", at.display())),
        }
    }
    Err(format!("{} and 998 more names like it are taken", path.display()))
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

/// Puts the canvas on the clipboard as CF_DIB.
#[cfg(windows)]
pub fn copy(canvas: &Canvas) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_DIB: u32 = 8;
    let bytes = dib(canvas);
    // SAFETY: the memory is allocated, filled within its size and unlocked
    // before the clipboard takes it; it is freed here only when the clipboard
    // did not take it. The clipboard is closed on every path after it opened.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len())
            .map_err(|e| format!("no memory for the picture: {e}"))?;
        let at = GlobalLock(mem);
        if at.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err("the picture's memory could not be locked".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(mem);
        if let Err(e) = OpenClipboard(None) {
            let _ = GlobalFree(Some(mem));
            return Err(format!("the clipboard is busy: {e}"));
        }
        let result = EmptyClipboard()
            .and_then(|()| SetClipboardData(CF_DIB, Some(HANDLE(mem.0))))
            .map(|_| ())
            .map_err(|e| format!("the clipboard did not take the picture: {e}"));
        if result.is_err() {
            let _ = GlobalFree(Some(mem));
        }
        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn copy(_canvas: &Canvas) -> Result<(), String> {
    Err("Copying a picture works on Windows only.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_plain_and_stamped() {
        assert_eq!(
            file_name("Benchmark", 1_797_020_103),
            "ViceLarp-benchmark-20261211-201503.png"
        );
        assert_eq!(
            file_name("Run 41", 1_797_020_103),
            "ViceLarp-run-41-20261211-201503.png"
        );
        assert_eq!(
            file_name(" ../\\: ", 0),
            "ViceLarp-card-19700101-000000.png"
        );
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("larp-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.png");
        assert_eq!(write_new(&path, b"x").unwrap(), path);
        // Saving never writes over: the next free name.
        assert_eq!(write_new(&path, b"y").unwrap(), dir.join("card (2).png"));
        assert_eq!(write_new(&path, b"z").unwrap(), dir.join("card (3).png"));
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_clipboard_bitmap_is_bottom_up_bgra_after_its_header() {
        let mut c = Canvas::new(2, 2, [0, 0, 0]);
        // Top left red, bottom right blue.
        c.rgba[0..4].copy_from_slice(&[255, 0, 0, 255]);
        c.rgba[12..16].copy_from_slice(&[0, 0, 255, 255]);
        let d = dib(&c);
        assert_eq!(d.len(), 40 + 16);
        assert_eq!(u32::from_le_bytes(d[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(d[4..8].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(d[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(d[14..16].try_into().unwrap()), 32);
        assert_eq!(u32::from_le_bytes(d[16..20].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(d[20..24].try_into().unwrap()), 16);
        // The first row stored is the bottom one: black, then blue.
        assert_eq!(&d[40..48], &[0, 0, 0, 255, 255, 0, 0, 255]);
        // The last is the top one: red, then black.
        assert_eq!(&d[48..56], &[0, 0, 255, 255, 0, 0, 0, 255]);
    }
}
