//! Personal details out of a report: this PC's folders (the game's, the
//! Larp folder, the user's profile), any other profile path, e-mail
//! addresses, GitHub tokens (and any secret the caller names), network
//! addresses, the computer's name and the Windows user name, each replaced
//! by a word in angle brackets that says what was there.
//!
//! A folder is known by its whole path, in any case, with either separator
//! and with separators doubled (as an escaped path has them), and only
//! where it ends as a folder does: `D:\Games\The Game2` is not
//! `D:\Games\The Game`. The user's and the computer's names are taken out
//! as whole words only, so a name inside another word (`Ray` in
//! `Raytracing`, `Max` in `max_fps`) leaves that word alone; names of one
//! or two letters, and the accounts Windows names for everyone (`User`,
//! `Admin`, `Public`), are taken out of paths only, not out of the text.
//!
//! A network address is an IPv4 address (not a loopback one, nor
//! `0.0.0.0`), an IPv6 address, or a network card's MAC address. Version
//! numbers of four small parts (`1.2.3.4`) read as IPv4 and go too: a lost
//! version is the safer mistake.

use std::path::Path;

pub const GAME_FOLDER: &str = "<game folder>";
pub const LARP_FOLDER: &str = "<larp folder>";
pub const USER_FOLDER: &str = "<user folder>";
pub const USER: &str = "<user>";
pub const COMPUTER: &str = "<computer>";
pub const EMAIL: &str = "<e-mail>";
pub const TOKEN: &str = "<token>";
pub const NETWORK: &str = "<network address>";

/// Every word a detail becomes: never taken for a detail itself, so a text
/// stripped twice reads as it did once.
const PLACEHOLDERS: [&str; 8] = [GAME_FOLDER, LARP_FOLDER, USER_FOLDER, USER, COMPUTER, EMAIL, TOKEN, NETWORK];

/// GitHub's token prefixes: classic (`ghp_`), OAuth (`gho_`), user-to-server
/// (`ghu_`), server-to-server (`ghs_`), refresh (`ghr_`) and fine-grained
/// (`github_pat_`).
pub const TOKEN_PREFIXES: [&str; 6] = ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];

/// A token's body after its prefix is at least this long: shorter, the
/// prefix is more likely a word (`ghp_test` in a sentence) than a token.
pub const TOKEN_BODY: usize = 20;

/// A secret the caller names is taken out from this length; a shorter one
/// would take ordinary words with it.
const SHORTEST_SECRET: usize = 8;

/// Account names that are no one's own: left in the text.
const SHARED_ACCOUNTS: [&str; 9] = [
    "user",
    "users",
    "admin",
    "administrator",
    "owner",
    "guest",
    "default",
    "public",
    "player",
];

/// A name shorter than this is taken out of paths only: as a word it is
/// more often something else ("Al", "Jo").
const SHORTEST_WORD: usize = 3;

/// What is taken out, as this PC has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Private {
    /// Folders and the word each becomes. Any order: the deepest goes
    /// first, so a folder inside another is named as itself.
    pub folders: Vec<(String, &'static str)>,
    /// The Windows user name.
    pub user: Option<String>,
    /// The computer's name.
    pub computer: Option<String>,
}

impl Private {
    /// This PC's: the game folder the launcher has, the Larp folder, and
    /// the profile folder, user name and computer name Windows gives.
    pub fn of_this_pc(game_dir: &str, larp_dir: &Path) -> Private {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let mut folders = Vec::new();
        let mut add = |path: &Path, word: &'static str| {
            for form in [Some(path.to_path_buf()), std::fs::canonicalize(path).ok()]
                .into_iter()
                .flatten()
            {
                let text = form.to_string_lossy();
                // `\\?\C:\...` as Windows gives a canonical path: the path is
                // written without it everywhere else.
                let text = text.strip_prefix(r"\\?\").filter(|t| !t.starts_with("UNC")).unwrap_or(&text);
                if !folders.iter().any(|(f, _): &(String, &str)| f.eq_ignore_ascii_case(text)) {
                    folders.push((text.to_owned(), word));
                }
            }
        };
        if let Some(dir) = crate::config::clean_path(game_dir) {
            add(Path::new(&dir), GAME_FOLDER);
        }
        add(larp_dir, LARP_FOLDER);
        if let Some(profile) = var("USERPROFILE").or_else(|| var("HOME")) {
            add(Path::new(&profile), USER_FOLDER);
        }
        Private {
            folders,
            user: var("USERNAME").or_else(|| var("USER")),
            computer: var("COMPUTERNAME").or_else(|| var("HOSTNAME")),
        }
    }
}

