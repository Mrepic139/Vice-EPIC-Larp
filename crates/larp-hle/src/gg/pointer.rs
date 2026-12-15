//! The mouse on the GG menus: where each menu's panel was last drawn (its
//! painting thread leaves it here with each new picture) and what a point of
//! the game's window is on it: a page's name, a row, the rest of the panel or
//! the game beside it.
//!
//! The window's mouse messages reach the menus only while one is open
//! (`gameinput::mouse` passes them on then, when the cursor is let go and
//! shown): a closed menu costs the game nothing here.

use std::sync::{Mutex, MutexGuard};

use super::paint::{Layout, MAX_TABS, Rect};

/// A menu's panel as last drawn, for the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hits {
    /// The panel's top left on the output, in the output's pixels.
    pub at: (u32, u32),
    /// The output's size.
    pub out: (u32, u32),
    pub lay: Layout,
    /// The page names' boxes (reference pixels), the first `tab_count`.
    pub tabs: [Rect; MAX_TABS],
    pub tab_count: usize,
    /// The list's first row shown, and how many rows it has.
    pub scroll: f32,
    pub rows: usize,
}

/// What a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// The game beside the panel.
    Outside,
    /// The panel, on nothing that takes a click.
    Panel,
    /// A page's name.
    Tab(usize),
    /// A row of the list.
    Row(usize),
}

impl Hits {
    /// What the output's pixel `(x, y)` is on.
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        let k = self.lay.k;
        if k.is_nan() || k <= 0.0 {
            return Hit::Outside;
        }
        let (px, py) = ((x - self.at.0 as f32) / k, (y - self.at.1 as f32) / k);
        let inside = px >= 0.0 && py >= 0.0 && px < self.lay.w() && py < self.lay.h();
        if !inside {
            return Hit::Outside;
        }
        if let Some(t) = Layout::tab_at(&self.tabs[..self.tab_count.min(MAX_TABS)], px, py) {
            return Hit::Tab(t);
        }
        match self.lay.row_at(px, py, self.scroll, self.rows) {
            Some(r) => Hit::Row(r),
            None => Hit::Panel,
        }
    }
}

/// The client area's point `(x, y)` (a `client` big) on an output `out` big
/// stretched over it, in the output's pixels; none while either is unknown.
pub(super) fn to_output(x: i32, y: i32, client: (u32, u32), out: (u32, u32)) -> Option<(f32, f32)> {
    if client.0 == 0 || client.1 == 0 || out.0 == 0 || out.1 == 0 {
        return None;
    }
    Some((
        x as f32 * out.0 as f32 / client.0 as f32,
        y as f32 * out.1 as f32 / client.1 as f32,
    ))
}

/// What the pointer did, in the window's client area (`client` its size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointer {
    Move { x: i32, y: i32, client: (u32, u32) },
    Press { x: i32, y: i32, client: (u32, u32) },
    /// The wheel turned: 120 a notch, away from the player above 0.
    Wheel(i32),
}

impl Pointer {
    /// What a move or press is on, on the panel `hits` (none for the wheel).
    pub fn hit(self, hits: &Hits) -> Option<Hit> {
        match self {
            Pointer::Move { x, y, client } | Pointer::Press { x, y, client } => {
                Some(to_output(x, y, client, hits.out).map_or(Hit::Outside, |(ox, oy)| hits.hit(ox, oy)))
            }
            Pointer::Wheel(_) => None,
        }
    }
}

/// Each menu's panel as last drawn (0: the GG Engine's, 1: GG Mod's); none
/// while it is closed.
static HITS: [Mutex<Option<Hits>>; 2] = [Mutex::new(None), Mutex::new(None)];

fn slot(menu: usize) -> MutexGuard<'static, Option<Hits>> {
    HITS[menu.min(1)].lock().unwrap_or_else(|e| e.into_inner())
}

/// The panel of `menu` as just drawn, or none (closed).
pub(super) fn publish(menu: usize, hits: Option<Hits>) {
    *slot(menu) = hits;
}

/// The panel of `menu` as last drawn.
pub(super) fn hits(menu: usize) -> Option<Hits> {
    *slot(menu)
}

/// Notches turned from the wheel's `delta` with what was left from before
/// (`rest`, a high-resolution wheel's part of a notch): up the list above 0.
pub(super) fn notches(rest: &mut i32, delta: i32) -> i32 {
    *rest = rest.saturating_add(delta);
    let n = *rest / 120;
    *rest -= n * 120;
    n
}

