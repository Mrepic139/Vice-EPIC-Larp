//! The `map` key of `controls.ini` opens the map whatever the title's own
//! Controller setting gives the View button to. View opens the map only while
//! that setting says Map; with the other choice the key reached the title and
//! no map came. So the key presses View first, and where that opens nothing it
//! goes the way that is always there: the pause menu, which opens on its Map
//! row, and A. Once View has failed, the key takes the pause menu at once for
//! the rest of the run.
//!
//! It needs the pause menu's state (build 1.0.2.1); without it the key
//! presses View and nothing more.

use super::{A, MENU, VIEW};
use crate::mousehook::HudMenuState;

/// `map_open` in `controls.ini`: how the map key opens the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Way {
    /// View, and the pause menu where View opens nothing.
    #[default]
    Auto,
    /// View only.
    View,
    /// The pause menu at once, with no View press.
    Menu,
}

impl Way {
    pub(super) fn parse(text: Option<&str>) -> Self {
        match text.map(|t| t.trim().to_ascii_lowercase()).as_deref() {
            Some("view") => Self::View,
            Some("menu" | "pause") => Self::Menu,
            _ => Self::Auto,
        }
    }
}

/// What the key sees at one poll.
#[derive(Clone, Copy)]
pub(super) struct Seen {
    /// The map key is held.
    pub key: bool,
    /// The pad buttons the keys press now, the map key's View included.
    pub buttons: u32,
    pub menu: HudMenuState,
    /// The world map is open and takes input.
    pub map_open: bool,
    pub way: Way,
}

/// What the pad shows at one poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// What the keys press.
    Keys,
    /// What the keys press less View: the key's press is spent.
    NoView,
    /// These buttons alone, with the sticks and triggers at rest: a walking
    /// key held meanwhile would move the pause menu off its Map row.
    Only(u32),
}

/// A press the title's frame is sure to read.
const PRESS: u64 = 120_000;
/// How long View may take to open something. Longer than a busy scene's
/// hitch, which is when the title reads a press late.
const VIEW_WAIT: u64 = 1_000_000;
/// How long the pause menu may take to come up after its press.
const MENU_WAIT: u64 = 2_500_000;
/// The pause menu fades in before it takes A.
const SETTLE: u64 = 450_000;
/// How long the map may take after A before A is pressed once more.
const MAP_WAIT: u64 = 2_500_000;
/// No poll for this long (F10 or a load owned the input): start over, so an
/// old press never opens a menu now.
const GAP: u64 = 250_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum At {
    #[default]
    Idle,
    /// View was pressed; does anything open?
    View { since: u64 },
    /// Menu was pressed; the pause menu is on its way.
    Menu { since: u64 },
    /// The pause menu is up on its Map row.
    Row { since: u64, again: bool },
}

#[derive(Default)]
pub(super) struct MapKey {
    at: At,
    /// The map key and the other buttons at the last poll.
    key: bool,
    buttons: u32,
    polled: u64,
    /// The press held now was used up.
    spent: bool,
    /// View opened nothing in this run.
    view_fails: bool,
}

