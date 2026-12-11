//! A thread of the launcher's own that follows the game it started: reads
//! larp's `logs\live.txt` every 5 s while it runs (for the Play page) and
//! keeps the Discord status ([`crate::discord`]) to it when that is on.
//! It looks once a second at the game's phase; with no game running it
//! reads no file and holds no pipe.

use std::path::PathBuf;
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
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The handle the window keeps.
#[derive(Clone)]
pub struct Presence {
    shared: Arc<Shared>,
}

impl Presence {
    /// Starts the thread for `game`, whose larp writes to `logs`; `wake`
    /// redraws the window when what it shows changes.
    pub fn start(game: Arc<Game>, logs: PathBuf, wake: Wake) -> Presence {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("discord-status".into())
            .spawn(move || follow(&worker, &game, &logs, &wake));
        if spawned.is_err() {
            lock(&shared.report).status =
                Status::Refused("the launcher could not start its thread".into());
        }
        Presence { shared }
    }

    /// The Discord status on or off, and the application's ID: cheap, so
    /// the window calls it every frame.
    pub fn configure(&self, on: bool, id: &str) {
        let mut w = lock(&self.shared.wanted);
        if w.on != on || w.id != id {
            *w = Wanted {
                on,
                id: id.to_owned(),
            };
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
        let wanted = lock(&shared.wanted).clone();
        let want = run
            .filter(|_| wanted.on)
            .map(|(_, start)| discord::activity(live.as_ref(), start));
        client.tick(&wanted.id, want.as_ref(), now);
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

    #[test]
    fn configure_keeps_what_the_page_asked_for() {
        let p = Presence {
            shared: Arc::new(Shared::default()),
        };
        p.configure(true, "123456789012345678");
        assert_eq!(
            *lock(&p.shared.wanted),
            Wanted {
                on: true,
                id: "123456789012345678".into()
            }
        );
        assert_eq!(p.report(), Report::default());
    }
}