/// A run of the text: as written, or a detail's word already put in.
enum Piece {
    Text(String),
    Kept(&'static str),
}

/// `pieces` with what `find` finds in their text (byte ranges, in order,
/// not overlapping) replaced by `word`.
fn replace(pieces: Vec<Piece>, find: impl Fn(&str) -> Vec<(usize, usize)>, word: &'static str) -> Vec<Piece> {
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let Piece::Text(text) = piece else {
            out.push(piece);
            continue;
        };
        let mut at = 0;
        for (start, end) in find(&text) {
            if start > at {
                out.push(Piece::Text(text[at..start].to_owned()));
            }
            out.push(Piece::Kept(word));
            at = end;
        }
        if at < text.len() {
            out.push(Piece::Text(text[at..].to_owned()));
        }
    }
    out
}

/// `text` with every personal detail `private` names, any profile folder,
/// e-mail address, GitHub token and network address taken out.
pub fn strip(text: &str, private: &Private) -> String {
    strip_secrets(text, private, &[])
}

/// [`strip`], with each of `secrets` (a token the launcher holds, written
/// out whole) taken out too, before anything else can split it.
pub fn strip_secrets(text: &str, private: &Private, secrets: &[&str]) -> String {
    let mut pieces = vec![Piece::Text(text.to_owned())];
    for word in PLACEHOLDERS {
        pieces = replace(pieces, |t| t.match_indices(word).map(|(i, w)| (i, i + w.len())).collect(), word);
    }
    for secret in secrets.iter().map(|s| s.trim()).filter(|s| s.len() >= SHORTEST_SECRET) {
        pieces = replace(pieces, |t| t.match_indices(secret).map(|(i, w)| (i, i + w.len())).collect(), TOKEN);
    }
    pieces = replace(pieces, token_spans, TOKEN);
    let mut folders: Vec<(Vec<&str>, &'static str)> = private
        .folders
        .iter()
        .filter_map(|(path, word)| Some((components(path)?, *word)))
        .collect();
    // The deepest first: the Larp folder inside the profile is the Larp
    // folder, not the profile's.
    folders.sort_by_key(|(parts, _)| std::cmp::Reverse(parts.len()));
    for (parts, word) in &folders {
        pieces = replace(pieces, |t| path_spans(t, parts), word);
    }
    pieces = replace(pieces, profile_names, USER);
    pieces = replace(pieces, email_spans, EMAIL);
    pieces = replace(pieces, ipv4_spans, NETWORK);
    pieces = replace(pieces, ipv6_spans, NETWORK);
    pieces = replace(pieces, mac_dash_spans, NETWORK);
    if let Some(name) = private.computer.as_deref().filter(|n| worth_a_word(n)) {
        pieces = replace(pieces, |t| word_spans(t, name), COMPUTER);
    }
    if let Some(name) = private.user.as_deref().filter(|n| worth_a_word(n)) {
        pieces = replace(pieces, |t| word_spans(t, name), USER);
    }
    let mut out = String::with_capacity(text.len());
    for piece in &pieces {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Kept(w) => out.push_str(w),
        }
    }
    out
}

/// Whether a name is taken out of the text as a word (it always is out of
/// paths).
fn worth_a_word(name: &str) -> bool {
    let name = name.trim();
    name.chars().count() >= SHORTEST_WORD
        && !SHARED_ACCOUNTS.iter().any(|a| a.eq_ignore_ascii_case(name))
}

/// A folder's path as its components (`D:\Games\The Game` gives `D:`,
/// `Games`, `The Game`); none for a path with no folder above its last
/// component (`D:\`), which would take every mention of the drive.
fn components(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path
        .split(['/', '\\'])
        .map(str::trim_end)
        .filter(|p| !p.is_empty())
        .collect();
    (parts.len() >= 2).then_some(parts)
}

/// Where `component` ends in `text` if `text` starts with it, without
/// regard to case.
fn component_end(text: &str, component: &str) -> Option<usize> {
    let mut rest = text.char_indices();
    let mut end = 0;
    for wanted in component.chars() {
        let (at, found) = rest.next()?;
        if !found.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
        end = at + found.len_utf8();
    }
    Some(end)
}