impl MapKey {
    /// One poll at `now` (microseconds).
    pub(super) fn poll(&mut self, seen: Seen, now: u64) -> Shows {
        if now.saturating_sub(self.polled) > GAP {
            self.at = At::Idle;
        }
        self.polled = now;
        let held = std::mem::replace(&mut self.key, seen.key);
        let pressed = seen.key && !held;
        let others = seen.buttons & !VIEW;
        let other_pressed = others & !std::mem::replace(&mut self.buttons, others) != 0;
        if !seen.key {
            self.spent = false;
        }
        // Another button is the player's own: the key leaves the pad to them.
        if other_pressed {
            self.at = At::Idle;
        }
        self.at = match self.at {
            At::Idle if pressed && !seen.map_open && seen.menu == HudMenuState::Closed => match seen.way {
                Way::View => At::Idle,
                Way::Auto if !self.view_fails => At::View { since: now },
                Way::Auto | Way::Menu => self.open_menu(now),
            },
            At::View { since } => {
                if seen.map_open || seen.menu != HudMenuState::Closed {
                    At::Idle
                } else if !seen.key && now.saturating_sub(since) >= VIEW_WAIT {
                    self.view_fails = true;
                    tracing::info!(
                        "map key: View opened no map (the game's Controller setting gives it another action): through the pause menu from now on"
                    );
                    self.open_menu(now)
                } else {
                    self.at
                }
            }
            At::Menu { since } => {
                if seen.map_open || now.saturating_sub(since) >= MENU_WAIT {
                    At::Idle
                } else if seen.menu == HudMenuState::Open {
                    At::Row { since: now, again: false }
                } else {
                    self.at
                }
            }
            At::Row { since, again } => {
                if seen.map_open || seen.menu != HudMenuState::Open {
                    At::Idle
                } else if now.saturating_sub(since) >= SETTLE + PRESS + MAP_WAIT {
                    if again { At::Idle } else { At::Row { since: now, again: true } }
                } else {
                    self.at
                }
            }
            idle => idle,
        };
        match self.at {
            At::Menu { since } => Shows::Only(if now.saturating_sub(since) < PRESS { MENU } else { 0 }),
            At::Row { since, .. } => {
                let into = now.saturating_sub(since);
                Shows::Only(if (SETTLE..SETTLE + PRESS).contains(&into) { A } else { 0 })
            }
            _ if self.spent => Shows::NoView,
            _ => Shows::Keys,
        }
    }

