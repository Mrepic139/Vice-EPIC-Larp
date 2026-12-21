//! Glass's key binding editor (`crate::keybind`): the Controls page's Key
//! bindings row opens it as a sheet rising from the bottom. Each action of
//! the game on foot, at the wheel and in its menus shows its keys; a click
//! waits for the next key or mouse button (Esc stops waiting, Backspace
//! puts the layout's own key back), keys that do two things turn red on
//! both rows, and Save writes `controls.ini` the way larp reads it, with a
//! backup first and Undo after. Classic keeps opening the file instead.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Id, Key, Label, PointerButton, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use super::App;
use super::glass::{fx, sheet, tokens::*, touch, widgets as gw};
use crate::keybind::{self, Group, Keys, Layout, Saved};

/// The editor while it is up.
struct Open {
    /// The layout and keys as the file had them when the sheet opened.
    layout: Layout,
    start: Keys,
    /// The keys as set in the sheet.
    keys: Keys,
    /// The action waiting for a key, and the modifiers held when it began.
    capture: Option<&'static str>,
    held: egui::Modifiers,
    /// What the last Save, Undo or read said, and whether it was a failure.
    said: Option<(String, bool)>,
    /// Nothing is written from it: a preview, or a file that could not be
    /// read (it is not written over).
    read_only: bool,
}

#[derive(Default)]
pub(super) struct KeySheet {
    open: Option<Open>,
    /// The last save, for its Undo (kept after the sheet closes).
    last: Option<(PathBuf, Saved)>,
    #[cfg(feature = "preview")]
    previewed: bool,
}

impl KeySheet {
    /// The sheet is up: the key files are read again as it closes.
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// What a click in the sheet asks for, done once it is drawn.
enum Act {
    Capture(&'static str),
    Save,
    Classic,
    Undo,
    Close,
}

/// The key a pressed key binds, as larp names it; none for a key larp
/// cannot read (or one the sheet keeps: Esc, Backspace).
pub(super) fn key_vk(key: Key) -> Option<u8> {
    use Key::*;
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
pub(super) fn button_vk(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Middle => Some(0x04),
        PointerButton::Extra1 => Some(0x05),
        PointerButton::Extra2 => Some(0x06),
        PointerButton::Primary | PointerButton::Secondary => None,
    }
}

/// What a key pressed while waiting does.
#[derive(Debug, PartialEq, Eq)]
enum Pressed {
    Bind(u8),
    Cancel,
    Default,
}

impl App {
    /// The Key bindings row's Edit: the sheet, with the file as it is now.
    pub(super) fn keys_sheet_open(&mut self) {
        let path = self.controls_ini();
        let (text, said) = match keybind::read(&path) {
            Ok(bytes) => (bytes.as_deref().map(keybind::decode), None),
            Err(e) => (None, Some((format!("{e}: the keys shown are the defaults, and Save is off."), true))),
        };
        let unreadable = said.is_some();
        let (layout, keys) = keybind::current(text.as_deref());
        self.keysheet.open = Some(Open {
            layout,
            start: keys.clone(),
            keys,
            capture: None,
            held: egui::Modifiers::NONE,
            said,
            read_only: unreadable,
        });
    }

    /// The file larp reads (`LARP_CONTROLS_INI`, as the launcher sets it).
    fn controls_ini(&self) -> PathBuf {
        self.paths.root.join("controls.ini")
    }

