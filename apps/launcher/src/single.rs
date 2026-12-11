//! One launcher at a time. A second ViceLarp.exe (started again from the
//! Start menu while the first sits minimized during play) would switch the
//! power plan back mid-game, start a second `larp.exe` on the same cache
//! and saves, and write `launcher.ini` over the first one's. Instead it
//! brings the window already open to the front and leaves.

/// Held for the launcher's whole life: the named mutex, owned by the main
/// thread, which Windows lets go when the process ends however it ends.
pub struct Held {
    #[cfg(windows)]
    _mutex: windows::Win32::Foundation::HANDLE,
}

/// Whether this launcher may run: `Some` while it holds the place. One
/// started by an update (`just_updated`) waits for the old one to close
/// rather than leaving.
#[cfg(windows)]
pub fn claim(just_updated: bool) -> Option<Held> {
    use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
    use windows::core::w;

    // SAFETY: a named mutex with default security; the handle is kept open
    // for the life of the process (`Held`).
    let Ok(mutex) = (unsafe { CreateMutexW(None, false, w!("Local\\ViceLarp.Launcher")) }) else {
        // No mutex to be had: better two launchers than none.
        return Some(Held { _mutex: Default::default() });
    };
    let wait = if just_updated { 20_000 } else { 0 };
    // SAFETY: `mutex` is the handle just made.
    let got = unsafe { WaitForSingleObject(mutex, wait) };
    // Abandoned: the one before ended without letting go (a crash); this
    // one holds it now.
    if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
        return Some(Held { _mutex: mutex });
    }
    // Just updated, and the old window is still there after all that
    // time: better two launchers than none after an update.
    if just_updated {
        return Some(Held { _mutex: mutex });
    }
    bring_forward();
    None
}

#[cfg(not(windows))]
pub fn claim(_just_updated: bool) -> Option<Held> {
    Some(Held {})
}

/// The open launcher's window to the front, restored if minimized: a
/// top-level window titled "ViceLarp" whose process is a ViceLarp.exe (an
/// Explorer window on a folder of that name is not it).
#[cfg(windows)]
fn bring_forward() {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    use windows::core::{BOOL, PWSTR};

    fn is_launcher(hwnd: HWND) -> bool {
        let mut title = [0u16; 64];
        // SAFETY: a window handle from EnumWindows and a buffer of ours.
        let n = unsafe { GetWindowTextW(hwnd, &mut title) };
        if String::from_utf16_lossy(&title[..n.max(0) as usize]) != "ViceLarp" {
            return false;
        }
        let mut pid = 0u32;
        // SAFETY: as above; `pid` outlives the call.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        // SAFETY: the process is opened to read its path only, and closed.
        let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            return false;
        };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: `path` holds `len` units; `process` is open.
        let named = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) };
        // SAFETY: opened above.
        unsafe {
            let _ = CloseHandle(process);
        }
        named.is_ok()
            && String::from_utf16_lossy(&path[..len as usize])
                .to_ascii_lowercase()
                .ends_with("vicelarp.exe")
    }

    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        if is_launcher(hwnd) {
            // SAFETY: `found` is the address of the `HWND` below, alive for
            // the whole walk.
            unsafe { *(found.0 as *mut HWND) = hwnd };
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut found = HWND::default();
    // SAFETY: the callback writes only through the pointer it is given,
    // which lives until EnumWindows returns.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut HWND as isize)) };
    if found.is_invalid() {
        return;
    }
    // SAFETY: a window handle found above; restoring and raising it is all.
    unsafe {
        if IsIconic(found).as_bool() {
            let _ = ShowWindow(found, SW_RESTORE);
        }
        let _ = SetForegroundWindow(found);
    }
}
