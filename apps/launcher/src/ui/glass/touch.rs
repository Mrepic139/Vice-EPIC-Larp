//! How every Glass control answers the pointer, written once: a small state
//! machine (rest, hover, pressed, disabled) and what each state means for a
//! surface (its elevation, its scale, how bright its rim and fill are),
//! eased on the one spring (`motion::spring`). Every control in Glass goes
//! through [`touch`], so each one lifts under the pointer, sinks when
//! pressed and answers the keyboard's focus the same way.

use eframe::egui::{Id, Response, Ui};

use super::super::{anim, widgets};
use super::tokens;
use crate::motion;

/// Where a control is with the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Rest,
    Hover,
    Pressed,
    Disabled,
}

impl State {
    /// From what egui says of the control this frame. Pressed wins over
    /// hover (the pointer can leave a held control); a disabled control
    /// answers nothing.
    pub fn of(enabled: bool, hovered: bool, pressed: bool) -> Self {
        match (enabled, pressed, hovered) {
            (false, _, _) => Self::Disabled,
            (true, true, _) => Self::Pressed,
            (true, false, true) => Self::Hover,
            (true, false, false) => Self::Rest,
        }
    }

    /// The elevation for a control that rests at `rest`: one up under the
    /// pointer, below rest when pressed, flat when disabled.
    pub fn level(self, rest: f32) -> f32 {
        match self {
            Self::Rest => rest,
            Self::Hover => rest + 1.0,
            Self::Pressed => (rest - 1.0).max(0.0),
            Self::Disabled => 0.0,
        }
    }

    /// Its scale: pressed sinks to [`tokens::PRESS_SCALE`].
    pub fn scale(self) -> f32 {
        if self == Self::Pressed { tokens::PRESS_SCALE } else { 1.0 }
    }

    /// How lit its fill and rim are, 0 to 1.
    pub fn light(self) -> f32 {
        match self {
            Self::Rest => 0.0,
            Self::Hover => 1.0,
            Self::Pressed => 0.6,
            Self::Disabled => 0.0,
        }
    }
}

/// A control's touch this frame, eased: `hover` and `press` 0 to 1, the
/// level and scale to draw it at, and its state.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub state: State,
    pub hover: f32,
    pub press: f32,
    pub level: f32,
    pub scale: f32,
    pub focus: f32,
}

impl Touch {
    /// How lit it is (hover, a little less while pressed).
    pub fn light(&self) -> f32 {
        (self.hover * (1.0 - 0.4 * self.press)).clamp(0.0, 1.0)
    }
}

/// The eased level and scale between two states' values: `hover` and
/// `press` (0 to 1 each) say how far it is toward each.
pub fn blend(rest: f32, hover: f32, press: f32) -> (f32, f32) {
    let up = State::Hover.level(rest);
    let down = State::Pressed.level(rest);
    let level = rest + (up - rest) * hover;
    let level = level + (down - level) * press;
    let scale = 1.0 + (State::Pressed.scale() - 1.0) * press;
    (level, scale)
}

/// The touch of the control `response` is, resting at elevation `rest`.
/// Asks for frames only while it eases.
pub fn touch(ui: &Ui, response: &Response, enabled: bool, rest: f32) -> Touch {
    touch_id(ui, response.id, response, enabled, rest)
}

/// [`touch`] keyed by `id` (for a part of a control with a response of
/// its own).
pub fn touch_id(ui: &Ui, id: Id, response: &Response, enabled: bool, rest: f32) -> Touch {
    let ctx = ui.ctx();
    let state = State::of(enabled, response.hovered(), response.is_pointer_button_down_on());
    let spring = motion::spring as fn(f32) -> f32;
    let hover = widgets::glide_with(
        ctx,
        id.with("g-hover"),
        if matches!(state, State::Hover | State::Pressed) { 1.0 } else { 0.0 },
        tokens::HOVER,
        spring,
    );
    let press = widgets::glide_with(
        ctx,
        id.with("g-press"),
        if state == State::Pressed { 1.0 } else { 0.0 },
        tokens::PRESS,
        spring,
    );
    let focus = widgets::glide_with(
        ctx,
        id.with("g-focus"),
        if response.has_focus() { 1.0 } else { 0.0 },
        tokens::HOVER,
        spring,
    );
    let (level, mut scale) = blend(if enabled { rest } else { 0.0 }, hover, press);
    // Reduce motion: the states still show, by colour and shadow, but
    // nothing moves or changes size.
    if anim::reduced(ctx) {
        scale = 1.0;
    }
    Touch { state, hover, press, level, scale, focus }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_machine_follows_the_pointer() {
        assert_eq!(State::of(true, false, false), State::Rest);
        assert_eq!(State::of(true, true, false), State::Hover);
        assert_eq!(State::of(true, true, true), State::Pressed);
        // Held while the pointer slid off: still pressed.
        assert_eq!(State::of(true, false, true), State::Pressed);
        assert_eq!(State::of(false, true, true), State::Disabled);
    }

    #[test]
    fn hover_raises_one_level_and_a_press_sinks_below_rest() {
        assert_eq!(State::Hover.level(1.0), 2.0);
        assert_eq!(State::Pressed.level(1.0), 0.0);
        assert_eq!(State::Pressed.level(0.0), 0.0);
        assert_eq!(State::Disabled.level(3.0), 0.0);
        assert_eq!(State::Pressed.scale(), 0.97);
        assert_eq!(State::Hover.scale(), 1.0);
        assert!(State::Hover.light() > State::Pressed.light());
        assert_eq!(State::Rest.light(), 0.0);
    }

    #[test]
    fn the_blend_eases_between_the_states() {
        assert_eq!(blend(1.0, 0.0, 0.0), (1.0, 1.0));
        assert_eq!(blend(1.0, 1.0, 0.0), (2.0, 1.0));
        let (level, scale) = blend(1.0, 1.0, 1.0);
        assert_eq!(level, 0.0);
        assert!((scale - 0.97).abs() < 1e-6);
        let (level, scale) = blend(1.0, 0.5, 0.0);
        assert!((level - 1.5).abs() < 1e-6 && scale == 1.0);
        // Half pressed from hover: half way from 2 down to 0.
        let (level, _) = blend(1.0, 1.0, 0.5);
        assert!((level - 1.0).abs() < 1e-6);
    }
}
