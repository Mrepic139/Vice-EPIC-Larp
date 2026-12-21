//! Which rows of a page are shown: the ones a player needs, and with "Show
//! advanced options" (`prefs.all_options`, one switch for every page) on,
//! all of them. Any page can hide its rare rows with [`shown`] and draw the
//! switch at its foot with [`foot`].
//!
//! A row that is set is always shown, so nothing acts unseen; so is one the
//! search, the command palette or a tip leads to. Once shown it stays until
//! the launcher closes, so switching it off does not take it from under the
//! pointer.

use eframe::egui;

use super::{cmdpal, glass, theme, widgets};

/// Whether the rows `titles` are shown (they come and go together); `set`:
/// one of them has a value of its own, `all`: every option is asked for.
pub fn shown(ctx: &egui::Context, titles: &[&str], set: bool, all: bool) -> bool {
    let led_here = || titles.iter().any(|t| cmdpal::going_to(ctx, t) || glass::play::jumping_to(ctx, t));
    let id = egui::Id::unique("less").with(titles);
    if set || led_here() {
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
    all || cmdpal::filtering(ctx) || ctx.data(|d| d.get_temp(id).unwrap_or(false))
}

/// The foot control's words.
pub const FOOT: &str = "Show advanced options";

/// The foot of a page that hides rows: one quiet line, "Show advanced
/// options", and its switch (`all`: `prefs.all_options`). The words switch
/// it too, and a second press puts it back. Whether it changed.
pub fn foot(ui: &mut egui::Ui, all: &mut bool) -> bool {
    let before = *all;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let ink = if glass::on() { glass::tokens::TEXT_2 } else { theme::WEAK };
        let words = egui::RichText::new(FOOT).size(13.0).color(ink);
        // Clicked, but not stopped at by the keys: the switch beside it is.
        let words = ui.add(egui::Label::new(words).selectable(false).sense(egui::Sense::CLICK));
        if words.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *all = !*all;
        }
        widgets::toggle(ui, all);
    });
    *all != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::guideui::testing;

    #[test]
    fn the_foot_switch_shows_every_option_and_puts_them_back() {
        let ctx = egui::Context::default();
        let all = std::cell::Cell::new(false);
        let changed = std::cell::Cell::new(0);
        let mut draw = |ui: &mut egui::Ui| {
            let mut a = all.get();
            if foot(ui, &mut a) {
                changed.set(changed.get() + 1);
            }
            all.set(a);
        };
        let first = testing::frames(&ctx, 2, None, &mut draw);
        let words = first.places.iter().find(|(w, _)| w == FOOT).expect("its words").1;
        assert!(words.top() >= 0.0 && words.height() < 30.0, "one short line: {words:?}");
        testing::click(&ctx, 2.0, words.center(), 1, &mut draw);
        assert!(all.get(), "on");
        testing::click(&ctx, 3.0, words.center(), 1, &mut draw);
        assert!(!all.get(), "and back off");
        assert_eq!(changed.get(), 2);
    }

    const LOG: &[&str] = &["Frame-time log"];

    #[test]
    fn a_rare_row_shows_when_set_or_asked_for_and_then_stays() {
        let ctx = egui::Context::default();
        assert!(!shown(&ctx, LOG, false, false));
        assert!(shown(&ctx, LOG, false, true));
        assert!(!shown(&ctx, LOG, false, false));
        assert!(shown(&ctx, LOG, true, false));
        assert!(shown(&ctx, LOG, false, false), "switched off, it stays under the pointer");
        assert!(!shown(&ctx, &["FSR version"], false, false), "each row for itself");
    }

    #[test]
    fn a_link_to_a_rare_row_finds_it() {
        let ctx = egui::Context::default();
        cmdpal::ask_goto(&ctx, "AMD frame pacing");
        assert!(!shown(&ctx, LOG, false, false));
        assert!(shown(&ctx, &["FSR version", "AMD frame pacing"], false, false));
        glass::play::jump_to(&ctx, "Potato mode");
        assert!(shown(&ctx, &["Potato mode"], false, false));
    }

    /// Every title a page hides is a row of that page: one renamed there
    /// would leave its links and its search without the row. Every file of
    /// the window's code that hides rows is read, so a page that starts
    /// hiding rows is checked too.
    #[test]
    fn the_rows_the_page_hides_are_its_rows() {
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("the ui sources") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui"), &mut files);
        assert!(files.len() > 20, "{}", files.len());
        let (mut hidden, mut on_pages) = (0, 0);
        for file in files.iter().filter(|f| !f.ends_with("less.rs")) {
            let src = std::fs::read_to_string(file).expect("a source");
            for (at, call) in src.match_indices("less::shown(") {
                let after = &src[at + call.len()..];
                let titles = after.split_once('[').and_then(|(_, t)| t.split_once(']')).expect("the titles").0;
                // The function the call is in, and the page it draws on.
                let name: String = src[..at]
                    .rsplit_once("fn ")
                    .expect("in a function")
                    .1
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let page = cmdpal::rows_in(&format!("fn {name}() {{ setting(ui, \"probe\", \"\"); }}")).first().map(|r| r.page);
                for title in titles.split('"').skip(1).step_by(2) {
                    let at_file = format!("{}: {name}: {title}", file.display());
                    match page {
                        Some(page) => {
                            assert!(cmdpal::rows().iter().any(|r| r.page == page && r.title == title), "{at_file}");
                            on_pages += 1;
                        }
                        // A function the search does not read: the row is
                        // still drawn in the same file.
                        None => assert!(src.matches(&format!("\"{title}\"")).count() >= 2, "{at_file}"),
                    }
                    hidden += 1;
                }
            }
        }
        assert!(hidden >= 8 && on_pages >= 8, "{hidden} {on_pages}");
    }
}