/// The row a notch of the wheel moves to from `at` (`heading` says which
/// rows are headings): the next row that way that is none, or `at` itself at
/// the end of the list (the wheel stops there, it does not wrap round).
pub(super) fn wheel_step(heading: &[bool], at: usize, up: bool) -> usize {
    let mut i = at;
    loop {
        let next = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&n| n < heading.len()) };
        match next {
            None => return at,
            Some(n) if heading[n] => i = n,
            Some(n) => return n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outputs the layout is held to: 720p, 1080p, 1440p, 4K and an ultrawide.
    const OUTPUTS: [(u32, u32); 5] = [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440)];

    fn hits_for(o: (u32, u32), scale: f32, side: larp_gpu::overlay::GgSide) -> Hits {
        let lay = Layout::fit((u64::from(o.0) << 32) | u64::from(o.1), scale).with(1, false);
        let mut tabs = [Rect::default(); MAX_TABS];
        let widths = [60.0, 70.0, 90.0];
        lay.flow_tabs(&widths, &mut tabs);
        Hits {
            at: larp_gpu::overlay::gg_origin((lay.pw, lay.ph), o, side),
            out: o,
            lay,
            tabs,
            tab_count: widths.len(),
            scroll: 0.0,
            rows: 30,
        }
    }

    #[test]
    fn a_point_is_found_on_its_row_or_page_name_at_every_output_side_and_size() {
        use larp_gpu::overlay::GgSide;
        for o in OUTPUTS {
            for scale in [0.8, 1.0, 1.25, 1.5] {
                for side in [GgSide::Left, GgSide::Right, GgSide::Middle] {
                    let h = hits_for(o, scale, side);
                    let k = h.lay.k;
                    let on = |r: Rect| (h.at.0 as f32 + (r.x0 + r.x1) / 2.0 * k, h.at.1 as f32 + r.mid() * k);
                    for i in 0..h.lay.visible_rows() {
                        let (x, y) = on(h.lay.row(i as f32, 0.0));
                        assert_eq!(h.hit(x, y), Hit::Row(i), "{o:?} {scale} {side:?} row {i}");
                    }
                    for t in 0..h.tab_count {
                        let (x, y) = on(h.tabs[t]);
                        assert_eq!(h.hit(x, y), Hit::Tab(t), "{o:?} {scale} {side:?} tab {t}");
                    }
                    // The header and the description are the panel's, nothing to click.
                    let (x, y) = on(h.lay.header());
                    assert_eq!(h.hit(x, y), Hit::Panel);
                    let (x, y) = on(h.lay.about());
                    assert_eq!(h.hit(x, y), Hit::Panel);
                    // The game beside it is outside.
                    let beside = if side == GgSide::Left { o.0 as f32 - 2.0 } else { 1.0 };
                    assert_eq!(h.hit(beside, o.1 as f32 / 2.0), Hit::Outside, "{o:?} {side:?}");
                    assert_eq!(h.hit(-5.0, -5.0), Hit::Outside);
                }
            }
        }
    }

    #[test]
    fn a_scrolled_list_finds_the_row_shown_and_rows_past_the_end_are_none() {
        let mut h = hits_for((1920, 1080), 1.0, larp_gpu::overlay::GgSide::Left);
        h.scroll = 4.0;
        let r = h.lay.row(4.0, 4.0);
        assert_eq!(h.hit(10.0, r.mid() * h.lay.k), Hit::Row(4));
        h.rows = 2;
        h.scroll = 0.0;
        let r = h.lay.row(5.0, 0.0);
        assert_eq!(h.hit(10.0, r.mid() * h.lay.k), Hit::Panel);
    }

    #[test]
    fn the_client_is_mapped_onto_the_output_it_shows_and_unknown_sizes_map_nowhere() {
        assert_eq!(to_output(960, 540, (1920, 1080), (1920, 1080)), Some((960.0, 540.0)));
        // A 4K output in a 1080p window: twice as far.
        assert_eq!(to_output(100, 50, (1920, 1080), (3840, 2160)), Some((200.0, 100.0)));
        assert_eq!(to_output(100, 50, (0, 1080), (3840, 2160)), None);
        assert_eq!(to_output(100, 50, (1920, 1080), (0, 0)), None);
        let h = hits_for((1920, 1080), 1.0, larp_gpu::overlay::GgSide::Left);
        assert_eq!(Pointer::Wheel(120).hit(&h), None);
        assert_eq!(Pointer::Press { x: 5, y: 5, client: (0, 0) }.hit(&h), Some(Hit::Outside));
        let mut zero = h;
        zero.lay.k = 0.0;
        assert_eq!(zero.hit(5.0, 5.0), Hit::Outside, "a broken scale is never a crash");
    }

    #[test]
    fn the_wheel_counts_whole_notches_and_keeps_a_fine_wheels_part() {
        let mut rest = 0;
        assert_eq!(notches(&mut rest, 120), 1);
        assert_eq!(notches(&mut rest, -240), -2);
        assert_eq!(notches(&mut rest, 40), 0);
        assert_eq!(notches(&mut rest, 40), 0);
        assert_eq!(notches(&mut rest, 40), 1);
        assert_eq!(rest, 0);
        assert_eq!(notches(&mut rest, -60), 0);
        assert_eq!(notches(&mut rest, -60), -1);
        let mut rest = i32::MAX - 10;
        notches(&mut rest, 1000);
        assert!(rest.abs() < 120, "no overflow");
    }

    #[test]
    fn the_wheel_steps_over_headings_and_stops_at_either_end() {
        let heading = [true, false, false, true, false];
        assert_eq!(wheel_step(&heading, 1, false), 2);
        assert_eq!(wheel_step(&heading, 2, false), 4, "over the heading");
        assert_eq!(wheel_step(&heading, 4, false), 4, "the end: no wrap");
        assert_eq!(wheel_step(&heading, 4, true), 2);
        assert_eq!(wheel_step(&heading, 1, true), 1, "only a heading above: stays");
        assert_eq!(wheel_step(&[], 0, false), 0);
        assert_eq!(wheel_step(&[false], 0, true), 0);
    }

    #[test]
    fn a_closed_menu_leaves_nothing_to_point_at() {
        publish(1, Some(hits_for((1920, 1080), 1.0, larp_gpu::overlay::GgSide::Right)));
        assert!(hits(1).is_some());
        publish(1, None);
        assert!(hits(1).is_none());
    }
}