    fn open_menu(&mut self, now: u64) -> At {
        self.spent = self.key;
        At::Menu { since: now }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::gameinput::{B, X};
    use HudMenuState::{Closed, Open, Unavailable, Unknown};

    const STEP: u64 = 8_000;

    /// A title with a View button that opens the map or does not, polled
    /// every 8 ms, and what the key made its pad press.
    struct Title {
        key: MapKey,
        now: u64,
        way: Way,
        view_opens: bool,
        menu: HudMenuState,
        map_open: bool,
        /// Rising edges seen on the pad, in order.
        pressed: Vec<u32>,
        pad: u32,
        menu_at: Option<u64>,
        map_at: Option<u64>,
        takes_a: bool,
    }

    impl Title {
        fn new(way: Way, view_opens: bool) -> Self {
            Title {
                key: MapKey::default(),
                now: 1_000_000,
                way,
                view_opens,
                menu: Closed,
                map_open: false,
                pressed: Vec::new(),
                pad: 0,
                menu_at: None,
                map_at: None,
                takes_a: true,
            }
        }

        fn run(&mut self, ms: u64, held: bool, other: u32) -> Shows {
            let end = self.now + ms * 1000;
            let mut shows = Shows::Keys;
            while self.now < end {
                self.now += STEP;
                if self.menu_at.is_some_and(|t| self.now >= t) {
                    self.menu = Open;
                    self.menu_at = None;
                }
                if self.map_at.is_some_and(|t| self.now >= t) {
                    self.map_open = true;
                    self.map_at = None;
                }
                let buttons = if held { VIEW } else { 0 } | other;
                shows = self.key.poll(
                    Seen { key: held, buttons, menu: self.menu, map_open: self.map_open, way: self.way },
                    self.now,
                );
                let pad = match shows {
                    Shows::Keys => buttons,
                    Shows::NoView => buttons & !VIEW,
                    Shows::Only(b) => b,
                };
                let rising = pad & !self.pad;
                self.pad = pad;
                if rising != 0 {
                    self.pressed.push(rising);
                }
                if rising & VIEW != 0 && self.view_opens {
                    self.menu = Open;
                    self.map_open = true;
                }
                if rising & MENU != 0 && self.menu == Closed {
                    self.menu_at = Some(self.now + 200_000);
                }
                if rising & A != 0 && self.menu == Open && self.takes_a {
                    self.map_at = Some(self.now + 300_000);
                }
            }
            shows
        }

        fn leave(&mut self) {
            self.run(200, false, 0);
            (self.menu, self.map_open) = (Closed, false);
            self.run(200, false, 0);
            self.pressed.clear();
        }
    }

    #[test]
    fn view_alone_where_view_opens_the_map() {
        let mut t = Title::new(Way::Auto, true);
        t.run(80, true, 0);
        t.run(5000, false, 0);
        assert!(t.map_open);
        assert_eq!(t.pressed, [VIEW]);
    }

    /// The report: M reached the title as View and no map opened.
    #[test]
    fn the_pause_menu_opens_the_map_where_view_does_not() {
        let mut t = Title::new(Way::Auto, false);
        t.run(80, true, 0);
        t.run(5000, false, 0);
        assert!(t.map_open, "{:x?}", t.pressed);
        assert_eq!(t.pressed, [VIEW, MENU, A]);

        // View failed once: no second camera change, and no wait for it.
        t.leave();
        t.run(80, true, 0);
        t.run(1500, false, 0);
        assert!(t.map_open);
        assert_eq!(t.pressed, [MENU, A]);
    }

    #[test]
    fn a_key_held_long_opens_the_map_once_and_leaks_no_view() {
        let mut t = Title::new(Way::Menu, false);
        t.run(4000, true, 0);
        assert!(t.map_open);
        assert_eq!(t.pressed, [MENU, A]);
        t.run(100, false, 0);
        assert_eq!(t.pressed, [MENU, A]);
    }

    #[test]
    fn the_ways_parse_and_view_never_takes_the_pause_menu() {
        for (text, way) in [
            (None, Way::Auto),
            (Some("auto"), Way::Auto),
            (Some("what"), Way::Auto),
            (Some(" View "), Way::View),
            (Some("menu"), Way::Menu),
            (Some("pause"), Way::Menu),
        ] {
            assert_eq!(Way::parse(text), way, "{text:?}");
        }
        let mut t = Title::new(Way::View, false);
        t.run(80, true, 0);
        t.run(5000, false, 0);
        assert_eq!(t.pressed, [VIEW]);
    }

    /// In a menu, on the map, with no player in the world or on another
    /// build, the key is the View press it always was.
    #[test]
    fn outside_play_the_key_is_view() {
        for (menu, map_open) in [(Open, false), (Open, true), (Unknown, false), (Unavailable, false)] {
            let mut t = Title::new(Way::Menu, false);
            (t.menu, t.map_open) = (menu, map_open);
            t.run(80, true, 0);
            t.run(5000, false, 0);
            assert_eq!(t.pressed, [VIEW], "{menu:?} {map_open}");
        }
    }

    #[test]
    fn a_walking_key_never_moves_the_menu_and_another_button_takes_the_pad_back() {
        let mut t = Title::new(Way::Menu, false);
        t.takes_a = false;
        t.run(80, true, 0);
        assert_eq!(t.run(400, false, 0), Shows::Only(0));
        // Backspace: the player leaves the menu themself, and no A follows.
        assert_eq!(t.run(80, false, B), Shows::Keys);
        t.run(6000, false, 0);
        assert_eq!(t.pressed, [MENU, B]);
    }

    #[test]
    fn a_button_held_before_the_key_does_not_end_it() {
        let mut t = Title::new(Way::Menu, false);
        t.run(80, false, X);
        t.run(80, true, X);
        t.run(3000, false, X);
        assert!(t.map_open, "{:x?}", t.pressed);
    }

    /// A menu that takes A only later gets it once more, and never a third.
    #[test]
    fn a_is_pressed_at_most_twice() {
        let mut t = Title::new(Way::Menu, false);
        t.takes_a = false;
        t.run(80, true, 0);
        t.run(20_000, false, 0);
        assert_eq!(t.pressed, [MENU, A, A]);
        assert_eq!(t.run(80, false, 0), Shows::Keys);
    }

    /// F10 opened right after the key: nothing is pressed when it closes.
    #[test]
    fn a_press_from_before_a_gap_opens_nothing_after_it() {
        let mut t = Title::new(Way::Auto, false);
        t.run(80, true, 0);
        t.run(100, false, 0);
        t.now += 5_000_000;
        t.run(3000, false, 0);
        assert_eq!(t.pressed, [VIEW]);
    }
}
