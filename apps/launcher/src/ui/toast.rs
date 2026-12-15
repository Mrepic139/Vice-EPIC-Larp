//! The notes at the bottom right: each springs in from the corner (in from
//! the right and up from below, growing into place as it fades in), stays
//! a while, then slides out to the right as it fades. They stack, newest at the foot, and the ones above
//! glide up to make room. A pointer resting on one holds it (and brings one
//! that was leaving back), so it can be read to the end. The window draws
//! only while one moves: at rest the next frame is the one where a toast
//! starts to leave.

use eframe::egui::{self, Color32, Id, Rect, Stroke, StrokeKind, pos2, vec2};

use super::theme::*;
use super::widgets::{self, Icon};
use super::{App, PLAY_BAR, anim};
use crate::motion;

/// A note, with its clock: the time it has been on show, less the time a
/// pointer held it.
pub(super) struct Toast {
    text: String,
    icon: Icon,
    colour: Color32,
    born: f64,
    /// Seconds a pointer has held it, not counting a hold going on now.
    held: f64,
    /// Since when a pointer has been holding it.
    hover_since: Option<f64>,
    /// Its own number, for its place's glide: a new toast below pushes the
    /// others up smoothly.
    number: u64,
}

impl Toast {
    /// Its time on show at `now`, holds left out.
    fn age(&self, now: f64) -> f32 {
        let holding = self.hover_since.map_or(0.0, |h| now - h);
        (now - self.born - self.held - holding).max(0.0) as f32
    }
}

/// How long a note shows, all told (without holds).
const LIFE: f32 = 3.2;
/// Its way in (on the spring) and out.
const ARRIVE: f32 = 0.34;
const LEAVE: f32 = 0.32;
/// The most on show at once: past it the oldest goes.
const MOST: usize = 4;
/// How far it travels in from the right and up from below, and out.
const IN_X: f32 = 28.0;
const IN_Y: f32 = 14.0;
const OUT_X: f32 = 36.0;

/// Where a note is in its life at `age`: how far it has come in and how
/// far it has gone out, each 0 to 1 and eased.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Phase {
    pub enter: f32,
    pub leave: f32,
}

/// [`Phase`] at `age` for a note that shows `life` seconds, comes in over
/// `enter` and goes over the last `leave` of them (none of either with
/// motion reduced: it is there, then gone).
pub fn phase(age: f32, life: f32, enter: f32, leave: f32) -> Phase {
    let leave_at = life - leave;
    let gone = if age >= life {
        1.0
    } else if leave <= 0.0 {
        0.0
    } else {
        motion::ease_in(motion::progress(age - leave_at, leave))
    };
    Phase {
        enter: motion::spring(motion::progress(age, enter)),
        leave: gone,
    }
}

/// Seconds from `age` until the note next moves: 0 while it moves, then the
/// wait until it starts to leave; `None` once it has gone.
pub fn next_move(age: f32, life: f32, enter: f32, leave: f32) -> Option<f32> {
    if age >= life {
        return None;
    }
    let leave_at = life - leave;
    if age < enter || age >= leave_at {
        Some(0.0)
    } else {
        Some(leave_at - age)
    }
}

/// The age a note held by the pointer goes back to: one on its way out
/// comes back whole, at the start of its way out.
pub fn held_age(age: f32, life: f32, leave: f32) -> f32 {
    age.min((life - leave).max(0.0))
}

impl App {
    pub(super) fn toast(&mut self, ctx: &egui::Context, icon: Icon, colour: Color32, text: impl Into<String>) {
        let born = anim::now(ctx);
        let text = text.into();
        // The same note again (Play pressed twice): the one showing stays
        // longer, without sliding in again or stacking a copy.
        if let Some(t) = self.toasts.iter_mut().find(|t| t.text == text) {
            let enter = f64::from(anim::secs(ctx, ARRIVE));
            let age = f64::from(t.age(born));
            if age > enter {
                t.born += age - enter;
            }
            ctx.request_repaint();
            return;
        }
        let number = self.toasts.last().map_or(0, |t| t.number.wrapping_add(1));
        self.toasts.push(Toast {
            text,
            icon,
            colour,
            born,
            held: 0.0,
            hover_since: None,
            number,
        });
        if self.toasts.len() > MOST {
            self.toasts.remove(0);
        }
        ctx.request_repaint();
    }

