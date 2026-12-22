//! The launcher from the sofa: with an Xbox controller the D-pad (or the left
//! stick) moves from one thing to the next, A picks it, B goes back or lets
//! go, LB and RB turn the page and Menu starts the game. It is the keyboard's
//! own way about the window (its focus, Enter, Escape, F5), so whatever can
//! be reached with keys can be reached with the pad. Only while the window is
//! in front and no game runs: the game has the pad to itself. Nothing is set
//! up and nothing is kept.

use eframe::egui::{self, Align2, Id, Key, LayerId, Modifiers, Painter, Rect, pos2, vec2};

use super::glass::{bench, tokens::*};
use super::{App, Page, anim, glass};
use crate::pad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    fn key(self) -> Key {
        match self {
            Way::Up => Key::ArrowUp,
            Way::Down => Key::ArrowDown,
            Way::Left => Key::ArrowLeft,
            Way::Right => Key::ArrowRight,
        }
    }
}

/// What the window is asked to do, done in its next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// The focus goes to the next thing that way. Moved from here and not by
    /// an arrow key: a text box would keep that for itself, and egui's own
    /// pick of the next thing jumps about a page of rows.
    Move(Way),
    /// The focus goes to the page's own row in the sidebar.
    Home,
    /// The next page down the sidebar, or up it.
    Turn(i32),
    Play,
    /// Off the page that draws the pad.
    Leave,
}

/// One press as the window takes it: a key of its own, or an [`Act`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Key(Key),
    Act(Act),
}

const WAYS: [(u16, Way); 4] = [(pad::UP, Way::Up), (pad::DOWN, Way::Down), (pad::LEFT, Way::Left), (pad::RIGHT, Way::Right)];
/// A direction held: how long before it goes on by itself, and how often.
const FIRST: f64 = 0.42;
const AGAIN: f64 = 0.11;
/// One press of the pad that also comes as a key (Steam's desktop layout)
/// comes within this; and the keys it comes as.
const TWICE: f64 = 0.12;
const KEYS: [Key; 6] = [Key::Enter, Key::Escape, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight];
/// How long B is held to leave the page that draws the pad.
const LEAVE: f64 = 0.7;

/// The time side of it: a direction held goes on, B held leaves.
#[derive(Clone, Copy, Debug, Default)]
struct Steps {
    going: Option<(u16, f64)>,
    back: Option<f64>,
}

impl Steps {
    /// What `pressed` since the last frame and `held` now ask for. `drawn`:
    /// the page draws the pad, so its buttons only light up there, and B
    /// held leaves.
    fn step(&mut self, now: f64, held: u16, pressed: u16, drawn: bool) -> Vec<Do> {
        let mut out = Vec::new();
        if drawn {
            self.going = None;
            if held & pad::B == 0 {
                self.back = None;
            } else if pressed & pad::B != 0 {
                self.back = Some(now);
            } else if self.back.is_some_and(|since| now - since >= LEAVE) {
                self.back = None;
                out.push(Do::Act(Act::Leave));
            }
            return out;
        }
        self.back = None;
        for (bit, way) in WAYS {
            if pressed & bit != 0 {
                out.push(Do::Act(Act::Move(way)));
                self.going = Some((bit, now + FIRST));
            }
        }
        if let Some((bit, at)) = self.going {
            if held & bit == 0 {
                self.going = None;
            } else if now >= at {
                out.extend(WAYS.iter().filter(|w| w.0 == bit).map(|w| Do::Act(Act::Move(w.1))));
                self.going = Some((bit, now + AGAIN));
            }
        }
        for (bit, what) in [
            (pad::A, Do::Key(Key::Enter)),
            (pad::B, Do::Key(Key::Escape)),
            (pad::B, Do::Act(Act::Home)),
            (pad::LB, Do::Act(Act::Turn(-1))),
            (pad::RB, Do::Act(Act::Turn(1))),
            (pad::MENU, Do::Act(Act::Play)),
        ] {
            if pressed & bit != 0 {
                out.push(what);
            }
        }
        out
    }

