//! V2's own text drawn as whole lines, in the font the player picked from
//! the library (`larp_core::uifont`): Windows joins Arabic letters and lays
//! a line that holds them out from the right (Uniscribe, through
//! `ExtTextOutW` with right-to-left reading), so Latin words and figures in
//! it keep their own order. In English with no font picked nothing here is
//! used and every panel keeps its built-in look.
//!
//! A line is drawn once into a coverage mask (at twice its size, then
//! averaged down) and kept in a small cache by its text, face, size and
//! weight: masks hold no colour, the colour is laid on where a line is
//! blended, so one mask serves every colour. Nothing is drawn per frame:
//! the overlay draws a panel only when its content changes.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use larp_core::i18n::{self, Numerals};
use larp_core::uifont::{self, Choice};

static CHOICE: Mutex<Choice> =
    Mutex::new(Choice { family: None, size: uifont::SIZES[0], numerals: Numerals::Western, shadow: true });

/// Counts the changes of [`CHOICE`], for pictures that keep their own text.
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// What the player chose for V2's text now.
pub fn choice() -> Choice {
    *CHOICE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the player's whole choice (the menu's file read at the start).
pub fn configure(choice: Choice) {
    let mut held = CHOICE.lock().unwrap_or_else(|e| e.into_inner());
    if *held != choice {
        *held = choice;
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Takes one kept value, under one of `uifont::KEYS`; false for another
/// key. A value that is not one of its key's sets the key's default.
pub fn set(key: &str, value: &str) -> bool {
    match with(choice(), key, value) {
        Some(c) => {
            configure(c);
            true
        }
        None => false,
    }
}

/// `c` with the value kept under `key` taken; none for a key not ours.
fn with(mut c: Choice, key: &str, value: &str) -> Option<Choice> {
    match key {
        uifont::FONT_KEY => c.family = uifont::family(value),
        uifont::SIZE_KEY => c.size = uifont::parse_size(value).unwrap_or(uifont::SIZES[0]),
        uifont::NUMERALS_KEY => c.numerals = Numerals::parse(value).unwrap_or_default(),
        uifont::SHADOW_KEY => c.shadow = uifont::parse_shadow(value).unwrap_or(true),
        _ => return None,
    }
    Some(c)
}

/// How many times the choice has changed.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// The family V2's text is drawn in now: the one picked, Cairo in Arabic;
/// none in another language with none picked (the built-in look).
pub fn family() -> Option<&'static str> {
    choice().family_for(i18n::is_rtl())
}

/// Whether V2's text is drawn as whole lines by this module now.
pub fn runs() -> bool {
    family().is_some()
}

/// The text's size, 1 for 100 %, where it is drawn by this module.
pub fn size() -> f32 {
    f32::from(choice().size) / 100.0
}

/// Whether the letters get a dark edge.
pub fn shadow() -> bool {
    choice().shadow
}

/// `text` with its figures in the digits chosen: Arabic-Indic ones only in
/// Arabic, and only when asked for.
pub fn shown(text: &str) -> Cow<'_, str> {
    if choice().arabic_digits(i18n::is_rtl()) { i18n::arabic_digits(text) } else { Cow::Borrowed(text) }
}

/// A line drawn: how much of each pixel its letters cover (0 to 255),
/// `width` x `height`, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub width: u32,
    pub height: u32,
    /// Where the text starts, from the mask's left edge (room is left on
    /// both sides for strokes past the text's advance).
    pub origin: u32,
    /// The baseline, from the mask's top.
    pub baseline: u32,
    /// The text's advance: how far the next text would start.
    pub advance: u32,
    pub cover: Vec<u8>,
    /// The cover grown by a pixel or two on every side: the dark edge
    /// drawn under the letters when [`shadow`] is on.
    pub halo: Vec<u8>,
}

impl Line {
    /// The text's middle, from the mask's top: a third of the size above
    /// the baseline, where both Arabic and lower-case Latin letters' bodies
    /// sit.
    pub fn middle(&self, px: u32) -> f32 {
        self.baseline as f32 - 0.33 * px as f32
    }
}

