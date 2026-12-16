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
//! - `command.txt`: a waypoint tapped on the phone, written by the launcher
//!   one tap at a time; GG Extras takes it (renames it to a name of its own,
//!   then reads and deletes that) and places the pin on its script thread.
//!
//! The server binds to the PC's home-network (private IPv4) address only,
//! the Wi-Fi's or the cable's rather than a VPN's ([`pick_lan`]), answers
//! home-network peers only, and serves three paths behind a fresh 128-bit
//! secret in the link ([`http`]). Every request has a deadline for the whole
//! of it, and one address can hold only a few of the places at once.

pub mod http;
pub mod qr;
pub mod state;

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
/// And at most this many from one address, so one device cannot take them
/// all (a phone loading the page asks two or three things at once).
const MAX_PER_PEER: usize = 3;
/// A request has this long to arrive whole, head and body, however it
/// trickles in.
const REQUEST_TIME: Duration = Duration::from_secs(3);
/// The answer has this long to be sent whole.
const ANSWER_TIME: Duration = Duration::from_secs(5);
/// After the answer, what the phone still sends is read and dropped for this
/// long in all, so closing does not reset the connection under the answer
/// (a close with unread data sends a reset, and a phone's browser can drop
/// an answer it has not read yet when one comes).
const LINGER_TIME: Duration = Duration::from_millis(500);
/// And at most this much of it.
const LINGER_BYTES: usize = 16 * 1024;
/// How often the PC's home-network address is looked at again while the
/// server runs: when it changed, the server starts again on the new one.
const ADDRESS_EVERY: Duration = Duration::from_secs(10);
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
    /// When the address the server runs on is looked at again.
    next_look: Instant,
}

