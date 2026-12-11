//! The phone map's HTTP, kept small and strict: who may ask (home-network
//! addresses only), what may be asked (one page, one JSON state, one POST for
//! a waypoint, all behind the link's secret), how big and how often, and the
//! answers with their security headers.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use super::state::WORLD;

/// The longest request line and headers read.
pub const MAX_HEAD: usize = 4096;
/// The longest body read (a waypoint is about 30 bytes).
pub const MAX_BODY: usize = 256;
const MAX_HEADERS: usize = 40;
const MAX_TARGET: usize = 200;
/// The secret in the link: 128 bits as 32 lowercase hex digits.
pub const TOKEN_LEN: usize = 32;

/// Whether `ip` is on a home network: a private IPv4 range (RFC 1918) or a
/// link-local address. Everything else (the internet, carrier-grade NAT,
/// loopback, multicast) is refused before a byte is read.
pub fn peer_allowed(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4,
            None => return false,
        },
    };
    v4.is_private() || v4.is_link_local()
}

/// Whether `ip` may carry the server: a private IPv4 range only.
pub fn bind_allowed(ip: std::net::Ipv4Addr) -> bool {
    ip.is_private()
}

/// Compares the token without stopping at the first difference.
pub fn token_matches(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// A request's line and the headers that matter here.
#[derive(Debug, PartialEq, Eq)]
pub struct Head {
    pub method: Method,
    pub path: String,
    pub query: String,
    pub host: Option<String>,
    pub content_type: Option<String>,
    pub content_length: Option<usize>,
}

/// Why a request was refused before routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    Malformed,
    Method,
    BodyTooLarge,
    HeadTooLarge,
}

impl Bad {
    pub fn status(self) -> u16 {
        match self {
            Bad::Malformed => 400,
            Bad::Method => 405,
            Bad::BodyTooLarge => 413,
            Bad::HeadTooLarge => 431,
        }
    }
}

fn target_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"-._~/?=&%".contains(&c)
}

/// The request line and headers, `raw` ending with the blank line.
pub fn parse_head(raw: &[u8]) -> Result<Head, Bad> {
    if raw.len() > MAX_HEAD {
        return Err(Bad::HeadTooLarge);
    }
    let text = std::str::from_utf8(raw).map_err(|_| Bad::Malformed)?;
    if !text.ends_with("\r\n\r\n") {
        return Err(Bad::Malformed);
    }
    let mut lines = text[..text.len() - 4].split("\r\n");
    let line = lines.next().ok_or(Bad::Malformed)?;
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Bad::Malformed);
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(Bad::Malformed);
    }
    let method = match method {
        "GET" => Method::Get,
        "POST" => Method::Post,
        _ => return Err(Bad::Method),
    };
    if !target.starts_with('/') || target.len() > MAX_TARGET || !target.bytes().all(target_char) {
        return Err(Bad::Malformed);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut head = Head {
        method,
        path: path.to_owned(),
        query: query.to_owned(),
        host: None,
        content_type: None,
        content_length: None,
    };
    for (n, line) in lines.enumerate() {
        if n >= MAX_HEADERS {
            return Err(Bad::HeadTooLarge);
        }
        let (name, value) = line.split_once(':').ok_or(Bad::Malformed)?;
        let name_ok = !name.is_empty()
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_!#$%&'*+.^`|~".contains(&c));
        let value = value.trim_matches([' ', '\t']);
        if !name_ok || value.bytes().any(|c| c.is_ascii_control() && c != b'\t') {
            return Err(Bad::Malformed);
        }
        let once = |slot: &Option<String>| {
            if slot.is_some() {
                Err(Bad::Malformed)
            } else {
                Ok(())
            }
        };
        match name.to_ascii_lowercase().as_str() {
            "host" => {
                once(&head.host)?;
                head.host = Some(value.to_ascii_lowercase());
            }
            "content-type" => {
                once(&head.content_type)?;
                head.content_type = Some(value.to_ascii_lowercase());
            }
            "content-length" => {
                if head.content_length.is_some()
                    || value.is_empty()
                    || value.len() > 6
                    || !value.bytes().all(|c| c.is_ascii_digit())
                {
                    return Err(Bad::Malformed);
                }
                let n: usize = value.parse().map_err(|_| Bad::Malformed)?;
                if n > MAX_BODY {
                    return Err(Bad::BodyTooLarge);
                }
                head.content_length = Some(n);
            }
            // No chunked bodies: only a counted one is read.
            "transfer-encoding" => return Err(Bad::Malformed),
            _ => {}
        }
    }
    Ok(head)
}

