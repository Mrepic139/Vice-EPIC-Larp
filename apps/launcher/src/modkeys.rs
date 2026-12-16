//! Mod keys: the hotkeys a mod asks for in its own settings file (the
//! `.ini` beside it, or the `.ini` files in a folder named after it), and
//! the ones that land on a key something else already uses: ViceLarp's own
//! keys, the GG menus', the game's controls, or another mod's. Both act on
//! one press, so a clash is named before the game starts, with a free key
//! to move it to.
//!
//! What this reads is what the settings file says, not what the mod's code
//! does: a mod that keeps its keys in its code, or in a file of another
//! kind, has none listed. A value that could as well be a number of
//! something (a single digit, a number under a setting not named for a key,
//! a setting about a delay or a count) is passed over, so nothing is called
//! a key that may not be one. Keys written with a modifier (`Ctrl+F7`) are
//! passed over too.
//!
//! [`move_key`] is the one write: the value on that one line, in the form
//! it was written in (hex, a number, or a key's name), the rest of the file
//! byte for byte as it was, and the file as it first was kept beside it.

use std::path::{Path, PathBuf};

use crate::keybind;
use crate::modman::ModEntry;

/// A settings file larger than this is not read.
const MAX_FILE: u64 = 256 << 10;
/// The most settings files read for one mod (its folder's `.ini` files).
const MAX_FILES: usize = 8;
/// A mod file larger than this is not compared with another.
const MAX_TWIN: u64 = 64 << 20;
/// A mod file smaller than this is not compared: a stub, not a mod.
const MIN_TWIN: u64 = 1024;
/// What the settings file as it first was is kept as, beside it, before
/// the first move: `Speedo.ini.before-vicelarp`.
pub const BACKUP_SUFFIX: &str = ".before-vicelarp";
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// How a value was written, so a moved key is written the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `0x79`: hex, its prefix's and digits' case and its digit count.
    Hex { upper_x: bool, upper_digits: bool, digits: u8 },
    /// `121`: the key's code as a number.
    Decimal,
    /// `F10`, `Insert`, `k`: a key's name.
    Name(Case),
    /// `VK_F10`: Windows' own name for the key.
    VkName { upper: bool },
}

/// A name's letters as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Upper,
    Lower,
    Title,
}

/// One hotkey a mod's settings file asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModKey {
    /// The mod's file name as it loads (`Speedo.asi`).
    pub mod_name: String,
    /// Its settings file.
    pub file: PathBuf,
    /// The section the setting is in (`Keys`), empty before any.
    pub section: String,
    /// The setting's name as written (`ToggleKey`).
    pub setting: String,
    /// Its line in the file, from 0.
    pub line: usize,
    /// The value as written (`0x79`).
    pub raw: String,
    pub vk: u8,
    pub form: Form,
}

impl ModKey {
    /// The key as a key cap shows it.
    pub fn cap(&self) -> String {
        cap(self.vk)
    }

    /// The mod without its file kind: `Speedo`.
    pub fn mod_label(&self) -> &str {
        mod_label(&self.mod_name)
    }
}

/// A mod's name without `.asi` or `.dll`.
pub fn mod_label(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".asi") || lower.ends_with(".dll") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// A key something else uses, and what uses it, as a clash names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub vk: u8,
    pub by: String,
}

// ------------------------------------------------------------ names ---

/// Keys the editor's table has no name for, by Windows' names and the
/// ones mods write.
const MORE_NAMES: &[(&[&str], u8)] = &[
    (&["PRIOR"], 0x21),
    (&["NEXT"], 0x22),
    (&["SCROLL", "SCROLLLOCK", "SCRLK"], 0x91),
    (&["PAUSE", "BREAK"], 0x13),
    (&["SNAPSHOT", "PRINTSCREEN", "PRTSC", "PRINT"], 0x2C),
    (&["NUMLOCK"], 0x90),
    (&["CAPITAL"], 0x14),
    (&["LWIN"], 0x5B),
    (&["RWIN"], 0x5C),
    (&["APPS"], 0x5D),
    (&["MULTIPLY"], 0x6A),
    (&["ADD"], 0x6B),
    (&["SUBTRACT"], 0x6D),
    (&["DECIMAL"], 0x6E),
    (&["DIVIDE"], 0x6F),
    (&["OEM_1"], 0xBA),
    (&["OEM_PLUS"], 0xBB),
    (&["OEM_COMMA"], 0xBC),
    (&["OEM_MINUS"], 0xBD),
    (&["OEM_PERIOD"], 0xBE),
    (&["OEM_2"], 0xBF),
    (&["OEM_3"], 0xC0),
    (&["OEM_4"], 0xDB),
    (&["OEM_5"], 0xDC),
    (&["OEM_6"], 0xDD),
    (&["OEM_7"], 0xDE),
];

/// The key a name stands for: the editor's names (`keybind::vk`), F13 to
/// F24, and Windows' own; spaces and case do not matter.
fn named(name: &str) -> Option<u8> {
    let up: String = name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    if up.is_empty() || up.starts_with("0X") {
        return None;
    }
    if let Some(n) = up.strip_prefix('F').and_then(|d| d.parse::<u8>().ok())
        && (1..=24).contains(&n)
        && !up[1..].starts_with('0')
    {
        return Some(0x6F + n);
    }
    if let Some(n) = up.strip_prefix("NUMPAD").and_then(|d| d.parse::<u8>().ok())
        && n <= 9
        && up.len() == 7
    {
        return Some(0x60 + n);
    }
    if up.len() == 1 && up.as_bytes()[0].is_ascii_digit() {
        // "1": a count as often as the key; never read as a key.
        return None;
    }
    keybind::vk(&up)
        .or_else(|| keybind::vk(&up.replace('_', "")))
        .or_else(|| MORE_NAMES.iter().find(|(names, _)| names.contains(&up.as_str())).map(|(_, v)| *v))
}

