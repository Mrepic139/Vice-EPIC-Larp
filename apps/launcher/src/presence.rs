//! A thread of the launcher's own that follows the game it started: reads
//! larp's `logs\live.txt` every 5 s while it runs (for the Play page) and
//! keeps the Discord status ([`crate::discord`]) to it when that is on.
//! It runs only while it is [`wanted`]: the Discord status is on with an
//! application ID, or a game runs whose frame rate the Play page shows.
//! Then it looks once a second at the game's phase; with no game running it
//! reads no file and holds no pipe.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::discord::{self, Client, Status};
use crate::live::{self, Live};
use crate::run::{Game, Phase, Wake};

/// How often the thread looks.
const STEP: Duration = Duration::from_secs(1);
/// How often `live.txt` is read (larp writes it every 5 s).
const READ_EVERY: Duration = Duration::from_secs(5);

/// What the page asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Wanted {
    on: bool,
    id: String,
    /// A game runs and the Play page shows its frame rate.
    live: bool,
}

/// Whether the thread is wanted: the Discord status `on` with an
/// application ID Discord can take (`id`), or `live`: a game runs and the
/// Play page shows its frame rate from `live.txt`.
pub fn wanted(on: bool, id: &str, live: bool) -> bool {
    (on && discord::valid_id(id)) || live
}

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub status: Status,
    /// The running game's frame rate now (none: no game, or no fresh file).
    pub live: Option<Live>,
}

#[derive(Default)]
struct Shared {
    wanted: Mutex<Wanted>,
    report: Mutex<Report>,
    /// The thread runs.
    running: AtomicBool,
    /// It could not be started: not tried again.
    refused: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The handle the window keeps.
#[derive(Clone)]
pub struct Presence {
    shared: Arc<Shared>,
    game: Arc<Game>,
    logs: PathBuf,
    wake: Wake,
}

impl Presence {
    /// For `game`, whose larp writes to `logs`; `wake` redraws the window
    /// when what it shows changes. No thread yet: [`Self::configure`]
    /// starts it when it is [`wanted`].
    pub fn new(game: Arc<Game>, logs: PathBuf, wake: Wake) -> Presence {
        Presence {
            shared: Arc::new(Shared::default()),
            game,
            logs,
            wake,
        }
    }

    /// The Discord status on or off, the application's ID, and whether the
    /// Play page shows a running game's frame rate (`live`): cheap, so the
    /// window calls it every frame. Starts the thread when it is wanted and
    /// not running; it ends by itself once it is not wanted.
    pub fn configure(&self, on: bool, id: &str, live: bool) {
        {
            let mut w = lock(&self.shared.wanted);
            if w.on != on || w.id != id || w.live != live {
                *w = Wanted {
                    on,
                    id: id.to_owned(),
                    live,
                };
            }
        }
        if wanted(on, id, live) {
            self.spawn();
        }
    }

    /// Whether the thread runs.
    #[cfg(test)]
    fn running(&self) -> bool {
        self.shared.running.load(Ordering::SeqCst)
    }

    fn spawn(&self) {
        if self.shared.refused.load(Ordering::SeqCst)
            || self
                .shared
                .running
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return;
        }
        let (worker, game, logs, wake) = (
            Arc::clone(&self.shared),
            Arc::clone(&self.game),
            self.logs.clone(),
            self.wake.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("discord-status".into())
            .spawn(move || {
                follow(&worker, &game, &logs, &wake);
                worker.running.store(false, Ordering::SeqCst);
                // Asked for again as it ended (the window saw it running):
                // the window's next frame starts it again.
                let asked = lock(&worker.wanted).clone();
                if wanted(asked.on, &asked.id, asked.live) {
                    wake();
                }
            });
        if spawned.is_err() {
            self.shared.running.store(false, Ordering::SeqCst);
            self.shared.refused.store(true, Ordering::SeqCst);
            lock(&self.shared.report).status =
                Status::Refused("the launcher could not start its thread".into());
        }
    }

