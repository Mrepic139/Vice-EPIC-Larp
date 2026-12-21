//! The game's own text in Arabic: the settings' `game_text` row.
//!
//! The title draws its subtitles, menus and phone from string tables keyed
//! by a 32-bit hash, and its fonts from one Scaleform library
//! (`gfxfontlib_efigs`, Latin letters only). With `game_text` set to one of
//! the Arabic choices, three hooks swap the strings the title looks up for
//! the Arabic pack's, and the font library is replaced as it streams in:
//!
//! - the string lookup (title+0x375d280): its result for a hash the pack
//!   has is the pack's string, whole (no table slot limits its length);
//! - the widget text resolver (title+0xc3f49e, the `mov rdi, [rsp+0x40]`
//!   after its resolve call): the same swap for text widgets ask for by
//!   hash (the hash at `[rsi+0x28]`, the text in that stack slot);
//! - the subtitle formatter (title+0x27f7a70): with Arabic text, the
//!   speaker's name goes after the first line instead of before it, so it
//!   stands on the right as Arabic reads (the pack's lines are shaped and
//!   laid out right to left already);
//! - the layout of a text box (`crate::textlines`): text wider than its box
//!   breaks, and is cut, from the right. The pack's own line breaks, made
//!   for no box in particular, then go where the English has none;
//! - `data.rpf`'s chunks of the font library, as DirectStorage writes them
//!   (`modules::dstorage`), become the pack font's chunks.
//!
//! The pack is the player's: Tetn_5's Arabic localization
//! (github.com/Tetn5/GTA6-Arabic, the release zip's `ar_strings_packed.bin`
//! and `fonts\ar_font_*.bin`), which the launcher fetches, checked, into
//! `arabic\` beside `bin\`. Nothing of it is in this repository. Its two
//! formats, the hook sites and what the title passes at each are Tetn_5's
//! findings; this is a separate implementation of them for larp's loader.
//!
//! - `LAR1` (strings): `"LAR1"`, version 1, entry count, flags (bit 0:
//!   shaped right to left), then that many `(hash, offset, length)` u32
//!   triples in strictly ascending hash order, then the strings, each
//!   NUL-terminated at `offset + length` of the area after the index.
//! - `LAF1` (font): `"LAF1"`, version 1, chunk count, library length, then
//!   that many `(data.rpf offset u64, library offset u32, length u32)`,
//!   then the whole library (it starts `GFX`). A DirectStorage request
//!   from `data.rpf` at a chunk's offset whose result has the chunk's
//!   length gets the chunk.
//!
//! Every hook site's bytes are compared before anything is placed; another
//! build, or a difference at the lookup or the widget site, places nothing
//! and the title shows its English. The subtitle hook is left out alone if
//! its site differs. The pack is checked whole when read (order, bounds,
//! terminators); one fault and nothing is placed.
//!
//! The pause menu's label resolver (`settings::pause`) detours the same
//! string lookup on the same build, and is installed first. Its jump at
//! the lookup's entry is then expected; the swap goes between it and the
//! title (pause menu, then the pack, then the title), so the menu's row
//! gets the pack's word for settings and every other string the pack's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// The retail build these sites are for (1.0.2.1, the BLAKE3 of the exe).
const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// The pack's folder, beside `bin\` (or inside it).
pub const FOLDER: &str = "arabic";
/// The strings file in it.
pub const STRINGS_FILE: &str = "ar_strings_packed.bin";
/// The fonts, in the order of the option's Arabic choices (1 to 4): their
/// names and their files in `arabic\fonts\`.
pub const FONTS: [(&str, &str); 4] = [
    ("IBM Plex Arabic", "ar_font_ibm_plex.bin"),
    ("Thmanyah Sans", "ar_font_thmanyah_sans.bin"),
    ("Thmanyah Serif", "ar_font_thmanyah_serif.bin"),
    ("Tahoma", "ar_font_tahoma.bin"),
];

/// The string lookup: `(context, hash, raw) -> text`.
const LOOKUP_RVA: usize = 0x375_d280;
const LOOKUP_ENTRY: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40]; // push rsi; push rdi; push rbx; sub rsp, 0x40
const LOOKUP_AFTER: &[u8] = &[0x45, 0x31, 0xC9, 0x31, 0xF6]; // xor r9d, r9d; xor esi, esi

/// How the string lookup is taken: by a detour of its entry, or, with the
/// pause menu's detour already there, between that and the title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LookupSite {
    Title,
    AfterPause,
}

/// [`LookupSite`] for the lookup's first bytes (`LOOKUP_ENTRY` then
/// `LOOKUP_AFTER`), given whether the pause menu's detour is in; `None`
/// when they are not the code the hooks were written for.
fn lookup_site(bytes: &[u8], pause_holds: bool) -> Option<LookupSite> {
    let entry_len = LOOKUP_ENTRY.len();
    if bytes.len() < entry_len + LOOKUP_AFTER.len() || &bytes[entry_len..entry_len + LOOKUP_AFTER.len()] != LOOKUP_AFTER {
        return None;
    }
    let entry = &bytes[..entry_len];
    if entry == LOOKUP_ENTRY {
        return Some(LookupSite::Title);
    }
    // `larp_loader::detour`'s jump, then traps over the rest of the entry.
    let jump = entry[0] == 0xE9 && entry[5..].iter().all(|&b| b == 0xCC);
    (pause_holds && jump).then_some(LookupSite::AfterPause)
}

/// Puts the hook `next` after the hook whose way on to the function is
/// `first_next`: `next_original` gets that way on, then `first_next` is
/// `next`. False, and nothing changed, when the first hook is not in.
fn chain(first_next: &AtomicUsize, next: usize, next_original: &AtomicUsize) -> bool {
    use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
    let mut on = first_next.load(Acquire);
    loop {
        if on == 0 {
            return false;
        }
        // Ours first, as the detour publishes the trampoline before the jump.
        next_original.store(on, Release);
        match first_next.compare_exchange(on, next, AcqRel, Acquire) {
            Ok(_) => return true,
            Err(now) => on = now,
        }
    }
}

/// The widget resolver: `call [rax+8]; test al, al; je +5;` then the
/// displaced `mov rdi, [rsp+0x40]`, then `mov cl, [rsi+0x2f]`.
const WIDGET_RVA: usize = 0x0c3_f49e;
const WIDGET_BEFORE: &[u8] = &[0xFF, 0x50, 0x08, 0x84, 0xC0, 0x74, 0x05];
const WIDGET_MOVE: &[u8] = &[0x48, 0x8B, 0x7C, 0x24, 0x40];
const WIDGET_AFTER: &[u8] = &[0x8A, 0x4E, 0x2F];

