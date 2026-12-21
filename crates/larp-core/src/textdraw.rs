//! One line of text drawn into a coverage mask, in a family of the font
//! library ([`crate::uifont`]): the in-game panels and menus draw V2's text
//! with it, and the launcher's Language page draws its examples with it, so
//! an example looks as the game will.
//!
//! On Windows, GDI draws the line: Windows joins Arabic letters and lays a
//! line that holds them out from the right (Uniscribe, through
//! `ExtTextOutW` with right-to-left reading), so Latin words and figures in
//! it keep their own order. A family's files are loaded for the process
//! alone (`FR_PRIVATE`) from the package's `fonts` folder the first time the
//! family is asked for, and only that family's: the game draws in one, so it
//! maps one family's files, not the library's thirty. A line is drawn at
//! twice its size and averaged down. Elsewhere nothing is drawn.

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
    /// drawn under the letters when the text's shadow is on.
    pub halo: Vec<u8>,
}

impl Line {
    /// A line from its cover, `width` x `height`, with the halo grown for
    /// an em of `px` pixels.
    /// A cover of another size is cut or filled to `width` x `height`.
    pub fn from_cover(
        mut cover: Vec<u8>,
        (width, height): (u32, u32),
        origin: u32,
        baseline: u32,
        advance: u32,
        px: u32,
    ) -> Line {
        cover.resize(width as usize * height as usize, 0);
        let halo = grow(&cover, width as usize, height as usize, reach(px));
        Line {
            width,
            height,
            origin,
            baseline,
            advance,
            cover,
            halo,
        }
    }

    /// The text's middle, from the mask's top: a third of the size above
    /// the baseline, where both Arabic and lower-case Latin letters' bodies
    /// sit.
    pub fn middle(&self, px: u32) -> f32 {
        self.baseline as f32 - 0.33 * px as f32
    }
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

/// Whether `family` itself is there to draw with: its files loaded from
/// the package's `fonts` folder (or installed) and Windows giving it when
/// asked. Off Windows, no.
pub fn available(family: &str) -> bool {
    #[cfg(windows)]
    {
        gdi::face(family).eq_ignore_ascii_case(family)
    }
    #[cfg(not(windows))]
    {
        let _ = family;
        false
    }
}

/// Whether lines can be drawn here at all: one short line drawn once, in
/// Windows' own face. Off Windows, no.
pub fn works() -> bool {
    #[cfg(windows)]
    {
        static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *WORKS.get_or_init(|| {
            gdi::draw("Aa", gdi::FALLBACK, 16, 400).is_some_and(|l| l.cover.iter().any(|&c| c > 0))
        })
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// How far `text` drawn by [`draw`] reaches (its advance), measured without
/// drawing it; off Windows, an estimate of half an em a letter.
pub fn advance(text: &str, face: &str, px: u32, weight: u16) -> u32 {
    if text.is_empty() || px == 0 {
        return 0;
    }
    #[cfg(windows)]
    {
        gdi::advance(text, face, px, weight)
    }
    #[cfg(not(windows))]
    {
        let _ = (face, weight);
        (text.chars().count() as u32 * px).div_ceil(2)
    }
}

/// `text` drawn in `face` (from [`face`]) with its em `px` pixels high at
/// `weight` (400 regular, 700 bold); none for an empty text, off Windows,
/// or where GDI drew nothing.
pub fn draw(text: &str, face: &str, px: u32, weight: u16) -> Option<Line> {
    if text.trim().is_empty() || px == 0 {
        return None;
    }
    #[cfg(windows)]
    {
        gdi::draw(text, face, px, weight)
    }
    #[cfg(not(windows))]
    {
        let _ = (face, weight);
        None
    }
}

/// `cover` grown by `r` pixels on every side (the largest cover around
/// each pixel), `w` x `h`.
fn grow(cover: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut across = vec![0u8; cover.len()];
    for y in 0..h {
        let row = &cover[y * w..(y + 1) * w];
        for x in 0..w {
            across[y * w + x] = row[x.saturating_sub(r)..(x + r + 1).min(w)]
                .iter()
                .copied()
                .max()
                .unwrap_or(0);
        }
    }
    let mut out = vec![0u8; cover.len()];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = (y.saturating_sub(r)..(y + r + 1).min(h))
                .map(|yy| across[yy * w + x])
                .max()
                .unwrap_or(0);
        }
    }
    out
}

/// The dark edge drawn under `line`'s light letters for the shadow's strength `shadow`, the
/// line's size: none when off; its halo when soft; when strong, the halo with a copy of it a
/// pixel down and right (what spills past the mask's last row and column is left out). How
/// dark it is drawn is [`crate::uifont::Shadow::alpha`].
pub fn edge(line: &Line, shadow: crate::uifont::Shadow) -> std::borrow::Cow<'_, [u8]> {
    use crate::uifont::Shadow;
    use std::borrow::Cow;
    match shadow {
        Shadow::Off => Cow::Borrowed(&[]),
        Shadow::Soft => Cow::Borrowed(&line.halo),
        Shadow::Strong => {
            let (w, h) = (line.width as usize, line.height as usize);
            let mut out = line.halo.clone();
            for y in 1..h {
                for x in 1..w {
                    let above_left = line.halo[(y - 1) * w + x - 1];
                    let to = &mut out[y * w + x];
                    *to = (*to).max(above_left);
                }
            }
            Cow::Owned(out)
        }
    }
}