/// Whether a path's last component can end where `rest` begins: at the end
/// of the text, a separator, a space, or a character that closes a path in
/// a line (a quote, a bracket, a colon); a full stop only at the end of a
/// sentence. A letter, a digit or anything else of a name means a longer
/// name that only starts alike (`The Game2`, `The Game.bak`).
fn ends_component(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some('.') => chars.next().is_none_or(char::is_whitespace),
        Some(c) => {
            c.is_whitespace()
                || matches!(
                    c,
                    '/' | '\\' | '"' | '\'' | '\0' | ':' | ',' | ';' | ')' | ']' | '}' | '<' | '>' | '|' | '?' | '*'
                )
        }
    }
}

/// Where the folder whose components are `parts` is written in `text`.
fn path_spans(text: &str, parts: &[&str]) -> Vec<(usize, usize)> {
    let sep = ['/', '\\'];
    let mut spans = Vec::new();
    let mut after = 0;
    for (start, _) in text.char_indices() {
        // Not inside a longer word (`XD:\Games`).
        if start < after || text[..start].ends_with(char::is_alphanumeric) {
            continue;
        }
        let mut at = start;
        let mut whole = true;
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                let rest = text[at..].trim_start_matches(sep);
                if rest.len() == text.len() - at {
                    whole = false;
                    break;
                }
                at = text.len() - rest.len();
            }
            match component_end(&text[at..], part) {
                Some(len) => at += len,
                None => {
                    whole = false;
                    break;
                }
            }
        }
        if whole && ends_component(&text[at..]) {
            spans.push((start, at));
            after = at;
        }
    }
    spans
}

/// The folders profiles are kept in: Windows' (and Wine's, and macOS's),
/// Windows XP's, and Linux's.
const PROFILE_ROOTS: [&str; 3] = ["Users", "Documents and Settings", "home"];

/// Whether a path that goes on after `before` can reach a profile folder
/// although `before` ends in a name: a drive as a folder (`/mnt/c`, `/c`),
/// `/var` (`/var/home`, as image-based Linux keeps profiles) or another
/// PC's name (`\\DESKTOP-TEST`).
fn leads_to_profiles(before: &str) -> bool {
    let sep = ['/', '\\'];
    let Some(cut) = before.rfind(sep) else { return false };
    let (head, last) = (&before[..cut], &before[cut + 1..]);
    let starts_path = |s: &str| !s.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
    let drive = last.len() == 1 && last.chars().all(|c| c.is_ascii_alphabetic());
    let var = last == "var" && starts_path(head) && !head.ends_with(sep);
    // `\\host\Users\...`: two backslashes, the second at `cut` (a web
    // address's `//host/users/` is not a PC's).
    let host = !last.is_empty()
        && last.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && before[cut..].starts_with('\\')
        && head.ends_with('\\')
        && starts_path(&head[..head.len() - 1])
        && !head[..head.len() - 1].ends_with(sep);
    drive || var || host
}

/// The names in profile paths (`C:\Users\<name>`, `/home/<name>`),
/// whoever's: by the folder above them, wherever the profile is written.
fn profile_names(text: &str) -> Vec<(usize, usize)> {
    let sep = ['/', '\\'];
    let mut spans = Vec::new();
    let mut after = 0;
    for (i, _) in text.match_indices(sep) {
        if i < after {
            continue;
        }
        // Only where a path starts: `data/users/` of a game's own files is
        // left alone.
        if text[..i].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\'))
            && !leads_to_profiles(&text[..i])
        {
            continue;
        }
        if text[i..].starts_with("//") && (text[..i].ends_with("http:") || text[..i].ends_with("https:")) {
            continue;
        }
        let path = text[i..].trim_start_matches(sep);
        let Some(end) = path.find(sep) else { continue };
        let root = &path[..end];
        if !PROFILE_ROOTS.iter().any(|r| root.eq_ignore_ascii_case(r)) {
            continue;
        }
        let rest = path[end..].trim_start_matches(sep);
        let name = rest.split(['/', '\\', '"', '\'', '\r', '\n', '\t', '\0']).next().unwrap_or_default();
        // A message after the path (`C:\Users\Name: access denied`) stays.
        let name = name.split_once(": ").map_or(name, |(name, _)| name);
        let name = name.trim_end();
        if name.is_empty() || matches!(name, "." | "..") {
            continue;
        }
        let start = text.len() - rest.len();
        spans.push((start, start + name.len()));
        after = start + name.len();
    }
    spans
}

/// A character of an address's name part.
fn local_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

/// A character of an address's domain.
fn domain_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '-')
}