/// Whether a key's code is one with a name (a key on a keyboard or a mouse
/// button), not a code Windows keeps or gives nothing.
fn known(vk: u8) -> bool {
    matches!(vk, 0x01..=0x06)
        || (vk >= 0x08 && !keybind::vk_name(vk).starts_with("0x"))
        || MORE_NAMES.iter().any(|(_, v)| *v == vk)
        || (0x7C..=0x87).contains(&vk)
}

/// A key as its chip shows it.
pub fn cap(vk: u8) -> String {
    match vk {
        0x91 => "Scroll Lock".to_owned(),
        0x13 => "Pause".to_owned(),
        0x2C => "Print Screen".to_owned(),
        0x90 => "Num Lock".to_owned(),
        0x5B => "Left Windows".to_owned(),
        0x5C => "Right Windows".to_owned(),
        0x5D => "Menu key".to_owned(),
        0x7C..=0x87 => format!("F{}", vk - 0x6F),
        _ => keybind::cap(vk),
    }
}

fn case_of(text: &str) -> Case {
    let letters = text.chars().filter(|c| c.is_ascii_alphabetic());
    let (mut upper, mut lower) = (0, 0);
    for c in letters {
        if c.is_ascii_uppercase() {
            upper += 1;
        } else {
            lower += 1;
        }
    }
    match (upper, lower) {
        (_, 0) => Case::Upper,
        (0, _) => Case::Lower,
        _ => Case::Title,
    }
}

/// A value as a key: what key, and how it is written. `numbers`: whether
/// a plain number may be a key's code (only under a setting named for a
/// key).
fn parse_value(raw: &str, numbers: bool) -> Option<(u8, Form)> {
    let v = raw.trim();
    if v.is_empty() {
        return None;
    }
    // A modifier and a key: passed over.
    if v.len() > 1 && v.split('+').filter(|p| !p.trim().is_empty()).count() > 1 {
        return None;
    }
    let (vk, form) = if let Some(hex) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        if hex.is_empty() || hex.len() > 4 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let n = u16::from_str_radix(hex, 16).ok()?;
        let upper_digits = !hex.chars().any(|c| c.is_ascii_lowercase());
        (u8::try_from(n).ok()?, Form::Hex { upper_x: v.as_bytes()[1] == b'X', upper_digits, digits: hex.len() as u8 })
    } else if v.chars().all(|c| c.is_ascii_digit()) {
        if !numbers || v.len() < 2 || v.len() > 3 {
            return None;
        }
        (v.parse::<u16>().ok().and_then(|n| u8::try_from(n).ok())?, Form::Decimal)
    } else if v.len() > 3 && v.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("VK_")) {
        (named(&v[3..])?, Form::VkName { upper: case_of(v) != Case::Lower })
    } else {
        (named(v)?, Form::Name(case_of(v)))
    };
    (vk != 0 && vk != 0xFF && known(vk)).then_some((vk, form))
}

// ---------------------------------------------------------- settings ---

/// A setting's name split into its words, lower case: `ToggleKey` →
/// `toggle`, `key`; `VKMenu` → `vk`, `menu`; `menu_key_1` → `menu`, `key`, `1`.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let boundary = match prev {
            Some(p) if c.is_ascii_uppercase() => {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
            }
            Some(p) if c.is_ascii_digit() => p.is_ascii_alphabetic(),
            _ => false,
        };
        if boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn key_word(w: &str) -> bool {
    (w.ends_with("key") && !matches!(w, "monkey" | "turkey" | "whiskey" | "jockey" | "hockey" | "donkey"))
        || matches!(w, "bind" | "binding" | "keybind" | "keybinding" | "vk" | "vkey" | "keycode" | "vkcode" | "hotkey")
}

/// Words that say a setting is a number about a key, not the key.
const AMOUNT_WORDS: &[&str] = &[
    "delay", "time", "timeout", "interval", "repeat", "count", "speed", "rate", "ms", "duration", "sensitivity", "mode",
    "enabled", "enable", "disable", "disabled", "check", "state", "type", "id", "size", "scale", "threshold", "max",
    "min", "length", "layout", "num", "number", "amount", "multiplier", "step", "steps", "color", "colour", "sound",
    "volume",
];

/// Whether a setting is named for a key: a key word first or last
/// (`ToggleKey`, `KeyMenu`, `iMenuHotkey`), and no word for an amount
/// beside it (`KeyDelay`, `KeyHoldTime`).
fn named_for_key(name: &str) -> bool {
    let w = words(name);
    // A leading one-letter type prefix (`iMenuKey`) is not a word.
    let w: Vec<&str> = w.iter().map(String::as_str).filter(|s| !s.chars().all(|c| c.is_ascii_digit())).collect();
    let w: &[&str] = match w.first() {
        Some(f) if f.len() == 1 && w.len() > 1 => &w[1..],
        _ => &w,
    };
    let (Some(first), Some(last)) = (w.first(), w.last()) else { return false };
    if !(key_word(first) || key_word(last)) {
        return false;
    }
    !w.iter().any(|x| AMOUNT_WORDS.contains(x))
}

/// Whether a section is about keys: `[Keys]`, `[Hotkeys]`, `[Controls]`.
fn section_for_keys(section: &str) -> bool {
    words(section).iter().any(|w| {
        matches!(
            w.as_str(),
            "key" | "keys" | "hotkey" | "hotkeys" | "keybind" | "keybinds" | "keybinding" | "keybindings" | "binds" | "bindings" | "controls" | "keyboard"
        )
    })
}

