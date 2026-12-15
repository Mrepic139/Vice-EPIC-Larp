//! Sending the queued entries to the owner's private problems repo on
//! GitHub, one `PUT` of the contents API an entry:
//!
//! ```text
//! PUT https://api.github.com/repos/<repo>/contents/problems/<yyyy>/<mm>/<file>
//! Authorization: Bearer <token>
//! Accept: application/vnd.github+json
//! X-GitHub-Api-Version: 2022-11-28
//! User-Agent: ViceLarp-launcher
//! Content-Type: application/json
//!
//! {"message":"Add problem <file>","content":"<the entry, base64>"}
//! ```
//!
//! No request without a token, and none while a game runs: a round looks
//! before each request and stops when one has started (the request under
//! way is finished). A launcher sends at most [`SESSION_MAX`] requests;
//! a failed entry waits longer each time ([`BACKOFF`]) and is left for the
//! next start after [`TRIES_MAX`] tries.
//!
//! The token goes only into the `Authorization` header the transport
//! makes ([`headers`]): never into a [`Request`], a command line, a log or
//! words shown; what GitHub answers is scrubbed of it all the same.

use std::collections::HashMap;
use std::path::Path;

use super::store;
use super::token::Token;

/// The owner's problems repo.
pub const REPO: &str = "XcCVc/ViceLarp-problems";
/// GitHub's API.
pub const HOST: &str = "api.github.com";
/// The user agent sent: the program, nothing of the player's.
pub const AGENT: &str = "ViceLarp-launcher";
/// The API version asked for.
pub const API_VERSION: &str = "2022-11-28";
/// Requests a launcher makes at most, from its start to its close.
pub const SESSION_MAX: u32 = 20;
/// Tries an entry gets in a launcher's session.
pub const TRIES_MAX: u32 = 5;
/// The wait after an entry's first, second, ... failed try, in seconds.
pub const BACKOFF: [u64; 4] = [60, 5 * 60, 15 * 60, 60 * 60];
/// What GitHub answers is read to this many bytes.
pub const ANSWER_MAX: usize = 64 * 1024;

/// One request, without its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    /// The path on [`HOST`], from its first `/`.
    pub path: String,
    pub body: Vec<u8>,
}

/// GitHub's answer: its status and body (cut to [`ANSWER_MAX`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

/// What sends a request: WinHTTP on Windows, a stand-in in the tests.
pub trait Transport {
    /// Sends `req` with `token` in its `Authorization` header ([`headers`]).
    /// An error is the transport's own (no connection, a timeout), in
    /// words.
    fn send(&mut self, req: &Request, token: &Token) -> Result<Response, String>;
}

/// The request's headers as WinHTTP takes them (`Name: value` lines,
/// `\r\n` after each), the token's among them. Not to be logged.
pub fn headers(req: &Request, token: &Token) -> String {
    let mut out = format!(
        "Authorization: Bearer {}\r\nAccept: application/vnd.github+json\r\nX-GitHub-Api-Version: {API_VERSION}\r\nUser-Agent: {AGENT}\r\n",
        token.secret()
    );
    if !req.body.is_empty() {
        out.push_str("Content-Type: application/json\r\n");
    }
    out
}

/// Where an entry goes in the repo: `problems/<yyyy>/<mm>/<file>`.
pub fn repo_path(name: &str, at: u64) -> String {
    let stamp = crate::config::stamp(at);
    format!("problems/{}/{}/{name}", &stamp[..4], &stamp[4..6])
}

/// The `PUT` that adds an entry to the repo.
pub fn put(repo: &str, name: &str, at: u64, text: &str) -> Request {
    let body = format!(
        "{{\"message\":{},\"content\":\"{}\"}}",
        json_string(&format!("Add problem {name}")),
        base64(text.as_bytes())
    );
    Request {
        method: "PUT",
        path: format!("/repos/{repo}/contents/{}", repo_path(name, at)),
        body: body.into_bytes(),
    }
}

