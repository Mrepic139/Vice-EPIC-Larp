//! The keyboard and mouse, drawn: where each key stands, how it looks up,
//! held, picked and taken, and the words that fly from key to key when two
//! swap. What a key does and what a click on it means is the page's
//! (`controls`).

use eframe::egui::{Align2, Key as Pressed, Painter, PointerButton, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

use super::tokens::*;
use crate::keybind;
use crate::motion;

/// A key: what it is called on its cap, the key codes it answers to (the
/// first is the one bound to it), and its place in key widths.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub codes: [u8; 2],
    pub at: (f32, f32),
    pub w: f32,
    pub shape: Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Key,
    /// A key nothing can be put on, drawn for the eye.
    Blank,
    /// The mouse's buttons.
    Left,
    Right,
    Wheel,
    Side,
}

/// The board's size in key widths: the keys, then the arrows and the mouse.
pub const SIZE: (f32, f32) = (18.7, 6.3);
const MOUSE: (f32, f32, f32, f32) = (16.05, 0.0, 2.2, 3.7);

/// Every key of the board.
pub fn keys() -> Vec<Key> {
    let mut out = Vec::with_capacity(90);
    let mut row = |y: f32, from: f32, keys: &[(u8, f32)]| {
        let mut x = from;
        for &(vk, w) in keys {
            let codes = match vk {
                // Either side: larp takes the plain key for both.
                0x10 => [0x10, if x < 8.0 { 0xA0 } else { 0xA1 }],
                0x11 => [0x11, if x < 8.0 { 0xA2 } else { 0xA3 }],
                0x12 => [0x12, if x < 8.0 { 0xA4 } else { 0xA5 }],
                k => [k, k],
            };
            out.push(Key { codes, at: (x, y), w, shape: if vk == 0 { Form::Blank } else { Form::Key } });
            x += w;
        }
    };
    let one = |s: &[u8]| s.iter().map(|&k| (k, 1.0)).collect::<Vec<_>>();
    row(0.0, 0.0, &[(0x1B, 1.0)]);
    for (i, from) in [(0u8, 2.0), (4, 6.5), (8, 11.0)] {
        row(0.0, from, &one(&[0x70 + i, 0x71 + i, 0x72 + i, 0x73 + i]));
    }
    let mut r = one(b"\xC01234567890\xBD\xBB");
    r.push((0x08, 2.0));
    row(1.25, 0.0, &r);
    let mut r = vec![(0x09, 1.5)];
    r.extend(one(b"QWERTYUIOP\xDB\xDD"));
    r.push((0xDC, 1.5));
    row(2.25, 0.0, &r);
    let mut r = vec![(0x14, 1.75)];
    r.extend(one(b"ASDFGHJKL\xBA\xDE"));
    r.push((0x0D, 2.25));
    row(3.25, 0.0, &r);
    let mut r = vec![(0x10, 2.25)];
    r.extend(one(b"ZXCVBNM\xBC\xBE\xBF"));
    r.push((0x10, 2.75));
    row(4.25, 0.0, &r);
    row(5.25, 0.0, &[(0x11, 1.25), (0, 1.25), (0x12, 1.25), (0x20, 6.25), (0x12, 1.25), (0, 1.25), (0, 1.25), (0x11, 1.25)]);
    row(4.25, 16.65, &[(0x26, 1.0)]);
    row(5.25, 15.65, &[(0x25, 1.0), (0x28, 1.0), (0x27, 1.0)]);
    let (x, y, w, _) = MOUSE;
    let mut mouse = |vk: u8, dx: f32, dy: f32, w: f32, shape: Form| out.push(Key { codes: [vk, vk], at: (x + dx, y + dy), w, shape });
    mouse(0x01, 0.0, 0.0, w / 2.0, Form::Left);
    mouse(0x02, w / 2.0, 0.0, w / 2.0, Form::Right);
    mouse(0x04, w / 2.0 - 0.24, 0.35, 0.48, Form::Wheel);
    mouse(0x06, -0.42, 1.45, 0.42, Form::Side);
    mouse(0x05, -0.42, 2.15, 0.42, Form::Side);
    out
}