/// A line of an `.ini` that sets a value: its name, and where its value
/// is in the line (the value without quotes or a comment after it).
#[derive(Debug, PartialEq, Eq)]
struct Line<'a> {
    name: &'a str,
    value: &'a str,
    at: usize,
}

fn line_of(line: &str) -> Option<Line<'_>> {
    let body = line.trim_end_matches(['\r', '\n']);
    let start = body.trim_start();
    if start.is_empty() || start.starts_with([';', '#', '[']) || start.starts_with("//") {
        return None;
    }
    let eq = body.find('=')?;
    let name = body[..eq].trim();
    if name.is_empty() {
        return None;
    }
    let after = &body[eq + 1..];
    let cut = [after.find(';'), after.find('#'), after.find("//")].into_iter().flatten().min().unwrap_or(after.len());
    let raw = &after[..cut];
    let lead = raw.len() - raw.trim_start().len();
    let mut value = raw.trim();
    let mut at = eq + 1 + lead;
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"')) || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value = &value[1..value.len() - 1];
        at += 1;
    }
    Some(Line { name, value, at })
}

fn section_of(line: &str) -> Option<&str> {
    let t = line.trim();
    let inner = t.strip_prefix('[')?;
    let end = inner.find(']')?;
    Some(inner[..end].trim())
}

/// A settings file's text without its UTF-8 mark; none for a file in
/// another encoding (UTF-16, or not text): such a file is not read.
fn text_of(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes)).ok()
}

/// The keys `text` (a mod's settings file) asks for, as
/// `(line, section, setting, value, key, form)`.
fn keys_in(text: &str) -> Vec<(usize, String, String, String, u8, Form)> {
    let mut section = String::new();
    let mut out = Vec::new();
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if let Some(s) = section_of(line) {
            section = s.to_owned();
            continue;
        }
        let Some(l) = line_of(line) else { continue };
        let by_name = named_for_key(l.name);
        if !by_name && !(section_for_keys(&section) && !words(l.name).iter().any(|w| AMOUNT_WORDS.contains(&w.as_str()))) {
            continue;
        }
        if let Some((vk, form)) = parse_value(l.value, by_name) {
            out.push((i, section.clone(), l.name.to_owned(), l.value.to_owned(), vk, form));
        }
    }
    out
}

// -------------------------------------------------------------- disk ---

/// The settings files of a mod at `path` named `display`: `<name>.ini`
/// beside it, then the `.ini` files in the folder `<name>\` beside it (at
/// most [`MAX_FILES`] in all), case aside.
pub fn settings_files(path: &Path, display: &str) -> Vec<PathBuf> {
    let Some(dir) = path.parent() else { return Vec::new() };
    let stem = mod_label(display);
    let mut out = Vec::new();
    let Ok(listing) = std::fs::read_dir(dir) else { return out };
    let mut folder = None;
    for e in listing.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_file() && name.len() == stem.len() + 4 && name.to_ascii_lowercase().ends_with(".ini")
            && name.get(..stem.len()).is_some_and(|n| n.eq_ignore_ascii_case(stem))
        {
            out.push(e.path());
        } else if kind.is_dir() && name.eq_ignore_ascii_case(stem) {
            folder = Some(e.path());
        }
    }
    out.sort();
    if let Some(folder) = folder {
        let mut inner: Vec<PathBuf> = std::fs::read_dir(&folder)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ini")))
                    .collect()
            })
            .unwrap_or_default();
        inner.sort();
        out.extend(inner);
    }
    out.truncate(MAX_FILES);
    out
}

fn read_small(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    std::fs::read(path).ok()
}

/// The keys the mods that are on ask for in their settings files.
pub fn scan(mods: &[ModEntry]) -> Vec<ModKey> {
    let mut out = Vec::new();
    for m in mods.iter().filter(|m| m.enabled) {
        for file in settings_files(&m.path, &m.display) {
            let Some(bytes) = read_small(&file) else { continue };
            let Some(text) = text_of(&bytes) else { continue };
            for (line, section, setting, raw, vk, form) in keys_in(text) {
                out.push(ModKey { mod_name: m.display.clone(), file: file.clone(), section, setting, line, raw, vk, form });
            }
        }
    }
    out
}

// ----------------------------------------------------------- clashes ---

/// The keys ViceLarp keeps for itself, with the GG menus' keys where the
/// menu file (`menu_style.ini`) moved them, and the freeze clip's.
pub fn ours(menu_file: Option<&str>) -> Vec<Taken> {
    let values = menu_file.map(larp_core::menufile::values).unwrap_or_default();
    let moved = |key: &str| values.get(key).and_then(|v| keybind::vk(v));
    let (engine, gg_mod) = (moved("gg_key"), moved("ggmod_key"));
    let mut out: Vec<Taken> = Vec::new();
    for (vk, label) in keybind::kept_keys() {
        let by = match vk {
            0x78 if gg_mod.is_some_and(|k| k != 0x78) => continue,
            0x7A if engine.is_some_and(|k| k != 0x7A) => "the analog trigger keys (F11)".to_owned(),
            _ => label.to_owned(),
        };
        out.push(Taken { vk, by });
    }
    if let Some(k) = gg_mod.filter(|&k| k != 0x78) {
        out.push(Taken { vk: k, by: format!("GG Mod ({})", cap(k)) });
    }
    if let Some(k) = engine.filter(|&k| k != 0x7A) {
        out.push(Taken { vk: k, by: format!("GG Engine ({})", cap(k)) });
    }
    out.push(Taken { vk: larp_core::freezeclip::KEY_VK, by: "the freeze clip (Scroll Lock)".to_owned() });
    out
}

