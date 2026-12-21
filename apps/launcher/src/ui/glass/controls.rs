//! Glass's Controls page: what you play with, drawn and changed where it is
//! drawn. The keyboard (`keyboard`) shows what each key does on foot, at the
//! wheel or in the menus; a word is dragged from one key to another, or a
//! key is clicked and the new one pressed, and what was there swaps over.
//! The controller (`padview`) lights as the real one is held, and its
//! sticks' dead zones and curves are dragged on dials that show what the
//! game is given. Every change is written to `controls.ini` as it is made,
//! with the file from before the first one kept beside it, and Undo steps
//! back through them.

use eframe::egui::{self, CursorIcon, Id, Key as Pressed, Label, Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::super::{App, anim, pages};
use super::tokens::*;
use super::{bench, keyboard, padview, widgets as glass};
use crate::keybind::{self, Group, Keys, Saved, Sticks};
use crate::motion;
use crate::pad;

/// A change that can be taken back: the keys or the sticks as they were,
/// and the file.
enum Past {
    Keys(Keys, Saved),
    Sticks(Sticks, Saved),
}

/// A modifier pressed while an action waits for its key: it is the key only
/// if it is let go with nothing pressed beside it, so Alt+Tab puts nothing
/// on Alt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Lone {
    /// The modifier down, and whether it still stands alone.
    down: Option<(u8, bool)>,
}

impl Lone {
    fn press(&mut self, vk: u8) {
        self.down.get_or_insert((vk, true));
    }

    /// Another key goes down beside it.
    fn spoil(&mut self) {
        if let Some((_, alone)) = &mut self.down {
            *alone = false;
        }
    }

    /// The modifier it is, once `held` says it was let go alone.
    fn settle(&mut self, held: impl Fn(u8) -> bool) -> Option<u8> {
        let (vk, alone) = self.down.filter(|(vk, _)| !held(*vk))?;
        self.down = None;
        alone.then_some(vk)
    }
}

/// A word on its way between two keys.
struct Flight {
    word: &'static str,
    from: u8,
    to: u8,
    since: f64,
}