    pub fn report(&self) -> Report {
        lock(&self.shared.report).clone()
    }
}

/// When the game started, in milliseconds since 1970, from how long ago it
/// did.
fn start_ms(since: Instant) -> Option<u64> {
    let started = SystemTime::now().checked_sub(since.elapsed())?;
    started
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

/// The thread: until it is not [`wanted`], after a last step that clears
/// what Discord shows.
fn follow(shared: &Shared, game: &Game, logs: &std::path::Path, wake: &Wake) {
    let mut client = Client::new(discord::pipes(), std::process::id());
    // The run followed: its pid, when it started, the file last read.
    let mut run: Option<(u32, Option<u64>)> = None;
    let mut live: Option<Live> = None;
    let mut read_at: Option<Instant> = None;
    loop {
        let now = Instant::now();
        match game.phase() {
            Phase::Running { pid, since } => {
                if run.is_none_or(|(p, _)| p != pid) {
                    run = Some((pid, start_ms(since)));
                    (live, read_at) = (None, None);
                }
                if read_at.is_none_or(|t| now.duration_since(t) >= READ_EVERY) {
                    read_at = Some(now);
                    live = live::read(logs, pid, SystemTime::now());
                }
            }
            _ => (run, live, read_at) = (None, None, None),
        }
        let asked = lock(&shared.wanted).clone();
        let want = run
            .filter(|_| asked.on)
            .map(|(_, start)| discord::activity(live.as_ref(), start));
        client.tick(&asked.id, want.as_ref(), now);
        let report = Report {
            status: client.status().clone(),
            live: live.clone(),
        };
        let changed = {
            let mut shown = lock(&shared.report);
            let changed = *shown != report;
            *shown = report;
            changed
        };
        if changed {
            wake();
        }
        if !wanted(asked.on, &asked.id, asked.live && run.is_some()) {
            // Discord was cleared by this step; no frame rate is kept.
            lock(&shared.report).live = None;
            return;
        }
        std::thread::sleep(STEP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_is_now_less_how_long_ago() {
        let since = Instant::now()
            .checked_sub(Duration::from_secs(90))
            .unwrap_or_else(Instant::now);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let start = start_ms(since).unwrap();
        assert!(
            start <= now_ms && now_ms - start < 200_000,
            "{start} {now_ms}"
        );
    }

    const ID: &str = "123456789012345678";

    fn idle() -> Presence {
        let logs = std::env::temp_dir().join(format!("vicelarp-presence-{}", std::process::id()));
        Presence::new(Arc::new(Game::default()), logs, Arc::new(|| {}))
    }

    /// Waits up to 5 s (the thread looks once a second) for `done`.
    fn within(done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while !done() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        done()
    }

    #[test]
    fn the_thread_is_wanted_for_a_discord_status_with_an_id_or_a_running_games_frame_rate() {
        assert!(!wanted(false, "", false));
        assert!(!wanted(true, "", false), "on with no ID sends nothing");
        assert!(!wanted(true, "12", false), "nor with an ID Discord cannot take");
        assert!(!wanted(false, ID, false), "an ID with the status off");
        assert!(wanted(true, &format!(" {ID} "), false));
        assert!(wanted(false, "", true), "the Play page's frame rate while a game runs");
    }

    #[test]
    fn configure_keeps_what_the_page_asked_for() {
        let p = idle();
        p.configure(true, ID, false);
        assert_eq!(
            *lock(&p.shared.wanted),
            Wanted {
                on: true,
                id: ID.into(),
                live: false,
            }
        );
        assert_eq!(p.report(), Report::default());
        p.configure(false, "", false);
    }

    #[test]
    fn no_thread_runs_until_it_is_wanted_and_it_ends_when_it_is_not() {
        let p = idle();
        p.configure(false, "", false);
        p.configure(true, "", false);
        p.configure(false, ID, false);
        assert!(!p.running(), "off, or no ID: no thread");
        p.configure(true, ID, false);
        assert!(p.running(), "on with an ID: started");
        p.configure(false, ID, false);
        assert!(within(|| !p.running()), "off again: it ends");
        // Asked for a game's frame rate with none running: it ends by itself.
        p.configure(false, "", true);
        assert!(within(|| !p.running()));
        assert_eq!(p.report(), Report::default());
    }

    #[test]
    fn a_thread_that_ends_while_it_is_asked_for_again_wakes_the_window_to_start_it() {
        use std::sync::atomic::AtomicUsize;
        let woken = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&woken);
        let logs = std::env::temp_dir().join(format!("vicelarp-presence-w-{}", std::process::id()));
        let wake: Wake = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let p = Presence::new(Arc::new(Game::default()), logs, wake);
        // The window still asks for a frame rate (as it would just before a
        // game starts), the thread sees none and ends: the window is woken,
        // and its next frame starts the thread again.
        p.configure(false, "", true);
        assert!(within(|| !p.running()));
        assert!(woken.load(Ordering::SeqCst) >= 1);
        // Not asked for: it ends quietly.
        woken.store(0, Ordering::SeqCst);
        p.configure(true, ID, false);
        p.configure(false, "", false);
        assert!(within(|| !p.running()));
        assert_eq!(woken.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_window_starts_no_thread_at_its_start() {
        let ui = include_str!("ui.rs");
        assert!(!ui.contains("presence::Presence::start("));
        assert!(ui.contains("presence::Presence::new("));
    }
}