/// The `GET` of the repo itself that Check token makes.
pub fn check(repo: &str) -> Request {
    Request {
        method: "GET",
        path: format!("/repos/{repo}"),
        body: Vec::new(),
    }
}

/// What Check token found, in words: `Ok` when the token reaches the repo.
pub fn check_words(
    repo: &str,
    answer: Result<Response, String>,
    token: &Token,
) -> Result<String, String> {
    match answer {
        Ok(r) if (200..300).contains(&r.status) => Ok(format!("Works: the token reaches {repo}.")),
        Ok(r) => Err(refusal(repo, &r, token).unwrap_or_else(|| other(&r, token))),
        Err(e) => Err(token.scrub(&format!("Can't reach GitHub: {e}"))),
    }
}

/// GitHub's answer when it will not take the token for the repo, in words;
/// none for any other answer.
fn refusal(repo: &str, r: &Response, token: &Token) -> Option<String> {
    let said = message(&r.body)
        .map(|m| format!(" (GitHub: {m})"))
        .unwrap_or_default();
    let words = match r.status {
        401 => format!(
            "Can't reach the repo: GitHub did not take the token{said}. It may be mistyped or expired; \
             make a new one and paste it."
        ),
        403 => format!(
            "Can't reach the repo: the token may not write to {repo}{said}. Give it Contents: Read and \
             write."
        ),
        404 => format!(
            "Can't reach the repo: the token cannot see {repo}{said}. Pick that repo under Repository \
             access when you make the token."
        ),
        _ => return None,
    };
    Some(token.scrub(&words))
}

/// Any other answer, in words.
fn other(r: &Response, token: &Token) -> String {
    let said = message(&r.body)
        .map(|m| format!(": {m}"))
        .unwrap_or_default();
    token.scrub(&format!("GitHub answered {}{said}", r.status))
}

/// The `message` GitHub's JSON answer has, cut to a line.
fn message(body: &str) -> Option<String> {
    let at = body.find("\"message\"")? + "\"message\"".len();
    let rest = body[at..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next()? {
                'n' | 'r' | 't' => out.push(' '),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(
                        u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .unwrap_or('?'),
                    );
                }
                other => out.push(other),
            },
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
        if out.len() >= 200 {
            break;
        }
    }
    let out = out.trim().to_owned();
    (!out.is_empty()).then_some(out)
}

/// `text` as a JSON string, quotes included.
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `bytes` in base64 (RFC 4648, with padding), as the contents API takes a
/// file.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Why a round stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// Nothing more waits.
    Done,
    /// No token: nothing was sent, nothing reached the network.
    NoToken,
    /// A game runs: the rest waits until it has closed.
    GameRunning,
    /// The launcher sent all it sends in a session.
    SessionCap,
    /// What is left waits for a try again at this time (seconds since
    /// 1970), or for the next start when none.
    Later(Option<u64>),
    /// GitHub will not take the token for the repo: what to do, in words.
    Refused(String),
}

/// What a round did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// The entries sent (their file names).
    pub sent: Vec<String>,
    pub stop: Stop,
    /// The last failure, in words (scrubbed of the token).
    pub error: Option<String>,
}

/// The sender's memory over a launcher's session: requests made, each
/// entry's failed tries, and when the next try may be after a failure.
#[derive(Debug, Default)]
pub struct Sender {
    pub requests: u32,
    tries: HashMap<String, u32>,
    not_before: u64,
}