impl Key {
    /// Its place on a board from `origin`, a key `u` wide.
    pub fn rect(&self, origin: Pos2, u: f32) -> Rect {
        let gap = (u * 0.045).max(1.5);
        let h = match self.shape {
            Form::Left | Form::Right => 1.35,
            Form::Wheel => 0.75,
            Form::Side => 0.62,
            _ => 1.0,
        };
        Rect::from_min_size(origin + vec2(self.at.0, self.at.1) * u, vec2(self.w * u, h * u)).shrink(gap)
    }

    pub fn is(&self, vk: u8) -> bool {
        vk != 0 && self.codes.contains(&vk)
    }
}

/// How a key looks now, each part 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub hover: f32,
    /// Held down (on the real keyboard, or by the pointer).
    pub held: f32,
    /// It does something in this view.
    pub bound: f32,
    /// The picked action's key, waiting to be changed.
    pub picked: f32,
    /// Kept for something else while a key is being chosen.
    pub closed: f32,
}

/// The mouse's body, under its buttons.
pub fn mouse(p: &Painter, origin: Pos2, u: f32) {
    let (x, y, w, h) = MOUSE;
    let r = Rect::from_min_size(origin + vec2(x, y) * u, vec2(w, h) * u);
    let radius = corner(w * u * 0.46);
    p.rect_filled(r.translate(vec2(0.0, 4.0)), radius, shadow(0.5));
    p.rect_filled(r, radius, mix(BAY_NIGHT, TEXT, 0.09));
    p.rect_stroke(r, radius, Stroke::new(1.0, white(14)), StrokeKind::Inside);
}

/// A key: its cap standing on its base, sinking as it is held, with its
/// name and `does`, the word for what it does.
pub fn key(p: &Painter, k: &Key, r: Rect, look: Look, does: &str, colour: eframe::egui::Color32) {
    let lit = look.bound.max(look.picked);
    let ink = if look.picked > 0.5 { accent() } else { colour };
    let radius = match k.shape {
        Form::Left => eframe::egui::CornerRadius { nw: (r.width() * 0.8) as u8, ne: 4, sw: 6, se: 4 },
        Form::Right => eframe::egui::CornerRadius { nw: 4, ne: (r.width() * 0.8) as u8, sw: 4, se: 6 },
        Form::Wheel => corner(r.width() * 0.5),
        Form::Side => corner(4.0),
        _ => corner((r.height() * 0.16).clamp(4.0, 9.0)),
    };
    let base = mix(BAY_NIGHT, TEXT, 0.05);
    let face = mix(mix(BAY_NIGHT, TEXT, 0.10 + 0.05 * look.hover), ink, 0.26 * lit + 0.10 * look.hover * lit);
    let quiet = 1.0 - 0.62 * look.closed;
    let deep = if matches!(k.shape, Form::Key | Form::Blank) { 3.5 } else { 0.0 };
    let cap = r.translate(vec2(0.0, deep * 0.8 * look.held));
    if deep > 0.0 {
        p.rect_filled(r.translate(vec2(0.0, deep)), radius, fade(mix(base, ink, 0.18 * lit), quiet));
    }
    p.rect_filled(cap, radius, fade(face, quiet));
    let rim = mix(white(14), ink, (0.55 * lit + 0.45 * look.held).min(1.0));
    p.rect_stroke(cap, radius, Stroke::new(1.0 + 0.8 * look.picked.max(look.held), fade(rim, quiet)), StrokeKind::Inside);
    if k.shape == Form::Blank {
        return;
    }
    let name = match k.shape {
        Form::Key => keybind::cap(k.codes[0]),
        _ => String::new(),
    };
    let small = cap.width() < 44.0 || cap.height() < 40.0;
    let name_ink = fade(mix(TEXT_3, TEXT, 0.35 + 0.65 * lit), quiet);
    let clip = p.with_clip_rect(cap.expand(1.0).intersect(p.clip_rect()));
    if does.is_empty() {
        clip.text(cap.center(), Align2::CENTER_CENTER, name, body(if small { 11.0 } else { 12.0 }), name_ink);
        return;
    }
    let pad = if small { 4.0 } else { 7.0 };
    if name.is_empty() {
        // On a mouse button, beside the wheel that lies over its edge.
        let wheel = cap.width() * 0.2;
        let at = match k.shape {
            Form::Left => cap.center() - vec2(wheel / 2.0, 0.0),
            Form::Right => cap.center() + vec2(wheel / 2.0, 0.0),
            _ => return,
        };
        let words = fitted(&clip, does, 11.0, cap.width() - wheel - 6.0);
        clip.galley_with_override_text_color(at - words.size() / 2.0, words, fade(TEXT, quiet));
        return;
    }
    clip.text(cap.left_top() + vec2(pad, pad - 2.0), Align2::LEFT_TOP, name, body(if small { 10.0 } else { 11.0 }), fade(mix(TEXT_2, TEXT, 0.4), quiet));
    let words = fitted(&clip, does, if small { 10.0 } else { 12.0 }, cap.width() - pad * 1.7);
    clip.galley_with_override_text_color(pos2(cap.left() + pad, cap.bottom() - pad - words.size().y + 2.0), words, fade(mix(TEXT, ink, 0.25), quiet));
}