/// The keys the game's controls (`controls.ini`, as larp reads it) use.
/// The puzzle drags act only in a puzzle, with the game's other keys
/// still: no clash.
pub fn game(controls_ini: Option<&str>) -> Vec<Taken> {
    let (_, keys) = keybind::current(controls_ini);
    let mut out: Vec<Taken> = Vec::new();
    for a in keybind::ACTIONS.iter().filter(|a| !a.name.ends_with("_drag")) {
        for vk in keybind::shown(&keys, a.name) {
            if !out.iter().any(|t| t.vk == vk) {
                out.push(Taken { vk, by: format!("{} in the game", a.label) });
            }
        }
    }
    out
}

fn same_mod(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// For each of `keys`, what else uses its key: `taken`, then other mods'
/// keys. A mouse button clashes with nothing (a mod that takes one means
/// it beside the game), nor does a mod with itself.
pub fn clashes(keys: &[ModKey], taken: &[Taken]) -> Vec<Vec<String>> {
    keys.iter()
        .map(|k| {
            let mut with: Vec<String> = Vec::new();
            if k.vk < 0x08 {
                return with;
            }
            for t in taken.iter().filter(|t| t.vk == k.vk) {
                if !with.contains(&t.by) {
                    with.push(t.by.clone());
                }
            }
            for o in keys.iter().filter(|o| o.vk == k.vk && !same_mod(&o.mod_name, &k.mod_name)) {
                let by = format!("{}'s {}", o.mod_label(), o.setting);
                if !with.contains(&by) {
                    with.push(by);
                }
            }
            with
        })
        .collect()
}

/// The keys a moved key may go to, first choice first.
const CANDIDATES: &[u8] = &[
    0x2D, 0x2E, 0x21, 0x22, 0x24, 0x23, // Insert, Delete, Page Up/Down, Home, End
    0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B, // F1 to F12
    0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, // Num 0 to 9
    b'O', b'P', b'L', b'K', b'J', b'U', b'I', b'N', b'M', b'Y', b'H', b'T', b'G', b'V', b'C', b'Z', b'X', b'B',
];

/// A key `key` can move to: one nothing in `taken` and no mod key uses,
/// that its form can write. None when every one is taken.
pub fn free_key(key: &ModKey, keys: &[ModKey], taken: &[Taken]) -> Option<u8> {
    CANDIDATES.iter().copied().find(|&vk| {
        !taken.iter().any(|t| t.vk == vk) && !keys.iter().any(|k| k.vk == vk) && value_text(key.form, vk).is_some()
    })
}

/// `vk` written in `form`; none for a key the form has no sure way to
/// write (a name other than a letter or an F key, as mods read names in
/// their own ways).
pub fn value_text(form: Form, vk: u8) -> Option<String> {
    let f_key = (0x70..=0x87).contains(&vk).then(|| vk - 0x6F);
    match form {
        Form::Hex { upper_x, upper_digits, digits } => {
            let x = if upper_x { "0X" } else { "0x" };
            let width = usize::from(digits.clamp(1, 4)).max(if vk > 0x0F { 2 } else { 1 });
            Some(if upper_digits { format!("{x}{vk:0width$X}") } else { format!("{x}{vk:0width$x}") })
        }
        Form::Decimal => Some(vk.to_string()),
        Form::Name(case) => {
            let text = if vk.is_ascii_uppercase() { (vk as char).to_string() } else { format!("F{}", f_key?) };
            Some(if case == Case::Lower { text.to_ascii_lowercase() } else { text })
        }
        Form::VkName { upper } => {
            let text = match (vk, f_key) {
                (_, Some(n)) => format!("VK_F{n}"),
                (0x2D, _) => "VK_INSERT".to_owned(),
                (0x2E, _) => "VK_DELETE".to_owned(),
                (0x24, _) => "VK_HOME".to_owned(),
                (0x23, _) => "VK_END".to_owned(),
                (0x21, _) => "VK_PRIOR".to_owned(),
                (0x22, _) => "VK_NEXT".to_owned(),
                (0x60..=0x69, _) => format!("VK_NUMPAD{}", vk - 0x60),
                _ => return None,
            };
            Some(if upper { text } else { text.to_ascii_lowercase() })
        }
    }
}

/// `text` with `key`'s value on its line set to `to` in its form; an
/// error when the line no longer says what it said when it was read.
fn moved_text(text: &str, key: &ModKey, to: u8) -> Result<String, String> {
    let new_value = value_text(key.form, to).ok_or_else(|| format!("{} cannot be written the way this file writes keys.", cap(to)))?;
    let mut out = String::with_capacity(text.len() + 8);
    let mut done = false;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if i == key.line {
            let l = line_of(line).filter(|l| l.name == key.setting && l.value == key.raw);
            let Some(l) = l else {
                return Err("The mod's settings file changed since it was read: look again.".to_owned());
            };
            out.push_str(&line[..l.at]);
            out.push_str(&new_value);
            out.push_str(&line[l.at + l.value.len()..]);
            done = true;
        } else {
            out.push_str(line);
        }
    }
    if done { Ok(out) } else { Err("The mod's settings file changed since it was read: look again.".to_owned()) }
}

/// Where the settings file as it first was is kept.
pub fn backup_of(file: &Path) -> PathBuf {
    let mut name = file.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(BACKUP_SUFFIX);
    file.with_file_name(name)
}