/// The subtitle formatter: `(out, _, colour, speaker, dialogue) -> length`,
/// and the function it ends with, `(out) -> length`.
const SUBTITLE_RVA: usize = 0x27f_7a70;
const SUBTITLE_ENTRY: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x30]; // push rsi; sub rsp, 0x30
const SUBTITLE_AFTER: &[u8] = &[0x48, 0x8D, 0x44, 0x24, 0x50, 0xBA, 0x00];
const SUBTITLE_FINISH_RVA: usize = 0x54f_9210;
/// The most the subtitle hook writes into the title's buffer, its NUL
/// included (as the pack's own tested hook).
const SUBTITLE_CAP: usize = 0x1800;

/// The option's value: 0 the title's English, 1 to 4 Arabic in `FONTS[n-1]`.
static CHOICE: AtomicU8 = AtomicU8::new(0);
/// How the hooks stand (one of `PLACED_*`).
static PLACED: AtomicU8 = AtomicU8::new(PLACED_NOT_ASKED);
/// Why nothing was placed, for the menu.
static WHY: Mutex<String> = Mutex::new(String::new());
/// The loaded pack, once placed.
static ACTIVE: OnceLock<Active> = OnceLock::new();
/// Whether `data.rpf`'s font chunks are swapped (read on every request).
static FONTS_ON: AtomicBool = AtomicBool::new(false);
/// Where an Arabic subtitle names who speaks (`game_text_names`, [`Names`] as a number).
static NAMES: AtomicU8 = AtomicU8::new(Names::After as u8);

static LOOKUP_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SUBTITLE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SUBTITLE_FINISH: AtomicUsize = AtomicUsize::new(0);

static SWAPPED: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);
static SUBTITLES: AtomicU64 = AtomicU64::new(0);
static FONT_CHUNKS: AtomicU64 = AtomicU64::new(0);

const PLACED_NOT_ASKED: u8 = 0;
const PLACED_YES: u8 = 1;
const PLACED_OTHER_BUILD: u8 = 2;
const PLACED_DIFFERS: u8 = 3;
const PLACED_NO_PACK: u8 = 4;

/// Whether the boxes break Arabic themselves (`crate::textlines`), so that
/// the pack's line breaks can go.
static JOINS: AtomicBool = AtomicBool::new(false);
/// The pack's strings without its line breaks, by hash; `None` for one that
/// keeps them. Made as they are first asked for, kept for good: the title
/// holds their addresses.
static JOINED: Mutex<Option<HashMap<u32, Option<&'static [u8]>>>> = Mutex::new(None);

struct Active {
    strings: Strings,
    font: Font,
}

/// The option's value from the settings (0 to 4; anything else is 0).
pub fn set(choice: u8) {
    CHOICE.store(if usize::from(choice) <= FONTS.len() { choice } else { 0 }, Relaxed);
}

/// Where an Arabic subtitle names who speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    /// The line alone.
    Off = 0,
    /// After the subtitle's first line, in the speaker's colour (as before).
    After = 1,
    /// On a line of its own above the subtitle.
    Above = 2,
}

impl Names {
    /// The option's value from the settings: 0 off, 2 above, anything else after the first line.
    pub fn from_setting(value: u8) -> Names {
        match value {
            0 => Names::Off,
            2 => Names::Above,
            _ => Names::After,
        }
    }
}

/// The speaker names option from the settings ([`Names::from_setting`]).
pub fn set_names(value: u8) {
    NAMES.store(Names::from_setting(value) as u8, Relaxed);
}

fn names() -> Names {
    Names::from_setting(NAMES.load(Relaxed))
}

/// The speaker names option's line in the menu.
pub fn names_status() -> String {
    if CHOICE.load(Relaxed) == 0 {
        "with Arabic game text".into()
    } else {
        match names() {
            Names::After => "Arabic subtitles name who speaks after the first line".into(),
            Names::Above => "Arabic subtitles name who speaks on a line above".into(),
            Names::Off => "Arabic subtitles show the line alone".into(),
        }
    }
}

/// The option's line in the menu.
pub fn status() -> String {
    let choice = CHOICE.load(Relaxed);
    match PLACED.load(Relaxed) {
        PLACED_YES => {
            let chunks = ACTIVE.get().map_or(0, |a| a.font.chunks.len());
            format!(
                "active: {} lines in Arabic so far, {} boxes right to left, font {}/{} chunks{}",
                SWAPPED.load(Relaxed),
                crate::textlines::boxes(),
                FONT_CHUNKS.load(Relaxed).min(chunks as u64),
                chunks,
                if choice == 0 { " (English from the next start)" } else { "" },
            )
        }
        PLACED_OTHER_BUILD => "not for this game build (1.0.2.1 only)".to_owned(),
        PLACED_DIFFERS => "left out: the game's code is not as expected (see the log)".to_owned(),
        PLACED_NO_PACK => WHY.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        _ if choice != 0 => "from the next start".to_owned(),
        _ => String::new(),
    }
}

/// Reads the pack and places the hooks when the option asks for Arabic.
///
/// # Safety
/// `base` is the mapped title image of `size` bytes; no title thread runs
/// yet.
pub unsafe fn install(blake3_hex: &str, base: usize, size: usize) {
    let choice = CHOICE.load(Relaxed);
    if choice == 0 {
        tracing::debug!("game text: the title's own (the game_text option picks Arabic)");
        return;
    }
    // SAFETY: the caller's promise.
    let placed = unsafe { place(usize::from(choice) - 1, blake3_hex, base, size) };
    PLACED.store(placed, Relaxed);
}