/// Where e-mail addresses are written: a name, `@`, and a domain with a
/// dot and a last part of two letters or more.
fn email_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut after = 0;
    for (at, _) in text.match_indices('@') {
        if at < after {
            continue;
        }
        let before = &text[after..at];
        let local = before.len() - before.trim_end_matches(local_char).len();
        let start = at - local;
        let start = start + text[start..at].len() - text[start..at].trim_start_matches('.').len();
        let domain_rest = &text[at + 1..];
        let domain_len = domain_rest.len() - domain_rest.trim_start_matches(domain_char).len();
        let domain = domain_rest[..domain_len].trim_end_matches(['.', '-']);
        let Some((_, last)) = domain.rsplit_once('.') else { continue };
        let fits = start < at
            && !domain.starts_with(['.', '-'])
            && last.chars().count() >= 2
            && last.chars().all(char::is_alphabetic);
        if fits {
            let end = at + 1 + domain.len();
            spans.push((start, end));
            after = end;
        }
    }
    spans
}

/// A character that joins a word: a name next to one is part of a longer
/// word (`max_fps`, `Ray-traced`), not the name.
fn joins(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

/// Where `name` is written as a word of its own, in any case.
fn word_spans(text: &str, name: &str) -> Vec<(usize, usize)> {
    let name = name.trim();
    let mut spans = Vec::new();
    let mut after = 0;
    for (start, _) in text.char_indices() {
        if start < after || text[..start].ends_with(joins) {
            continue;
        }
        if let Some(len) = component_end(&text[start..], name)
            && !text[start + len..].starts_with(joins)
        {
            spans.push((start, start + len));
            after = start + len;
        }
    }
    spans
}

/// A character of a token's body.
fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Where GitHub tokens are written (a prefix of [`TOKEN_PREFIXES`] and a
/// body of [`TOKEN_BODY`] characters or more), and the value after
/// `Bearer ` in an authorization header, whatever it is.
fn token_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut after = 0;
    for (start, _) in text.char_indices() {
        if start < after || text[..start].ends_with(token_char) {
            continue;
        }
        let rest = &text[start..];
        let Some(prefix) = TOKEN_PREFIXES.iter().find(|p| rest.starts_with(*p)) else { continue };
        let body = rest[prefix.len()..].len() - rest[prefix.len()..].trim_start_matches(token_char).len();
        if body >= TOKEN_BODY {
            let end = start + prefix.len() + body;
            spans.push((start, end));
            after = end;
        }
    }
    let lower = text.to_ascii_lowercase();
    for (at, word) in lower.match_indices("bearer ") {
        if text[..at].ends_with(token_char) {
            continue;
        }
        let start = at + word.len();
        let rest = &text[start..];
        let len = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~' | '+' | '/' | '='))
                .len();
        if len >= SHORTEST_SECRET && !spans.iter().any(|&(s, e)| s < start + len && start < e) {
            spans.push((start, start + len));
        }
    }
    spans.sort_unstable();
    spans
}

/// The four parts of an IPv4 address at the start of `text`, and where it
/// ends; none when it is not one (a part over 255 or of more than three
/// digits, or more parts after: `1.2.3.4.5`).
fn ipv4_at(text: &str) -> Option<([u8; 4], usize)> {
    let b = text.as_bytes();
    let mut at = 0;
    let mut parts = [0u8; 4];
    for (n, part) in parts.iter_mut().enumerate() {
        if n > 0 {
            if b.get(at) != Some(&b'.') {
                return None;
            }
            at += 1;
        }
        let digits = b[at..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 3 {
            return None;
        }
        *part = text[at..at + digits].parse().ok()?;
        at += digits;
    }
    // A longer number or name goes on: not an address.
    let next = text[at..].chars().next();
    let dotted_on = text[at..].starts_with('.') && text[at + 1..].starts_with(|c: char| c.is_ascii_digit());
    if next.is_some_and(|c| c.is_alphanumeric() || c == '_') || dotted_on {
        return None;
    }
    Some((parts, at))
}

/// Where IPv4 addresses are written, but for the loopback ones and
/// `0.0.0.0`, which say nothing of the PC.
fn ipv4_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut after = 0;
    for (start, c) in text.char_indices() {
        if start < after || !c.is_ascii_digit() {
            continue;
        }
        if text[..start].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.')) {
            continue;
        }
        if let Some((parts, len)) = ipv4_at(&text[start..]) {
            after = start + len;
            if parts[0] != 127 && parts != [0, 0, 0, 0] {
                spans.push((start, start + len));
            }
        }
    }
    spans
}