impl Session {
    /// Starts following the switch for a run (the window keeps it as the
    /// Play page shows it: [`set_wanted`]).
    pub fn begin(wake: Wake) -> Self {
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
            next_look: Instant::now(),
        };
        session.tick();
        session
    }

    pub fn tick(&mut self) {
        let wanted = WANTED.load(Ordering::Relaxed);
        if !wanted {
            // Stopping also takes away a tap GG Extras has not taken yet.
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
        // Another Wi-Fi, a new address from the router, a cable plugged in:
        // the link to the old address is dead, so the server starts again on
        // the new one and the Play page shows the new link. A VPN coming up
        // changes nothing ([`pick_lan`] keeps an address that is still good).
        let serving = self.server.as_ref().map(|s| s.ip);
        if let Some(ip) = serving
            && Instant::now() >= self.next_look
        {
            self.next_look = Instant::now() + ADDRESS_EVERY;
            if lan_ip(Some(ip)) != Some(ip) {
                if let Some(old) = self.server.take() {
                    old.stop();
                }
                self.next_try = Instant::now();
            }
        }
        if self.server.is_some() || Instant::now() < self.next_try {
            return;
        }
        match self.start() {
            Ok(server) => {
                let link = server.link.clone();
                self.server = Some(server);
                self.next_look = Instant::now() + ADDRESS_EVERY;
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
        let ip = lan_ip(None).ok_or(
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
    let _ = std::fs::remove_file(dir.join("on"));
    let _ = std::fs::remove_file(dir.join("state.txt"));
    clear_command(dir);
}

/// Takes away a tap GG Extras has not taken yet.
fn clear_command(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("command.txt"));
    let _ = std::fs::remove_file(dir.join("command.tmp"));
}

/// How often a rename over a file being taken that moment is tried, 5 ms
/// apart.
const RENAME_TRIES: u32 = 20;

/// Writes `bytes` to `path` whole or not at all: a temporary file beside it,
/// then a rename over it. On Windows that rename fails for a moment while
/// GG Extras takes the old file (its own rename of it, a sharing violation):
/// it is tried again for up to 100 ms rather than the tap being lost.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    let mut tries = 1;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if tries < RENAME_TRIES && e.kind() != ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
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

/// The PC's home-network address ([`pick_lan`]), from Windows' list of its
/// adapters and the routes to the internet and to the usual home ranges.
/// `keep`: the address the server runs on, kept while it is still good.
fn lan_ip(keep: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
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
    let adapters = adapters();
    let mut others: Vec<Ipv4Addr> = [
        "192.168.0.1:9",
        "192.168.1.1:9",
        "10.0.0.1:9",
        "172.16.0.1:9",
    ]
    .iter()
    .filter_map(|to| via(to))
    .collect();
    others.extend(adapters.iter().filter(|a| a.up).map(|a| a.ip));
    pick_lan(default, &adapters, &others, keep)
}

/// Windows' interface types (IANA ifType) of a home network's own adapters.
const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;

/// One IPv4 address of the PC's, and what Windows says of its adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Address {
    ip: Ipv4Addr,
    /// The adapter's interface type: 6 Ethernet, 71 Wi-Fi; a VPN's is
    /// another (53 virtual, 23 PPP, 131 tunnel), or a TAP adapter's 6
    /// without a gateway.
    if_type: u32,
    /// The adapter is up.
    up: bool,
    /// Windows calls the adapter a tunnel.
    tunnel: bool,
    /// The adapter has an IPv4 gateway: a router behind it.
    gateway: bool,
}

impl Address {
    /// On a home network's own adapter: Ethernet or Wi-Fi, up, not a
    /// tunnel, with a router behind it. A VPN's adapter, a virtual switch's
    /// and loopback are not.
    fn home(&self) -> bool {
        self.up
            && !self.tunnel
            && self.gateway
            && matches!(self.if_type, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211)
            && http::bind_allowed(self.ip)
    }
}

/// A 192.168 address before a 10 one before a 172.16-31 one (the range
/// virtual switches use most).
fn rank(ip: Ipv4Addr) -> u8 {
    match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        _ => 2,
    }
}

/// The address to serve on, from what the platform found:
///
/// 1. `keep` (the one the server runs on), while it is on a home adapter
///    ([`Address::home`]): a VPN coming up does not break the link;
/// 2. else the best ranked ([`rank`]) on a home adapter, the default route's
///    first among equals: with a VPN up, its private address is the default
///    route's, and the Wi-Fi's or the cable's is still picked;
/// 3. else (no adapter list, as off Windows, or none on a home adapter) the
///    default route's address when it is private, else the best ranked
///    private one of `others`.
fn pick_lan(
    default: Option<Ipv4Addr>,
    adapters: &[Address],
    others: &[Ipv4Addr],
    keep: Option<Ipv4Addr>,
) -> Option<Ipv4Addr> {
    let home = || adapters.iter().filter(|a| a.home()).map(|a| a.ip);
    if let Some(k) = keep.filter(|k| home().any(|ip| ip == *k)) {
        return Some(k);
    }
    if let Some(best) = home().min_by_key(|ip| (rank(*ip), Some(*ip) != default)) {
        return Some(best);
    }
    if let Some(d) = default.filter(|d| http::bind_allowed(*d)) {
        return Some(d);
    }
    others
        .iter()
        .copied()
        .filter(|ip| http::bind_allowed(*ip))
        .min_by_key(|ip| rank(*ip))
}

/// The PC's IPv4 addresses and their adapters, as Windows lists them (none
/// when it does not).
#[cfg(windows)]
fn adapters() -> Vec<Address> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, TUNNEL_TYPE_NONE};
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

    /// The IPv4 address `a` holds, if it holds one.
    fn v4(a: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
        let len = usize::try_from(a.iSockaddrLength).unwrap_or(0);
        if a.lpSockaddr.is_null() || len < std::mem::size_of::<SOCKADDR_IN>() {
            return None;
        }
        // SAFETY: Windows points at a socket address of the length it gives,
        // which is at least a SOCKADDR_IN's.
        let sin = unsafe { &*a.lpSockaddr.cast::<SOCKADDR_IN>() };
        if sin.sin_family != AF_INET {
            return None;
        }
        // SAFETY: any bits are a u32. It is in network order: its bytes in
        // memory are the address's, first to last.
        let raw = unsafe { sin.sin_addr.S_un.S_addr };
        Some(Ipv4Addr::from(raw.to_ne_bytes()))
    }

    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    // u64s, so the list Windows writes is aligned for its structs; when the
    // first guess is too small, Windows says how big and it is asked again.
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    let mut listed = false;
    for _ in 0..3 {
        buf = vec![0; (size as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `size` bytes, as Windows is told.
        let status = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET.0),
                flags,
                None,
                Some(buf.as_mut_ptr().cast()),
                &mut size,
            )
        };
        if status == NO_ERROR.0 {
            listed = true;
            break;
        }
        if status != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    if !listed {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = buf.as_ptr().cast();
    while !next.is_null() {
        // SAFETY: Windows wrote a list of adapters into `buf`, which lives
        // through the walk; every link in it is null or one of its entries.
        let adapter = unsafe { &*next };
        let mut gateway = false;
        let mut g = adapter.FirstGatewayAddress;
        while !g.is_null() {
            // SAFETY: as above.
            let entry = unsafe { &*g };
            gateway |= v4(&entry.Address).is_some_and(|ip| !ip.is_unspecified());
            g = entry.Next;
        }
        let mut u = adapter.FirstUnicastAddress;
        while !u.is_null() {
            // SAFETY: as above.
            let entry = unsafe { &*u };
            if let Some(ip) = v4(&entry.Address) {
                out.push(Address {
                    ip,
                    if_type: adapter.IfType,
                    up: adapter.OperStatus == IfOperStatusUp,
                    tunnel: adapter.TunnelType != TUNNEL_TYPE_NONE,
                    gateway,
                });
            }
            u = entry.Next;
        }
        next = adapter.Next;
    }
    out
}

