//! While the window is minimized (as it is by default while the game runs),
//! eframe runs no `ui` pass at all, only [`eframe::App::logic`]: the close
//! guard and the window's return at the end of a run, both in `ui`, did not
//! run. A Close from the taskbar then ended the launcher under the game,
//! whose output goes through the launcher's pipes, and the window stayed
//! down after the game ended, with the run not yet counted.

use eframe::egui::{self, ViewportCommand};

/// What `logic` does with the window: `busy`, the game is starting or
/// running; `was_running`, the launcher last saw it running. Returns whether
/// a close was refused (the play bar says why once the window is back).
pub(super) fn logic(ctx: &egui::Context, busy: bool, was_running: bool) -> bool {
    let (closing, minimized) = ctx.input(|i| (i.viewport().close_requested(), i.viewport().minimized == Some(true)));
    let refused = closing && busy;
    if refused {
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
    }
    // The run ended while the window was down: up again, so the next pass
    // follows the end (the run counted, F10's changes read back).
    if minimized && was_running && !busy {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    }
    refused
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands `logic` sends on a logic-only pass, as eframe runs it
    /// for a minimized window.
    fn hidden_pass(minimized: bool, close: bool, busy: bool, was_running: bool) -> (bool, Vec<ViewportCommand>) {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.minimized = Some(minimized);
        if close {
            viewport.events.push(egui::ViewportEvent::Close);
        }
        let mut refused = false;
        let out = ctx.run_logic(&input, |ctx| refused = logic(ctx, busy, was_running));
        (refused, out.viewport_commands.get(&egui::ViewportId::ROOT).cloned().unwrap_or_default())
    }

    #[test]
    fn a_close_while_the_game_runs_is_refused_with_the_window_down() {
        let (refused, commands) = hidden_pass(true, true, true, true);
        assert!(refused);
        assert!(commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
        // Once the game is over, a close is a close.
        let (refused, commands) = hidden_pass(true, true, false, false);
        assert!(!refused);
        assert!(!commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
    }

    #[test]
    fn the_window_comes_back_when_the_game_ends_while_it_is_down() {
        let (_, commands) = hidden_pass(true, false, false, true);
        assert_eq!(commands, [ViewportCommand::Minimized(false)]);
        // Still playing, or not minimized, or no run ended: nothing.
        assert!(hidden_pass(true, false, true, true).1.is_empty());
        assert!(hidden_pass(false, false, false, true).1.is_empty());
        assert!(hidden_pass(true, false, false, false).1.is_empty());
    }

    /// The app hands its state to this from `logic`, which eframe calls
    /// before every `ui` and alone while the window is down.
    #[test]
    fn the_app_runs_it_from_logic() {
        let ui = include_str!("../ui.rs");
        let body = ui.split("fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {").nth(1).expect("App::logic");
        let body = body.split("\n    }\n").next().unwrap();
        assert!(body.contains("hidden::logic(ctx, busy, was_running)"), "{body}");
    }
}