/// Whether `run` (hex digits and colons only) is an IPv6 address or a MAC
/// address written with colons: eight groups, or fewer around one `::`
/// with a digit in it (`a::b` is more likely a name's path), or six
/// groups of two. A clock (`20:15:02`) is neither.
fn colon_address(run: &str) -> bool {
    if matches!(run, "::" | "::1") {
        return false;
    }
    let groups: Vec<&str> = run.split(':').collect();
    if groups.iter().any(|g| g.len() > 4) {
        return false;
    }
    let squeezed = run.matches("::").count();
    match squeezed {
        0 => {
            let full = groups.len() == 8 && groups.iter().all(|g| !g.is_empty());
            let mac = groups.len() == 6 && groups.iter().all(|g| g.len() == 2);
            full || mac
        }
        1 => {
            // `:::` is no address; one `::` and fewer than eight groups.
            !run.contains(":::")
                && groups.len() <= 9
                && run.bytes().any(|b| b.is_ascii_digit())
                && groups.iter().filter(|g| !g.is_empty()).count() < 8
        }
        _ => false,
    }
}

/// Where IPv6 addresses (with a `%zone` after) and MAC addresses written
/// with colons are.
fn ipv6_spans(text: &str) -> Vec<(usize, usize)> {
    let part = |c: char| c.is_ascii_hexdigit() || c == ':';
    let mut spans = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let Some(skip) = rest.find(part) else { break };
        let mut start = at + skip;
        let len = text[start..].len() - text[start..].trim_start_matches(part).len();
        let mut end = start + len;
        at = end;
        let joined = |c: char| c.is_alphanumeric() || c == '_';
        if text[end..].starts_with(joined) {
            continue;
        }
        // A colon after a label (`ip:fe80::1`) or at a sentence's end is
        // not the address's own.
        if text[start..end].starts_with(':') && !text[start..end].starts_with("::") {
            start += 1;
        } else if text[..start].ends_with(joined) {
            continue;
        }
        if text[start..end].ends_with(':') && !text[start..end].ends_with("::") {
            end -= 1;
        }
        if start < end && colon_address(&text[start..end]) {
            let mut stop = end;
            if let Some(zone) = text[stop..].strip_prefix('%') {
                let n = zone.len() - zone.trim_start_matches(|c: char| c.is_ascii_alphanumeric()).len();
                if n > 0 {
                    stop += 1 + n;
                }
            }
            spans.push((start, stop));
            at = stop;
        }
    }
    spans
}