    /// When a frame is wanted next though nothing on the pad moves.
    fn due(&self) -> Option<f64> {
        self.going.map(|g| g.1).or(self.back.map(|b| b + LEAVE))
    }
}

/// A thing the focus can stop at. One that ends its page wherever it is
/// drawn (the Play bar's) is `last`: below all the rest.
#[derive(Clone, Copy, Debug)]
struct Spot {
    id: Id,
    rect: Rect,
    last: bool,
}

impl Spot {
    fn place(&self) -> Rect {
        if self.last { self.rect.translate(vec2(0.0, 1e6)) } else { self.rect }
    }
}

/// How far two spans are apart (0: they meet).
fn gap(a: egui::Rangef, b: egui::Rangef) -> f32 {
    (a.min - b.max).max(b.min - a.max).max(0.0)
}

/// How much two spans share, of the shorter.
fn share(a: egui::Rangef, b: egui::Rangef) -> f32 {
    (a.max.min(b.max) - a.min.max(b.min)) / a.span().min(b.span()).max(1.0)
}

/// The next of `spots` from the one in `from`, as an eye goes: up and down
/// to the nearest line in the same part of the window, and on it what is
/// nearest above or below; left and right along the line, then into the
/// next part, at the same height. `edges`: where the window's parts meet,
/// from the left. None: there is nothing that way.
fn next(from: Rect, way: Way, spots: &[Spot], edges: &[f32]) -> Option<Id> {
    let part = |r: &Rect| edges.iter().filter(|e| r.center().x > **e).count();
    let mine = part(&from);
    let places = spots.iter().map(|s| (s.id, s.place()));
    let least = |it: &mut dyn Iterator<Item = (Id, f32, f32)>| it.min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2))).map(|b| b.0);
    match way {
        Way::Up | Way::Down => {
            // Upwards is downwards in a window stood on its head.
            let turn = |r: Rect| if way == Way::Down { r } else { Rect::from_min_max(pos2(r.left(), -r.bottom()), pos2(r.right(), -r.top())) };
            let from = turn(from);
            let ahead = || places.clone().filter(|(_, r)| part(r) == mine).map(|(id, r)| (id, turn(r))).filter(|(_, r)| r.top() >= from.center().y && r.center().y > from.bottom() - 2.0);
            let line = ahead().map(|(_, r)| r).min_by(|a, b| a.top().total_cmp(&b.top()))?;
            least(&mut ahead().filter(|(_, r)| share(r.y_range(), line.y_range()) >= 0.5).map(|(id, r)| (id, gap(r.x_range(), from.x_range()), (r.center().x - from.center().x).abs())))
        }
        Way::Left | Way::Right => {
            let turn = |r: Rect| if way == Way::Right { r } else { Rect::from_min_max(pos2(-r.right(), r.top()), pos2(-r.left(), r.bottom())) };
            let from = turn(from);
            let ahead = |(_, r): &(Id, Rect)| r.center().x > from.center().x && r.left() >= from.center().x;
            let along = places.clone().filter(|(_, r)| part(r) == mine).map(|(id, r)| (id, turn(r))).filter(ahead);
            let along = least(&mut along.filter(|(_, r)| share(r.y_range(), from.y_range()) >= 0.3).map(|(id, r)| (id, r.left() - from.right(), (r.center().y - from.center().y).abs())));
            if along.is_some() {
                return along;
            }
            let on = |p: usize| if way == Way::Right { p > mine } else { p < mine };
            let to = places.clone().map(|(_, r)| part(&r)).filter(|p| on(*p)).min_by_key(|p| p.abs_diff(mine))?;
            least(&mut places.filter(|(_, r)| part(r) == to).map(|(id, r)| (id, turn(r))).map(|(id, r)| (id, gap(r.y_range(), from.y_range()), r.left())))
        }
    }
}