/// Moves `key` to `to` in its mod's settings file: that one value, written
/// as the file writes keys, the rest as it was. The file as it first was
/// is kept beside it ([`backup_of`]) before the first move; the new file
/// replaces the old in one step. Not while the game runs: the mod reads
/// its file when the game starts.
pub fn move_key(key: &ModKey, to: u8) -> Result<String, String> {
    let bytes = read_small(&key.file).ok_or_else(|| "The mod's settings file could not be read.".to_owned())?;
    let bom = bytes.starts_with(UTF8_BOM);
    let text = text_of(&bytes).ok_or_else(|| "The mod's settings file is not plain text.".to_owned())?;
    let new = moved_text(text, key, to)?;
    let backup = backup_of(&key.file);
    if !backup.exists() {
        std::fs::write(&backup, &bytes).map_err(|e| format!("Could not keep a copy of the settings file: {e}"))?;
    }
    let mut name = key.file.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".vicelarp-new");
    let part = key.file.with_file_name(name);
    let mut out = Vec::with_capacity(new.len() + 3);
    if bom {
        out.extend_from_slice(UTF8_BOM);
    }
    out.extend_from_slice(new.as_bytes());
    std::fs::write(&part, &out).map_err(|e| format!("Could not write the settings file: {e}"))?;
    std::fs::rename(&part, &key.file).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("Could not replace the settings file: {e}")
    })?;
    Ok(value_text(key.form, to).unwrap_or_default())
}

/// What the mod keys check finds: the mods' keys, the keys taken, and
/// each key's clashes (by index into `keys`).
#[derive(Debug, Clone, Default)]
pub struct Look {
    pub keys: Vec<ModKey>,
    pub taken: Vec<Taken>,
    pub clashes: Vec<Vec<String>>,
}

impl Look {
    /// How many keys clash with something.
    pub fn clashing(&self) -> usize {
        self.clashes.iter().filter(|c| !c.is_empty()).count()
    }
}

/// The mods' keys and their clashes, from the disk: the mods' settings
/// files, the GG menus' keys in the menu's own file (`menu_file`), and the
/// game's controls in `controls.ini` under `root`.
pub fn look(mods: &[ModEntry], root: &Path, menu_file: Option<&Path>) -> Look {
    let keys = scan(mods);
    let menu = menu_file.filter(|p| p.is_file()).map(crate::runs::read_text);
    let controls = std::fs::read(root.join("controls.ini")).ok().map(|b| keybind::decode(&b));
    let mut taken = ours(menu.as_deref());
    taken.extend(game(controls.as_deref()));
    let clashes = clashes(&keys, &taken);
    Look { keys, taken, clashes }
}

// ------------------------------------------------------------- twins ---

/// Mods that are on and are the same file under two names (byte for
/// byte): it loads twice and hooks the game twice. Each pair once, by
/// name.
pub fn twins(mods: &[ModEntry]) -> Vec<(String, String)> {
    let on: Vec<(&ModEntry, u64)> = mods
        .iter()
        .filter(|m| m.enabled)
        .filter_map(|m| std::fs::metadata(&m.path).ok().map(|md| (m, md.len())))
        .filter(|(_, len)| (MIN_TWIN..=MAX_TWIN).contains(len))
        .collect();
    let mut out = Vec::new();
    for (i, (a, len_a)) in on.iter().enumerate() {
        for (b, len_b) in &on[i + 1..] {
            if len_a != len_b || out.iter().any(|(_, y): &(String, String)| y == &b.display) {
                continue;
            }
            if let (Ok(x), Ok(y)) = (std::fs::read(&a.path), std::fs::read(&b.path))
                && x == y
            {
                out.push((a.display.clone(), b.display.clone()));
            }
        }
    }
    out
}

// --------------------------------------------------------------- words ---

/// The order keys are shown and named in: clashes first, then as read.
/// Kerosene's keys are the ones the launcher set clear of ViceLarp's, so
/// in a clash with another mod that mod's key comes first, as the one to
/// move.
pub fn order(keys: &[ModKey], clashes: &[Vec<String>]) -> Vec<usize> {
    let mut out: Vec<usize> = (0..keys.len()).collect();
    let kerosene = |i: usize| same_mod(&keys[i].mod_name, crate::modman::KEROSENE);
    out.sort_by_key(|&i| (clashes.get(i).is_none_or(Vec::is_empty), kerosene(i)));
    out
}

/// What the Ready check says of the clashes, none without one: the first
/// clash in [`order`] by name, and how many more.
pub fn clash_words(keys: &[ModKey], clashes: &[Vec<String>]) -> Option<String> {
    let mut hit = order(keys, clashes).into_iter().filter(|&i| clashes.get(i).is_some_and(|c| !c.is_empty()));
    let first = hit.next()?;
    let (k, with) = (&keys[first], &clashes[first]);
    let more = hit.count();
    let first = format!("{}'s {} is on {}, which {} uses too", k.mod_label(), k.setting, k.cap(), with[0]);
    Some(if more == 0 {
        format!("{first}: one press does both. Mods, Mod keys can move it to a free key.")
    } else {
        format!("{first}, and {more} more mod {} clash: one press does both. Mods, Mod keys can move them to free keys.", if more == 1 { "key" } else { "keys" })
    })
}