#[derive(Default)]
pub(in crate::ui) struct ControlsView {
    /// When the file was last read.
    stamp: Option<pages::KeyStamp>,
    keys: Keys,
    sticks: Sticks,
    /// Why nothing can be changed: the file could not be read.
    closed: Option<String>,
    group: Option<Group>,
    /// With the device left to F10: the pad is on show, not the keyboard.
    show_pad: bool,
    /// The action waiting for its new key, the key it gives up, and the
    /// modifiers held as it began.
    waiting: Option<(&'static str, Option<u8>, Modifiers)>,
    lone: Lone,
    /// The word being dragged, and the key it is dragged from.
    drag: Option<(&'static str, u8)>,
    past: Vec<Past>,
    backed_up: bool,
    said: Option<(String, bool)>,
    landed: Option<(u8, f64)>,
    refused: Option<(u8, f64)>,
    flights: Vec<Flight>,
    /// The dial or the curve being dragged (0, 1: the dials; 2, 3: the
    /// curves), and the sticks as they were when it began.
    pulling: Option<(usize, Sticks)>,
    /// The drift being measured: since when, and the farthest each stick was.
    drift: Option<(f64, [f32; 2])>,
}

/// The line under the sticks when nothing else is said.
const STICKS_REST: &str = "Drag the amber dot for the dead zone, the dot on the line for the curve. Used from the next start.";

/// How long the sticks are watched for drift.
const DRIFT_SECS: f64 = 2.0;
const FLIGHT_SECS: f32 = 0.45;

impl ControlsView {
    /// The page is not on show (or the game runs): nothing waits for a key.
    pub(in crate::ui) fn rest(&mut self) {
        self.waiting = None;
        self.drag = None;
        self.drift = None;
    }

    /// A key is being picked: the next one pressed is it.
    pub(in crate::ui) fn waits(&self) -> bool {
        self.waiting.is_some()
    }

    fn group(&self) -> Group {
        self.group.unwrap_or(Group::OnFoot)
    }

    fn number(&self, i: usize) -> f32 {
        let v = self.sticks.0[i].trim();
        if i < 2 { (v.parse::<f32>().unwrap_or(0.0) / 100.0).clamp(0.0, pad::MOST_DEAD) } else { v.parse::<f32>().unwrap_or(1.0).clamp(pad::CURVES.0, pad::CURVES.1) }
    }

    fn set_number(&mut self, i: usize, v: f32) {
        self.sticks.0[i] = if i < 2 {
            let p = (v * 100.0).round();
            if p < 1.0 { String::new() } else { format!("{p:.0}") }
        } else if (v - 1.0).abs() < 0.02 {
            String::new()
        } else {
            format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_owned()
        };
    }
}

impl App {
    fn controls_path(&self) -> std::path::PathBuf {
        self.paths.root.join("controls.ini")
    }

    /// The file as it is now, onto the page: as the page is entered, and as
    /// the window comes back to the front (it may have been changed by hand,
    /// or by the game).
    fn controls_follow(&mut self, ctx: &egui::Context) {
        let stamp = pages::KeyStamp { entered: self.page_since, focused: ctx.input(|i| i.focused) };
        let was = self.controls.stamp.replace(stamp);
        if !pages::key_files_due(was, stamp) {
            return;
        }
        let (text, closed) = match keybind::read(&self.controls_path()) {
            Ok(b) => (b.as_deref().map(keybind::decode).unwrap_or_default(), None),
            Err(e) => (String::new(), Some(e)),
        };
        let (_, keys) = keybind::current(Some(&text));
        let sticks = keybind::sticks(&text);
        let c = &mut self.controls;
        c.closed = closed;
        if keys != c.keys || sticks != c.sticks || was.is_none_or(|w| w.entered != stamp.entered) {
            // Another hand's file: what was undone before it is not its.
            if keys != c.keys || sticks != c.sticks {
                c.past.clear();
                c.backed_up = false;
            }
            (c.keys, c.sticks) = (keys, sticks);
            c.said = None;
            c.waiting = None;
        }
    }

    /// Why nothing can be changed now, if so.
    fn controls_held(&self) -> Option<String> {
        if self.game.phase().busy() {
            return Some("Close the game first: it writes controls.ini while it runs.".into());
        }
        self.controls.closed.as_ref().map(|e| format!("{e}. Nothing is written over it."))
    }

    /// The keys now on the page, written; the ones before kept for Undo.
    fn controls_write_keys(&mut self, new: Keys) -> bool {
        if let Some(why) = self.controls_held() {
            self.controls.said = Some((why, true));
            return false;
        }
        match keybind::save(&self.controls_path(), &new, !self.controls.backed_up) {
            Ok(saved) => {
                let c = &mut self.controls;
                c.backed_up = true;
                let before = std::mem::replace(&mut c.keys, new);
                c.past.extend(saved.map(|s| Past::Keys(before, s)));
                true
            }
            Err(e) => {
                self.controls.said = Some((e, true));
                false
            }
        }
    }

    fn controls_write_sticks(&mut self, before: Sticks) -> bool {
        let done = match self.controls_held() {
            Some(why) => Err(why),
            None => keybind::save_sticks(&self.controls_path(), &self.controls.sticks, !self.controls.backed_up),
        };
        let c = &mut self.controls;
        match done {
            Ok(saved) => {
                c.backed_up = true;
                c.said = None;
                c.past.extend(saved.map(|s| Past::Sticks(before, s)));
                true
            }
            Err(why) => {
                c.said = Some((why, true));
                c.sticks = before;
                false
            }
        }
    }

    /// One step back: the file as it was before the last change, byte for
    /// byte. One that cannot be taken back now can be tried again.
    fn controls_undo(&mut self) {
        let held = self.controls_held();
        let path = self.controls_path();
        let c = &mut self.controls;
        let Some(past) = c.past.pop() else { return };
        let (Past::Keys(_, saved) | Past::Sticks(_, saved)) = &past;
        if let Some(why) = held.or_else(|| keybind::undo(&path, saved).err()) {
            c.said = Some((why, true));
            c.past.push(past);
            return;
        }
        match past {
            Past::Keys(keys, _) => c.keys = keys,
            Past::Sticks(sticks, _) => c.sticks = sticks,
        }
        c.said = Some(("Taken back.".into(), false));
    }

    /// `name` onto the key `to`, in place of `from`: written, with the words
    /// flying between the keys; or refused, with why.
    fn controls_bind(&mut self, ctx: &egui::Context, name: &'static str, from: Option<u8>, to: u8) {
        let now = anim::now(ctx);
        ctx.request_repaint();
        let old = from.or(keybind::shown(&self.controls.keys, name).first().copied());
        let group = self.controls.group();
        match keybind::bind(&self.controls.keys, name, from, to) {
            Ok(done) if done.keys == self.controls.keys => {}
            Ok(done) => {
                let label = keybind::action(name).map_or("", |a| a.label);
                let taken: Vec<&'static str> = keybind::on_view(group)
                    .filter(|a| a.name != name && keybind::shown(&self.controls.keys, a.name).contains(&to) && !keybind::shown(&done.keys, a.name).contains(&to))
                    .map(|a| keybind::short(a.name, group))
                    .collect();
                if !self.controls_write_keys(done.keys) {
                    self.controls.refused = Some((to, now));
                    return;
                }
                let c = &mut self.controls;
                let mut words = format!("{label} is on {} now.", keybind::cap(to));
                if !done.swapped.is_empty() {
                    words.push_str(&format!(" {} took its old key.", done.swapped.join(" and ")));
                }
                if !done.bare.is_empty() {
                    words.push_str(&format!(" {} has no key: give it one.", done.bare.join(" and ")));
                }
                c.said = Some((words, !done.bare.is_empty()));
                c.landed = Some((to, now));
                if let Some(old) = old {
                    c.flights.push(Flight { word: keybind::short(name, group), from: old, to, since: now });
                    for w in taken {
                        c.flights.push(Flight { word: w, from: to, to: old, since: now });
                    }
                }
            }
            Err(why) => {
                self.controls.said = Some((why, true));
                self.controls.refused = Some((to, now));
            }
        }
    }

    /// While an action waits for its key, the frame's keys and buttons are
    /// the page's: called before any shortcut reads them.
    pub(in crate::ui) fn controls_capture(&mut self, ctx: &egui::Context) {
        let Some((name, from, held)) = self.controls.waiting else {
            self.controls.lone = Lone::default();
            return;
        };
        // Another window came to the front: nothing is waited for.
        if !ctx.input(|i| i.focused) {
            self.controls.waiting = None;
            return;
        }
        #[derive(Clone, Copy)]
        enum Got {
            Key(u8),
            Default,
            Stop,
        }
        const MODIFIERS: [u8; 3] = [0x10, 0x11, 0x12];
        let mut got: Option<Got> = None;
        let lone = &mut self.controls.lone;
        ctx.input_mut(|i| {
            let m = i.modifiers;
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed, modifiers, .. } => {
                    if *pressed && got.is_none() {
                        match (key, keyboard::key_vk(*key)) {
                            (Pressed::Escape, _) => got = Some(Got::Stop),
                            (Pressed::Backspace, _) => got = Some(Got::Default),
                            (_, Some(vk)) if MODIFIERS.contains(&vk) => lone.press(vk),
                            // With Alt it is the window's own (Alt+Tab,
                            // Alt+Enter), not a key for the game.
                            _ if modifiers.alt => lone.spoil(),
                            (_, vk) => {
                                lone.spoil();
                                got = vk.map(Got::Key);
                            }
                        }
                    }
                    false
                }
                egui::Event::PointerButton { button, pressed: true, .. } if got.is_none() && *button != PointerButton::Primary => {
                    got = keyboard::button_vk(*button).map(Got::Key);
                    true
                }
                egui::Event::Text(_) => false,
                _ => true,
            });
            if got.is_none() {
                for (now, before, vk) in [(m.shift, held.shift, 0x10), (m.ctrl, held.ctrl, 0x11), (m.alt, held.alt, 0x12)] {
                    if now && !before {
                        lone.press(vk);
                    }
                }
                got = lone.settle(|vk| match vk {
                    0x10 => m.shift,
                    0x11 => m.ctrl,
                    _ => m.alt,
                }).map(Got::Key);
            }
        });
        match got {
            None => {}
            Some(Got::Stop) => self.controls.waiting = None,
            Some(Got::Key(vk)) => {
                self.controls.waiting = None;
                self.controls_bind(ctx, name, from, vk);
            }
            Some(Got::Default) => {
                self.controls.waiting = None;
                match keybind::put_back(&self.controls.keys, name) {
                    Ok(done) => {
                        if self.controls_write_keys(done.keys) {
                            let mut words = format!("{} has its own keys again.", keybind::action(name).map_or("It", |a| a.label));
                            if !done.bare.is_empty() {
                                words.push_str(&format!(" {} has no key: give it one.", done.bare.join(" and ")));
                            }
                            self.controls.said = Some((words, !done.bare.is_empty()));
                        }
                    }
                    Err(why) => self.controls.said = Some((why, true)),
                }
            }
        }
    }

    /// Whether the pad is what the page draws.
    pub(in crate::ui) fn controls_pad(&self) -> bool {
        match self.settings.controls.as_str() {
            "kbm" => false,
            "" => self.controls.show_pad,
            _ => true,
        }
    }

    /// The page's options, in its column.
    pub(in crate::ui) fn glass_controls(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.controls_follow(&ctx);
        self.device_tiles(ui);
        ui.add_space(20.0);
        if self.controls_pad() {
            self.pad_section(ui);
            // On a wide window the sticks stand beside the pad, in the panel.
            if !bench::panel_on(&ctx) {
                self.stick_section(ui);
            }
        } else {
            self.keyboard_section(ui);
            if !bench::panel_on(&ctx) {
                glass::card_with(ui, "What each key does", |_| {}, |ui| self.action_list(ui));
            }
        }
    }

    /// What you play with: a tile each, drawn.
    fn device_tiles(&mut self, ui: &mut Ui) {
        super::play::land(ui, "Play with");
        const CHOICES: [(&str, &str, &str); 4] = [
            ("kbm", "Keyboard and mouse", "Mouse look, WASD"),
            ("xbox", "Xbox controller", "Xbox prompts in game"),
            ("playstation", "PlayStation controller", "PlayStation prompts in game"),
            ("", "Decide in game", "F10, Controls"),
        ];
        let gap = 12.0;
        let across = if ui.available_width() < 700.0 { 2 } else { 4 };
        let w = (ui.available_width() - gap * (across as f32 - 1.0)) / across as f32;
        let h = 102.0;
        let rows = CHOICES.len().div_ceil(across);
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (h + gap) - gap), Sense::hover());
        for (i, (key, name, about)) in CHOICES.into_iter().enumerate() {
            let r = Rect::from_min_size(room.min + vec2((i % across) as f32 * (w + gap), (i / across) as f32 * (h + gap)), vec2(w, h));
            let id = Id::unique(("g-device", key));
            let response = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let on = self.settings.controls == key;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            let t = anim::toward(ui.ctx(), id.with("on"), on, 0.25);
            let over = anim::toward(ui.ctx(), id.with("over"), response.hovered(), 0.15);
            let r2 = r.translate(vec2(0.0, -2.0 * over));
            let p = ui.painter();
            p.rect_filled(r2, corner(R_GROUP), mix(mix(BAY_NIGHT, TEXT, 0.07 + 0.04 * over), accent(), 0.10 * t));
            p.rect_stroke(r2, corner(R_GROUP), Stroke::new(1.0 + 0.8 * t, mix(white(12), accent(), t)), StrokeKind::Inside);
            device_glyph(p, Rect::from_min_size(r2.min + vec2(16.0, 14.0), vec2(54.0, 34.0)), key, mix(TEXT_2, accent(), t));
            let words = p.with_clip_rect(r2.shrink(8.0).intersect(ui.clip_rect()));
            words.text(r2.left_bottom() + vec2(16.0, -36.0), egui::Align2::LEFT_CENTER, name, strong(14.0), TEXT);
            words.text(r2.left_bottom() + vec2(16.0, -18.0), egui::Align2::LEFT_CENTER, about, body(12.0), TEXT_2);
            glass::focus_ring(ui, &response, r, R_GROUP);
            if response.clicked() {
                self.settings.controls = key.to_owned();
                self.controls.waiting = None;
            }
        }
    }

    /// Undo, and the layouts to start from, beside a section's title.
    fn controls_trailing(&mut self, ui: &mut Ui, keys: bool) {
        let held = self.controls_held().is_some();
        if glass::button(ui, None, "Undo", false, !self.controls.past.is_empty() && !held, false, 0.0).clicked() {
            self.controls_undo();
        }
        if keys {
            let classic = keybind::classic();
            if glass::button(ui, None, "Default keys", false, self.controls.keys != classic && !held, false, 0.0)
                .on_hover_text("Every key back to Classic PC. Undo takes it back.")
                .clicked()
                && self.controls_write_keys(classic)
            {
                self.controls.said = Some(("Every key is the default again.".into(), false));
            }
        }
    }

    // --------------------------------------------------------- keyboard ---

    fn keyboard_section(&mut self, ui: &mut Ui) {
        super::play::land(ui, "Your keys");
        let mut group = self.controls.group();
        glass::section_head(ui, "Your keys", "", |ui| self.controls_trailing(ui, true));
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let mut word = match group {
                Group::OnFoot => "foot",
                Group::Driving => "wheel",
                Group::Menus => "menus",
            }
            .to_owned();
            if glass::segmented(ui, "g-keys-view", &mut word, &[("foot", "On foot", None), ("wheel", "At the wheel", None), ("menus", "Menus", None)]).changed() {
                group = match word.as_str() {
                    "wheel" => Group::Driving,
                    "menus" => Group::Menus,
                    _ => Group::OnFoot,
                };
                self.controls.group = Some(group);
                self.controls.waiting = None;
                self.controls.flights.clear();
            }
            if self.settings.controls.is_empty() && glass::button(ui, None, "Show the controller", false, true, false, 0.0).clicked() {
                self.controls.show_pad = true;
            }
        });
        ui.add_space(10.0);
        self.board(ui, group);
        ui.add_space(8.0);
        self.controls_line(ui, "Drag a word to another key, or click a key and press the new one.");
        ui.add_space(26.0);
    }

    /// The line under a drawing: what waits, what was done, or `rest`.
    fn controls_line(&self, ui: &mut Ui, rest: &str) {
        let (words, ink) = if let Some((name, ..)) = self.controls.waiting {
            let label = keybind::action(name).map_or("", |a| a.label);
            (format!("{label}: press the new key or mouse button. Esc stops, Backspace gives the default."), accent())
        } else if let Some((said, bad)) = &self.controls.said {
            (said.clone(), if *bad { SODIUM } else { SIGNAL })
        } else if let Some(why) = self.controls_held() {
            (why, SODIUM)
        } else {
            (rest.to_owned(), TEXT_2)
        };
        ui.add(Label::new(RichText::new(words).font(body(BODY)).color(ink)).wrap());
    }

    fn board(&mut self, ui: &mut Ui, group: Group) {
        let ctx = ui.ctx().clone();
        let u = (ui.available_width() / keyboard::SIZE.0).min(62.0);
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), keyboard::SIZE.1 * u), Sense::hover());
        let origin = pos2(room.center().x - keyboard::SIZE.0 * u / 2.0, room.top());
        if !ui.is_rect_visible(room) {
            return;
        }
        let now = anim::now(&ctx);
        let colour = padview::colour_of(group);
        let keys = keyboard::keys();
        // What each key does in this view.
        let does: Vec<Vec<&'static str>> = keys
            .iter()
            .map(|k| {
                let mut on: Vec<&'static str> = keybind::on_view(group)
                    .filter(|a| keybind::shown(&self.controls.keys, a.name).iter().any(|vk| k.is(*vk)))
                    .map(|a| a.name)
                    .collect();
                // The mouse's two buttons are always these.
                if group == Group::OnFoot && on.is_empty() {
                    match k.shape {
                        keyboard::Form::Left => on.push("shoot_key"),
                        keyboard::Form::Right => on.push("aim_key"),
                        _ => {}
                    }
                }
                on
            })
            .collect();
        let fixed = |k: &keyboard::Key| matches!(k.shape, keyboard::Form::Left | keyboard::Form::Right | keyboard::Form::Blank);
        let real = ctx.input(|i| {
            let mut down: Vec<u8> = i.keys_down.iter().filter_map(|k| keyboard::key_vk(*k)).collect();
            let m = i.modifiers;
            down.extend([(m.shift, 0x10), (m.ctrl, 0x11), (m.alt, 0x12)].into_iter().filter(|(on, _)| *on).map(|(_, vk)| vk));
            if i.key_down(Pressed::Escape) {
                down.push(0x1B);
            }
            if i.key_down(Pressed::Backspace) {
                down.push(0x08);
            }
            down
        });
        let pointer = ctx.pointer_latest_pos();
        let (waiting, drag) = (self.controls.waiting, self.controls.drag);
        let asked = waiting.map(|(n, ..)| n).or(drag.map(|(n, _)| n));
        let mut act: Option<(&'static str, Option<u8>, u8)> = None;
        keyboard::mouse(ui.painter(), origin, u);
        let mut top: Vec<usize> = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let r = k.rect(origin, u);
            let response = ui.interact(r, Id::unique(("g-key", i)), if fixed(k) { Sense::hover() } else { Sense::click_and_drag() });
            let words = does[i].iter().map(|n| keybind::short(n, group)).collect::<Vec<_>>();
            let mut said: Vec<&str> = Vec::new();
            for w in &words {
                if !said.contains(w) {
                    said.push(w);
                }
            }
            let picked = asked.is_some_and(|n| does[i].contains(&n)) && !fixed(k);
            let shut = asked.is_some_and(|n| fixed(k) || keybind::kept_from(n, k.codes[0]).is_some());
            let over = response.hovered() || (drag.is_some() && pointer.is_some_and(|at| r.contains(at)));
            let down = real.iter().any(|vk| k.is(*vk)) || response.is_pointer_button_down_on();
            let id = Id::unique(("g-key-look", i));
            let to = |part: &str, on: bool, secs: f32| anim::toward(&ctx, id.with(part), on, secs);
            let mut look = keyboard::Look {
                hover: to("hover", over && !shut, 0.12),
                held: to("held", down, 0.07),
                bound: to("bound", !does[i].is_empty(), 0.25),
                picked: to("picked", picked, 0.18),
                closed: to("closed", shut, 0.2),
            };
            // The key that waits breathes.
            if picked && waiting.is_some() {
                look.picked *= anim::ambient_phase(&ctx, 1.2).map_or(1.0, |t| 0.62 + 0.38 * (std::f32::consts::TAU * t).cos().abs());
            }
            // A key that was refused shakes its head.
            let shake = self.controls.refused.filter(|(vk, _)| k.is(*vk)).map_or(0.0, |(_, at)| {
                let t = (now - at) as f32 / 0.4;
                if t < 1.0 && !anim::reduced(&ctx) {
                    ctx.request_repaint();
                    (t * 26.0).sin() * 5.0 * (1.0 - t)
                } else {
                    0.0
                }
            });
            let words = said.join(" · ");
            if look.held > 0.01 || look.hover > 0.5 {
                top.push(i);
            }
            keyboard::key(ui.painter(), k, r.translate(vec2(shake, 0.0)), look, &words, colour);
            if fixed(k) {
                if k.shape != keyboard::Form::Blank {
                    response.on_hover_text(if k.shape == keyboard::Form::Left { "Shoot. The two mouse buttons stay as they are." } else { "Aim. The two mouse buttons stay as they are." });
                }
                continue;
            }
            let name = keybind::cap(k.codes[0]);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {}", if words.is_empty() { "nothing" } else { &words })));
            glass::focus_ring(ui, &response, r, 8.0);
            let first = does[i].first().copied();
            let mine = |n: &str| keybind::shown(&self.controls.keys, n).into_iter().find(|vk| k.is(*vk));
            if response.drag_started()
                && let Some(n) = first
                && let Some(vk) = mine(n)
            {
                self.controls.drag = Some((n, vk));
                self.controls.waiting = None;
                self.controls.said = None;
            } else if response.clicked() {
                match (waiting, first) {
                    // The key it waits for, clicked instead of pressed.
                    (Some((n, from, _)), _) if !does[i].contains(&n) => act = Some((n, from, k.codes[0])),
                    (Some(_), _) => self.controls.waiting = None,
                    (None, Some(n)) => {
                        self.controls.waiting = Some((n, mine(n), ctx.input(|i| i.modifiers)));
                        self.controls.said = None;
                    }
                    (None, None) => {
                        let why = keybind::kept_keys().find(|(vk, _)| k.is(*vk)).map(|(_, what)| format!("{name} is kept for {what}."));
                        self.controls.said = Some((why.unwrap_or_else(|| format!("{name} is free. Drag a word here to use it.")), false));
                    }
                }
            } else if self.controls.drag.is_none() {
                let tip = match (words.is_empty(), keybind::kept_keys().find(|(vk, _)| k.is(*vk))) {
                    (false, _) => does[i].iter().filter_map(|n| keybind::action(n)).map(|a| a.label).collect::<Vec<_>>().join(", "),
                    (true, Some((_, what))) => format!("Kept for {what}"),
                    (true, None) => "Free".to_owned(),
                };
                response.on_hover_cursor(CursorIcon::Grab).on_hover_text(tip);
            }
        }
        // The ring where a word landed, the words in the air, the one held.
        let centre = |vk: u8| keys.iter().find(|k| k.is(vk)).map(|k| k.rect(origin, u));
        let p = ui.painter();
        if let Some((vk, at)) = self.controls.landed
            && let Some(r) = centre(vk)
        {
            let t = ((now - at) as f32 - FLIGHT_SECS * 0.8) / 0.5;
            if t < 1.0 && !anim::reduced(&ctx) {
                ctx.request_repaint();
                if t > 0.0 {
                    keyboard::landed(p, r, t, colour);
                }
            }
        }
        let secs = anim::secs(&ctx, FLIGHT_SECS);
        self.controls.flights.retain(|f| ((now - f.since) as f32) < secs);
        for f in &self.controls.flights {
            if let (Some(a), Some(b)) = (centre(f.from), centre(f.to)) {
                ctx.request_repaint();
                keyboard::word(p, a.center(), b.center(), motion::progress((now - f.since) as f32, secs), f.word, colour);
            }
        }
        if let Some((n, from)) = self.controls.drag {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            if let Some(at) = pointer {
                keyboard::word(p, at, at, 1.0, keybind::short(n, group), accent());
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.controls.drag = None;
                let onto = pointer.and_then(|at| keys.iter().find(|k| !matches!(k.shape, keyboard::Form::Blank) && k.rect(origin, u).contains(at)));
                if let Some(k) = onto.filter(|k| !k.is(from)) {
                    act = Some((n, Some(from), k.codes[0]));
                }
            }
        }
        if let Some((n, from, to)) = act {
            self.controls.waiting = None;
            self.controls_bind(&ctx, n, from, to);
        }
    }

    /// Every action of the view with its keys: a click waits for its key.
    fn action_list(&mut self, ui: &mut Ui) {
        let group = self.controls.group();
        let colour = padview::colour_of(group);
        let ctx = ui.ctx().clone();
        let rows: Vec<(&'static str, &'static str)> = keybind::on_view(group).map(|a| (a.name, a.label)).collect();
        // A change here never puts two things on a key; a file written by
        // hand may.
        let clashes = keybind::conflicts(&self.controls.keys);
        for (name, label) in rows {
            let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            let waits = self.controls.waiting.is_some_and(|(n, ..)| n == name);
            let over = anim::toward(&ctx, response.id.with("over"), response.hovered() || waits, 0.12);
            let p = ui.painter().with_clip_rect(r.expand(6.0).intersect(ui.clip_rect()));
            p.rect_filled(r.expand2(vec2(6.0, 0.0)), corner(8.0), white((6.0 * over).round() as u8));
            p.text(r.left_center(), egui::Align2::LEFT_CENTER, label, body(BODY), if waits { accent() } else { TEXT });
            let keys = keybind::shown(&self.controls.keys, name);
            let clash = clashes.get(name);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let mut x = r.right();
            let caps: Vec<String> = if waits { vec!["press a key".into()] } else if keys.is_empty() { vec!["none".into()] } else { keys.iter().rev().map(|k| keybind::cap(*k)).collect() };
            for c in caps {
                let words = p.layout_no_wrap(c, strong(12.0), TEXT);
                let w = (words.size().x + 14.0).max(26.0);
                let k = Rect::from_min_max(pos2(x - w, r.center().y - 11.0), pos2(x, r.center().y + 11.0));
                let ink = if waits { accent() } else if keys.is_empty() { SODIUM } else if clash.is_some() { ALERT } else { colour };
                p.rect_filled(k.translate(vec2(0.0, 2.0)), corner(6.0), fade(ink, 0.25));
                p.rect_filled(k, corner(6.0), mix(mix(BAY_NIGHT, TEXT, 0.12), ink, 0.20));
                p.galley_with_override_text_color(k.center() - words.size() / 2.0, words, if waits || keys.is_empty() { ink } else { TEXT });
                x -= w + 6.0;
            }
            glass::focus_ring(ui, &response, r, 8.0);
            let response = match clash {
                Some(also) => response.on_hover_text(format!("Its key also does: {}. Click for another.", also.join(", "))),
                None => response,
            };
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.controls.said = None;
                self.controls.waiting = if waits { None } else { Some((name, None, ctx.input(|i| i.modifiers))) };
            }
        }
    }

    // -------------------------------------------------------------- pad ---

    fn pad_section(&mut self, ui: &mut Ui) {
        super::play::land(ui, "Your controller");
        let ps = self.settings.controls == "playstation";
        let now = self.padnav.pad();
        glass::section_head(ui, "Your controller", "", |ui| {
            if self.settings.controls.is_empty() && glass::button(ui, None, "Show the keyboard", false, true, false, 0.0).clicked() {
                self.controls.show_pad = false;
            }
        });
        let h = (ui.available_width() * 0.46).clamp(290.0, 480.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        if ui.is_rect_visible(r) {
            padview::draw(ui.painter(), r.shrink2(vec2(8.0, 4.0)), ps, now, keybind::pad_does);
        }
        let words = match (now.is_some(), ps) {
            (true, _) => "Live: press a button, or hold B to go back. This is the game's Default scheme; its own Controller settings change it.",
            (false, true) => "What each button does under the game's Default scheme; its own Controller settings change it.",
            (false, false) => "Connect a controller to see it live. This is the game's Default scheme; its own Controller settings change it.",
        };
        ui.add(Label::new(RichText::new(words).font(body(BODY)).color(TEXT_2)).wrap());
        ui.add_space(26.0);
    }

    fn stick_section(&mut self, ui: &mut Ui) {
        super::play::land(ui, "Your sticks");
        self.sticks_head(ui);
        glass::group(ui, |ui| self.stick_pair(ui));
        ui.add_space(8.0);
        self.controls_line(ui, STICKS_REST);
        ui.add_space(26.0);
    }

    /// The sticks' title, with what can be done to both.
    fn sticks_head(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let live = self.padnav.pad();
        self.drift_watch(&ctx, live);
        let measuring = self.controls.drift.is_some();
        glass::section_head(ui, "Your sticks", "", |ui| {
            self.controls_trailing(ui, false);
            let straight = self.controls.sticks.straight();
            if glass::button(ui, None, "Plain sticks", false, !straight, false, 0.0).on_hover_text("No dead zone, a straight curve. Undo takes it back.").clicked() {
                let before = std::mem::take(&mut self.controls.sticks);
                self.controls_write_sticks(before);
            }
            if live.is_some()
                && glass::button(ui, None, if measuring { "Hands off…" } else { "Fix drift" }, false, !measuring, false, 0.0)
                    .on_hover_text("Let go of both sticks: two seconds later each gets the smallest dead zone that hides its drift.")
                    .clicked()
            {
                self.controls.drift = Some((anim::now(&ctx), [0.0; 2]));
                self.controls.said = Some(("Let go of both sticks for two seconds.".into(), false));
            }
        });
    }

    /// Both sticks, side by side where there is room.
    fn stick_pair(&mut self, ui: &mut Ui) {
        const H: f32 = 226.0;
        let live = self.padnav.pad();
        let wide = ui.available_width() >= 760.0;
        let w = if wide { (ui.available_width() - 40.0) / 2.0 } else { ui.available_width() };
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), if wide { H } else { 2.0 * H + 18.0 }), Sense::hover());
        for side in 0..2usize {
            let at = if wide { vec2(side as f32 * (w + 40.0), 0.0) } else { vec2(0.0, side as f32 * (H + 18.0)) };
            let r = Rect::from_min_size(room.min + at, vec2(w, H));
            let raw = live.map(|p| if side == 0 { p.left } else { p.right });
            self.stick(&mut ui.new_child(UiBuilder::new().id_salt(("g-stick", side)).max_rect(r)), r, side, raw);
        }
    }

    /// One stick: its dial and its curve, side by side, in `r`.
    fn stick(&mut self, ui: &mut Ui, r: Rect, side: usize, raw: Option<(f32, f32)>) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.text(r.left_top() + vec2(0.0, 2.0), egui::Align2::LEFT_TOP, if side == 0 { "Left: move and steer" } else { "Right: look and aim" }, strong(HEADLINE - 1.0), TEXT);
        let radius = 72.0f32.min(r.width() * 0.2);
        let c = r.left_top() + vec2(radius + 6.0, 36.0 + radius);
        let graph = Rect::from_min_max(pos2(c.x + radius + 34.0, r.top() + 36.0), pos2(r.right(), r.top() + 36.0 + radius * 2.0));
        let dial = ui.interact(Rect::from_center_size(c, egui::Vec2::splat(radius * 2.0 + 14.0)), Id::unique(("g-dial", side)), Sense::click_and_drag());
        let line = ui.interact(graph, Id::unique(("g-curve", side)), Sense::click_and_drag());
        let held = self.controls_held();
        for (response, i) in [(&dial, side), (&line, side + 2)] {
            if (response.drag_started() || response.clicked()) && self.controls.pulling.is_none() {
                if let Some(why) = &held {
                    self.controls.said = Some((why.clone(), true));
                } else {
                    self.controls.pulling = Some((i, self.controls.sticks.clone()));
                }
            }
            // The arrow keys, for a hand off the mouse.
            if response.has_focus() && held.is_none() {
                let step = ctx.input(|x| i32::from(x.key_pressed(Pressed::ArrowUp) || x.key_pressed(Pressed::ArrowRight)) - i32::from(x.key_pressed(Pressed::ArrowDown) || x.key_pressed(Pressed::ArrowLeft)));
                if step != 0 {
                    let before = self.controls.sticks.clone();
                    let v = self.controls.number(i) + step as f32 * if i < 2 { 0.01 } else { 0.05 };
                    let v = if i < 2 { v.clamp(0.0, pad::MOST_DEAD) } else { v.clamp(pad::CURVES.0, pad::CURVES.1) };
                    self.controls.set_number(i, v);
                    self.controls_write_sticks(before);
                }
            }
        }
        let mine = |i: usize| self.controls.pulling.as_ref().is_some_and(|(k, _)| *k == i);
        let (pull_dial, pull_line) = (mine(side), mine(side + 2));
        if let (true, Some(at)) = (pull_dial, dial.interact_pointer_pos()) {
            self.controls.set_number(side, (at.distance(c) / radius).clamp(0.0, pad::MOST_DEAD));
        }
        if let (true, Some(at)) = (pull_line, line.interact_pointer_pos()) {
            let q = graph.shrink(10.0);
            self.controls.set_number(side + 2, pad::curve_through((q.bottom() - at.y) / q.height()));
        }
        let let_go = (pull_dial && !dial.is_pointer_button_down_on()) || (pull_line && !line.is_pointer_button_down_on());
        if let_go
            && let Some((_, before)) = self.controls.pulling.take()
            && before != self.controls.sticks
        {
            self.controls_write_sticks(before);
        }
        let (dead, curve) = (self.controls.number(side), self.controls.number(side + 2));
        let grab = |r: &egui::Response, pulled: bool, k: &str| anim::toward(&ctx, r.id.with(k), pulled || r.hovered(), 0.15);
        let (gd, gc) = (grab(&dial, pull_dial, "grab"), grab(&line, pull_line, "grab"));
        padview::dial(&p, c, radius, dead, gd, raw, curve);
        padview::curve(&p, graph, dead, curve, gc, raw);
        let foot = r.top() + 36.0 + radius * 2.0 + 16.0;
        let dead_words = if dead < 0.005 { "No dead zone".to_owned() } else { format!("Dead zone {:.0}%", dead * 100.0) };
        p.text(pos2(c.x, foot), egui::Align2::CENTER_TOP, dead_words, strong(FOOTNOTE + 1.0), if dead < 0.005 { TEXT_2 } else { SODIUM });
        let curve_words = if (curve - 1.0).abs() < 0.03 { "Straight".to_owned() } else { format!("Curve {curve:.2}, {}", padview::curve_word(curve)) };
        p.text(pos2(graph.left(), foot), egui::Align2::LEFT_TOP, curve_words, strong(FOOTNOTE + 1.0), if (curve - 1.0).abs() < 0.03 { TEXT_2 } else { TIDE });
        for (response, i, what) in [(dial, side, "dead zone"), (line, side + 2, "curve")] {
            let v = self.controls.number(i);
            glass::focus_ring(ui, &response, response.rect, R_CONTROL);
            response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(v), format!("{} stick {what}", if side == 0 { "Left" } else { "Right" })));
            response.on_hover_cursor(CursorIcon::Grab);
        }
    }

    /// The sticks watched at rest, then each given the dead zone that hides
    /// what it drifted.
    fn drift_watch(&mut self, ctx: &egui::Context, live: Option<pad::Pad>) {
        let Some((since, most)) = &mut self.controls.drift else { return };
        let Some(p) = live else {
            self.controls.drift = None;
            self.controls.said = Some(("The controller went away: nothing was changed.".into(), true));
            return;
        };
        // A beat first, for the hands to leave them.
        let age = anim::now(ctx) - *since;
        if age > 0.6 {
            most[0] = most[0].max(pad::push(p.left));
            most[1] = most[1].max(pad::push(p.right));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        if age < 0.6 + DRIFT_SECS {
            return;
        }
        let most = *most;
        self.controls.drift = None;
        if most.iter().any(|m| *m > 0.5) {
            self.controls.said = Some(("A stick was moved: let go of both, then try again.".into(), true));
            return;
        }
        let before = self.controls.sticks.clone();
        for (i, m) in most.into_iter().enumerate() {
            let need = pad::hides(m) as f32 / 100.0;
            // Never less than what the player has.
            if need > self.controls.number(i) {
                self.controls.set_number(i, need);
            }
        }
        let words = format!("Left drifts {:.1}%, right {:.1}%.", most[0] * 100.0, most[1] * 100.0);
        if before == self.controls.sticks {
            self.controls.said = Some((format!("{words} Your dead zones hide it already."), false));
        } else if self.controls_write_sticks(before) {
            let of = |i: usize| self.controls.number(i) * 100.0;
            self.controls.said = Some((format!("{words} Dead zones are {:.0}% and {:.0}% now.", of(0), of(1)), false));
        }
    }

    /// The page's panel: every action with its keys, or the pad's sticks.
    /// Gives where the rest starts.
    pub(in crate::ui) fn controls_panel(&mut self, ui: &mut Ui, rect: Rect) -> f32 {
        let pad = self.controls_pad();
        bench::boxed(ui, rect, ("controls", pad), |ui| {
            if pad {
                self.sticks_head(ui);
                ui.add_space(8.0);
                self.stick_pair(ui);
                self.controls_line(ui, STICKS_REST);
                return;
            }
            ui.spacing_mut().item_spacing.y = 2.0;
            let title = match self.controls.group() {
                Group::OnFoot => "On foot",
                Group::Driving => "At the wheel",
                Group::Menus => "In the menus",
            };
            ui.label(RichText::new(title).font(strong(HEADLINE)).color(TEXT));
            ui.add_space(6.0);
            self.action_list(ui);
        })
    }
}