/// What a request asks for, once the host and the token are checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Page,
    State {
        since: usize,
    },
    Waypoint,
    /// A path of the map's, with the wrong method.
    WrongMethod,
    /// Anything else, a wrong token or host included: one answer for all, so
    /// nothing tells a guess that was close from one that was not.
    NotFound,
}

/// Routes `head` for the server at `host` (`ip:port`) with `token`.
pub fn route(head: &Head, token: &str, host: &str) -> Route {
    if head.host.as_deref() != Some(host) {
        return Route::NotFound;
    }
    let Some(rest) = head.path.strip_prefix("/m/") else {
        return Route::NotFound;
    };
    let (given, tail) = rest.split_at(rest.len().min(TOKEN_LEN));
    if !token_matches(given, token) {
        return Route::NotFound;
    }
    let found = match tail {
        "/" => (Method::Get, Route::Page),
        "/state" => (
            Method::Get,
            Route::State {
                since: since(&head.query),
            },
        ),
        "/waypoint" => (Method::Post, Route::Waypoint),
        _ => return Route::NotFound,
    };
    if head.method == found.0 {
        found.1
    } else {
        Route::WrongMethod
    }
}

/// `since=N` from the state's query (0 for anything else).
fn since(query: &str) -> usize {
    match query.strip_prefix("since=") {
        Some(n) if !n.is_empty() && n.len() <= 9 && n.bytes().all(|c| c.is_ascii_digit()) => {
            n.parse().unwrap_or(0)
        }
        _ => 0,
    }
}

/// What a tap on the phone asks the game for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PhoneCommand {
    /// A pin at (x, y) on the game's map.
    Waypoint(f32, f32),
    Clear,
}

fn json_number(s: &str) -> Option<f32> {
    let ok = !s.is_empty()
        && s.len() <= 24
        && s.bytes()
            .all(|c| c.is_ascii_digit() || b"-+.eE".contains(&c))
        && (s.as_bytes()[0] == b'-' || s.as_bytes()[0].is_ascii_digit());
    let v: f64 = if ok { s.parse().ok()? } else { return None };
    (v.is_finite() && v.abs() <= f64::from(WORLD)).then_some(v as f32)
}

