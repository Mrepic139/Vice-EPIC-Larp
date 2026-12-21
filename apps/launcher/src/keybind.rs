//! The Controls page's key binding editor (Glass): what each binding of
//! `controls.ini` is now, which keys do two things at once, and the file
//! written back so that larp reads exactly the keys picked.
//!
//! Everything here follows larp's own input layer
//! (`crates/larp-hle/src/modules/gameinput/mouse.rs`), which reads the file
//! once when the game starts:
//!
//! - a key name is read by its `parse_vk` ([`vk`]) and written by its
//!   `vk_name` ([`vk_name`]); a binding is a list of keys, `none` for none,
//!   and a value with no key it knows falls back to the built-in key;
//! - the names follow the pad's buttons and are looked up in its order
//!   (`a` before `sprint`), see [`BINDINGS`];
//! - the layout is its `infer_profile`: Classic PC (its `CLASSIC_PRESET`,
//!   also for a file with no bindings or an older Classic PC file), Modern
//!   PC (the built-in keys), or Custom (the file's keys, the built-in key
//!   for any it does not name).
//!
//! The tests hold every table here to the game's source, and read each
//! written file back with these same rules.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub use crate::keyref::Layout;

/// A binding larp reads: its name as written, the names it is looked up by
/// (in larp's order), its built-in key text, and whether larp takes only
/// its first key.
pub struct Binding {
    pub name: &'static str,
    pub lookup: &'static [&'static str],
    pub builtin: &'static str,
    pub single: bool,
}

const fn b(name: &'static str, lookup: &'static [&'static str], builtin: &'static str) -> Binding {
    Binding { name, lookup, builtin, single: false }
}

const fn one(name: &'static str, lookup: &'static [&'static str], builtin: &'static str) -> Binding {
    Binding { name, lookup, builtin, single: true }
}

/// Every binding of `controls.ini` (larp's `build_bindings`, `CONTROLS` and
/// `INI_ONLY_BINDINGS`).
pub const BINDINGS: &[Binding] = &[
    b("move_up", &["moveup", "move_up"], "W"),
    b("move_down", &["movedown", "move_down"], "S"),
    b("move_left", &["moveleft", "move_left"], "A"),
    b("move_right", &["moveright", "move_right"], "D"),
    b("sprint", &["a", "sprint"], "Shift"),
    b("jump", &["x", "jump"], "Space"),
    b("reload", &["b", "reload"], "R"),
    b("enter_vehicle", &["y", "enter_vehicle"], "F"),
    b("interact", &["interact"], "E"),
    b("weapon_wheel", &["lb", "weapon_wheel"], "Tab"),
    b("cover", &["rb", "cover"], "Q"),
    b("crouch", &["ls", "crouch"], "Ctrl"),
    b("look_behind", &["rs", "look_behind"], "C"),
    b("focus", &["focus"], "CapsLock"),
    b("menu", &["menu", "start"], "Esc"),
    b("view", &["view", "back", "select"], "V"),
    b("map", &["map"], "M"),
    b("dpad_up", &["dpadup", "dpad_up"], "Up"),
    b("dpad_down", &["dpaddown", "dpad_down"], "Down"),
    b("dpad_left", &["dpadleft", "dpad_left"], "Left"),
    b("dpad_right", &["dpadright", "dpad_right"], "Right"),
    one("shoot_key", &["rt", "shoot_key"], "X"),
    one("aim_key", &["lt", "aim_key"], "Z"),
    one("handbrake", &["handbrake"], "Space"),
    one("right_stick_mouse", &["rightstickmouse", "right_stick_mouse"], "Alt"),
    b("right_stick_up", &["rightstickup", "right_stick_up"], "I"),
    b("right_stick_down", &["rightstickdown", "right_stick_down"], "K"),
    b("right_stick_left", &["rightstickleft", "right_stick_left"], "J"),
    b("right_stick_right", &["rightstickright", "right_stick_right"], "L"),
    b("walk", &["walk"], "none"),
    b("horn", &["horn"], "none"),
    b("radio_wheel", &["radio_wheel"], "none"),
    b("headlights", &["headlights"], "none"),
    b("left_stick_drag", &["left_stick_drag"], "none"),
    b("right_stick_drag", &["right_stick_drag"], "none"),
    b("soft_trigger", &["softtrigger", "soft_trigger"], "none"),
    b("flight_throttle_up", &["flight_throttle_up", "flightthrottleup"], "none"),
    b("flight_throttle_down", &["flight_throttle_down", "flightthrottledown"], "none"),
    b("flight_yaw_left", &["flight_yaw_left", "flightyawleft"], "none"),
    b("flight_yaw_right", &["flight_yaw_right", "flightyawright"], "none"),
    b("flight_pitch_down", &["flight_pitch_down", "flightpitchdown"], "none"),
    b("flight_pitch_up", &["flight_pitch_up", "flightpitchup"], "none"),
    b("flight_roll_left", &["flight_roll_left", "flightrollleft"], "none"),
    b("flight_roll_right", &["flight_roll_right", "flightrollright"], "none"),
    b("flight_fire", &["flight_fire", "flightfire"], "none"),
    b("flight_gear", &["flight_gear", "flightgear"], "none"),
    b("melee", &["melee"], "none"),
    b("confirm", &["confirm"], "Enter"),
    b("cancel", &["cancel"], "Backspace"),
    b("pause", &["pause"], "P"),
];

/// Classic PC (larp's `CLASSIC_PRESET`).
pub const CLASSIC_PRESET: &[(&str, &str)] = &[
    ("move_up", "W"),
    ("move_down", "S"),
    ("move_left", "A"),
    ("move_right", "D"),
    ("walk", "G"),
    ("sprint", "SPACE"),
    ("jump", "B"),
    ("crouch", "SHIFT"),
    ("reload", "CTRL"),
    ("enter_vehicle", "F, E"),
    ("interact", "none"),
    ("weapon_wheel", "TAB"),
    ("cover", "Q, MOUSE3"),
    ("look_behind", "C"),
    ("focus", "CAPSLOCK"),
    ("confirm", "ENTER"),
    ("cancel", "BACKSPACE"),
    ("view", "V, M"),
    ("menu", "ESC"),
    ("pause", "P"),
    ("map", "none"),
    ("dpad_up", "UP, T"),
    ("dpad_down", "DOWN"),
    ("dpad_left", "LEFT"),
    ("dpad_right", "RIGHT"),
    ("aim_key", "Z"),
    ("shoot_key", "X"),
    ("handbrake", "SPACE"),
    ("right_stick_mouse", "ALT"),
    ("horn", "G"),
    ("radio_wheel", "Q"),
    ("headlights", "H"),
    ("left_stick_drag", "MOUSE4"),
    ("right_stick_drag", "R, MOUSE5"),
    ("flight_throttle_up", "W, NUMADD"),
    ("flight_throttle_down", "S, NUMSUBTRACT"),
    ("flight_yaw_left", "A, NUM7"),
    ("flight_yaw_right", "D, NUM9"),
    ("flight_pitch_down", "NUM8, I"),
    ("flight_pitch_up", "NUM5, K"),
    ("flight_roll_left", "NUM4, J"),
    ("flight_roll_right", "NUM6, L"),
    ("flight_fire", "SPACE, NUM0"),
    ("flight_gear", "G"),
];

/// Classic PC keys added after `profile = classic` files were written
/// (larp's `PRESET_ADDITIONS`): a file without them is still Classic PC.
const PRESET_ADDITIONS: &[&str] = &[
    "radio_wheel",
    "headlights",
    "left_stick_drag",
    "right_stick_drag",
    "flight_throttle_up",
    "flight_throttle_down",
    "flight_yaw_left",
    "flight_yaw_right",
    "flight_pitch_down",
    "flight_pitch_up",
    "flight_roll_left",
    "flight_roll_right",
    "flight_fire",
    "flight_gear",
];

/// An older Classic PC's flight keys (larp's `PREVIOUS_CLASSIC_FLIGHT`).
const PREVIOUS_CLASSIC_FLIGHT: &[(&str, &str)] = &[
    ("flight_throttle_up", "NUMADD"),
    ("flight_throttle_down", "NUMSUBTRACT"),
    ("flight_yaw_left", "Q, NUM7"),
    ("flight_yaw_right", "E, NUM9"),
    ("flight_pitch_down", "W, NUM8"),
    ("flight_pitch_up", "S, NUM5"),
    ("flight_roll_left", "A, NUM4"),
    ("flight_roll_right", "D, NUM6"),
];

/// Key names larp's `parse_vk` reads, with the key each is (besides one
/// letter or digit, and `0x..`).
const VK_NAMES: &[(&[&str], u8)] = &[
    (&["MOUSE1", "LMB", "LEFTMOUSE"], 0x01),
    (&["MOUSE2", "RMB", "RIGHTMOUSE"], 0x02),
    (&["MOUSE3", "MMB"], 0x04),
    (&["MOUSE4", "XBUTTON1"], 0x05),
    (&["MOUSE5", "XBUTTON2"], 0x06),
    (&["SPACE", "SPACEBAR"], 0x20),
    (&["SHIFT"], 0x10),
    (&["LSHIFT", "LEFT_SHIFT", "LEFTSHIFT"], 0xA0),
    (&["RSHIFT", "RIGHT_SHIFT", "RIGHTSHIFT"], 0xA1),
    (&["CTRL", "CNTRL", "CONTROL"], 0x11),
    (&["LCTRL", "LCONTROL", "LEFT_CTRL", "LEFTCTRL"], 0xA2),
    (&["RCTRL", "RCONTROL", "RIGHT_CTRL", "RIGHTCTRL"], 0xA3),
    (&["ALT", "MENU"], 0x12),
    (&["LALT", "LMENU", "LEFT_ALT", "LEFTALT"], 0xA4),
    (&["RALT", "RMENU", "RIGHT_ALT", "RIGHTALT"], 0xA5),
    (&["TAB"], 0x09),
    (&["ENTER", "RETURN"], 0x0D),
    (&["ESC", "ESCAPE"], 0x1B),
    (&["BACKSPACE", "BACK"], 0x08),
    (&["UP", "ARROW_UP"], 0x26),
    (&["DOWN", "ARROW_DOWN"], 0x28),
    (&["LEFT", "ARROW_LEFT"], 0x25),
    (&["RIGHT", "ARROW_RIGHT"], 0x27),
    (&["CAPSLOCK", "CAPS"], 0x14),
    (&["INSERT", "INS"], 0x2D),
    (&["DELETE", "DEL"], 0x2E),
    (&["HOME"], 0x24),
    (&["END"], 0x23),
    (&["PAGEUP", "PGUP"], 0x21),
    (&["PAGEDOWN", "PGDN"], 0x22),
    (&["F1"], 0x70),
    (&["F2"], 0x71),
    (&["F3"], 0x72),
    (&["F4"], 0x73),
    (&["F5"], 0x74),
    (&["F6"], 0x75),
    (&["F7"], 0x76),
    (&["F8"], 0x77),
    (&["F9"], 0x78),
    (&["F10"], 0x79),
    (&["F11"], 0x7A),
    (&["F12"], 0x7B),
    (&["NUM0", "NUMPAD0"], 0x60),
    (&["NUM1", "NUMPAD1"], 0x61),
    (&["NUM2", "NUMPAD2"], 0x62),
    (&["NUM3", "NUMPAD3"], 0x63),
    (&["NUM4", "NUMPAD4"], 0x64),
    (&["NUM5", "NUMPAD5"], 0x65),
    (&["NUM6", "NUMPAD6"], 0x66),
    (&["NUM7", "NUMPAD7"], 0x67),
    (&["NUM8", "NUMPAD8"], 0x68),
    (&["NUM9", "NUMPAD9"], 0x69),
    (&["NUMMULTIPLY", "NUMPADMULTIPLY", "NUM*"], 0x6A),
    (&["NUMADD", "NUMPADADD", "NUMPLUS", "NUM+"], 0x6B),
    (&["NUMSUBTRACT", "NUMPADSUBTRACT", "NUMMINUS", "NUM-"], 0x6D),
    (&["NUMDECIMAL", "NUMPADDECIMAL", "NUM."], 0x6E),
    (&["NUMDIVIDE", "NUMPADDIVIDE", "NUM/"], 0x6F),
    (&["MINUS", "-"], 0xBD),
    (&["EQUALS", "PLUS", "="], 0xBB),
    (&["COMMA", ","], 0xBC),
    (&["PERIOD", "DOT", "."], 0xBE),
    (&["SLASH", "/"], 0xBF),
    (&["SEMICOLON", ";"], 0xBA),
    (&["LBRACKET", "["], 0xDB),
    (&["RBRACKET", "]"], 0xDD),
    (&["BACKSLASH", "\\"], 0xDC),
    (&["GRAVE", "TILDE", "`"], 0xC0),
    (&["QUOTE", "'"], 0xDE),
];

/// The key a name stands for, as larp's `parse_vk` reads it.
pub fn vk(name: &str) -> Option<u8> {
    let s = name.trim().to_ascii_uppercase();
    if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(s.as_bytes()[0]);
    }
    if let Some(hex) = s.strip_prefix("0X")
        && let Ok(v) = u8::from_str_radix(hex, 16)
    {
        return Some(v);
    }
    VK_NAMES.iter().find(|(names, _)| names.contains(&s.as_str())).map(|(_, v)| *v)
}

/// A key's name as larp writes it (its `vk_name`): what the editor writes.
pub fn vk_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    let named = match vk {
        0x01 => "Mouse1",
        0x02 => "Mouse2",
        0x04 => "Mouse3",
        0x05 => "Mouse4",
        0x06 => "Mouse5",
        0x20 => "Space",
        0x10 => "Shift",
        0xA0 => "LShift",
        0xA1 => "RShift",
        0x11 => "Ctrl",
        0xA2 => "LCtrl",
        0xA3 => "RCtrl",
        0x12 => "Alt",
        0xA4 => "LAlt",
        0xA5 => "RAlt",
        0x09 => "Tab",
        0x0D => "Enter",
        0x1B => "Esc",
        0x08 => "Backspace",
        0x26 => "Up",
        0x28 => "Down",
        0x25 => "Left",
        0x27 => "Right",
        0x14 => "CapsLock",
        0x2D => "Insert",
        0x2E => "Delete",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x70..=0x7B => return format!("F{}", vk - 0x70 + 1),
        0x60..=0x69 => return format!("Num{}", vk - 0x60),
        0x6A => "NumMultiply",
        0x6B => "NumAdd",
        0x6D => "NumSubtract",
        0x6E => "NumDecimal",
        0x6F => "NumDivide",
        0xBD => "Minus",
        0xBB => "Equals",
        0xBC => "Comma",
        0xBE => "Period",
        0xBF => "Slash",
        0xBA => "Semicolon",
        0xDB => "LBracket",
        0xDD => "RBracket",
        0xDC => "Backslash",
        0xC0 => "Grave",
        0xDE => "Quote",
        other => return format!("0x{other:02X}"),
    };
    named.to_owned()
}