impl Sender {
    /// Sends what waits in `logs\problems-queue\`, the oldest first: each
    /// sent entry moved to `problems-sent\`. `game_running` is asked
    /// before each request.
    pub fn round(
        &mut self,
        logs: &Path,
        repo: &str,
        token: Option<&Token>,
        game_running: &dyn Fn() -> bool,
        net: &mut dyn Transport,
        now: u64,
    ) -> Round {
        let mut round = Round {
            sent: Vec::new(),
            stop: Stop::Done,
            error: None,
        };
        let Some(token) = token else {
            round.stop = Stop::NoToken;
            return round;
        };
        if now < self.not_before {
            round.stop = Stop::Later(Some(self.not_before));
            return round;
        }
        let mut left = false;
        'entries: for item in store::queued(logs) {
            if self.tries.get(&item.name).is_some_and(|n| *n >= TRIES_MAX) {
                left = true;
                continue;
            }
            if game_running() {
                round.stop = Stop::GameRunning;
                return round;
            }
            let Ok(mut text) = std::fs::read_to_string(&item.path) else {
                continue;
            };
            let mut name = item.name.clone();
            let mut renamed = 0;
            loop {
                if self.requests >= SESSION_MAX {
                    round.stop = Stop::SessionCap;
                    return round;
                }
                let req = put(repo, &name, item.at, &text);
                self.requests += 1;
                let answer = net.send(&req, token);
                match &answer {
                    Ok(r) if (200..300).contains(&r.status) => {
                        match store::mark_sent(logs, &name) {
                            Ok(()) => round.sent.push(name.clone()),
                            Err(e) => {
                                // Not sent again this session (it would be a
                                // second copy); the next start tries the move.
                                self.tries.insert(name.clone(), TRIES_MAX);
                                round.error = Some(format!("Sent, but not moved to problems-sent ({e})."));
                            }
                        }
                        self.tries.remove(&item.name);
                        continue 'entries;
                    }
                    // A file of that name is in the repo already: the entry
                    // goes again under a new id, never over the one there.
                    Ok(r) if path_taken(r) && renamed < RENAMES_MAX => {
                        renamed += 1;
                        let Some((new_name, new_text)) = with_new_id(&name, &text, renamed) else {
                            round.error = Some(other(r, token));
                            break;
                        };
                        if let Err(e) = store::rename_queued(logs, &name, &new_name, &new_text) {
                            round.error = Some(format!("The entry could not be renamed in the queue ({e})."));
                            break;
                        }
                        (name, text) = (new_name, new_text);
                    }
                    Ok(r) => {
                        if let Some(words) = refusal(repo, r, token) {
                            round.error = Some(words.clone());
                            round.stop = Stop::Refused(words);
                            return round;
                        }
                        round.error = Some(other(r, token));
                        break;
                    }
                    Err(e) => {
                        round.error = Some(token.scrub(&format!("Can't reach GitHub: {e}")));
                        break;
                    }
                }
            }
            // Failed: everything waits (GitHub or the network is the
            // likelier cause than the entry), longer each time this entry
            // fails; after its last try it waits for the next start.
            let n = self.tries.get(&name).copied().unwrap_or(0) + 1;
            self.tries.insert(name.clone(), n);
            self.not_before = now + BACKOFF[(n as usize - 1).min(BACKOFF.len() - 1)];
            round.stop = Stop::Later(Some(self.not_before));
            return round;
        }
        if left {
            round.stop = Stop::Later(None);
        }
        round
    }

    /// When the next try may be after a failure (0: any time).
    pub fn not_before(&self) -> u64 {
        self.not_before
    }
}

/// Times an entry is renamed in a round when its name is taken.
pub const RENAMES_MAX: u32 = 3;

/// GitHub's answer when a file of that name is in the repo already (`422`
/// asking for the file's `sha`), or the repo changed under the request
/// (`409`).
fn path_taken(r: &Response) -> bool {
    r.status == 409 || (r.status == 422 && r.body.contains("sha"))
}

/// The entry under a new id (the `n`th): its file name, and its text with
/// the id in its head, foot and `file:` lines.
pub fn with_new_id(name: &str, text: &str, n: u32) -> Option<(String, String)> {
    let (at, kind, id) = super::parse_file_name(name)?;
    let new_id = super::short_id(&format!("{id}-{n}"));
    let new_name = super::file_name(at, kind, &new_id);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.starts_with(super::entry::HEAD) || line.starts_with(super::entry::FOOT) {
            out.push_str(&line.replacen(&id, &new_id, 1));
        } else if line.starts_with("file:") {
            out.push_str(&line.replacen(name, &new_name, 1));
        } else {
            out.push_str(line);
        }
    }
    Some((new_name, out))
}

