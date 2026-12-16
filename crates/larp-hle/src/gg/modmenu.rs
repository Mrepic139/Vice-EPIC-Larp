//! GG Mod: the game mod menu (F9, or RB + D-pad Down on a controller), apart
//! from the GG Engine menu (F11) and drawn in colours of its own: black glass,
//! violet running into orange. Its pages (Player, Vehicle, Weapons, Teleport,
//! World, Fun, Missions) hold the controls of mods that name one with the C
//! table's `set_page` (`api`, `include/gg_engine.h`); Quick holds the rows
//! pinned from any page, Addons the pages mods named themselves, Mods the mod
//! files themselves (`modpage`), Settings the menu's own keys and look.
//!
//! Its state, input and painting thread ("gg-mod") are its own. It shares the
//! GG Engine's painter (`paint`, as [`Theme::Mod`]), the mod registry, and
//! the notices at the top of the screen while it is closed. Only one of the
//! two menus is open at a time: opening one closes the other.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use larp_gpu::overlay::{self, GgSide};

use super::modpage::{self, Job, Listing};
use super::paint::{self, Cap, Chips, Control, Hint, Model, RowView, TabView, Theme, ToastKind, ToastView};
use super::pointer::{self, Hit, Pointer};
use super::tabs::{self, SPEEDS};
use super::{
    ARMED_FOR, Anim, REPEAT_AFTER, REPEAT_EVERY, SWALLOW_MAX, Swallow, Toast, api, gdi, push_toast,
    toast_views,
};
use crate::settings::{self, gg_bridge};

/// The pad's right bumper and the d-pad's down (`modules::gameinput`'s bits):
/// held together they open and close the menu.
const RB: u32 = 0x800;
pub(super) const DPAD_DOWN: u32 = 0x80;
/// The launcher's amber: the open page's line, switches, sliders and the highlight's bar.
const ACCENT: ((u8, u8, u8), (u8, u8, u8)) = (paint::AMBER, paint::AMBER);

#[cfg(not(test))]
static OPEN: AtomicBool = AtomicBool::new(false);
/// Per thread under test, as the GG Engine menu's (`super::OpenFlag`).
#[cfg(test)]
static OPEN: super::OpenFlag = super::OpenFlag(1);
static KEY_VK: AtomicU8 = AtomicU8::new(0x78);
/// Whether the controller chord opens the menu (its preference), for
/// [`chord_held`].
static CHORD_ON: AtomicBool = AtomicBool::new(true);

/// Whether `pads` hold the chord that opens this menu (RB + d-pad down),
/// with the chord switched on: the GG Engine menu, polled first, leaves the
/// d-pad press to it.
pub(super) fn chord_held(pads: u32) -> bool {
    CHORD_ON.load(Ordering::Relaxed) && pads & (RB | DPAD_DOWN) == RB | DPAD_DOWN
}
/// The output the overlay last drew on: width << 32 | height (0 before the first).
static OUTPUT: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<Option<Gm>> = Mutex::new(None);
static WORKER: OnceLock<std::thread::Thread> = OnceLock::new();

/// Whether the menu is open.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The key that opens the menu (its virtual-key code): the title is never given
/// it. Zero when the GG menus are off (`LARP_GG=off`), so the title keeps every key.
pub fn key_vk() -> u8 {
    if !super::enabled() {
        return 0;
    }
    KEY_VK.load(Ordering::Relaxed)
}

/// The name of the key that opens the menu.
pub(super) fn key_name() -> &'static str {
    let vk = KEY_VK.load(Ordering::Relaxed);
    KEYS.iter().find(|k| k.1 == vk).map_or("F9", |k| k.0)
}

fn lock() -> MutexGuard<'static, Option<Gm>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wakes the painting thread, started the first time.
fn wake() {
    let t = WORKER.get_or_init(|| {
        match std::thread::Builder::new().name("gg-mod".into()).spawn(worker) {
            Ok(h) => h.thread().clone(),
            Err(e) => {
                tracing::warn!("gg mod: no painting thread ({e})");
                std::thread::current()
            }
        }
    });
    t.unpark();
}

/// The keys the menu can open on, and their virtual-key codes. None of them is
/// one larp keeps (F2, F5 to F8, F10, F11) or one the GG Engine can open on.
const KEYS: [(&str, u8); 3] = [("F9", 0x78), ("Delete", 0x2E), ("F1", 0x70)];

const ON_OFF: &[&str] = &["On", "Off"];

/// One of the menu's own preferences, kept as `ggmod_*` in the menu's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pref {
    Key,
    Chord,
    Side,
    Scale,
    Opacity,
    Anim,
    Stats,
    Hints,
    Toasts,
    Remember,
    StartHint,
}

const PREFS: [Pref; 11] = [
    Pref::Key,
    Pref::Chord,
    Pref::Side,
    Pref::Scale,
    Pref::Opacity,
    Pref::Anim,
    Pref::Stats,
    Pref::Hints,
    Pref::Toasts,
    Pref::Remember,
    Pref::StartHint,
];

impl Pref {
    fn key(self) -> &'static str {
        match self {
            Pref::Key => "ggmod_key",
            Pref::Chord => "ggmod_chord",
            Pref::Side => "ggmod_side",
            Pref::Scale => "ggmod_scale",
            Pref::Opacity => "ggmod_opacity",
            Pref::Anim => "ggmod_animation",
            Pref::Stats => "ggmod_stats",
            Pref::Hints => "ggmod_hints",
            Pref::Toasts => "ggmod_toasts",
            Pref::Remember => "ggmod_remember_tab",
            Pref::StartHint => "ggmod_start_hint",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Pref::Key => "Open with",
            Pref::Chord => "Controller: RB + D-pad Down opens",
            Pref::Side => "Dock to",
            Pref::Scale => "Menu size",
            Pref::Opacity => "Glass opacity",
            Pref::Anim => "Animation",
            Pref::Stats => "FPS and GPU chips",
            Pref::Hints => "Key hints",
            Pref::Toasts => "Change notices",
            Pref::Remember => "Reopen on the last page",
            Pref::StartHint => "Hint at start",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Pref::Key => "The key that opens and closes GG Mod. The game never sees it.",
            Pref::Chord => "Holding the right bumper and pressing down on the d-pad opens and closes GG Mod on a controller.",
            Pref::Side => "Which edge of the screen GG Mod stands against, from top to bottom, or the middle. The GG Engine (F11) docks on its own.",
            Pref::Scale => "The size of GG Mod's text and rows, and with it the panel's width (its height is the screen's).",
            Pref::Opacity => "How much of the game shows through GG Mod's panel.",
            Pref::Anim => "How GG Mod moves: opening, the highlight gliding, switches and sliders. Off draws every change at once.",
            Pref::Stats => "The live frame rate and GPU load in GG Mod's header.",
            Pref::Hints => "The keys (or buttons) along the bottom of GG Mod.",
            Pref::Toasts => "A short notice in GG Mod for each change and its new value.",
            Pref::Remember => "Open on the page and row GG Mod was closed on, after the next start too; else on Quick.",
            Pref::StartHint => "A notice at the top of the screen when the game starts, naming GG Mod's key.",
        }
    }

    fn values(self) -> Vec<&'static str> {
        match self {
            Pref::Key => KEYS.iter().map(|k| k.0).collect(),
            Pref::Side => vec!["Right", "Left", "Middle"],
            Pref::Scale => vec!["80%", "90%", "100%", "110%", "125%", "150%"],
            Pref::Opacity => vec!["100%", "96%", "92%", "88%", "80%", "70%"],
            Pref::Anim => SPEEDS.iter().map(|s| s.0).collect(),
            Pref::Chord
            | Pref::Stats
            | Pref::Hints
            | Pref::Toasts
            | Pref::Remember
            | Pref::StartHint => ON_OFF.to_vec(),
        }
    }

    fn default(self) -> usize {
        match self {
            Pref::Scale => 2,
            Pref::Opacity => 1,
            Pref::Anim => 1,
            _ => 0,
        }
    }

    /// Off-or-on preferences show as a switch (their values are On, Off).
    fn switch(self) -> bool {
        self.values() == ON_OFF
    }

    /// Value `i` as the file keeps it.
    fn stored(self, i: usize) -> String {
        self.values()
            .get(i)
            .map(|v| v.trim_end_matches('%').to_ascii_lowercase())
            .unwrap_or_default()
    }

    /// The value the file's text names, if any.
    fn parse(self, text: &str) -> Option<usize> {
        let t = text.trim().trim_end_matches('%').to_ascii_lowercase();
        (0..self.values().len()).find(|&i| self.stored(i) == t)
    }
}

/// Something the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Opens the GG Engine menu (this one closes).
    OpenEngine,
    /// The preferences back to their defaults (asked twice).
    ResetPrefs,
    /// Unpins every row from Quick (asked twice).
    ClearFavorites,
}

const ACTS: [Act; 3] = [Act::OpenEngine, Act::ResetPrefs, Act::ClearFavorites];

impl Act {
    fn key(self) -> &'static str {
        match self {
            Act::OpenEngine => "open_engine",
            Act::ResetPrefs => "reset_prefs",
            Act::ClearFavorites => "clear_favorites",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Act::OpenEngine => "GG Engine performance menu (F11)",
            Act::ResetPrefs => "Reset GG Mod preferences",
            Act::ClearFavorites => "Clear Quick",
        }
    }

    fn button(self) -> &'static str {
        match self {
            Act::OpenEngine => "Open",
            Act::ResetPrefs | Act::ClearFavorites => "Reset",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Act::OpenEngine => "The GG Engine menu: frame rate, upscaling, frame generation, visuals, the overlay and larp's own settings. GG Mod closes.",
            Act::ResetPrefs => "GG Mod's own keys and look back to their defaults (the mods' values are left as they are). Press twice.",
            Act::ClearFavorites => "Unpins every row from Quick. Press twice.",
        }
    }

    /// Whether it asks for a second press first.
    fn asks(self) -> bool {
        !matches!(self, Act::OpenEngine)
    }
}