/// A key as its chip shows it.
pub fn cap(vk: u8) -> String {
    let named = match vk {
        0x01 => "LMB",
        0x02 => "RMB",
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num .",
        0x6F => "Num /",
        0xA4 => "Left Alt",
        0xA5 => "Right Alt",
        0xBD => "-",
        0xBB => "=",
        0xBC => ",",
        0xBE => ".",
        0xBF => "/",
        0xBA => ";",
        0xDB => "[",
        0xDD => "]",
        0xDC => "\\",
        0xC0 => "`",
        0xDE => "'",
        0x60..=0x69 => return format!("Num {}", vk - 0x60),
        _ => return crate::keyref::key_name(&vk_name(vk)),
    };
    named.to_owned()
}

/// `controls.ini`'s bytes as text, as larp decodes them (its
/// `decode_controls`): UTF-16 by its byte order mark, else UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], word: fn([u8; 2]) -> u16| {
        let words = rest.chunks_exact(2).map(|c| word([c[0], c[1]]));
        char::decode_utf16(words).map(|c| c.unwrap_or('\u{FFFD}')).collect()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// `key = value` entries as larp reads them (its `parse_ini_text`).
pub fn entries(text: &str) -> HashMap<String, String> {
    crate::keyref::parse(text)
}

/// The value's keys as larp's `configured_keys` takes them: `Some([])` for
/// `none`, none when it names no key larp knows (the next name, else the
/// built-in key, counts).
fn value_keys(raw: &str) -> Option<Vec<u8>> {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("unbound") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for k in t.split(',').filter_map(|p| vk(p.trim())) {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// What `map`'s built-in M does: the pause menu, not the map ([`Keys`]
/// marks it so it is not taken for an `M` the file names).
const MAP_BUILT_IN: u8 = 0;

/// Each binding's keys as larp builds them from `entries`, by name. A
/// single-key binding keeps its first key only; `map` left to its built-in
/// M carries [`MAP_BUILT_IN`].
pub type Keys = BTreeMap<&'static str, Vec<u8>>;

fn binding(name: &str) -> Option<&'static Binding> {
    BINDINGS.iter().find(|b| b.name == name)
}

/// What larp builds from `entries` as a Custom file: each binding's own
/// keys, else the built-in ones.
pub fn resolve(entries: &HashMap<String, String>) -> Keys {
    let mut out = Keys::new();
    for b in BINDINGS {
        let configured = b.lookup.iter().find_map(|n| entries.get(*n).and_then(|v| value_keys(v)));
        let mut keys = match (b.name, configured) {
            // `walk`: a value that names no key is none (`walk_keys`).
            ("walk", None) => Vec::new(),
            (_, Some(k)) => k,
            ("map", None) => vec![b'M', MAP_BUILT_IN],
            (_, None) => value_keys(b.builtin).unwrap_or_default(),
        };
        if b.single {
            keys.truncate(1);
        }
        out.insert(b.name, keys);
    }
    out
}

fn preset_entries(preset: &[(&str, &str)]) -> HashMap<String, String> {
    preset.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn has_binding(entries: &HashMap<String, String>, name: &str) -> bool {
    binding(name).is_some_and(|b| b.lookup.iter().any(|n| entries.contains_key(*n)))
}

fn with_additions(entries: &HashMap<String, String>) -> HashMap<String, String> {
    let mut filled = entries.clone();
    for (k, v) in CLASSIC_PRESET {
        if PRESET_ADDITIONS.contains(k) && !has_binding(entries, k) {
            filled.insert((*k).to_owned(), (*v).to_owned());
        }
    }
    filled
}

/// The Classic PC keys.
pub fn classic() -> Keys {
    resolve(&preset_entries(CLASSIC_PRESET))
}

/// The built-in (Modern PC) keys.
pub fn modern() -> Keys {
    resolve(&HashMap::new())
}

/// larp's `matches_previous_classic`: an older Classic PC file.
fn previous_classic(entries: &HashMap<String, String>) -> bool {
    let current = preset_entries(CLASSIC_PRESET);
    let filled = with_additions(entries);
    let explicit_drag = entries.contains_key("right_stick_drag");
    if before_drag_update(filled.clone(), current.clone(), explicit_drag) {
        return true;
    }
    let (mut previous, mut actual) = (current, filled);
    for (k, v) in PREVIOUS_CLASSIC_FLIGHT {
        previous.insert((*k).into(), (*v).into());
        if !has_binding(entries, k) {
            actual.insert((*k).into(), (*v).into());
        }
    }
    resolve(&actual) == resolve(&previous) || before_drag_update(actual, previous, explicit_drag)
}

fn before_drag_update(mut actual: HashMap<String, String>, mut previous: HashMap<String, String>, explicit: bool) -> bool {
    previous.insert("right_stick_drag".into(), "MOUSE5".into());
    if !explicit {
        actual.insert("right_stick_drag".into(), "MOUSE5".into());
    }
    let actual = resolve(&actual);
    if actual == resolve(&previous) {
        return true;
    }
    previous.insert("cover".into(), "Q".into());
    previous.insert("jump".into(), "MOUSE3, B".into());
    if actual == resolve(&previous) {
        return true;
    }
    previous.insert("jump".into(), "none".into());
    previous.insert("melee".into(), "MOUSE3, B".into());
    actual == resolve(&previous)
}

/// The layout larp takes the file for (its `infer_profile`).
pub fn layout(entries: &HashMap<String, String>) -> Layout {
    let profile = entries.get("profile").map(|p| p.trim().to_ascii_lowercase());
    let profile = match profile.as_deref() {
        Some("modern" | "default") => Some(Layout::Modern),
        Some("classic") => Some(Layout::Classic),
        Some("custom") => Some(Layout::Custom),
        _ => None,
    };
    let no_bindings = || !BINDINGS.iter().any(|b| b.lookup.iter().any(|n| entries.contains_key(*n)));
    let is_classic = || no_bindings() || resolve(&with_additions(entries)) == classic() || previous_classic(entries);
    match profile {
        Some(Layout::Classic) | None if is_classic() => Layout::Classic,
        Some(Layout::Modern) | None if resolve(entries) == modern() => Layout::Modern,
        _ => Layout::Custom,
    }
}

/// The keys the game starts with for the file `text` (none: no file).
pub fn current(text: Option<&str>) -> (Layout, Keys) {
    let entries = entries(text.unwrap_or(""));
    let layout = layout(&entries);
    let keys = match layout {
        Layout::Classic => classic(),
        Layout::Modern => modern(),
        Layout::Custom => resolve(&entries),
    };
    (layout, keys)
}

/// A binding's keys as a value of the file.
fn value_text(keys: &[u8]) -> String {
    let names: Vec<String> = keys.iter().filter(|&&k| k != MAP_BUILT_IN).map(|&k| vk_name(k)).collect();
    if names.is_empty() { "none".to_owned() } else { names.join(", ") }
}

/// The line ending of `text` (CRLF when it has one).
fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The name of a `key = value` line (none for comments, sections, blanks).
fn line_key(line: &str) -> Option<&str> {
    let code = line.split([';', '#']).next().unwrap_or("").trim();
    if code.is_empty() || code.starts_with('[') {
        return None;
    }
    code.split_once('=').map(|(k, _)| k.trim())
}

/// `text` with `name = value` in place of its first line for `name` or any
/// of `others` (the rest of those go), or added at the end; comments,
/// sections and every other line stay (larp's `upsert_ini_key`).
fn upsert(text: &str, name: &str, others: &[&str], value: &str) -> String {
    let is = |k: &str| k.eq_ignore_ascii_case(name) || others.iter().any(|o| k.eq_ignore_ascii_case(o));
    let mut lines: Vec<String> = Vec::new();
    let mut done = false;
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        if line_key(line).is_some_and(is) {
            if !done {
                lines.push(format!("{name} = {value}"));
                done = true;
            }
            continue;
        }
        lines.push(line.to_owned());
    }
    if !done {
        if lines.is_empty() {
            lines.push("# Mouse & Keyboard controls for larp (keys set in ViceLarp and F10 -> Controls)".to_owned());
        }
        lines.push(format!("{name} = {value}"));
    }
    join(text, lines)
}

/// `text` without the lines for any of `names`.
fn remove(text: &str, names: &[&str]) -> String {
    let lines: Vec<String> = text
        .trim_start_matches('\u{FEFF}')
        .lines()
        .filter(|l| !line_key(l).is_some_and(|k| names.iter().any(|n| k.eq_ignore_ascii_case(n))))
        .map(str::to_owned)
        .collect();
    join(text, lines)
}

fn join(text: &str, lines: Vec<String>) -> String {
    let end = eol(text);
    let mut out = lines.join(end);
    if !out.is_empty() {
        out.push_str(end);
    }
    if text.starts_with('\u{FEFF}') {
        out.insert(0, '\u{FEFF}');
    }
    out
}

/// Why a file could not be written as asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The written file would read back differently (never expected: the
    /// file is then left as it is).
    ReadsBack(String),
}

