//! Photos (the GG API's `photo`): the next frame presented, as the player
//! sees it but with nothing of the layer's over it, saved as a PNG in
//! `Pictures\LarpCity V2\photo-YYYYMMDD-HHMMSS.png`.
//!
//! The frame is read where the present has put the title's picture (its
//! planes, and a photo filter: [`crate::photofilter`]) into the swap
//! chain's buffer and before any panel of the layer is drawn over it: a
//! copy into a readback buffer recorded in the present's own list. That
//! present is a plain one ([`asked`] makes it so, as a saved capture
//! frame does): frame generation steps aside for it, so the picture is the
//! title's own frame, never a generated one, and no generated frame is
//! being written into the buffer meanwhile (AMD's swap chain is paused for
//! the frame; Streamline's generates only at our Present, after the copy).
//!
//! The readback buffer is handed over through [`crate::host::retire`]: it
//! is let go once the submissions running then have finished (the present
//! waits for its list in this case anyway), and letting go of it sends it
//! to a thread of its own, which maps it, turns the texels into 8-bit sRGB
//! (HDR brought back to SDR: `larp_core::png::to_rgb8`), compresses and
//! writes the file. Nothing of that runs on the presenting thread.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// A photo is asked for and not yet read.
static ASKED: AtomicBool = AtomicBool::new(false);
/// What is told of a photo saved or not: its text, and whether it went well.
static TELL: OnceLock<fn(&str, bool)> = OnceLock::new();

/// Asks for a photo of the next frame presented. False if one is asked for
/// already and not yet read.
pub fn take() -> bool {
    !ASKED.swap(true, Ordering::AcqRel)
}

/// `tell` is called (from the photo thread) with "Photo saved" or why not.
pub fn tell_with(tell: fn(&str, bool)) {
    let _ = TELL.set(tell);
}

fn tell(text: &str, ok: bool) {
    if ok {
        // The notice shows even while the layer's panels are hidden for photos.
        crate::overlay::let_notices_through(2_600);
    }
    match TELL.get() {
        Some(f) => f(text, ok),
        None => tracing::info!("photo: {text}"),
    }
}

/// Whether the present now is to be read for a photo (a plain present).
pub(crate) fn asked() -> bool {
    ASKED.load(Ordering::Acquire)
}

/// The present reads the frame now: the request is taken.
pub(crate) fn taking() -> bool {
    ASKED.swap(false, Ordering::AcqRel)
}

/// A frame read back, sent to the photo thread once let go of
/// ([`crate::host::retire`]: once its copy has run).
struct Shot {
    buffer: Option<ID3D12Resource>,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    texels: Option<larp_core::png::Texels>,
}

// SAFETY: D3D12 resources are free-threaded; the buffer is mapped only on
// the photo thread, after its copy has run.
unsafe impl Send for Shot {}

impl Drop for Shot {
    fn drop(&mut self) {
        if self.buffer.is_none() {
            return;
        }
        let shot = Shot { buffer: self.buffer.take(), footprint: self.footprint, texels: self.texels };
        if let Some(mut back) = send(shot) {
            // Let go of here, not sent again.
            back.buffer = None;
            tell("Photo not saved: no thread to save it on", false);
        }
    }
}

/// The texels of a back buffer of `format`, as `crate::hdr` presents it.
fn texels_of(format: DXGI_FORMAT) -> Option<larp_core::png::Texels> {
    use larp_core::png::Texels;
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Texels::Rgba8,
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Texels::Bgra8,
        DXGI_FORMAT_R10G10B10A2_UNORM if crate::hdr::hdr_active() => {
            Texels::Rgb10a2Pq { paper_white: crate::hdr::paper_white() }
        }
        DXGI_FORMAT_R10G10B10A2_UNORM => Texels::Rgb10a2,
        DXGI_FORMAT_R16G16B16A16_FLOAT => Texels::Rgba16fScRgb { paper_white: crate::hdr::paper_white() },
        _ => return None,
    })
}

/// The frame read back into `buffer` by the present's list (`footprint`
/// its layout): saved on the photo thread once the list has run.
pub(crate) fn read(buffer: ID3D12Resource, footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
    let texels = texels_of(footprint.Footprint.Format);
    if texels.is_none() {
        tell("Photo not saved: the picture's format is not one photos read", false);
        return;
    }
    crate::host::retire(Shot { buffer: Some(buffer), footprint, texels });
}