/// Off Windows there is no adapter list: the routes alone say.
#[cfg(not(windows))]
fn adapters() -> Vec<Address> {
    Vec::new()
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
    slots: Mutex<Slots>,
    commands: Mutex<Commands>,
}

impl Shared {
    fn new(token: String, host: String, folder: PathBuf) -> Self {
        Self {
            token,
            host,
            folder,
            live: Mutex::new(Live::default()),
            // Two polls a second from a phone, a page load's few requests on
            // top; a tap at most every half second or so.
            any: Mutex::new(Limiter::new(12.0, 24.0)),
            taps: Mutex::new(Limiter::new(2.0, 3.0)),
            phones: Mutex::new(HashMap::new()),
            slots: Mutex::new(Slots::default()),
            commands: Mutex::new(Commands::default()),
        }
    }
}

/// The requests being answered: at most [`MAX_ACTIVE`] in all and
/// [`MAX_PER_PEER`] from one address.
#[derive(Default)]
struct Slots {
    all: usize,
    /// Only addresses with a request being answered (so never more than
    /// [`MAX_ACTIVE`] of them).
    by_peer: HashMap<IpAddr, usize>,
}

impl Slots {
    /// A place for a request from `peer`, if there is one.
    fn take(&mut self, peer: IpAddr) -> bool {
        let mine = self.by_peer.get(&peer).copied().unwrap_or(0);
        if self.all >= MAX_ACTIVE || mine >= MAX_PER_PEER {
            return false;
        }
        self.all += 1;
        self.by_peer.insert(peer, mine + 1);
        true
    }

    fn give_back(&mut self, peer: IpAddr) {
        self.all = self.all.saturating_sub(1);
        match self.by_peer.get(&peer).copied() {
            Some(n) if n > 1 => {
                self.by_peer.insert(peer, n - 1);
            }
            _ => {
                self.by_peer.remove(&peer);
            }
        }
    }
}

/// `command.txt`'s writer, behind a lock: one tap at a time (two taps at
/// once never mix their files), and none once the server has stopped (its
/// files may have been cleared then).
#[derive(Default)]
struct Commands {
    /// The last tap's number.
    seq: u64,
    stopped: bool,
}

