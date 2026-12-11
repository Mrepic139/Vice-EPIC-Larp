//! "Playing on ViceLarp" in Discord while the game runs: the card and the
//! frame rate, and the time played, through the Discord app's own local
//! pipe (`\\.\pipe\discord-ipc-0` to `-9`). Nothing goes over the network
//! from here, and no library is used.
//!
//! The pipe carries frames: an opcode (u32, little-endian), the length of
//! what follows (u32, little-endian) and that much JSON. The launcher says
//! hello with its Discord application's ID (`HANDSHAKE`), waits for
//! Discord's `READY`, then sets the activity (`SET_ACTIVITY`) and clears it
//! when the game ends.
//!
//! [`Client`] is the whole conversation, driven by [`Client::tick`] with
//! what should show now. It is quiet when Discord is not running (it looks
//! again every [`RETRY`]), when the pipe closes under it, and when Discord
//! turns the ID down (that ID is not tried again until it changes or the
//! next game); it changes the status at most once every [`EVERY`].
//! The pipe is behind [`Connect`] and [`Pipe`], so the tests drive it
//! without Discord.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::live::Live;

/// How long after Discord was not found (or the pipe closed) it is looked
/// for again.
pub const RETRY: Duration = Duration::from_secs(30);
/// At most one change of the status this often.
pub const EVERY: Duration = Duration::from_secs(15);
/// Discord's pipes are numbered from 0; one per Discord app running.
pub const PIPES: u32 = 10;
/// The status's first line.
pub const DETAILS: &str = "Playing on ViceLarp";
/// The picture asked for: an art asset of this name in the player's Discord
/// application, if they uploaded one (without it Discord shows none).
pub const LOGO: &str = "logo";

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

/// Larger than anything Discord sends: a stream with such a frame is not
/// Discord's.
const LARGEST: usize = 64 * 1024;

