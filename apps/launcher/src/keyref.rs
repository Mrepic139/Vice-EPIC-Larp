//! The Controls page's "Playing" reference: what the keyboard and mouse do
//! on foot and at the wheel, worked out as larp's own input layer works it
//! out (`crates/larp-hle/src/modules/gameinput/mouse.rs`, which reads
//! `controls.ini` when the game starts):
//!
//! - the layout is the file's `profile`, checked against what the file binds
//!   (no file, or no bindings in it, is Classic PC, the default);
//! - Classic PC uses its preset, Modern PC the built-in keys, and Custom the
//!   file's own keys, with the built-in key for any it does not name;
//! - the names in `controls.ini` follow the pad's buttons (`sprint` is A),
//!   and under the game's Default pad scheme A jumps, LS sprints, B crouches,
//!   X is melee and Y enters a vehicle, so each line names its action.
//!
//! The tests hold the two key tables below to the game's own.

use std::collections::HashMap;

/// The key layouts F10 → Controls offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Classic,
    Modern,
    Custom,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Classic => "Classic PC",
            Layout::Modern => "Modern PC",
            Layout::Custom => "Custom",
        }
    }
}

/// The built-in (Modern PC) keys of the bindings shown: the name, its
/// aliases, and its key (`CONTROLS` and `build_bindings` in the game).
const BUILT_IN: &[(&str, &[&str], &str)] = &[
    ("move_up", &["moveup"], "W"),
    ("move_down", &["movedown"], "S"),
    ("move_left", &["moveleft"], "A"),
    ("move_right", &["moveright"], "D"),
    ("sprint", &["a"], "Shift"),
    ("jump", &["x"], "Space"),
    ("reload", &["b"], "R"),
    ("enter_vehicle", &["y"], "F"),
    ("weapon_wheel", &["lb"], "Tab"),
    ("crouch", &["ls"], "Ctrl"),
    ("aim_key", &["lt"], "Z"),
    ("shoot_key", &["rt"], "X"),
    ("handbrake", &[], "Space"),
    ("horn", &[], "none"),
    ("radio_wheel", &[], "none"),
    ("headlights", &[], "none"),
];

/// Classic PC's keys for the same bindings (`CLASSIC_PRESET` in the game).
const CLASSIC: &[(&str, &str)] = &[
    ("move_up", "W"),
    ("move_down", "S"),
    ("move_left", "A"),
    ("move_right", "D"),
    ("sprint", "SPACE"),
    ("jump", "B"),
    ("crouch", "SHIFT"),
    ("reload", "CTRL"),
    ("enter_vehicle", "F, E"),
    ("weapon_wheel", "TAB"),
    ("aim_key", "Z"),
    ("shoot_key", "X"),
    ("handbrake", "SPACE"),
    ("horn", "G"),
    ("radio_wheel", "Q"),
    ("headlights", "H"),
];

/// How the keys of a line go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sep {
    /// All of them, as a set (W A S D).
    Set,
    /// Any one of them.
    Or,
    /// One thing each, in the order the action names them (gas / brake).
    Pair,
    /// Together, or one after the other (Alt + Enter).
    Chord,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub action: &'static str,
    pub keys: Vec<String>,
    pub sep: Sep,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub layout: Layout,
    /// There is a `controls.ini` to read.
    pub from_file: bool,
    /// W / S drive (keyboard driving).
    pub keyboard_driving: bool,
    pub on_foot: Vec<Line>,
    pub driving: Vec<Line>,
}

/// `controls.ini`'s `key = value` lines as the game reads them: names in
/// lower case; comments, sections and empty values skipped.
pub fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let code = line.split([';', '#']).next().unwrap_or("").trim();
        if code.is_empty() || code.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = code.split_once('=') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if !k.is_empty() && !v.is_empty() {
                out.insert(k, v.to_owned());
            }
        }
    }
    out
}

/// A binding's text as written, made comparable: upper case, no spaces.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase()
}

