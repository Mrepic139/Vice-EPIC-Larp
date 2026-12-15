//! The GitHub token problems are sent with: pasted once in the launcher,
//! kept only on this PC, in the player's own app-data folder
//! (`%LOCALAPPDATA%\ViceLarp\problems-token.bin`), sealed for the Windows
//! user with DPAPI (`CryptProtectData`). Never in the Larp folder, so never
//! in launcher.ini, the release zip, an update's backup, a settings backup
//! or "Copy my setup"; never on a command line or in a log.
//!
//! A [`Token`] shows only its last four characters when printed, and its
//! bytes are zeroed when it is dropped.

use std::path::{Path, PathBuf};

use crate::testpc::strip::{TOKEN_BODY, TOKEN_PREFIXES};

/// The folder in `%LOCALAPPDATA%` and the file in it.
pub const DIR: &str = "ViceLarp";
pub const FILE: &str = "problems-token.bin";
/// The file starts with this, then the sealed token.
const MAGIC: &[u8] = b"ViceLarp problems token 1\n";
/// Bound into the seal: another program of the same user that unseals
/// DPAPI blobs blindly does not get this one without it.
#[cfg_attr(not(windows), allow(dead_code))]
const ENTROPY: &[u8] = b"ViceLarp problem reports";
/// The longest token taken.
const LONGEST: usize = 255;

/// A GitHub token. Printed (`{:?}`), it is its last four characters.
pub struct Token(String);

impl Token {
    /// The token in `text` as pasted (spaces and line breaks around it left
    /// off); why it is not one, in words, when it is not.
    pub fn parse(text: &str) -> Result<Token, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Paste the token first.".into());
        }
        let well_formed = TOKEN_PREFIXES.iter().any(|p| {
            text.strip_prefix(p)
                .is_some_and(|body| body.len() >= TOKEN_BODY)
        }) && text.len() <= LONGEST
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if well_formed {
            Ok(Token(text.to_owned()))
        } else {
            Err("That is not a GitHub token: a fine-grained one starts with github_pat_. Copy it again \
                 from GitHub."
                .into())
        }
    }

    /// Its last four characters, as the window may show them.
    pub fn tail(&self) -> String {
        let at = self.0.len().saturating_sub(4);
        self.0.get(at..).unwrap_or_default().to_owned()
    }

    /// The token itself: for the request's header and for taking it out of
    /// text, never to be shown, written or logged.
    pub fn secret(&self) -> &str {
        &self.0
    }

    /// `text` with the token taken out wherever it is.
    pub fn scrub(&self, text: &str) -> String {
        text.replace(&self.0, crate::testpc::strip::TOKEN)
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Token(…{})", self.tail())
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.iter_mut().for_each(|b| *b = 0);
        std::hint::black_box(&bytes);
    }
}

/// Where the token is kept: `%LOCALAPPDATA%\ViceLarp\problems-token.bin`.
/// None with no such folder (off Windows), where no token is kept.
pub fn file() -> Option<PathBuf> {
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    (cfg!(windows) && dir.is_absolute()).then(|| dir.join(DIR).join(FILE))
}

/// Seals the token for this Windows user, and opens it again.
pub trait Seal {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String>;
}

/// Windows' DPAPI, for the current user.
pub struct Dpapi;

#[cfg(windows)]
mod dpapi {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::PCWSTR;

    use super::ENTROPY;

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            // DPAPI reads the input blobs only.
            pbData: data.as_ptr().cast_mut(),
        }
    }

    /// The bytes of a blob DPAPI made, copied out, and the blob freed.
    ///
    /// # Safety
    /// `out` must be a blob `CryptProtectData`/`CryptUnprotectData` filled
    /// on success, not yet freed.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: the caller's blob: `cbData` bytes at `pbData`, allocated by
        // DPAPI with LocalAlloc and not freed yet.
        let mut bytes =
            unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        // SAFETY: the same allocation, zeroed (it may be the token) and freed
        // once, here; nothing reads it after.
        unsafe {
            std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
            LocalFree(Some(HLOCAL(out.pbData.cast())));
        }
        bytes.shrink_to_fit();
        bytes
    }

    pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
        let (input, entropy) = (blob(plain), blob(ENTROPY));
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: the input and entropy blobs point at live slices for the
        // call; `out` is DPAPI's to fill; no prompt struct.
        unsafe {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|e| format!("Windows could not seal it ({e})"))?;
        // SAFETY: filled by the call that just succeeded.
        Ok(unsafe { take(out) })
    }

    pub fn open(sealed: &[u8]) -> Result<Vec<u8>, String> {
        let (input, entropy) = (blob(sealed), blob(ENTROPY));
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as in `seal`; no description is asked for.
        unsafe {
            CryptUnprotectData(
                &input,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|e| {
            format!("Windows could not open it ({e}); it was saved by another user or PC")
        })?;
        // SAFETY: filled by the call that just succeeded.
        Ok(unsafe { take(out) })
    }
}

impl Seal for Dpapi {
    #[cfg(windows)]
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        dpapi::seal(plain)
    }

    #[cfg(windows)]
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        dpapi::open(sealed)
    }

    #[cfg(not(windows))]
    fn seal(&self, _plain: &[u8]) -> Result<Vec<u8>, String> {
        Err("A token is kept on Windows only.".into())
    }

    #[cfg(not(windows))]
    fn open(&self, _sealed: &[u8]) -> Result<Vec<u8>, String> {
        Err("A token is kept on Windows only.".into())
    }
}