#[cfg(test)]
mod tests {
    use super::super::store::tests::scratch;
    use super::super::token::tests::fake;
    use super::super::{Kind, file_name};
    use super::*;
    use std::cell::Cell;

    /// A stand-in for the network: what was sent, and the answers to give.
    #[derive(Default)]
    struct Net {
        sent: Vec<(Request, String)>,
        answers: Vec<Result<Response, String>>,
    }

    impl Net {
        fn with(answers: Vec<Result<Response, String>>) -> Net {
            Net {
                sent: Vec::new(),
                answers,
            }
        }
    }

    impl Transport for Net {
        fn send(&mut self, req: &Request, token: &Token) -> Result<Response, String> {
            self.sent.push((req.clone(), headers(req, token)));
            if self.answers.is_empty() {
                Ok(Response {
                    status: 201,
                    body: "{}".into(),
                })
            } else {
                self.answers.remove(0)
            }
        }
    }

    fn answer(status: u16, body: &str) -> Result<Response, String> {
        Ok(Response {
            status,
            body: body.into(),
        })
    }

    fn queue(logs: &Path, n: u64) -> Vec<String> {
        (0..n)
            .map(|i| {
                let name = file_name(1_797_330_660 + i, Kind::Crash, &format!("{i:08x}"));
                store::enqueue(logs, &name, &format!("entry {i}\n")).unwrap();
                name
            })
            .collect()
    }