/// A device in a few strokes, in `r`.
fn device_glyph(p: &egui::Painter, r: Rect, key: &str, ink: egui::Color32) {
    let line = Stroke::new(1.6, ink);
    match key {
        "kbm" => {
            let k = Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(36.0, 22.0));
            p.rect_stroke(k, corner(4.0), line, StrokeKind::Inside);
            for row in 0..2 {
                for i in 0..5 {
                    p.circle_filled(k.min + vec2(6.0 + i as f32 * 6.0, 7.0 + row as f32 * 5.0), 1.2, ink);
                }
            }
            p.line_segment([k.min + vec2(11.0, 17.5), k.min + vec2(25.0, 17.5)], line);
            let m = Rect::from_min_size(r.min + vec2(41.0, 4.0), vec2(13.0, 25.0));
            p.rect_stroke(m, corner(6.5), line, StrokeKind::Inside);
            p.line_segment([m.center_top() + vec2(0.0, 4.0), m.center_top() + vec2(0.0, 9.0)], line);
        }
        "" => {
            p.rect_stroke(Rect::from_min_size(r.min + vec2(0.0, 5.0), vec2(34.0, 23.0)), corner(5.0), line, StrokeKind::Inside);
            p.text(r.min + vec2(17.0, 16.5), egui::Align2::CENTER_CENTER, "F10", strong(12.0), ink);
        }
        pad => {
            let c: Pos2 = r.min + vec2(27.0, 17.0);
            p.rect_stroke(Rect::from_center_size(c, vec2(50.0, 27.0)), corner(12.0), line, StrokeKind::Inside);
            let [a, b] = if pad == "playstation" { [vec2(-8.0, 5.0), vec2(8.0, 5.0)] } else { [vec2(-14.0, -3.0), vec2(7.0, 5.0)] };
            p.circle_stroke(c + a, 4.0, line);
            p.circle_stroke(c + b, 4.0, line);
            for d in [vec2(0.0, -4.0), vec2(4.0, 0.0), vec2(0.0, 4.0), vec2(-4.0, 0.0)] {
                p.circle_filled(c + vec2(15.0, -3.0) + d, 1.6, ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_is_a_key_only_when_let_go_alone() {
        const ALT: u8 = 0x12;
        const CTRL: u8 = 0x11;
        let (none, alt, ctrl) = (|_: u8| false, |vk: u8| vk == ALT, |vk: u8| vk == CTRL);
        // Ctrl pressed and let go: that is the key.
        let mut l = Lone::default();
        l.press(CTRL);
        assert_eq!(l.settle(ctrl), None, "still held");
        assert_eq!(l.settle(none), Some(CTRL));
        assert_eq!(l.settle(none), None, "once");
        // Alt+Tab: Tab went down beside it.
        l.press(ALT);
        l.spoil();
        assert_eq!(l.settle(alt), None);
        l.press(ALT);
        assert_eq!(l.settle(none), None, "nothing is put on Alt");
        assert_eq!(l, Lone::default());
        // A tap within one frame.
        l.press(ALT);
        assert_eq!(l.settle(none), Some(ALT));
    }
}