/// Lines kept: a menu page's, a panel's and their values' several times
/// over.
const KEEP: usize = 512;

type Key = (String, String, u32, u16);

struct Cache {
    lines: std::collections::HashMap<Key, (u64, Arc<Line>)>,
    tick: u64,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// `text` drawn in `family` (the face Windows has for it: [`face`]) with
/// its em `px` pixels high at `weight` (400 regular, 700 bold); none for an
/// empty text or where it cannot be drawn. Kept: the same line again is
/// not drawn again.
pub fn line(text: &str, family: &str, px: u32, weight: u16) -> Option<Arc<Line>> {
    if text.trim().is_empty() || px == 0 {
        return None;
    }
    let key = (text.to_owned(), family.to_owned(), px, weight);
    {
        let mut held = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let cache = held.get_or_insert_with(|| Cache { lines: Default::default(), tick: 0 });
        cache.tick += 1;
        let tick = cache.tick;
        if let Some((used, found)) = cache.lines.get_mut(&key) {
            *used = tick;
            return Some(found.clone());
        }
    }
    let made = Arc::new(draw(text, &face(family), px, weight)?);
    let mut held = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = held.get_or_insert_with(|| Cache { lines: Default::default(), tick: 0 });
    if cache.lines.len() >= KEEP
        && let Some(oldest) = cache.lines.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| k.clone())
    {
        cache.lines.remove(&oldest);
    }
    cache.tick += 1;
    let tick = cache.tick;
    cache.lines.insert(key, (tick, made.clone()));
    Some(made)
}

/// How far `text` drawn by [`line`] reaches (its advance), measured
/// without drawing it.
pub fn advance(text: &str, family: &str, px: u32, weight: u16) -> u32 {
    if text.is_empty() || px == 0 {
        return 0;
    }
    #[cfg(windows)]
    {
        gdi::advance(text, &face(family), px, weight)
    }
    #[cfg(not(windows))]
    {
        let _ = (family, weight);
        (text.chars().count() as u32 * px).div_ceil(2)
    }
}

/// `cover` grown by `r` pixels on every side (the largest cover around
/// each pixel), `w` x `h`.
fn grow(cover: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut across = vec![0u8; cover.len()];
    for y in 0..h {
        let row = &cover[y * w..(y + 1) * w];
        for x in 0..w {
            across[y * w + x] = row[x.saturating_sub(r)..(x + r + 1).min(w)].iter().copied().max().unwrap_or(0);
        }
    }
    let mut out = vec![0u8; cover.len()];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] =
                (y.saturating_sub(r)..(y + r + 1).min(h)).map(|yy| across[yy * w + x]).max().unwrap_or(0);
        }
    }
    out
}

/// The halo's reach for an em of `px` pixels.
fn reach(px: u32) -> usize {
    (px as usize).div_ceil(14).clamp(1, 3)
}

/// A mask drawn at `UP` times its size, averaged down: `big` is
/// `w * UP` x `h * UP`.
fn down(big: &[u8], w: usize, h: usize, up: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    let n = (up * up) as u32;
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0u32;
            for dy in 0..up {
                let row = (y * up + dy) * w * up;
                for dx in 0..up {
                    sum += u32::from(big[row + x * up + dx]);
                }
            }
            out[y * w + x] = ((sum + n / 2) / n) as u8;
        }
    }
    out
}

/// The face GDI is asked for to draw `family`: the family itself once the
/// library's files are loaded and Windows has it, else Segoe UI (which has
/// Arabic letters on every Windows V2 runs on).
pub fn face(family: &str) -> String {
    #[cfg(windows)]
    {
        gdi::face(family)
    }
    #[cfg(not(windows))]
    {
        family.to_owned()
    }
}