    #[test]
    fn base64_is_rfc_4648s() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded, "{plain}");
        }
        assert_eq!(base64(&[0xFB, 0xFF, 0xBF]), "+/+/");
    }

    #[test]
    fn the_put_has_the_right_place_headers_and_body() {
        let t = fake();
        let name = "20261215-103100-crash-0a1b2c3d.txt";
        let req = put(REPO, name, 1_797_330_660, "line one\r\nline two\r\n");
        assert_eq!(req.method, "PUT");
        assert_eq!(
            req.path,
            "/repos/XcCVc/ViceLarp-problems/contents/problems/2026/12/20261215-103100-crash-0a1b2c3d.txt"
        );
        let body = String::from_utf8(req.body.clone()).unwrap();
        assert_eq!(
            body,
            format!(
                "{{\"message\":\"Add problem {name}\",\"content\":\"{}\"}}",
                base64(b"line one\r\nline two\r\n")
            )
        );
        assert_eq!(
            headers(&req, &t),
            format!(
                "Authorization: Bearer {}\r\nAccept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\nUser-Agent: ViceLarp-launcher\r\nContent-Type: application/json\r\n",
                t.secret()
            )
        );
        // The request itself, printed or compared, has no token in it.
        let printed = format!("{req:?}");
        assert!(!printed.contains(t.secret()) && !body.contains(t.secret()));
        let get = check(REPO);
        assert_eq!(
            (get.method, get.path.as_str()),
            ("GET", "/repos/XcCVc/ViceLarp-problems")
        );
        assert!(!headers(&get, &t).contains("Content-Type"));
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_string("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
        assert_eq!(
            message(r#"{"message": "Bad \"credentials\"\n", "x": 1}"#).as_deref(),
            Some("Bad \"credentials\"")
        );
        assert_eq!(message("<html>"), None);
    }

    #[test]
    fn nothing_is_sent_without_a_token() {
        let logs = scratch("send-none");
        queue(&logs, 2);
        let mut net = Net::default();
        let r = Sender::default().round(&logs, REPO, None, &|| false, &mut net, 0);
        assert_eq!(r.stop, Stop::NoToken);
        assert!(net.sent.is_empty());
        assert_eq!(store::queued(&logs).len(), 2);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn nothing_is_sent_while_a_game_runs_and_a_game_started_stops_the_round() {
        let logs = scratch("send-game");
        queue(&logs, 3);
        let t = fake();
        let mut net = Net::default();
        let mut s = Sender::default();
        let r = s.round(&logs, REPO, Some(&t), &|| true, &mut net, 0);
        assert_eq!(r.stop, Stop::GameRunning);
        assert!(net.sent.is_empty());
        // A game starts after the first request: that one is finished, the
        // rest wait.
        let asked = Cell::new(0);
        let running = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        let r = s.round(&logs, REPO, Some(&t), &running, &mut net, 0);
        assert_eq!((r.sent.len(), r.stop), (1, Stop::GameRunning));
        assert_eq!(net.sent.len(), 1);
        assert_eq!(store::queued(&logs).len(), 2);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn sent_entries_move_out_of_the_queue_oldest_first() {
        let logs = scratch("send-all");
        let names = queue(&logs, 3);
        let t = fake();
        // The second's name is taken in the repo: it goes again under a
        // new id, never over the file there.
        let mut net = Net::with(vec![
            answer(201, "{}"),
            answer(
                422,
                r#"{"message":"Invalid request.\n\n\"sha\" wasn't supplied."}"#,
            ),
            answer(201, "{}"),
            answer(201, "{}"),
        ]);
        let r = Sender::default().round(&logs, REPO, Some(&t), &|| false, &mut net, 0);
        assert_eq!(r.stop, Stop::Done);
        let (renamed, _) = with_new_id(&names[1], "", 1).unwrap();
        assert_ne!(renamed, names[1]);
        assert_eq!(r.sent, [names[0].clone(), renamed.clone(), names[2].clone()]);
        assert!(store::queued(&logs).is_empty());
        assert_eq!(store::sent(&logs).len(), 3);
        assert_eq!(net.sent.len(), 4);
        assert!(net.sent[2].0.path.ends_with(&renamed), "{}", net.sent[2].0.path);
        let first = &net.sent[0];
        assert!(first.0.path.ends_with(&names[0]));
        let body = String::from_utf8(first.0.body.clone()).unwrap();
        assert!(body.contains(&base64(b"entry 0\r\n")), "{body}");
        // A 409 (the repo changed under the request) is a new id too.
        let more = queue(&logs, 1);
        net.answers = vec![answer(409, r#"{"message":"conflict"}"#), answer(201, "{}")];
        let r = Sender::default().round(&logs, REPO, Some(&t), &|| false, &mut net, 0);
        assert_eq!(r.sent, [with_new_id(&more[0], "", 1).unwrap().0]);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_new_id_renames_the_entrys_head_foot_and_file_line_only() {
        let name = "20261215-103100-crash-0a1b2c3d.txt";
        let text = format!(
            "{}0a1b2c3d: crash ====\r\nfile:               {name}\r\nlog says 0a1b2c3d\r\n{}0a1b2c3d ====\r\n",
            super::super::entry::HEAD,
            super::super::entry::FOOT
        );
        let (new_name, new_text) = with_new_id(name, &text, 1).unwrap();
        let (_, kind, id) = super::super::parse_file_name(&new_name).unwrap();
        assert_eq!(kind, Kind::Crash);
        assert_ne!(id, "0a1b2c3d");
        assert!(new_name.starts_with("20261215-103100-crash-"));
        assert_eq!(new_text.matches(&id).count(), 3, "{new_text}");
        assert!(new_text.contains("log says 0a1b2c3d\r\n"), "other lines stay");
        assert_ne!(with_new_id(name, &text, 2).unwrap().0, new_name);
        assert!(with_new_id("notes.txt", &text, 1).is_none());
    }

    #[test]
    fn a_failure_waits_longer_each_time_and_tries_are_capped() {
        let logs = scratch("send-retry");
        queue(&logs, 2);
        let t = fake();
        let mut s = Sender::default();
        let mut net = Net::with(vec![Err("timed out".into())]);
        let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, 1000);
        assert_eq!(r.stop, Stop::Later(Some(1000 + BACKOFF[0])));
        assert_eq!(r.error.as_deref(), Some("Can't reach GitHub: timed out"));
        // Before its time: nothing is sent.
        let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, 1010);
        assert_eq!(r.stop, Stop::Later(Some(1000 + BACKOFF[0])));
        assert_eq!(net.sent.len(), 1);
        // Failing on: the waits grow; after TRIES_MAX tries the entry waits
        // for the next start.
        let mut now = 1000 + BACKOFF[0];
        for n in 2..=TRIES_MAX {
            net.answers = vec![answer(502, r#"{"message":"Server Error"}"#)];
            let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, now);
            assert_eq!(
                r.error.as_deref(),
                Some("GitHub answered 502: Server Error")
            );
            let wait = BACKOFF[(n as usize - 1).min(BACKOFF.len() - 1)];
            assert_eq!(r.stop, Stop::Later(Some(now + wait)));
            now += wait;
        }
        assert_eq!(net.sent.len() as u32, TRIES_MAX);
        // The entry given up on stays queued; the next one goes.
        let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, now + 10_000);
        assert_eq!(r.sent.len(), 1);
        assert_eq!(r.stop, Stop::Later(None));
        assert_eq!(store::queued(&logs).len(), 1);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_session_sends_at_most_its_cap() {
        let logs = scratch("send-cap");
        queue(&logs, u64::from(SESSION_MAX) + 5);
        let t = fake();
        let mut net = Net::default();
        let mut s = Sender::default();
        let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, 0);
        assert_eq!(r.stop, Stop::SessionCap);
        assert_eq!(net.sent.len() as u32, SESSION_MAX);
        let r = s.round(&logs, REPO, Some(&t), &|| false, &mut net, 0);
        assert_eq!((r.sent.len(), r.stop), (0, Stop::SessionCap));
        assert_eq!(store::queued(&logs).len(), 5);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn a_refused_token_stops_the_round_with_what_to_do_and_no_token_in_it() {
        let logs = scratch("send-refused");
        queue(&logs, 2);
        let t = fake();
        for (status, words) in [
            (401, "did not take the token"),
            (403, "Contents: Read and write"),
            (404, "Repository access"),
        ] {
            // GitHub's answer quoting the token back: it never gets out.
            let mut net = Net::with(vec![answer(
                status,
                &format!(r#"{{"message":"no for {}"}}"#, t.secret()),
            )]);
            let r = Sender::default().round(&logs, REPO, Some(&t), &|| false, &mut net, 0);
            let Stop::Refused(said) = &r.stop else {
                panic!("{r:?}")
            };
            assert!(said.contains(words), "{said}");
            assert!(
                !said.contains(t.secret()) && !format!("{r:?}").contains(t.secret()),
                "{said}"
            );
            assert_eq!(net.sent.len(), 1);
        }
        assert_eq!(store::queued(&logs).len(), 2);
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn check_token_says_works_or_why_not() {
        let t = fake();
        assert_eq!(
            check_words(REPO, answer(200, "{}"), &t),
            Ok("Works: the token reaches XcCVc/ViceLarp-problems.".into())
        );
        let e = check_words(REPO, answer(401, r#"{"message":"Bad credentials"}"#), &t).unwrap_err();
        assert!(
            e.starts_with(
                "Can't reach the repo: GitHub did not take the token (GitHub: Bad credentials)"
            ),
            "{e}"
        );
        let e = check_words(REPO, Err(format!("no route for {}", t.secret())), &t).unwrap_err();
        assert_eq!(e, "Can't reach GitHub: no route for <token>");
    }

    #[test]
    fn the_sender_makes_no_process_and_never_writes_the_token() {
        // The token must not reach a command line: these modules start no
        // program at all (their code, before their tests, is looked at).
        for (name, source) in [
            ("upload.rs", include_str!("upload.rs")),
            ("token.rs", include_str!("token.rs")),
            ("winhttp.rs", include_str!("winhttp.rs")),
        ] {
            let code = source.split("#[cfg(test)]").next().unwrap_or(source);
            for word in [
                "Command::new",
                "powershell",
                "curl",
                "println!",
                "eprintln!",
                "dbg!",
            ] {
                let found = code
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .any(|l| l.contains(word));
                assert!(!found, "{word} in {name}");
            }
        }
    }
}
