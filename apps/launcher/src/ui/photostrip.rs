//! Glass, Play page: "Your photos", the newest pictures in
//! `Pictures\LarpCity V2\` (`crate::photos`) as a strip of small pictures;
//! a click opens one, "Open folder" the folder. Shown only once there is a
//! picture there. The folder is looked at and the pictures read on a
//! thread of their own, never on the window's.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextureHandle, vec2};

use super::widgets::{Icon, button, card_with};
use super::{App, anim, glass};
use crate::photos::{self, Found};

/// How often the folder is looked at while the page is drawn, in seconds.
const LOOK_EVERY: f64 = 6.0;

enum Got {
    List(Vec<Found>),
    Small(PathBuf, SystemTime, Result<photos::Small, String>),
    Done,
}

#[derive(Default)]
pub(super) struct PhotoStrip {
    /// The folder; none where it cannot be known.
    folder: Option<PathBuf>,
    /// Its newest pictures, as last looked at.
    found: Vec<Found>,
    /// Read small, by path, with the time of the file they were read from;
    /// none for one that would not read.
    small: HashMap<PathBuf, (SystemTime, Option<TextureHandle>)>,
    /// When the folder was last looked at (`anim::now`); none before.
    looked_at: Option<f64>,
    /// A look (and its reading) under way.
    from: Option<mpsc::Receiver<Got>>,
}

impl PhotoStrip {
    /// Looks at the folder again when it is time, on a thread.
    fn look(&mut self, ctx: &egui::Context) {
        let now = anim::now(ctx);
        if self.from.is_some() || self.looked_at.is_some_and(|at| (0.0..LOOK_EVERY).contains(&(now - at))) {
            return;
        }
        self.looked_at = Some(now);
        if self.folder.is_none() {
            self.folder = crate::share::export::where_kept().ok();
        }
        let Some(dir) = self.folder.clone() else { return };
        let have: Vec<(PathBuf, SystemTime)> = self.small.iter().map(|(p, (t, _))| (p.clone(), *t)).collect();
        let (tx, rx) = mpsc::channel();
        self.from = Some(rx);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("photo-strip".into()).spawn(move || {
            let list = photos::newest(&dir);
            let todo: Vec<Found> =
                list.iter().filter(|f| !have.iter().any(|(p, t)| *p == f.path && *t == f.modified)).cloned().collect();
            let _ = tx.send(Got::List(list));
            ctx.request_repaint();
            for f in todo {
                let small = photos::small(&f.path, photos::THUMB_W);
                if tx.send(Got::Small(f.path, f.modified, small)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let _ = tx.send(Got::Done);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            self.from = None;
        }
    }

    /// What the thread has sent so far, made into textures.
    fn take(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.from else { return };
        let mut done = false;
        loop {
            match rx.try_recv() {
                Ok(Got::List(list)) => {
                    self.small.retain(|p, _| list.iter().any(|f| f.path == *p));
                    self.found = list;
                }
                Ok(Got::Small(path, modified, small)) => {
                    let texture = small.ok().map(|s| {
                        let image = egui::ColorImage::from_rgba_unmultiplied([s.w, s.h], &s.rgba);
                        ctx.load_texture(format!("photo-{}", path.display()), image, egui::TextureOptions::LINEAR)
                    });
                    self.small.insert(path, (modified, texture));
                }
                Ok(Got::Done) | Err(mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if done {
            self.from = None;
        }
    }
}

impl App {
    /// The strip, in Glass, when there is a picture to show.
    pub(super) fn photos_card(&mut self, ui: &mut egui::Ui) {
        if !glass::on() {
            return;
        }
        let ctx = ui.ctx().clone();
        self.photos.look(&ctx);
        self.photos.take(&ctx);
        if self.photos.found.is_empty() {
            return;
        }
        let folder = self.photos.folder.clone();
        let found = self.photos.found.clone();
        let small = &self.photos.small;
        card_with(
            ui,
            Icon::Display,
            "Your photos",
            |ui| {
                let hover = folder.as_ref().map_or_else(String::new, |d| d.display().to_string());
                if button(ui, Some(Icon::Folder), "Open folder", false, folder.is_some()).on_hover_text(hover).clicked()
                    && let Some(dir) = &folder
                {
                    crate::run::open(dir);
                }
            },
            |ui| strip(ui, &found, small),
        );
    }
}

/// The small pictures side by side, 16:9, each opening its file.
fn strip(ui: &mut egui::Ui, found: &[Found], small: &HashMap<PathBuf, (SystemTime, Option<TextureHandle>)>) {
    let gap = 10.0;
    let n = photos::SHOWN as f32;
    let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(60.0);
    let h = w * 9.0 / 16.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for f in found {
            let (rect, response) = ui.allocate_exact_size(vec2(w, h), Sense::click());
            let ctx = ui.ctx();
            let lift = anim::toward(ctx, response.id.with("lift"), response.hovered(), 0.16);
            let shown = anim::reveal(ctx, response.id.with("in"), 0.35);
            // Grows a little toward the pointer, as the dock's icons do.
            let at = rect.expand(3.0 * lift);
            let radius = CornerRadius::same(10);
            let p = ui.painter();
            p.rect_filled(at, radius, Color32::from_black_alpha(90));
            match small.get(&f.path).and_then(|(_, t)| t.as_ref()) {
                Some(tex) => {
                    // Filled and cut to the 16:9 frame, the middle kept.
                    let [tw, th] = tex.resolution().map(|v| v as f32);
                    let (fw, fh) = (at.width() / tw, at.height() / th);
                    let s = fw.max(fh);
                    let (u, v) = ((at.width() / (tw * s)).min(1.0), (at.height() / (th * s)).min(1.0));
                    let uv = Rect::from_min_max(egui::pos2((1.0 - u) / 2.0, (1.0 - v) / 2.0), egui::pos2((1.0 + u) / 2.0, (1.0 + v) / 2.0));
                    let tint = Color32::from_white_alpha((200.0 + 55.0 * lift) as u8).gamma_multiply(shown);
                    egui::Image::from_texture((tex.id(), at.size())).uv(uv).corner_radius(radius).tint(tint).paint_at(ui, at);
                }
                None => {
                    // Still being read, or one that would not read.
                    let read = small.get(&f.path).is_some();
                    let what = if read { "Could not be read" } else { "Reading…" };
                    p.text(at.center(), egui::Align2::CENTER_CENTER, what, egui::FontId::proportional(12.0), super::theme::WEAK);
                }
            }
            let edge = Color32::from_white_alpha((28.0 + 70.0 * lift) as u8);
            p.rect_stroke(at, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
            let name = f.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let hover = match photos::taken(&f.path) {
                Some(when) => format!("Photo, {when}. Click to open it."),
                None => format!("{name}. Click to open it."),
            };
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hover);
            if response.clicked() {
                crate::run::open(&f.path);
            }
        }
    });
}
