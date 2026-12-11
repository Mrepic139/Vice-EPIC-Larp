//! V2's own text drawn as whole lines, in the font the player picked from
//! the library (`larp_core::uifont`), by `larp_core::textdraw` (GDI, which
//! joins Arabic letters and lays a right-to-left line out from the right).
//! In English with no font picked nothing here is used and every panel
//! keeps its built-in look.
//!
//! A line is drawn once into a coverage mask and kept in a small cache by
//! its text, face, size and weight: masks hold no colour, the colour is laid
//! on where a line is blended, so one mask serves every colour. Nothing is
//! drawn per frame: the overlay draws a panel only when its content changes.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use larp_core::i18n::{self, Numerals};
use larp_core::textdraw;
use larp_core::uifont::{self, Choice};
pub use larp_core::textdraw::{Line, face};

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
///
/// A family picked whose files are not there (no `fonts` folder, a bad
/// file) leaves English in the built-in look too; Arabic, which the
/// built-in glyphs do not join, is drawn in Windows' own face in its place
/// (`textdraw::face`). Where no line can be drawn at all, every language
/// keeps the built-in look.
pub fn family() -> Option<&'static str> {
    let rtl = i18n::is_rtl();
    let family = choice().family_for(rtl)?;
    if !textdraw::works() || (!rtl && !textdraw::available(family)) {
        return None;
    }
    Some(family)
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
    let made = Arc::new(textdraw::draw(text, &face(family), px, weight)?);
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
    textdraw::advance(text, &face(family), px, weight)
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
}