/// The file `text` (empty for none) rewritten so the game starts with
/// `want`: Classic PC when `want` is it, the same layout when nothing
/// changed, else Custom with every binding that differs from the built-in
/// key named (larp's Custom falls back to the built-in key, not Classic
/// PC's). Lines the editor does not own (sensitivity, comments, sections,
/// unknown keys) stay as they are. Checked by reading it back.
pub fn write(text: &str, want: &Keys) -> Result<Option<String>, WriteError> {
    let entries = entries(text);
    let (_, now) = current(Some(text));
    if &now == want {
        return Ok(None);
    }
    let all: Vec<&str> = BINDINGS.iter().flat_map(|b| b.lookup.iter().copied()).collect();
    let out = if want == &classic() {
        let mut out = remove(text, &all);
        for (k, v) in CLASSIC_PRESET {
            out = upsert(&out, k, &[], v);
        }
        upsert(&remove(&out, &["pad_layout"]), "profile", &[], "classic")
    } else {
        let built_in = modern();
        let in_file = resolve(&entries);
        let mut out = text.to_owned();
        for b in BINDINGS {
            let keys = &want[b.name];
            let named = has_binding(&entries, b.name);
            let same = if named { &in_file[b.name] == keys } else { &built_in[b.name] == keys };
            if same {
                continue;
            }
            let others: Vec<&str> = b.lookup.iter().copied().filter(|n| *n != b.name).collect();
            out = upsert(&out, b.name, &others, &value_text(keys));
        }
        // A layout of its own names the pad scheme the preset stood for, as
        // larp does when a key is changed in F10: without it larp guesses
        // the scheme from a few keys, and Headlights may send the other
        // button.
        let scheme = match layout(&entries) {
            Layout::Classic => Some("default"),
            Layout::Modern => Some("classic"),
            Layout::Custom => None,
        };
        let said = entries.get("pad_layout").is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "default" | "classic"));
        if let Some(scheme) = scheme.filter(|_| !said) {
            out = upsert(&out, "pad_layout", &[], scheme);
        }
        upsert(&out, "profile", &[], "custom")
    };
    let (_, back) = current(Some(&out));
    if &back != want {
        let differ: Vec<&str> = BINDINGS.iter().map(|b| b.name).filter(|n| back[n] != want[n]).collect();
        return Err(WriteError::ReadsBack(differ.join(", ")));
    }
    Ok(Some(out))
}

// ------------------------------------------------------------- rows ---

/// Where an action's row is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    OnFoot,
    Driving,
    Menus,
}

/// What pressing a binding sends: two bindings that send the same never
/// clash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Ls,
    Rs,
    Start,
    View,
    Up,
    Down,
    Left,
    Right,
    Lt,
    Rt,
    LsRs,
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Walk,
    StickMouse,
    StickUp,
    StickDown,
    StickLeft,
    StickRight,
    DragLeft,
    DragRight,
    /// LT and RT held part of the way while it is held.
    SoftTrigger,
}

/// When a binding acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// Always (larp presses it wherever the game is).
    Always,
    /// Always, and it is needed at the wheel (drive, steer, get out, look,
    /// change the camera).
    AtTheWheelToo,
    /// Only at the wheel, in place of the key's other action there
    /// (`handbrake`, `horn`, `radio_wheel`, `headlights`).
    WheelOnly,
}

/// A binding as the editor lists or checks it.
pub struct Action {
    pub name: &'static str,
    pub label: &'static str,
    /// Listed (and changed) in the editor; the others are only checked
    /// against.
    pub group: Option<Group>,
    out: Out,
    when: When,
}

const fn act(name: &'static str, label: &'static str, group: Group, out: Out, when: When) -> Action {
    Action { name, label, group: Some(group), out, when }
}