/// Writes a tap as `command.txt`; false if it was not written.
fn write_command(shared: &Shared, command: PhoneCommand) -> bool {
    let mut commands = lock(&shared.commands);
    if commands.stopped {
        return false;
    }
    commands.seq += 1;
    write_whole(
        &shared.folder.join("command.txt"),
        command_text(commands.seq, command).as_bytes(),
    )
    .is_ok()
}

struct Server {
    /// The address it runs on.
    ip: Ipv4Addr,
    link: String,
    shared: Arc<Shared>,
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
        let shared = Arc::new(Shared::new(token, host, config.folder.clone()));
        let ip = config.ip;
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("phone-map".into())
                .spawn(move || serve(&listener, &shared, &config, &stop))?
        };
        Ok(Server {
            ip,
            link,
            shared,
            stop,
            thread,
        })
    }

    fn finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops taking requests; a request still being answered writes no tap
    /// from now on, and a tap GG Extras has not taken yet goes too (a pin
    /// from before the map was switched off is not placed later).
    fn stop(self) {
        {
            let mut commands = lock(&self.shared.commands);
            commands.stopped = true;
            clear_command(&self.shared.folder);
        }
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
/// and there is room for it ([`Slots`]); otherwise closes it before reading
/// a byte.
fn take(stream: TcpStream, peer: IpAddr, shared: &Arc<Shared>, allow: fn(IpAddr) -> bool) {
    if !allow(peer) || !lock(&shared.slots).take(peer) {
        return;
    }
    /// Gives the place back however the request ends.
    struct Slot(Arc<Shared>, IpAddr);
    impl Drop for Slot {
        fn drop(&mut self) {
            lock(&self.0.slots).give_back(self.1);
        }
    }
    let slot = Slot(Arc::clone(shared), peer);
    // A failed spawn drops the closure, and the slot with it.
    let _ = std::thread::Builder::new()
        .name("phone-map-request".into())
        .spawn(move || handle(stream, peer, &slot.0));
}

/// One request, from its first byte to the close. Each step has a deadline
/// for the whole of it, not for each read or write: a client that sends or
/// reads a byte at a time cannot keep its place for longer.
fn handle(mut stream: TcpStream, peer: IpAddr, shared: &Shared) {
    // A taken connection inherits the listener's non-blocking mode on Windows.
    if stream.set_nonblocking(false).is_err() {
        return;
    }
    let response = match read_request(&mut stream, Instant::now() + REQUEST_TIME) {
        Ok((head, body)) => answer(&head, &body, peer, shared, Instant::now()),
        Err(Some(status)) => Response::text(status),
        Err(None) => return,
    };
    if !write_by(
        &mut stream,
        &response.to_bytes(),
        Instant::now() + ANSWER_TIME,
    ) {
        return;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    // What the phone still sends is read and dropped, briefly, so closing
    // does not reset the connection under the answer ([`LINGER_TIME`]). A
    // phone closes once it has the answer, which ends this at once.
    let deadline = Instant::now() + LINGER_TIME;
    let mut chunk = [0u8; 1024];
    let mut left = LINGER_BYTES;
    while left > 0 {
        match read_by(&mut stream, &mut chunk, deadline) {
            Ok(n) if n > 0 => left = left.saturating_sub(n),
            _ => break,
        }
    }
}

/// One read, waiting no later than `deadline`.
fn read_by(stream: &mut TcpStream, buf: &mut [u8], deadline: Instant) -> std::io::Result<usize> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(left))?;
    stream.read(buf)
}

