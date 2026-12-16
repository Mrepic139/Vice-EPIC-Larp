//! On the Runs page: the benchmark results in `logs\` as entries of their
//! own, a "Share" button on each and on every kept run, and the card it
//! makes (`crate::share`), drawn on a thread, previewed at the top of the
//! page, saved to Pictures, copied to the clipboard.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{
    self, Align, ColorImage, Layout, RichText, Sense, Stroke, StrokeKind, TextureOptions, vec2,
};

use super::App;
use super::theme::*;
use super::widgets::{self, Icon, button, card_with, chip, divider};
use crate::bench::{self, Bench};
use crate::fmt;
use crate::run;
use crate::runs::Run;
use crate::share::card::{self, EXPORT_SCALE};
use crate::share::font::Fonts;
use crate::share::raster::Canvas;
use crate::share::{self, Subject, export};

/// The launcher's faces, read once (the first card drawn reads them).
fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::launcher)
}

/// A card drawn: full size for the file and the clipboard, half for the
/// preview.
struct Drawn {
    canvas: Canvas,
    png: Vec<u8>,
    preview: ColorImage,
}

/// The card being shared.
struct Open {
    subject: Subject,
    drawn: Arc<Mutex<Option<Drawn>>>,
    texture: Option<egui::TextureHandle>,
    /// The section is brought into view the first frame it shows.
    scroll: bool,
    saved: Option<std::path::PathBuf>,
}

/// The Runs page's sharing: the results found, the card open.
#[derive(Default)]
pub(super) struct Sharing {
    benches: Arc<Mutex<Option<Vec<Bench>>>>,
    busy: Arc<AtomicBool>,
    /// When the logs were last read (the window's clock).
    read_at: Option<f64>,
    open: Option<Open>,
}

/// How often the Runs page reads the logs again while it shows.
const READ_EVERY: f64 = 10.0;

/// The full-size canvas halved, each pixel the mean of four: the preview,
/// as sharp as the window shows it.
fn half(c: &Canvas) -> ColorImage {
    let (w, h) = (c.width as usize / 2, c.height as usize / 2);
    let mut rgba = Vec::with_capacity(w * h * 4);
    let stride = c.width as usize * 4;
    for y in 0..h {
        for x in 0..w {
            let at = |dx: usize, dy: usize| (y * 2 + dy) * stride + (x * 2 + dx) * 4;
            for ch in 0..4 {
                let sum: u32 = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)]
                    .iter()
                    .map(|i| u32::from(c.rgba[i + ch]))
                    .sum();
                rgba.push(((sum + 2) / 4) as u8);
            }
        }
    }
    ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

/// The card at full size, its PNG and its preview.
fn draw(content: &card::Content) -> Drawn {
    let canvas = card::render(content, fonts(), EXPORT_SCALE);
    let png = share::png::encode(&canvas);
    let preview = half(&canvas);
    Drawn {
        canvas,
        png,
        preview,
    }
}

impl App {
    /// Reads the benchmark results on a thread, when the page has not for a
    /// while (a capture may have finished since).
    fn read_benches(&mut self, now: f64) {
        let due = self.share.read_at.is_none_or(|t| now - t >= READ_EVERY);
        if !due || self.share.busy.swap(true, Ordering::Relaxed) {
            return;
        }
        self.share.read_at = Some(now);
        let logs = self.paths.logs();
        let slot = Arc::clone(&self.share.benches);
        let busy = Arc::clone(&self.share.busy);
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new()
            .name("benchmarks".into())
            .spawn(move || {
                let found = bench::find(&logs);
                if let Ok(mut s) = slot.lock()
                    && s.as_ref() != Some(&found)
                {
                    *s = Some(found);
                    wake();
                }
                busy.store(false, Ordering::Relaxed);
            });
        if spawned.is_err() {
            // Tried again at the next read, not never.
            self.share.busy.store(false, Ordering::Relaxed);
        }
    }

    /// The benchmark results last read, the newest first.
    pub(super) fn share_benches(&self) -> Vec<Bench> {
        self.share.benches.lock().ok().and_then(|b| b.clone()).unwrap_or_default()
    }