const fn other(name: &'static str, label: &'static str, out: Out) -> Action {
    Action { name, label, group: None, out, when: When::Always }
}

/// The editor's rows, in their order, named for what they do under the
/// game's Default pad scheme (as the Controls page's reference names them:
/// `sprint` is A, which jumps), and the other bindings keys are checked
/// against. The flight keys act only in the pilot's seat, in place of the
/// key's other action there, so they clash with nothing.
pub const ACTIONS: &[Action] = &[
    act("move_up", "Move forward / gas", Group::OnFoot, Out::MoveUp, When::AtTheWheelToo),
    act("move_down", "Move back / brake", Group::OnFoot, Out::MoveDown, When::AtTheWheelToo),
    act("move_left", "Move left / steer left", Group::OnFoot, Out::MoveLeft, When::AtTheWheelToo),
    act("move_right", "Move right / steer right", Group::OnFoot, Out::MoveRight, When::AtTheWheelToo),
    act("crouch", "Sprint", Group::OnFoot, Out::Ls, When::Always),
    act("sprint", "Jump", Group::OnFoot, Out::A, When::Always),
    act("reload", "Crouch", Group::OnFoot, Out::B, When::Always),
    act("jump", "Melee", Group::OnFoot, Out::X, When::Always),
    act("walk", "Walk (hold)", Group::OnFoot, Out::Walk, When::Always),
    act("aim_key", "Aim (key)", Group::OnFoot, Out::Lt, When::Always),
    act("shoot_key", "Shoot (key)", Group::OnFoot, Out::Rt, When::Always),
    act("weapon_wheel", "Weapon wheel (hold)", Group::OnFoot, Out::Lb, When::Always),
    act("cover", "Cover", Group::OnFoot, Out::Rb, When::Always),
    act("enter_vehicle", "Enter / exit vehicle", Group::OnFoot, Out::Y, When::AtTheWheelToo),
    act("interact", "Interact", Group::OnFoot, Out::Right, When::Always),
    act("look_behind", "Look behind", Group::OnFoot, Out::Rs, When::AtTheWheelToo),
    act("focus", "Focus", Group::OnFoot, Out::LsRs, When::Always),
    act("handbrake", "Handbrake", Group::Driving, Out::A, When::WheelOnly),
    act("horn", "Horn", Group::Driving, Out::Ls, When::WheelOnly),
    act("radio_wheel", "Radio", Group::Driving, Out::Left, When::WheelOnly),
    act("headlights", "Headlights", Group::Driving, Out::X, When::WheelOnly),
    act("menu", "Pause menu", Group::Menus, Out::Start, When::Always),
    act("pause", "Pause", Group::Menus, Out::Start, When::Always),
    act("view", "Camera view / map", Group::Menus, Out::View, When::AtTheWheelToo),
    act("confirm", "Confirm", Group::Menus, Out::A, When::Always),
    act("cancel", "Back", Group::Menus, Out::B, When::Always),
    act("dpad_up", "Phone / up", Group::Menus, Out::Up, When::Always),
    act("dpad_down", "Down", Group::Menus, Out::Down, When::Always),
    act("dpad_left", "Left", Group::Menus, Out::Left, When::Always),
    act("dpad_right", "Right", Group::Menus, Out::Right, When::Always),
    other("melee", "Melee (more keys)", Out::X),
    other("map", "Map", Out::View),
    other("right_stick_mouse", "Mouse to right stick", Out::StickMouse),
    other("right_stick_up", "Right stick up", Out::StickUp),
    other("right_stick_down", "Right stick down", Out::StickDown),
    other("right_stick_left", "Right stick left", Out::StickLeft),
    other("right_stick_right", "Right stick right", Out::StickRight),
    other("left_stick_drag", "Puzzle drag: left stick", Out::DragLeft),
    other("right_stick_drag", "Puzzle drag: right stick", Out::DragRight),
    other("soft_trigger", "Soft trigger (hold)", Out::SoftTrigger),
];

/// Keys larp or the launcher keep for themselves (larp's 1 to 4 are the
/// D-pad, the hotkeys the Controls page lists), and what they do.
const KEPT_KEYS: &[(u8, &str, Option<Out>)] = &[
    (b'1', "D-pad up (1)", Some(Out::Up)),
    (b'2', "D-pad down (2)", Some(Out::Down)),
    (b'3', "D-pad left (3)", Some(Out::Left)),
    (b'4', "D-pad right (4)", Some(Out::Right)),
    (0x71, "the overlay (F2)", None),
    (0x74, "on-foot keys at the wheel (F5)", None),
    (0x75, "freeing the mouse cursor (F6)", None),
    (0x76, "the first-person camera (F7)", None),
    (0x77, "vehicle camera centring (F8)", None),
    (0x78, "GG Mod (F9)", None),
    (0x79, "the settings menu (F10)", None),
    (0x7A, "GG Engine (F11)", None),
    (0xDB, "mouse sensitivity ([)", None),
    (0xDD, "mouse sensitivity (])", None),
];

/// The keys larp or the launcher keep for themselves, and what each does
/// (the mod keys check names them as a clash).
pub fn kept_keys() -> impl Iterator<Item = (u8, &'static str)> {
    KEPT_KEYS.iter().map(|(k, label, _)| (*k, *label))
}

/// Whether two bindings on one key get in each other's way.
fn clash(a: &Action, b: &Action) -> bool {
    if a.out == b.out {
        return false;
    }
    match (a.when, b.when) {
        (When::WheelOnly, When::WheelOnly) => true,
        // A wheel key takes the key over at the wheel: it clashes only with
        // what is needed there.
        (When::WheelOnly, w) | (w, When::WheelOnly) => w == When::AtTheWheelToo,
        _ => true,
    }
}

/// For each listed action, what else its keys do that gets in its way
/// (none: nothing), by its name.
pub fn conflicts(keys: &Keys) -> BTreeMap<&'static str, Vec<&'static str>> {
    let mut out: BTreeMap<&'static str, Vec<&'static str>> = BTreeMap::new();
    for a in ACTIONS.iter().filter(|a| a.group.is_some()) {
        let mine = &keys[a.name];
        let mut with: Vec<&'static str> = Vec::new();
        for b in ACTIONS {
            if b.name == a.name || !clash(a, b) {
                continue;
            }
            if keys[b.name].iter().any(|k| *k != MAP_BUILT_IN && mine.contains(k)) && !with.contains(&b.label) {
                with.push(b.label);
            }
        }
        for (k, label, out_of) in KEPT_KEYS {
            if mine.contains(k) && *out_of != Some(a.out) && !with.contains(label) {
                with.push(label);
            }
        }
        if !with.is_empty() {
            out.insert(a.name, with);
        }
    }
    out
}

/// The keys an action's row shows.
pub fn shown(keys: &Keys, name: &str) -> Vec<u8> {
    keys.get(name).map(|k| k.iter().copied().filter(|&k| k != MAP_BUILT_IN).collect()).unwrap_or_default()
}

/// The key `name` goes back to with Backspace: the layout's own (Classic
/// PC's, else the built-in key).
pub fn default_of(layout: Layout, name: &str) -> Vec<u8> {
    let base = if layout == Layout::Classic { classic() } else { modern() };
    base.get(name).cloned().unwrap_or_default()
}

// ---------------------------------------------------------- changes ---

/// The actions a view of the keyboard shows: a group's own, and at the
/// wheel the ones on foot that act there too.
pub fn on_view(group: Group) -> impl Iterator<Item = &'static Action> {
    ACTIONS.iter().filter(move |a| a.group == Some(group) || (group == Group::Driving && a.when == When::AtTheWheelToo && a.group == Some(Group::OnFoot)))
}

/// A listed action by its name.
pub fn action(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.name == name && a.group.is_some())
}

/// An action in the word or two a key cap has room for, as `group` uses it.
pub fn short(name: &str, group: Group) -> &'static str {
    let wheel = group == Group::Driving;
    match name {
        "move_up" => if wheel { "Gas" } else { "Forward" },
        "move_down" => if wheel { "Brake" } else { "Back" },
        "move_left" => "Left",
        "move_right" => "Right",
        "crouch" => "Sprint",
        "sprint" => "Jump",
        "reload" => "Crouch",
        "jump" => "Melee",
        "walk" => "Walk",
        "aim_key" => "Aim",
        "shoot_key" => "Shoot",
        "weapon_wheel" => "Weapons",
        "cover" => "Cover",
        "enter_vehicle" => if wheel { "Get out" } else { "Get in" },
        "interact" => "Use",
        "look_behind" => "Behind",
        "focus" => "Focus",
        "handbrake" => "Handbrake",
        "horn" => "Horn",
        "radio_wheel" => "Radio",
        "headlights" => "Lights",
        "menu" | "pause" => "Pause",
        "view" => "Camera",
        "confirm" => "OK",
        "cancel" => "Back",
        "dpad_up" => "Phone",
        "dpad_down" => "Down",
        "dpad_left" => "Left",
        "dpad_right" => "Right",
        _ => "",
    }
}