#[derive(Default)]
pub(super) struct PadNav {
    reader: Option<pad::Reader>,
    steps: Steps,
    /// The pad was used last, not the mouse: its buttons are named.
    leads: bool,
    acts: Vec<Act>,
    /// The window's pass the pad last moved the focus in.
    moved: u64,
    /// The keys the keyboard (or a tool that turns the pad into one) and the
    /// pad pressed last, and when: one press seen both ways is one.
    typed: Vec<(Key, f64)>,
    sent: Vec<(Key, f64)>,
    /// Where the pad last was on a page: a list closed over it, or a thing
    /// that went away, leaves the focus nowhere, and it goes on from there.
    was: Option<(Page, Rect)>,
}

impl PadNav {
    /// Takes out of `raw` a key the pad has just pressed itself, and keeps
    /// what else was typed.
    fn twice(&mut self, now: f64, raw: &mut egui::RawInput) {
        self.sent.retain(|(_, at)| now - at < TWICE);
        self.typed.retain(|(_, at)| now - at < TWICE);
        let (sent, typed) = (&self.sent, &mut self.typed);
        raw.events.retain(|e| match e {
            egui::Event::Key { key, pressed: true, repeat: false, .. } if KEYS.contains(key) => {
                let ours = sent.iter().any(|(k, _)| k == key);
                if !ours {
                    typed.push((*key, now));
                }
                !ours
            }
            _ => true,
        });
    }

    /// `key` was just typed as well: the pad's press of it is the same one.
    /// Kept as sent when not.
    fn is_double(&mut self, now: f64, key: Key) -> bool {
        if self.typed.iter().any(|(k, _)| *k == key) {
            return true;
        }
        self.sent.push((key, now));
        false
    }

    /// The pad as it is held now, for the page that draws it.
    pub(super) fn pad(&self) -> Option<pad::Pad> {
        self.reader.as_ref().and_then(pad::Reader::pad)
    }

    /// The pad moved the focus in this pass of the window.
    pub(super) fn moves(&self, pass: u64) -> bool {
        self.moved == pass
    }

    /// The pad's buttons named at the foot of the sidebar's `slab`, below
    /// `free`, while the pad leads.
    pub(super) fn hints(&self, ctx: &egui::Context, p: &Painter, slab: Rect, free: f32, drawn: bool) {
        const LINE: f32 = 26.0;
        let all: &[(&[&str], &str)] = if drawn {
            &[(&["B"], "Hold to go back")]
        } else {
            &[(&["A"], "Pick"), (&["B"], "Back"), (&["LB", "RB"], "Pages"), (&["Menu"], "Play")]
        };
        let shown = anim::toward(ctx, Id::unique("pad-hints"), self.leads, 0.22);
        let top = slab.bottom() - 18.0 - LINE * all.len() as f32;
        if shown <= 0.01 || top < free {
            return;
        }
        for (i, (caps, what)) in all.iter().enumerate() {
            let y = top + LINE * (i as f32 + 0.5) + 6.0 * (1.0 - shown);
            let mut x = slab.left() + 20.0;
            for cap in *caps {
                let ink = match *cap {
                    "A" => SIGNAL,
                    "B" => ALERT,
                    _ => TEXT_2,
                };
                let words = p.layout_no_wrap((*cap).to_owned(), strong(11.0), ink);
                let r = Rect::from_min_size(pos2(x, y - 9.0), vec2((words.size().x + 10.0).max(18.0), 18.0));
                p.rect_filled(r, corner(9.0), fade(ink, 0.16 * shown));
                p.rect_stroke(r, corner(9.0), egui::Stroke::new(1.0, fade(ink, 0.5 * shown)), egui::StrokeKind::Inside);
                p.galley_with_override_text_color(r.center() - words.size() / 2.0, words, fade(ink, shown));
                x = r.right() + 4.0;
            }
            p.text(pos2(slab.left() + if drawn { 48.0 } else { 86.0 }, y), Align2::LEFT_CENTER, *what, body(FOOTNOTE), fade(TEXT_2, shown));
        }
    }
}