    /// Opens the card for `subject` at the top of the page and draws it.
    fn share(&mut self, subject: Subject) {
        let drawn = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&drawn);
        let wake = self.wake.clone();
        let content = subject.content();
        let spawned = std::thread::Builder::new()
            .name("share-card".into())
            .spawn(move || {
                let made = draw(&content);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(made);
                }
                wake();
            });
        if spawned.is_err() {
            // No thread to be had: drawn here, a pause rather than a card
            // that never appears.
            if let Ok(mut s) = drawn.lock() {
                *s = Some(draw(&subject.content()));
            }
        }
        self.share.open = Some(Open {
            subject,
            drawn,
            texture: None,
            scroll: true,
            saved: None,
        });
    }

    /// A kept run's card: `run` with the card the launcher finds now.
    pub(super) fn share_run(&mut self, run: &Run) {
        let card = self.card.as_ref().map(|c| c.name.clone());
        self.share(Subject::Run(run.clone(), card));
    }

    /// The card open, at the top of the Runs page: its preview and what can
    /// be done with it.
    pub(super) fn share_section(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        self.read_benches(now);
        #[cfg(feature = "preview")]
        self.preview_share();
        let Some(open) = self.share.open.as_mut() else {
            return;
        };
        if open.texture.is_none()
            && let Some(d) = open.drawn.lock().ok().as_ref().and_then(|d| d.as_ref())
        {
            open.texture = Some(ui.ctx().load_texture(
                "share-card",
                d.preview.clone(),
                TextureOptions::LINEAR,
            ));
        }
        let title = open.subject.title();
        let ready = open.texture.is_some();
        let mut close = false;
        let mut act = None;
        // The page's top: its name stays in view over the card.
        let top = ui.min_rect().top();
        card_with(
            ui,
            Icon::Spark,
            "Share",
            |ui| {
                if button(ui, None, "Close", false, true).clicked() {
                    close = true;
                }
            },
            |ui| {
                ui.label(RichText::new(&title).font(semibold(14.0)).color(TEXT));
                ui.label(
                    RichText::new(format!(
                        "{} × {} pixels, with the figures it kept and no others.",
                        card::WIDTH * EXPORT_SCALE,
                        card::HEIGHT * EXPORT_SCALE
                    ))
                    .size(12.5)
                    .color(WEAK),
                );
                ui.add_space(4.0);
                let w = ui.available_width();
                let size = vec2(w, w * card::HEIGHT / card::WIDTH);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter();
                match &open.texture {
                    Some(t) => {
                        p.image(
                            t.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    None => {
                        p.rect_filled(rect, 0.0, WELL);
                        widgets::spinner(p, rect.center(), 9.0, now, ACCENT);
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(200));
                    }
                }
                p.rect_stroke(rect, 0.0, Stroke::new(1.0, HAIRLINE), StrokeKind::Outside);
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, None, "Save image", true, ready)
                        .on_hover_text(format!("To Pictures\\{}", export::FOLDER))
                        .clicked()
                    {
                        act = Some(Act::Save);
                    }
                    let copy = button(ui, None, "Copy image", false, ready && cfg!(windows));
                    if copy
                        .on_hover_text("To paste into a chat or a post")
                        .clicked()
                    {
                        act = Some(Act::Copy);
                    }
                    if button(ui, Some(Icon::Folder), "Open folder", false, true).clicked() {
                        act = Some(Act::Folder);
                    }
                });
                if let Some(path) = &open.saved {
                    widgets::ok_line(ui, &format!("Saved as {}", path.display()));
                }
            },
        );
        if open.scroll {
            open.scroll = false;
            ui.scroll_to_rect(
                egui::Rect::from_min_size(egui::pos2(0.0, top - 34.0), vec2(1.0, 1.0)),
                Some(Align::Min),
            );
        }
        if close {
            self.share.open = None;
            return;
        }
        let ctx = ui.ctx().clone();
        match act {
            Some(Act::Save) => self.save_card(&ctx),
            Some(Act::Copy) => self.copy_card(&ctx),
            Some(Act::Folder) => match export::folder() {
                Ok(dir) => run::open(&dir),
                Err(e) => self.toast(&ctx, Icon::Cross, BAD, e),
            },
            None => {}
        }
    }

    fn save_card(&mut self, ctx: &egui::Context) {
        let Some(open) = self.share.open.as_mut() else {
            return;
        };
        let name = open.subject.file_name();
        let saved = open
            .drawn
            .lock()
            .ok()
            .and_then(|d| d.as_ref().map(|d| export::save(&d.png, &name)));
        match saved {
            Some(Ok(path)) => {
                open.saved = Some(path);
                self.toast(
                    ctx,
                    Icon::Check,
                    GOOD,
                    format!("Saved to Pictures\\{}", export::FOLDER),
                );
            }
            Some(Err(e)) => self.toast(ctx, Icon::Cross, BAD, e),
            None => {}
        }
    }

    fn copy_card(&mut self, ctx: &egui::Context) {
        let copied = self.share.open.as_ref().and_then(|o| {
            o.drawn
                .lock()
                .ok()
                .and_then(|d| d.as_ref().map(|d| export::copy(&d.canvas)))
        });
        match copied {
            Some(Ok(())) => self.toast(
                ctx,
                Icon::Check,
                GOOD,
                "Copied: paste it into a chat or a post",
            ),
            Some(Err(e)) => self.toast(ctx, Icon::Cross, BAD, e),
            None => {}
        }
    }

    /// The benchmark results found in `logs\`, the newest first, each with
    /// its figures and a "Share" button. Not shown when there are none.
    pub(super) fn bench_card(&mut self, ui: &mut egui::Ui) {
        let found = self
            .share
            .benches
            .lock()
            .ok()
            .and_then(|b| b.clone())
            .unwrap_or_default();
        if found.is_empty() {
            return;
        }
        let now = fmt::now();
        let mut pick = None;
        card_with(
            ui,
            Icon::Bars,
            "Benchmarks",
            |ui| {
                ui.label(
                    RichText::new(format!("{} in logs", found.len()))
                        .size(12.5)
                        .color(WEAK),
                );
            },
            |ui| {
                for (i, b) in found.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    ui.horizontal(|ui| {
                        let right = 96.0;
                        ui.vertical(|ui| {
                            ui.set_width((ui.available_width() - right).max(200.0));
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(b.title()).font(semibold(13.5)).color(TEXT));
                                if let Some(t) = b.started {
                                    ui.label(
                                        RichText::new(fmt::ago(t, now)).size(12.5).color(WEAK),
                                    )
                                    .on_hover_text(crate::runs::when(t));
                                }
                                if i == 0 {
                                    chip(ui, "Latest", ACCENT);
                                }
                            });
                            let figures = b.figures_line();
                            if !figures.is_empty() {
                                ui.label(RichText::new(figures).font(mono(12.0)).color(SOFT));
                            }
                            let setup: Vec<&str> =
                                [&b.gpu, &b.resolution, &b.upscaler, &b.frame_generation]
                                    .into_iter()
                                    .filter_map(|v| v.as_deref())
                                    .collect();
                            if !setup.is_empty() {
                                ui.label(RichText::new(setup.join(" · ")).size(12.5).color(WEAK));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, None, "Share", false, true)
                                .on_hover_text("A picture of this result to post")
                                .clicked()
                            {
                                pick = Some(i);
                            }
                        });
                    });
                }
            },
        );
        if let Some(i) = pick {
            self.share(Subject::Bench(Box::new(found[i].clone())));
        }
    }

    /// The preview opens the newest result's card when asked
    /// (`LARPCITY_PREVIEW_SHARE=bench`), for screenshots.
    #[cfg(feature = "preview")]
    fn preview_share(&mut self) {
        static DONE: AtomicBool = AtomicBool::new(false);
        if std::env::var("LARPCITY_PREVIEW_SHARE").as_deref() != Ok("bench")
            || DONE.load(Ordering::Relaxed)
        {
            return;
        }
        let first = self
            .share
            .benches
            .lock()
            .ok()
            .and_then(|b| b.as_ref().and_then(|b| b.first().cloned()));
        if let Some(b) = first {
            DONE.store(true, Ordering::Relaxed);
            self.share(Subject::Bench(Box::new(b)));
        }
    }
}

enum Act {
    Save,
    Copy,
    Folder,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_the_card_halved() {
        let mut c = Canvas::new(4, 2, [0, 0, 0]);
        c.fill_rect(0.0, 0.0, 1.0, 1.0, [200, 100, 40, 255]);
        let img = half(&c);
        assert_eq!(img.resolution(), [2, 1]);
        assert_eq!(
            img.pixels(),
            [
                egui::Color32::from_rgb(50, 25, 10),
                egui::Color32::from_rgb(0, 0, 0)
            ]
        );
    }
}