/// A page of the menu.
struct Tab {
    /// Its icon (Segoe MDL2 Assets), and the letter for it without that font.
    icon: char,
    letter: char,
    label: &'static str,
    about: &'static str,
    kind: TabKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabKind {
    /// The rows pinned from any page.
    Quick,
    /// The controls mods put on this page (one of `api::PAGES`).
    Page(&'static str),
    /// The controls on pages mods named themselves.
    Addons,
    /// The mod files in the mods folders, to turn on and off at the next start.
    Mods,
    Settings,
}

const TABS: [Tab; 13] = [
    Tab {
        icon: '\u{E735}',
        letter: 'Q',
        label: "Quick",
        about: "Rows pinned from any page (F, or Y on a controller), all in one place.",
        kind: TabKind::Quick,
    },
    Tab {
        icon: '\u{E77B}',
        letter: 'P',
        label: "Player",
        about: "You: health, wanted level, stamina, speed and the like.",
        kind: TabKind::Page("Player"),
    },
    Tab {
        icon: '\u{E804}',
        letter: 'V',
        label: "Vehicle",
        about: "The car you are in or last drove: repairs, damage, power and boosts.",
        kind: TabKind::Page("Vehicle"),
    },
    Tab {
        icon: '\u{E945}',
        letter: 'W',
        label: "Weapons",
        about: "Ammunition and the weapons you carry.",
        kind: TabKind::Page("Weapons"),
    },
    Tab {
        icon: '\u{E707}',
        letter: 'T',
        label: "Teleport",
        about: "Getting somewhere at once: the waypoint, the sky, the ground, your car, back again.",
        kind: TabKind::Page("Teleport"),
    },
    Tab {
        icon: '\u{E909}',
        letter: 'O',
        label: "World",
        about: "The world around you: the time of day, the clock and the game's speed.",
        kind: TabKind::Page("World"),
    },
    Tab {
        icon: '\u{E76E}',
        letter: 'F',
        label: "Fun",
        about: "Toys: slow motion, low gravity, boosts and other mischief.",
        kind: TabKind::Page("Fun"),
    },
    Tab {
        icon: '\u{E7C1}',
        letter: 'M',
        label: "Missions",
        about: "Missions and saving, where a mod can reach them.",
        kind: TabKind::Page("Missions"),
    },
    Tab {
        icon: '\u{E722}',
        letter: 'C',
        label: "Photo",
        about: "Photo mode: a free camera, filters and the time of day; photos without the menus.",
        kind: TabKind::Page("Photo"),
    },
    Tab {
        icon: '\u{E916}',
        letter: 'B',
        label: "Benchmark",
        about: "A 60-second measured run; its result is in logs for the launcher's share card.",
        kind: TabKind::Page("Benchmark"),
    },
    Tab {
        icon: '\u{EA86}',
        letter: 'A',
        label: "Addons",
        about: "Pages mods named themselves.",
        kind: TabKind::Addons,
    },
    Tab {
        icon: '\u{E7B8}',
        letter: 'D',
        label: "Mods",
        about: "The mods in your mods folder. Turn one on or off, or add one that came with this release: the change is made at the next start, when the game has closed.",
        kind: TabKind::Mods,
    },
    Tab {
        icon: '\u{E713}',
        letter: 'S',
        label: "Settings",
        about: "GG Mod's own keys and look. The game's settings are in the GG Engine (F11).",
        kind: TabKind::Settings,
    },
];

/// A row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Pref(Pref),
    Act(Act),
    /// A mod's name over its controls on a page.
    Header(usize),
    /// A mod's control, by its id.
    Mod(usize),
    /// A row of the Mods page.
    Disk(modpage::Row),
}

const SETTINGS: [Entry; 14] = [
    Entry::Pref(Pref::Key),
    Entry::Pref(Pref::Chord),
    Entry::Pref(Pref::Side),
    Entry::Pref(Pref::Scale),
    Entry::Pref(Pref::Opacity),
    Entry::Pref(Pref::Anim),
    Entry::Pref(Pref::Stats),
    Entry::Pref(Pref::Hints),
    Entry::Pref(Pref::Toasts),
    Entry::Pref(Pref::Remember),
    Entry::Pref(Pref::StartHint),
    Entry::Act(Act::OpenEngine),
    Entry::Act(Act::ClearFavorites),
    Entry::Act(Act::ResetPrefs),
];

impl Entry {
    /// The id it is pinned to Quick under; none for a heading.
    fn id(self) -> Option<String> {
        Some(match self {
            Entry::Pref(p) => format!("p:{}", p.key()),
            Entry::Act(a) => format!("a:{}", a.key()),
            Entry::Mod(c) => format!("m:{}", super::mod_key(c)?),
            Entry::Header(_) | Entry::Disk(_) => return None,
        })
    }

    /// A heading: shown, never chosen.
    fn heading(self) -> bool {
        matches!(self, Entry::Header(_) | Entry::Disk(modpage::Row::Installed | modpage::Row::Ready))
    }

    /// The entry pinned as `id`, if it is there now.
    fn from_id(id: &str) -> Option<Entry> {
        let (kind, key) = id.split_once(':')?;
        match kind {
            "p" => PREFS.iter().find(|p| p.key() == key).map(|&p| Entry::Pref(p)),
            "a" => ACTS.iter().find(|a| a.key() == key).map(|&a| Entry::Act(a)),
            "m" => {
                let r = api::registry();
                (0..r.controls.len())
                    .find(|&c| super::pin_key(&r.mods[r.controls[c].m].name, &r.controls[c].label) == key)
                    .map(Entry::Mod)
            }
            _ => None,
        }
    }
}

/// A page's rows.
fn listed(tab: usize, favorites: &[String], mods: &Listing) -> Vec<Entry> {
    match TABS[tab].kind {
        TabKind::Quick => favorites.iter().filter_map(|id| Entry::from_id(id)).collect(),
        TabKind::Settings => SETTINGS.to_vec(),
        TabKind::Page(name) => paged(|p| p == name, false),
        TabKind::Addons => paged(|p| !api::PAGES.contains(&p), true),
        TabKind::Mods => modpage::rows(mods).into_iter().map(Entry::Disk).collect(),
    }
}

/// The controls on the pages `want` takes, mod by mod: each mod's name over
/// its own when more than one mod has some here (or `headings`).
fn paged(want: impl Fn(&str) -> bool, headings: bool) -> Vec<Entry> {
    let r = api::registry();
    let per_mod: Vec<(usize, Vec<usize>)> = r
        .mods
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let here = m
                .controls
                .iter()
                .copied()
                .filter(|&c| r.controls[c].page.as_deref().is_some_and(&want))
                .collect::<Vec<_>>();
            (i, here)
        })
        .filter(|(_, here)| !here.is_empty())
        .collect();
    let headings = headings || per_mod.len() > 1;
    let mut list = Vec::new();
    for (m, here) in per_mod {
        if headings {
            list.push(Entry::Header(m));
        }
        list.extend(here.into_iter().map(Entry::Mod));
    }
    list
}

/// Row `at` of `list`, or the first after it that is no heading (the last row past the end).
fn skip_headers(list: &[Entry], at: usize) -> usize {
    let at = at.min(list.len().saturating_sub(1));
    (at..list.len())
        .find(|&i| !list[i].heading())
        .unwrap_or(at)
}

/// The key that starts a search: `/`. Not F3, which opens Kerosene's own
/// menu, so pressing it here would open both.
const SEARCH_KEYS: [u8; 1] = [0xBF];
/// The longest search, in letters.
const SEARCH_MAX: usize = 24;
/// At most this many rows found.
const FOUND_MAX: usize = 200;

/// The keys `typed` (each newly down) put into the search `q`: letters,
/// digits (the number pad's too), a space between words, a dash; Backspace
/// takes the last back. Whether `q` changed.
fn search_typed(q: &mut String, typed: &[u8]) -> bool {
    let mut changed = false;
    for &v in typed {
        let c = match v {
            0x08 => {
                changed |= q.pop().is_some();
                continue;
            }
            0x41..=0x5A => char::from(v + 0x20),
            0x30..=0x39 => char::from(v),
            0x60..=0x69 => char::from(v - 0x60 + b'0'),
            0x20 if !q.is_empty() && !q.ends_with(' ') => ' ',
            0xBD | 0x6D => '-',
            _ => continue,
        };
        if q.chars().count() < SEARCH_MAX {
            q.push(c);
            changed = true;
        }
    }
    changed
}

/// A row's name as the search reads it.
fn entry_label(e: Entry, mods: &Listing) -> String {
    match e {
        Entry::Pref(p) => p.label().to_owned(),
        Entry::Act(a) => a.label().to_owned(),
        Entry::Mod(c) => api::registry().controls.get(c).map(|c| c.label.clone()).unwrap_or_default(),
        Entry::Disk(modpage::Row::Mod(i)) => mods
            .mods
            .get(i)
            .map(|m| match &m.name {
                Some(name) => format!("{} {name}", m.file),
                None => m.file.clone(),
            })
            .unwrap_or_default(),
        Entry::Disk(modpage::Row::Extra(i)) => mods.extras.get(i).map(|x| x.rel.clone()).unwrap_or_default(),
        Entry::Header(_) | Entry::Disk(_) => String::new(),
    }
}

/// The rows of every page but Quick whose name holds each word of `q` (any
/// case), each once, in the pages' order.
fn found(q: &str, mods: &Listing) -> Vec<Entry> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (t, tab) in TABS.iter().enumerate() {
        if tab.kind == TabKind::Quick {
            continue;
        }
        for e in listed(t, &[], mods) {
            if e.heading() || out.contains(&e) {
                continue;
            }
            let label = entry_label(e, mods).to_lowercase();
            if words.iter().all(|w| label.contains(w.as_str())) {
                out.push(e);
                if out.len() >= FOUND_MAX {
                    return out;
                }
            }
        }
    }
    out
}