/// What a pad's button does on foot under the game's Default scheme, by its
/// XInput number; `LT` and `RT` are 1 and 2 past them ([`PAD_LT`]).
pub fn pad_does(button: u32) -> Option<&'static str> {
    use crate::pad;
    let out = match button {
        PAD_LT => Out::Lt,
        PAD_RT => Out::Rt,
        b => match u16::try_from(b).ok()? {
            pad::A => Out::A,
            pad::B => Out::B,
            pad::X => Out::X,
            pad::Y => Out::Y,
            pad::LB => Out::Lb,
            pad::RB => Out::Rb,
            pad::LS => Out::Ls,
            pad::RS => Out::Rs,
            pad::MENU => Out::Start,
            pad::VIEW => Out::View,
            pad::UP => Out::Up,
            pad::RIGHT => Out::Right,
            _ => return None,
        },
    };
    let find = |g: Group| ACTIONS.iter().find(|a| a.group == Some(g) && a.out == out);
    find(Group::OnFoot).or_else(|| find(Group::Menus)).map(|a| a.label.trim_end_matches(" (key)"))
}

pub const PAD_LT: u32 = 0x1_0000;
pub const PAD_RT: u32 = 0x2_0000;

/// What a key is kept for, if larp or the launcher keeps it from `name`.
pub fn kept_from(name: &str, vk: u8) -> Option<&'static str> {
    match vk {
        0x01 => return Some("Shoot (left mouse button)"),
        0x02 => return Some("Aim (right mouse button)"),
        _ => {}
    }
    let out = action(name).map(|a| a.out);
    KEPT_KEYS.iter().find(|(k, _, o)| *k == vk && (o.is_none() || *o != out)).map(|(_, label, _)| *label)
}

/// A change of key made: the keys after it, the actions that took its old
/// key in exchange, and those left with none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub keys: Keys,
    pub swapped: Vec<&'static str>,
    pub bare: Vec<&'static str>,
}

/// `name` put on the key `to`: in place of its key `from` when it has
/// several, else as its only one. What was on `to` and would get in its way
/// takes the key given up, so no two clash; one that cannot is left
/// without. A key kept for something else is refused, with what for.
pub fn bind(keys: &Keys, name: &'static str, from: Option<u8>, to: u8) -> Result<Bound, String> {
    let me = action(name).ok_or("That action has no key of its own.")?;
    if let Some(what) = kept_from(name, to) {
        return Err(format!("{} is kept for {what}.", cap(to)));
    }
    let mut new = keys.clone();
    let old = shown(keys, name);
    let given = from.filter(|k| old.contains(k)).or(old.first().copied());
    let mut mine: Vec<u8> = match from.filter(|k| old.contains(k)) {
        Some(from) => old.iter().map(|k| if *k == from { to } else { *k }).collect(),
        None => vec![to],
    };
    let mut seen = Vec::new();
    mine.retain(|k| !seen.contains(k) && { seen.push(*k); true });
    new.insert(name, mine);
    let (mut swapped, mut bare) = (Vec::new(), Vec::new());
    for other in ACTIONS {
        if other.name == name || !clash(me, other) || !shown(&new, other.name).contains(&to) {
            continue;
        }
        let mut left = shown(&new, other.name);
        left.retain(|k| *k != to);
        new.insert(other.name, left.clone());
        // The key given up, when it is free for this one.
        if let Some(g) = given.filter(|g| *g != to && !left.contains(g) && kept_from(other.name, *g).is_none())
            && (left.is_empty() || binding(other.name).is_some_and(|b| !b.single))
        {
            let mut tried = new.clone();
            let mut with = left.clone();
            with.insert(0, g);
            tried.insert(other.name, with);
            let clashes = ACTIONS.iter().any(|b| b.name != other.name && clash(other, b) && shown(&tried, b.name).contains(&g));
            if !clashes {
                new = tried;
                swapped.push(other.label);
                continue;
            }
        }
        if left.is_empty() {
            bare.push(other.label);
        }
    }
    Ok(Bound { keys: new, swapped, bare })
}

/// `name` with every key of its own in Classic PC again; what else is on
/// one of them and would get in the way gives it up.
pub fn put_back(keys: &Keys, name: &'static str) -> Result<Bound, String> {
    let me = action(name).ok_or("That action has no key of its own.")?;
    let own = default_of(Layout::Classic, name);
    let mut new = keys.clone();
    new.insert(name, own.clone());
    let mut bare = Vec::new();
    for other in ACTIONS {
        let theirs = shown(&new, other.name);
        if other.name == name || !clash(me, other) || !theirs.iter().any(|k| own.contains(k)) {
            continue;
        }
        let left: Vec<u8> = theirs.into_iter().filter(|k| !own.contains(k)).collect();
        if left.is_empty() {
            bare.push(other.label);
        }
        new.insert(other.name, left);
    }
    Ok(Bound { keys: new, swapped: Vec::new(), bare })
}

// ------------------------------------------------------------- disk ---

/// The backup kept beside `controls.ini` before a save.
pub fn backup_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().map(std::ffi::OsString::from).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// Reads `controls.ini` (none: no file); an error other than a missing file
/// is said.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("controls.ini could not be read ({e})")),
    }
}

/// What a save did, for its Undo: the file as it was (none: there was no
/// file) and as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    before: Option<Vec<u8>>,
    written: String,
}

/// Puts `controls.ini` back as it was before `saved`, byte for byte, while
/// the file is still what that save wrote.
pub fn undo(path: &Path, saved: &Saved) -> Result<(), String> {
    if read(path)?.as_deref() != Some(saved.written.as_bytes()) {
        return Err("controls.ini changed since: nothing was taken back.".to_owned());
    }
    match &saved.before {
        Some(bytes) => crate::config::write_replacing(path, bytes),
        None => std::fs::remove_file(path),
    }
    .map_err(|e| format!("controls.ini could not be put back ({e})."))
}

/// Saves `want` into the `controls.ini` at `path` as it is on the disk now:
/// a copy of it first as `controls.ini.bak`, then the new file written
/// whole beside it and renamed over it. None when nothing changes. With no
/// `backup`, the one kept already stays (the second and later changes of a
/// sitting: it holds the file from before the first).
pub fn save(path: &Path, want: &Keys, backup: bool) -> Result<Option<Saved>, String> {
    let before = read(path)?;
    let text = before.as_deref().map(decode).unwrap_or_default();
    let written = match write(&text, want) {
        Ok(Some(t)) => t,
        Ok(None) => return Ok(None),
        Err(WriteError::ReadsBack(which)) => {
            return Err(format!("Nothing was saved: the file would not read back as set ({which})."));
        }
    };
    if let Some(bytes) = before.as_ref().filter(|_| backup) {
        crate::config::write_replacing(&backup_path(path), bytes)
            .map_err(|e| format!("Nothing was saved: the backup controls.ini.bak could not be written ({e})."))?;
    }
    crate::config::write_replacing(path, written.as_bytes())
        .map_err(|e| format!("controls.ini could not be written ({e}). It is as it was."))?;
    Ok(Some(Saved { before, written }))
}

// ----------------------------------------------------------- sticks ---

/// The sticks' settings larp reads from the file (its `gameinput::sticks`):
/// each stick's dead zone, a percent of its travel, and its curve.
pub const STICK_KEYS: [&str; 4] = ["left_stick_dead_zone", "right_stick_dead_zone", "left_stick_curve", "right_stick_curve"];

/// The sticks' settings by [`STICK_KEYS`], each as the file writes it ("" when it is not set).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sticks(pub [String; 4]);

impl Sticks {
    /// Whether every setting leaves the pad as it is (unset, a dead zone of
    /// 0, a curve of 1).
    pub fn straight(&self) -> bool {
        self.0.iter().enumerate().all(|(i, v)| stick_straight(i, v))
    }
}

/// Whether `value` of the setting at `index` leaves the stick as it is.
fn stick_straight(index: usize, value: &str) -> bool {
    let v = value.trim().trim_end_matches('%').trim();
    v.is_empty() || v.parse::<f32>().is_ok_and(|n| n == if index < 2 { 0.0 } else { 1.0 })
}

/// The sticks' settings in `text`, as the launcher offers them: a dead
/// zone without its "%", and a setting that leaves its stick as it is "".
pub fn sticks(text: &str) -> Sticks {
    let e = entries(text);
    let mut i = 0;
    Sticks(STICK_KEYS.map(|k| {
        let v = e.get(k).map(|v| v.trim().trim_end_matches('%').trim().to_owned()).unwrap_or_default();
        i += 1;
        if stick_straight(i - 1, &v) { String::new() } else { v }
    }))
}

/// `text` with the sticks as `want` has them: a setting that leaves its
/// stick as it is goes from the file; every other line stays.
pub fn write_sticks(text: &str, want: &Sticks) -> String {
    let mut out = text.to_owned();
    for (i, key) in STICK_KEYS.iter().enumerate() {
        out = if stick_straight(i, &want.0[i]) { remove(&out, &[key]) } else { upsert(&out, key, &[], want.0[i].trim()) };
    }
    out
}

