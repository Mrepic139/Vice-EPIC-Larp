//! "Your phone becomes the map": while the switch is on and the game runs, a
//! small web server on the home network shows a live map on a phone and
//! takes a tap as a waypoint.
//!
//! The launcher and GG Extras talk through files in
//! `%LOCALAPPDATA%\larp\phone-map`:
//!
//! - `on`: written by the launcher while the server runs and rewritten every
//!   few seconds; GG Extras treats a missing or old one as off and then
//!   writes nothing.
//! - `state.txt`: GG Extras' latest position, about five times a second
//!   ([`state`]).
//! - `command.txt`: a waypoint tapped on the phone, written by the launcher;
//!   GG Extras reads it, deletes it and places the pin on its script thread.
//!
//! The server binds to the PC's home-network (private IPv4) address only,
//! answers home-network peers only, and serves three paths behind a fresh
//! 128-bit secret in the link ([`http`]).

pub mod http;
pub mod qr;
pub mod state;

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::run::Wake;
use http::{Limiter, Method, PhoneCommand, Response, Route};
use state::{GameState, Trail};

/// The page the phone opens: one file, its script and style inline.
const PAGE: &str = include_str!("phonemap/page.html");

/// At most this many requests are answered at once; more are closed.
const MAX_ACTIVE: usize = 8;
/// A request has this long to arrive whole.
const REQUEST_TIME: Duration = Duration::from_secs(3);
/// How often `state.txt` is read.
const STATE_EVERY: Duration = Duration::from_millis(200);
/// How often the `on` file is rewritten, so a launcher that went away
/// leaves an old one GG Extras ignores.
const FLAG_EVERY: Duration = Duration::from_secs(5);
/// A phone counts as looking for this long after its last request.
const PHONE_SEEN: Duration = Duration::from_secs(15);
/// After a failed start, the next try.
const RETRY: Duration = Duration::from_secs(10);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `%LOCALAPPDATA%\larp\<name>`, the folder larp's own data is beside.
pub fn local_folder(name: &str) -> Option<PathBuf> {
    let absolute = |v: Option<std::ffi::OsString>| v.map(PathBuf::from).filter(|p| p.is_absolute());
    #[cfg(windows)]
    let base = absolute(std::env::var_os("LOCALAPPDATA"));
    #[cfg(not(windows))]
    let base = absolute(std::env::var_os("XDG_CACHE_HOME"))
        .or_else(|| absolute(std::env::var_os("HOME")).map(|h| h.join(".cache")));
    base.map(|b| b.join("larp").join(name))
}

/// The folder the launcher and GG Extras share for the phone map.
pub fn folder() -> Option<PathBuf> {
    local_folder("phone-map")
}

/// What the Play page shows about the phone map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// A game is running (the server can only run then).
    pub game: bool,
    /// The link to open on the phone, while the server runs.
    pub link: Option<String>,
    /// Why the server is not running, when it should be.
    pub problem: Option<String>,
    /// Phones that asked in the last few seconds.
    pub phones: usize,
    /// GG Extras is writing the position.
    pub live: bool,
}

static WANTED: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<Status> = Mutex::new(Status {
    game: false,
    link: None,
    problem: None,
    phones: 0,
    live: false,
});

/// The switch on the Play page: starts or stops the server of a running
/// game within a quarter of a second.
pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

pub fn status() -> Status {
    lock(&STATUS).clone()
}

fn set_status(wake: &Wake, change: impl FnOnce(&mut Status)) {
    let changed = {
        let mut s = lock(&STATUS);
        let before = s.clone();
        change(&mut s);
        *s != before
    };
    if changed {
        wake();
    }
}

/// The phone map for one game run: [`Session::tick`] from the run's loop
/// starts and stops the server as the switch says; dropping it stops the
/// server and clears the shared files.
pub struct Session {
    wake: Wake,
    server: Option<Server>,
    next_try: Instant,
}

impl Session {
    pub fn begin(on: bool, wake: Wake) -> Self {
        set_wanted(on);
        set_status(&wake, |s| {
            *s = Status {
                game: true,
                ..Status::default()
            }
        });
        if let Some(dir) = folder() {
            clear_files(&dir);
        }
        let mut session = Self {
            wake,
            server: None,
            next_try: Instant::now(),
        };
        session.tick();
        session
    }