/// The menu's state: what it shows and how it got there (the painting thread
/// animates towards it).
struct Gm {
    open: bool,
    /// When it last opened or closed, and how far open it was then.
    moved: Instant,
    from: f32,
    tab: usize,
    sel: [usize; TABS.len()],
    /// When the page last changed, and which way (1 to the next).
    tab_moved: Instant,
    tab_dir: f32,
    held: u32,
    pads: u32,
    vks: Vec<u8>,
    toggle_held: bool,
    /// The tab before the right bumper turned the page, while it stays held:
    /// the bumper may be the start of the chord that closes the menu, which
    /// then goes back to that tab.
    rb_page: Option<usize>,
    repeat: Option<(u32, Instant)>,
    swallow: Option<Swallow>,
    from_pad: bool,
    prefs: [usize; PREFS.len()],
    /// The preferences and Quick were read from the menu's file.
    read: bool,
    favorites: Vec<String>,
    toasts: Vec<Toast>,
    /// When a row's value last changed, by its id (it glows for a moment).
    flash: HashMap<String, Instant>,
    /// An action pressed once that asks for a second press.
    armed: Option<(Act, Instant)>,
    /// The GG Engine menu is to open (its row was pressed); done outside the lock.
    want_engine: bool,
    /// The Mods page, as the file thread last read it off the disk.
    mods: Arc<Listing>,
    /// What the file thread is to do, given to it outside the lock.
    jobs: Vec<Job>,
    /// One more at every press the menu took (the painting thread reads the rows again).
    version: u64,
    /// The row or page name under the mouse pointer.
    hover: Option<Hit>,
    /// A fine wheel's turn short of a notch.
    wheel_rest: i32,
    /// The page and row the menu's file has as the last (`super::last_value`),
    /// and a new one for the painting thread to write there.
    saved_last: String,
    save_last: Option<String>,
    /// What is searched for, while a search is on (`/` starts one),
    /// and the row chosen among what it found.
    search: Option<String>,
    search_sel: usize,
}

/// The key of the menu's file that keeps the page and row it was closed on.
const LAST_KEY: &str = "ggmod_last";

impl Gm {
    fn new(now: Instant) -> Gm {
        let mut prefs = [0; PREFS.len()];
        for p in PREFS {
            prefs[p as usize] = p.default();
        }
        Gm {
            open: false,
            moved: now,
            from: 0.0,
            tab: 0,
            sel: [0; TABS.len()],
            tab_moved: now - Duration::from_secs(5),
            tab_dir: 0.0,
            held: 0,
            pads: 0,
            vks: Vec::new(),
            toggle_held: false,
            rb_page: None,
            repeat: None,
            swallow: None,
            from_pad: false,
            prefs,
            read: false,
            favorites: Vec::new(),
            toasts: Vec::new(),
            flash: HashMap::new(),
            armed: None,
            want_engine: false,
            mods: Arc::new(Listing::default()),
            jobs: Vec::new(),
            version: 0,
            hover: None,
            wheel_rest: 0,
            saved_last: String::new(),
            save_last: None,
            search: None,
            search_sel: 0,
        }
    }

    /// The rows shown now: what the search found while one is on, else the page's.
    fn shown(&self) -> Vec<Entry> {
        match &self.search {
            Some(q) => found(q, &self.mods),
            None => listed(self.tab, &self.favorites, &self.mods),
        }
    }

    /// The chosen row of the rows shown now.
    fn sel_now(&mut self) -> &mut usize {
        if self.search.is_some() {
            &mut self.search_sel
        } else {
            &mut self.sel[self.tab]
        }
    }

    /// Turns to page `to` (a click on its name): whether it turned.
    fn turn_to(&mut self, to: usize, now: Instant) -> bool {
        if to == self.tab || to >= TABS.len() {
            return false;
        }
        self.tab_dir = if to > self.tab { 1.0 } else { -1.0 };
        self.tab = to;
        self.tab_moved = now;
        self.armed = None;
        self.mods_shown();
        true
    }

    /// The mouse pointer moved onto `hit`: whether what it lights changed.
    fn point(&mut self, hit: Hit) -> bool {
        let to = matches!(hit, Hit::Row(_) | Hit::Tab(_)).then_some(hit);
        std::mem::replace(&mut self.hover, to) != to
    }

    /// A click on `hit`: a page's name turns to that page, a row is chosen and
    /// pressed as Enter presses it, anything else (a heading, the panel's
    /// other parts, the game beside it) is left alone. Whether it took the click.
    fn click(&mut self, hit: Hit, now: Instant) -> bool {
        self.from_pad = false;
        match hit {
            Hit::Tab(t) => {
                // A page's name ends a search.
                let searched = self.search.take().is_some();
                self.turn_to(t, now) || searched
            }
            Hit::Row(i) => {
                let list = self.shown();
                if list.get(i).is_none_or(|e| e.heading()) {
                    return false;
                }
                if *self.sel_now() != i {
                    *self.sel_now() = i;
                    self.armed = None;
                }
                self.act(settings::CONFIRM, now);
                true
            }
            Hit::Panel | Hit::Outside => false,
        }
    }

    /// The wheel turned `delta`: the highlight moves a row a notch (the list
    /// scrolls with it), and stops at either end. Whether it moved.
    fn wheel(&mut self, delta: i32) -> bool {
        self.from_pad = false;
        let n = pointer::notches(&mut self.wheel_rest, delta);
        if n == 0 {
            return false;
        }
        let list = self.shown();
        if list.is_empty() {
            return false;
        }
        let heading: Vec<bool> = list.iter().map(|e| e.heading()).collect();
        let was = skip_headers(&list, *self.sel_now());
        let mut at = was;
        for _ in 0..n.unsigned_abs().min(8) {
            at = pointer::wheel_step(&heading, at, n > 0);
        }
        *self.sel_now() = at;
        if at != was {
            self.armed = None;
        }
        at != was
    }

    fn pref(&self, p: Pref) -> usize {
        self.prefs[p as usize]
    }

    /// Reads the preferences and Quick from the menu's file; the notice that
    /// names the menu's key, if one is to show.
    fn read_prefs(&mut self) -> Option<String> {
        self.read = true;
        for p in PREFS {
            if let Some(i) = gg_bridge::value(p.key()).and_then(|v| p.parse(&v)) {
                self.prefs[p as usize] = i;
            }
        }
        KEY_VK.store(KEYS[self.pref(Pref::Key).min(KEYS.len() - 1)].1, Ordering::Relaxed);
        CHORD_ON.store(self.pref(Pref::Chord) == 0, Ordering::Relaxed);
        if let Some(v) = gg_bridge::value(LAST_KEY) {
            self.restore_last(&v);
        }
        self.favorites = gg_bridge::value("ggmod_favorites")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        (self.pref(Pref::StartHint) == 0).then(|| {
            let key = KEYS[self.pref(Pref::Key).min(KEYS.len() - 1)].0;
            let pad = if self.pref(Pref::Chord) == 0 {
                "  ·  RB + D-pad Down on a controller"
            } else {
                ""
            };
            format!("GG Mod ready: press {key}{pad}")
        })
    }

    /// The page and row the menu was last closed on, from its file's `text`,
    /// with "Reopen on the last page" on.
    fn restore_last(&mut self, text: &str) {
        self.saved_last = text.trim().to_owned();
        if self.pref(Pref::Remember) == 0
            && let Some((tab, row)) = super::parse_last(text, TABS.iter().map(|t| t.label))
        {
            self.tab = tab;
            self.sel[tab] = row;
        }
    }

    /// Closing: the page and row to keep for the next start, if they changed
    /// (written by the painting thread, never by the game's input).
    fn note_last(&mut self) {
        if self.pref(Pref::Remember) != 0 {
            return;
        }
        let v = super::last_value(TABS[self.tab].label, self.sel[self.tab]);
        if v != self.saved_last {
            self.saved_last.clone_from(&v);
            self.save_last = Some(v);
        }
    }

    fn set_pref(&mut self, p: Pref, to: usize) {
        self.prefs[p as usize] = to;
        let stored = p.stored(to);
        gg_bridge::set_value(p.key(), (to != p.default()).then_some(stored.as_str()));
        if p == Pref::Key {
            KEY_VK.store(KEYS[to.min(KEYS.len() - 1)].1, Ordering::Relaxed);
        }
        if p == Pref::Chord {
            CHORD_ON.store(to == 0, Ordering::Relaxed);
        }
    }

    fn save_favorites(&self) {
        let joined = self.favorites.join(",");
        gg_bridge::set_value("ggmod_favorites", (!joined.is_empty()).then_some(joined.as_str()));
    }

    fn speed(&self) -> f32 {
        SPEEDS[self.pref(Pref::Anim).min(SPEEDS.len() - 1)].1
    }

    /// How far open the menu is, 0 to 1 (linear; the picture eases it).
    fn opening(&self, now: Instant) -> f32 {
        let s = self.speed();
        let t = now.saturating_duration_since(self.moved).as_secs_f32();
        match (self.open, s == 0.0) {
            (true, true) => 1.0,
            (false, true) => 0.0,
            (true, false) => (self.from + t / (0.24 * s)).min(1.0),
            (false, false) => (self.from - t / (0.17 * s)).max(0.0),
        }
    }

    fn open_menu(&mut self, now: Instant) {
        self.from = self.opening(now);
        self.moved = now;
        self.open = true;
        self.swallow = None;
        self.repeat = None;
        self.armed = None;
        self.rb_page = None;
        self.hover = None;
        self.search = None;
        if self.pref(Pref::Remember) != 0 {
            self.tab = 0;
        }
        self.mods_shown();
        OPEN.store(true, Ordering::Relaxed);
    }

    /// The Mods page came into view: its folders are read again (once, by
    /// the file thread; never while another page shows).
    fn mods_shown(&mut self) {
        if TABS[self.tab].kind == TabKind::Mods && !self.jobs.contains(&Job::Scan) {
            self.jobs.push(Job::Scan);
        }
    }