/// [`install`] for font `font`; how the hooks stand after.
///
/// # Safety
/// As [`install`].
unsafe fn place(font: usize, blake3_hex: &str, base: usize, size: usize) -> u8 {
    if !blake3_hex.eq_ignore_ascii_case(RETAIL_BUILD) {
        tracing::warn!("game text: Arabic is for game build 1.0.2.1 only; this build keeps its English");
        return PLACED_OTHER_BUILD;
    }
    let no_pack = |why: String| {
        tracing::warn!("game text: {why}; the game keeps its English");
        *WHY.lock().unwrap_or_else(|e| e.into_inner()) = why;
        PLACED_NO_PACK
    };
    let Some(folder) = folder() else {
        return no_pack(format!("the Arabic pack is not in the {FOLDER} folder (the launcher gets it)"));
    };
    let strings = match std::fs::read(folder.join(STRINGS_FILE)).map_err(|e| e.to_string()).and_then(Strings::parse) {
        Ok(s) => s,
        Err(why) => return no_pack(format!("{STRINGS_FILE}: {why}")),
    };
    let (font_name, font_file) = FONTS[font];
    let font_path = folder.join("fonts").join(font_file);
    let font = match std::fs::read(&font_path).map_err(|e| e.to_string()).and_then(Font::parse) {
        Ok(f) => f,
        Err(why) => return no_pack(format!("fonts\\{font_file}: {why}")),
    };
    let end = [LOOKUP_RVA + LOOKUP_ENTRY.len() + LOOKUP_AFTER.len(), WIDGET_RVA + 8, SUBTITLE_RVA + 12, SUBTITLE_FINISH_RVA + 1];
    if end.iter().any(|&e| e > size) {
        tracing::warn!("game text: the image is smaller than the hook sites; nothing placed");
        return PLACED_DIFFERS;
    }
    // SAFETY: inside the mapped image (checked above).
    let at = |rva: usize, len: usize| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, len) };
    let pause_next = crate::settings::pause::text_lookup_next();
    let site = lookup_site(at(LOOKUP_RVA, LOOKUP_ENTRY.len() + LOOKUP_AFTER.len()), pause_next.load(Relaxed) != 0);
    let lookup_ok = site.is_some();
    let widget_ok = at(WIDGET_RVA - WIDGET_BEFORE.len(), 15) == [WIDGET_BEFORE, WIDGET_MOVE, WIDGET_AFTER].concat().as_slice();
    let subtitle_ok = at(SUBTITLE_RVA, 12) == [SUBTITLE_ENTRY, SUBTITLE_AFTER].concat().as_slice();
    if !lookup_ok || !widget_ok {
        tracing::warn!(lookup_ok, widget_ok, "game text: the title's code is not as expected; nothing placed");
        return PLACED_DIFFERS;
    }
    let shaped = strings.shaped;
    let count = strings.count;
    if ACTIVE.set(Active { strings, font }).is_err() {
        return PLACED_YES;
    }
    let hooked = match site {
        // SAFETY: the bytes are checked above; no title thread runs yet.
        Some(LookupSite::Title) => unsafe {
            larp_loader::detour(base + LOOKUP_RVA, LOOKUP_ENTRY, &[], lookup as *const () as usize, &LOOKUP_ORIGINAL)
        }
        .map_err(|e| e.to_string()),
        // No title thread runs yet: the pause menu's resolver is not called
        // while its way on changes.
        _ => chain(pause_next, lookup as *const () as usize, &LOOKUP_ORIGINAL)
            .then_some(())
            .ok_or_else(|| "the pause menu's hook went away".to_owned()),
    };
    if let Err(error) = hooked {
        tracing::warn!(%error, "game text: the string lookup hook was not placed; the game keeps its English");
        return PLACED_DIFFERS;
    }
    if site == Some(LookupSite::AfterPause) {
        tracing::debug!("game text: the string lookup is taken after the pause menu's hook");
    }
    // SAFETY: as above.
    if let Err(error) = unsafe { place_widget(base + WIDGET_RVA) } {
        tracing::warn!(%error, "game text: the widget hook was not placed; some labels stay English");
    }
    if subtitle_ok {
        SUBTITLE_FINISH.store(base + SUBTITLE_FINISH_RVA, Relaxed);
        // SAFETY: as above.
        if let Err(error) = unsafe {
            larp_loader::detour(base + SUBTITLE_RVA, SUBTITLE_ENTRY, &[], subtitle as *const () as usize, &SUBTITLE_ORIGINAL)
        } {
            tracing::warn!(%error, "game text: the subtitle hook was not placed; speakers' names stay on the left");
        }
    } else {
        tracing::warn!("game text: the subtitle formatter is not as expected; speakers' names stay on the left");
    }
    // SAFETY: the caller's promise; the site is checked there.
    match unsafe { crate::textlines::place(base, size) } {
        Ok(()) => JOINS.store(shaped, Relaxed),
        Err(error) => tracing::warn!(%error, "game text: the layout hook was not placed; long Arabic breaks from the left"),
    }
    FONTS_ON.store(true, Relaxed);
    tracing::info!(lines = count, shaped, font = font_name, pack = %folder.display(), "game text: Arabic");
    println!("game text      Arabic ({count} lines, {font_name})");
    PLACED_YES
}

/// The pack's folder: `arabic\` beside `bin\`, else inside it; the first
/// that has the strings file.
fn folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    [bin.parent().map(|root| root.join(FOLDER)), Some(bin.join(FOLDER))]
        .into_iter()
        .flatten()
        .find(|dir| dir.join(STRINGS_FILE).is_file())
}

/// The pack's string for `hash` in place of the title's `text` (kept when
/// null, or when the pack has none).
fn swap(hash: u32, text: *const u8) -> *const u8 {
    if text.is_null() {
        return text;
    }
    match ACTIVE.get().and_then(|a| a.strings.find(hash)) {
        Some(ours) => {
            SWAPPED.fetch_add(1, Relaxed);
            if !JOINS.load(Relaxed) || !ours.windows(3).any(|w| w == BREAK) {
                return ours.as_ptr();
            }
            let mut made = JOINED.lock().unwrap_or_else(|e| e.into_inner());
            let one = made.get_or_insert_default().entry(hash).or_insert_with(|| {
                // SAFETY: the title's own NUL-terminated string.
                let english = unsafe { std::ffi::CStr::from_ptr(text.cast()) }.to_bytes();
                joined(english, &ours[..ours.len() - 1]).map(|text| &*text.leak())
            });
            one.unwrap_or(ours).as_ptr()
        }
        None => {
            MISSED.fetch_add(1, Relaxed);
            text
        }
    }
}

/// The line break of the title's strings.
const BREAK: &[u8] = b"~n~";