/// Where MAC addresses written with dashes are (`00-1A-2B-3C-4D-5E`, as
/// Windows' `ipconfig /all` writes them).
fn mac_dash_spans(text: &str) -> Vec<(usize, usize)> {
    const LEN: usize = 17;
    let mut spans = Vec::new();
    let mut after = 0;
    for (start, _) in text.char_indices() {
        if start < after || text[..start].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_')) {
            continue;
        }
        let Some(cand) = text.get(start..start + LEN) else { continue };
        let fits = cand.bytes().enumerate().all(|(i, b)| if i % 3 == 2 { b == b'-' } else { b.is_ascii_hexdigit() });
        if fits && !text[start + LEN..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_')) {
            spans.push((start, start + LEN));
            after = start + LEN;
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PC whose every detail is in the test's text.
    fn pc() -> Private {
        Private {
            folders: vec![
                (r"C:\Users\Alex Smith".into(), USER_FOLDER),
                (r"D:\Program Files (x86)\Steam\steamapps\common\The Game\Content".into(), GAME_FOLDER),
                (r"C:\Users\Alex Smith\Desktop\Vice Larp".into(), LARP_FOLDER),
            ],
            user: Some("Alex Smith".into()),
            computer: Some("DESKTOP-AB12CD3".into()),
        }
    }

    #[test]
    fn folders_with_spaces_in_either_separator_and_any_case_are_named() {
        let p = pc();
        for (input, expected) in [
            (
                r"game: D:\Program Files (x86)\Steam\steamapps\common\The Game\Content\game.exe",
                r"game: <game folder>\game.exe",
            ),
            (
                "game: d:/program files (x86)/STEAM/steamapps/Common/the game/content/game.exe",
                "game: <game folder>/game.exe",
            ),
            (
                r"mixed D:\Program Files (x86)/Steam\steamapps/common\The Game/Content",
                "mixed <game folder>",
            ),
            (
                r#"{"dir":"D:\\Program Files (x86)\\Steam\\steamapps\\common\\The Game\\Content\\x"}"#,
                r#"{"dir":"<game folder>\\x"}"#,
            ),
            (
                r"log: C:\Users\Alex Smith\Desktop\Vice Larp\logs\play.log",
                r"log: <larp folder>\logs\play.log",
            ),
            (r"cache in C:\Users\alex smith\AppData\Local", r"cache in <user folder>\AppData\Local"),
            (r#"path="C:\Users\Alex Smith""#, r#"path="<user folder>""#),
            ("Larp is in C:/Users/Alex Smith/Desktop/Vice Larp.", "Larp is in <larp folder>."),
        ] {
            assert_eq!(strip(input, &p), expected, "{input}");
        }
    }

    #[test]
    fn a_folder_that_only_starts_alike_is_left_alone() {
        let p = Private {
            folders: vec![(r"D:\Games\The Game".into(), GAME_FOLDER)],
            ..Private::default()
        };
        for input in [
            r"D:\Games\The Game2\x",
            r"D:\Games\The Game.bak",
            r"D:\Games\The Gamer",
            r"XD:\Games\The Game",
            r"D:\Games",
            "D: is full",
        ] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
        assert_eq!(strip(r"D:\Games\The Game (copy)", &p), "<game folder> (copy)");
        assert_eq!(strip(r"at D:\Games\The Game: missing", &p), "at <game folder>: missing");
    }

    #[test]
    fn a_drive_alone_is_not_a_folder_to_take_out() {
        let p = Private {
            folders: vec![(r"D:\".into(), GAME_FOLDER)],
            ..Private::default()
        };
        assert_eq!(strip(r"D:\Games and D:\", &p), r"D:\Games and D:\");
    }

    #[test]
    fn the_user_name_goes_as_a_word_and_stays_inside_other_words() {
        let p = Private {
            user: Some("Ray".into()),
            ..Private::default()
        };
        assert_eq!(strip("Ray played; ray, RAY.", &p), "<user> played; <user>, <user>.");
        for input in [
            "DirectX Raytracing",
            "array of rays",
            "Ray-traced shadows",
            "ray_query",
            "Xray",
            "Ray2",
        ] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
        let p = Private {
            user: Some("max".into()),
            ..Private::default()
        };
        assert_eq!(strip("max_fps=120 maximum Max", &p), "max_fps=120 maximum <user>");
    }

    #[test]
    fn a_name_of_two_words_and_other_letters_is_found_in_any_case() {
        let p = Private {
            user: Some("Jörg Müller".into()),
            ..Private::default()
        };
        assert_eq!(strip("by JÖRG MÜLLER and jörg müller", &p), "by <user> and <user>");
        assert_eq!(strip("Jörg alone stays", &p), "Jörg alone stays");
    }

    #[test]
    fn short_and_shared_account_names_leave_the_text_but_not_their_paths() {
        for name in ["Al", "User", "Admin", "PUBLIC"] {
            let p = Private {
                user: Some(name.into()),
                ..Private::default()
            };
            let text = format!("{name} rights, Al and user");
            assert_eq!(strip(&text, &p), text, "{name}");
            assert_eq!(strip(&format!(r"C:\Users\{name}\x"), &p), r"C:\Users\<user>\x", "{name}");
        }
    }

    #[test]
    fn any_profile_path_loses_its_name() {
        let p = Private::default();
        for (input, expected) in [
            (r"D:\uSeRs\Example Name\logs", r"D:\uSeRs\<user>\logs"),
            ("Z:/home/someone/.local", "Z:/home/<user>/.local"),
            (r"C:\Users\Example Name: access denied", r"C:\Users\<user>: access denied"),
            (r"C:\\Users\\Example\\file", r"C:\\Users\\<user>\\file"),
        ] {
            assert_eq!(strip(input, &p), expected, "{input}");
        }
        for input in ["data/users/mesh", "https://users/example", r"D:\UsersBackup\file"] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
    }

    #[test]
    fn e_mail_addresses_go() {
        let p = Private::default();
        for (input, expected) in [
            ("mail me: Jane.Doe+larp@mail.example.com.", "mail me: <e-mail>."),
            ("<a@b.co>", "<<e-mail>>"),
            ("gpu            name@example.com", "gpu            <e-mail>"),
            ("two: a@x.org, b@y.net", "two: <e-mail>, <e-mail>"),
            ("jörg@beispiel.de", "<e-mail>"),
        ] {
            assert_eq!(strip(input, &p), expected, "{input}");
        }
        for input in ["@everyone", "user@host", "a@b.c", "v1.0@4.0.2", "x @ y.com", "@x.com"] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
    }

    #[test]
    fn the_computer_name_goes_as_a_word() {
        let p = pc();
        assert_eq!(strip("on DESKTOP-AB12CD3 today", &p), "on <computer> today");
        assert_eq!(strip(r"\\desktop-ab12cd3\share", &p), r"\\<computer>\share");
        assert_eq!(strip("XDESKTOP-AB12CD3", &p), "XDESKTOP-AB12CD3");
    }

    #[test]
    fn every_detail_of_a_line_goes_and_nothing_else() {
        let p = pc();
        let line = r"Alex Smith on DESKTOP-AB12CD3 (alex.smith@example.com) ran C:\Users\Alex Smith\Desktop\Vice Larp\bin\larp.exe on D:\Program Files (x86)\Steam\steamapps\common\The Game\Content with ray tracing on";
        assert_eq!(
            strip(line, &p),
            r"<user> on <computer> (<e-mail>) ran <larp folder>\bin\larp.exe on <game folder> with ray tracing on"
        );
    }

    #[test]
    fn a_stripped_text_strips_to_itself() {
        let p = pc();
        let once = strip(
            r"Alex Smith C:\Users\Alex Smith\x a@b.co D:\Program Files (x86)\Steam\steamapps\common\The Game\Content",
            &p,
        );
        assert_eq!(strip(&once, &p), once);
        // A name that is a word of a placeholder does not eat it.
        let p = Private {
            user: Some("folder".into()),
            computer: Some("game".into()),
            ..Private::default()
        };
        let text = "<user folder> <game folder> <larp folder> folder game";
        assert_eq!(strip(text, &p), "<user folder> <game folder> <larp folder> <user> <computer>");
    }

    #[test]
    fn the_pcs_own_details_are_read_from_its_folders() {
        let dir = std::env::temp_dir().join(format!("larp-testpc-strip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = Private::of_this_pc(r"  D:\Games\The Game\  ", &dir);
        assert!(p.folders.iter().any(|(f, w)| f == r"D:\Games\The Game" && *w == GAME_FOLDER), "{p:?}");
        assert!(p.folders.iter().any(|(f, w)| Path::new(f) == dir && *w == LARP_FOLDER), "{p:?}");
        let _ = std::fs::remove_dir_all(&dir);
        // No game folder: none to take out.
        let p = Private::of_this_pc("", Path::new("/nowhere/larp"));
        assert!(!p.folders.iter().any(|(_, w)| *w == GAME_FOLDER));
    }

    /// Tokens as tests write them: built at run time, so no file holds one
    /// a scanner could take for a real token.
    fn fake_token(prefix: &str, body: usize) -> String {
        let chars = "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8S9t0U1v2W3x4Y5z6";
        format!("{prefix}{}", chars.chars().cycle().take(body).collect::<String>())
    }

    #[test]
    fn every_form_of_github_token_goes() {
        let p = Private::default();
        for prefix in TOKEN_PREFIXES {
            let token = fake_token(prefix, 40);
            for (input, expected) in [
                (format!("GH_TOKEN={token}"), "GH_TOKEN=<token>".to_owned()),
                (format!("\"{token}\","), "\"<token>\",".to_owned()),
                (format!("https://x-access-token:{token}@github.com/a/b"), "https://x-access-token:<token>@github.com/a/b".to_owned()),
                (format!("[launcher] LARP_X={token} rest"), "[launcher] LARP_X=<token> rest".to_owned()),
            ] {
                assert_eq!(strip(&input, &p), expected, "{input}");
            }
        }
        // Fine-grained tokens have an underscore inside their body.
        let fine = format!("{}_{}", fake_token("github_pat_", 22), fake_token("", 59));
        assert_eq!(strip(&format!("token {fine} end"), &p), "token <token> end");
        // A bearer header's value, whatever its form.
        assert_eq!(
            strip("Authorization: Bearer abc.DEF-123_xyz~+/= next", &p),
            "Authorization: Bearer <token> next"
        );
        assert_eq!(strip("authorization: bearer 0123456789", &p), "authorization: bearer <token>");
        // Decoys: a prefix alone, a short body, a prefix inside a word, a
        // short bearer value.
        for input in ["ghp_", "ghp_short", "the ghp_ prefix", "xghp_A1b2C3d4E5f6G7h8I9j0K1", "github_pat_", "Bearer abc", "unbearer 0123456789"] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
    }

    #[test]
    fn a_named_secret_goes_wherever_it_is_and_only_when_named() {
        let p = Private::default();
        let secret = "Not-A-Pattern-But-Secret.42";
        let text = format!("one {secret} two{secret}three");
        assert_eq!(strip_secrets(&text, &p, &[secret]), "one <token> two<token>three");
        // Not named: left (it matches no pattern).
        assert_eq!(strip(&text, &p), text);
        // Too short to name: ordinary words stay.
        assert_eq!(strip_secrets("a short word", &p, &["short"]), "a short word");
        // Named before a folder or address can split it.
        let p = Private { folders: vec![(r"C:\Games\Larp".into(), LARP_FOLDER)], ..Private::default() };
        let inside = r"C:\Games\Larp-10.1.2.3-key";
        assert_eq!(strip_secrets(&format!("x {inside} y"), &p, &[inside]), "x <token> y");
    }

    #[test]
    fn ip_addresses_go_and_versions_of_large_parts_stay() {
        let p = Private::default();
        for (input, expected) in [
            ("phone map at http://192.168.1.23:8080/map", "phone map at http://<network address>:8080/map"),
            ("lan 10.0.0.5, gateway 10.0.0.1.", "lan <network address>, gateway <network address>."),
            ("(172.16.254.1)", "(<network address>)"),
            ("[fe80::1c2b:3a4d:5e6f:7a8b%12]:8080", "[<network address>]:8080"),
            ("v6 2001:db8:0:0:0:ff00:42:8329 up", "v6 <network address> up"),
            ("ip:2001:db8::1", "ip:<network address>"),
            ("Physical address: 00:1a:2b:3c:4d:5e", "Physical address: <network address>"),
            ("Physical Address. . . : 00-1A-2B-3C-4D-5E", "Physical Address. . . : <network address>"),
        ] {
            assert_eq!(strip(input, &p), expected, "{input}");
        }
        for input in [
            "listening on 127.0.0.1:8080 and 0.0.0.0",
            "driver 32.0.21001.9005",
            "Windows 10.0 build 26100.2605",
            "FSR 4.0.2",
            "1.2.3.4.5",
            "256.1.1.1",
            "v1.2.3.4x",
            "at 20:15:02 on 2026-12-14T20:15:02Z",
            "larp_core::hitches::parse and std::vector and Cause::ShaderCompile",
            "loopback ::1",
            "id 123e4567-e89b-12d3-a456-426614174000",
            "sha 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "0x887A0005",
        ] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
    }

    #[test]
    fn profile_paths_lose_their_name_on_any_drive_and_in_any_form() {
        let p = Private::default();
        for (input, expected) in [
            (r"E:\Users\Sam\Desktop", r"E:\Users\<user>\Desktop"),
            (r"\\?\C:\Users\Sam\AppData", r"\\?\C:\Users\<user>\AppData"),
            ("file:///C:/Users/Sam/x.txt", "file:///C:/Users/<user>/x.txt"),
            ("/mnt/c/Users/Sam/x", "/mnt/c/Users/<user>/x"),
            ("/c/Users/Sam/x", "/c/Users/<user>/x"),
            ("/var/home/sam/.local/share", "/var/home/<user>/.local/share"),
            (r"C:\Documents and Settings\Sam\x", r"C:\Documents and Settings\<user>\x"),
            (r"\\DESKTOP-TEST\Users\Sam\share", r"\\DESKTOP-TEST\Users\<user>\share"),
            ("/Users/sam/Library/Logs", "/Users/<user>/Library/Logs"),
            (r"Z:\home\sam\Games", r"Z:\home\<user>\Games"),
        ] {
            assert_eq!(strip(input, &p), expected, "{input}");
        }
        for input in ["https://github.com/users/sam", "data/users/mesh", "x/var/home/sam", "game/c2/Users/Sam"] {
            assert_eq!(strip(input, &p), input, "{input}");
        }
    }

    #[test]
    fn everything_stripped_strips_to_itself_with_the_new_words() {
        let p = Private {
            folders: vec![(r"C:\Users\Sam".into(), USER_FOLDER)],
            user: Some("Sam".into()),
            computer: Some("DESKTOP-TEST".into()),
        };
        let token = fake_token("ghp_", 36);
        let text = format!(
            "Sam on DESKTOP-TEST sam@example.com {token} 192.168.0.7 fe80::1 C:\\Users\\Sam\\x D:\\Users\\Other\\y Bearer {token}"
        );
        let once = strip_secrets(&text, &p, &[&token]);
        assert!(!once.contains("Sam") && !once.contains("192.168") && !once.contains(&token) && !once.contains("Other"), "{once}");
        assert_eq!(strip_secrets(&once, &p, &[&token]), once);
        assert_eq!(strip(&once, &p), once);
        // A name that is a word of a new placeholder does not eat it.
        let p = Private { user: Some("network".into()), computer: Some("token".into()), ..Private::default() };
        assert_eq!(strip("<network address> <token> network token", &p), "<network address> <token> <user> <computer>");
    }
}