    /// The notes at the bottom right, once a frame after everything else.
    pub(super) fn paint_toasts(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "preview")]
        self.preview_toasts(ctx);
        let now = anim::now(ctx);
        self.toasts.retain(|t| t.hover_since.is_some() || t.age(now) < LIFE);
        if self.toasts.is_empty() {
            return;
        }
        let enter_secs = anim::secs(ctx, ARRIVE);
        let leave_secs = anim::secs(ctx, LEAVE);
        let screen = ctx.content_rect();
        let pointer = ctx.pointer_hover_pos();
        let mut y = screen.bottom() - PLAY_BAR - 16.0;
        let mut next: Option<f32> = None;
        for toast in self.toasts.iter_mut().rev() {
            let age = toast.age(now);
            let ph = phase(age, LIFE, enter_secs, leave_secs);
            let alpha = ph.enter.min(1.0) * (1.0 - ph.leave);
            // Each on a layer of its own, so it can grow into place whole,
            // its words with it.
            let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique(("toast-layer", toast.number)));
            let p = ctx.layer_painter(layer);
            let mut job = egui::text::LayoutJob::single_section(
                toast.text.clone(),
                egui::TextFormat::simple(semibold(13.0), TEXT),
            );
            job.wrap.max_width = 440.0;
            let galley = p.layout_job(job);
            let size = vec2(galley.size().x + 58.0, galley.size().y + 26.0);
            let x = screen.right() - 20.0 - size.x + (1.0 - ph.enter) * IN_X + ph.leave * OUT_X;
            // Its foot glides to its place in the stack (a new one comes in
            // where it belongs; the ones above move up to make room).
            let foot = widgets::glide(ctx, Id::unique(("toast", toast.number)), y, anim::secs(ctx, motion::MOVE));
            let rect = Rect::from_min_size(pos2(x, foot - size.y + (1.0 - ph.enter) * IN_Y), size);
            let grow = motion::arrive_scale(motion::progress(age, enter_secs));
            let at = rect.center().to_vec2();
            ctx.set_transform_layer(
                layer,
                egui::emath::TSTransform::from_translation(at)
                    * egui::emath::TSTransform::from_scaling(grow)
                    * egui::emath::TSTransform::from_translation(-at),
            );

            // A pointer on it holds it, and brings it back if it was going.
            let over = pointer.is_some_and(|at| rect.contains(at)) && alpha > 0.05;
            match (over, toast.hover_since) {
                (true, None) => {
                    let back = age - held_age(age, LIFE, leave_secs);
                    toast.born -= f64::from(back);
                    toast.hover_since = Some(now);
                    ctx.request_repaint();
                }
                (false, Some(since)) => {
                    toast.held += now - since;
                    toast.hover_since = None;
                    ctx.request_repaint();
                }
                _ => {}
            }
            let lit = anim::toward(ctx, Id::unique(("toast-hover", toast.number)), over, motion::FAST);
            let wait = if toast.hover_since.is_some() {
                // Held: still until the pointer leaves (that is an event).
                (ph.enter < 1.0).then_some(0.0)
            } else {
                next_move(age, LIFE, enter_secs, leave_secs)
            };
            if let Some(w) = wait {
                next = Some(next.map_or(w, |n| n.min(w)));
            }
            if (foot - y).abs() > 0.5 {
                next = Some(0.0);
            }

            p.rect_filled(rect, 3.0, lerp_colour(RAISED, CARD_HI_LIFT, lit).gamma_multiply(alpha));
            p.rect_stroke(
                rect,
                3.0,
                Stroke::new(1.0, lerp_colour(EDGE, EDGE_HI, lit).gamma_multiply(alpha)),
                StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
                egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 },
                toast.colour.gamma_multiply(alpha),
            );
            let glyph = pos2(rect.left() + 22.0, rect.top() + 13.0 + 9.0);
            match toast.icon {
                Icon::Check | Icon::Cross | Icon::Warn => {
                    widgets::paint_icon(&p, toast.icon, glyph, 11.0, toast.colour.gamma_multiply(alpha));
                }
                _ => widgets::lamp(&p, glyph, toast.colour.gamma_multiply(alpha)),
            }
            p.galley(pos2(rect.left() + 38.0, rect.top() + 13.0), galley, TEXT.gamma_multiply(alpha));
            y -= size.y + 8.0;
        }
        match next {
            Some(w) if w <= 0.0 => ctx.request_repaint(),
            Some(w) => ctx.request_repaint_after(std::time::Duration::from_secs_f32(w)),
            None => {}
        }
    }
}