/// Sends `shot` to the photo thread, started at the first; the shot back
/// if there is none.
fn send(shot: Shot) -> Option<Shot> {
    static SENDER: Mutex<Option<mpsc::Sender<Shot>>> = Mutex::new(None);
    let mut sender = SENDER.lock().unwrap_or_else(|e| e.into_inner());
    if sender.is_none() {
        let (to, from) = mpsc::channel::<Shot>();
        let started = std::thread::Builder::new().name("larp-photo".into()).spawn(move || {
            for shot in from {
                save(shot);
            }
        });
        if started.is_err() {
            return Some(shot);
        }
        *sender = Some(to);
    }
    let Some(to) = sender.as_ref() else { return Some(shot) };
    to.send(shot).err().map(|e| e.0)
}

/// Maps, converts, compresses and writes a photo; on the photo thread.
fn save(mut shot: Shot) {
    let (Some(buffer), Some(texels)) = (shot.buffer.take(), shot.texels) else { return };
    let f = shot.footprint.Footprint;
    let mut data = std::ptr::null_mut();
    let len = f.RowPitch as usize * (f.Height as usize - 1) + f.Width as usize * texels.bytes();
    // SAFETY: the copy into the buffer has run (it was let go through
    // `retire`); the mapping spans the footprint's rows and is read before
    // it is unmapped.
    let rgb = unsafe {
        let read = D3D12_RANGE { Begin: 0, End: len };
        if buffer.Map(0, Some(&read), Some(&mut data)).is_err() || data.is_null() {
            tell("Photo not saved: the picture could not be read", false);
            return;
        }
        let rows = std::slice::from_raw_parts(data.cast::<u8>().add(shot.footprint.Offset as usize), len);
        let rgb = larp_core::png::to_rgb8(texels, f.Width, f.Height, f.RowPitch as usize, rows);
        buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        rgb
    };
    drop(buffer);
    let Some(png) = rgb.and_then(|rgb| larp_core::png::encode_rgb8(f.Width, f.Height, &rgb)) else {
        tell("Photo not saved: the picture could not be encoded", false);
        return;
    };
    let Some(folder) = folder() else {
        tell("Photo not saved: no Pictures folder", false);
        return;
    };
    let path = free_name(&folder, &stamp());
    let written = std::fs::create_dir_all(&folder).and_then(|()| {
        // A whole file or none: a temporary name, then renamed.
        let part = path.with_extension("png.part");
        std::fs::write(&part, &png).and_then(|()| std::fs::rename(&part, &path)).inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
    });
    match written {
        Ok(()) => {
            tracing::info!(width = f.Width, height = f.Height, bytes = png.len(), "photo: saved to {}", path.display());
            tell("Photo saved", true);
        }
        Err(e) => {
            tracing::warn!("photo: could not write {}: {e}", path.display());
            tell("Photo not saved: the file could not be written", false);
        }
    }
}

/// `photo-<stamp>.png` in `folder`, or `photo-<stamp>-2.png` and on when a
/// photo of the same second is there already (photos are saved one at a
/// time, on the photo thread, so no other save takes the name meanwhile).
fn free_name(folder: &std::path::Path, stamp: &str) -> PathBuf {
    let first = folder.join(format!("photo-{stamp}.png"));
    if !first.exists() {
        return first;
    }
    (2..1000)
        .map(|n| folder.join(format!("photo-{stamp}-{n}.png")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// The local time as `YYYYMMDD-HHMMSS`.
fn stamp() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: a plain query into a structure of ours.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// `LarpCity V2` in the user's Pictures folder, as the system names it
/// (`SHGetKnownFolderPath`, `FOLDERID_Pictures`: moved or redirected
/// folders included).
fn folder() -> Option<PathBuf> {
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    /// `FOLDERID_Pictures`: {33E28130-4E1E-4676-835A-98395C3BC3BB}.
    const PICTURES: Guid = Guid(0x33E2_8130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB]);
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: isize, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *mut std::ffi::c_void);
    }
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: the call as declared; the string it hands over is read up to
    // its terminator and freed as the call asks, whether it succeeded or not.
    let found = unsafe {
        let hr = SHGetKnownFolderPath(&PICTURES, 0, 0, &mut path);
        let found = (hr >= 0 && !path.is_null()).then(|| {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(path, len))
        });
        CoTaskMemFree(path.cast());
        found
    };
    let found = found.filter(|p| !p.is_empty());
    found.map(|p| PathBuf::from(p).join("LarpCity V2"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_of_the_same_second_keep_each_other() {
        let dir = std::env::temp_dir().join(format!("larp-photo-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stamp = "20261211-203000";
        let first = free_name(&dir, stamp);
        assert_eq!(first, dir.join("photo-20261211-203000.png"));
        std::fs::write(&first, b"1").unwrap();
        let second = free_name(&dir, stamp);
        assert_eq!(second, dir.join("photo-20261211-203000-2.png"));
        std::fs::write(&second, b"2").unwrap();
        assert_eq!(free_name(&dir, stamp), dir.join("photo-20261211-203000-3.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