/// All of `bytes`, sent by `deadline`; false if they were not.
fn write_by(stream: &mut TcpStream, mut bytes: &[u8], deadline: Instant) -> bool {
    while !bytes.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_write_timeout(Some(left)).is_err() {
            return false;
        }
        match stream.write(bytes) {
            Ok(0) => return false,
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
    true
}

/// The request's head and body, within the size limits and by `deadline`
/// (for all of it): `Err(Some(status))` to answer, `Err(None)` to just close.
fn read_request(
    stream: &mut TcpStream,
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
        match read_by(stream, &mut chunk, deadline) {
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
        match read_by(stream, &mut chunk, deadline) {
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
            if write_command(shared, command) {
                Response::json("{\"ok\":true}".into())
            } else {
                Response::text(503)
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

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().expect("ip")
    }

    /// An address on an adapter that is up and not a tunnel.
    fn on(addr: &str, if_type: u32, gateway: bool) -> Address {
        Address {
            ip: ip(addr),
            if_type,
            up: true,
            tunnel: false,
            gateway,
        }
    }

    const WIFI: u32 = IF_TYPE_IEEE80211;
    const ETHERNET: u32 = IF_TYPE_ETHERNET_CSMACD;
    /// Wintun's and WireGuard's adapters (IF_TYPE_PROP_VIRTUAL).
    const VIRTUAL: u32 = 53;
    const PPP: u32 = 23;
    const TUNNEL: u32 = 131;

    #[test]
    fn the_wifi_or_cable_address_is_picked_over_a_vpns() {
        // A VPN up: its private address is the default route's, and the
        // Wi-Fi's is still the one served on.
        let wifi = on("192.168.1.9", WIFI, true);
        for vpn in [
            on("10.8.0.2", VIRTUAL, false),
            on("10.8.0.2", ETHERNET, false), // a TAP adapter: Ethernet, no router
            on("10.8.0.2", PPP, true),
            on("10.8.0.2", TUNNEL, true),
            Address {
                tunnel: true,
                ..on("10.8.0.2", ETHERNET, true)
            },
        ] {
            assert_eq!(
                pick_lan(Some(ip("10.8.0.2")), &[vpn, wifi], &[vpn.ip, wifi.ip], None),
                Some(wifi.ip),
                "{vpn:?}"
            );
        }
        // A virtual switch's adapter has no router behind it either.
        let switch = on("172.17.0.1", ETHERNET, false);
        assert_eq!(
            pick_lan(Some(ip("172.17.0.1")), &[switch, wifi], &[], None),
            Some(wifi.ip)
        );
        // An adapter that is down does not count.
        let down = Address {
            up: false,
            ..on("192.168.1.9", WIFI, true)
        };
        let cable = on("10.0.0.5", ETHERNET, true);
        assert_eq!(pick_lan(None, &[down, cable], &[], None), Some(cable.ip));
    }

    #[test]
    fn among_home_adapters_192_168_comes_first_then_10_then_172() {
        let a = on("172.20.0.4", ETHERNET, true);
        let b = on("10.1.1.1", WIFI, true);
        let c = on("192.168.0.7", ETHERNET, true);
        assert_eq!(pick_lan(None, &[a, b, c], &[], None), Some(c.ip));
        assert_eq!(pick_lan(None, &[a, b], &[], None), Some(b.ip));
        assert_eq!(pick_lan(None, &[a], &[], None), Some(a.ip));
        // Of two alike, the default route's, else the first listed.
        let d = on("192.168.1.20", WIFI, true);
        assert_eq!(pick_lan(Some(d.ip), &[c, d], &[], None), Some(d.ip));
        assert_eq!(pick_lan(None, &[c, d], &[], None), Some(c.ip));
    }

    #[test]
    fn the_address_served_on_is_kept_while_it_is_still_good() {
        let wifi = on("10.0.0.5", WIFI, true);
        let cable = on("192.168.1.9", ETHERNET, true);
        // A cable plugged in beside the Wi-Fi: the link keeps working.
        assert_eq!(
            pick_lan(Some(cable.ip), &[wifi, cable], &[], Some(wifi.ip)),
            Some(wifi.ip)
        );
        // The Wi-Fi gone (or down), or a new address from the router: the
        // server moves.
        let gone = Address { up: false, ..wifi };
        assert_eq!(
            pick_lan(Some(cable.ip), &[gone, cable], &[], Some(wifi.ip)),
            Some(cable.ip)
        );
        let renewed = on("10.0.0.6", WIFI, true);
        assert_eq!(
            pick_lan(None, &[renewed], &[], Some(wifi.ip)),
            Some(renewed.ip)
        );
        // An address that only the fallback picked is not held on to once a
        // home adapter is there.
        assert_eq!(
            pick_lan(None, &[cable], &[], Some(ip("172.17.0.2"))),
            Some(cable.ip)
        );
    }

    #[test]
    fn with_no_home_adapter_the_routes_say() {
        // No adapter list (off Windows), or none with a router: the default
        // route's address when it is private, as before.
        assert_eq!(
            pick_lan(Some(ip("192.168.178.24")), &[], &[ip("10.0.0.5")], None),
            Some(ip("192.168.178.24"))
        );
        assert_eq!(
            pick_lan(Some(ip("172.17.0.2")), &[], &[ip("192.168.1.9")], None),
            Some(ip("172.17.0.2"))
        );
        // Else the best ranked private one of the others: a virtual switch's
        // 172 address does not win over Wi-Fi's 192.168 one.
        assert_eq!(
            pick_lan(
                Some(ip("100.80.1.2")),
                &[on("100.80.1.2", VIRTUAL, false)],
                &[ip("172.20.0.1"), ip("192.168.1.9"), ip("10.1.1.1")],
                None
            ),
            Some(ip("192.168.1.9"))
        );
        // The internet, carrier-grade NAT, loopback and link-local are never
        // bound, even on an adapter that looks like home.
        let public = [
            on("81.2.69.160", ETHERNET, true),
            on("100.64.0.1", WIFI, true),
            on("127.0.0.1", ETHERNET, true),
            on("169.254.3.4", ETHERNET, true),
        ];
        assert_eq!(
            pick_lan(
                Some(ip("81.2.69.160")),
                &public,
                &[ip("100.64.0.1"), ip("127.0.0.1"), ip("169.254.3.4")],
                Some(ip("81.2.69.160"))
            ),
            None
        );
        assert_eq!(pick_lan(None, &[], &[], None), None);
    }

    /// Windows' own list: there, and its loopback is no home adapter.
    #[cfg(windows)]
    #[test]
    fn windows_lists_the_adapters() {
        let found = adapters();
        assert!(!found.is_empty());
        assert!(
            found
                .iter()
                .filter(|a| a.ip.is_loopback())
                .all(|a| !a.home()),
            "{found:?}"
        );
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

        fn shared(&self) -> &Arc<Shared> {
            &self.server.as_ref().expect("running").shared
        }

        /// A connection the server takes as one from `peer`, another device
        /// on the home network: a loopback pair whose server end goes through
        /// the server's own [`take`] (a test cannot pick the address its
        /// connections come from).
        fn connect_as(&self, peer: IpAddr) -> TcpStream {
            let pair = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
            let client = TcpStream::connect(pair.local_addr().expect("addr")).expect("connects");
            let (server_end, _) = pair.accept().expect("accepts");
            take(server_end, peer, self.shared(), |_| true);
            client
        }

        /// Sends `request` and returns what came back (empty: closed unanswered).
        fn ask(&self, request: &str) -> String {
            ask_on(TcpStream::connect(self.host()).expect("connects"), request)
        }

        fn get_request(&self, path: &str) -> String {
            format!("GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", self.host())
        }

        fn get(&self, path: &str) -> String {
            self.ask(&self.get_request(path))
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

    /// Sends `request` on `s` and returns what came back (empty: closed
    /// unanswered).
    fn ask_on(mut s: TcpStream, request: &str) -> String {
        s.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let _ = s.write_all(request.as_bytes());
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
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
        assert_eq!(
            t.server.as_ref().map(|s| s.ip),
            Some(Ipv4Addr::LOCALHOST),
            "and it knows which, to be looked at again"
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
        let shared = Shared::new(
            "0123456789abcdef0123456789abcdef".into(),
            "192.168.1.20:5000".into(),
            std::env::temp_dir().join(format!("larpcity-phonemap-flood-{}", std::process::id())),
        );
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
    fn stopping_clears_the_flag_and_a_tap_not_taken() {
        let mut t = Test::start("stop", |ip| ip.is_loopback());
        assert!(t.dir.join("on").is_file());
        let shared = Arc::clone(t.shared());
        assert!(write_command(&shared, PhoneCommand::Clear));
        assert!(t.dir.join("command.txt").is_file());
        t.server.take().expect("running").stop();
        assert!(!t.dir.join("on").exists());
        assert!(
            !t.dir.join("command.txt").exists(),
            "switched off: the pin is not placed later"
        );
        // A request still being answered when the server stopped (or the
        // game's files were cleared) writes nothing.
        assert!(!write_command(&shared, PhoneCommand::Waypoint(1.0, 2.0)));
        assert!(!t.dir.join("command.txt").exists());
    }

    #[test]
    fn one_address_gets_three_places_of_eight() {
        let peer = |n: u8| IpAddr::V4(Ipv4Addr::new(192, 168, 1, n));
        let mut s = Slots::default();
        assert!((0..3).all(|_| s.take(peer(30))));
        assert!(!s.take(peer(30)), "a fourth from one address waits");
        assert!((0..3).all(|_| s.take(peer(31))));
        assert!(s.take(peer(32)) && s.take(peer(32)));
        assert!(!s.take(peer(33)), "all eight taken");
        s.give_back(peer(30));
        assert!(s.take(peer(33)));
        assert!(!s.take(peer(30)));
        for n in [30, 30, 31, 31, 31, 32, 32, 33] {
            s.give_back(peer(n));
        }
        assert_eq!(s.all, 0);
        assert!(s.by_peer.is_empty(), "no address is kept once done");
    }

    /// Sends a byte on each of `clients` every 100 ms (a request that never
    /// ends) until each is let go by the server (a write fails) or `give_up`
    /// has passed; when each was let go, from `since`.
    fn trickle(
        clients: Vec<TcpStream>,
        since: Instant,
        give_up: Duration,
    ) -> Vec<Option<Duration>> {
        let mut clients: Vec<Option<TcpStream>> = clients.into_iter().map(Some).collect();
        let mut let_go = vec![None; clients.len()];
        while since.elapsed() < give_up && let_go.iter().any(Option::is_none) {
            for (client, at) in clients.iter_mut().zip(let_go.iter_mut()) {
                if client.as_mut().is_some_and(|c| c.write_all(b"a").is_err()) {
                    *at = Some(since.elapsed());
                    *client = None;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let_go
    }

    #[test]
    fn slow_clients_cannot_hold_the_server() {
        let t = Test::start("slow", |ip| ip.is_loopback());
        let path = t.path();
        let since = Instant::now();
        let start_slow = |mut s: TcpStream| {
            s.set_write_timeout(Some(Duration::from_secs(2)))
                .expect("timeout");
            let _ = s.write_all(b"GET /m/");
            s
        };
        // One device opens eight connections and sends a byte at a time:
        // three are taken, the other five closed at once.
        let mut slow: Vec<TcpStream> = (0..8)
            .map(|_| start_slow(TcpStream::connect(t.host()).expect("connects")))
            .collect();
        std::thread::sleep(Duration::from_millis(300));
        // A second device does the same: three of its four are taken.
        let other = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 40));
        slow.extend((0..4).map(|_| start_slow(t.connect_as(other))));
        let trickling = std::thread::spawn(move || trickle(slow, since, Duration::from_secs(12)));

        // Six places are held, and a phone still gets its page at once.
        let phone = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42));
        let page = ask_on(t.connect_as(phone), &t.get_request(&path));
        assert_eq!(status_of(&page), "200", "{page}");
        let answered = since.elapsed();
        assert!(
            answered < REQUEST_TIME,
            "answered while the slow ones were held ({answered:?})"
        );
        assert_eq!(
            t.get(&path),
            "",
            "the first device's three places are all held"
        );

        // Each request has three seconds in all, however it trickles in.
        let let_go = trickling.join().expect("trickles");
        let at =
            |i: usize| let_go[i].unwrap_or_else(|| panic!("client {i} still held: {let_go:?}"));
        let soon = Duration::from_secs(2);
        let late = REQUEST_TIME + Duration::from_secs(3);
        let (held, closed): (Vec<Duration>, Vec<Duration>) =
            (0..8).map(&at).partition(|d| *d >= soon);
        assert_eq!((held.len(), closed.len()), (3, 5), "{let_go:?}");
        assert!(held.iter().all(|d| *d < late), "{let_go:?}");
        assert!((8..11).all(|i| at(i) >= soon && at(i) < late), "{let_go:?}");
        assert!(at(11) < soon, "the second device's fourth: {let_go:?}");

        // Their places are free again.
        assert_eq!(status_of(&t.get(&path)), "200");
    }

    #[test]
    fn a_client_that_keeps_sending_is_let_go_after_the_answer() {
        let t = Test::start("linger", |ip| ip.is_loopback());
        let mut s = TcpStream::connect(t.host()).expect("connects");
        s.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        s.set_write_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        s.write_all(t.get_request(&t.path()).as_bytes())
            .expect("sends");
        // The whole answer, then the server's end of it.
        let mut answer = Vec::new();
        s.read_to_end(&mut answer).expect("answered");
        let answer = String::from_utf8_lossy(&answer);
        assert_eq!(status_of(&answer), "200");
        // Then a byte every 50 ms: read and dropped for a moment, not for
        // as long as it comes.
        let answered = Instant::now();
        while answered.elapsed() < Duration::from_secs(10) && s.write_all(b"x").is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
        let held = answered.elapsed();
        assert!(held < LINGER_TIME + Duration::from_secs(2), "{held:?}");
    }

    #[test]
    fn taps_at_once_are_written_one_at_a_time() {
        let dir =
            std::env::temp_dir().join(format!("larpcity-phonemap-taps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        let shared = Arc::new(Shared::new(
            "0123456789abcdef0123456789abcdef".into(),
            "192.168.1.20:5000".into(),
            dir.clone(),
        ));
        let done = Arc::new(AtomicBool::new(false));
        // GG Extras' side: takes command.txt (a rename to a name of its own),
        // then reads it; every one it takes is whole.
        let taker = {
            let (dir, done) = (dir.clone(), Arc::clone(&done));
            std::thread::spawn(move || {
                let mut taken = 0;
                loop {
                    // One more look once the writers are done: the last tap.
                    let last = done.load(Ordering::Relaxed);
                    let mine = dir.join("command.taken");
                    if std::fs::rename(dir.join("command.txt"), &mine).is_ok() {
                        let text = std::fs::read_to_string(&mine).expect("reads");
                        let lines: Vec<&str> = text.lines().collect();
                        assert!(
                            lines.len() == 4
                                && lines[0] == "larp-phone-map-command 1"
                                && lines[1].starts_with("seq ")
                                && lines[2].starts_with("waypoint ")
                                && lines[3] == "end"
                                && text.ends_with('\n'),
                            "{text:?}"
                        );
                        taken += 1;
                    }
                    if last {
                        break taken;
                    }
                    std::thread::yield_now();
                }
            })
        };
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    (0..20)
                        .all(|k| write_command(&shared, PhoneCommand::Waypoint(i as f32, k as f32)))
                })
            })
            .collect();
        for w in writers {
            assert!(
                w.join().expect("writes"),
                "every tap is written and answered"
            );
        }
        done.store(true, Ordering::Relaxed);
        let taken = taker.join().expect("whole files only");
        assert!(taken > 0);
        assert_eq!(lock(&shared.commands).seq, 160);
        assert!(
            !dir.join("command.tmp").exists(),
            "no half-written file is left"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