/// Whether `path` is in `root` (compared as written and as Windows gives
/// it, case left aside).
pub fn is_inside(path: &Path, root: &Path) -> bool {
    let forms = |p: &Path| {
        let mut out = vec![p.to_path_buf()];
        if let Ok(c) = std::fs::canonicalize(p) {
            out.push(c);
        }
        out.into_iter()
            .map(|p| p.to_string_lossy().replace('/', "\\").to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let parent = path.parent().unwrap_or(path);
    forms(parent).iter().any(|p| {
        forms(root).iter().any(|r| {
            let r = r.trim_end_matches('\\');
            p == r || p.starts_with(&format!("{r}\\"))
        })
    })
}

/// Keeps `token` at `path`, sealed; never inside `larp_root`.
pub fn save(path: &Path, larp_root: &Path, token: &Token, seal: &dyn Seal) -> Result<(), String> {
    if is_inside(path, larp_root) {
        return Err("The token would be kept inside the Larp folder, so it was not saved.".into());
    }
    let sealed = seal.seal(token.secret().as_bytes())?;
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&sealed);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Its folder could not be made ({e})."))?;
    }
    crate::config::write_replacing(path, bytes)
        .map_err(|e| format!("It could not be written ({e})."))
}

/// The token kept at `path`: none when none is kept.
pub fn load(path: &Path, seal: &dyn Seal) -> Result<Option<Token>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("The saved token could not be read ({e}).")),
    };
    let sealed = bytes
        .strip_prefix(MAGIC)
        .ok_or("The saved token's file is not one the launcher wrote.")?;
    let mut plain = seal.open(sealed)?;
    let token = std::str::from_utf8(&plain)
        .map_err(|_| "The saved token is damaged.".to_owned())
        .and_then(|t| Token::parse(t).map_err(|_| "The saved token is damaged.".to_owned()));
    plain.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&plain);
    token.map(Some)
}

/// Deletes the kept token (none kept is no error).
pub fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("The saved token could not be deleted ({e}).")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A token as GitHub makes one, put together at run time so no token
    /// is written in the source.
    pub(crate) fn fake() -> Token {
        Token::parse(&format!(
            "{}{}",
            "github_pat_", "11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyzWXYZ"
        ))
        .unwrap()
    }

    /// A stand-in seal for the tests: flips every bit, so the file is
    /// never the token's own text.
    pub(crate) struct Flip;

    impl Seal for Flip {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().map(|b| !b).collect())
        }

        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            Ok(sealed.iter().map(|b| !b).collect())
        }
    }

    #[test]
    fn a_token_is_taken_only_as_github_writes_one() {
        let t = fake();
        assert_eq!(t.tail(), "WXYZ");
        assert_eq!(
            Token::parse(&format!("  {}\r\n", t.secret()))
                .unwrap()
                .secret(),
            t.secret()
        );
        for bad in [
            "",
            "hello",
            "github_pat_short",
            &format!("{} more", t.secret()),
            &format!("{}{}", "github_pat_", "x".repeat(300)),
            &format!("{}-dash", t.secret()),
        ] {
            assert!(Token::parse(bad).is_err(), "{bad}");
        }
        assert!(Token::parse(&format!("{}{}", "ghp_", "A".repeat(36))).is_ok());
    }

    #[test]
    fn a_token_never_prints_itself() {
        let t = fake();
        let shown = format!("{t:?} {:?}", Some(&t));
        assert!(!shown.contains(t.secret()), "{shown}");
        assert_eq!(format!("{t:?}"), "Token(…WXYZ)");
        let said = format!("GitHub said: bad credentials for {}", t.secret());
        assert_eq!(t.scrub(&said), "GitHub said: bad credentials for <token>");
    }

    #[test]
    fn the_token_is_kept_sealed_and_read_back() {
        let home = crate::problems::store::tests::scratch("token");
        let path = home.join("AppData").join("Local").join(DIR).join(FILE);
        let root = home.join("Games").join("Larp");
        std::fs::create_dir_all(&root).unwrap();
        assert!(load(&path, &Flip).unwrap().is_none(), "none kept yet");
        let t = fake();
        save(&path, &root, &t, &Flip).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(MAGIC));
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains(t.secret()) && !text.contains(&t.tail()),
            "sealed"
        );
        assert_eq!(load(&path, &Flip).unwrap().unwrap().secret(), t.secret());
        // Another file in its place is not taken.
        std::fs::write(&path, b"github_pat_whatever").unwrap();
        assert!(load(&path, &Flip).is_err());
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert!(load(&path, &Flip).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_token_is_never_kept_in_the_larp_folder() {
        let home = crate::problems::store::tests::scratch("token-root");
        let root = home.join("Larp");
        std::fs::create_dir_all(root.join("logs")).unwrap();
        for inside in [
            root.join(FILE),
            root.join("logs").join(FILE),
            root.join("ViceLarp").join(FILE),
        ] {
            assert!(is_inside(&inside, &root), "{}", inside.display());
            assert!(save(&inside, &root, &fake(), &Flip).is_err());
            assert!(!inside.exists());
        }
        assert!(!is_inside(&home.join("LarpOther").join(FILE), &root));
        assert!(!is_inside(&home.join("AppData").join(FILE), &root));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_tokens_home_is_the_users_app_data_never_the_game() {
        // Off Windows no token is kept at all.
        if cfg!(windows) {
            let file = file().expect("LOCALAPPDATA is set on Windows");
            assert!(file.ends_with(Path::new(DIR).join(FILE)));
        } else {
            assert_eq!(file(), None);
        }
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_seals_for_this_user_and_opens_again() {
        let t = fake();
        let sealed = Dpapi.seal(t.secret().as_bytes()).unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains(t.secret()));
        assert_eq!(Dpapi.open(&sealed).unwrap(), t.secret().as_bytes());
        assert!(Dpapi.open(b"not sealed").is_err());
    }
}