/// The halo's reach for an em of `px` pixels: one pixel at the menus'
/// sizes, more only for large text.
fn reach(px: u32) -> usize {
    (px as usize).div_ceil(20).clamp(1, 3)
}

/// The families whose files were asked for, each once ([`Loaded::family`]).
#[cfg(any(windows, test))]
#[derive(Default)]
struct Loaded {
    tried: Vec<&'static str>,
}

#[cfg(any(windows, test))]
impl Loaded {
    /// Loads `family`'s files the first time it is asked for, by `register` (whether Windows
    /// took the file), from the first of `folders` that holds any of them; how many were taken
    /// now. A family not of the library (one of Windows' own faces) loads nothing.
    fn family(
        &mut self,
        family: &str,
        folders: &[std::path::PathBuf],
        mut register: impl FnMut(&std::path::Path) -> bool,
    ) -> usize {
        let Some(f) = crate::uifont::family(family) else {
            return 0;
        };
        if self.tried.contains(&f.name) {
            return 0;
        }
        self.tried.push(f.name);
        for folder in folders {
            let there: Vec<std::path::PathBuf> = f
                .files
                .iter()
                .map(|n| folder.join(n))
                .filter(|p| p.is_file())
                .collect();
            if !there.is_empty() {
                return there.iter().filter(|p| register(p)).count();
            }
        }
        0
    }
}

/// A mask drawn at `up` times its size, averaged down: `big` is
/// `w * up` x `h * up`.
#[cfg(any(windows, test))]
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