impl App {
    /// Whether the page on show draws the pad.
    pub(super) fn pad_drawn(&self) -> bool {
        glass::on() && self.page == Page::Controls && self.controls_pad()
    }

    /// The pad's presses into the frame's input, as the keys they stand for.
    pub(super) fn pad_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !raw.focused || self.game.phase().busy() {
            self.padnav.reader = None;
            self.padnav.steps = Steps::default();
            self.padnav.leads = false;
            return;
        }
        let drawn = self.pad_drawn();
        // An open list, a sheet or a text box takes B for itself.
        // (`Popup::is_any_open`: the context's own asks about a frame that has
        // not begun, and never sees the list.)
        let over = egui::Popup::is_any_open(ctx) || ctx.text_edit_focused() || ctx.memory(|m| m.top_modal_layer()).is_some();
        let nav = &mut self.padnav;
        if raw.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. })) {
            nav.leads = false;
        }
        let reader = nav.reader.get_or_insert_with(|| {
            let wake = ctx.clone();
            pad::Reader::start(move || wake.request_repaint())
        });
        reader.drawn(drawn);
        let (held, pressed) = reader.take();
        let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
        let asked = nav.steps.step(now, held, pressed, drawn);
        nav.leads |= pressed != 0;
        if let Some(due) = nav.steps.due() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((due - now).max(0.001)));
        }
        // While a key is being picked the pad's are none: B gives up on it.
        let picking = self.controls.waits();
        nav.twice(now, raw);
        for what in asked {
            match what {
                Do::Key(Key::Escape) if picking => raw.events.extend(tap(Key::Escape)),
                _ if picking => {}
                // Nor does the page turn, or the game start, behind them.
                Do::Act(Act::Home | Act::Play | Act::Turn(_)) if over => {}
                Do::Act(Act::Move(way)) if nav.is_double(now, way.key()) => {}
                Do::Act(a) => nav.acts.push(a),
                Do::Key(key) if nav.is_double(now, key) => {}
                Do::Key(key) => raw.events.extend(tap(key)),
            }
        }
    }

    /// What the pad asked of the window itself.
    pub(super) fn pad_acts(&mut self, ctx: &egui::Context) {
        for act in std::mem::take(&mut self.padnav.acts) {
            // A sheet over the window is answered first.
            let sheet = ctx.memory(|m| m.top_modal_layer()).is_some();
            match act {
                Act::Move(way) => self.pad_move(way, ctx),
                Act::Home => {
                    self.padnav.was = None;
                    ctx.memory_mut(|m| m.request_focus(glass::dock::row_id(self.page)));
                }
                _ if sheet => {}
                Act::Play => self.start_game(ctx),
                Act::Leave => self.pad_go(Page::Play, ctx),
                Act::Turn(by) => {
                    let rows = glass::shell::nav_layout().0;
                    let at = rows.iter().position(|r| r.0 == self.page).unwrap_or(0) as i32;
                    self.pad_go(rows[(at + by).rem_euclid(rows.len() as i32) as usize].0, ctx);
                }
            }
        }
    }

    /// The focus one step on, over what the window showed last: an open
    /// list alone while there is one, else a sheet alone, else the window.
    fn pad_move(&mut self, way: Way, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let bar = screen.bottom() - if glass::on() && super::bar_shown(self.page) { PLAY_BAR_H } else { 0.0 };
        // The window's parts, and between which two the list of a page's
        // sections stands: it follows the page by itself.
        let mut edges: Vec<f32> = Vec::new();
        let mut index: Option<(f32, f32)> = None;
        if glass::on() {
            let left = screen.left() + SIDEBAR_W + GUTTER;
            let parts = bench::arrange(self.page, screen.width() - SIDEBAR_W - 2.0 * GUTTER);
            edges.push(screen.left() + SIDEBAR_W);
            index = parts.nav.map(|n| (left + n, left + n + bench::NAV_W));
            edges.extend(parts.panel.map(|x| left + (parts.column.0 + parts.column.1 + x) / 2.0));
        }
        let modal = ctx.memory(|m| m.top_modal_layer());
        let focus = ctx.memory(|m| m.focused());
        let base = LayerId::background();
        let listing = egui::Popup::is_any_open(ctx);
        let (spots, from) = ctx.viewport(|v| {
            let w = &v.prev_pass.widgets;
            let stops = |l: LayerId| w.get_layer(l).filter(|w| w.enabled && w.sense.is_focusable() && w.rect.is_positive());
            let list = listing.then(|| open_list(w, modal)).flatten();
            let layer = list.or(modal).unwrap_or(base);
            let spots: Vec<Spot> = stops(layer)
                .filter(|w| layer != base || index.is_none_or(|(a, b)| !(a..b).contains(&w.rect.center().x)))
                .map(|w| Spot { id: w.id, rect: w.rect, last: layer == base && w.rect.top() >= bar && w.interact_rect.height() >= w.rect.height() - 1.0 })
                .collect();
            let from = focus.and_then(|id| spots.iter().find(|s| s.id == id).map(Spot::place));
            ((spots, layer == base), from)
        });
        let (spots, page) = spots;
        if !page {
            edges.clear();
        }
        let to = match from {
            Some(from) => next(from, way, &spots, &edges),
            // Into a list or a sheet that has just opened: its first.
            None if !page => spots.first().map(|s| s.id),
            None => match self.padnav.was.filter(|w| w.0 == self.page) {
                Some((_, was)) => next(was.translate(vec2(0.0, -was.height())), Way::Down, &spots, &edges),
                None if glass::on() => Some(glass::dock::row_id(self.page)),
                None => spots.first().map(|s| s.id),
            },
        };
        let pass = ctx.cumulative_pass_nr();
        self.padnav.moved = pass;
        ctx.data_mut(|d| d.insert_temp(moved_id(), pass));
        if let Some(id) = to {
            if page {
                let at = spots.iter().find(|s| s.id == id).map(Spot::place);
                self.padnav.was = at.filter(|r| edges.first().is_none_or(|e| r.center().x > *e)).map(|r| (self.page, r));
            }
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }

    fn pad_go(&mut self, page: Page, ctx: &egui::Context) {
        self.go(page, ctx);
        if glass::on() {
            ctx.memory_mut(|m| m.request_focus(glass::dock::row_id(page)));
        }
    }
}