/// `text` at `size`, or as large as `wide` has room for.
fn fitted(p: &Painter, text: &str, mut size: f32, wide: f32) -> std::sync::Arc<eframe::egui::Galley> {
    loop {
        let words = p.layout_no_wrap(text.to_owned(), strong(size), TEXT);
        if words.size().x <= wide || size <= 7.5 {
            return words;
        }
        size -= 0.5;
    }
}

/// A ring going out from a key an action has just landed on, `t` of the way.
pub fn landed(p: &Painter, r: Rect, t: f32, colour: eframe::egui::Color32) {
    if t < 1.0 {
        let out = r.expand(14.0 * motion::ease_out(t));
        p.rect_stroke(out, corner(9.0 + 10.0 * t), Stroke::new(2.0, fade(colour, 0.9 * (1.0 - t))), StrokeKind::Outside);
    }
}

/// A word on its way from one key to another, lifted in an arc, `t` of the
/// way; or held by the pointer.
pub fn word(p: &Painter, from: Pos2, to: Pos2, t: f32, text: &str, colour: eframe::egui::Color32) {
    let e = motion::ease_in_out(t);
    let lift = (from.distance(to) * 0.22).min(60.0) * (std::f32::consts::PI * e).sin();
    let at = from + (to - from) * e - vec2(0.0, lift);
    let words = p.layout_no_wrap(text.to_owned(), strong(13.0), BAY_NIGHT);
    let r = Rect::from_center_size(at, words.size() + vec2(20.0, 12.0));
    p.add(Shape::Rect(eframe::egui::epaint::RectShape::filled(r.translate(vec2(0.0, 6.0)), corner(10.0), shadow(0.6)).with_blur_width(14.0)));
    p.rect_filled(r, corner(r.height() / 2.0), colour);
    p.galley(r.center() - words.size() / 2.0, words, BAY_NIGHT);
}

/// The key a pressed key binds, as larp names it; none for a key larp
/// cannot read (or one kept while a key is picked: Esc, Backspace).
pub fn key_vk(key: Pressed) -> Option<u8> {
    use Pressed::*;
    let letters = [A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z];
    if let Some(i) = letters.iter().position(|k| *k == key) {
        return Some(b'A' + i as u8);
    }
    let digits = [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9];
    if let Some(i) = digits.iter().position(|k| *k == key) {
        return Some(b'0' + i as u8);
    }
    let fkeys = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = fkeys.iter().position(|k| *k == key) {
        return Some(0x70 + i as u8);
    }
    Some(match key {
        ArrowUp => 0x26,
        ArrowDown => 0x28,
        ArrowLeft => 0x25,
        ArrowRight => 0x27,
        Space => 0x20,
        Tab => 0x09,
        Enter => 0x0D,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        Minus => 0xBD,
        Equals => 0xBB,
        Comma => 0xBC,
        Period => 0xBE,
        Slash => 0xBF,
        Semicolon => 0xBA,
        OpenBracket => 0xDB,
        CloseBracket => 0xDD,
        Backslash => 0xDC,
        Backtick => 0xC0,
        Quote => 0xDE,
        // Either side: larp's own rebind keeps the plain key (it is held
        // for either side).
        ShiftLeft | ShiftRight => 0x10,
        ControlLeft | ControlRight => 0x11,
        AltLeft | AltRight => 0x12,
        CapsLock => 0x14,
        _ => return None,
    })
}

