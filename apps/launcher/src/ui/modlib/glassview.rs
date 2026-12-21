//! The Mods page in Glass, at Play's level: the head as count chips, each
//! mod a row of a grouped list (its monogram in a 40 px squircle, name and
//! owner, one line of what it is, its chips, and its controls on the name's
//! line at the right), and an empty state for a library not asked for yet.
//! What can be done is `actions`, the same as Classic's; only what is
//! around it is Glass's.

use super::*;
use crate::ui::glass::rows::{self, Tone};
use crate::ui::glass::tokens as g;
use crate::ui::glass::depth;

/// How much lower the library's rows start in Glass than where the filters
/// end: the filters' group's foot, the gap between, the rows' group's top.
pub(super) const LIST_SHIFT: f32 = 12.0 + 8.0 + 4.0;

/// The head: the mods checked, installed and on, as chips under the title.
pub(super) fn head(ui: &mut egui::Ui, checked: usize, installed: usize, on: usize) {
    super::super::pages::glass_subtitle(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, (figure, words)) in lib::head_counts(checked, installed, on).into_iter().enumerate() {
                let tone = match i {
                    0 => Tone::Tide,
                    _ if installed == 0 => Tone::Plain,
                    1 => Tone::Plain,
                    _ if on == 0 => Tone::Plain,
                    _ => Tone::Good,
                };
                let tip = match i {
                    0 => "Read and built by ViceLarp itself. Info says exactly what was checked.",
                    1 => "In mods\\ now, from the shelf or the library",
                    _ => "Of those installed, how many load with the game",
                };
                rows::stat_chip(ui, &figure, words, tone).on_hover_text(tip);
            }
        });
    });
}

/// The library before any search: its icon, what Refresh does, and
/// Refresh. Whether it was pressed.
pub(super) fn empty(ui: &mut egui::Ui, status: &lib::Status, refreshing: bool) -> bool {
    let (line, footnote) = if refreshing {
        ("Asking GitHub…", "The list fills in when the searches are done.")
    } else {
        (
            "Not asked yet",
            "Refresh asks GitHub's public search for larp mods (no account, nothing about you, about three minutes) \
             and keeps the list until you refresh again.",
        )
    };
    let pressed = rows::empty_state(ui, Icon::Globe, line, footnote, Some(("Refresh", true, !status.busy)));
    if status.busy || status.outcome.is_some() {
        ui.add_space(4.0);
        refresh_status(ui, status, None, 0);
    }
    pressed
}

