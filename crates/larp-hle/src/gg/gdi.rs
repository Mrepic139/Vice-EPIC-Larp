//! Letters for the GG Engine menu's picture from GDI: each text drawn
//! white on black, grayscale antialiased, into a DIB section of its own
//! size; its green is the coverage (`super::paint::Mask`). Fonts are the
//! ones Windows ships, read by name, none bundled.

use std::collections::HashMap;
use std::ffi::c_void;

use super::paint::{Face, Font, Glyphs, Mask};

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct GdiSize {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Default)]
struct TextMetric {
    height: i32,
    ascent: i32,
    descent: i32,
    internal_leading: i32,
    external_leading: i32,
    ave_char_width: i32,
    max_char_width: i32,
    weight: i32,
    overhang: i32,
    digitized_aspect_x: i32,
    digitized_aspect_y: i32,
    first_char: u16,
    last_char: u16,
    default_char: u16,
    break_char: u16,
    italic: u8,
    underlined: u8,
    struck_out: u8,
    pitch_and_family: u8,
    char_set: u8,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(
        hdc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    fn TextOutW(hdc: *mut c_void, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(
        hdc: *mut c_void,
        text: *const u16,
        count: i32,
        size: *mut GdiSize,
    ) -> i32;
    fn GetTextMetricsW(hdc: *mut c_void, metric: *mut TextMetric) -> i32;
    fn GetTextFaceW(hdc: *mut c_void, count: i32, face: *mut u16) -> i32;
    fn GdiFlush() -> i32;
}

const TRANSPARENT: i32 = 1;
const ANTIALIASED_QUALITY: u32 = 4;
const DEFAULT_CHARSET: u32 = 1;
const ICON_FACE: &str = "Segoe MDL2 Assets";

/// A DC of our own and the fonts made for it.
pub(super) struct Gdi {
    dc: *mut c_void,
    fonts: HashMap<Font, (*mut c_void, i32)>,
    icons: Option<bool>,
    /// Chinese text: a face that has its letters.
    chinese: bool,
}

impl Gdi {
    pub fn new(chinese: bool) -> Option<Gdi> {
        // SAFETY: a memory DC of our own, deleted in `drop`.
        let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        if dc.is_null() {
            return None;
        }
        // SAFETY: our DC.
        unsafe { SetBkMode(dc, TRANSPARENT) };
        Some(Gdi {
            dc,
            fonts: HashMap::new(),
            icons: None,
            chinese,
        })
    }

    fn face(&self, face: Face) -> (&'static str, i32) {
        if self.chinese && face != Face::Icon {
            return (
                "Microsoft YaHei UI",
                if matches!(face, Face::Body | Face::Display) { 400 } else { 700 },
            );
        }
        match face {
            Face::Title => ("Bahnschrift SemiBold", 600),
            Face::Display => ("Bahnschrift Light", 300),
            Face::Body => ("Segoe UI", 400),
            Face::Semi => ("Segoe UI Semibold", 600),
            Face::Icon => (ICON_FACE, 400),
        }
    }

    /// The library's family, the em and the weight `font` is drawn at, where V2's text is drawn
    /// in the library's font (`larp_gpu::overlay::text`: a font picked, or Arabic) as whole
    /// shaped lines, an Arabic one read from the right; not the icons.
    fn line_font(&self, font: Font) -> Option<(&'static str, u32, u16)> {
        use larp_gpu::overlay::text;
        let family = text::family().filter(|_| font.face != Face::Icon)?;
        let base = self.face(font.face).1.clamp(100, 900) as u16;
        let weight = larp_core::uifont::more().weight.apply(base);
        Some((family, (font.px as f32 * text::size()).round().max(6.0) as u32, weight))
    }

    /// The font, selected into the DC, and its ascent.
    fn select(&mut self, font: Font) -> i32 {
        let (name, weight) = self.face(font.face);
        let dc = self.dc;
        let &mut (f, ascent) = self.fonts.entry(font).or_insert_with(|| {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: a font of our own, deleted in `drop`; our DC.
            unsafe {
                let f = CreateFontW(
                    -(font.px as i32),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    0,
                    0,
                    ANTIALIASED_QUALITY,
                    0,
                    wide.as_ptr(),
                );
                SelectObject(dc, f);
                let mut m = TextMetric::default();
                GetTextMetricsW(dc, &mut m);
                (f, m.ascent)
            }
        });
        // SAFETY: our DC and font.
        unsafe { SelectObject(dc, f) };
        ascent
    }
}

impl Glyphs for Gdi {
    fn width(&mut self, text: &str, font: Font) -> f32 {
        if let Some((family, em, weight)) = self.line_font(font) {
            use larp_gpu::overlay::text;
            return text::advance(&text::shown(text), family, em, weight) as f32;
        }
        self.select(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = GdiSize { cx: 0, cy: 0 };
        // SAFETY: our DC with its font; the text and size are ours.
        unsafe { GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut size) };
        size.cx as f32
    }

    fn mask(&mut self, text: &str, font: Font) -> Option<Mask> {
        if let Some((family, em, weight)) = self.line_font(font) {
            use larp_gpu::overlay::text;
            let line = text::line(&text::shown(text), family, em, weight)?;
            let more = larp_core::uifont::more().shadow;
            let shadow = larp_core::uifont::Shadow::from_parts(text::shadow(), more);
            return Some(line_mask(&line, em, shadow));
        }
        let ascent = self.select(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = GdiSize { cx: 0, cy: 0 };
        // SAFETY: as in `width`.
        unsafe { GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut size) };
        // Room each side for antialiasing and overhang, and at the right for
        // a face that draws a little wider than it measures (a substitute
        // for a missing one can): a line is never cut short of its last letter.
        let (w, h) = ((size.cx + 4 + font.px as i32 / 2).max(1), (size.cy + 2).max(1));
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: w,
                height: -h,
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                clr_used: 0,
                clr_important: 0,
            },
            colors: [0],
        };
        // SAFETY: a DIB section of our own, selected into our DC while the
        // text is drawn, then put back and deleted; its pixels are read only
        // in between, after GDI's drawing has finished.
        unsafe {
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(self.dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return None;
            }
            let old = SelectObject(self.dc, bitmap);
            let px = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (w * h * 4) as usize);
            px.fill(0);
            SetTextColor(self.dc, 0x00FF_FFFF);
            TextOutW(self.dc, 2, 1, wide.as_ptr(), wide.len() as i32);
            GdiFlush();
            let cov: Vec<u8> = px.chunks_exact(4).map(|p| p[1]).collect();
            SelectObject(self.dc, old);
            DeleteObject(bitmap);
            let center = if font.face == Face::Icon {
                // Icons fill their box: the middle of what they cover.
                let rows: Vec<usize> = (0..h as usize)
                    .filter(|&y| (0..w as usize).any(|x| px_at(&cov, w as usize, x, y) > 40))
                    .collect();
                match (rows.first(), rows.last()) {
                    (Some(&a), Some(&b)) => (a + b) as f32 / 2.0 + 0.5,
                    _ => h as f32 / 2.0,
                }
            } else {
                1.0 + ascent as f32 - 0.34 * font.px as f32
            };
            Some(Mask {
                w: w as usize,
                h: h as usize,
                left: 2,
                center,
                cov,
                halo: Vec::new(),
            })
        }
    }

    fn icons(&mut self) -> bool {
        if let Some(i) = self.icons {
            return i;
        }
        self.select(Font {
            face: Face::Icon,
            px: 16,
        });
        let mut name = [0u16; 64];
        // SAFETY: our DC; the buffer is ours and its length given.
        let n = unsafe { GetTextFaceW(self.dc, name.len() as i32, name.as_mut_ptr()) };
        let got = String::from_utf16_lossy(&name[..(n.max(1) as usize - 1).min(name.len())]);
        let ok = got.eq_ignore_ascii_case(ICON_FACE);
        self.icons = Some(ok);
        ok
    }
}