/// Saves the sticks into the `controls.ini` at `path` as it is on the disk
/// now, as [`save`] saves keys: a backup first, then the whole file.
pub fn save_sticks(path: &Path, want: &Sticks, backup: bool) -> Result<Option<Saved>, String> {
    let before = read(path)?;
    let text = before.as_deref().map(decode).unwrap_or_default();
    let written = write_sticks(&text, want);
    if written == text {
        return Ok(None);
    }
    let back = sticks(&written);
    for (i, v) in want.0.iter().enumerate() {
        let same = if stick_straight(i, v) { stick_straight(i, &back.0[i]) } else { back.0[i] == v.trim() };
        if !same {
            return Err(format!("Nothing was saved: the file would not read back as set ({}).", STICK_KEYS[i]));
        }
    }
    if let Some(bytes) = before.as_ref().filter(|_| backup) {
        crate::config::write_replacing(&backup_path(path), bytes)
            .map_err(|e| format!("Nothing was saved: the backup controls.ini.bak could not be written ({e})."))?;
    }
    crate::config::write_replacing(path, written.as_bytes())
        .map_err(|e| format!("controls.ini could not be written ({e}). It is as it was."))?;
    Ok(Some(Saved { before, written }))
}

#[cfg(test)]
mod stick_tests {
    use super::*;

    const GAME: &str = include_str!("../../../crates/larp-hle/src/modules/gameinput/sticks.rs");

    fn set(values: [&str; 4]) -> Sticks {
        Sticks(values.map(str::to_owned))
    }

    #[test]
    fn the_game_reads_the_names_the_launcher_writes() {
        assert!(GAME.contains("\"{side}_stick_dead_zone\"") && GAME.contains("\"{side}_stick_curve\""));
        assert!(GAME.contains("from_entries(entries, \"left\")") && GAME.contains("from_entries(entries, \"right\")"));
        for key in STICK_KEYS {
            let side = key.split('_').next().unwrap();
            assert!(side == "left" || side == "right", "{key}");
        }
    }

    #[test]
    fn sticks_are_read_and_written_in_place_and_straight_ones_taken_out() {
        let text = "# mine\r\nprofile = custom\r\njump = space\r\nLeft_Stick_Dead_Zone = 12 %\r\nright_stick_curve = 1.0\r\n";
        let now = sticks(text);
        assert_eq!(now, set(["12", "", "", ""]), "the % dropped, a curve of 1 read as unset");
        assert!(!now.straight());
        let want = set(["10", "5", "", "1.5"]);
        let out = write_sticks(text, &want);
        assert_eq!(
            out,
            "# mine\r\nprofile = custom\r\njump = space\r\nleft_stick_dead_zone = 10\r\nright_stick_curve = 1.5\r\nright_stick_dead_zone = 5\r\n"
        );
        assert_eq!(sticks(&out), want);
        // A dead zone of 0 and a curve of 1 are the pad as it is: no line.
        let straight = set(["0", "0%", "1", ""]);
        assert!(straight.straight());
        assert_eq!(write_sticks(&out, &straight), "# mine\r\nprofile = custom\r\njump = space\r\n");
    }