fn moved_id() -> Id {
    Id::unique("pad-moved-pass")
}

/// The pad has just moved the focus (in this pass, or the one it asked to
/// have drawn again).
pub(super) fn moved(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(moved_id())).is_some_and(|p| ctx.cumulative_pass_nr().saturating_sub(p) <= 1)
}

/// Where the thing with the focus is, once this pass has drawn it.
fn focus_drawn(ctx: &egui::Context) -> Option<(LayerId, Rect)> {
    let id = ctx.memory(|m| m.focused())?;
    ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| (w.layer_id, w.rect)))
}

/// A part of the window that scrolls, all of it drawn by `add`: when the
/// pad has moved to a thing in it that is out of view, it scrolls there.
pub(super) fn follows<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let elsewhere = !moved(&ctx) || focus_drawn(&ctx).is_some();
    let out = add(ui);
    if !elsewhere
        && let Some((layer, rect)) = focus_drawn(&ctx)
        && layer == ui.layer_id()
        && !match layer.order {
            egui::Order::Background => super::qol::in_view(ui.clip_rect(), ctx.content_rect(), rect),
            // A list or a sheet stands over the bars.
            _ => ui.clip_rect().y_range().contains(rect.top()) && ui.clip_rect().y_range().contains(rect.bottom()),
        }
    {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
    }
    out
}