/// The mouse buttons that can be bound: LMB and RMB stay Shoot and Aim.
pub fn button_vk(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Middle => Some(0x04),
        PointerButton::Extra1 => Some(0x05),
        PointerButton::Extra2 => Some(0x06),
        PointerButton::Primary | PointerButton::Secondary => None,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybind::Group;

    #[test]
    fn no_key_stands_on_another_and_all_are_on_the_board() {
        let keys = keys();
        let at = |k: &Key| k.rect(Pos2::ZERO, 50.0);
        let board = Rect::from_min_size(Pos2::ZERO, vec2(SIZE.0, SIZE.1) * 50.0);
        for (i, a) in keys.iter().enumerate() {
            assert!(board.contains_rect(at(a)), "{a:?}");
            for b in &keys[..i] {
                // The wheel stands between the mouse's two buttons, on them.
                if a.shape == Form::Wheel || b.shape == Form::Wheel {
                    continue;
                }
                assert!(!at(a).intersect(at(b)).is_positive(), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn every_key_of_the_two_layouts_is_on_the_board() {
        let board = keys();
        for (which, keys) in [("Classic", keybind::classic()), ("Modern", keybind::modern())] {
            for g in [Group::OnFoot, Group::Driving, Group::Menus] {
                for a in keybind::on_view(g) {
                    for vk in keybind::shown(&keys, a.name) {
                        assert!(board.iter().any(|k| k.is(vk)), "{which}: {} ({})", a.name, keybind::vk_name(vk));
                    }
                }
            }
        }
        // And each key is there once, but for the modifiers' two sides.
        for k in &board {
            let n = board.iter().filter(|b| b.shape != Form::Blank && b.codes[0] == k.codes[0]).count();
            assert!(n == 1 || matches!(k.codes[0], 0x10..=0x12) || k.shape == Form::Blank, "{k:?} {n}");
        }
    }

    #[test]
    fn what_a_click_on_a_key_binds_is_a_key_the_game_reads() {
        for k in keys().iter().filter(|k| k.shape != Form::Blank) {
            assert_eq!(keybind::vk(&keybind::vk_name(k.codes[0])), Some(k.codes[0]), "{k:?}");
        }
    }

    #[test]
    fn every_key_that_can_be_picked_is_one_the_game_reads_by_name() {
        let mut bound = 0;
        for &key in Pressed::ALL {
            let Some(vk) = key_vk(key) else { continue };
            let name = keybind::vk_name(vk);
            assert!(!name.starts_with("0x"), "{key:?} would be written as a number");
            assert_eq!(keybind::vk(&name), Some(vk), "{key:?} as {name}");
            bound += 1;
        }
        assert!(bound >= 26 + 10 + 12 + 4 + 4, "{bound}");
        for b in [PointerButton::Middle, PointerButton::Extra1, PointerButton::Extra2] {
            let vk = button_vk(b).unwrap();
            assert_eq!(keybind::vk(&keybind::vk_name(vk)), Some(vk));
        }
        // Shoot and aim stay on the main buttons; Esc and
        // Backspace are kept while a key is picked.
        assert_eq!(button_vk(PointerButton::Primary), None);
        assert_eq!(button_vk(PointerButton::Secondary), None);
        assert_eq!(key_vk(Pressed::Escape), None);
        assert_eq!(key_vk(Pressed::Backspace), None);
        assert_eq!(key_vk(Pressed::ShiftRight), Some(0x10));
        assert_eq!(key_vk(Pressed::Q), Some(b'Q'));
        assert_eq!(key_vk(Pressed::F10), Some(0x79));
    }
}