    /// The file thread did a job: the page as it is on the disk now, and
    /// what to tell the player (always shown: it says when the change is made).
    fn files_done(&mut self, mods: Arc<Listing>, said: Option<(String, ToastKind)>, now: Instant) {
        self.mods = mods;
        if let Some((text, kind)) = said {
            let life = if kind == ToastKind::Warn { 5200 } else { 2600 };
            self.toast_at(&text, kind, now, Duration::from_millis(life));
        }
        self.version += 1;
    }

    /// Closes for the other GG menu, opening. Its chord shares this one's
    /// bumper: a tab RB turned on the way to it is turned back.
    fn give_way(&mut self, now: Instant) {
        if let Some(tab) = self.rb_page.take() {
            self.tab = tab;
        }
        self.close(now, false);
    }

    fn close(&mut self, now: Instant, swallow: bool) {
        self.from = self.opening(now);
        self.moved = now;
        self.open = false;
        self.repeat = None;
        self.armed = None;
        self.rb_page = None;
        self.hover = None;
        self.swallow = swallow.then(|| Swallow {
            actions: self.held,
            pads: self.pads,
            vks: self.vks.clone(),
            until: now + SWALLOW_MAX,
        });
        self.note_last();
        self.search = None;
        OPEN.store(false, Ordering::Relaxed);
    }

    fn toast_at(&mut self, text: &str, kind: ToastKind, now: Instant, life: Duration) {
        push_toast(&mut self.toasts, text, kind, now, life);
    }

    /// A notice of a change, if the preference allows.
    fn notice(&mut self, text: &str, kind: ToastKind, now: Instant) {
        if self.pref(Pref::Toasts) == 0 {
            self.toast_at(text, kind, now, Duration::from_millis(1900));
        }
    }

    /// One poll of the input: whether the title gets nothing from it.
    fn poll(&mut self, held: u32, pads: u32, vks: &[u8], now: Instant) -> bool {
        let key = vks.contains(&KEY_VK.load(Ordering::Relaxed));
        let chord = self.pref(Pref::Chord) == 0 && pads & (RB | DPAD_DOWN) == RB | DPAD_DOWN;
        let toggle = key || chord;
        let toggled = toggle && !self.toggle_held;
        self.toggle_held = toggle;
        if pads & RB == 0 {
            self.rb_page = None;
        }
        let pressed = held & !self.held;
        self.held = held;
        self.pads = pads;
        // The keys newly down, for a search: only while open, nothing kept
        // or made for a closed menu.
        let mut typed = [0u8; 8];
        let mut n_typed = 0;
        if self.open {
            for &v in vks {
                if n_typed < typed.len() && !self.vks.contains(&v) {
                    typed[n_typed] = v;
                    n_typed += 1;
                }
            }
        }
        self.vks.clear();
        self.vks.extend_from_slice(vks);
        if !vks.is_empty() {
            self.from_pad = false;
        } else if pads != 0 {
            self.from_pad = true;
        }
        if toggled && !self.open && gg_bridge::f10_open() {
            // The F10 menu has the keys (it may be waiting for one to bind).
            return false;
        }
        if toggled {
            self.version += 1;
            if self.open {
                if let Some(tab) = self.rb_page.take().filter(|_| chord) {
                    self.tab = tab;
                }
                self.close(now, true);
            } else {
                self.open_menu(now);
            }
            return true;
        }
        if !self.open {
            if let Some(sw) = &self.swallow {
                if sw.active(held, pads, vks, now) {
                    return true;
                }
                self.swallow = None;
            }
            return false;
        }
        if pressed & settings::TOGGLE != 0 {
            // The F10 menu's key or buttons: it takes over in this same poll.
            self.close(now, false);
            return false;
        }
        let typed = &typed[..n_typed];
        if self.search.is_none() && typed.iter().any(|v| SEARCH_KEYS.contains(v)) {
            self.search = Some(String::new());
            self.search_sel = 0;
            self.armed = None;
            self.repeat = None;
            self.version += 1;
            return true;
        }
        let searching = self.search.is_some();
        if let Some(q) = self.search.as_mut()
            && search_typed(q, typed)
        {
            self.search_sel = 0;
            self.armed = None;
            self.version += 1;
        }
        const DIRECTIONS: u32 = settings::UP | settings::DOWN | settings::LEFT | settings::RIGHT;
        let mut act = pressed & !(settings::TOGGLE | settings::FIRST_PERSON);
        match self.repeat {
            _ if pressed & DIRECTIONS != 0 => {
                let d = pressed & DIRECTIONS;
                self.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
            }
            Some((d, _)) if held & d == 0 => self.repeat = None,
            Some((d, at)) if now >= at => {
                act |= d;
                self.repeat = Some((d, now + REPEAT_EVERY));
            }
            _ => {}
        }
        if searching {
            // Q, E, Space and F are letters of the search now; Esc (B) ends it.
            act &= !(settings::PREV_PAGE | settings::NEXT_PAGE | settings::RESET | settings::RESET_ALL);
            if act & settings::BACK != 0 {
                act &= !settings::BACK;
                self.search = None;
                self.armed = None;
                self.version += 1;
            }
        }
        if act != 0 {
            let tab = self.tab;
            self.act(act, now);
            if pressed & settings::NEXT_PAGE != 0 && pads & RB != 0 && self.tab != tab {
                self.rb_page.get_or_insert(tab);
            }
            self.version += 1;
        }
        true
    }

    fn act(&mut self, act: u32, now: Instant) {
        let n = TABS.len();
        if act & settings::BACK != 0 {
            self.close(now, true);
            return;
        }
        if act & (settings::PREV_PAGE | settings::NEXT_PAGE) != 0 {
            let next = act & settings::NEXT_PAGE != 0;
            self.tab = if next { (self.tab + 1) % n } else { (self.tab + n - 1) % n };
            self.tab_moved = now;
            self.tab_dir = if next { 1.0 } else { -1.0 };
            self.armed = None;
            self.mods_shown();
            return;
        }
        let list = self.shown();
        if list.is_empty() {
            return;
        }
        let at = skip_headers(&list, *self.sel_now());
        if act & (settings::UP | settings::DOWN) != 0 {
            let len = list.len();
            let step = if act & settings::UP != 0 { len - 1 } else { 1 };
            let mut i = at;
            loop {
                i = (i + step) % len;
                if !list[i].heading() || i == at {
                    break;
                }
            }
            *self.sel_now() = i;
            self.armed = None;
            return;
        }
        let e = list[at];
        if act & settings::RESET_ALL != 0 {
            self.pin(e, now);
        } else if act & (settings::LEFT | settings::RIGHT | settings::CONFIRM | settings::RESET) != 0 {
            self.change(e, act, now);
        }
    }

    /// Pins the row to Quick, or unpins it.
    fn pin(&mut self, e: Entry, now: Instant) {
        let Some(id) = e.id() else {
            self.toast_at("This row cannot be pinned", ToastKind::Info, now, Duration::from_millis(1400));
            return;
        };
        if let Some(i) = self.favorites.iter().position(|f| *f == id) {
            self.favorites.remove(i);
            self.toast_at("Unpinned from Quick", ToastKind::Info, now, Duration::from_millis(1400));
        } else {
            self.favorites.push(id);
            self.toast_at("Pinned to Quick", ToastKind::Done, now, Duration::from_millis(1400));
        }
        self.save_favorites();
    }

    fn change(&mut self, e: Entry, act: u32, now: Instant) {
        let reset = act & settings::RESET != 0;
        let right = act & settings::RIGHT != 0;
        let left = act & settings::LEFT != 0;
        let confirm = act & settings::CONFIRM != 0;
        let id = e.id();
        match e {
            Entry::Pref(p) => {
                let n = p.values().len();
                let at = self.pref(p);
                let to = if reset {
                    p.default()
                } else if p.switch() {
                    // Their values are On, Off.
                    if confirm { 1 - at } else { usize::from(left) }
                } else if left {
                    if at == 0 { n - 1 } else { at - 1 }
                } else {
                    (at + 1) % n
                };
                if to == at {
                    return;
                }
                self.set_pref(p, to);
                if let Some(id) = id {
                    self.flash.insert(id, now);
                }
                self.notice(&format!("{}  ·  {}", p.label(), p.values()[to]), ToastKind::Done, now);
            }
            Entry::Act(a) => {
                if !(confirm || right) {
                    return;
                }
                if a.asks()
                    && !self
                        .armed
                        .is_some_and(|(b, at)| b == a && now.saturating_duration_since(at) < ARMED_FOR)
                {
                    self.armed = Some((a, now));
                    self.toast_at(
                        &format!("Press again: {}", a.label().to_lowercase()),
                        ToastKind::Warn,
                        now,
                        ARMED_FOR,
                    );
                    return;
                }
                self.armed = None;
                self.run(a, now);
            }
            Entry::Mod(cid) => {
                if let Some((label, shown)) = super::mod_change(cid, act) {
                    if let Some(id) = id {
                        self.flash.insert(id, now);
                    }
                    self.notice(&format!("{label}  ·  {shown}"), ToastKind::Done, now);
                }
            }
            Entry::Disk(row) => {
                // Only noted for the next start, by the file thread: its
                // answer comes back through `files_done`.
                if let Some(job) = modpage::job_for(row, &self.mods, left, right, confirm, reset)
                    && !self.jobs.contains(&job)
                {
                    self.jobs.push(job);
                }
            }
            Entry::Header(_) => {}
        }
    }

    fn run(&mut self, a: Act, now: Instant) {
        match a {
            Act::OpenEngine => {
                self.close(now, false);
                self.want_engine = true;
            }
            Act::ResetPrefs => {
                for p in PREFS {
                    self.set_pref(p, p.default());
                }
                self.toast_at("GG Mod preferences reset", ToastKind::Done, now, Duration::from_millis(1800));
            }
            Act::ClearFavorites => {
                self.favorites.clear();
                self.save_favorites();
                self.toast_at("Quick cleared", ToastKind::Done, now, Duration::from_millis(1800));
            }
        }
    }

