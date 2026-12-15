//! Leonida Menu (the PC port of AlexZero's v0.6, `leonida-v06.dll` in
//! `mods\`) reads its keys with `GetAsyncKeyState`: F4 opens it, and while
//! it is open Home, End and F2 stand in for LT, RT and L3. F4 is Kerosene's
//! ghost key, Home and End its clean mode and noclip, F2 larp's overlay.
//!
//! Its DLL is not ViceLarp's to rebuild (no licence), so once it is loaded
//! its own import of `GetAsyncKeyState` is pointed at [`shim`], which asks
//! Windows about a free key in their place ([`MOVED`]). Only that DLL's
//! import changes: the game, Kerosene and every other mod still read the
//! real keys. The menu's own text still says F4.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The keys moved, as (the key Leonida asks for, the key it is given):
/// F4 to Pause, Home to Numpad 7, End to Numpad 1, F2 to Numpad 5. None of
/// them is read by Kerosene, GG Mod, GG Engine, the overlay or larp's game
/// input (F6 to F8 are taken in game). The numpad keys need Num Lock on:
/// with it off Windows sends Home and End for them.
pub(crate) const MOVED: [(i32, i32); 4] = [(0x73, 0x13), (0x24, 0x67), (0x23, 0x61), (0x71, 0x65)];

/// The key's words for the log, for the keys in [`MOVED`].
pub(crate) fn key_name(vk: i32) -> &'static str {
    match vk {
        0x73 => "F4",
        0x24 => "Home",
        0x23 => "End",
        0x71 => "F2",
        0x13 => "Pause",
        0x67 => "Numpad 7",
        0x61 => "Numpad 1",
        0x65 => "Numpad 5",
        _ => "?",
    }
}

/// The key Leonida is given when it asks for `vk`.
pub(crate) fn moved(vk: i32) -> i32 {
    MOVED.iter().find(|m| m.0 == vk).map_or(vk, |m| m.1)
}

/// Whether a mod file is Leonida Menu's (`leonida*.dll`).
pub(crate) fn is_leonida(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"))
        && path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().to_ascii_lowercase().starts_with("leonida"))
}

/// The one line the log gets once the keys are moved.
pub(crate) fn moved_line() -> String {
    let pairs: Vec<String> = MOVED.iter().map(|m| format!("{}→{}", key_name(m.0), key_name(m.1))).collect();
    format!("Leonida menu: opens on Pause, not F4 ({})", pairs.join(", "))
}

/// The real `GetAsyncKeyState`, as the DLL's import held it.
static REAL: AtomicUsize = AtomicUsize::new(0);

#[cfg(windows)]
extern "system" fn shim(vk: i32) -> i16 {
    let real = REAL.load(Ordering::Acquire);
    if real == 0 {
        return 0;
    }
    // SAFETY: `real` is the value the import slot held before it was
    // pointed here: user32's GetAsyncKeyState, which takes one int.
    let f: extern "system" fn(i32) -> i16 = unsafe { std::mem::transmute(real) };
    f(moved(vk))
}

/// The import slot of `func` from `dll` (any DLL when `None`) in the PE64
/// image at `base`, or why there is none.
///
/// # Safety
/// `base` must be the base of a PE image mapped by the Windows loader.
#[cfg(windows)]
pub(crate) unsafe fn import_slot(base: *const u8, dll: Option<&str>, func: &str) -> Result<*mut usize, &'static str> {
    // SAFETY (whole body): offsets are read from the loaded image's own
    // headers and import directory, which the loader has mapped.
    unsafe {
        let rd32 = |off: usize| (base.add(off) as *const u32).read_unaligned() as usize;
        let rd16 = |off: usize| (base.add(off) as *const u16).read_unaligned();
        if rd16(0) != 0x5A4D {
            return Err("not a PE image");
        }
        let nt = rd32(0x3C);
        if rd32(nt) != 0x4550 {
            return Err("no PE header");
        }
        let opt = nt + 24;
        if rd16(opt) != 0x20B {
            return Err("not a 64-bit image");
        }
        // The import directory: data directory 1 of the 64-bit optional header.
        let imports = rd32(opt + 112 + 8);
        if imports == 0 {
            return Err("no imports");
        }
        let mut desc = imports;
        loop {
            let name = rd32(desc + 12);
            if name == 0 {
                return Err("not imported");
            }
            let lookup = match rd32(desc) {
                0 => rd32(desc + 16),
                oft => oft,
            };
            let slots = rd32(desc + 16);
            let dll_name = std::ffi::CStr::from_ptr(base.add(name).cast()).to_string_lossy();
            if dll.is_none_or(|d| dll_name.eq_ignore_ascii_case(d)) && lookup != 0 && slots != 0 {
                let mut i = 0;
                loop {
                    let entry = (base.add(lookup + i * 8) as *const u64).read_unaligned();
                    if entry == 0 {
                        break;
                    }
                    if entry & (1 << 63) == 0 {
                        let by_name = (entry & 0x7FFF_FFFF) as usize + 2;
                        let f = std::ffi::CStr::from_ptr(base.add(by_name).cast());
                        if f.to_bytes() == func.as_bytes() {
                            return Ok(base.add(slots + i * 8) as *mut usize);
                        }
                    }
                    i += 1;
                }
            }
            desc += 20;
        }
    }
}