/// The waypoint POST's body: exactly `{"x":<number>,"y":<number>}` (either
/// order) or `{"clear":true}`, nothing more.
pub fn parse_command(body: &[u8]) -> Option<PhoneCommand> {
    let text = std::str::from_utf8(body).ok()?.trim();
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let (mut x, mut y, mut clear) = (None, None, None);
    for field in inner.split(',') {
        let (key, value) = field.split_once(':')?;
        let value = value.trim();
        let slot = match key.trim() {
            "\"x\"" => &mut x,
            "\"y\"" => &mut y,
            "\"clear\"" => {
                if clear.is_some() || value != "true" {
                    return None;
                }
                clear = Some(());
                continue;
            }
            _ => return None,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(json_number(value)?);
    }
    match (x, y, clear) {
        (Some(x), Some(y), None) => Some(PhoneCommand::Waypoint(x, y)),
        (None, None, Some(())) => Some(PhoneCommand::Clear),
        _ => None,
    }
}

/// So many requests a second from one address, with a burst on top.
pub struct Limiter {
    per_sec: f64,
    burst: f64,
    buckets: HashMap<IpAddr, (f64, Instant)>,
}

impl Limiter {
    const MAX_PEERS: usize = 256;

    pub fn new(per_sec: f64, burst: f64) -> Self {
        Self {
            per_sec,
            burst,
            buckets: HashMap::new(),
        }
    }

    pub fn allow(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.buckets.len() >= Self::MAX_PEERS && !self.buckets.contains_key(&ip) {
            self.buckets
                .retain(|_, (_, at)| now.saturating_duration_since(*at) < Duration::from_secs(60));
            if self.buckets.len() >= Self::MAX_PEERS {
                return false;
            }
        }
        let (tokens, at) = self.buckets.entry(ip).or_insert((self.burst, now));
        let refill = now.saturating_duration_since(*at).as_secs_f64() * self.per_sec;
        *tokens = (*tokens + refill).min(self.burst);
        *at = now;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// An answer, with the headers every answer carries.
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// The page's nonce for its one script and one style (None: not a page).
    pub nonce: Option<String>,
}

impl Response {
    pub fn text(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: reason(status).as_bytes().to_vec(),
            nonce: None,
        }
    }

    pub fn json(body: String) -> Self {
        Self {
            status: 200,
            content_type: "application/json",
            body: body.into_bytes(),
            nonce: None,
        }
    }

    pub fn page(html: String, nonce: String) -> Self {
        Self {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: html.into_bytes(),
            nonce: Some(nonce),
        }
    }

    /// The Content-Security-Policy: nothing but the page's own script and
    /// style, and requests back to this server.
    pub fn csp(&self) -> String {
        match &self.nonce {
            Some(n) => format!(
                "default-src 'none'; script-src 'nonce-{n}'; style-src 'nonce-{n}'; \
                 connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; \
                 frame-ancestors 'none'"
            ),
            None => "default-src 'none'; frame-ancestors 'none'".to_owned(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut head = String::with_capacity(512);
        let _ = write!(
            head,
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Content-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\n\
             X-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len(),
            self.csp(),
        );
        if self.status == 429 {
            head.push_str("Retry-After: 1\r\n");
        }
        head.push_str("\r\n");
        let mut out = head.into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    const HOST: &str = "192.168.1.20:51234";

    fn head(text: &str) -> Result<Head, Bad> {
        parse_head(text.as_bytes())
    }

    fn get(path: &str) -> Head {
        head(&format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\n\r\n")).expect("parses")
    }

    #[test]
    fn only_home_network_addresses_are_answered() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        for ok in [
            v4(192, 168, 1, 30),
            v4(10, 0, 0, 5),
            v4(172, 16, 0, 1),
            v4(172, 31, 255, 254),
            v4(169, 254, 3, 4),
            IpAddr::V6(Ipv4Addr::new(192, 168, 0, 9).to_ipv6_mapped()),
        ] {
            assert!(peer_allowed(ok), "{ok}");
        }
        for refused in [
            v4(8, 8, 8, 8),
            v4(172, 32, 0, 1),
            v4(172, 15, 255, 255),
            v4(100, 64, 0, 1), // carrier-grade NAT
            v4(127, 0, 0, 1),
            v4(0, 0, 0, 0),
            v4(255, 255, 255, 255),
            v4(224, 0, 0, 1),
            v4(192, 169, 0, 1),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V6("fe80::1".parse().expect("v6")),
            IpAddr::V6("2001:db8::1".parse().expect("v6")),
            IpAddr::V6(Ipv4Addr::new(8, 8, 4, 4).to_ipv6_mapped()),
        ] {
            assert!(!peer_allowed(refused), "{refused}");
        }
        assert!(bind_allowed(Ipv4Addr::new(192, 168, 178, 2)));
        assert!(
            !bind_allowed(Ipv4Addr::UNSPECIFIED),
            "never every interface"
        );
        assert!(!bind_allowed(Ipv4Addr::new(169, 254, 1, 1)));
        assert!(!bind_allowed(Ipv4Addr::new(81, 2, 3, 4)));
    }

    #[test]
    fn the_token_must_match_whole() {
        assert!(token_matches(TOKEN, TOKEN));
        assert!(!token_matches("0123456789abcdef0123456789abcdee", TOKEN));
        assert!(!token_matches(&TOKEN[..31], TOKEN));
        assert!(!token_matches("", TOKEN));
        assert!(!token_matches(&TOKEN.to_uppercase(), TOKEN));
    }

    #[test]
    fn routes_need_the_host_the_token_and_the_right_method() {
        let base = format!("/m/{TOKEN}");
        assert_eq!(route(&get(&format!("{base}/")), TOKEN, HOST), Route::Page);
        assert_eq!(
            route(&get(&format!("{base}/state?since=42")), TOKEN, HOST),
            Route::State { since: 42 }
        );
        assert_eq!(
            route(&get(&format!("{base}/state")), TOKEN, HOST),
            Route::State { since: 0 }
        );
        for q in ["since=", "since=-1", "since=1x", "since=9999999999", "x=1"] {
            assert_eq!(
                route(&get(&format!("{base}/state?{q}")), TOKEN, HOST),
                Route::State { since: 0 },
                "{q}"
            );
        }
        assert_eq!(
            route(&get(&format!("{base}/waypoint")), TOKEN, HOST),
            Route::WrongMethod
        );
        let post = |path: &str| {
            head(&format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nContent-Length: 5\r\n\r\n"
            ))
            .expect("parses")
        };
        assert_eq!(
            route(&post(&format!("{base}/waypoint")), TOKEN, HOST),
            Route::Waypoint
        );
        assert_eq!(
            route(&post(&format!("{base}/")), TOKEN, HOST),
            Route::WrongMethod
        );
        for path in [
            "/".to_owned(),
            "/m/".to_owned(),
            base.clone(),
            format!("{base}/../state"),
            format!("{base}/state/"),
            format!("{base}/favicon.ico"),
            format!("/m/{}/", &TOKEN[..31]),
            format!("/m/{}0/", TOKEN),
            "/m/ffffffffffffffffffffffffffffffff/".to_owned(),
            format!("/x/{TOKEN}/"),
        ] {
            assert_eq!(route(&get(&path), TOKEN, HOST), Route::NotFound, "{path}");
        }
        // Another host name (a DNS rebinding page) or none: not found.
        let other = head(&format!(
            "GET {base}/ HTTP/1.1\r\nHost: evil.example:51234\r\n\r\n"
        ))
        .expect("ok");
        assert_eq!(route(&other, TOKEN, HOST), Route::NotFound);
        let none = head(&format!("GET {base}/ HTTP/1.0\r\n\r\n")).expect("ok");
        assert_eq!(route(&none, TOKEN, HOST), Route::NotFound);
        let upper = head(&format!(
            "GET {base}/ HTTP/1.1\r\nHOST: 192.168.1.20:51234\r\n\r\n"
        ))
        .expect("ok");
        assert_eq!(route(&upper, TOKEN, HOST), Route::Page);
    }

    #[test]
    fn requests_past_the_limits_or_out_of_shape_are_refused() {
        assert_eq!(head("PUT / HTTP/1.1\r\n\r\n"), Err(Bad::Method));
        assert_eq!(head("OPTIONS / HTTP/1.1\r\n\r\n"), Err(Bad::Method));
        assert_eq!(head("HEAD / HTTP/1.1\r\n\r\n"), Err(Bad::Method));
        for bad in [
            "GET / HTTP/1.1\r\n", // no blank line
            "GET / HTTP/2\r\n\r\n",
            "GET /  HTTP/1.1\r\n\r\n",
            "GET x HTTP/1.1\r\n\r\n",
            "GET /a b HTTP/1.1\r\n\r\n",
            "GET /<script> HTTP/1.1\r\n\r\n",
            "GET /\"x HTTP/1.1\r\n\r\n",
            "GET / HTTP/1.1\r\nNoColon\r\n\r\n",
            "GET / HTTP/1.1\r\nBad Name: x\r\n\r\n",
            "GET / HTTP/1.1\r\n folded: x\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 5\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 1e3\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: \r\n\r\n",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "GET / HTTP/1.1\r\nX: a\u{7}b\r\n\r\n",
        ] {
            assert_eq!(head(bad), Err(Bad::Malformed), "{bad:?}");
        }
        assert_eq!(head("GET /\u{e9} HTTP/1.1\r\n\r\n"), Err(Bad::Malformed));
        assert_eq!(
            parse_head(b"GET / HTTP/1.1\r\nX: \xff\r\n\r\n"),
            Err(Bad::Malformed)
        );
        assert_eq!(
            head("POST / HTTP/1.1\r\nContent-Length: 257\r\n\r\n"),
            Err(Bad::BodyTooLarge)
        );
        assert_eq!(
            head("POST / HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n"),
            Err(Bad::Malformed)
        );
        let long_target = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(MAX_TARGET));
        assert_eq!(head(&long_target), Err(Bad::Malformed));
        let many: String = (0..=MAX_HEADERS).map(|i| format!("X-{i}: 1\r\n")).collect();
        assert_eq!(
            head(&format!("GET / HTTP/1.1\r\n{many}\r\n")),
            Err(Bad::HeadTooLarge)
        );
        let huge = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD));
        assert_eq!(head(&huge), Err(Bad::HeadTooLarge));
        let ok = head("POST /m/x HTTP/1.1\r\nhost: A:1\r\ncontent-type: Application/JSON\r\nContent-Length: 0\r\n\r\n")
            .expect("ok");
        assert_eq!(
            (
                ok.host.as_deref(),
                ok.content_type.as_deref(),
                ok.content_length
            ),
            (Some("a:1"), Some("application/json"), Some(0))
        );
    }

    #[test]
    fn waypoint_bodies_are_two_numbers_or_a_clear() {
        assert_eq!(
            parse_command(br#"{"x":-1210.5,"y":342}"#),
            Some(PhoneCommand::Waypoint(-1210.5, 342.0))
        );
        assert_eq!(
            parse_command(b" { \"y\" : 1e3 , \"x\" : 0.5 } "),
            Some(PhoneCommand::Waypoint(0.5, 1000.0))
        );
        assert_eq!(
            parse_command(br#"{"clear":true}"#),
            Some(PhoneCommand::Clear)
        );
        for bad in [
            &b""[..],
            b"{}",
            b"null",
            br#"{"x":1}"#,
            br#"{"x":1,"y":2,"z":3}"#,
            br#"{"x":1,"x":2}"#,
            br#"{"x":1,"y":2,"clear":true}"#,
            br#"{"clear":false}"#,
            br#"{"clear":"true"}"#,
            br#"{"x":"1","y":2}"#,
            br#"{"x":NaN,"y":2}"#,
            br#"{"x":Infinity,"y":2}"#,
            br#"{"x":1e40,"y":2}"#,
            br#"{"x":40000,"y":2}"#,
            br#"{"x":0x10,"y":2}"#,
            br#"{"x":.5,"y":2}"#,
            br#"{"x":+5,"y":2}"#,
            br#"{x:1,y:2}"#,
            br#"[1,2]"#,
            br#"{"x":{"a":1},"y":2}"#,
            b"{\"x\":1,\"y\":\xff}",
        ] {
            assert_eq!(parse_command(bad), None, "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn the_limiter_allows_a_burst_then_the_rate() {
        let mut l = Limiter::new(2.0, 3.0);
        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 9));
        let other = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10));
        let t0 = Instant::now();
        assert!((0..3).all(|_| l.allow(ip, t0)));
        assert!(!l.allow(ip, t0), "burst spent");
        assert!(l.allow(other, t0), "each address has its own");
        assert!(!l.allow(ip, t0 + Duration::from_millis(400)));
        assert!(
            l.allow(ip, t0 + Duration::from_millis(500)),
            "one more after half a second"
        );
        // Never more than the burst, however long it waited.
        let later = t0 + Duration::from_secs(60);
        assert!((0..3).all(|_| l.allow(ip, later)));
        assert!(!l.allow(ip, later));
    }

    #[test]
    fn the_limiter_cannot_be_grown_without_bound() {
        let mut l = Limiter::new(1.0, 1.0);
        let t0 = Instant::now();
        for i in 0..Limiter::MAX_PEERS {
            let ip = IpAddr::V4(Ipv4Addr::new(10, 0, (i / 256) as u8, (i % 256) as u8));
            assert!(l.allow(ip, t0));
        }
        let late = IpAddr::V4(Ipv4Addr::new(10, 9, 9, 9));
        assert!(!l.allow(late, t0), "full: a new address waits");
        assert!(
            l.allow(late, t0 + Duration::from_secs(61)),
            "idle ones are let go"
        );
    }

    #[test]
    fn every_answer_carries_the_security_headers() {
        let page = Response::page("<p>hi</p>".into(), "abc123".into()).to_bytes();
        let text = String::from_utf8(page).expect("utf8");
        for want in [
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Length: 9\r\n",
            "Content-Security-Policy: default-src 'none'; script-src 'nonce-abc123'; style-src 'nonce-abc123'; connect-src 'self';",
            "frame-ancestors 'none'\r\n",
            "X-Content-Type-Options: nosniff\r\n",
            "Referrer-Policy: no-referrer\r\n",
            "Cache-Control: no-store\r\n",
            "Connection: close\r\n",
        ] {
            assert!(text.contains(want), "{want:?} in {text}");
        }
        assert!(text.ends_with("\r\n\r\n<p>hi</p>"));
        let json = String::from_utf8(Response::json("{}".into()).to_bytes()).expect("utf8");
        assert!(json.contains("Content-Type: application/json\r\n"));
        assert!(
            json.contains(
                "Content-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\n"
            )
        );
        let busy = String::from_utf8(Response::text(429).to_bytes()).expect("utf8");
        assert!(busy.starts_with("HTTP/1.1 429 Too Many Requests\r\n"));
        assert!(busy.contains("Retry-After: 1\r\n"));
    }
}