/// The library's rows as a grouped list of their own.
pub(super) fn list(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let bg = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(g::GROUP_PAD as i8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    let rect = inner.response.rect;
    let mut shapes = Vec::with_capacity(5);
    depth::surface_shapes(&mut shapes, rect, g::R_GROUP, 1.0, g::GLASS, depth::Tilt::NONE);
    ui.painter().set(bg, egui::Shape::Vec(shapes));
}

/// One mod as a row of a grouped list: a hairline above it (none at the
/// top of the list), its monogram, its name and owner with its controls on
/// that line at the right, what it is, then its chips: Tested or not, where
/// it comes from or when it was updated, its warning, its install, what it
/// needs, its stars, and why Install can't be pressed. It lights under the
/// pointer.
pub(super) fn paint_row(ui: &mut egui::Ui, row: &Row, state: Option<&RowState>, smart: &Smart, info_open: bool) -> Option<Do> {
    let width = ui.available_width();
    let first = ui.cursor().top() - ui.min_rect().top() < 1.0;
    let wash = ui.painter().add(egui::Shape::Noop);
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let p = ui.painter().clone();
    if !first {
        p.rect_filled(
            Rect::from_min_max(pos2(rect.left() + rows::LEAD_WIDE, rect.top()), pos2(rect.right() + g::GROUP_PAD, rect.top() + 1.0)),
            0.0,
            g::SEPARATOR,
        );
    }
    let over = ui.rect_contains_pointer(rect);
    let t = widgets::glide_with(ui.ctx(), row.key.with("g-wash"), if over { 1.0 } else { 0.0 }, g::HOVER, crate::motion::spring);
    if t > 0.01 {
        let lit = rect.shrink2(vec2(0.0, 4.0)).expand2(vec2(g::GROUP_PAD - 6.0, 0.0));
        ui.painter().set(wash, egui::Shape::rect_filled(lit, g::corner(g::R_CONTROL), g::white((5.0 * t) as u8)));
    }

    // Its monogram: Tide for a mod ViceLarp checked, quiet for the rest.
    let tested = row.vetted.is_some();
    let tile = Rect::from_min_size(pos2(rect.left(), rect.center().y - 20.0), vec2(40.0, 40.0));
    rows::paint_monogram(&p, tile, row.name, if tested { g::TIDE } else { g::TEXT_2 });

    // Its controls, on the name's line.
    let (todo, used_from) = actions(ui, row, state, smart, info_open, rect.right(), rect.top() + 10.0, false);

    // The words: name and owner beside the controls, what it is under them.
    let x = rect.left() + rows::LEAD_WIDE;
    let text_w = (used_from - x - 16.0).max(120.0);
    let name = line(&p, pos2(x, rect.top() + 14.0), row.name, g::strong(g::BODY + 0.5), g::TEXT, text_w);
    if !row.owner.is_empty() && name.right() + 40.0 < x + text_w {
        let by = format!("by {}", row.owner);
        line(&p, pos2(name.right() + 8.0, rect.top() + 16.5), &by, g::body(g::FOOTNOTE), g::TEXT_2, x + text_w - name.right() - 8.0);
    }
    let about = match &smart.failed {
        Some(why) => why.as_str(),
        None if row.about.is_empty() => "No description.",
        None => row.about,
    };
    line(
        &p,
        pos2(x, rect.top() + 41.0),
        about,
        g::body(g::FOOTNOTE),
        if smart.failed.is_some() { g::SODIUM } else { g::TEXT_2 },
        rect.right() - x - 8.0,
    );

    // The chips.
    let chips = Rect::from_min_max(pos2(x, rect.top() + 62.0), pos2(rect.right(), rect.top() + 86.0));
    let mut c = ui.new_child(
        UiBuilder::new()
            .id_salt(row.key.with("g-chips"))
            .max_rect(chips)
            .layout(Layout::left_to_right(Align::Center)),
    );
    c.spacing_mut().item_spacing.x = 6.0;
    c.set_clip_rect(chips.intersect(ui.clip_rect()));
    let tip = row.sign_tip.as_str();
    match row.sign {
        lib::Sign::Tested => rows::icon_chip(&mut c, Some(Icon::Check), "Tested", Tone::Good),
        lib::Sign::NotTested => rows::icon_chip(&mut c, None, "Not tested", Tone::Plain),
        lib::Sign::Scanned(v) => {
            use crate::sandboxed::Verdict;
            let (icon, tone) = match v {
                Verdict::Checked => (Some(Icon::Check), Tone::Tide),
                Verdict::Warning(_) => (Some(Icon::Warn), Tone::Warn),
                Verdict::NeedsFile => (Some(Icon::Info), Tone::Plain),
                Verdict::NothingToInstall | Verdict::Tool | Verdict::NotTested(_) => (None, Tone::Plain),
            };
            rows::icon_chip(&mut c, icon, &lib::Sign::Scanned(v).label(), tone)
        }
    }
    .on_hover_text(tip);
    let now = fmt::now();
    match (row.pushed, crate::modwarn::stale(row.pushed, now)) {
        (0, _) if row.stars.is_none() => {
            rows::icon_chip(&mut c, None, "Comes with ViceLarp", Tone::Plain);
        }
        (0, _) => {
            rows::icon_chip(&mut c, Some(Icon::Clock), "Last update unknown", Tone::Plain);
        }
        (t, true) => {
            rows::icon_chip(&mut c, Some(Icon::Clock), &format!("Updated {} · stale", fmt::ago(t, now)), Tone::Warn);
        }
        (t, false) => {
            rows::icon_chip(&mut c, Some(Icon::Clock), &format!("Updated {}", fmt::ago(t, now)), Tone::Plain);
        }
    }
    if let Some(w) = crate::modwarn::primary(&smart.warnings) {
        let tone = match w.severity() {
            crate::modwarn::Severity::Note => Tone::Plain,
            crate::modwarn::Severity::Caution => Tone::Warn,
            crate::modwarn::Severity::Stop => Tone::Bad,
        };
        let mut tip = w.long();
        if smart.warnings.len() > 1 {
            tip.push_str(&format!("\n\n{} more in Info.", smart.warnings.len() - 1));
        }
        rows::icon_chip(&mut c, Some(Icon::Warn), &w.short(), tone).on_hover_text(tip);
    }
    if let Some((_, tag, trial)) = &smart.installed {
        let word = match trial {
            Some(t) => format!("{tag} · {t}"),
            None => format!("Installed {tag}"),
        };
        rows::icon_chip(&mut c, None, &word, Tone::Tide);
    } else if smart.gone {
        rows::icon_chip(&mut c, Some(Icon::Warn), "Its files are gone", Tone::Warn);
    }
    // A tested mod not in mods\ says so; why it can't be installed now is
    // said here, where it reads as what it is, not beside the switch.
    if let Some(st) = state {
        let installed = !st.actions.contains(&Action::Install);
        if !installed && st.blocked.is_none() && !st.getting {
            rows::icon_chip(&mut c, None, "Not installed", Tone::Plain);
        }
        if let (Some((word, why)), false) = (&st.blocked, st.getting) {
            // For one already installed, only Reinstall is held back.
            let (word, tone) = match (installed, *word) {
                (true, "File missing") => ("Can't reinstall", Tone::Warn),
                (true, w) => (w, Tone::Plain),
                (false, "File missing") => ("File missing", Tone::Bad),
                (false, w) => (w, Tone::Plain),
            };
            rows::icon_chip(&mut c, Some(Icon::Warn), word, tone).on_hover_text(why.as_str());
        }
    }
    // What it needs when its page or a scan says; nothing when neither does.
    if row.needs != Needs::Unknown {
        rows::icon_chip(&mut c, None, &needs_words(row.needs), Tone::Plain).on_hover_text(row.needs.about());
    }
    if let Some(stars) = row.stars {
        rows::icon_chip(&mut c, None, &format!("★ {}", fmt::count(u64::from(stars))), Tone::Plain)
            .on_hover_text("Stars on GitHub");
    }
    todo
}

/// A mod's need chip: a drop-in loads by itself, so it is not said to need
/// anything (Classic's chip keeps its own words).
fn needs_words(needs: Needs) -> String {
    if needs == Needs::DropIn { "Drop-in".to_owned() } else { format!("Needs {}", needs.label()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_in_mod_is_not_said_to_need_something() {
        // A drop-in loads by itself: it needs nothing.
        assert_eq!(needs_words(Needs::DropIn), "Drop-in");
        assert_eq!(needs_words(Needs::Kerosene), format!("Needs {}", Needs::Kerosene.label()));
        assert_eq!(needs_words(Needs::ViceHook), format!("Needs {}", Needs::ViceHook.label()));
    }
}