/// What the Ready check says of the same mod twice.
pub fn twin_words(twins: &[(String, String)]) -> Option<String> {
    let (a, b) = twins.first()?;
    let tail = match twins.len() - 1 {
        0 => String::new(),
        1 => ", and one more pair is too".to_owned(),
        n => format!(", and {n} more pairs are too"),
    };
    Some(format!("{a} and {b} are the same file{tail}: it loads twice and hooks the game twice. Turn one off in Mods."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(mod_name: &str, setting: &str, raw: &str, vk: u8, form: Form) -> ModKey {
        ModKey {
            mod_name: mod_name.into(),
            file: PathBuf::from(format!("{mod_name}.ini")),
            section: String::new(),
            setting: setting.into(),
            line: 0,
            raw: raw.into(),
            vk,
            form,
        }
    }

    const HEX: Form = Form::Hex { upper_x: false, upper_digits: true, digits: 2 };

    #[test]
    fn a_settings_name_is_for_a_key_when_a_key_word_starts_or_ends_it() {
        for yes in ["ToggleKey", "MenuKey", "iMenuKey", "Key_Menu", "KeyToggle", "VKMenu", "menu_hotkey", "menukey", "OpenBind", "HoldKey", "key1"] {
            assert!(named_for_key(yes), "{yes}");
        }
        for no in ["KeyDelay", "KeyHoldTime", "DisableKeyCheck", "KeyboardLayout", "MaxKeys", "UseKeyboard", "Monkey", "KeyRepeatRate", "Enabled", "KeyMode"] {
            assert!(!named_for_key(no), "{no}");
        }
        assert_eq!(words("VKToggleMenu2"), ["vk", "toggle", "menu", "2"]);
        assert_eq!(words("i_menu-Key"), ["i", "menu", "key"]);
    }

    #[test]
    fn values_are_read_as_keys_only_when_they_cannot_be_counts() {
        assert_eq!(parse_value("0x79", true), Some((0x79, HEX)));
        assert_eq!(parse_value("0x79", false), Some((0x79, HEX)), "hex is a key's code either way");
        assert_eq!(parse_value("0X7a", true), Some((0x7A, Form::Hex { upper_x: true, upper_digits: false, digits: 2 })));
        assert_eq!(parse_value("121", true), Some((0x79, Form::Decimal)));
        assert_eq!(parse_value("121", false), None, "a number under a setting not named for a key");
        assert_eq!(parse_value("1", true), None, "one digit: a count as often as a key");
        assert_eq!(parse_value("200", true), None, "no key has that code");
        assert_eq!(parse_value("F10", true), Some((0x79, Form::Name(Case::Upper))));
        assert_eq!(parse_value("f10", true), Some((0x79, Form::Name(Case::Lower))));
        assert_eq!(parse_value("Insert", false), Some((0x2D, Form::Name(Case::Title))));
        assert_eq!(parse_value("Page Down", false), Some((0x22, Form::Name(Case::Title))));
        assert_eq!(parse_value("K", false), Some((b'K', Form::Name(Case::Upper))));
        assert_eq!(parse_value("VK_F7", false), Some((0x76, Form::VkName { upper: true })));
        assert_eq!(parse_value("VK_PRIOR", false), Some((0x21, Form::VkName { upper: true })));
        assert_eq!(parse_value("VK_SCROLL", false), Some((0x91, Form::VkName { upper: true })));
        assert_eq!(parse_value("F13", false), Some((0x7C, Form::Name(Case::Upper))));
        assert_eq!(parse_value("Ctrl+F7", true), None, "with a modifier: passed over");
        assert_eq!(parse_value("Num+", true), Some((0x6B, Form::Name(Case::Title))));
        for no in ["true", "on", "", "0x", "0x100", "0xZZ", "F0", "F25", "F01", "US", "0"] {
            assert_eq!(parse_value(no, true), None, "{no:?}");
        }
    }

    #[test]
    fn an_ini_gives_its_keys_with_their_lines_and_sections() {
        let text = "\u{FEFF}; Speedo settings\r\n[General]\r\nEnabled=1\r\nKeyDelay = 150\r\nToggleKey = 0x79 ; F10\r\n\
                    [Keys]\r\nMenu = \"Insert\"\r\nSensitivity = 50\r\nReset=R\r\nCount=12\r\n[Other]\r\nName=F\r\nMenuKey=1\r\n";
        let text = text.trim_start_matches('\u{FEFF}');
        let got = keys_in(text);
        let short: Vec<(usize, &str, &str, &str, u8)> =
            got.iter().map(|(l, s, n, r, vk, _)| (*l, s.as_str(), n.as_str(), r.as_str(), *vk)).collect();
        assert_eq!(
            short,
            [(4, "General", "ToggleKey", "0x79", 0x79), (6, "Keys", "Menu", "Insert", 0x2D), (8, "Keys", "Reset", "R", b'R')]
        );
    }

    #[test]
    fn a_line_finds_its_value_past_quotes_and_comments() {
        let l = line_of("  ToggleKey = \"F10\" ; the menu\r\n").unwrap();
        assert_eq!((l.name, l.value, l.at), ("ToggleKey", "F10", 15));
        let l = line_of("menu_key=Page Down\n").unwrap();
        assert_eq!((l.name, l.value), ("menu_key", "Page Down"));
        assert!(line_of("; key = F10").is_none());
        assert!(line_of("[Keys]").is_none());
        assert!(line_of("no value here").is_none());
    }

    #[test]
    fn clashes_name_vicelarp_the_game_and_other_mods_but_not_the_mod_itself() {
        let taken = vec![Taken { vk: 0x79, by: "the settings menu (F10)".into() }, Taken { vk: b'E', by: "Enter / exit vehicle in the game".into() }];
        let keys = vec![
            key("Speedo.asi", "ToggleKey", "0x79", 0x79, HEX),
            key("Speedo.asi", "AltKey", "0x79", 0x79, HEX),
            key("Trainer.dll", "MenuKey", "F10", 0x79, Form::Name(Case::Upper)),
            key("Trainer.dll", "BoostKey", "E", b'E', Form::Name(Case::Upper)),
            key("Trainer.dll", "AimKey", "0x02", 0x02, HEX),
            key("Free.asi", "Key", "O", b'O', Form::Name(Case::Upper)),
        ];
        let c = clashes(&keys, &taken);
        assert_eq!(c[0], ["the settings menu (F10)", "Trainer's MenuKey"]);
        assert_eq!(c[2], ["the settings menu (F10)", "Speedo's ToggleKey", "Speedo's AltKey"]);
        assert_eq!(c[3], ["Enter / exit vehicle in the game"]);
        assert!(c[4].is_empty(), "a mouse button is the mod's beside the game's");
        assert!(c[5].is_empty());
        assert_eq!(
            clash_words(&keys, &c).unwrap(),
            "Speedo's ToggleKey is on F10, which the settings menu (F10) uses too, and 3 more mod keys clash: \
             one press does both. Mods, Mod keys can move them to free keys."
        );
        assert_eq!(clash_words(&keys[4..], &c[4..]), None);
        // Kerosene's keys are set clear of ViceLarp's: the other mod is
        // named, and listed, first.
        let pair = vec![
            key("Kerosene.asi", "menu_key", "F3", 0x72, Form::Name(Case::Upper)),
            key("Free.asi", "MenuKey", "F3", 0x72, Form::Name(Case::Upper)),
            key("Kerosene.asi", "clean_key", "Home", 0x24, Form::Name(Case::Title)),
        ];
        let c = clashes(&pair, &[]);
        assert_eq!(order(&pair, &c), [1, 0, 2]);
        assert!(clash_words(&pair, &c).unwrap().starts_with("Free's MenuKey is on F3, which Kerosene's menu_key uses too"));
    }

    #[test]
    fn a_free_key_is_one_nothing_uses_that_the_form_can_write() {
        let taken: Vec<Taken> = [0x2D, 0x2E, 0x21, 0x22, 0x24, 0x23, 0x70].into_iter().map(|vk| Taken { vk, by: String::new() }).collect();
        let keys = vec![key("A.asi", "ToggleKey", "F10", 0x79, Form::Name(Case::Upper)), key("B.asi", "Key", "F2", 0x71, Form::Name(Case::Upper))];
        // A name: only F keys and letters are written; F1 taken, F2 a mod's.
        assert_eq!(free_key(&keys[0], &keys, &taken), Some(0x72));
        let hex = key("C.asi", "ToggleKey", "0x79", 0x79, HEX);
        assert_eq!(free_key(&hex, &keys, &[]), Some(0x2D), "a code: any key");
        let all: Vec<Taken> = CANDIDATES.iter().map(|&vk| Taken { vk, by: String::new() }).collect();
        assert_eq!(free_key(&hex, &keys, &all), None);
    }

    #[test]
    fn a_moved_key_is_written_the_way_the_file_writes_keys() {
        assert_eq!(value_text(HEX, 0x2D).as_deref(), Some("0x2D"));
        assert_eq!(value_text(Form::Hex { upper_x: false, upper_digits: false, digits: 4 }, 0x7a).as_deref(), Some("0x007a"));
        assert_eq!(value_text(Form::Hex { upper_x: true, upper_digits: true, digits: 1 }, 0x09).as_deref(), Some("0X9"));
        assert_eq!(value_text(Form::Hex { upper_x: false, upper_digits: true, digits: 1 }, 0x2D).as_deref(), Some("0x2D"));
        assert_eq!(value_text(Form::Decimal, 0x2D).as_deref(), Some("45"));
        assert_eq!(value_text(Form::Name(Case::Title), 0x72).as_deref(), Some("F3"));
        assert_eq!(value_text(Form::Name(Case::Lower), 0x72).as_deref(), Some("f3"));
        assert_eq!(value_text(Form::Name(Case::Lower), b'K').as_deref(), Some("k"));
        assert_eq!(value_text(Form::Name(Case::Title), 0x2D), None, "mods read key names in their own ways");
        assert_eq!(value_text(Form::VkName { upper: true }, 0x21).as_deref(), Some("VK_PRIOR"));
        assert_eq!(value_text(Form::VkName { upper: true }, 0x63).as_deref(), Some("VK_NUMPAD3"));
        assert_eq!(value_text(Form::VkName { upper: true }, b'K'), None);
        // Each written value reads back as the same key in the same form.
        for (form, vk) in [(HEX, 0x2Du8), (Form::Decimal, 0x2D), (Form::Name(Case::Upper), 0x72), (Form::VkName { upper: true }, 0x22)] {
            assert_eq!(parse_value(&value_text(form, vk).unwrap(), true), Some((vk, form)));
        }
    }

    #[test]
    fn moving_changes_that_one_value_and_nothing_else() {
        let text = "[Keys]\r\nToggleKey = 0x79 ; F10\r\nOther=1\r\n";
        let mut k = key("A.asi", "ToggleKey", "0x79", 0x79, HEX);
        k.line = 1;
        assert_eq!(moved_text(text, &k, 0x2D).unwrap(), "[Keys]\r\nToggleKey = 0x2D ; F10\r\nOther=1\r\n");
        let quoted = "menu = \"F10\"\n";
        let mut q = key("A.asi", "menu", "F10", 0x79, Form::Name(Case::Upper));
        q.line = 0;
        assert_eq!(moved_text(quoted, &q, 0x72).unwrap(), "menu = \"F3\"\n");
        // The file changed since: nothing is written.
        assert!(moved_text("[Keys]\r\nToggleKey = 0x78\r\n", &k, 0x2D).is_err());
        assert!(moved_text("[Keys]\r\n", &k, 0x2D).is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vicelarp-modkeys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(dir: &Path, name: &str, enabled: bool) -> ModEntry {
        let file = if enabled { name.to_owned() } else { format!("{name}.off") };
        ModEntry { display: name.into(), path: dir.join(file), enabled }
    }

    #[test]
    fn the_mods_on_are_read_from_their_ini_and_their_folder_and_a_move_keeps_the_old_file() {
        let dir = scratch("scan");
        std::fs::write(dir.join("Speedo.asi"), b"mod").unwrap();
        std::fs::write(dir.join("speedo.INI"), b"\xEF\xBB\xBFToggleKey=0x79\r\nKeyDelay=150\r\n").unwrap();
        std::fs::create_dir_all(dir.join("Kerosene")).unwrap();
        std::fs::write(dir.join("Kerosene.asi"), b"mod").unwrap();
        std::fs::write(dir.join("Kerosene").join("settings.ini"), "menu_key=F3\nnoclip_key=End\nwaypoint_key=Page Down\n").unwrap();
        std::fs::write(dir.join("Off.asi.off"), b"mod").unwrap();
        std::fs::write(dir.join("Off.ini"), "ToggleKey=F10\n").unwrap();
        std::fs::write(dir.join("Wide.asi"), b"mod").unwrap();
        std::fs::write(dir.join("Wide.ini"), b"\xFF\xFEK\0e\0y\0").unwrap();
        let mods = vec![entry(&dir, "Kerosene.asi", true), entry(&dir, "Off.asi", false), entry(&dir, "Speedo.asi", true), entry(&dir, "Wide.asi", true)];
        let keys = scan(&mods);
        let short: Vec<(&str, &str, u8)> = keys.iter().map(|k| (k.mod_name.as_str(), k.setting.as_str(), k.vk)).collect();
        assert_eq!(short, [("Kerosene.asi", "menu_key", 0x72), ("Kerosene.asi", "noclip_key", 0x23), ("Kerosene.asi", "waypoint_key", 0x22), ("Speedo.asi", "ToggleKey", 0x79)]);

        let speedo = &keys[3];
        assert_eq!(move_key(speedo, 0x2D).unwrap(), "0x2D");
        let file = dir.join("speedo.INI");
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFToggleKey=0x2D\r\nKeyDelay=150\r\n");
        assert_eq!(std::fs::read(backup_of(&file)).unwrap(), b"\xEF\xBB\xBFToggleKey=0x79\r\nKeyDelay=150\r\n");
        // Read again, moved again: the first copy is the one kept.
        let again = scan(&mods);
        assert_eq!(again[3].vk, 0x2D);
        move_key(&again[3], 0x2E).unwrap();
        assert_eq!(std::fs::read(backup_of(&file)).unwrap(), b"\xEF\xBB\xBFToggleKey=0x79\r\nKeyDelay=150\r\n");
        // The old read is out of date: refused, nothing written.
        assert!(move_key(speedo, 0x24).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFToggleKey=0x2E\r\nKeyDelay=150\r\n");
        assert!(!dir.join("speedo.INI.vicelarp-new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_mod_under_two_names_is_found_once() {
        let dir = scratch("twins");
        let body = vec![7u8; 4096];
        std::fs::write(dir.join("Speedo.asi"), &body).unwrap();
        std::fs::write(dir.join("Speedo (1).asi"), &body).unwrap();
        std::fs::write(dir.join("Speedo copy.asi"), &body).unwrap();
        std::fs::write(dir.join("Other.asi"), vec![8u8; 4096]).unwrap();
        std::fs::write(dir.join("Stub.asi"), b"x").unwrap();
        std::fs::write(dir.join("Stub2.asi"), b"x").unwrap();
        std::fs::write(dir.join("Off.asi.off"), &body).unwrap();
        let mods = vec![
            entry(&dir, "Other.asi", true),
            entry(&dir, "Off.asi", false),
            entry(&dir, "Speedo (1).asi", true),
            entry(&dir, "Speedo copy.asi", true),
            entry(&dir, "Speedo.asi", true),
            entry(&dir, "Stub.asi", true),
            entry(&dir, "Stub2.asi", true),
        ];
        let t = twins(&mods);
        assert_eq!(t, [("Speedo (1).asi".to_owned(), "Speedo copy.asi".to_owned()), ("Speedo (1).asi".to_owned(), "Speedo.asi".to_owned())]);
        assert_eq!(
            twin_words(&t).unwrap(),
            "Speedo (1).asi and Speedo copy.asi are the same file, and one more pair is too: it loads twice and hooks the game twice. Turn one off in Mods."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vicelarps_keys_follow_the_gg_menus_where_they_were_moved() {
        let plain = ours(None);
        assert!(plain.iter().any(|t| t.vk == 0x78 && t.by == "GG Mod (F9)"));
        assert!(plain.iter().any(|t| t.vk == 0x7A && t.by == "GG Engine (F11)"));
        assert!(plain.iter().any(|t| t.vk == 0x91 && t.by == "the freeze clip (Scroll Lock)"));
        let moved = ours(Some("style = new\ngg_key = insert\nggmod_key = delete\n"));
        assert!(!moved.iter().any(|t| t.vk == 0x78), "F9 is free once GG Mod is on Delete");
        assert!(moved.iter().any(|t| t.vk == 0x2E && t.by == "GG Mod (Delete)"));
        assert!(moved.iter().any(|t| t.vk == 0x2D && t.by == "GG Engine (Insert)"));
        assert!(moved.iter().any(|t| t.vk == 0x7A && t.by == "the analog trigger keys (F11)"));
        let g = game(None);
        assert!(g.iter().any(|t| t.vk == b'W'), "{g:?}");
        assert!(!g.iter().any(|t| t.by.starts_with("Puzzle drag")), "{g:?}");
    }
}