fn draw(text: &str, face: &str, px: u32, weight: u16) -> Option<Line> {
    #[cfg(windows)]
    {
        gdi::draw(text, face, px, weight)
    }
    #[cfg(not(windows))]
    {
        let _ = (text, face, px, weight);
        None
    }
}

#[cfg(windows)]
mod gdi {
    use std::collections::HashMap;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Mutex, OnceLock};

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::*;

    use super::{Line, down, grow, reach};

    /// Drawn at this many times the size asked, then averaged down.
    const UP: usize = 2;
    /// What is drawn where a family is not there.
    const FALLBACK: &str = "Segoe UI";

    /// Loads the library's files for this process only (`FR_PRIVATE`), once:
    /// from the package's `fonts` folder beside the program or one up.
    fn load() -> usize {
        static LOADED: OnceLock<usize> = OnceLock::new();
        *LOADED.get_or_init(|| {
            let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) else {
                return 0;
            };
            let mut loaded = 0;
            for folder in larp_core::uifont::folders(&dir) {
                if !folder.is_dir() {
                    continue;
                }
                for family in &larp_core::uifont::LIBRARY {
                    for file in family.files {
                        let path = folder.join(file);
                        if !path.is_file() {
                            continue;
                        }
                        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                        // SAFETY: a NUL-ended path of our own; the fonts stay loaded for the
                        // process's life.
                        if unsafe { AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, std::ptr::null()) } > 0 {
                            loaded += 1;
                        }
                    }
                }
                if loaded > 0 {
                    tracing::info!("fonts: {loaded} files of the library loaded from {}", folder.display());
                    break;
                }
            }
            loaded
        })
    }

    pub(super) fn face(family: &str) -> String {
        static FOUND: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
        load();
        let found = FOUND.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(face) = found.lock().unwrap_or_else(|e| e.into_inner()).get(family) {
            return face.clone();
        }
        let face = if has(family) {
            family.to_owned()
        } else {
            tracing::warn!("fonts: {family} is not there; {FALLBACK} is drawn in its place");
            FALLBACK.to_owned()
        };
        found.lock().unwrap_or_else(|e| e.into_inner()).insert(family.to_owned(), face.clone());
        face
    }

    /// Whether GDI gives `family` itself when asked for it.
    fn has(family: &str) -> bool {
        let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
        // SAFETY: a DC and a font of our own, deleted before returning.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return false;
            }
            let font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, u32::from(DEFAULT_CHARSET), 0, 0, 0, 0, name.as_ptr());
            if font.is_null() {
                DeleteDC(dc);
                return false;
            }
            let old = SelectObject(dc, font);
            let mut got = [0u16; 64];
            let len = GetTextFaceW(dc, got.len() as i32, got.as_mut_ptr());
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteDC(dc);
            let len = usize::try_from(len).unwrap_or(0).min(got.len());
            String::from_utf16_lossy(&got[..len]).trim_end_matches('\0').eq_ignore_ascii_case(family)
        }
    }

    /// A font of the face asked for, `px` times [`UP`] high; none where GDI made none.
    ///
    /// The caller deletes it.
    fn font(face: &str, px: u32, weight: u16) -> HFONT {
        let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-ended and ours; the font is handed to the caller.
        unsafe {
            CreateFontW(
                -(px as i32 * UP as i32),
                0,
                0,
                0,
                i32::from(weight),
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                0,
                u32::from(ANTIALIASED_QUALITY),
                0,
                name.as_ptr(),
            )
        }
    }

    pub(super) fn advance(text: &str, face: &str, px: u32, weight: u16) -> u32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: a DC and a font of our own, deleted before returning.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return 0;
            }
            let font = font(face, px, weight);
            if font.is_null() {
                DeleteDC(dc);
                return 0;
            }
            let old = SelectObject(dc, font);
            let mut size = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut size);
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteDC(dc);
            (size.cx.max(0) as usize).div_ceil(UP) as u32
        }
    }

    pub(super) fn draw(text: &str, face: &str, px: u32, weight: u16) -> Option<Line> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let em = px as i32 * UP as i32;
        let rtl = larp_core::i18n::has_rtl(text);
        // SAFETY: a DC, a font and a DIB section of our own, deselected and deleted before
        // returning; the pixels are read after GDI has finished with them.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let font = font(face, px, weight);
            if font.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old_font = SelectObject(dc, font);
            let mut size = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut size);
            // Room past the advance on both sides, above for marks and below for tails.
            let pad = (em / 2 + 2) as usize;
            let above = (em as f32 * 1.4).ceil() as usize;
            let below = (em as f32 * 0.8).ceil() as usize;
            let w = (size.cx.max(1) as usize + 2 * pad).div_ceil(UP) * UP;
            let h = (above + below).div_ceil(UP) * UP;
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w as i32;
            info.bmiHeader.biHeight = -(h as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                SelectObject(dc, old_font);
                DeleteObject(font);
                DeleteDC(dc);
                return None;
            }
            let old_bitmap = SelectObject(dc, bitmap);
            std::ptr::write_bytes(bits.cast::<u8>(), 0, w * h * 4);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
            SetTextAlign(dc, TA_BASELINE);
            let options = if rtl { ETO_RTLREADING } else { 0 };
            ExtTextOutW(
                dc,
                pad as i32,
                above as i32,
                options,
                std::ptr::null(),
                wide.as_ptr(),
                wide.len() as u32,
                std::ptr::null(),
            );
            GdiFlush();
            // White letters on black: any channel is the cover (green, as the other panels read it).
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), w * h * 4);
            let big: Vec<u8> = pixels.chunks_exact(4).map(|p| p[1]).collect();
            SelectObject(dc, old_bitmap);
            SelectObject(dc, old_font);
            DeleteObject(bitmap);
            DeleteObject(font);
            DeleteDC(dc);
            let (width, height) = (w / UP, h / UP);
            let cover = down(&big, width, height, UP);
            let halo = grow(&cover, width, height, reach(px));
            Some(Line {
                width: width as u32,
                height: height as u32,
                origin: (pad / UP) as u32,
                baseline: (above / UP) as u32,
                advance: (size.cx.max(0) as usize).div_ceil(UP) as u32,
                cover,
                halo,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_value_changes_the_choice_and_a_bad_one_sets_the_default() {
        // (On a choice of the test's own: the overlay's tests draw with the one held.)
        let c = Choice::default();
        let c = with(c, uifont::FONT_KEY, "readex pro").unwrap();
        assert_eq!(c.family.map(|f| f.name), Some("Readex Pro"));
        let c = with(c, uifont::SIZE_KEY, "130").unwrap();
        assert_eq!(c.size, 130);
        assert_eq!(with(c, uifont::SIZE_KEY, "1000").unwrap().size, 100);
        let c = with(c, uifont::NUMERALS_KEY, "arabic").unwrap();
        assert_eq!(c.numerals, Numerals::ArabicIndic);
        let c = with(c, uifont::SHADOW_KEY, "0").unwrap();
        assert!(!c.shadow);
        assert_eq!(with(c, "panel_scale", "120"), None, "not a key of the text's");
        assert_eq!(with(c, uifont::FONT_KEY, "Unknown Sans").unwrap().family, None);
        assert_eq!(with(c, uifont::FONT_KEY, "").unwrap().family, None);
    }

    #[test]
    fn a_halo_grows_the_cover_on_every_side() {
        let mut cover = vec![0u8; 25];
        cover[12] = 200;
        let halo = grow(&cover, 5, 5, 1);
        for y in 0..5 {
            for x in 0..5 {
                let near = (1..=3).contains(&x) && (1..=3).contains(&y);
                assert_eq!(halo[y * 5 + x], if near { 200 } else { 0 }, "{x},{y}");
            }
        }
        assert_eq!(down(&[255, 255, 0, 0, 255, 255, 0, 0], 2, 1, 2), vec![255, 0]);
        assert_eq!(reach(14), 1);
        assert_eq!(reach(40), 3);
    }
}