    #[test]
    fn a_save_keeps_a_backup_and_undoes_and_no_change_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("keybind-sticks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("controls.ini");
        // No file and nothing set: no file made.
        assert_eq!(save_sticks(&path, &Sticks::default(), true), Ok(None));
        assert!(!path.exists());
        std::fs::write(&path, "jump = space\n").unwrap();
        let want = set(["15", "", "", "2"]);
        let saved = save_sticks(&path, &want, true).unwrap().expect("written");
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), "jump = space\n");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(sticks(&text), want);
        assert!(text.starts_with("jump = space\n"), "{text}");
        assert_eq!(save_sticks(&path, &want, true), Ok(None));
        undo(&path, &saved).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "jump = space\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = include_str!("../../../crates/larp-hle/src/modules/gameinput/mouse.rs");

    /// The body of `fn name` (up to the next top-level `}`) in the game.
    fn game_fn(name: &str) -> &'static str {
        let at = GAME.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("fn {name}"));
        let rest = &GAME[at..];
        &rest[..rest.find("\n}\n").expect("end of fn")]
    }

    fn game_const(name: &str) -> &'static str {
        let at = GAME.find(&format!("const {name}:")).unwrap_or_else(|| panic!("const {name}"));
        let rest = &GAME[at..];
        &rest[..rest.find("];").expect("end of const")]
    }

    /// `"text"` pieces of a line, in order.
    fn quoted(line: &str) -> Vec<String> {
        line.split('"').skip(1).step_by(2).map(|s| s.replace("\\\\", "\\")).collect()
    }

    fn keys_of(text: &str) -> Keys {
        current(Some(text)).1
    }

    fn with(mut keys: Keys, name: &'static str, vks: &[u8]) -> Keys {
        keys.insert(name, vks.to_vec());
        keys
    }

    #[test]
    fn a_key_moved_onto_a_taken_one_swaps_and_never_clashes() {
        let keys = classic();
        // Melee (B) onto Cover's Q: Cover takes B, and keeps its other key.
        let done = bind(&keys, "jump", None, b'Q').unwrap();
        assert_eq!(shown(&done.keys, "jump"), [b'Q']);
        assert!(shown(&done.keys, "cover").contains(&b'B') && !shown(&done.keys, "cover").contains(&b'Q'));
        assert_eq!((done.swapped, done.bare), (vec!["Cover"], vec![]));
        assert!(conflicts(&done.keys).is_empty(), "{:?}", conflicts(&done.keys));
        // A free key: nothing else moves.
        let done = bind(&keys, "jump", None, b'N').unwrap();
        assert!(done.swapped.is_empty() && done.bare.is_empty());
        // One of two keys moved: the other stays.
        let done = bind(&keys, "enter_vehicle", Some(b'E'), b'N').unwrap();
        assert_eq!(shown(&done.keys, "enter_vehicle"), [b'F', b'N']);
        // Onto the key it has: the same keys.
        assert_eq!(bind(&keys, "jump", Some(b'B'), b'B').unwrap().keys, keys);
    }

    #[test]
    fn keys_kept_for_something_else_are_refused_with_what_for() {
        let keys = classic();
        for (vk, what) in [(0x01, "Shoot"), (0x02, "Aim"), (0x79, "settings menu"), (b'1', "D-pad")] {
            let why = bind(&keys, "jump", None, vk).unwrap_err();
            assert!(why.contains(what), "{why}");
        }
        // The phone is the D-pad's up, so 1 is its own.
        assert!(bind(&keys, "dpad_up", None, b'1').is_ok());
    }

    /// Every action onto every key, from each layout: it lands there, or is
    /// refused; nothing clashes that did not before; and the file written
    /// reads back as shown.
    #[test]
    fn any_action_on_any_key_leaves_no_clash_and_reads_back() {
        for (start, text) in [(classic(), String::new()), (modern(), "profile = modern\n".to_owned())] {
            let was = conflicts(&start);
            for a in ACTIONS.iter().filter(|a| a.group.is_some()) {
                for &(_, vk) in VK_NAMES.iter().chain([(&["A"][..], b'A'), (&["G"][..], b'G'), (&["7"][..], b'7')].iter()) {
                    let Ok(done) = bind(&start, a.name, None, vk) else { continue };
                    assert_eq!(shown(&done.keys, a.name), [vk], "{} on {}", a.name, vk_name(vk));
                    let now = conflicts(&done.keys);
                    assert!(now.keys().all(|k| was.contains_key(k)), "{} on {}: {now:?}", a.name, vk_name(vk));
                    if let Some(out) = write(&text, &done.keys).unwrap() {
                        assert_eq!(current(Some(&out)).1, done.keys, "{} on {}", a.name, vk_name(vk));
                    }
                }
            }
        }
    }

    #[test]
    fn a_pads_buttons_say_what_they_do() {
        use crate::pad;
        for (b, does) in [(pad::A, "Jump"), (pad::B, "Crouch"), (pad::X, "Melee"), (pad::Y, "Enter / exit vehicle"), (pad::MENU, "Pause menu"), (pad::UP, "Phone / up")] {
            assert_eq!(pad_does(u32::from(b)), Some(does));
        }
        assert_eq!((pad_does(PAD_LT), pad_does(PAD_RT)), (Some("Aim"), Some("Shoot")));
        assert_eq!(pad_does(0), None);
    }

    #[test]
    fn every_action_has_a_word_a_key_has_room_for() {
        for g in [Group::OnFoot, Group::Driving, Group::Menus] {
            for a in on_view(g) {
                let w = short(a.name, g);
                assert!(!w.is_empty() && w.len() <= 9, "{}: {w:?}", a.name);
            }
        }
    }

    #[test]
    fn a_sittings_later_saves_keep_the_first_backup() {
        let dir = temp("kept-backup");
        let path = dir.join("controls.ini");
        std::fs::write(&path, "; mine\nsensitivity = 3\n").unwrap();
        let first = bind(&classic(), "jump", None, b'N').unwrap().keys;
        assert!(save(&path, &first, true).unwrap().is_some());
        let second = bind(&first, "horn", None, b'K').unwrap().keys;
        assert!(save(&path, &second, false).unwrap().is_some());
        assert_eq!(std::fs::read(backup_path(&path)).unwrap(), b"; mine\nsensitivity = 3\n");
        let text = decode(&std::fs::read(&path).unwrap());
        assert!(text.contains("; mine") && text.contains("sensitivity = 3"));
        assert_eq!(current(Some(&text)).1, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_names_are_the_games_both_ways() {
        // Every arm of parse_vk, read off the game's source.
        let mut game: Vec<(String, u8)> = Vec::new();
        for line in game_fn("parse_vk").lines().filter(|l| l.contains("=> Some(0x")) {
            let hex = &line[line.find("Some(0x").unwrap() + 7..];
            let v = u8::from_str_radix(&hex[..2], 16).unwrap();
            for name in quoted(line.split("=>").next().unwrap()) {
                game.push((name, v));
            }
        }
        assert!(game.len() > 100, "{}", game.len());
        for (name, v) in &game {
            assert_eq!(vk(name), Some(*v), "{name}");
        }
        let ours: usize = VK_NAMES.iter().map(|(n, _)| n.len()).sum();
        assert_eq!(ours, game.len(), "the same names, no more");
        // And every name vk_name writes, read off its arms.
        let mut written = 0;
        for line in game_fn("vk_name").lines().filter(|l| l.contains("=> \"")) {
            let v = u8::from_str_radix(&line.trim()[2..4], 16).unwrap();
            assert_eq!(vk_name(v), quoted(line)[0], "{line}");
            written += 1;
        }
        assert!(written > 40);
        assert_eq!(vk("q"), Some(b'Q'));
        assert_eq!(vk("0x41"), Some(0x41));
        assert_eq!(vk("Nope"), None);
    }

    #[test]
    fn every_name_written_is_one_the_game_reads() {
        for v in 0..=255u8 {
            assert_eq!(vk(&vk_name(v)), Some(v), "{v:#x} written as {}", vk_name(v));
        }
        // Not ones the file's own marks would cut: `;` and `#` start a
        // comment, `,` parts keys, `=` parts the line.
        for v in 0..=255u8 {
            let n = vk_name(v);
            assert!(!n.contains([';', '#', ',', '=']), "{n}");
        }
    }

    #[test]
    fn the_bindings_are_the_games() {
        let controls = game_const("CONTROLS");
        let build = game_fn("build_bindings");
        // A row's names are its `aliases` around its `key`, the key first
        // for these (`ControlMeta::binding_names`); a name not in the list
        // is read alone.
        let key_first = "matches!(self.key, \"menu\" | \"view\") || self.key.starts_with(\"flight_\")";
        assert!(game_fn("binding_names").contains(key_first), "binding_names");
        for b in BINDINGS {
            let names: Vec<String> = match controls.find(&format!("key: \"{}\",", b.name)) {
                Some(at) => {
                    let aliases = controls[at..].lines().find(|l| l.trim_start().starts_with("aliases: &[")).map(quoted).unwrap();
                    let first = matches!(b.name, "menu" | "view") || b.name.starts_with("flight_");
                    let key = || std::iter::once(b.name.to_owned());
                    if first { key().chain(aliases).collect() } else { aliases.into_iter().chain(key()).collect() }
                }
                None => vec![b.name.to_owned()],
            };
            assert_eq!(names, b.lookup, "{}: looked up by", b.name);
            // `walk` is read alone (`walk_keys`).
            let read = if b.name == "walk" { game_fn("walk_keys").contains(".get(\"walk\")") } else { [",", ")"].iter().any(|end| build.contains(&format!("(\"{}\"{end}", b.name))) };
            assert!(read, "{}: read by build_bindings", b.name);
            match controls.find(&format!("key: \"{}\",", b.name)) {
                // F10 shows `map` unbound; its built-in M opens the pause
                // menu (checked below with the other built-in keys).
                Some(_) if b.name == "map" => {}
                Some(at) => {
                    let rest = &controls[at..];
                    let d = rest.find("default_text: \"").unwrap() + 15;
                    assert_eq!(&rest[d..d + rest[d..].find('"').unwrap()], b.builtin, "{}", b.name);
                }
                None => {
                    assert!(game_const("INI_ONLY_BINDINGS").contains(&format!("\"{}\"", b.name)), "{}", b.name)
                }
            }
        }
        // Every row of the game's list is here.
        for line in controls.lines().filter(|l| l.trim().starts_with("key: \"")) {
            let name = &quoted(line)[0];
            assert!(binding(name).is_some(), "{name}");
        }
        // The single-key ones are `single_key` in the game.
        for b in BINDINGS.iter().filter(|b| b.single) {
            assert!(build.contains(&format!("single_key(\"{}\", ", b.name)), "{}", b.name);
        }
        // The INI-only defaults, as build_bindings pushes them.
        for (call, name, key) in [
            ("push_bind(\"pause\", b'P'", "pause", "P"),
            ("push_bind(\"confirm\", 0x0D", "confirm", "Enter"),
            ("push_bind(\"cancel\", 0x08", "cancel", "Backspace"),
            ("push_bind(\"map\", b'M'", "map", "M"),
        ] {
            assert!(build.contains(call), "{call}");
            assert_eq!(binding(name).unwrap().builtin, key);
        }
    }

    #[test]
    fn the_presets_are_the_games() {
        let read = |name: &str| -> Vec<(String, String)> {
            game_const(name)
                .lines()
                .filter(|l| l.trim().starts_with("(\""))
                .map(|l| {
                    let q = quoted(l);
                    (q[0].clone(), q[1].clone())
                })
                .collect()
        };
        let ours = |t: &[(&str, &str)]| t.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect::<Vec<_>>();
        assert_eq!(read("CLASSIC_PRESET"), ours(CLASSIC_PRESET));
        assert_eq!(read("PREVIOUS_CLASSIC_FLIGHT"), ours(PREVIOUS_CLASSIC_FLIGHT));
        let additions: Vec<String> = game_const("PRESET_ADDITIONS").lines().filter_map(|l| quoted(l).first().cloned()).collect();
        assert_eq!(additions, PRESET_ADDITIONS.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    }

    #[test]
    fn the_layout_is_read_as_the_game_reads_it() {
        let l = |t: &str| current(Some(t)).0;
        assert_eq!(current(None).0, Layout::Classic);
        assert_eq!(l("sensitivity = 2\n"), Layout::Classic);
        assert_eq!(l("profile = classic\n"), Layout::Classic);
        assert_eq!(l("profile = classic\nsprint = J\n"), Layout::Custom);
        assert_eq!(l("profile = modern\n"), Layout::Modern);
        assert_eq!(l("sprint = Shift\nreload = R\n"), Layout::Modern);
        // An older Classic PC file (its flight keys before the update).
        let mut old = String::from("profile = classic\n");
        for (k, v) in CLASSIC_PRESET {
            let v = PREVIOUS_CLASSIC_FLIGHT.iter().find(|(n, _)| n == k).map_or(*v, |(_, v)| v);
            old.push_str(&format!("{k} = {v}\n"));
        }
        assert_eq!(l(&old), Layout::Classic);
        assert_eq!(keys_of(&old), classic());
        // Custom falls back to the built-in key, not Classic PC's.
        let k = keys_of("profile = custom\nsprint = J\n");
        assert_eq!(k["sprint"], vec![b'J']);
        assert_eq!(k["reload"], vec![b'R']);
        // `a` is looked up before `sprint`, and a value with no key it
        // knows passes to the next name.
        assert_eq!(keys_of("profile = custom\nsprint = J\na = K\n")["sprint"], vec![b'K']);
        assert_eq!(keys_of("profile = custom\na = ???\nsprint = J\n")["sprint"], vec![b'J']);
        // A single-key binding takes the first.
        assert_eq!(keys_of("profile = custom\naim_key = Q, E\n")["aim_key"], vec![b'Q']);
    }

    #[test]
    fn a_change_from_classic_pc_writes_all_of_classic_pc_as_custom() {
        let text = "; my notes\n[controls]\nsensitivity = 1.5\n";
        let want = with(classic(), "sprint", b"J");
        let out = write(text, &want).unwrap().unwrap();
        assert!(out.starts_with("; my notes\n[controls]\nsensitivity = 1.5\n"), "{out}");
        assert!(out.contains("profile = custom"));
        assert!(out.contains("sprint = J\n"));
        // Read back as the game reads it: exactly what was set.
        assert_eq!(current(Some(&out)), (Layout::Custom, want.clone()));
        // From no file at all, the same.
        let out = write("", &want).unwrap().unwrap();
        assert_eq!(current(Some(&out)), (Layout::Custom, want));
    }

    #[test]
    fn back_to_classic_pc_is_classic_pc_again() {
        let custom = "sensitivity = 2\r\nprofile = custom\r\nsprint = J\r\nunknown_thing = 7\r\n";
        let out = write(custom, &classic()).unwrap().unwrap();
        assert_eq!(current(Some(&out)), (Layout::Classic, classic()));
        assert!(out.contains("profile = classic\r\n"));
        assert!(out.contains("sensitivity = 2\r\n") && out.contains("unknown_thing = 7\r\n"), "{out}");
        assert!(!out.contains("sprint = J"));
        // Nothing to change: nothing written.
        assert_eq!(write(&out, &classic()), Ok(None));
        assert_eq!(write("", &classic()), Ok(None));
    }

    #[test]
    fn a_custom_file_keeps_its_own_lines_and_drops_old_aliases() {
        let text = "\u{FEFF}# mine\nprofile = custom\na = J   ; jump\nsensitivity = 1.2\nmove_up = W\n";
        let before = keys_of(text);
        let want = with(before, "sprint", &[0x05]);
        let out = write(text, &want).unwrap().unwrap();
        assert!(out.starts_with('\u{FEFF}'));
        assert!(out.contains("# mine\n") && out.contains("sensitivity = 1.2\n") && out.contains("move_up = W\n"), "{out}");
        assert!(out.contains("sprint = Mouse4\n") && !out.contains("a = J"), "{out}");
        assert_eq!(keys_of(&out), want);
        // Unbinding writes none, and reads back as none.
        let want = with(want, "jump", &[]);
        let out = write(&out, &want).unwrap().unwrap();
        assert!(out.contains("jump = none\n"));
        assert_eq!(keys_of(&out), want);
    }

    #[test]
    fn a_change_from_modern_pc_names_only_what_differs() {
        let text = "profile = modern\nsensitivity = 3\n";
        let want = with(modern(), "enter_vehicle", b"G");
        let out = write(text, &want).unwrap().unwrap();
        assert_eq!(out, "profile = custom\nsensitivity = 3\nenter_vehicle = G\npad_layout = classic\n");
        assert_eq!(keys_of(&out), want);
    }

    #[test]
    fn every_listed_action_round_trips_with_every_key() {
        // Each row bound to each key the editor can capture, from Classic
        // PC: the game reads back exactly that.
        let mut vks: Vec<u8> = (b'A'..=b'Z').chain(b'0'..=b'9').collect();
        vks.extend([0x10, 0x11, 0x12, 0x20, 0x09, 0x0D, 0x04, 0x05, 0x06, 0x26, 0x7B, 0xBA, 0xDE]);
        for a in ACTIONS.iter().filter(|a| a.group.is_some()) {
            for &k in &vks {
                let want = with(classic(), a.name, &[k]);
                let out = write("", &want).unwrap().unwrap_or_default();
                assert_eq!(keys_of(&out), want, "{} = {}", a.name, vk_name(k));
            }
        }
    }

    #[test]
    fn the_presets_have_no_clashes() {
        assert!(conflicts(&classic()).is_empty(), "{:?}", conflicts(&classic()));
        assert!(conflicts(&modern()).is_empty(), "{:?}", conflicts(&modern()));
    }

    #[test]
    fn a_key_doing_two_things_is_named_on_both_rows() {
        let keys = with(classic(), "reload", &[0x20]); // Crouch on Space, as Jump.
        let c = conflicts(&keys);
        assert_eq!(c["reload"], vec!["Jump"]);
        assert_eq!(c["sprint"], vec!["Crouch"]);
        // A wheel key takes its key over only at the wheel: G walks on foot
        // and sounds the horn at the wheel (Classic PC), but W as the horn
        // leaves no gas.
        let keys = with(classic(), "horn", b"W");
        let c = conflicts(&keys);
        assert_eq!(c["horn"], vec!["Move forward / gas"]);
        assert_eq!(c["move_up"], vec!["Horn"]);
        assert!(!c.contains_key("walk"));
        // Keys that send the same are no clash (Enter confirms, as A does).
        assert!(!conflicts(&with(classic(), "sprint", &[0x0D])).contains_key("sprint"));
        // The hotkeys and larp's 1 to 4.
        assert_eq!(conflicts(&with(classic(), "sprint", &[0x79]))["sprint"], vec!["the settings menu (F10)"]);
        assert_eq!(conflicts(&with(classic(), "sprint", b"2"))["sprint"], vec!["D-pad down (2)"]);
        assert!(!conflicts(&with(classic(), "dpad_down", b"2")).contains_key("dpad_down"));
        // A hidden binding still counts (J is the right stick in Modern PC).
        assert_eq!(conflicts(&with(modern(), "sprint", b"J"))["sprint"], vec!["Right stick left"]);
    }

    #[test]
    fn backspace_goes_back_to_the_layouts_key() {
        assert_eq!(default_of(Layout::Classic, "sprint"), vec![0x20]);
        assert_eq!(default_of(Layout::Custom, "sprint"), vec![0x10]);
        assert_eq!(default_of(Layout::Classic, "enter_vehicle"), vec![b'F', b'E']);
        assert_eq!(shown(&modern(), "map"), vec![b'M']);
    }

    #[test]
    fn chips_name_keys_plainly() {
        assert_eq!(cap(0x20), "Space");
        assert_eq!(cap(0x04), "Middle mouse");
        assert_eq!(cap(0x05), "Mouse 4");
        assert_eq!(cap(0xBA), ";");
        assert_eq!(cap(0x6B), "Num +");
        assert_eq!(cap(b'Q'), "Q");
        assert_eq!(cap(0x14), "Caps Lock");
    }

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("larpcity-keybind-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_save_keeps_a_backup_of_the_file_from_before_it() {
        let dir = temp("save");
        let path = dir.join("controls.ini");
        let old = "; mine\nsensitivity = 1.4\n";
        std::fs::write(&path, old).unwrap();
        let want = with(classic(), "jump", b"V");
        let first = save(&path, &want, true).unwrap().expect("written");
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), old);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(keys_of(&text), want);
        assert!(!dir.join("controls.ini.new").exists());
        // Saving the same again changes nothing.
        assert_eq!(save(&path, &want, true), Ok(None));
        // A later change of the same sitting leaves the first backup.
        let again = save(&path, &with(classic(), "jump", b"N"), false).unwrap().expect("written");
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), old);
        // Undo steps back, byte for byte, unless the file changed since.
        undo(&path, &again).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        undo(&path, &first).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert!(undo(&path, &first).unwrap_err().contains("changed since"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Changing a key of a preset keeps the pad scheme it stood for, as larp
    /// itself does; Classic PC again needs no word of it.
    #[test]
    fn a_preset_changed_says_which_pad_scheme_it_was() {
        let moved = bind(&classic(), "jump", None, 0x20).unwrap().keys;
        let out = write("sensitivity = 2\n", &moved).unwrap().expect("written");
        assert!(out.contains("pad_layout = default\n") && out.contains("profile = custom\n"), "{out}");
        let modern_file = "profile = modern\n";
        let out2 = write(modern_file, &bind(&modern(), "jump", None, b'M').unwrap().keys).unwrap().expect("written");
        assert!(out2.contains("pad_layout = classic\n"), "{out2}");
        // One said already is left; a custom file without one is not guessed at.
        let own = "profile = custom\npad_layout = classic\njump = V\n";
        let (_, now) = current(Some(own));
        let out3 = write(own, &bind(&now, "jump", None, b'N').unwrap().keys).unwrap().expect("written");
        assert!(out3.contains("pad_layout = classic\n"), "{out3}");
        let bare = "profile = custom\njump = V\n";
        let (_, now) = current(Some(bare));
        assert!(!write(bare, &bind(&now, "jump", None, b'N').unwrap().keys).unwrap().expect("written").contains("pad_layout"));
        assert!(!write(&out, &classic()).unwrap().expect("written").contains("pad_layout"));
        // The words are larp's.
        let game = include_str!("../../../crates/larp-hle/src/modules/gameinput/mouse.rs");
        assert!(game.contains("Profile::Classic => Some(PadLayout::Default)") && game.contains("Profile::Modern => Some(PadLayout::Classic)"));
        assert!(game.contains("entries.get(\"pad_layout\")"));
    }

    /// In the Modern layout Undo has a map key to put back that no file can
    /// name (the built-in M): the file's own bytes come back instead.
    #[test]
    fn undo_works_in_the_modern_layout_too() {
        let dir = temp("modern-undo");
        let path = dir.join("controls.ini");
        std::fs::write(&path, "profile = modern\r\nsensitivity = 3\r\n").unwrap();
        let moved = bind(&modern(), "jump", None, b'M').unwrap().keys;
        let saved = save(&path, &moved, true).unwrap().expect("written");
        undo(&path, &saved).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"profile = modern\r\nsensitivity = 3\r\n");
        assert_eq!(current(Some(&decode(&std::fs::read(&path).unwrap()))).1, modern());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_action_put_back_has_every_key_of_its_own_again() {
        let own = default_of(Layout::Classic, "enter_vehicle");
        assert!(own.len() > 1, "{own:?}");
        let moved = bind(&classic(), "enter_vehicle", None, b'N').unwrap().keys;
        let back = put_back(&moved, "enter_vehicle").unwrap();
        assert_eq!(shown(&back.keys, "enter_vehicle"), own);
        assert!(conflicts(&back.keys).is_empty(), "{:?}", conflicts(&back.keys));
    }

    #[test]
    fn a_save_with_no_file_makes_one() {
        let dir = temp("new");
        let path = dir.join("controls.ini");
        let want = with(classic(), "horn", b"N");
        assert!(save(&path, &want, true).unwrap().is_some());
        assert!(!backup_path(&path).exists(), "nothing to back up");
        assert_eq!(keys_of(&std::fs::read_to_string(&path).unwrap()), want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_utf16_file_is_read_as_the_game_reads_it() {
        let text = "profile = custom\r\nsprint = J\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(keys_of(&decode(&bytes))["sprint"], vec![b'J']);
    }

    #[test]
    fn a_folder_that_refuses_the_write_leaves_the_file_as_it_was() {
        // The file's place is a folder: nothing can be written there.
        let dir = temp("refused");
        let path = dir.join("controls.ini");
        std::fs::create_dir_all(&path).unwrap();
        assert!(save(&path, &with(classic(), "jump", b"V"), true).is_err());
        assert!(path.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