/// `arabic` (shaped, as it looks) as one line with its NUL, when it is
/// broken where `english` is not. `None` when its breaks stay: the English
/// has some too, or they are more than that (an empty line), or its markup
/// goes on from one line to the next.
fn joined(english: &[u8], arabic: &[u8]) -> Option<Vec<u8>> {
    let breaks = |text: &[u8]| text.contains(&b'\n') || text.windows(3).any(|w| w == BREAK);
    if breaks(english) || arabic.contains(&b'\n') {
        return None;
    }
    let arabic = std::str::from_utf8(arabic).ok()?;
    let mut reading: Vec<Vec<u16>> = Vec::new();
    // Each piece of markup is one character (of the private area) here, so
    // that it stays whole.
    let mut markup: Vec<&str> = Vec::new();
    for line in arabic.split("~n~") {
        let line = line.trim_matches(' ');
        if line.is_empty() || line.contains('<') {
            return None;
        }
        let (mut units, mut bold, mut coloured) = (Vec::new(), false, false);
        for (i, part) in line.split('~').enumerate() {
            if i % 2 == 0 {
                if part.chars().any(|c| matches!(c, '\u{E000}'..='\u{F8FF}')) {
                    return None;
                }
                units.extend(part.encode_utf16());
                continue;
            }
            match part {
                "b" => bold = !bold,
                "s" => coloured = false,
                "r" | "g" | "y" | "o" | "p" | "w" | "c" | "m" | "t" | "u" | "d" | "l" | "q" => coloured = true,
                _ if part.starts_with("BLIP_") || part.starts_with("INPUT") => {}
                _ => return None,
            }
            units.push(0xE000 + u16::try_from(markup.len()).ok().filter(|&n| n < 0x1900)?);
            markup.push(part);
        }
        // An odd `~`, or a style the next line would go on with.
        if line.matches('~').count() % 2 != 0 || bold || coloured {
            return None;
        }
        reading.push(crate::textlines::turned(&units).into_iter().map(|i| units[i]).collect());
    }
    // Latin words on both sides of a break change places when it goes; the
    // styles around them would not go with them.
    let latin = |c: Option<&u16>| c.is_some_and(|&c| crate::textlines::left_to_right(c));
    let strong = |c: &&u16| crate::textlines::left_to_right(**c) || crate::textlines::shaped(**c);
    if !markup.is_empty()
        && reading.windows(2).any(|w| latin(w[0].iter().rev().find(strong)) && latin(w[1].iter().find(strong)))
    {
        return None;
    }
    let reading = reading.join(&u16::from(b' '));
    let mut out = String::with_capacity(arabic.len() + 1);
    let looks = crate::textlines::turned(&reading).into_iter().map(|i| reading[i]);
    for c in char::decode_utf16(looks) {
        let c = c.ok()?;
        match u32::from(c).checked_sub(0xE000).and_then(|n| markup.get(n as usize)) {
            Some(piece) if c < '\u{F900}' => {
                out.push('~');
                out.push_str(piece);
                out.push('~');
            }
            _ => out.push(c),
        }
    }
    out.push('\0');
    Some(out.into_bytes())
}

/// The pack's own string for one of [`joined`]'s: a subtitle keeps the
/// pack's lines, as the speaker's name goes after the first.
fn with_breaks(text: *const u8) -> *const u8 {
    if !JOINS.load(Relaxed) {
        return text;
    }
    let made = JOINED.lock().unwrap_or_else(|e| e.into_inner());
    let hash = made.iter().flatten().find(|(_, one)| one.is_some_and(|one| one.as_ptr() == text)).map(|(&hash, _)| hash);
    hash.and_then(|hash| ACTIVE.get()?.strings.find(hash)).map_or(text, <[u8]>::as_ptr)
}

/// The third argument is passed on whole, as the pause menu's resolver
/// passes it (`u32`), whichever of the two the title calls first.
unsafe extern "system" fn lookup(context: *mut u8, hash: u32, raw: u32) -> *const u8 {
    type Original = unsafe extern "system" fn(*mut u8, u32, u32) -> *const u8;
    // SAFETY: the detour stored the original, with this signature, before
    // the title could call here.
    let original: Original = unsafe { std::mem::transmute(LOOKUP_ORIGINAL.load(std::sync::atomic::Ordering::Acquire)) };
    // SAFETY: the title's own call, passed on unchanged.
    swap(hash, unsafe { original(context, hash, raw) })
}

/// Called by the widget stub with the hash and the resolved text; what the
/// title uses instead.
extern "system" fn widget(hash: u32, text: *const u8) -> *const u8 {
    swap(hash, text)
}