    /// What the painting thread needs, the toasts that ended taken away.
    fn snapshot(&mut self, now: Instant) -> Snap {
        let speed = self.speed();
        self.flash
            .retain(|_, at| now.saturating_duration_since(*at) < Duration::from_millis(600));
        if self
            .armed
            .is_some_and(|(_, at)| now.saturating_duration_since(at) >= ARMED_FOR)
        {
            self.armed = None;
        }
        let toasts = toast_views(&mut self.toasts, now, speed);
        Snap {
            open: self.open,
            opening: self.opening(now),
            tab: self.tab,
            sel: if self.search.is_some() { self.search_sel } else { self.sel[self.tab] },
            search: self.search.clone(),
            tab_age: now.saturating_duration_since(self.tab_moved).as_secs_f32(),
            tab_dir: self.tab_dir,
            prefs: self.prefs,
            favorites: self.favorites.clone(),
            toasts,
            flash: self
                .flash
                .iter()
                .map(|(k, at)| (k.clone(), now.saturating_duration_since(*at).as_secs_f32()))
                .collect(),
            from_pad: self.from_pad,
            armed: self.armed.map(|(a, _)| a),
            mods: self.mods.clone(),
            version: self.version,
            hover: self.hover,
            save_last: self.save_last.take(),
        }
    }
}

/// Closes the menu for the GG Engine menu, which just opened.
pub(super) fn close_for_other() {
    let now = Instant::now();
    let mut guard = lock();
    if let Some(g) = guard.as_mut().filter(|g| g.open) {
        g.give_way(now);
        g.version += 1;
        drop(guard);
        wake();
    }
}

/// GG Mod's share of a poll, after the GG Engine's: `held`, the menu actions
/// held (`settings::UP` and the rest), `pads` the digital pad buttons held,
/// `vks` the keys held. Whether the title gets nothing from this poll.
pub fn input(held: u32, pads: u32, vks: &[u8]) -> bool {
    if !super::enabled() {
        return false;
    }
    let now = Instant::now();
    let (block, busy, opened, hint, engine, jobs) = {
        let mut guard = lock();
        let g = guard.get_or_insert_with(|| Gm::new(now));
        let first = !g.read && gg_bridge::ready();
        let hint = if first { g.read_prefs() } else { None };
        let was = (g.open, g.sel, g.tab, g.toasts.len(), g.prefs, g.favorites.len());
        let was_open = g.open;
        let block = g.poll(held, pads, vks, now);
        let changed = was != (g.open, g.sel, g.tab, g.toasts.len(), g.prefs, g.favorites.len())
            || g.flash.values().any(|t| *t == now);
        let engine = std::mem::take(&mut g.want_engine);
        let jobs = std::mem::take(&mut g.jobs);
        (block, changed || g.open, g.open && !was_open, hint, engine, jobs)
    };
    hand_over(jobs, engine);
    if opened {
        super::close_for_other();
    }
    if let Some(hint) = hint {
        super::toast_for(&hint, ToastKind::Info, Duration::from_millis(4200));
    }
    if busy {
        wake();
    }
    block
}

/// What a press left to do outside the menu's lock: the file thread's jobs,
/// and the GG Engine menu opened (its row was pressed).
fn hand_over(jobs: Vec<Job>, engine: bool) {
    if !jobs.is_empty() {
        modpage::send(jobs, files_done);
    }
    if engine {
        super::open_from_other();
    }
}

/// The pointer on this menu, while it is open (`super::window_message`).
pub(super) fn pointer_on(ev: Pointer) {
    let Some(hits) = pointer::hits(1) else { return };
    let now = Instant::now();
    let (changed, jobs, engine) = {
        let mut guard = lock();
        let Some(g) = guard.as_mut().filter(|g| g.open) else {
            return;
        };
        let hit = ev.hit(&hits).unwrap_or(Hit::Outside);
        let (changed, pressed) = match ev {
            Pointer::Move { .. } => (g.point(hit), false),
            Pointer::Press { .. } => {
                let lit = g.point(hit);
                let took = g.click(hit, now);
                (lit || took, took)
            }
            Pointer::Wheel(delta) => {
                let moved = g.wheel(delta);
                (moved, moved)
            }
        };
        if pressed {
            g.version += 1;
        }
        (changed, std::mem::take(&mut g.jobs), std::mem::take(&mut g.want_engine))
    };
    hand_over(jobs, engine);
    if changed {
        wake();
    }
}

/// From the file thread, a job done: the Mods page as it is on the disk now
/// and what to tell the player.
fn files_done(mods: Arc<Listing>, said: Option<(String, ToastKind)>) {
    if let Some(g) = lock().as_mut() {
        g.files_done(mods, said, Instant::now());
    }
    wake();
}

/// What the painting thread reads of the menu's state at one moment.
struct Snap {
    open: bool,
    opening: f32,
    tab: usize,
    sel: usize,
    /// What is searched for, while a search is on.
    search: Option<String>,
    tab_age: f32,
    tab_dir: f32,
    prefs: [usize; PREFS.len()],
    favorites: Vec<String>,
    toasts: Vec<ToastView>,
    flash: HashMap<String, f32>,
    from_pad: bool,
    armed: Option<Act>,
    mods: Arc<Listing>,
    version: u64,
    hover: Option<Hit>,
    /// The page and row closed on, to keep in the menu's file.
    save_last: Option<String>,
}

impl Snap {
    fn pref(&self, p: Pref) -> usize {
        self.prefs[p as usize]
    }

    fn speed(&self) -> f32 {
        SPEEDS[self.pref(Pref::Anim).min(SPEEDS.len() - 1)].1
    }

    /// The painter's side: 0 left, 1 right, 2 the middle.
    fn side(&self) -> u8 {
        match self.pref(Pref::Side) {
            0 => 1,
            1 => 0,
            _ => 2,
        }
    }
}

/// A row as painted (its animated parts at their targets; the painting thread eases them).
fn view(e: Entry, s: &Snap) -> RowView {
    let id = e.id();
    let star = id.as_ref().is_some_and(|id| s.favorites.contains(id));
    let flash = id
        .as_ref()
        .and_then(|id| s.flash.get(id))
        .map_or(0.0, |age| (1.0 - age / 0.5).max(0.0));
    let mut v = RowView {
        label: String::new(),
        value: String::new(),
        control: Control::Info,
        dim: false,
        pending: false,
        live: true,
        star,
        warn: false,
        knob: 0.0,
        fill: 0.0,
        flash,
        about: String::new(),
        notes: Vec::new(),
    };
    match e {
        Entry::Pref(p) => {
            let at = s.pref(p);
            let values = p.values();
            v.label = p.label().to_owned();
            v.value = values[at.min(values.len() - 1)].to_owned();
            v.about = p.about().to_owned();
            if p.switch() {
                v.knob = f32::from(u8::from(at == 0));
                v.control = Control::Switch;
            } else {
                let n = values.len();
                v.fill = at as f32 / (n - 1).max(1) as f32;
                v.control = Control::Choice {
                    n,
                    at,
                    slider: matches!(p, Pref::Scale | Pref::Opacity),
                };
            }
        }
        Entry::Act(a) => {
            v.label = a.label().to_owned();
            v.value = if s.armed == Some(a) { "Again?".to_owned() } else { a.button().to_owned() };
            v.about = a.about().to_owned();
            v.control = Control::Button;
        }
        Entry::Header(m) => super::mod_header_view(m, &mut v),
        Entry::Disk(row) => modpage::view(row, &s.mods, &mut v),
        Entry::Mod(cid) => super::mod_view(cid, &mut v),
    }
    v
}

/// The page's name while a search is on: what is searched for.
fn search_title(search: Option<&str>) -> Option<String> {
    match search? {
        "" => Some("Search".to_owned()),
        q => Some(format!("Search: {q}")),
    }
}

/// What a search says while it found nothing (or nothing is typed yet).
fn search_empty_text(q: &str) -> String {
    if q.trim().is_empty() {
        "Type to find a row on every page: letters and numbers, Backspace takes one back. Esc ends the search.".to_owned()
    } else {
        format!("No row on any page has \"{}\" in its name. Backspace to change it, Esc to end the search.", q.trim())
    }
}

/// The footer's hints with the search's: while one is on, the keys it
/// leaves (a letter is the search's); else the key that starts one, last,
/// on the keyboard's hints.
fn search_hints(searching: bool, from_pad: bool, mut hints: Vec<Hint>) -> Vec<Hint> {
    let key = |t: &str| Cap::Key(t.to_owned());
    if searching && !from_pad {
        return vec![
            Hint { keys: vec![key("↑"), key("↓")], label: "Move".into() },
            Hint { keys: vec![key("←"), key("→")], label: "Change".into() },
            Hint { keys: vec![key("Esc")], label: "End search".into() },
        ];
    }
    if !from_pad {
        hints.push(Hint { keys: vec![key("/")], label: "Search".into() });
    }
    hints
}

/// What a page says while it has no rows.
fn empty_text(kind: TabKind) -> String {
    match kind {
        TabKind::Quick => {
            "Nothing pinned yet. Press F (Y on a controller) on any row to keep it here.".to_owned()
        }
        TabKind::Page(name) => format!(
            "No {} mods loaded yet. GG Mod's features come from mods: on the launcher's Mods page, Get Kerosene and Add GG Extras, then start the game. A mod adds rows here with set_page(\"{name}\") (docs/gg-engine.md).",
            name.to_lowercase()
        ),
        TabKind::Addons => "Mods that name pages of their own show them here.".to_owned(),
        TabKind::Mods => String::new(),
        TabKind::Settings => String::new(),
    }
}

fn painter(w: u32, h: u32, px: Vec<[u8; 4]>) -> overlay::Painter {
    let px = Arc::new(px);
    Arc::new(move |ow: u32, oh: u32| {
        let out = (u64::from(ow) << 32) | u64::from(oh);
        if OUTPUT.swap(out, Ordering::Relaxed) != out
            && let Some(t) = WORKER.get()
        {
            t.unpark();
        }
        Some((w, h, px.as_ref().clone()))
    })
}