#[cfg(windows)]
mod gdi {
    use std::collections::HashMap;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Mutex, OnceLock};

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::*;

    use super::{Line, down};

    /// Drawn at this many times the size asked, then averaged down.
    const UP: usize = 2;
    /// What is drawn where a family is not there.
    pub(super) const FALLBACK: &str = "Segoe UI";

    /// Loads `family`'s files for this process only (`FR_PRIVATE`), the first time it is asked
    /// for: from the package's `fonts` folder beside the program or one up.
    fn load(family: &str) {
        static LOADED: Mutex<Option<super::Loaded>> = Mutex::new(None);
        let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        else {
            return;
        };
        let folders = crate::uifont::folders(&dir);
        let mut held = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        let loaded = held
            .get_or_insert_with(Default::default)
            .family(family, &folders, |path| {
                let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: a NUL-ended path of our own; the font stays loaded for the process's life.
                unsafe { AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, std::ptr::null()) > 0 }
            });
        if loaded > 0 {
            tracing::info!("fonts: {family} loaded ({loaded} files of the library)");
        }
    }

    pub(super) fn face(family: &str) -> String {
        static FOUND: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
        let found = FOUND.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(face) = found.lock().unwrap_or_else(|e| e.into_inner()).get(family) {
            return face.clone();
        }
        load(family);
        let face = if has(family) {
            family.to_owned()
        } else {
            tracing::warn!(
                "fonts: {family} is not there (no fonts folder, or a bad file): Arabic is drawn in {FALLBACK}, other text keeps V2's own faces"
            );
            FALLBACK.to_owned()
        };
        found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(family.to_owned(), face.clone());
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
            let font = CreateFontW(
                -16,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                0,
                0,
                0,
                name.as_ptr(),
            );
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
            String::from_utf16_lossy(&got[..len])
                .trim_end_matches('\0')
                .eq_ignore_ascii_case(family)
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
        let rtl = crate::i18n::has_rtl(text);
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
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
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
            Some(Line::from_cover(
                cover,
                (width as u32, height as u32),
                (pad / UP) as u32,
                (above / UP) as u32,
                (size.cx.max(0) as usize).div_ceil(UP) as u32,
                px,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dark edge drawn under a line for each strength: none when off, the halo as it is
    /// when soft (today's look), and when strong the halo with a copy a pixel down and right.
    #[test]
    fn the_edge_is_the_halo_and_a_strong_one_drops_a_pixel_down_and_right() {
        use crate::uifont::Shadow;
        let line = Line::from_cover(
            {
                let mut c = vec![0u8; 7 * 7];
                c[3 * 7 + 3] = 255;
                c
            },
            (7, 7),
            1,
            5,
            3,
            16,
        );
        assert!(edge(&line, Shadow::Off).is_empty());
        assert_eq!(&*edge(&line, Shadow::Soft), &line.halo[..]);
        let strong = edge(&line, Shadow::Strong);
        assert_eq!(strong.len(), line.halo.len());
        for y in 0..7 {
            for x in 0..7 {
                let i = y * 7 + x;
                let above_left = if x > 0 && y > 0 { line.halo[i - 8] } else { 0 };
                assert_eq!(strong[i], line.halo[i].max(above_left), "({x}, {y})");
            }
        }
        // The halo reaches (2..=4, 2..=4); the drop adds (5, 5) and the row and column past it.
        assert_eq!(line.halo[5 * 7 + 5], 0);
        assert_eq!(strong[5 * 7 + 5], 255);
        assert_eq!(strong[7 + 1], 0, "nothing up and left");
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
        assert_eq!(
            down(&[255, 255, 0, 0, 255, 255, 0, 0], 2, 1, 2),
            vec![255, 0]
        );
        assert_eq!(reach(14), 1);
        assert_eq!(reach(20), 1);
        assert_eq!(reach(40), 2);
        assert_eq!(reach(60), 3);
        let line = Line::from_cover(cover, (5, 5), 1, 4, 3, 14);
        assert_eq!(line.halo, halo, "a line from its cover has the same halo");
        // A cover of the wrong size is made the size given, not read past.
        let short = Line::from_cover(vec![255; 3], (2, 3), 0, 2, 2, 14);
        assert_eq!(short.cover, vec![255, 255, 255, 0, 0, 0]);
        assert_eq!(short.halo.len(), 6);
    }

    /// Only the family asked for is loaded, once, from the first folder that has it: the game
    /// draws in one family, so it maps that one's files and not the whole library's.
    #[test]
    fn only_the_family_asked_for_is_loaded_and_only_once() {
        let root = std::env::temp_dir().join(format!("larp-textdraw-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (beside, up) = (root.join("bin").join("fonts"), root.join("fonts"));
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::create_dir_all(&up).unwrap();
        // Every file of the library one folder up (the package's), Amiri's beside the program too.
        for f in &crate::uifont::LIBRARY {
            for n in f.files {
                std::fs::write(up.join(n), b"ttf").unwrap();
            }
        }
        for n in ["Amiri-Regular.ttf", "Amiri-Bold.ttf"] {
            std::fs::write(beside.join(n), b"ttf").unwrap();
        }
        let folders = [beside.clone(), up.clone()];
        let mut loaded = Loaded::default();
        let seen = std::cell::RefCell::new(Vec::new());
        let register = |p: &std::path::Path| {
            seen.borrow_mut().push(p.to_path_buf());
            true
        };
        assert_eq!(loaded.family("amiri", &folders, register), 2);
        assert_eq!(
            *seen.borrow(),
            [
                beside.join("Amiri-Regular.ttf"),
                beside.join("Amiri-Bold.ttf")
            ]
        );
        assert_eq!(loaded.family("Amiri", &folders, register), 0, "once only");
        assert_eq!(
            loaded.family("Segoe UI", &folders, register),
            0,
            "not of the library: Windows has it"
        );
        assert_eq!(seen.borrow().len(), 2);
        assert_eq!(loaded.family("Cairo", &folders, register), 1);
        assert_eq!(
            seen.borrow()[2],
            up.join("Cairo[slnt,wght].ttf"),
            "from the first folder that has it"
        );
        // A family whose files are in no folder loads nothing, and is not asked for again.
        std::fs::remove_file(up.join("Rakkas-Regular.ttf")).unwrap();
        assert_eq!(loaded.family("Rakkas", &folders, register), 0);
        assert_eq!(seen.borrow().len(), 3);
        // A file Windows refuses is not counted.
        assert_eq!(
            loaded.family("Tajawal", &folders, &mut |_: &std::path::Path| false),
            0
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_is_drawn_or_measured_for_no_text() {
        assert_eq!(draw("", "Cairo", 16, 400), None);
        assert_eq!(draw("   ", "Cairo", 16, 400), None);
        assert_eq!(draw("F10", "Cairo", 0, 400), None);
        assert_eq!(advance("", "Cairo", 16, 400), 0);
        assert_eq!(advance("F10", "Cairo", 0, 400), 0);
    }
}
