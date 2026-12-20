//! Which rows of the Graphics page are shown: the ones a player needs, and
//! with "Show every option" on all of them.
//!
//! A row that is set is always shown, so nothing acts unseen; so is one the
//! search, the command palette or a tip leads to. Once shown it stays until
//! the launcher closes, so switching it off does not take it from under the
//! pointer.

use eframe::egui;

use super::{cmdpal, glass};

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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Every title the page hides is a row of it: one renamed there would
    /// leave its links and its search without the row.
    #[test]
    fn the_rows_the_page_hides_are_its_rows() {
        let page = include_str!("pages.rs");
        let mut hidden = 0;
        for call in page.split("less::shown(").skip(1) {
            let titles = call.split_once('[').and_then(|(_, t)| t.split_once(']')).expect("the titles").0;
            for title in titles.split('"').skip(1).step_by(2) {
                assert!(cmdpal::rows().iter().any(|r| r.page == super::super::Page::Graphics && r.title == title), "{title}");
                hidden += 1;
            }
        }
        assert!(hidden >= 8, "{hidden}");
    }
}