    pub fn tick(&mut self) {
        let wanted = WANTED.load(Ordering::Relaxed);
        if !wanted {
            if let Some(server) = self.server.take() {
                server.stop();
            }
            set_status(&self.wake, |s| {
                s.link = None;
                s.problem = None;
                s.phones = 0;
                s.live = false;
            });
            return;
        }
        if self.server.as_ref().is_some_and(Server::finished) {
            self.server = None;
            self.next_try = Instant::now() + RETRY;
            set_status(&self.wake, |s| {
                s.link = None;
                s.problem = Some("The phone map stopped. Trying again in a few seconds.".into());
            });
        }
        if self.server.is_some() || Instant::now() < self.next_try {
            return;
        }
        match self.start() {
            Ok(server) => {
                let link = server.link.clone();
                self.server = Some(server);
                set_status(&self.wake, |s| {
                    s.link = Some(link);
                    s.problem = None;
                });
            }
            Err(e) => {
                self.next_try = Instant::now() + RETRY;
                set_status(&self.wake, |s| {
                    s.link = None;
                    s.problem = Some(e);
                });
            }
        }
    }

    fn start(&self) -> Result<Server, String> {
        let dir = folder().ok_or("Windows did not say where the local app data folder is.")?;
        let ip = lan_ip().ok_or(
            "This PC has no home-network address (192.168.x.x, 10.x.x.x or 172.16-31.x.x). \
             Connect it to your router by Wi-Fi or cable.",
        )?;
        if !http::bind_allowed(ip) {
            return Err("This PC's address is not a home-network one.".into());
        }
        Server::start(Config {
            ip,
            folder: dir,
            allow: http::peer_allowed,
            report: true,
            wake: self.wake.clone(),
        })
        .map_err(|e| format!("The phone map could not start: {e}"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.stop();
        }
        if let Some(dir) = folder() {
            clear_files(&dir);
        }
        set_status(&self.wake, |s| *s = Status::default());
    }
}

fn clear_files(dir: &Path) {
    for name in ["on", "state.txt", "command.txt", "command.tmp"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// Writes `bytes` to `path` whole or not at all: a temporary file beside it,
/// then a rename over it.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// `n` bytes from the system's secure random source, or none (and then
/// the server does not start: a guessable link is no link).
fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0u8; N];
    #[cfg(windows)]
    {
        use windows::Win32::Security::Cryptography::{
            BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
        };
        // SAFETY: `out` is a valid buffer of its length; no algorithm handle
        // is needed with the system-preferred flag.
        let status = unsafe { BCryptGenRandom(None, &mut out, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        status.is_ok().then_some(out)
    }
    #[cfg(not(windows))]
    {
        let mut f = std::fs::File::open("/dev/urandom").ok()?;
        f.read_exact(&mut out).ok()?;
        Some(out)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The PC's home-network address: the one its default route leaves from
/// when that is private, else the best private one of the others found.
fn lan_ip() -> Option<Ipv4Addr> {
    // Connecting a UDP socket only picks the route; nothing is sent.
    let via = |to: &str| -> Option<Ipv4Addr> {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect(to).ok()?;
        match s.local_addr().ok()?.ip() {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        }
    };
    let default = via("203.0.113.1:9");
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut others: Vec<Ipv4Addr> = [
        "192.168.0.1:9",
        "192.168.1.1:9",
        "10.0.0.1:9",
        "172.16.0.1:9",
    ]
    .iter()
    .filter_map(|to| via(to))
    .collect();
    if let Some(ip) = pick_lan(default, &others) {
        return Some(ip);
    }
    // Only then the PC's own name, which Windows may look up.
    #[cfg(windows)]
    if let Some(name) = std::env::var_os("COMPUTERNAME").and_then(|n| n.into_string().ok()) {
        others.extend(own_addresses(name));
    }
    pick_lan(default, &others)
}

/// The IPv4 addresses Windows gives for the PC's own name, waited for at
/// most half a second: the run's loop calls this, and a lookup stuck on the
/// network is left to finish on its own thread.
#[cfg(windows)]
fn own_addresses(name: String) -> Vec<Ipv4Addr> {
    use std::net::ToSocketAddrs;
    let (send, receive) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("phone-map-name".into())
        .spawn(move || {
            let found: Vec<Ipv4Addr> = (name.as_str(), 0)
                .to_socket_addrs()
                .map(|addrs| {
                    addrs
                        .filter_map(|a| match a.ip() {
                            IpAddr::V4(v4) => Some(v4),
                            IpAddr::V6(_) => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let _ = send.send(found);
        });
    if spawned.is_err() {
        return Vec::new();
    }
    receive
        .recv_timeout(Duration::from_millis(500))
        .unwrap_or_default()
}

/// The default route's address when it is private, else the first private
/// one of `others`, a 192.168 one before a 10 one before a 172.16-31 one
/// (the range virtual switches use most).
fn pick_lan(default: Option<Ipv4Addr>, others: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    if let Some(d) = default.filter(|d| http::bind_allowed(*d)) {
        return Some(d);
    }
    let rank = |ip: &Ipv4Addr| match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        _ => 2,
    };
    others
        .iter()
        .copied()
        .filter(|ip| http::bind_allowed(*ip))
        .min_by_key(rank)
}

struct Config {
    ip: Ipv4Addr,
    folder: PathBuf,
    /// Which peers are answered ([`http::peer_allowed`]; the tests' own).
    allow: fn(IpAddr) -> bool,
    /// Keeps the Play page's figures ([`status`]) current; the tests'
    /// servers leave that process-wide state alone.
    report: bool,
    wake: Wake,
}

/// The latest state and the trail, as the server last read them.
#[derive(Default)]
struct Live {
    state: Option<GameState>,
    changed_at: Option<Instant>,
    trail: Trail,
}

/// What the request handlers share.
struct Shared {
    token: String,
    host: String,
    folder: PathBuf,
    live: Mutex<Live>,
    any: Mutex<Limiter>,
    taps: Mutex<Limiter>,
    phones: Mutex<HashMap<IpAddr, Instant>>,
    active: AtomicUsize,
    commands: AtomicU64,
}

struct Server {
    link: String,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Server {
    fn start(config: Config) -> std::io::Result<Server> {
        let token = random_bytes::<16>()
            .map(|b| hex(&b))
            .ok_or_else(|| std::io::Error::other("no secure random numbers from Windows"))?;
        // The PC's home-network address only: never every interface.
        let listener = TcpListener::bind(SocketAddr::from((config.ip, 0)))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        std::fs::create_dir_all(&config.folder)?;
        clear_files(&config.folder);
        write_whole(&config.folder.join("on"), b"larp-phone-map on\n")?;
        let host = format!("{}:{}", config.ip, addr.port());
        let link = format!("http://{host}/m/{token}/");
        let shared = Arc::new(Shared {
            token,
            host,
            folder: config.folder.clone(),
            live: Mutex::new(Live::default()),
            // Two polls a second from a phone, a page load's few requests on
            // top; a tap at most every half second or so.
            any: Mutex::new(Limiter::new(12.0, 24.0)),
            taps: Mutex::new(Limiter::new(2.0, 3.0)),
            phones: Mutex::new(HashMap::new()),
            active: AtomicUsize::new(0),
            commands: AtomicU64::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("phone-map".into())
                .spawn(move || serve(&listener, &shared, &config, &stop))?
        };
        Ok(Server { link, stop, thread })
    }

    fn finished(&self) -> bool {
        self.thread.is_finished()
    }

    fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.join();
    }
}

/// The server's own thread: takes connections, reads `state.txt`, keeps
/// the `on` file fresh and the Play page's figures current.
fn serve(listener: &TcpListener, shared: &Arc<Shared>, config: &Config, stop: &AtomicBool) {
    let state_path = config.folder.join("state.txt");
    let mut last_state = Instant::now() - STATE_EVERY;
    let mut last_flag = Instant::now();
    let mut last_status = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => take(stream, peer.ip(), shared, config.allow),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40))
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            // A connection reset before it was taken, and the like.
            Err(_) => std::thread::sleep(Duration::from_millis(40)),
        }
        let now = Instant::now();
        if now.duration_since(last_state) >= STATE_EVERY {
            last_state = now;
            read_state(&state_path, &mut lock(&shared.live), now);
        }
        if now.duration_since(last_flag) >= FLAG_EVERY {
            last_flag = now;
            let _ = write_whole(&config.folder.join("on"), b"larp-phone-map on\n");
        }
        if config.report && now.duration_since(last_status) >= Duration::from_secs(1) {
            last_status = now;
            let phones = {
                let mut seen = lock(&shared.phones);
                seen.retain(|_, at| now.duration_since(*at) < PHONE_SEEN);
                seen.len()
            };
            let live = lock(&shared.live)
                .changed_at
                .is_some_and(|at| now.duration_since(at) < Duration::from_secs(3));
            set_status(&config.wake, |s| {
                s.phones = phones;
                s.live = live;
            });
        }
    }
    let _ = std::fs::remove_file(config.folder.join("on"));
}

/// Reads `state.txt` when it changed; a file too big, half written or
/// broken is passed over and the last good state kept.
fn read_state(path: &Path, live: &mut Live, now: Instant) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.len() > state::MAX_STATE_BYTES as u64 {
        return;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    let mut text = String::new();
    if (&mut file)
        .take(state::MAX_STATE_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .is_err()
    {
        return;
    }
    let Some(new) = state::parse_state(&text) else {
        return;
    };
    if live.state.as_ref().is_some_and(|old| old.seq == new.seq) {
        return;
    }
    live.trail.add(new.x, new.y, new.in_vehicle);
    live.state = Some(new);
    live.changed_at = Some(now);
}

/// Hands a new connection to a thread of its own, when its peer may ask
/// and there is room; otherwise closes it before reading a byte.
fn take(stream: TcpStream, peer: IpAddr, shared: &Arc<Shared>, allow: fn(IpAddr) -> bool) {
    if !allow(peer) {
        return;
    }
    if shared.active.fetch_add(1, Ordering::AcqRel) >= MAX_ACTIVE {
        shared.active.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    /// Gives the place back however the request ends.
    struct Slot(Arc<Shared>);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.active.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let slot = Slot(Arc::clone(shared));
    // A failed spawn drops the closure, and the slot with it.
    let _ = std::thread::Builder::new()
        .name("phone-map-request".into())
        .spawn(move || handle(stream, peer, &slot.0));
}

fn handle(mut stream: TcpStream, peer: IpAddr, shared: &Shared) {
    // A taken connection inherits the listener's non-blocking mode on Windows.
    if stream.set_nonblocking(false).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .is_err()
        || stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .is_err()
    {
        return;
    }
    let deadline = Instant::now() + REQUEST_TIME;
    let response = match read_request(&mut stream, deadline) {
        Ok((head, body)) => answer(&head, &body, peer, shared, Instant::now()),
        Err(Some(status)) => Response::text(status),
        Err(None) => return,
    };
    let _ = stream.write_all(&response.to_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    // Whatever the phone still sends is read and dropped (a little, for a
    // moment), so closing does not reset the connection under the answer.
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = (&mut stream).take(16 * 1024).read_to_end(&mut Vec::new());
}

/// The request's head and body, within the size limits and the time
/// allowed: `Err(Some(status))` to answer, `Err(None)` to just close.
fn read_request(
    stream: &mut impl Read,
    deadline: Instant,
) -> Result<(http::Head, Vec<u8>), Option<u16>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let end = loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        if buf.len() > http::MAX_HEAD {
            return Err(Some(http::Bad::HeadTooLarge.status()));
        }
        if Instant::now() >= deadline {
            return Err(None);
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(None),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(None),
        }
    };
    let head = http::parse_head(&buf[..end]).map_err(|b| Some(b.status()))?;
    let want = match (head.method, head.content_length) {
        (Method::Get, None | Some(0)) => 0,
        (Method::Get, Some(_)) => return Err(Some(400)),
        (Method::Post, Some(n)) => n,
        (Method::Post, None) => return Err(Some(400)),
    };
    let mut body = buf[end..].to_vec();
    while body.len() < want {
        if Instant::now() >= deadline {
            return Err(None);
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(None),
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(None),
        }
    }
    body.truncate(want);
    Ok((head, body))
}

/// The answer to one whole request.
fn answer(head: &http::Head, body: &[u8], peer: IpAddr, shared: &Shared, now: Instant) -> Response {
    // Every request counts, a wrong guess at the link's secret too.
    if !lock(&shared.any).allow(peer, now) {
        return Response::text(429);
    }
    let route = http::route(head, &shared.token, &shared.host);
    if matches!(route, Route::Page | Route::State { .. } | Route::Waypoint) {
        lock(&shared.phones).insert(peer, now);
    }
    match route {
        Route::NotFound => Response::text(404),
        Route::WrongMethod => Response::text(405),
        Route::Page => match random_bytes::<16>() {
            Some(bytes) => {
                let nonce = hex(&bytes);
                Response::page(PAGE.replace("{{NONCE}}", &nonce), nonce)
            }
            None => Response::text(503),
        },
        Route::State { since } => {
            let live = lock(&shared.live);
            let age = live
                .changed_at
                .map(|at| now.saturating_duration_since(at).as_secs_f32());
            Response::json(state::state_json(
                live.state.as_ref(),
                age,
                &live.trail,
                since,
            ))
        }
        Route::Waypoint => {
            if !lock(&shared.taps).allow(peer, now) {
                return Response::text(429);
            }
            let json = head
                .content_type
                .as_deref()
                .is_some_and(|t| t == "application/json" || t.starts_with("application/json;"));
            if !json {
                return Response::text(415);
            }
            let Some(command) = http::parse_command(body) else {
                return Response::text(400);
            };
            let seq = shared.commands.fetch_add(1, Ordering::Relaxed) + 1;
            match write_whole(
                &shared.folder.join("command.txt"),
                command_text(seq, command).as_bytes(),
            ) {
                Ok(()) => Response::json("{\"ok\":true}".into()),
                Err(_) => Response::text(503),
            }
        }
    }
}

/// `command.txt` for GG Extras: a pin at a spot, or none.
fn command_text(seq: u64, command: PhoneCommand) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let what = match command {
        PhoneCommand::Waypoint(x, y) => format!("waypoint {x:.1} {y:.1}"),
        PhoneCommand::Clear => "clear".into(),
    };
    format!("larp-phone-map-command 1\nseq {stamp}{seq:04}\n{what}\nend\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_network_address_is_picked_over_others() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().expect("ip");
        assert_eq!(
            pick_lan(Some(ip("192.168.178.24")), &[ip("10.0.0.5")]),
            Some(ip("192.168.178.24"))
        );
        // A virtual switch's 172 address does not win over Wi-Fi's 192.168 one.
        assert_eq!(
            pick_lan(
                Some(ip("100.80.1.2")),
                &[ip("172.20.0.1"), ip("192.168.1.9"), ip("10.1.1.1")]
            ),
            Some(ip("192.168.1.9"))
        );
        assert_eq!(
            pick_lan(Some(ip("172.17.0.2")), &[ip("192.168.1.9")]),
            Some(ip("172.17.0.2"))
        );
        // The internet, carrier-grade NAT, loopback and link-local are never bound.
        assert_eq!(
            pick_lan(
                Some(ip("81.2.69.160")),
                &[ip("100.64.0.1"), ip("127.0.0.1"), ip("169.254.3.4")]
            ),
            None
        );
        assert_eq!(pick_lan(None, &[]), None);
    }

    #[test]
    fn commands_are_written_for_gg_extras_to_read() {
        let w = command_text(3, PhoneCommand::Waypoint(-812.25, 1500.0));
        assert!(w.starts_with("larp-phone-map-command 1\nseq "), "{w}");
        assert!(w.ends_with("0003\nwaypoint -812.2 1500.0\nend\n"), "{w}");
        assert!(command_text(4, PhoneCommand::Clear).ends_with("\nclear\nend\n"));
    }

    #[test]
    fn random_bytes_are_there_and_differ() {
        let a = random_bytes::<16>().expect("random");
        let b = random_bytes::<16>().expect("random");
        assert_ne!(a, b);
        assert_eq!(hex(&a).len(), http::TOKEN_LEN);
    }

    struct Test {
        dir: PathBuf,
        server: Option<Server>,
    }

    impl Test {
        fn start(tag: &str, allow: fn(IpAddr) -> bool) -> Test {
            let dir = std::env::temp_dir()
                .join(format!("larpcity-phonemap-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let server = Server::start(Config {
                ip: Ipv4Addr::LOCALHOST,
                folder: dir.clone(),
                allow,
                report: false,
                wake: Arc::new(|| {}),
            })
            .expect("starts");
            Test {
                dir,
                server: Some(server),
            }
        }

        fn link(&self) -> &str {
            &self.server.as_ref().expect("running").link
        }

        fn host(&self) -> String {
            self.link()["http://".len()..]
                .split('/')
                .next()
                .expect("host")
                .to_owned()
        }

        fn path(&self) -> String {
            let host = self.host();
            self.link()[format!("http://{host}").len()..].to_owned()
        }

        /// Sends `request` and returns what came back (empty: closed unanswered).
        fn ask(&self, request: &str) -> String {
            let mut s = TcpStream::connect(self.host()).expect("connects");
            s.set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            let _ = s.write_all(request.as_bytes());
            let mut out = Vec::new();
            let _ = s.read_to_end(&mut out);
            String::from_utf8_lossy(&out).into_owned()
        }

        fn get(&self, path: &str) -> String {
            self.ask(&format!(
                "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
                self.host()
            ))
        }

        fn post(&self, path: &str, kind: &str, body: &str) -> String {
            self.ask(&format!(
                "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
                self.host(),
                body.len()
            ))
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            if let Some(s) = self.server.take() {
                s.stop();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn status_of(response: &str) -> &str {
        response.split(' ').nth(1).unwrap_or("")
    }

    #[test]
    fn the_server_answers_the_link_and_nothing_else() {
        let t = Test::start("serve", |ip| ip.is_loopback());
        let path = t.path();
        assert!(
            t.link().starts_with("http://127.0.0.1:"),
            "bound to the address given only"
        );
        assert!(
            t.dir.join("on").is_file(),
            "GG Extras is told the map is on"
        );

        let page = t.get(&path);
        assert_eq!(status_of(&page), "200", "{page}");
        let nonce = page
            .split("script-src 'nonce-")
            .nth(1)
            .and_then(|r| r.split('\'').next())
            .expect("a nonce in the CSP");
        assert!(
            page.contains(&format!("<script nonce=\"{nonce}\">")),
            "the page's script carries it"
        );
        assert!(page.contains("X-Content-Type-Options: nosniff"));
        assert!(!page.contains("{{NONCE}}"));

        // No state yet, then the one GG Extras wrote.
        let empty = t.get(&format!("{path}state"));
        assert!(
            empty.ends_with("{\"live\":false,\"trail\":{\"from\":0,\"next\":0,\"pts\":[]}}"),
            "{empty}"
        );
        std::fs::write(
            t.dir.join("state.txt"),
            "larp-phone-map 1\nseq 1\nplayer 100 200 30 0\nvehicle 0 0\nend\n",
        )
        .expect("write");
        let state = (0..50)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(100));
                t.get(&format!("{path}state?since=0"))
            })
            .find(|s| s.contains("\"live\":true"))
            .unwrap_or_default();
        assert!(
            state.contains("\"live\":true") && state.contains("\"p\":[100.0,200.0,30.0,0.000]"),
            "{state}"
        );
        assert!(state.contains("Content-Type: application/json\r\n"));

        // A tap becomes command.txt.
        let tap = t.post(
            &format!("{path}waypoint"),
            "application/json",
            "{\"x\":-50.5,\"y\":75}",
        );
        assert_eq!(status_of(&tap), "200", "{tap}");
        let command = std::fs::read_to_string(t.dir.join("command.txt")).expect("command");
        assert!(
            command.contains("\nwaypoint -50.5 75.0\nend\n"),
            "{command}"
        );

        // Everything else is refused.
        let flipped = if path.as_bytes()[3] == b'0' { "1" } else { "0" };
        let wrong = format!("/m/{flipped}{}", &path[4..]);
        assert_eq!(status_of(&t.get(&wrong)), "404");
        assert_eq!(status_of(&t.get("/")), "404");
        assert_eq!(status_of(&t.get(&format!("{path}../../etc/passwd"))), "404");
        assert_eq!(status_of(&t.get(&format!("{path}waypoint"))), "405");
        let other_host = t.ask(&format!(
            "GET {path} HTTP/1.1\r\nHost: evil.example:80\r\n\r\n"
        ));
        assert_eq!(
            status_of(&other_host),
            "404",
            "a page reached by another name is not served"
        );
        let form = t.post(
            &format!("{path}waypoint"),
            "text/plain",
            "{\"x\":1,\"y\":2}",
        );
        assert_eq!(
            status_of(&form),
            "415",
            "a plain form post cannot set a waypoint"
        );
        let junk = t.post(
            &format!("{path}waypoint"),
            "application/json",
            "{\"x\":1e9,\"y\":2}",
        );
        assert_eq!(status_of(&junk), "400");
        let big = t.ask(&format!(
            "POST {path}waypoint HTTP/1.1\r\nHost: {}\r\nContent-Length: 100000\r\n\r\n",
            t.host()
        ));
        assert_eq!(status_of(&big), "413");
        let long = t.ask(&format!("GET /{} HTTP/1.1\r\n", "a".repeat(5000)));
        assert_eq!(status_of(&long), "431");
    }

    #[test]
    fn peers_off_the_home_network_get_no_answer() {
        let t = Test::start("refuse", http::peer_allowed);
        let path = t.path();
        assert_eq!(t.get(&path), "", "closed before a byte is read");
    }

    #[test]
    fn a_flood_is_slowed_down_and_taps_more_so() {
        let shared = Shared {
            token: "0123456789abcdef0123456789abcdef".into(),
            host: "192.168.1.20:5000".into(),
            folder: std::env::temp_dir()
                .join(format!("larpcity-phonemap-flood-{}", std::process::id())),
            live: Mutex::new(Live::default()),
            any: Mutex::new(Limiter::new(12.0, 24.0)),
            taps: Mutex::new(Limiter::new(2.0, 3.0)),
            phones: Mutex::new(HashMap::new()),
            active: AtomicUsize::new(0),
            commands: AtomicU64::new(0),
        };
        let now = Instant::now();
        let peer: IpAddr = "192.168.1.30".parse().expect("ip");
        let guess = http::parse_head(
            b"GET /m/ffffffffffffffffffffffffffffffff/ HTTP/1.1\r\nHost: 192.168.1.20:5000\r\n\r\n",
        )
        .expect("parses");
        let codes: Vec<u16> = (0..30)
            .map(|_| answer(&guess, b"", peer, &shared, now).status)
            .collect();
        assert_eq!(
            codes.iter().filter(|c| **c == 404).count(),
            24,
            "a burst, then"
        );
        assert!(codes[24..].iter().all(|c| *c == 429), "{codes:?}");
        let other: IpAddr = "192.168.1.31".parse().expect("ip");
        assert_eq!(
            answer(&guess, b"", other, &shared, now).status,
            404,
            "another phone is not held up"
        );

        let tap = http::parse_head(
            b"POST /m/0123456789abcdef0123456789abcdef/waypoint HTTP/1.1\r\nHost: 192.168.1.20:5000\r\n\
              Content-Type: application/json\r\nContent-Length: 2\r\n\r\n",
        )
        .expect("parses");
        let codes: Vec<u16> = (0..5)
            .map(|_| answer(&tap, b"{}", other, &shared, now).status)
            .collect();
        assert_eq!(
            codes,
            [400, 400, 400, 429, 429],
            "three taps at once, then a pause"
        );
        assert!(lock(&shared.phones).contains_key(&other));
        assert!(
            !lock(&shared.phones).contains_key(&peer),
            "a wrong secret is no phone"
        );
    }

    #[test]
    fn stopping_clears_the_flag() {
        let mut t = Test::start("stop", |ip| ip.is_loopback());
        assert!(t.dir.join("on").is_file());
        t.server.take().expect("running").stop();
        assert!(!t.dir.join("on").exists());
    }
}