fn built_in(name: &str) -> &'static str {
    BUILT_IN.iter().find(|(n, _, _)| *n == name).map_or("none", |(_, _, k)| k)
}

fn classic(name: &str) -> &'static str {
    CLASSIC.iter().find(|(n, _)| *n == name).map_or_else(|| built_in(name), |(_, k)| k)
}

/// What the file binds `name` to (by its name or an alias), if it does.
fn in_file<'a>(entries: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    let aliases = BUILT_IN.iter().find(|(n, _, _)| *n == name).map_or(&[][..], |(_, a, _)| a);
    std::iter::once(name).chain(aliases.iter().copied()).find_map(|k| entries.get(k)).map(String::as_str)
}

/// The layout the game takes the file for.
pub fn layout(entries: &HashMap<String, String>) -> Layout {
    let bound: Vec<(&str, &str)> =
        BUILT_IN.iter().filter_map(|(n, _, _)| in_file(entries, n).map(|v| (*n, v))).collect();
    let all = |keys: fn(&str) -> &'static str| bound.iter().all(|(n, v)| clean(v) == clean(keys(n)));
    let profile = entries.get("profile").map(|p| p.trim().to_ascii_lowercase());
    match profile.as_deref() {
        Some("classic") | Some("modern" | "default") | None => {}
        // An unknown name is no name: the layout tells.
        Some(_) => return layout(&entries.iter().filter(|(k, _)| *k != "profile").map(|(k, v)| (k.clone(), v.clone())).collect()),
    }
    match profile.as_deref() {
        Some("classic") | None if bound.is_empty() || all(classic) => Layout::Classic,
        Some("modern" | "default") | None if all(built_in) => Layout::Modern,
        _ => Layout::Custom,
    }
}