/// A whole line's mask as the menus' own: its text two pixels in from the box's left edge, with
/// the dark edge drawn under light letters for the shadow's strength `shadow` (as dark as the
/// F10 menu draws it; none when off).
fn line_mask(
    line: &larp_gpu::overlay::text::Line,
    em: u32,
    shadow: larp_core::uifont::Shadow,
) -> Mask {
    let lw = line.width as usize;
    let cut = (line.origin as usize).saturating_sub(2).min(lw);
    let rows = |of: &[u8]| -> Vec<u8> {
        of.chunks_exact(lw.max(1)).flat_map(|row| row[cut..].iter().copied()).collect()
    };
    let cov = rows(&line.cover);
    let edge = larp_core::textdraw::edge(line, shadow);
    let dark = shadow.alpha(0.55);
    let halo = rows(&edge).into_iter().map(|e| (f32::from(e) * dark).round() as u8).collect();
    Mask {
        w: lw - cut,
        h: line.height as usize,
        left: line.origin as usize - cut,
        center: line.middle(em),
        cov,
        halo,
    }
}

fn px_at(cov: &[u8], w: usize, x: usize, y: usize) -> u8 {
    cov[y * w + x]
}

impl Drop for Gdi {
    fn drop(&mut self) {
        // SAFETY: the DC made by `new`, then the fonts made by `select`
        // (none is selected into a DC any more once that is gone).
        unsafe {
            DeleteDC(self.dc);
            for &(f, _) in self.fonts.values() {
                DeleteObject(f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_core::uifont::Shadow;

    /// A line of the library's font carries its dark edge into the GG menus' mask, cut as its
    /// letters are: none when the shadow is off, the line's halo darkened when soft, and when
    /// strong a darker one that also drops a pixel down and right.
    #[test]
    fn a_line_mask_carries_its_edge_only_with_the_shadow_on() {
        let mut cover = vec![0u8; 12 * 9];
        cover[4 * 12 + 6] = 255;
        let line = larp_gpu::overlay::text::Line::from_cover(cover, (12, 9), 4, 6, 4, 16);
        let off = line_mask(&line, 16, Shadow::Off);
        assert!(off.halo.is_empty());
        let soft = line_mask(&line, 16, Shadow::Soft);
        let strong = line_mask(&line, 16, Shadow::Strong);
        for m in [&off, &soft, &strong] {
            assert_eq!((m.w, m.h, m.left), (10, 9, 2), "two columns cut at the left");
            assert_eq!(m.cov.len(), m.w * m.h);
        }
        assert_eq!(soft.halo.len(), soft.cov.len());
        assert_eq!(strong.halo.len(), strong.cov.len());
        let sum = |m: &Mask| m.halo.iter().map(|&h| u32::from(h)).sum::<u32>();
        assert!(sum(&soft) > 0);
        assert!(sum(&strong) > sum(&soft), "a strong edge is darker and wider");
        // Under the letter's own pixel (6, 4), two columns in: the edge is there too.
        assert!(soft.halo[4 * 10 + 4] > 0);
        // The halo reaches (3..=5, 3..=5) in the mask; the drop adds (6, 6) only when strong.
        assert_eq!(soft.halo[6 * 10 + 6], 0);
        assert!(strong.halo[6 * 10 + 6] > 0);
    }
}