#[cfg(feature = "preview")]
impl App {
    /// `LARPCITY_PREVIEW_TOAST`: notes (split by `|`) shown one after
    /// another from the first frame, for pictures of the stack.
    fn preview_toasts(&mut self, ctx: &egui::Context) {
        static SHOWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let Ok(all) = std::env::var("LARPCITY_PREVIEW_TOAST") else {
            return;
        };
        let next = SHOWN.load(std::sync::atomic::Ordering::Relaxed);
        // One every 0.4 s, from 0.6 s after the window opens.
        let due = ((anim::now(ctx) - 0.6) / 0.4).floor().max(-1.0) as isize + 1;
        if let Some(text) = all.split('|').nth(next)
            && (next as isize) < due
        {
            SHOWN.store(next + 1, std::sync::atomic::Ordering::Relaxed);
            let (icon, colour) = if next % 2 == 0 { (Icon::Check, GOOD) } else { (Icon::Spark, ACCENT) };
            self.toast(ctx, icon, colour, text.to_owned());
        }
        if next < all.split('|').count() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

/// A toast under the pointer: a step up from its resting fill.
const CARD_HI_LIFT: Color32 = Color32::from_rgb(0x2A, 0x27, 0x24);

#[cfg(test)]
mod tests {
    use super::*;

    const E: f32 = 0.26;
    const L: f32 = 0.32;

    #[test]
    fn a_note_comes_in_stays_and_goes_in_its_time() {
        assert_eq!(phase(0.0, LIFE, E, L), Phase { enter: 0.0, leave: 0.0 });
        let staying = phase(1.5, LIFE, E, L);
        assert_eq!(staying, Phase { enter: 1.0, leave: 0.0 });
        let going = phase(LIFE - L / 2.0, LIFE, E, L);
        assert!(going.leave > 0.0 && going.leave < 0.5, "{going:?}");
        assert_eq!(phase(LIFE, LIFE, E, L).leave, 1.0);
        // In fast (most of the way by half its time), out slow then fast.
        assert!(phase(E / 2.0, LIFE, E, L).enter > 0.9);
        // It lands exactly in place.
        assert_eq!(phase(E, LIFE, E, L).enter, 1.0);
    }

    #[test]
    fn a_resting_note_asks_for_no_frames_until_it_leaves() {
        assert_eq!(next_move(0.1, LIFE, E, L), Some(0.0));
        let wait = next_move(1.0, LIFE, E, L).unwrap();
        assert!((wait - (LIFE - L - 1.0)).abs() < 1e-5, "{wait}");
        assert_eq!(next_move(LIFE - 0.1, LIFE, E, L), Some(0.0));
        assert_eq!(next_move(LIFE, LIFE, E, L), None);
    }

    #[test]
    fn a_held_note_waits_and_one_on_its_way_out_comes_back() {
        assert_eq!(held_age(1.0, LIFE, L), 1.0);
        assert_eq!(held_age(LIFE - 0.1, LIFE, L), LIFE - L);
        assert_eq!(phase(held_age(LIFE - 0.05, LIFE, L), LIFE, E, L).leave, 0.0);
    }

    #[test]
    fn with_motion_reduced_a_note_is_there_then_gone() {
        assert_eq!(phase(0.0, LIFE, 0.0, 0.0), Phase { enter: 1.0, leave: 0.0 });
        assert_eq!(phase(LIFE - 0.01, LIFE, 0.0, 0.0).leave, 0.0);
        assert_eq!(phase(LIFE, LIFE, 0.0, 0.0).leave, 1.0);
        assert_eq!(next_move(1.0, LIFE, 0.0, 0.0), Some(LIFE - 1.0));
    }
}