/// The painting thread: forever, the menu's next picture when anything moved.
fn worker() {
    let mut glyphs: Option<paint::Cached<gdi::Gdi>> = None;
    let mut glyphs_failed = false;
    let mut base = None;
    let mut layout: super::LayoutMemo = None;
    let mut last: Option<Model> = None;
    let mut showing = false;
    let mut anim = Anim::default();
    // The rows as last read (page, menu version, mods version, when), and whether the prompts are PlayStation's.
    let mut cached: Option<((usize, u64, usize, Instant), Vec<Entry>, bool)> = None;
    loop {
        let began = Instant::now();
        let snap = lock().as_mut().map(|g| g.snapshot(began));
        let Some(snap) = snap else {
            std::thread::park_timeout(Duration::from_millis(500));
            continue;
        };
        if let Some(v) = &snap.save_last {
            // Here, not on the game's input thread: the file is written.
            gg_bridge::set_value(LAST_KEY, Some(v));
        }
        if !snap.open && snap.opening <= 0.0 {
            anim.last = None;
            if last.take().is_some() {
                // Closed: nothing left to point at.
                pointer::publish(1, None);
            }
            if showing {
                overlay::hide_gg_mod();
                showing = false;
            }
            std::thread::park_timeout(Duration::from_millis(500));
            continue;
        }
        if glyphs.is_none() && !glyphs_failed {
            match gdi::Gdi::new(larp_core::i18n::language().starts_with("zh")) {
                Some(g) => glyphs = Some(paint::Cached::new(g)),
                None => {
                    glyphs_failed = true;
                    tracing::warn!("gg mod: no GDI device context; the menu cannot be drawn");
                }
            }
        }
        let Some(g) = glyphs.as_mut() else {
            std::thread::park_timeout(Duration::from_millis(500));
            continue;
        };
        let out = OUTPUT.load(Ordering::Relaxed);
        let speed = snap.speed();

        // The rows: read again after a press, a change of a mod, or a quarter
        // of a second, not at every frame.
        let mods = api::CHANGES.load(Ordering::Relaxed);
        let fresh = cached.as_ref().is_some_and(|((tab, version, m, at), ..)| {
            *tab == snap.tab
                && *version == snap.version
                && *m == mods
                && began.saturating_duration_since(*at) < Duration::from_millis(250)
        });
        if !fresh {
            let list = match &snap.search {
                Some(q) => found(q, &snap.mods),
                None => listed(snap.tab, &snap.favorites, &snap.mods),
            };
            let ps = gg_bridge::rows(&["+prompts"])
                .pop()
                .flatten()
                .and_then(|r| r.index)
                == Some(2);
            cached = Some(((snap.tab, snap.version, mods, began), list, ps));
        }
        let Some((_, list, ps)) = cached.as_ref() else {
            continue;
        };
        let ps = *ps;
        let mut rows: Vec<RowView> = list.iter().map(|&e| view(e, &snap)).collect();
        let ids: Vec<String> = list
            .iter()
            .enumerate()
            .map(|(i, e)| match e {
                // A mod file's switch keeps its place by the file's name.
                Entry::Disk(modpage::Row::Mod(m)) => match snap.mods.mods.get(*m) {
                    Some(d) => format!("d:{}", d.file),
                    None => format!("#{i}"),
                },
                _ => e.id().unwrap_or_else(|| format!("#{i}")),
            })
            .collect();
        let sel = skip_headers(list, snap.sel);
        let lay = super::layout_of(
            &mut layout,
            out,
            snap.pref(Pref::Scale),
            false,
            Theme::Mod,
            TABS.iter().map(|t| t.label),
            g,
        );
        let shown_rows = lay.visible_rows() as f32;

        // Ease what moves.
        let dt = anim
            .last
            .map_or(0.0, |t| began.saturating_duration_since(t).as_secs_f32().min(0.1));
        anim.last = Some(began);
        let tau = |base: f32| base * speed;
        let mut moving = false;
        // A search's finds are a page of their own: the highlight starts on them.
        let page = if snap.search.is_some() { TABS.len() } else { snap.tab };
        if anim.tab != Some(page) {
            let first = anim.tab.is_none();
            anim.tab = Some(page);
            anim.sel_at = sel as f32;
            anim.scroll = super::scroll_target(sel, rows.len(), shown_rows, anim.scroll.min(sel as f32));
            if first {
                anim.tab_at = snap.tab as f32;
            }
        }
        moving |= Anim::ease(&mut anim.tab_at, snap.tab as f32, dt, tau(0.06), 0.002);
        moving |= Anim::ease(&mut anim.sel_at, sel as f32, dt, tau(0.045), 0.002);
        let scroll_to = super::scroll_target(sel, rows.len(), shown_rows, anim.scroll);
        moving |= Anim::ease(&mut anim.scroll, scroll_to, dt, tau(0.06), 0.002);
        for (r, id) in rows.iter_mut().zip(&ids) {
            if r.control == Control::Switch {
                let v = anim.knobs.entry(id.clone()).or_insert(r.knob);
                moving |= Anim::ease(v, r.knob, dt, tau(0.04), 0.004);
                r.knob = *v;
            }
            if let Control::Choice { .. } = r.control {
                let v = anim.fills.entry(id.clone()).or_insert(r.fill);
                moving |= Anim::ease(v, r.fill, dt, tau(0.05), 0.003);
                r.fill = *v;
            }
            moving |= r.flash > 0.0;
        }
        let shift_for = 0.2 * speed;
        let shift = if shift_for > 0.0 && snap.tab_age < shift_for {
            moving = true;
            let t = snap.tab_age / shift_for;
            snap.tab_dir * (1.0 - t) * (1.0 - t) * (1.0 - t)
        } else {
            0.0
        };
        moving |= snap.opening > 0.0 && snap.opening < 1.0;
        moving |= snap.toasts.iter().any(|t| t.shown < 1.0);

        let tab = &TABS[snap.tab];
        let controls = rows.iter().filter(|r| r.control != Control::Header).count();
        let count = match tab.kind {
            _ if snap.search.is_some() => format!("{} found", rows.len()),
            TabKind::Quick => format!("{} pinned", rows.len()),
            TabKind::Settings => format!("{controls} settings"),
            TabKind::Mods => modpage::count_text(&snap.mods),
            TabKind::Page(_) | TabKind::Addons => {
                if controls == 1 {
                    "1 control".to_owned()
                } else {
                    format!("{controls} controls")
                }
            }
        };
        let empty = rows.is_empty().then(|| match (&snap.search, tab.kind) {
            (Some(q), _) => search_empty_text(q),
            (None, TabKind::Mods) => modpage::empty_text(&snap.mods),
            (None, kind) => empty_text(kind),
        });
        let fps = super::fps();
        let close = KEYS[snap.pref(Pref::Key).min(KEYS.len() - 1)].0;
        let mut footer = if snap.pref(Pref::Hints) == 0 {
            search_hints(snap.search.is_some(), snap.from_pad, super::key_hints(snap.from_pad, ps, close))
        } else {
            Vec::new()
        };
        let page_hint = super::take_page_hint(&mut footer);
        let model = Model {
            theme: Theme::Mod,
            lay,
            accent: ACCENT,
            opacity: tabs::opacity(snap.pref(Pref::Opacity)),
            side: snap.side(),
            open: snap.opening,
            tabs: TABS
                .iter()
                .map(|t| TabView {
                    icon: t.icon,
                    letter: t.letter,
                    label: t.label.to_owned(),
                    about: t.about.to_owned(),
                })
                .collect(),
            tab: snap.tab,
            tab_at: anim.tab_at,
            shift,
            title: search_title(snap.search.as_deref()).unwrap_or_else(|| tab.label.to_owned()),
            count,
            rows,
            sel,
            hover_row: match snap.hover {
                Some(Hit::Row(i)) => Some(i),
                _ => None,
            },
            hover_tab: match snap.hover {
                Some(Hit::Tab(t)) => Some(t),
                _ => None,
            },
            sel_at: anim.sel_at,
            scroll: anim.scroll,
            chips: (snap.pref(Pref::Stats) == 0).then(|| Chips {
                fps: (fps > 0.0).then(|| fps.round() as u32),
                gpu: overlay::perf::gpu_busy().map(|b| b.round().clamp(0.0, 100.0) as u32),
            }),
            card: None,
            empty,
            page_hint,
            hints: footer,
            motion: speed > 0.0,
            toasts: snap.toasts.clone(),
            version: format!("v{}", env!("CARGO_PKG_VERSION")),
        };
        if last.as_ref() != Some(&model) || !showing {
            let (w, h, px) = paint::paint(&model, g, &mut base);
            let side = match model.side {
                0 => GgSide::Left,
                1 => GgSide::Right,
                _ => GgSide::Middle,
            };
            overlay::show_gg_mod(painter(w, h, px), side);
            pointer::publish(1, Some(super::hits_of(&model, (w, h), out, side, g)));
            last = Some(model);
            showing = true;
        }
        super::pause(began, moving, Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F9: u8 = 0x78;

    #[test]
    fn the_menu_opens_and_closes_on_f9_and_the_title_gets_nothing_meanwhile() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        assert!(!g.poll(0, 0, &[], now), "closed: the title gets the poll");
        assert!(g.poll(0, 0, &[F9], now), "F9 down opens");
        assert!(g.open);
        assert!(g.poll(0, 0, &[F9], now), "held: nothing more");
        assert!(g.open);
        assert!(g.poll(0, 0, &[], now), "open: the title gets nothing");
        assert!(g.poll(0, 0, &[F9], now), "F9 again closes");
        assert!(!g.open);
        // The key that closed it is swallowed until it is up.
        assert!(g.poll(0, 0, &[F9], now));
        assert!(!g.poll(0, 0, &[], now));
    }

    #[test]
    fn rb_and_d_pad_down_together_open_it_unless_switched_off() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        assert!(!g.poll(0, RB, &[], now), "the bumper alone is the game's");
        assert!(g.poll(0, RB | DPAD_DOWN, &[], now));
        assert!(g.open);
        let mut off = Gm::new(now);
        off.prefs[Pref::Chord as usize] = 1;
        assert!(!off.poll(0, RB | DPAD_DOWN, &[], now));
        assert!(!off.open);
    }

    #[test]
    fn giving_way_to_the_gg_engine_turns_back_the_page_rb_turned() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        let tab = g.tab;
        g.poll(settings::NEXT_PAGE, RB, &[], now);
        assert_ne!(g.tab, tab);
        // RB + d-pad up opens the GG Engine, which closes this menu.
        g.give_way(now);
        assert!(!g.open);
        assert_eq!(g.tab, tab);
        // A page turned for good (RB let go) stays turned.
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        g.poll(settings::NEXT_PAGE, RB, &[], now);
        g.poll(0, 0, &[], now);
        g.give_way(now);
        assert_eq!(g.tab, (tab + 1) % TABS.len());
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn closing_with_the_chord_undoes_the_page_its_bumper_turned() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        let tab = g.tab;
        // The bumper turns the page; d-pad down with it closes, on the page it started from.
        g.poll(settings::NEXT_PAGE, RB, &[], now);
        assert_eq!(g.tab, (tab + 1) % TABS.len());
        assert!(g.poll(settings::NEXT_PAGE | settings::DOWN, RB | DPAD_DOWN, &[], now));
        assert!(!g.open);
        assert_eq!(g.tab, tab);
        // A bumper let go is a page turned for good.
        let mut g = Gm::new(now);
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        g.poll(settings::NEXT_PAGE, RB, &[], now);
        g.poll(0, 0, &[], now);
        g.poll(0, 0, &[F9], now);
        assert!(!g.open);
        assert_eq!(g.tab, (tab + 1) % TABS.len());
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn pages_turn_both_ways_and_wrap() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        g.poll(settings::PREV_PAGE, 0, &[], now);
        assert_eq!(g.tab, TABS.len() - 1);
        g.poll(0, 0, &[], now);
        g.poll(settings::NEXT_PAGE, 0, &[], now);
        assert_eq!(g.tab, 0);
        g.poll(0, 0, &[], now);
        g.poll(settings::BACK, 0, &[], now);
        assert!(!g.open, "Escape / B closes");
    }

    #[test]
    fn its_keys_are_none_larp_or_the_gg_engine_keeps() {
        let taken: Vec<u8> = super::super::tabs::KEYS
            .iter()
            .map(|k| k.1)
            .chain([larp_gpu::overlay::perf::KEY_VK, larp_core::freezeclip::KEY_VK, 0x74, 0x75, 0x76, 0x77, 0x79, 0x7A])
            .collect();
        for (name, vk) in KEYS {
            assert!(!taken.contains(&vk), "{name} is taken");
        }
        assert_eq!(KEYS[Pref::Key.default()].0, "F9");
    }

    #[test]
    fn preferences_store_and_read_back_their_values() {
        for p in PREFS {
            assert!(p.default() < p.values().len());
            for i in 0..p.values().len() {
                assert_eq!(p.parse(&p.stored(i)), Some(i), "{p:?} {i}");
            }
            assert!(p.key().starts_with("ggmod_"), "kept apart from the GG Engine's");
        }
        assert_eq!(Pref::Key.parse("DELETE"), Some(1));
        assert!(Pref::Chord.switch() && !Pref::Side.switch());
    }

    #[test]
    fn the_tabs_cover_every_page_a_mod_can_name() {
        for p in api::PAGES {
            assert!(
                TABS.iter().any(|t| t.kind == TabKind::Page(p)),
                "{p} has no tab"
            );
        }
        assert!(TABS.iter().any(|t| t.kind == TabKind::Addons));
    }

    #[test]
    fn a_mods_paged_controls_list_on_their_page_and_unknown_pages_under_addons() {
        let m = api::register_mod("modmenu test mod", "1", "", "");
        let m2 = api::register_mod("modmenu test mod two", "1", "", "");
        assert!(api::set_page(m, "teleport"));
        let tp = api::add_for_test(m, "Waypoint");
        assert!(api::set_page(m, "Secret Stuff"));
        let own = api::add_for_test(m, "Gadget");
        assert!(api::set_page(m2, "Teleport"));
        let tp2 = api::add_for_test(m2, "Sky");
        let teleport = TABS.iter().position(|t| t.kind == TabKind::Page("Teleport")).unwrap();
        let list = listed(teleport, &[], &Listing::default());
        assert!(list.contains(&Entry::Mod(tp)));
        assert!(list.contains(&Entry::Mod(tp2)));
        assert!(!list.contains(&Entry::Mod(own)));
        // Two mods share the page: each under its name.
        let at = list.iter().position(|e| *e == Entry::Mod(tp)).unwrap();
        assert!(list[..at].contains(&Entry::Header(m as usize)));
        let addons = TABS.iter().position(|t| t.kind == TabKind::Addons).unwrap();
        let list = listed(addons, &[], &Listing::default());
        assert!(list.contains(&Entry::Mod(own)));
        assert!(list.contains(&Entry::Header(m as usize)));
        // Pinned to Quick and found again by its id.
        let id = Entry::Mod(tp).id().unwrap();
        assert_eq!(Entry::from_id(&id), Some(Entry::Mod(tp)));
        assert_eq!(listed(0, &[id], &Listing::default()), vec![Entry::Mod(tp)]);
    }

    #[test]
    fn ids_round_trip_and_headings_are_skipped() {
        for e in [Entry::Pref(Pref::Side), Entry::Act(Act::ResetPrefs)] {
            assert_eq!(Entry::from_id(&e.id().unwrap()), Some(e));
        }
        assert_eq!(Entry::Header(0).id(), None);
        let list = [Entry::Header(0), Entry::Mod(1), Entry::Header(2), Entry::Mod(3)];
        assert_eq!(skip_headers(&list, 0), 1);
        assert_eq!(skip_headers(&list, 2), 3);
    }

    fn mods_tab() -> usize {
        TABS.iter().position(|t| t.kind == TabKind::Mods).unwrap()
    }

    fn two_mods() -> Arc<Listing> {
        let disk = |file: &str, on: bool| modpage::DiskMod {
            file: file.into(),
            on,
            pending: None,
            name: None,
            trial: None,
            caution: None,
        };
        Arc::new(Listing {
            mods: vec![disk("A.asi", true), disk("B.asi", false)],
            extras: vec![modpage::Extra { rel: "E.asi".into(), queued: false }],
            read: true,
        })
    }

    #[test]
    fn the_mods_page_is_read_when_it_comes_into_view_and_not_otherwise() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.open_menu(now);
        assert!(g.jobs.is_empty(), "Quick shows: the disk is left alone");
        g.tab = mods_tab() - 1;
        g.act(settings::NEXT_PAGE, now);
        assert_eq!(g.tab, mods_tab());
        assert_eq!(g.jobs, vec![Job::Scan]);
        g.act(settings::DOWN, now);
        g.act(settings::UP, now);
        assert_eq!(g.jobs, vec![Job::Scan], "moving on the page reads nothing");
        g.jobs.clear();
        g.act(settings::NEXT_PAGE, now);
        assert!(g.jobs.is_empty());
        // Opened again on the page it was left on.
        g.tab = mods_tab();
        g.close(now, false);
        g.open_menu(now);
        assert_eq!(g.jobs, vec![Job::Scan]);
    }

    #[test]
    fn a_press_on_a_mod_only_asks_the_file_thread_and_its_answer_is_shown() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.tab = mods_tab();
        g.mods = two_mods();
        // The heading is passed over: the first mod is chosen.
        g.act(settings::CONFIRM, now);
        assert_eq!(g.jobs, vec![Job::Flip { file: "A.asi".into(), on_now: true }]);
        g.act(settings::CONFIRM, now);
        assert_eq!(g.jobs.len(), 1, "the same press is not asked twice before it is given over");
        g.jobs.clear();
        // Right on a mod that is on asks for nothing; pinning a file's row is refused.
        g.act(settings::RIGHT, now);
        assert!(g.jobs.is_empty());
        g.act(settings::RESET_ALL, now);
        assert!(g.favorites.is_empty());
        // Down twice: B, then past the heading to the extra.
        g.act(settings::DOWN, now);
        g.act(settings::DOWN, now);
        g.act(settings::CONFIRM, now);
        assert_eq!(g.jobs, vec![Job::FlipAdd { rel: "E.asi".into() }]);
        // The answer: the page as the disk has it, and the line that says when.
        let toasts = g.toasts.len();
        let version = g.version;
        let mut after = (*two_mods()).clone();
        after.mods[0].pending = Some(false);
        g.files_done(Arc::new(after.clone()), Some(("A.asi turns off at the next start".into(), ToastKind::Later)), now);
        assert_eq!(*g.mods, after);
        assert_eq!(g.toasts.len(), toasts + 1);
        assert!(g.version > version, "the painting thread reads the rows again");
        let snap = g.snapshot(now);
        let v = view(Entry::Disk(modpage::Row::Mod(0)), &snap);
        assert!(v.pending && !v.live);
        assert_eq!(v.knob, 0.0);
        // A failure is shown even with notices switched off.
        g.prefs[Pref::Toasts as usize] = 1;
        let toasts = g.toasts.len();
        g.files_done(two_mods(), Some(("Not noted".into(), ToastKind::Warn)), now);
        assert_eq!(g.toasts.len(), toasts + 1);
        assert_eq!(*g.mods, *two_mods(), "and the page shows what is on the disk");
    }

    #[test]
    fn the_mods_pages_rows_are_its_files_under_headings_that_are_never_chosen() {
        let list = listed(mods_tab(), &[], &two_mods());
        assert_eq!(list.len(), 5);
        assert!(list[0].heading() && list[3].heading());
        assert_eq!(skip_headers(&list, 0), 1);
        assert_eq!(skip_headers(&list, 3), 4);
        assert!(list.iter().all(|e| e.id().is_none()), "a file's row is not pinned");
        assert!(listed(mods_tab(), &[], &Listing::default()).is_empty());
    }

    #[test]
    fn a_click_on_the_mods_page_turns_to_it_reads_the_disk_and_a_heading_takes_no_click() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.open_menu(now);
        assert!(g.click(Hit::Tab(mods_tab()), now));
        assert_eq!(g.jobs, vec![Job::Scan], "the page came into view");
        g.jobs.clear();
        g.mods = two_mods();
        assert!(!g.click(Hit::Row(0), now), "a heading");
        assert!(g.jobs.is_empty());
        assert!(g.click(Hit::Row(2), now));
        assert_eq!(g.jobs, vec![Job::Flip { file: "B.asi".into(), on_now: false }]);
        assert!(!g.click(Hit::Outside, now));
        assert!(g.open);
        // The wheel passes the heading between the files and the extras.
        g.sel[mods_tab()] = 2;
        assert!(g.wheel(-120));
        assert_eq!(g.sel[mods_tab()], 4);
        assert!(!g.wheel(-120), "the end");
        assert!(g.wheel(120 * 5));
        assert_eq!(g.sel[mods_tab()], 1, "the top row under its heading");
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn the_settings_rows_take_a_click_and_the_gg_engine_row_hands_over() {
        // Its changes go to the menu's file: none is installed meanwhile.
        let _globals = crate::settings::test_globals();
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.open_menu(now);
        let t = TABS.iter().position(|t| t.kind == TabKind::Settings).unwrap();
        assert!(g.click(Hit::Tab(t), now));
        let side = SETTINGS.iter().position(|e| *e == Entry::Pref(Pref::Side)).unwrap();
        assert!(g.click(Hit::Row(side), now));
        assert_eq!(g.pref(Pref::Side), 1);
        let engine = SETTINGS.iter().position(|e| *e == Entry::Act(Act::OpenEngine)).unwrap();
        assert!(g.click(Hit::Row(engine), now));
        assert!(g.want_engine && !g.open);
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn it_reopens_at_the_next_start_on_the_page_and_row_it_was_closed_on() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.open_menu(now);
        let teleport = TABS.iter().position(|t| t.label == "Teleport").unwrap();
        g.turn_to(teleport, now);
        g.sel[teleport] = 2;
        g.close(now, true);
        assert_eq!(g.snapshot(now).save_last.as_deref(), Some("Teleport/2"));
        assert_eq!(g.snapshot(now).save_last, None);
        let mut next = Gm::new(now);
        next.restore_last("Teleport/2");
        next.open_menu(now);
        assert_eq!((next.tab, next.sel[teleport]), (teleport, 2));
        // Kept apart from the GG Engine's: its own key, its own page names.
        assert_ne!(LAST_KEY, super::super::LAST_KEY);
        let mut other = Gm::new(now);
        other.restore_last("Performance/3");
        assert_eq!(other.tab, 0, "an F11 page is no page here");
        OPEN.store(false, Ordering::Relaxed);
    }

    const SLASH: u8 = 0xBF;

    /// One press of each key, as the polls see it: down (with the menu's
    /// action it holds), then up.
    fn press_keys(g: &mut Gm, keys: &[(u8, u32)], now: Instant) {
        for &(vk, held) in keys {
            g.poll(held, 0, &[vk], now);
            g.poll(0, 0, &[], now);
        }
    }

    #[test]
    fn typed_keys_make_the_search_and_backspace_takes_one_back() {
        let mut q = String::new();
        assert!(search_typed(&mut q, b"DOCK"));
        assert_eq!(q, "dock");
        assert!(search_typed(&mut q, &[0x20, 0x20, 0x61, 0x32]));
        assert_eq!(q, "dock 12", "one space between words; the number pad's digits too");
        assert!(search_typed(&mut q, &[0x08, 0x08]));
        assert_eq!(q, "dock ");
        assert!(!search_typed(&mut q, &[0x10, 0x26, 0x0D, SLASH]), "Shift, arrows, Enter, / type nothing");
        let mut empty = String::new();
        assert!(!search_typed(&mut empty, &[0x20, 0x08]), "no space first, nothing to take back");
        let mut long = String::new();
        search_typed(&mut long, &[0x41; 40]);
        assert_eq!(long.chars().count(), SEARCH_MAX);
    }

    #[test]
    fn a_search_finds_rows_on_every_page_by_each_word_and_never_a_heading() {
        let m = api::register_mod("search test mod", "1", "", "");
        assert!(api::set_page(m, "Vehicle"));
        let fix = api::add_for_test(m, "Zqx fix the car");
        assert!(api::set_page(m, "Fun"));
        let moon = api::add_for_test(m, "Zqx moon gravity");
        let none = Listing::default();
        assert_eq!(found("zqx", &none), vec![Entry::Mod(fix), Entry::Mod(moon)]);
        assert_eq!(found("ZQX  GRAVITY", &none), vec![Entry::Mod(moon)]);
        assert_eq!(found("dock", &none), vec![Entry::Pref(Pref::Side)], "the Settings page too");
        assert!(found("", &none).is_empty() && found("   ", &none).is_empty());
        assert!(found("zqx nowhere", &none).is_empty());
        // Pinned to Quick, a row is still found once.
        let mut g = Gm::new(Instant::now());
        g.favorites.push(Entry::Mod(moon).id().unwrap());
        g.search = Some("zqx moon".into());
        assert_eq!(g.shown(), vec![Entry::Mod(moon)]);
        // The Mods page's files by their names; its headings never.
        let files = found("asi", &two_mods());
        assert_eq!(
            files,
            vec![Entry::Disk(modpage::Row::Mod(0)), Entry::Disk(modpage::Row::Mod(1)), Entry::Disk(modpage::Row::Extra(0))]
        );
    }

    #[test]
    fn slash_starts_a_search_letters_fill_it_enter_presses_a_find_and_esc_ends_it() {
        // A press below goes to the menu's file: none is installed meanwhile.
        let _globals = crate::settings::test_globals();
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        let tab = g.tab;
        press_keys(&mut g, &[(SLASH, 0)], now);
        assert_eq!(g.search.as_deref(), Some(""));
        assert!(g.shown().is_empty(), "nothing typed, nothing shown");
        // F, E and Space are letters now: nothing pinned, no page turned, nothing reset.
        press_keys(&mut g, &[(0x46, settings::RESET_ALL), (0x45, settings::NEXT_PAGE), (0x20, settings::RESET)], now);
        assert_eq!(g.search.as_deref(), Some("fe "));
        assert_eq!(g.tab, tab);
        assert!(g.favorites.is_empty());
        press_keys(&mut g, &[(0x08, 0), (0x08, 0), (0x08, 0)], now);
        assert_eq!(g.search.as_deref(), Some(""));
        press_keys(&mut g, &[(0x44, 0), (0x4F, 0), (0x43, 0), (0x4B, 0)], now);
        assert_eq!(g.search.as_deref(), Some("dock"));
        assert_eq!(g.shown(), vec![Entry::Pref(Pref::Side)]);
        assert_eq!(g.snapshot(now).sel, 0);
        // Enter presses what it found, as on its own page.
        press_keys(&mut g, &[(0x0D, settings::CONFIRM)], now);
        assert_eq!(g.pref(Pref::Side), 1);
        // Esc ends the search, the menu stays open on its page; a second closes it.
        press_keys(&mut g, &[(0x1B, settings::BACK)], now);
        assert!(g.search.is_none() && g.open);
        assert_eq!(g.tab, tab);
        press_keys(&mut g, &[(0x1B, settings::BACK)], now);
        assert!(!g.open);
        // Closing ends a search too. F3 starts none: it is Kerosene's menu key.
        g.poll(0, 0, &[F9], now);
        g.poll(0, 0, &[], now);
        press_keys(&mut g, &[(0x72, 0), (0x5A, 0)], now);
        assert!(g.search.is_none());
        press_keys(&mut g, &[(0xBF, 0), (0x5A, 0)], now);
        assert_eq!(g.search.as_deref(), Some("z"));
        g.close(now, false);
        assert!(g.search.is_none());
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn a_page_name_clicked_ends_a_search() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        g.open_menu(now);
        g.search = Some("x".into());
        assert!(g.click(Hit::Tab(0), now), "its own page: the search ends");
        assert!(g.search.is_none());
        OPEN.store(false, Ordering::Relaxed);
    }

    #[test]
    fn the_search_shows_its_words_and_keys_and_the_keyboard_hints_offer_it() {
        assert_eq!(search_title(None), None);
        assert_eq!(search_title(Some("")).as_deref(), Some("Search"));
        assert_eq!(search_title(Some("fly")).as_deref(), Some("Search: fly"));
        assert!(search_empty_text("").contains("Esc ends the search"));
        assert!(search_empty_text("fly ").contains("\"fly\""));
        let keys = super::super::key_hints(false, false, "F9");
        let n = keys.len();
        let on = search_hints(false, false, keys.clone());
        assert_eq!(on.len(), n + 1);
        assert_eq!(on.last().map(|h| h.label.as_str()), Some("Search"));
        let searching = search_hints(true, false, keys);
        assert_eq!(searching.last().map(|h| h.label.as_str()), Some("End search"));
        assert!(searching.iter().all(|h| h.label != "Pin" && h.label != super::super::PAGE_HINT));
        // A controller's hints are its own: the search is the keyboard's.
        let pad = super::super::key_hints(true, false, "F9");
        assert_eq!(search_hints(false, true, pad.clone()), pad);
    }

    #[test]
    fn its_side_preference_docks_right_first() {
        let now = Instant::now();
        let mut g = Gm::new(now);
        assert_eq!(g.snapshot(now).side(), 1);
        g.prefs[Pref::Side as usize] = 1;
        assert_eq!(g.snapshot(now).side(), 0);
    }
}