/// The layer of the list that is open (a drop-down's), over the sheet
/// `modal` if there is one: of those in front, the one with most to pick
/// (a note with its Undo may be there too).
fn open_list(w: &egui::WidgetRects, modal: Option<LayerId>) -> Option<LayerId> {
    let picks = |l: &LayerId| w.get_layer(*l).filter(|w| w.enabled && w.sense.is_focusable()).count();
    w.layer_ids().filter(|l| l.order == egui::Order::Foreground && Some(*l) != modal && picks(l) > 0).max_by_key(picks)
}

/// A key pressed and let go.
fn tap(key: Key) -> [egui::Event; 2] {
    [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_is_the_key_or_the_act_it_stands_for() {
        let one = |b: u16| Steps::default().step(1.0, b, b, false);
        assert_eq!(one(pad::A), [Do::Key(Key::Enter)]);
        assert_eq!(one(pad::B), [Do::Key(Key::Escape), Do::Act(Act::Home)]);
        assert_eq!(one(pad::LB), [Do::Act(Act::Turn(-1))]);
        assert_eq!(one(pad::RB), [Do::Act(Act::Turn(1))]);
        assert_eq!(one(pad::MENU), [Do::Act(Act::Play)]);
        assert_eq!(one(pad::DOWN), [Do::Act(Act::Move(Way::Down))]);
        assert_eq!(one(pad::X | pad::Y | pad::VIEW | pad::LS | pad::RS), []);
    }

    #[test]
    fn a_direction_held_goes_on_and_stops_as_it_is_let_go() {
        let mut s = Steps::default();
        assert_eq!(s.step(0.0, pad::DOWN, pad::DOWN, false).len(), 1);
        assert_eq!(s.due(), Some(FIRST), "a frame is asked for when it goes on");
        assert_eq!(s.step(0.2, pad::DOWN, 0, false), []);
        assert_eq!(s.step(0.43, pad::DOWN, 0, false), [Do::Act(Act::Move(Way::Down))]);
        assert_eq!(s.step(0.45, pad::DOWN, 0, false), []);
        assert_eq!(s.step(0.55, pad::DOWN, 0, false), [Do::Act(Act::Move(Way::Down))]);
        assert_eq!(s.step(0.60, 0, 0, false), []);
        assert_eq!(s.due(), None);
        // A pick held does not pick again.
        assert_eq!(s.step(1.0, pad::A, pad::A, false).len(), 1);
        assert_eq!(s.step(2.0, pad::A, 0, false), []);
    }

    #[test]
    fn on_the_page_that_draws_the_pad_only_b_held_does_anything() {
        let mut s = Steps::default();
        let most = pad::A | pad::MENU | pad::LB | pad::RB | pad::DOWN;
        assert_eq!(s.step(0.0, most, most, true), []);
        assert_eq!(s.step(1.0, pad::B, pad::B, true), []);
        assert_eq!(s.step(1.3, 0, 0, true), [], "a tap only lights it up");
        assert_eq!(s.step(2.0, pad::B, pad::B, true), []);
        assert_eq!(s.due(), Some(2.0 + LEAVE));
        assert_eq!(s.step(2.0 + LEAVE, pad::B, 0, true), [Do::Act(Act::Leave)]);
        assert_eq!(s.step(3.5, pad::B, 0, true), [], "once");
    }

    /// A page as it stands: the sidebar's rows, options with their control
    /// at the right, two buttons on a line, one below the fold, the panel,
    /// and the Play bar.
    fn page() -> (Vec<Spot>, [f32; 2]) {
        let at = |n: u64, x: f32, y: f32, w: f32, h: f32, last: bool| Spot { id: Id::unique(n), rect: Rect::from_min_size(pos2(x, y), vec2(w, h)), last };
        let spots = vec![
            at(1, 16.0, 60.0, 200.0, 36.0, false),
            at(2, 16.0, 100.0, 200.0, 36.0, false),
            at(3, 16.0, 140.0, 200.0, 36.0, false),
            at(10, 1500.0, 90.0, 40.0, 24.0, false),
            at(11, 1300.0, 160.0, 240.0, 30.0, false),
            at(12, 600.0, 232.0, 90.0, 26.0, false),
            at(13, 700.0, 230.0, 90.0, 30.0, false),
            at(14, 1500.0, 1900.0, 40.0, 24.0, false),
            at(20, 1700.0, 90.0, 80.0, 26.0, false),
            at(30, 1100.0, 1010.0, 100.0, 34.0, true),
            at(31, 1220.0, 1000.0, 240.0, 46.0, true),
        ];
        (spots, [232.0, 1620.0])
    }

    fn go(from: u64, way: Way) -> Option<u64> {
        let (spots, edges) = page();
        let start = spots.iter().find(|s| s.id == Id::unique(from)).unwrap().place();
        let to = next(start, way, &spots, &edges)?;
        [1, 2, 3, 10, 11, 12, 13, 14, 20, 30, 31].into_iter().find(|n| Id::unique(*n) == to)
    }

    #[test]
    fn up_and_down_take_the_lines_in_turn_and_end_at_play() {
        let mut at = 10;
        let mut seen = vec![at];
        while let Some(n) = go(at, Way::Down) {
            at = n;
            seen.push(at);
            assert!(seen.len() < 20);
        }
        // The two on one line: the nearer; then what is below the fold, and
        // the bar last though it is drawn higher.
        assert_eq!(seen, [10, 11, 13, 14, 31]);
        assert_eq!(go(31, Way::Up), Some(14));
        assert_eq!(go(13, Way::Up), Some(11));
        assert_eq!((go(1, Way::Up), go(3, Way::Down), go(2, Way::Down)), (None, None, Some(3)));
    }

    #[test]
    fn left_and_right_go_along_the_line_and_then_into_the_next_part() {
        assert_eq!((go(12, Way::Right), go(13, Way::Left)), (Some(13), Some(12)));
        assert_eq!((go(30, Way::Right), go(31, Way::Left)), (Some(31), Some(30)));
        // Off the line's end: the part beside it, at the same height.
        assert_eq!(go(12, Way::Left), Some(3));
        assert_eq!(go(10, Way::Right), Some(20));
        assert_eq!(go(20, Way::Left), Some(10));
        assert_eq!(go(3, Way::Right), Some(11));
        assert_eq!(go(20, Way::Right), None);
        assert_eq!(go(2, Way::Left), None);
    }

    /// Steam's desktop layout sends Enter for A as well: one press is one,
    /// whichever comes first; a real second press is not lost.
    #[test]
    fn a_press_that_also_comes_as_a_key_counts_once() {
        let typed = |keys: &[Key]| egui::RawInput { events: keys.iter().flat_map(|k| tap(*k)).collect(), ..Default::default() };
        let presses = |raw: &egui::RawInput| raw.events.iter().filter(|e| matches!(e, egui::Event::Key { pressed: true, .. })).count();
        // The pad first, its key a few frames later.
        let mut n = PadNav::default();
        assert!(!n.is_double(1.0, Key::Enter));
        let mut raw = typed(&[Key::Enter]);
        n.twice(1.05, &mut raw);
        assert_eq!(presses(&raw), 0);
        // The key first.
        let mut n = PadNav::default();
        let mut raw = typed(&[Key::Enter, Key::A]);
        n.twice(1.0, &mut raw);
        assert_eq!(presses(&raw), 2);
        assert!(n.is_double(1.04, Key::Enter));
        // Later ones are presses of their own.
        n.twice(1.5, &mut egui::RawInput::default());
        assert!(!n.is_double(1.5, Key::Enter));
        let mut raw = typed(&[Key::Enter]);
        n.twice(1.9, &mut raw);
        assert_eq!(presses(&raw), 1);
    }
}