/// Points the loaded Leonida DLL at `path`'s import of `GetAsyncKeyState`
/// at [`shim`].
#[cfg(windows)]
pub(crate) fn move_keys(path: &Path) -> Result<(), &'static str> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated UTF-16 path; the module stays loaded (mods are never freed).
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        return Err("its module is not loaded");
    }
    // SAFETY: a module the loader mapped.
    let slot = unsafe { import_slot(module as *const u8, Some("user32.dll"), "GetAsyncKeyState")? };
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: `slot` is an 8-byte import slot inside the mapped image.
    if unsafe { VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) } == 0 {
        return Err("its import table could not be made writable");
    }
    // SAFETY: as above; an aligned pointer-sized store is atomic on x64, so
    // the menu's thread reads the old function or the shim, never half.
    unsafe {
        let real = slot.read_volatile();
        let ours = shim as *const () as usize;
        if real != ours {
            REAL.store(real, Ordering::Release);
            slot.write_volatile(ours);
        }
        VirtualProtect(slot.cast(), 8, old, &mut old);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_keys_move_to_free_ones_and_the_others_stay() {
        assert_eq!(moved(0x73), 0x13, "F4 opens it on Pause");
        assert_eq!(moved(0x24), 0x67);
        assert_eq!(moved(0x23), 0x61);
        assert_eq!(moved(0x71), 0x65);
        for vk in [0x25, 0x26, 0x27, 0x28, 0x0D, 0x08, 0x21, 0x22, 0x2D, 0x2E, 0x12, b'V' as i32] {
            assert_eq!(moved(vk), vk, "{vk:#x} is read as it is");
        }
        // None of the keys given is one larp, Kerosene or the menus read.
        for (_, to) in MOVED {
            assert!(![0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B, 0x23, 0x24].contains(&to));
        }
        assert_eq!(moved_line(), "Leonida menu: opens on Pause, not F4 (F4→Pause, Home→Numpad 7, End→Numpad 1, F2→Numpad 5)");
    }

    #[test]
    fn only_leonida_s_dll_is_moved() {
        assert!(is_leonida(Path::new(r"C:\Larp\mods\leonida-v06.dll")));
        assert!(is_leonida(Path::new("LeonidaMenu.DLL")));
        assert!(!is_leonida(Path::new("leonida-v06.asi")));
        assert!(!is_leonida(Path::new("Kerosene.dll")));
        assert!(!is_leonida(Path::new("my-leonida.dll")));
    }

    /// The import walk finds a function this test program imports, by the
    /// same reading of the headers the Leonida DLL gets.
    #[cfg(windows)]
    #[test]
    fn the_import_walk_finds_an_import_of_this_program() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        // SAFETY: null asks for this process's own image.
        let base = unsafe { GetModuleHandleW(std::ptr::null()) } as *const u8;
        // SAFETY: the process image is mapped by the loader.
        let slot = unsafe { import_slot(base, None, "GetLastError") };
        let slot = slot.expect("GetLastError is imported");
        // SAFETY: a found import slot holds the resolved address.
        assert_ne!(unsafe { slot.read() }, 0);
        // SAFETY: as above.
        assert_eq!(unsafe { import_slot(base, None, "NoSuchFunctionAnywhere") }.err(), Some("not imported"));
    }
}