/// The keys `name` is on in `layout`, as named for a key cap; none when it
/// is unbound.
pub fn keys(entries: &HashMap<String, String>, layout: Layout, name: &str) -> Vec<String> {
    let text = match layout {
        Layout::Classic => classic(name),
        Layout::Modern => built_in(name),
        Layout::Custom => in_file(entries, name).unwrap_or_else(|| built_in(name)),
    };
    let t = text.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("unbound") {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for k in t.split(',').map(str::trim).filter(|k| !k.is_empty()).map(key_name) {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// A key's name as a key cap shows it.
pub fn key_name(token: &str) -> String {
    let up: String = token.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let named = match up.as_str() {
        "SPACE" => "Space",
        "SHIFT" => "Shift",
        "LSHIFT" => "Left Shift",
        "RSHIFT" => "Right Shift",
        "CTRL" | "CONTROL" => "Ctrl",
        "LCTRL" | "LCONTROL" => "Left Ctrl",
        "RCTRL" | "RCONTROL" => "Right Ctrl",
        "ALT" | "MENU" => "Alt",
        "TAB" => "Tab",
        "CAPSLOCK" | "CAPS" => "Caps Lock",
        "ESC" | "ESCAPE" => "Esc",
        "ENTER" | "RETURN" => "Enter",
        "BACKSPACE" | "BACK" => "Backspace",
        "MOUSE1" | "LMB" | "LEFTMOUSE" => "LMB",
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => "RMB",
        "MOUSE3" | "MMB" | "MIDDLEMOUSE" => "Middle mouse",
        "MOUSE4" | "XBUTTON1" => "Mouse 4",
        "MOUSE5" | "XBUTTON2" => "Mouse 5",
        "PAGEDOWN" | "PGDN" | "NEXT" => "Page Down",
        "PAGEUP" | "PGUP" | "PRIOR" => "Page Up",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_owned();
    }
    let mut chars = token.trim().chars();
    match chars.next() {
        Some(first) if up.len() > 1 && !up.starts_with('F') => {
            first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
        }
        _ => up,
    }
}

/// Whether W / S drive, as the game decides at start: the file's own
/// choice, else the launcher's (keyboard and mouse only), else on except in
/// a Modern PC layout. An old `0` is no choice outside Modern PC.
pub fn keyboard_driving(entries: &HashMap<String, String>, layout: Layout, launcher: Option<bool>) -> bool {
    let modern = match layout {
        Layout::Modern => true,
        Layout::Classic => false,
        // Nearer Modern PC than Classic PC, by the keys the two set differently.
        Layout::Custom => {
            let (mut c, mut m) = (0, 0);
            for (name, _, built) in BUILT_IN {
                let (preset, built) = (clean(classic(name)), clean(built));
                if preset == built {
                    continue;
                }
                let set = in_file(entries, name).map_or_else(|| built.clone(), clean);
                c += usize::from(set == preset);
                m += usize::from(set == built);
            }
            m > c
        }
    };
    match entries.get("keyboard_driving").map(|v| v.trim()) {
        Some(v) if v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on") => true,
        Some("0") if modern => false,
        Some(v) if v != "0" => false,
        _ => launcher.unwrap_or(!modern),
    }
}

/// The reference for a game started now: `controls_ini`, the file's text
/// if there is one; `launcher`, the launcher's keyboard driving switch when
/// it sends one (Play with: Keyboard + mouse).
pub fn reference(controls_ini: Option<&str>, launcher: Option<bool>) -> Reference {
    let entries = controls_ini.map(parse).unwrap_or_default();
    let layout = layout(&entries);
    let k = |name: &str| keys(&entries, layout, name);
    let first = |name: &str| k(name).into_iter().take(1);
    let kd = keyboard_driving(&entries, layout, launcher);
    let line = |action, keys: Vec<String>, sep| Line { action, keys, sep };
    let with = |head: &str, name: &str| std::iter::once(head.to_owned()).chain(k(name)).collect::<Vec<_>>();
    let wasd: Vec<String> = ["move_up", "move_left", "move_down", "move_right"].iter().flat_map(|n| first(n)).collect();
    let on_foot = vec![
        line("Move", wasd, Sep::Set),
        line("Sprint", k("crouch"), Sep::Or),
        line("Jump", k("sprint"), Sep::Or),
        line("Crouch", k("reload"), Sep::Or),
        line("Aim", with("RMB", "aim_key"), Sep::Or),
        line("Shoot", with("LMB", "shoot_key"), Sep::Or),
        line("Melee", k("jump"), Sep::Or),
        line("Weapon wheel (hold)", k("weapon_wheel"), Sep::Or),
        line("Enter vehicle", k("enter_vehicle"), Sep::Or),
        line("Camera", vec!["Mouse".to_owned()], Sep::Or),
    ];
    let pair = |a: &str, b: &str| first(a).chain(first(b)).collect::<Vec<_>>();
    let horn = if kd && !k("horn").is_empty() { k("horn") } else { k("crouch") };
    let mut driving = vec![
        if kd {
            line("Gas / brake", pair("move_up", "move_down"), Sep::Pair)
        } else {
            line("Gas / brake", vec!["LMB".to_owned(), "RMB".to_owned()], Sep::Pair)
        },
        line("Steer", pair("move_left", "move_right"), Sep::Pair),
        line("Handbrake", if kd { k("handbrake") } else { k("sprint") }, Sep::Or),
        line("Horn", horn, Sep::Or),
        line("Exit vehicle", k("enter_vehicle"), Sep::Or),
        line("Camera", vec!["Mouse".to_owned()], Sep::Or),
    ];
    if kd {
        driving.push(line("Radio", k("radio_wheel"), Sep::Or));
        driving.push(line("Headlights", k("headlights"), Sep::Or));
    }
    let keep = |l: &Line| !l.keys.is_empty();
    Reference {
        layout,
        from_file: controls_ini.is_some(),
        keyboard_driving: kd,
        on_foot: on_foot.into_iter().filter(keep).collect(),
        driving: driving.into_iter().filter(keep).collect(),
    }
}

/// Kerosene's menu key and the rest of its keys, from its `settings.ini`
/// (as the launcher writes a new one: [`crate::ready::KEROSENE_SETTINGS`]).
pub fn kerosene_keys(settings_ini: Option<&str>) -> (String, Vec<(&'static str, String)>) {
    let file = settings_ini.map(parse).unwrap_or_default();
    let ours = parse(crate::ready::KEROSENE_SETTINGS);
    let key = |name: &str| {
        file.get(name).or_else(|| ours.get(name)).map(|v| key_name(v)).unwrap_or_default()
    };
    let others = [
        ("ghost", "ghost_key"),
        ("noclip", "noclip_key"),
        ("clean mode", "clean_key"),
        ("first person", "first_person_key"),
        ("teleport to waypoint", "waypoint_key"),
    ]
    .into_iter()
    .map(|(what, name)| (what, key(name)))
    .filter(|(_, k)| !k.is_empty())
    .collect();
    (key("menu_key"), others)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_of<'a>(lines: &'a [Line], action: &str) -> Vec<&'a str> {
        lines
            .iter()
            .find(|l| l.action == action)
            .map(|l| l.keys.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    #[test]
    fn no_file_is_classic_pc_with_keyboard_driving() {
        let r = reference(None, None);
        assert_eq!((r.layout, r.from_file, r.keyboard_driving), (Layout::Classic, false, true));
        assert_eq!(keys_of(&r.on_foot, "Move"), ["W", "A", "S", "D"]);
        assert_eq!(keys_of(&r.on_foot, "Sprint"), ["Shift"]);
        assert_eq!(keys_of(&r.on_foot, "Jump"), ["Space"]);
        assert_eq!(keys_of(&r.on_foot, "Crouch"), ["Ctrl"]);
        assert_eq!(keys_of(&r.on_foot, "Aim"), ["RMB", "Z"]);
        assert_eq!(keys_of(&r.on_foot, "Shoot"), ["LMB", "X"]);
        assert_eq!(keys_of(&r.on_foot, "Melee"), ["B"]);
        assert_eq!(keys_of(&r.on_foot, "Enter vehicle"), ["F", "E"]);
        assert_eq!(keys_of(&r.driving, "Gas / brake"), ["W", "S"]);
        assert_eq!(keys_of(&r.driving, "Steer"), ["A", "D"]);
        assert_eq!(keys_of(&r.driving, "Handbrake"), ["Space"]);
        assert_eq!(keys_of(&r.driving, "Horn"), ["G"]);
        assert_eq!(keys_of(&r.driving, "Radio"), ["Q"]);
        assert_eq!(keys_of(&r.driving, "Headlights"), ["H"]);
    }

    #[test]
    fn modern_pc_drives_with_the_mouse_buttons() {
        let r = reference(Some("profile = modern\nsensitivity = 1.2\n"), None);
        assert_eq!((r.layout, r.keyboard_driving), (Layout::Modern, false));
        assert_eq!(keys_of(&r.on_foot, "Jump"), ["Shift"]);
        assert_eq!(keys_of(&r.on_foot, "Sprint"), ["Ctrl"]);
        assert_eq!(keys_of(&r.on_foot, "Melee"), ["Space"]);
        assert_eq!(keys_of(&r.driving, "Gas / brake"), ["LMB", "RMB"]);
        // At the wheel without keyboard driving, A is the handbrake and LS the horn.
        assert_eq!(keys_of(&r.driving, "Handbrake"), ["Shift"]);
        assert_eq!(keys_of(&r.driving, "Horn"), ["Ctrl"]);
        assert!(r.driving.iter().all(|l| l.action != "Radio"));
        // The launcher's switch is sent only for keyboard and mouse: it wins over the layout.
        assert!(reference(Some("profile = modern\n"), Some(true)).keyboard_driving);
    }

    #[test]
    fn a_custom_file_shows_its_own_keys() {
        let text = "; mine\n[controls]\nprofile = custom\nsprint = J\njump = none\nenter_vehicle = G, Mouse4\nkeyboard_driving = off\n";
        let r = reference(Some(text), Some(true));
        assert_eq!(r.layout, Layout::Custom);
        assert_eq!(keys_of(&r.on_foot, "Jump"), ["J"]);
        // Unbound: the line is left out.
        assert!(r.on_foot.iter().all(|l| l.action != "Melee"));
        assert_eq!(keys_of(&r.on_foot, "Enter vehicle"), ["G", "Mouse 4"]);
        // Not named in the file: the built-in key.
        assert_eq!(keys_of(&r.on_foot, "Crouch"), ["R"]);
        // The file's own "off" wins over the launcher.
        assert!(!r.keyboard_driving);
    }

    #[test]
    fn the_layout_is_read_as_the_game_reads_it() {
        let l = |t: &str| layout(&parse(t));
        assert_eq!(l(""), Layout::Classic);
        assert_eq!(l("sensitivity = 2"), Layout::Classic);
        assert_eq!(l("profile = classic\nsprint = SPACE\nreload = Ctrl"), Layout::Classic);
        // Classic named but a key changed: the game takes it as Custom.
        assert_eq!(l("profile = classic\nsprint = J"), Layout::Custom);
        assert_eq!(l("profile = default"), Layout::Modern);
        // No name, built-in keys: Modern PC; an unknown name is no name.
        assert_eq!(l("sprint = Shift\nreload = R"), Layout::Modern);
        assert_eq!(l("profile = mine\nsprint = Shift\nreload = R"), Layout::Modern);
        // An old "0" is no choice outside Modern PC.
        assert!(keyboard_driving(&parse("keyboard_driving = 0"), Layout::Classic, None));
        assert!(!keyboard_driving(&parse("keyboard_driving = 0"), Layout::Modern, Some(true)));
    }

    #[test]
    fn key_names_read_as_key_caps() {
        assert_eq!(key_name("SPACE"), "Space");
        assert_eq!(key_name("capslock"), "Caps Lock");
        assert_eq!(key_name("MOUSE3"), "Middle mouse");
        assert_eq!(key_name("f3"), "F3");
        assert_eq!(key_name("Page Down"), "Page Down");
        assert_eq!(key_name("home"), "Home");
        assert_eq!(key_name("q"), "Q");
    }

    #[test]
    fn kerosene_keys_follow_its_file_else_ours() {
        let (menu, others) = kerosene_keys(None);
        assert_eq!(menu, "F3");
        assert!(others.contains(&("ghost", "F4".to_owned())));
        let (menu, _) = kerosene_keys(Some("menu_key=Insert\n"));
        assert_eq!(menu, "Insert");
    }

    /// The tables above are the game's: each Classic PC key is in its
    /// `CLASSIC_PRESET`, each built-in key is its `default_text`.
    #[test]
    fn the_tables_match_the_games_own() {
        let game = include_str!("../../../crates/larp-hle/src/modules/gameinput/mouse.rs");
        let preset_at = game.find("const CLASSIC_PRESET").expect("CLASSIC_PRESET");
        let preset = &game[preset_at..preset_at + game[preset_at..].find("];").expect("end")];
        for (name, key) in CLASSIC {
            assert!(preset.contains(&format!("(\"{name}\", \"{key}\")")), "Classic PC {name} = {key}");
        }
        for (name, _, key) in BUILT_IN {
            let Some(at) = game.find(&format!("key: \"{name}\",")) else {
                // Not a row of F10's list (radio, headlights): unbound unless named.
                assert_eq!(*key, "none", "{name}");
                continue;
            };
            let rest = &game[at..];
            let d = rest.find("default_text: \"").expect("default_text") + "default_text: \"".len();
            let shown = &rest[d..d + rest[d..].find('"').expect("quote")];
            assert_eq!(shown, *key, "{name}");
        }
    }
}