/// A frame: `op`, the length, `json`.
pub fn encode(op: u32, json: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

/// Bytes as they arrive, cut into frames.
#[derive(Debug, Default)]
pub struct Frames {
    buf: Vec<u8>,
}

impl Frames {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole frame (none until all of it is here); an error when
    /// the stream cannot be Discord's.
    pub fn next(&mut self) -> Result<Option<(u32, String)>, String> {
        if self.buf.len() < 8 {
            return Ok(None);
        }
        let word = |at: usize| {
            u32::from_le_bytes([
                self.buf[at],
                self.buf[at + 1],
                self.buf[at + 2],
                self.buf[at + 3],
            ])
        };
        let (op, len) = (word(0), word(4) as usize);
        if len > LARGEST {
            return Err(format!("a frame of {len} bytes"));
        }
        if self.buf.len() < 8 + len {
            return Ok(None);
        }
        let body = String::from_utf8_lossy(&self.buf[8..8 + len]).into_owned();
        self.buf.drain(..8 + len);
        Ok(Some((op, body)))
    }
}

/// `text` as a JSON string, quotes and all.
pub fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The string under `key` in a JSON object Discord sent, wherever it is
/// (Discord's keys are not repeated at different depths in what is read
/// here: `evt`, `message`); none when it is not a string.
pub fn field(json: &str, key: &str) -> Option<String> {
    let name = format!("\"{key}\"");
    let mut from = 0;
    while let Some(at) = json[from..].find(&name) {
        let rest = json[from + at + name.len()..].trim_start();
        from += at + name.len();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start().strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'u' => {
                        let hex: String = chars.by_ref().take(4).collect();
                        out.push(
                            u32::from_str_radix(&hex, 16)
                                .ok()
                                .and_then(char::from_u32)
                                .unwrap_or('\u{fffd}'),
                        );
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        return None;
    }
    None
}

/// Whether `id` can be a Discord application's ID: 17 to 20 digits.
pub fn valid_id(id: &str) -> bool {
    let id = id.trim();
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The hello: `{"v":1,"client_id":"<id>"}`.
pub fn handshake(id: &str) -> String {
    let mut out = String::from("{\"v\":1,\"client_id\":");
    quote(&mut out, id.trim());
    out.push('}');
    out
}

/// What the status says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub details: String,
    pub state: Option<String>,
    /// When the game started, in milliseconds since 1970 (Discord counts the
    /// time played from it).
    pub start_ms: Option<u64>,
}

/// The status for a game started at `start_ms` with `live` its frame rate
/// now: `Playing on ViceLarp`, `RX 9070 · 118 fps` (with frame
/// generation: `RX 9070 · 118 fps, 236 with frame gen`). What is not known
/// is left out, never guessed; a title that shows nothing (paused) has no
/// rate.
pub fn activity(live: Option<&Live>, start_ms: Option<u64>) -> Activity {
    let mut parts = Vec::new();
    if let Some(gpu) = live.and_then(|l| l.gpu.as_deref()) {
        parts.push(gpu.to_owned());
    }
    if let Some(game) = live.and_then(Live::game_fps_whole) {
        let shown = live
            .filter(|l| l.frame_generation.is_some())
            .and_then(Live::fps_whole);
        parts.push(match shown {
            Some(shown) if shown != game => format!("{game} fps, {shown} with frame gen"),
            _ => format!("{game} fps"),
        });
    }
    Activity {
        details: DETAILS.to_owned(),
        state: (!parts.is_empty()).then(|| parts.join(" · ")),
        start_ms,
    }
}

/// `SET_ACTIVITY` for process `pid`: `activity`, or none to clear it.
pub fn set_activity(pid: u32, activity: Option<&Activity>, nonce: u64) -> String {
    let mut out = format!("{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{pid},\"activity\":");
    match activity {
        None => out.push_str("null"),
        Some(a) => {
            out.push_str("{\"details\":");
            quote(&mut out, &a.details);
            if let Some(state) = &a.state {
                out.push_str(",\"state\":");
                quote(&mut out, state);
            }
            if let Some(start) = a.start_ms {
                let _ = write!(out, ",\"timestamps\":{{\"start\":{start}}}");
            }
            out.push_str(",\"assets\":{\"large_image\":");
            quote(&mut out, LOGO);
            out.push_str(",\"large_text\":\"ViceLarp\"}}");
        }
    }
    let _ = write!(out, "}},\"nonce\":\"{nonce}\"}}");
    out
}

/// The pipe to Discord.
pub trait Pipe: Send {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    /// Whatever has arrived, without waiting; an error once the pipe is
    /// closed. What was read before the error is in `into` all the same
    /// (Discord says why it closes, then closes).
    fn take(&mut self, into: &mut Vec<u8>) -> std::io::Result<()>;
}

/// Opens the pipe to a running Discord; none when there is none.
pub trait Connect: Send {
    fn connect(&mut self) -> Option<Box<dyn Pipe>>;
}

/// How the status stands, for the Tools page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing to show: off, no ID, or the game is not running.
    #[default]
    Idle,
    /// Discord is not running (or not found); looked for again every
    /// [`RETRY`].
    NotFound,
    /// Connected; waiting for Discord's answer.
    Connecting,
    /// The status shows.
    Showing,
    /// Discord turned it down, in its words (a wrong Application ID).
    Refused(String),
}

struct Link {
    pipe: Box<dyn Pipe>,
    frames: Frames,
    ready: bool,
    shown: Option<Activity>,
}

/// The conversation with Discord.
pub struct Client {
    connect: Box<dyn Connect>,
    pid: u32,
    link: Option<Link>,
    /// The ID the pipe was opened (or last tried) with.
    tried: String,
    last_try: Option<Instant>,
    last_sent: Option<Instant>,
    nonce: u64,
    status: Status,
}

impl Client {
    /// A client for process `pid` (the launcher: Discord ties the status to
    /// a process and drops it when that one ends).
    pub fn new(connect: Box<dyn Connect>, pid: u32) -> Client {
        Client {
            connect,
            pid,
            link: None,
            tried: String::new(),
            last_try: None,
            last_sent: None,
            nonce: 0,
            status: Status::Idle,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// One step: `want` should show now under application `id` (none:
    /// nothing should). Connects, answers Discord, and sends a change when
    /// one is due; clears the status and lets go of the pipe when nothing
    /// should show.
    pub fn tick(&mut self, id: &str, want: Option<&Activity>, now: Instant) {
        let id = id.trim();
        let Some(want) = want.filter(|_| valid_id(id)) else {
            self.close(true);
            self.status = Status::Idle;
            // The next game connects at once.
            self.last_try = None;
            return;
        };
        if self.tried != id {
            // Another ID: what shows under the old one goes, the new one is
            // tried at once.
            self.close(true);
            self.last_try = None;
            self.status = Status::Idle;
            id.clone_into(&mut self.tried);
        }
        if self.link.is_none() {
            // Discord turned this ID down: asking again every half minute
            // gets the same answer, so it waits for another ID or game.
            if matches!(self.status, Status::Refused(_))
                || self.last_try.is_some_and(|t| now.duration_since(t) < RETRY)
            {
                return;
            }
            self.last_try = Some(now);
            let Some(mut pipe) = self.connect.connect() else {
                self.status = Status::NotFound;
                return;
            };
            if pipe.send(&encode(OP_HANDSHAKE, &handshake(id))).is_err() {
                self.status = Status::NotFound;
                return;
            }
            self.link = Some(Link {
                pipe,
                frames: Frames::default(),
                ready: false,
                shown: None,
            });
            // Nothing shows on this pipe yet: the first status goes as soon
            // as Discord is ready, not 15 s after the last pipe's.
            self.last_sent = None;
            self.status = Status::Connecting;
        }
        if let Err(status) = self.read() {
            self.close(false);
            self.last_try = Some(now);
            self.status = status;
            return;
        }
        let due = self
            .last_sent
            .is_none_or(|t| now.duration_since(t) >= EVERY);
        let Some(link) = self.link.as_mut() else {
            return;
        };
        if !link.ready || link.shown.as_ref() == Some(want) || !due {
            return;
        }
        self.nonce += 1;
        let frame = encode(OP_FRAME, &set_activity(self.pid, Some(want), self.nonce));
        if link.pipe.send(&frame).is_ok() {
            link.shown = Some(want.clone());
            self.last_sent = Some(now);
            self.status = Status::Showing;
        } else {
            self.close(false);
            self.last_try = Some(now);
            self.status = Status::NotFound;
        }
    }

    /// Reads what Discord sent and answers it; the status to stop with when
    /// the pipe is done.
    fn read(&mut self) -> Result<(), Status> {
        let Some(link) = self.link.as_mut() else {
            return Ok(());
        };
        let mut bytes = Vec::new();
        // What came before a close is read first: it says why.
        let closed = link.pipe.take(&mut bytes).is_err();
        link.frames.push(&bytes);
        loop {
            let (op, body) = match link.frames.next() {
                Ok(Some(frame)) => frame,
                Ok(None) if closed => return Err(Status::NotFound),
                Ok(None) => return Ok(()),
                Err(_) => return Err(Status::NotFound),
            };
            match op {
                OP_FRAME => match field(&body, "evt").as_deref() {
                    Some("READY") => link.ready = true,
                    Some("ERROR") => {
                        return Err(Status::Refused(
                            field(&body, "message")
                                .unwrap_or_else(|| "an error with no message".into()),
                        ));
                    }
                    _ => {}
                },
                OP_CLOSE => {
                    return Err(Status::Refused(
                        field(&body, "message").unwrap_or_else(|| "closed the connection".into()),
                    ));
                }
                OP_PING => {
                    if link.pipe.send(&encode(OP_PONG, &body)).is_err() {
                        return Err(Status::NotFound);
                    }
                }
                _ => {}
            }
        }
    }

    /// Lets go of the pipe, clearing the status first when `clear` and one
    /// shows (closing alone clears it too, once Discord sees the pipe go).
    fn close(&mut self, clear: bool) {
        let Some(mut link) = self.link.take() else {
            return;
        };
        if clear && link.ready && link.shown.is_some() {
            self.nonce += 1;
            let _ = link
                .pipe
                .send(&encode(OP_FRAME, &set_activity(self.pid, None, self.nonce)));
        }
    }
}

/// Discord's pipes on Windows.
#[cfg(windows)]
pub struct Pipes;

#[cfg(windows)]
impl Connect for Pipes {
    fn connect(&mut self) -> Option<Box<dyn Pipe>> {
        (0..PIPES).find_map(|n| {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!(r"\\.\pipe\discord-ipc-{n}"))
                .ok()
                .map(|file| Box::new(WinPipe(file)) as Box<dyn Pipe>)
        })
    }
}

#[cfg(windows)]
struct WinPipe(std::fs::File);

#[cfg(windows)]
impl Pipe for WinPipe {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        self.0.write_all(bytes)
    }

    fn take(&mut self, into: &mut Vec<u8>) -> std::io::Result<()> {
        use std::io::Read;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Pipes::PeekNamedPipe;
        loop {
            let mut waiting = 0u32;
            // SAFETY: the handle is this open pipe's; only the count of
            // bytes waiting is written, to a local.
            unsafe {
                PeekNamedPipe(
                    HANDLE(self.0.as_raw_handle()),
                    None,
                    0,
                    None,
                    Some(&mut waiting),
                    None,
                )
            }
            .map_err(std::io::Error::other)?;
            if waiting == 0 {
                return Ok(());
            }
            let mut buf = vec![0; (waiting as usize).min(LARGEST)];
            let n = self.0.read(&mut buf)?;
            if n == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            into.extend_from_slice(&buf[..n]);
        }
    }
}

/// Elsewhere (the preview): no Discord.
#[cfg(not(windows))]
pub struct Nowhere;

#[cfg(not(windows))]
impl Connect for Nowhere {
    fn connect(&mut self) -> Option<Box<dyn Pipe>> {
        None
    }
}

/// The pipes Discord listens on here.
pub fn pipes() -> Box<dyn Connect> {
    #[cfg(windows)]
    {
        Box::new(Pipes)
    }
    #[cfg(not(windows))]
    {
        Box::new(Nowhere)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const ID: &str = "123456789012345678";

    #[test]
    fn a_frame_is_its_opcode_its_length_and_its_json() {
        let f = encode(OP_HANDSHAKE, &handshake(ID));
        assert_eq!(&f[..4], &[0, 0, 0, 0]);
        let body = "{\"v\":1,\"client_id\":\"123456789012345678\"}";
        assert_eq!(&f[4..8], &(body.len() as u32).to_le_bytes());
        assert_eq!(&f[8..], body.as_bytes());
        assert_eq!(&encode(OP_PONG, "{}")[..8], &[4, 0, 0, 0, 2, 0, 0, 0]);
    }

    #[test]
    fn frames_are_cut_from_bytes_as_they_arrive() {
        let mut stream = encode(OP_FRAME, "{\"evt\":\"READY\"}");
        stream.extend(encode(OP_PING, "{\"x\":1}"));
        let mut frames = Frames::default();
        // A byte at a time: nothing until a frame is whole.
        let mut got = Vec::new();
        for b in &stream {
            frames.push(&[*b]);
            while let Some(f) = frames.next().unwrap() {
                got.push(f);
            }
        }
        assert_eq!(
            got,
            [
                (OP_FRAME, "{\"evt\":\"READY\"}".to_owned()),
                (OP_PING, "{\"x\":1}".to_owned())
            ]
        );
        // A length no Discord frame has.
        let mut bad = Frames::default();
        bad.push(&[1, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f]);
        assert!(bad.next().is_err());
    }

    #[test]
    fn strings_are_escaped_for_json() {
        let mut out = String::new();
        quote(&mut out, "a \"b\" \\ c\nd\te\r\u{1}\u{2028} é");
        assert_eq!(out, "\"a \\\"b\\\" \\\\ c\\nd\\te\\r\\u0001\\u2028 é\"");
        // And read back the same.
        assert_eq!(
            field(&format!("{{\"message\":{out}}}"), "message").as_deref(),
            Some("a \"b\" \\ c\nd\te\r\u{1}\u{2028} é")
        );
        assert_eq!(
            field("{\"evt\" : \"READY\",\"data\":{}}", "evt").as_deref(),
            Some("READY")
        );
        assert_eq!(field("{\"code\":4000}", "code"), None);
        assert_eq!(field("{\"evt\":null}", "evt"), None);
    }

    #[test]
    fn the_activity_is_valid_json_with_what_is_known() {
        let a = Activity {
            details: DETAILS.into(),
            state: Some("RX 9070 · 118 fps".into()),
            start_ms: Some(1_797_020_103_000),
        };
        assert_eq!(
            set_activity(42, Some(&a), 7),
            "{\"cmd\":\"SET_ACTIVITY\",\"args\":{\"pid\":42,\"activity\":{\"details\":\"Playing on ViceLarp\",\
             \"state\":\"RX 9070 · 118 fps\",\"timestamps\":{\"start\":1797020103000},\
             \"assets\":{\"large_image\":\"logo\",\"large_text\":\"ViceLarp\"}}},\"nonce\":\"7\"}"
        );
        assert_eq!(
            set_activity(42, None, 8),
            "{\"cmd\":\"SET_ACTIVITY\",\"args\":{\"pid\":42,\"activity\":null},\"nonce\":\"8\"}"
        );
    }

    #[test]
    fn the_status_line_comes_from_live_txt() {
        let live = Live::parse("pid=1\ngame_fps=118.0\nfps=118.0\ngpu=RX 9070\n");
        let a = activity(Some(&live), Some(5));
        assert_eq!(
            (a.details.as_str(), a.state.as_deref(), a.start_ms),
            (DETAILS, Some("RX 9070 · 118 fps"), Some(5))
        );
        // Frame generation: the game's own rate first, what reaches the
        // screen after, named.
        let fg = Live::parse("game_fps=118.0\nfps=236.0\nframe_generation=2x\ngpu=RX 9070\n");
        assert_eq!(
            activity(Some(&fg), None).state.as_deref(),
            Some("RX 9070 · 118 fps, 236 with frame gen")
        );
        // Not known yet, or paused: no rate, never a 0.
        let paused = Live::parse("game_fps=0.0\nfps=0.0\ngpu=RX 9070\n");
        assert_eq!(
            activity(Some(&paused), None).state.as_deref(),
            Some("RX 9070")
        );
        assert_eq!(activity(None, None).state, None);
        assert_eq!(
            activity(Some(&Live::parse("game_fps=59.6\n")), None)
                .state
                .as_deref(),
            Some("60 fps")
        );
    }

    #[test]
    fn application_ids_are_digits_of_a_discord_length() {
        assert!(valid_id(ID));
        assert!(valid_id(" 1234567890123456789 "));
        for bad in [
            "",
            "1234",
            "12345678901234567a",
            "123456789012345678901",
            "-12345678901234567",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    /// A Discord in memory: what the launcher wrote, what it is to read.
    #[derive(Default)]
    struct Fake {
        written: Vec<(u32, String)>,
        to_read: Vec<u8>,
        closed: bool,
        connects: u32,
        running: bool,
    }

    struct FakeConnect(Arc<Mutex<Fake>>);
    struct FakePipe(Arc<Mutex<Fake>>);

    impl Connect for FakeConnect {
        fn connect(&mut self) -> Option<Box<dyn Pipe>> {
            let mut f = self.0.lock().unwrap();
            f.connects += 1;
            if !f.running {
                return None;
            }
            f.closed = false;
            Some(Box::new(FakePipe(Arc::clone(&self.0))))
        }
    }

    impl Pipe for FakePipe {
        fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            let mut f = self.0.lock().unwrap();
            if f.closed {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            let mut frames = Frames::default();
            frames.push(bytes);
            while let Some(frame) = frames.next().unwrap() {
                f.written.push(frame);
            }
            Ok(())
        }

        fn take(&mut self, into: &mut Vec<u8>) -> std::io::Result<()> {
            let mut f = self.0.lock().unwrap();
            into.append(&mut f.to_read);
            if f.closed {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            Ok(())
        }
    }

    fn client(running: bool) -> (Client, Arc<Mutex<Fake>>) {
        let fake = Arc::new(Mutex::new(Fake {
            running,
            ..Fake::default()
        }));
        (
            Client::new(Box::new(FakeConnect(Arc::clone(&fake))), 42),
            fake,
        )
    }

    fn ready(fake: &Arc<Mutex<Fake>>) {
        fake.lock().unwrap().to_read = encode(
            OP_FRAME,
            "{\"cmd\":\"DISPATCH\",\"data\":{\"v\":1},\"evt\":\"READY\"}",
        );
    }

    fn sent(fake: &Arc<Mutex<Fake>>) -> Vec<String> {
        fake.lock()
            .unwrap()
            .written
            .iter()
            .map(|(op, body)| format!("{op} {body}"))
            .collect()
    }

    fn playing(state: &str) -> Activity {
        Activity {
            details: DETAILS.into(),
            state: Some(state.into()),
            start_ms: Some(1000),
        }
    }

    #[test]
    fn without_an_id_nothing_is_ever_opened() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        for (i, id) in ["", "  ", "not an id", "1234"].iter().enumerate() {
            c.tick(id, Some(&playing("x")), t + RETRY * i as u32);
        }
        assert_eq!(fake.lock().unwrap().connects, 0);
        assert_eq!(c.status(), &Status::Idle);
    }

    #[test]
    fn hello_ready_then_the_status_and_its_clearing() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        let a = playing("RX 9070 · 118 fps");
        c.tick(ID, Some(&a), t);
        assert_eq!(c.status(), &Status::Connecting);
        assert_eq!(sent(&fake), [format!("0 {}", handshake(ID))]);
        // Nothing is set before Discord is ready.
        c.tick(ID, Some(&a), t + Duration::from_secs(1));
        assert_eq!(sent(&fake).len(), 1);
        ready(&fake);
        c.tick(ID, Some(&a), t + Duration::from_secs(2));
        assert_eq!(c.status(), &Status::Showing);
        assert_eq!(
            sent(&fake)[1],
            format!("1 {}", set_activity(42, Some(&a), 1))
        );
        // The same status is not sent again.
        c.tick(ID, Some(&a), t + Duration::from_secs(60));
        assert_eq!(sent(&fake).len(), 2);
        // The game ends: cleared at once, and the pipe let go.
        c.tick(ID, None, t + Duration::from_secs(61));
        assert_eq!(sent(&fake)[2], format!("1 {}", set_activity(42, None, 2)));
        assert_eq!(c.status(), &Status::Idle);
        assert_eq!(fake.lock().unwrap().connects, 1);
    }

    #[test]
    fn changes_wait_fifteen_seconds_after_the_last() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        c.tick(ID, Some(&playing("118 fps")), t);
        ready(&fake);
        c.tick(ID, Some(&playing("118 fps")), t);
        assert_eq!(sent(&fake).len(), 2);
        c.tick(ID, Some(&playing("117 fps")), t + Duration::from_secs(5));
        c.tick(ID, Some(&playing("116 fps")), t + Duration::from_secs(14));
        assert_eq!(sent(&fake).len(), 2, "within 15 s of the last");
        c.tick(ID, Some(&playing("116 fps")), t + EVERY);
        let all = sent(&fake);
        assert_eq!(all.len(), 3);
        assert!(all[2].contains("116 fps"), "{}", all[2]);
    }

    #[test]
    fn discord_not_running_is_looked_for_every_thirty_seconds() {
        let (mut c, fake) = client(false);
        let t = Instant::now();
        let a = playing("x");
        c.tick(ID, Some(&a), t);
        assert_eq!(c.status(), &Status::NotFound);
        c.tick(ID, Some(&a), t + Duration::from_secs(29));
        assert_eq!(fake.lock().unwrap().connects, 1);
        fake.lock().unwrap().running = true;
        c.tick(ID, Some(&a), t + RETRY);
        assert_eq!(fake.lock().unwrap().connects, 2);
        assert_eq!(c.status(), &Status::Connecting);
        // Discord quits: the pipe closes, and it is looked for again later.
        fake.lock().unwrap().closed = true;
        c.tick(ID, Some(&a), t + RETRY + Duration::from_secs(1));
        assert_eq!(c.status(), &Status::NotFound);
        c.tick(ID, Some(&a), t + RETRY * 2);
        assert_eq!(fake.lock().unwrap().connects, 2);
        c.tick(ID, Some(&a), t + RETRY * 2 + Duration::from_secs(1));
        assert_eq!(fake.lock().unwrap().connects, 3);
    }

    #[test]
    fn a_refused_id_is_reported_in_discords_words_and_pings_are_answered() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        c.tick(ID, Some(&playing("x")), t);
        fake.lock().unwrap().to_read = encode(OP_PING, "{\"n\":3}");
        c.tick(ID, Some(&playing("x")), t);
        assert_eq!(sent(&fake).last().map(String::as_str), Some("4 {\"n\":3}"));
        fake.lock().unwrap().to_read = encode(
            OP_CLOSE,
            "{\"code\":4000,\"message\":\"Invalid Client ID\"}",
        );
        c.tick(ID, Some(&playing("x")), t);
        assert_eq!(c.status(), &Status::Refused("Invalid Client ID".into()));
        // The same ID is not asked again: the answer stays on the page.
        c.tick(ID, Some(&playing("x")), t + RETRY * 3);
        assert_eq!(fake.lock().unwrap().connects, 1);
        assert_eq!(c.status(), &Status::Refused("Invalid Client ID".into()));
        // A new ID is tried at once.
        c.tick(
            "223456789012345678",
            Some(&playing("x")),
            t + Duration::from_secs(1),
        );
        assert_eq!(fake.lock().unwrap().connects, 2);
    }

    #[test]
    fn why_discord_closed_is_read_before_the_close() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        c.tick(ID, Some(&playing("x")), t);
        {
            let mut f = fake.lock().unwrap();
            f.to_read = encode(
                OP_CLOSE,
                "{\"code\":4000,\"message\":\"Invalid Client ID\"}",
            );
            f.closed = true;
        }
        c.tick(ID, Some(&playing("x")), t);
        assert_eq!(c.status(), &Status::Refused("Invalid Client ID".into()));
        // The next game asks again (the ID may have been fixed in Discord).
        c.tick(ID, None, t + Duration::from_secs(1));
        fake.lock().unwrap().closed = false;
        c.tick(ID, Some(&playing("x")), t + Duration::from_secs(2));
        assert_eq!(fake.lock().unwrap().connects, 2);
        assert_eq!(c.status(), &Status::Connecting);
    }

    #[test]
    fn a_new_pipe_shows_the_status_as_soon_as_discord_is_ready() {
        let (mut c, fake) = client(true);
        let t = Instant::now();
        c.tick(ID, Some(&playing("a")), t);
        ready(&fake);
        c.tick(ID, Some(&playing("a")), t);
        assert_eq!(c.status(), &Status::Showing);
        // The game ends and the next starts 5 s later.
        c.tick(ID, None, t + Duration::from_secs(4));
        c.tick(ID, Some(&playing("b")), t + Duration::from_secs(5));
        ready(&fake);
        c.tick(ID, Some(&playing("b")), t + Duration::from_secs(5));
        assert_eq!(c.status(), &Status::Showing);
        assert!(sent(&fake).last().unwrap().contains("\"b\""), "{:?}", sent(&fake));
    }
}