/// The stub the widget site jumps to: saves the volatile registers and the
/// flags, calls `routine(hash = [rsi+0x28], text = [rsp+0x40])` on an
/// aligned stack, puts its result in that slot, restores, runs the
/// displaced `mov rdi, [rsp+0x40]` and jumps to `resume`.
fn widget_stub(routine: usize, resume: usize) -> Vec<u8> {
    let mut c = vec![0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53]; // pushfq; push rax..r11
    c.extend([0x8B, 0x4E, 0x28]); // mov ecx, [rsi+0x28]
    c.extend([0x48, 0x8B, 0x94, 0x24, 0x80, 0, 0, 0]); // mov rdx, [rsp+0x80]: the site's [rsp+0x40]
    c.extend([0x49, 0x89, 0xE3]); // mov r11, rsp
    c.extend([0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
    c.extend([0x48, 0x83, 0xEC, 0x30]); // sub rsp, 0x30
    c.extend([0x4C, 0x89, 0x5C, 0x24, 0x28]); // mov [rsp+0x28], r11
    c.extend([0x48, 0xB8]);
    c.extend((routine as u64).to_le_bytes()); // mov rax, routine
    c.extend([0xFF, 0xD0]); // call rax
    c.extend([0x48, 0x8B, 0x64, 0x24, 0x28]); // mov rsp, [rsp+0x28]
    c.extend([0x48, 0x89, 0x84, 0x24, 0x80, 0, 0, 0]); // mov [rsp+0x80], rax
    c.extend([0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D]); // pop r11..rax; popfq
    c.extend(WIDGET_MOVE);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// Places the widget stub on a page of ours within reach of `site` and the
/// jump to it over the displaced instruction.
///
/// # Safety
/// `site` is the checked widget site in the mapped title; no title thread
/// runs yet.
unsafe fn place_widget(site: usize) -> Result<(), String> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READ, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let code = widget_stub(widget as *const () as usize, site + WIDGET_MOVE.len());
    let page = larp_loader::near_data(site, 4096).map_err(|e| e.to_string())?;
    let mut old = 0;
    // SAFETY: a fresh page of ours, 4096 bytes, writable.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
        if VirtualProtect(page as _, 4096, PAGE_EXECUTE_READ, &mut old) == 0 {
            return Err(format!("VirtualProtect(stub): {}", std::io::Error::last_os_error()));
        }
        FlushInstructionCache(GetCurrentProcess(), page as _, code.len());
    }
    let rel = i32::try_from(page as i64 - (site as i64 + 5)).map_err(|_| "the stub is out of reach".to_owned())?;
    let mut jump = vec![0xE9];
    jump.extend(rel.to_le_bytes());
    // SAFETY: the caller's promise; `patch` checks the bytes again.
    unsafe { larp_loader::patch(site, WIDGET_MOVE, &jump) }.map_err(|e| e.to_string())
}

unsafe extern "system" fn subtitle(out: *mut u8, arg: u64, colour: u32, speaker: *const u8, dialogue: *const u8) -> usize {
    type Original = unsafe extern "system" fn(*mut u8, u64, u32, *const u8, *const u8) -> usize;
    type Finish = unsafe extern "system" fn(*mut u8) -> usize;
    // SAFETY: stored by the detour before the title could call here.
    let original: Original = unsafe { std::mem::transmute(SUBTITLE_ORIGINAL.load(Relaxed)) };
    if out.is_null() || speaker.is_null() || dialogue.is_null() {
        // SAFETY: the title's own call, passed on unchanged.
        return unsafe { original(out, arg, colour, speaker, dialogue) };
    }
    let dialogue = with_breaks(dialogue);
    // SAFETY: the title passes NUL-terminated strings; so are the pack's.
    let (name, line) = unsafe {
        (std::ffi::CStr::from_ptr(speaker.cast()).to_bytes(), std::ffi::CStr::from_ptr(dialogue.cast()).to_bytes())
    };
    let Some(text) = arranged(colour, name, line, SUBTITLE_CAP, names()) else {
        // SAFETY: as above.
        return unsafe { original(out, arg, colour, speaker, dialogue) };
    };
    SUBTITLES.fetch_add(1, Relaxed);
    // SAFETY: the title's subtitle buffer, which holds `SUBTITLE_CAP` bytes
    // (`arranged` returns fewer, its NUL included).
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    match SUBTITLE_FINISH.load(Relaxed) {
        0 => text.len() - 1,
        finish => {
            // SAFETY: the title's function at its checked address.
            let finish: Finish = unsafe { std::mem::transmute(finish) };
            unsafe { finish(out) }
        }
    }
}

/// A subtitle with Arabic in it, laid out for right to left with the speaker's name in the
/// title's colour markup where `place` puts it: after the first line (then the rest), on a line
/// of its own above, or nowhere; NUL-terminated, at most `cap` bytes (one at least). `None` with
/// no Arabic (no byte of 0x80 or above): the title formats it.
fn arranged(colour: u32, name: &[u8], line: &[u8], cap: usize, place: Names) -> Option<Vec<u8>> {
    if !name.iter().chain(line).any(|&b| b >= 0x80) {
        return None;
    }
    let name = if place == Names::Off { &[][..] } else { name };
    let split = [line.windows(3).position(|w| w == b"~n~"), line.iter().position(|&b| b == b'\n')]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(line.len());
    let (first, rest) = line.split_at(split);
    let cap = cap.max(1);
    let mut out = Vec::with_capacity(cap);
    match place {
        _ if name.is_empty() => out.extend_from_slice(line),
        Names::Above => {
            out.extend_from_slice(format!("~HC_0x{colour:08x}~").as_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(b"~s~~n~");
            out.extend_from_slice(line);
        }
        Names::After | Names::Off => {
            out.extend_from_slice(first);
            out.extend_from_slice(format!(" ~HC_0x{colour:08x}~:").as_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(b"~s~");
            out.extend_from_slice(rest);
        }
    }
    if out.len() > cap - 1 {
        // Cut on a character boundary, never inside a UTF-8 sequence, and never inside a
        // `~...~` token: an open one would take the rest as markup.
        let mut at = cap - 1;
        while at > 0 && out[at] & 0xC0 == 0x80 {
            at -= 1;
        }
        out.truncate(at);
        if out.iter().filter(|&&b| b == b'~').count() % 2 == 1 {
            let open = out.iter().rposition(|&b| b == b'~').unwrap_or(0);
            out.truncate(open);
        }
    }
    out.push(0);
    Some(out)
}

/// Whether DirectStorage should look at the font chunks of file `name`
/// (the title's `data.rpf`, with the Arabic font on).
pub fn fonts_from(name: &str) -> bool {
    FONTS_ON.load(Relaxed) && name.rsplit(['\\', '/']).next().is_some_and(|leaf| leaf.eq_ignore_ascii_case("data.rpf"))
}

/// Whether any font chunk can be swapped (a cheap test for every request).
pub fn fonts_on() -> bool {
    FONTS_ON.load(Relaxed)
}

/// `out`, the result of a request from `data.rpf` at `offset`: the pack
/// font's chunk when it is one of the library's.
pub fn font_chunk(offset: u64, out: &mut [u8]) {
    if let Some(chunk) = ACTIVE.get().and_then(|a| a.font.chunk(offset, out.len())) {
        out.copy_from_slice(chunk);
        let n = FONT_CHUNKS.fetch_add(1, Relaxed) + 1;
        tracing::debug!(offset = format_args!("{offset:#x}"), n, "game text: font chunk swapped");
    }
}

/// A checked `LAR1` pack, kept whole.
struct Strings {
    data: Box<[u8]>,
    count: usize,
    text_start: usize,
    shaped: bool,
}

const LAR1_HEADER: usize = 16;
const LAR1_ENTRY: usize = 12;

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

impl Strings {
    fn parse(data: Vec<u8>) -> Result<Strings, String> {
        if data.len() < LAR1_HEADER || &data[..4] != b"LAR1" {
            return Err("not a LAR1 string pack".into());
        }
        if u32_at(&data, 4) != 1 {
            return Err(format!("LAR1 version {} (1 is read)", u32_at(&data, 4)));
        }
        let count = u32_at(&data, 8) as usize;
        let shaped = u32_at(&data, 12) & 1 != 0;
        let text_start = count
            .checked_mul(LAR1_ENTRY)
            .and_then(|n| n.checked_add(LAR1_HEADER))
            .filter(|&n| n <= data.len())
            .ok_or("the index runs past the end")?;
        let text = &data[text_start..];
        let mut last = None;
        for i in 0..count {
            let at = LAR1_HEADER + i * LAR1_ENTRY;
            let (hash, offset, len) = (u32_at(&data, at), u32_at(&data, at + 4) as usize, u32_at(&data, at + 8) as usize);
            if last.is_some_and(|l| hash <= l) {
                return Err(format!("entry {i} is out of hash order"));
            }
            last = Some(hash);
            match offset.checked_add(len) {
                Some(end) if end < text.len() && text[end] == 0 => {}
                _ => return Err(format!("entry {i} has no terminator in the pack")),
            }
        }
        Ok(Strings { data: data.into_boxed_slice(), count, text_start, shaped })
    }

    /// The string for `hash` with its terminator (lives as long as `self`).
    fn find(&self, hash: u32) -> Option<&[u8]> {
        let (mut lo, mut hi) = (0, self.count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let at = LAR1_HEADER + mid * LAR1_ENTRY;
            match u32_at(&self.data, at).cmp(&hash) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let start = self.text_start + u32_at(&self.data, at + 4) as usize;
                    let len = u32_at(&self.data, at + 8) as usize;
                    return self.data.get(start..=start + len);
                }
            }
        }
        None
    }
}

/// A checked `LAF1` font: the library and where its chunks lie in
/// `data.rpf`.
struct Font {
    chunks: Vec<(u64, usize, usize)>,
    library: Box<[u8]>,
}

impl Font {
    fn parse(data: Vec<u8>) -> Result<Font, String> {
        if data.len() < 16 || &data[..4] != b"LAF1" {
            return Err("not a LAF1 font patch".into());
        }
        if u32_at(&data, 4) != 1 {
            return Err(format!("LAF1 version {} (1 is read)", u32_at(&data, 4)));
        }
        let count = u32_at(&data, 8) as usize;
        let library_len = u32_at(&data, 12) as usize;
        let library_at = count.checked_mul(16).and_then(|n| n.checked_add(16)).ok_or("the table is too long")?;
        if library_at.checked_add(library_len) != Some(data.len()) {
            return Err("its length does not match its header".into());
        }
        let library = &data[library_at..];
        if !library.starts_with(b"GFX") {
            return Err("its library is not a GFX file".into());
        }
        let mut chunks = Vec::with_capacity(count);
        for i in 0..count {
            let at = 16 + i * 16;
            let offset = u64::from(u32_at(&data, at)) | u64::from(u32_at(&data, at + 4)) << 32;
            let (from, len) = (u32_at(&data, at + 8) as usize, u32_at(&data, at + 12) as usize);
            if len == 0 || from.checked_add(len).is_none_or(|end| end > library_len) {
                return Err(format!("chunk {i} lies outside the library"));
            }
            chunks.push((offset, from, len));
        }
        Ok(Font { chunks, library: library.into() })
    }

    fn chunk(&self, offset: u64, len: usize) -> Option<&[u8]> {
        let &(_, from, n) = self.chunks.iter().find(|c| c.0 == offset && c.2 == len)?;
        self.library.get(from..from + n)
    }
}

/// The pack's files the launcher checks for (`arabic\` relative paths).
pub fn pack_files() -> impl Iterator<Item = PathBuf> {
    std::iter::once(PathBuf::from(STRINGS_FILE)).chain(FONTS.iter().map(|(_, f)| Path::new("fonts").join(f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(entries: &[(u32, &str)], flags: u32) -> Vec<u8> {
        let mut index = Vec::new();
        let mut text = Vec::new();
        for (hash, s) in entries {
            index.extend(hash.to_le_bytes());
            index.extend((text.len() as u32).to_le_bytes());
            index.extend((s.len() as u32).to_le_bytes());
            text.extend(s.as_bytes());
            text.push(0);
        }
        let mut out = b"LAR1".to_vec();
        out.extend(1u32.to_le_bytes());
        out.extend((entries.len() as u32).to_le_bytes());
        out.extend(flags.to_le_bytes());
        out.extend(index);
        out.extend(text);
        out
    }

    #[test]
    fn a_pack_finds_each_hash_with_its_terminator_and_misses_the_rest() {
        let s = Strings::parse(pack(&[(3, "مرحبا"), (9, "a"), (40, "")], 1)).unwrap();
        assert!(s.shaped);
        assert_eq!(s.find(3), Some("مرحبا\0".as_bytes()));
        assert_eq!(s.find(9), Some(&b"a\0"[..]));
        assert_eq!(s.find(40), Some(&b"\0"[..]));
        for miss in [0, 4, 10, 41, u32::MAX] {
            assert_eq!(s.find(miss), None);
        }
    }

    #[test]
    fn a_pack_out_of_order_or_without_terminators_is_refused() {
        assert!(Strings::parse(pack(&[(9, "a"), (3, "b")], 0)).is_err());
        assert!(Strings::parse(pack(&[(3, "a"), (3, "b")], 0)).is_err());
        let mut cut = pack(&[(3, "abc")], 0);
        cut.pop();
        assert!(Strings::parse(cut).is_err());
        let mut no_nul = pack(&[(3, "abc")], 0);
        *no_nul.last_mut().unwrap() = b'x';
        assert!(Strings::parse(no_nul).is_err());
        let mut many = pack(&[(3, "a")], 0);
        many[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Strings::parse(many).is_err());
        assert!(Strings::parse(b"LAR2".to_vec()).is_err());
    }

    fn font(chunks: &[(u64, u32, u32)], library: &[u8]) -> Vec<u8> {
        let mut out = b"LAF1".to_vec();
        out.extend(1u32.to_le_bytes());
        out.extend((chunks.len() as u32).to_le_bytes());
        out.extend((library.len() as u32).to_le_bytes());
        for (offset, from, len) in chunks {
            out.extend(offset.to_le_bytes());
            out.extend(from.to_le_bytes());
            out.extend(len.to_le_bytes());
        }
        out.extend(library);
        out
    }

    #[test]
    fn a_font_chunk_is_found_by_its_offset_and_length_only() {
        let f = Font::parse(font(&[(0xadf_3000, 0, 4), (0xadf_c1f0, 4, 3)], b"GFXabcd")).unwrap();
        assert_eq!(f.chunk(0xadf_3000, 4), Some(&b"GFXa"[..]));
        assert_eq!(f.chunk(0xadf_c1f0, 3), Some(&b"bcd"[..]));
        assert_eq!(f.chunk(0xadf_3000, 3), None);
        assert_eq!(f.chunk(0x10, 4), None);
        assert!(Font::parse(font(&[(1, 5, 4)], b"GFXabcd")).is_err());
        assert!(Font::parse(font(&[(1, 0, 4)], b"XYZabcd")).is_err());
        let mut long = font(&[(1, 0, 4)], b"GFXabcd");
        long.push(0);
        assert!(Font::parse(long).is_err());
    }

    #[test]
    fn only_data_rpf_is_looked_at_and_only_with_the_font_on() {
        FONTS_ON.store(false, Relaxed);
        assert!(!fonts_from("G:\\data.rpf"));
        FONTS_ON.store(true, Relaxed);
        assert!(fonts_from("G:\\data.rpf"));
        assert!(fonts_from("game:/DATA.RPF"));
        assert!(!fonts_from("G:\\data.rpf.bak"));
        assert!(!fonts_from("G:\\update\\audio.rpf"));
        FONTS_ON.store(false, Relaxed);
    }

    #[test]
    fn arabic_subtitles_put_the_speaker_after_the_first_line() {
        let ar = "ﺎﺒﺣﺮﻣ";
        let got = arranged(0x11223344, b"Jason", format!("{ar}~n~two").as_bytes(), SUBTITLE_CAP, Names::After).unwrap();
        assert_eq!(got, format!("{ar} ~HC_0x11223344~:Jason~s~~n~two\0").into_bytes());
        // No Arabic: the title formats it.
        assert_eq!(arranged(1, b"Jason", b"Hello", SUBTITLE_CAP, Names::After), None);
        // No speaker: the line alone.
        assert_eq!(arranged(1, b"", ar.as_bytes(), SUBTITLE_CAP, Names::After).unwrap(), format!("{ar}\0").into_bytes());
    }

    /// The speaker's name after the first line (as before), on a line of its own above the
    /// subtitle, or not at all; the option as the settings give it (0 off, 2 above, else after).
    #[test]
    fn arabic_subtitles_put_the_speaker_above_the_line_or_leave_it_out() {
        let ar = "ﺎﺒﺣﺮﻣ";
        let line = format!("{ar}~n~two");
        let above = arranged(0x11223344, b"Jason", line.as_bytes(), SUBTITLE_CAP, Names::Above).unwrap();
        assert_eq!(above, format!("~HC_0x11223344~Jason~s~~n~{ar}~n~two\0").into_bytes());
        let off = arranged(0x11223344, b"Jason", line.as_bytes(), SUBTITLE_CAP, Names::Off).unwrap();
        assert_eq!(off, format!("{line}\0").into_bytes());
        assert_eq!(arranged(1, b"Jason", b"Hello", SUBTITLE_CAP, Names::Above), None);
        assert_eq!(arranged(1, b"", ar.as_bytes(), SUBTITLE_CAP, Names::Above).unwrap(), format!("{ar}\0").into_bytes());
        assert_eq!(Names::from_setting(0), Names::Off);
        assert_eq!(Names::from_setting(1), Names::After);
        assert_eq!(Names::from_setting(2), Names::Above);
        assert_eq!(Names::from_setting(9), Names::After, "anything else is the default");
    }

    /// However long the name and the line and wherever the name goes, a subtitle fits the
    /// title's buffer with its NUL, ends on a whole character and never halves the colour
    /// markup (an open `~` would eat the rest of the line).
    #[test]
    fn a_named_subtitle_is_bounded_and_cut_whole_in_every_place() {
        let name = "ﺟﻴﺴﻮﻥ".repeat(4);
        let line = format!("{}~n~{}", "ﺎ".repeat(30), "ﺏ".repeat(30));
        for place in [Names::Off, Names::After, Names::Above] {
            for cap in [1, 2, 5, 8, 13, 16, 21, 24, 32, 33, 40, 64, 128, SUBTITLE_CAP] {
                let got = arranged(0xff00_ff00, name.as_bytes(), line.as_bytes(), cap, place).unwrap();
                assert!(got.len() <= cap, "{place:?} {cap}: {}", got.len());
                assert_eq!(*got.last().unwrap(), 0, "{place:?} {cap}");
                let text = std::str::from_utf8(&got[..got.len() - 1]).unwrap_or_else(|e| panic!("{place:?} {cap}: {e}"));
                assert_eq!(text.matches('~').count() % 2, 0, "{place:?} {cap}: {text}");
            }
        }
        // Room enough: nothing cut.
        let whole = arranged(0, name.as_bytes(), line.as_bytes(), SUBTITLE_CAP, Names::Above).unwrap();
        assert!(String::from_utf8(whole).unwrap().ends_with(&format!("{}\0", "ﺏ".repeat(30))));
    }

    /// A line as the pack stores it: the words of `s` from right to left,
    /// each letter a presentation form.
    fn look(s: &str) -> String {
        crate::textlines::tests::look(s)
    }

    #[test]
    fn the_packs_line_breaks_go_where_the_english_has_none() {
        let join = |english: &str, arabic: &str| {
            joined(english.as_bytes(), arabic.as_bytes()).map(|t| String::from_utf8(t).unwrap())
        };
        let two = format!("{}~n~{}", look("ab cd"), look("ef gh"));
        assert_eq!(join("one line", &two).unwrap(), format!("{}\0", look("ab cd ef gh")));
        // The English breaks too, an empty line, markup this does not know.
        assert_eq!(join("two~n~lines", &two), None);
        assert_eq!(join("two\nlines", &two), None);
        assert_eq!(join("one", &format!("{}~n~~n~{}", look("ab"), look("cd"))), None);
        assert_eq!(join("one", &format!("{}~n~~sl:0~{}", look("ab"), look("cd"))), None);
        assert_eq!(join("one", &format!("{}~n~<b>{}", look("ab"), look("cd"))), None);
        assert_eq!(join("one", &format!("{}~n~{}~", look("ab"), look("cd"))), None);
        // Latin words the break parted are side by side in their order.
        let parted = format!("GTA {}~n~{} Online", look("ab"), look("cd"));
        assert_eq!(join("one", &parted).unwrap(), format!("{} GTA Online {}\0", look("cd"), look("ab")));
    }

    #[test]
    fn markup_stays_around_its_words_when_the_lines_join() {
        let join = |arabic: &str| joined(b"one", arabic.as_bytes()).map(|t| String::from_utf8(t).unwrap());
        let (a, b, c) = (look("ab"), look("cd"), look("ef"));
        assert_eq!(join(&format!("~b~{b}~b~ {a}~n~{c}")).unwrap(), format!("{c} ~b~{b}~b~ {a}\0"));
        assert_eq!(join(&format!("~o~{b}~s~ {a}~n~{c} ~BLIP_APP_X~")).unwrap(), format!("{c} ~BLIP_APP_X~ ~o~{b}~s~ {a}\0"));
        // A style that goes on in the next line, or Latin words that would
        // change places around one.
        assert_eq!(join(&format!("~b~{b} {a}~n~{c}~b~")), None);
        assert_eq!(join(&format!("~o~{b} {a}~n~{c}")), None);
        assert_eq!(join(&format!("~o~GTA~s~ {a}~n~{c} Online")), None);
    }

    #[test]
    fn a_subtitle_gets_the_packs_lines_and_the_rest_the_joined_text() {
        let own = format!("{}~n~{}", look("ab"), look("cd"));
        let font = Font { chunks: Vec::new(), library: Box::default() };
        let strings = Strings::parse(pack(&[(7, &own), (8, "plain")], 1)).unwrap();
        assert!(ACTIVE.set(Active { strings, font }).is_ok());
        let read = |p: *const u8| unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_str().unwrap().to_owned();
        let english = c"one line".as_ptr().cast();
        // Without the layout hook the pack's breaks stay.
        assert_eq!(read(swap(7, english)), own);
        JOINS.store(true, Relaxed);
        let one = swap(7, english);
        assert_eq!(read(one), look("ab cd"));
        assert_eq!(swap(7, english), one);
        assert_eq!(read(with_breaks(one)), own);
        assert_eq!(read(swap(8, english)), "plain");
        assert_eq!(with_breaks(english), english);
        JOINS.store(false, Relaxed);
    }

    #[test]
    fn a_long_subtitle_is_cut_on_a_character_boundary() {
        let line = "ﺎ".repeat(100);
        let got = arranged(0, b"", line.as_bytes(), 32, Names::After).unwrap();
        assert!(got.len() <= 32);
        assert_eq!(*got.last().unwrap(), 0);
        assert!(std::str::from_utf8(&got[..got.len() - 1]).is_ok());
    }

    #[test]
    fn the_widget_stub_keeps_the_stack_and_runs_the_displaced_move() {
        let stub = widget_stub(0x1122_3344_5566_7788, 0x0102_0304_0506_0708);
        // Eight pushes then eight pops (with the flags), balanced.
        assert_eq!(&stub[..12], &[0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53]);
        let tail = stub.len() - 14 - WIDGET_MOVE.len() - 12;
        assert_eq!(&stub[tail..tail + 12], &[0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D]);
        assert_eq!(&stub[tail + 12..tail + 12 + WIDGET_MOVE.len()], WIDGET_MOVE);
        assert!(stub.windows(8).any(|w| w == 0x1122_3344_5566_7788u64.to_le_bytes()));
        assert!(stub.ends_with(&0x0102_0304_0506_0708u64.to_le_bytes()));
    }

    #[test]
    fn the_choice_names_a_font_or_english() {
        set(9);
        assert_eq!(CHOICE.load(Relaxed), 0);
        set(4);
        assert_eq!(FONTS[usize::from(CHOICE.load(Relaxed)) - 1].0, "Tahoma");
        set(0);
        assert_eq!(larp_game::settings::GAME_TEXT.len(), FONTS.len() + 1);
    }

    /// The lookup's bytes once the pause menu's detour is in: its jump,
    /// traps over the rest of the entry, the next instructions untouched.
    fn after_pause_detour() -> Vec<u8> {
        let mut bytes = [LOOKUP_ENTRY, LOOKUP_AFTER].concat();
        bytes[..5].copy_from_slice(&[0xE9, 0x10, 0x20, 0x30, 0x40]);
        bytes[5..LOOKUP_ENTRY.len()].fill(0xCC);
        bytes
    }

    #[test]
    fn the_lookup_is_still_taken_after_the_pause_menus_hook() {
        let title = [LOOKUP_ENTRY, LOOKUP_AFTER].concat();
        assert_eq!(lookup_site(&title, false), Some(LookupSite::Title));
        // The pause menu (installed first, on the same build) holds the entry.
        assert_eq!(lookup_site(&after_pause_detour(), true), Some(LookupSite::AfterPause));
        // A jump that is not the pause menu's: nothing placed.
        assert_eq!(lookup_site(&after_pause_detour(), false), None);
        // Other code after the entry, with or without the pause menu.
        for at in [LOOKUP_ENTRY.len(), title.len() - 1] {
            let mut other = title.clone();
            other[at] ^= 0xFF;
            assert_eq!(lookup_site(&other, false), None);
            let mut other = after_pause_detour();
            other[at] ^= 0xFF;
            assert_eq!(lookup_site(&other, true), None);
        }
        // Too short to check.
        assert_eq!(lookup_site(&title[..8], false), None);
    }

    #[test]
    fn a_chained_hook_goes_between_the_first_hook_and_the_title() {
        let first_hooks_next = AtomicUsize::new(0x1000);
        let ours = AtomicUsize::new(0);
        assert!(chain(&first_hooks_next, 0x2000, &ours));
        assert_eq!(first_hooks_next.load(Relaxed), 0x2000);
        assert_eq!(ours.load(Relaxed), 0x1000);
        // No first hook in place: nothing changes.
        let missing = AtomicUsize::new(0);
        let ours = AtomicUsize::new(7);
        assert!(!chain(&missing, 0x2000, &ours));
        assert_eq!((missing.load(Relaxed), ours.load(Relaxed)), (0, 7));
    }
}

/// The real detour and the chain on a copy of the lookup's first
/// instructions: both hooks run, and the bytes the detour leaves are the
/// ones [`lookup_site`] takes for the pause menu's.
#[cfg(all(test, windows))]
mod chained {
    use super::*;
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        VirtualProtect,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    type Lookup = unsafe extern "system" fn(*mut u8, u32, u32) -> usize;
    static FIRST_NEXT: AtomicUsize = AtomicUsize::new(0);
    static SECOND_NEXT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn first(context: *mut u8, key: u32, policy: u32) -> usize {
        // SAFETY: the detour or the chain stored a function of this ABI.
        let next: Lookup = unsafe { std::mem::transmute(FIRST_NEXT.load(std::sync::atomic::Ordering::Acquire)) };
        // SAFETY: the caller's arguments, passed on.
        let answer = unsafe { next(context, key, policy) };
        answer + 0x100
    }

    unsafe extern "system" fn second(context: *mut u8, key: u32, policy: u32) -> usize {
        // SAFETY: as above.
        let next: Lookup = unsafe { std::mem::transmute(SECOND_NEXT.load(std::sync::atomic::Ordering::Acquire)) };
        // SAFETY: as above.
        let answer = unsafe { next(context, key, policy) };
        answer + 0x1_0000
    }

    #[test]
    fn both_hooks_run_and_the_title_answers() {
        // The lookup's own first twelve bytes, then `mov eax, edx` (the
        // key is the answer), `add rsp, 0x40; pop rbx; pop rdi; pop rsi; ret`.
        let mut code = [LOOKUP_ENTRY, LOOKUP_AFTER].concat();
        code.extend_from_slice(&[0x89, 0xD0, 0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5F, 0x5E, 0xC3]);
        // SAFETY: a private page of ours, made executable, freed at the end;
        // no other thread runs this code.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len());
            let mut old = 0u32;
            assert_ne!(VirtualProtect(page, 0x1000, PAGE_EXECUTE_READ, &mut old), 0);
            FlushInstructionCache(GetCurrentProcess(), page, code.len());
            let lookup: Lookup = std::mem::transmute(page);
            assert_eq!(lookup(std::ptr::null_mut(), 5, 0), 5);

            larp_loader::detour(page as usize, LOOKUP_ENTRY, &[], first as *const () as usize, &FIRST_NEXT).unwrap();
            let bytes = std::slice::from_raw_parts(page.cast::<u8>(), LOOKUP_ENTRY.len() + LOOKUP_AFTER.len());
            assert_eq!(lookup_site(bytes, true), Some(LookupSite::AfterPause));
            assert_eq!(lookup(std::ptr::null_mut(), 5, 0), 0x105);

            assert!(chain(&FIRST_NEXT, second as *const () as usize, &SECOND_NEXT));
            assert_eq!(lookup(std::ptr::null_mut(), 5, 0), 0x1_0105);
            assert_eq!(lookup(std::ptr::null_mut(), 7, 0), 0x1_0107);

            assert_ne!(VirtualFree(page, 0, MEM_RELEASE), 0);
        }
    }
}