    /// While an action waits for a key: the frame's keys and buttons are the
    /// sheet's (no shortcut, no page change, no closing on Esc). Called
    /// before anything else reads them.
    pub(super) fn keys_capture(&mut self, ctx: &egui::Context) {
        let Some(open) = &mut self.keysheet.open else { return };
        let Some(name) = open.capture else { return };
        let held = open.held;
        let mut got: Option<Pressed> = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed, .. } => {
                    if *pressed && got.is_none() {
                        got = match key {
                            Key::Escape => Some(Pressed::Cancel),
                            Key::Backspace => Some(Pressed::Default),
                            k => key_vk(*k).map(Pressed::Bind),
                        };
                    }
                    false
                }
                egui::Event::PointerButton { button, pressed: true, .. } if got.is_none() => {
                    got = match button_vk(*button) {
                        Some(vk) => Some(Pressed::Bind(vk)),
                        // A click elsewhere stops waiting.
                        None if *button == PointerButton::Primary => Some(Pressed::Cancel),
                        None => None,
                    };
                    true
                }
                egui::Event::Text(_) => false,
                _ => true,
            });
            // A modifier alone may come only as the held set changing.
            let m = i.modifiers;
            if got.is_none() {
                got = if m.shift && !held.shift {
                    Some(Pressed::Bind(0x10))
                } else if m.ctrl && !held.ctrl {
                    Some(Pressed::Bind(0x11))
                } else if m.alt && !held.alt {
                    Some(Pressed::Bind(0x12))
                } else {
                    None
                };
            }
        });
        let Some(got) = got else { return };
        match got {
            Pressed::Bind(vk) => {
                open.keys.insert(name, vec![vk]);
            }
            Pressed::Default => {
                open.keys.insert(name, keybind::default_of(open.layout, name));
            }
            Pressed::Cancel => {}
        }
        open.capture = None;
        ctx.request_repaint();
    }

    /// The sheet, over everything else (Glass only).
    pub(super) fn keys_sheet(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "preview")]
        self.keys_preview();
        if !super::glass::on() {
            self.keysheet.open = None;
            return;
        }
        let playing = self.game.phase().busy();
        let can_undo = self.keysheet.last.is_some();
        let Some(open) = &mut self.keysheet.open else { return };
        let screen = ctx.content_rect();
        let w = 680.0f32.min(screen.width() - 48.0).max(420.0);
        let max_h = (screen.height() - 96.0).max(360.0);
        let shown = sheet::shown(ctx, Id::unique("keys-sheet"), None);
        let conflicts = keybind::conflicts(&open.keys);
        let changed = open.keys != open.start;
        let mut act: Option<Act> = None;
        let modal = egui::Modal::new(Id::unique("keys-sheet"))
            .area(egui::Modal::default_area(Id::unique("keys-sheet")).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, sheet::offset(shown))))
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(0x1C, 0x18, 0x31))
                    .stroke(Stroke::new(1.0, white(12)))
                    .corner_radius(R_SHEET)
                    .shadow(egui::Shadow { offset: [0, 18], blur: 60, spread: 0, color: shadow(0.6) })
                    .inner_margin(26.0),
            )
            .backdrop_color(sheet::backdrop(shown))
            .show(ctx, |ui| {
                ui.set_width(w - 52.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Key bindings").font(display(TITLE)).color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let now = keybind::layout_after(open.layout, &open.keys).name();
                        gw::chip(ui, now, TIDE, true);
                    });
                });
                ui.add(
                    Label::new(
                        RichText::new("Click a key to change it, then press the new key or mouse button. Esc stops, Backspace puts the default back. The game reads these at its next start.")
                            .font(body(FOOTNOTE))
                            .color(TEXT_2),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(max_h - 230.0).auto_shrink([false, true]).show(ui, |ui| {
                    for group in Group::ALL {
                        ui.add_space(4.0);
                        ui.label(RichText::new(group.title()).font(strong(FOOTNOTE)).color(TEXT_2));
                        gw::group(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (i, a) in keybind::rows(group).enumerate() {
                                if i > 0 {
                                    super::glass::rows::hairline(ui, 0.0);
                                }
                                let keys = keybind::shown(&open.keys, a.name);
                                let clash = conflicts.get(a.name);
                                let waiting = open.capture == Some(a.name);
                                if key_row(ui, a.name, a.label, &keys, clash.map(Vec::as_slice), waiting) {
                                    act = Some(Act::Capture(a.name));
                                }
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                let line = |ui: &mut egui::Ui, text: &str, colour: Color32| {
                    ui.add(Label::new(RichText::new(text).font(body(FOOTNOTE)).color(colour)).wrap());
                };
                if let Some((words, bad)) = &open.said {
                    line(ui, words, if *bad { ALERT } else { SIGNAL });
                } else if !conflicts.is_empty() {
                    let n = conflicts.len();
                    line(ui, &format!("{n} actions share a key with another (in red): give one of each pair another key to save."), ALERT);
                } else if playing {
                    line(ui, "Close the game first: it reads and writes controls.ini while it runs.", SODIUM);
                }
                ui.horizontal(|ui| {
                    let can_save = changed && conflicts.is_empty() && !playing && !open.read_only;
                    if gw::button(ui, None, "Save", true, can_save, false, 96.0).clicked() {
                        act = Some(Act::Save);
                    }
                    let classic = keybind::classic();
                    if gw::button(ui, None, "Reset to Classic PC", false, open.keys != classic, false, 0.0)
                        .on_hover_text("Every key back to Classic PC, the default. Save writes it.")
                        .clicked()
                    {
                        act = Some(Act::Classic);
                    }
                    if can_undo
                        && gw::button(ui, None, "Undo last save", false, !playing, false, 0.0)
                            .on_hover_text("controls.ini as it was before the last save (also kept as controls.ini.bak)")
                            .clicked()
                    {
                        act = Some(Act::Undo);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let words = if changed { "Cancel" } else { "Done" };
                        if gw::button(ui, None, words, false, true, false, 0.0).clicked() {
                            act = Some(Act::Close);
                        }
                    });
                });
            });
        sheet::step_back(ctx, shown);
        if modal.should_close() && act.is_none() {
            act = Some(Act::Close);
        }
        let Some(act) = act else { return };
        ctx.request_repaint();
        let path = self.controls_ini();
        let Some(open) = &mut self.keysheet.open else { return };
        match act {
            Act::Capture(name) => {
                open.capture = if open.capture == Some(name) { None } else { Some(name) };
                open.held = ctx.input(|i| i.modifiers);
                open.said = None;
            }
            Act::Classic => {
                open.keys = keybind::classic();
                open.capture = None;
                open.said = None;
            }
            Act::Close => self.keysheet.open = None,
            Act::Save => match keybind::save(&path, &open.keys) {
                Ok(saved) => {
                    let text = std::fs::read(&path).ok().map(|b| keybind::decode(&b));
                    let (layout, keys) = keybind::current(text.as_deref());
                    open.layout = layout;
                    open.start = keys.clone();
                    open.keys = keys;
                    open.said = Some(("Saved. The old file is kept as controls.ini.bak; the next start uses these keys.".to_owned(), false));
                    if let Some(saved) = saved {
                        self.keysheet.last = Some((path, saved));
                    }
                }
                Err(e) => open.said = Some((e, true)),
            },
            Act::Undo => {
                let Some((at, saved)) = &self.keysheet.last else { return };
                match keybind::undo(at, saved) {
                    Ok(()) => {
                        let text = std::fs::read(at).ok().map(|b| keybind::decode(&b));
                        let (layout, keys) = keybind::current(text.as_deref());
                        open.layout = layout;
                        open.start = keys.clone();
                        open.keys = keys;
                        open.capture = None;
                        open.said = Some(("Undone: controls.ini is as it was before that save.".to_owned(), false));
                        self.keysheet.last = None;
                    }
                    Err(e) => open.said = Some((e, true)),
                }
            }
        }
    }

    /// `LARPCITY_PREVIEW_KEYS=sheet|capture|conflict` (preview builds only):
    /// the sheet open over the Controls page with the keys of the preview
    /// folder's file, waiting for a key on Jump (`capture`), or with Crouch
    /// moved onto Jump's key (`conflict`). Nothing is written.
    #[cfg(feature = "preview")]
    fn keys_preview(&mut self) {
        if std::mem::replace(&mut self.keysheet.previewed, true) {
            return;
        }
        let Ok(kind) = std::env::var("LARPCITY_PREVIEW_KEYS") else { return };
        self.keys_sheet_open();
        let Some(open) = &mut self.keysheet.open else { return };
        open.read_only = true;
        match kind.as_str() {
            "capture" => open.capture = Some("sprint"),
            "conflict" => {
                let space = keybind::shown(&open.keys, "sprint");
                open.keys.insert("reload", space);
            }
            _ => {}
        }
    }
}

/// An action's row: its name (and what else its key does, in red), its
/// keys as one chip at the right. True when the chip is clicked.
fn key_row(ui: &mut egui::Ui, name: &str, label: &str, keys: &[u8], clash: Option<&[&str]>, waiting: bool) -> bool {
    let width = ui.available_width();
    let h = if clash.is_some() { 50.0 } else { 40.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter();
    let words = if waiting {
        "Press a key…".to_owned()
    } else if keys.is_empty() {
        "Not set".to_owned()
    } else {
        keys.iter().map(|&k| keybind::cap(k)).collect::<Vec<_>>().join("  ·  ")
    };
    let font = strong(CAPTION + 1.0);
    let ink = if waiting { TIDE } else if clash.is_some() { ALERT } else if keys.is_empty() { TEXT_3 } else { TEXT };
    let galley = p.layout_no_wrap(words, font, ink);
    let chip_w = (galley.size().x + 26.0).max(72.0);
    let chip = egui::Rect::from_center_size(pos2(rect.right() - chip_w / 2.0, rect.center().y), vec2(chip_w, 28.0));
    let response = ui.interact(chip, Id::unique(("keys-chip", name)), Sense::click());
    let t = touch::touch(ui, &response, true, 1.0);
    let light = t.light();
    let (fill, rim) = if waiting {
        (fade(TIDE, 0.14), TIDE)
    } else if clash.is_some() {
        (fade(ALERT, 0.14 + 0.08 * light), fade(ALERT, 0.55 + 0.3 * light))
    } else {
        (white((8.0 + 6.0 * light) as u8), white((10.0 + 10.0 * light) as u8))
    };
    let r = super::theme::scaled(chip, t.scale).translate(t.lift);
    let p = ui.painter();
    p.rect_filled(r, corner(pill(r.height())), fill);
    p.rect_stroke(r, corner(pill(r.height())), Stroke::new(if waiting { 1.5 } else { 1.0 }, rim), StrokeKind::Inside);
    // Lit like a button: the light from above, the spotlight, a sheen as
    // the pointer comes in, a ripple when pressed.
    let tint = if waiting { TIDE } else if clash.is_some() { ALERT } else { Color32::WHITE };
    p.add(egui::Shape::mesh(fx::over(r, pill(r.height()), light, &t.fx, tint, 0.8)));
    p.galley(r.center() - galley.size() / 2.0, galley, ink);
    let text_top = if clash.is_some() { rect.top() + 7.0 } else { rect.center().y - 9.0 };
    p.text(pos2(rect.left(), text_top), egui::Align2::LEFT_TOP, label, body(BODY), TEXT);
    if let Some(with) = clash {
        let also = format!("Also used by {}", with.join(", "));
        let max = (chip.left() - rect.left() - 16.0).max(80.0);
        let job = egui::text::LayoutJob::simple_singleline(also, body(CAPTION), ALERT);
        let mut job = job;
        job.wrap = egui::text::TextWrapping::truncate_at_width(max);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left(), rect.top() + 28.0), g, ALERT);
    }
    gw::focus_ring(ui, &response, chip, pill(28.0));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if keys.is_empty() || waiting {
        response
    } else {
        response.on_hover_text("Click, then press the new key")
    };
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_the_sheet_binds_is_one_the_game_reads_by_name() {
        let mut bound = 0;
        for &key in Key::ALL {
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
        // Shoot and aim stay on the main buttons; the sheet keeps Esc and
        // Backspace for itself.
        assert_eq!(button_vk(PointerButton::Primary), None);
        assert_eq!(button_vk(PointerButton::Secondary), None);
        assert_eq!(key_vk(Key::Escape), None);
        assert_eq!(key_vk(Key::Backspace), None);
        assert_eq!(key_vk(Key::ShiftRight), Some(0x10));
        assert_eq!(key_vk(Key::Q), Some(b'Q'));
        assert_eq!(key_vk(Key::F10), Some(0x79));
    }
}
