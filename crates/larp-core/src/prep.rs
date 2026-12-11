//! `larp prep`'s words with the launcher: the identity a prepared cache is
//! for, the stamp a finished prep leaves in the cache's root, and the lines
//! it prints while it works.
//!
//! Standard library only: the launcher, which does not depend on this
//! crate, takes this file in as a module of its own (`#[path]`), so both
//! sides read and write one format.

use std::path::Path;

/// The stamp's file, in the cache's root (`LARP_CACHE_DIR`).
pub const STAMP_FILE: &str = "prep-stamp.txt";

/// The stamp's first line; a file without it is no stamp of this format.
const STAMP_HEAD: &str = "larp prep stamp 1";

/// Every line `larp prep` prints for the launcher starts with this.
pub const PREFIX: &str = "prep: ";

/// `larp prep`'s exit code when it was cancelled. Not 3, which is also what
/// an abort ends a process with on Windows, nor 1 or 2 (an error, a wrong
/// argument).
pub const CANCELLED_EXIT: i32 = 75;

/// What a prepared cache is for. Two identities that differ in any part
/// mean the cache needs preparing again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Identity {
    /// What the translation cache's entries are made with: the translator's
    /// sources and the settings a translation reads (64 hex digits).
    pub translator: String,
    /// `larp.exe` itself and the shader replacements (64 hex digits).
    pub build: String,
    /// The pipeline blobs' folder for this card, driver and capture mode
    /// (`blobs-windows-v1-<adapter>-<driver>-<mode>` on Windows), `none`
    /// when the blobs are not kept on disk.
    pub card: String,
    /// Where the pipelines are kept: 16 hex digits of the folder's hash.
    pub place: String,
    /// The card in words as larp's `gpu` line names it; may be empty. Not
    /// compared: [`Identity::card`] is.
    pub gpu: String,
}

impl Identity {
    /// The line `larp prep --identity` prints.
    pub fn line(&self) -> String {
        format!(
            "{PREFIX}identity translator={} build={} card={} place={} gpu={}",
            self.translator,
            self.build,
            self.card,
            self.place,
            one_line(&self.gpu)
        )
    }

    /// Whether every compared part is well formed.
    pub fn valid(&self) -> bool {
        is_hex(&self.translator, 64)
            && is_hex(&self.build, 64)
            && is_hex(&self.place, 16)
            && !self.card.is_empty()
            && !self.card.contains(char::is_whitespace)
    }

    /// The `key=value` parts after `identity ` (or a stamp's lines), `None`
    /// when a compared part is missing or malformed.
    fn from_pairs<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> Option<Identity> {
        let mut id = Identity::default();
        for (key, value) in pairs {
            let value = value.trim();
            match key.trim() {
                "translator" => id.translator = value.to_owned(),
                "build" => id.build = value.to_owned(),
                "card" => id.card = value.to_owned(),
                "place" => id.place = value.to_owned(),
                "gpu" => id.gpu = value.to_owned(),
                _ => {}
            }
        }
        id.valid().then_some(id)
    }
}

/// What a finished prep leaves in the cache's root ([`STAMP_FILE`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp {
    pub identity: Identity,
    /// When it finished, in seconds since 1970.
    pub finished: u64,
    /// Shader translations in the cache for the listed programs.
    pub translations: u64,
    /// Pipelines made or found with their blob.
    pub pipelines: u64,
}

impl Stamp {
    /// The file's text.
    pub fn text(&self) -> String {
        let id = &self.identity;
        format!(
            "{STAMP_HEAD}\ntranslator={}\nbuild={}\ncard={}\nplace={}\ngpu={}\nfinished={}\ntranslations={}\npipelines={}\n",
            id.translator,
            id.build,
            id.card,
            id.place,
            one_line(&id.gpu),
            self.finished,
            self.translations,
            self.pipelines
        )
    }

    /// A stamp from its file's text; `None` for anything else: another
    /// format, a torn or edited file.
    pub fn parse(text: &str) -> Option<Stamp> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next()? != STAMP_HEAD {
            return None;
        }
        let pairs: Vec<(&str, &str)> = lines.filter_map(|l| l.split_once('=')).collect();
        let identity = Identity::from_pairs(pairs.iter().copied())?;
        let number = |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(k, _)| k.trim() == name)
                .and_then(|(_, v)| v.trim().parse::<u64>().ok())
        };
        Some(Stamp {
            identity,
            // A stamp is written whole, after the work: one with no time is torn.
            finished: number("finished")?,
            translations: number("translations").unwrap_or(0),
            pipelines: number("pipelines").unwrap_or(0),
        })
    }
}

/// What reading the stamp in a cache's root found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// No stamp: never prepared (or prepared before stamps were written).
    Missing,
    /// A file that is no stamp of this format.
    Damaged,
    Stamp(Stamp),
}

/// Reads the stamp in `cache_root`. Never fails: an unreadable file is
/// [`Found::Damaged`].
pub fn read_stamp(cache_root: &Path) -> Found {
    match std::fs::read(cache_root.join(STAMP_FILE)) {
        Ok(bytes) => match std::str::from_utf8(&bytes).ok().and_then(Stamp::parse) {
            Some(stamp) => Found::Stamp(stamp),
            None => Found::Damaged,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Found::Missing,
        Err(_) => Found::Damaged,
    }
}

/// Writes `stamp` into `cache_root`: to a temporary name beside it, synced,
/// then renamed over the old one, so a reader finds the old stamp or the
/// new one, never a part.
pub fn write_stamp(cache_root: &Path, stamp: &Stamp) -> std::io::Result<()> {
    use std::io::Write;
    let path = cache_root.join(STAMP_FILE);
    let tmp = cache_root.join(format!("prep-stamp.{}.tmp", std::process::id()));
    let written = std::fs::File::create(&tmp).and_then(|mut file| {
        file.write_all(stamp.text().as_bytes())?;
        file.sync_all()
    });
    let published = written.and_then(|()| std::fs::rename(&tmp, &path));
    if published.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    published
}

/// Why a cache needs preparing again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Another larp: its translator or the executable changed.
    Version,
    /// The same card under another driver.
    Driver,
    /// Another card (or blobs kept where there were none, or none now).
    Card,
    /// The pipelines are kept in another folder, or captured another way.
    Place,
    /// The stamp is unreadable.
    Damaged,
}

/// Whether the cache is ready for this build and this card's driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    Ready,
    Never,
    Stale(Vec<Why>),
}

impl Need {
    /// Whether a prep is wanted.
    pub fn wanted(&self) -> bool {
        !matches!(self, Need::Ready)
    }

    /// The Shaders card's line for it.
    pub fn text(&self) -> String {
        match self {
            Need::Ready => "Ready for this build and driver".to_owned(),
            Need::Never => "Never prepared".to_owned(),
            Need::Stale(why) => format!("Needs preparing ({})", reasons(why)),
        }
    }
}

/// `why` in words: "new version and driver".
pub fn reasons(why: &[Why]) -> String {
    let mut news = Vec::new();
    let mut other = Vec::new();
    for w in why {
        match w {
            Why::Version => news.push("version"),
            Why::Driver => news.push("driver"),
            Why::Card => news.push("graphics card"),
            Why::Place => other.push("pipelines folder or settings changed"),
            Why::Damaged => other.push("its record is unreadable"),
        }
    }
    let mut parts = Vec::new();
    if !news.is_empty() {
        parts.push(format!("new {}", join_and(&news)));
    }
    parts.extend(other.into_iter().map(str::to_owned));
    if parts.is_empty() { "unknown".to_owned() } else { parts.join("; ") }
}

fn join_and(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// What `found` in the cache means for a cache of identity `now`.
pub fn need(found: &Found, now: &Identity) -> Need {
    let stamp = match found {
        Found::Missing => return Need::Never,
        Found::Damaged => return Need::Stale(vec![Why::Damaged]),
        Found::Stamp(stamp) => stamp,
    };
    let then = &stamp.identity;
    let mut why = Vec::new();
    if then.translator != now.translator || then.build != now.build {
        why.push(Why::Version);
    }
    if then.card != now.card {
        why.push(match (Card::parse(&then.card), Card::parse(&now.card)) {
            (Some(a), Some(b)) if a.adapter == b.adapter && a.mode == b.mode => Why::Driver,
            (Some(a), Some(b)) if a.adapter == b.adapter && a.driver == b.driver => Why::Place,
            _ => Why::Card,
        });
    }
    if then.place != now.place && !why.contains(&Why::Place) {
        why.push(Why::Place);
    }
    if why.is_empty() { Need::Ready } else { Need::Stale(why) }
}

/// A native Windows blob folder's name in parts:
/// `blobs-windows-v1-<adapter: 64 hex>-<driver: 16 hex>-<plain|pix>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Card<'a> {
    pub adapter: &'a str,
    pub driver: u64,
    pub mode: &'a str,
}

impl<'a> Card<'a> {
    pub fn parse(name: &'a str) -> Option<Card<'a>> {
        let rest = name.strip_prefix("blobs-windows-v1-")?;
        let mut parts = rest.split('-');
        let (adapter, driver, mode) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || !is_hex(adapter, 64) || !is_hex(driver, 16) || !matches!(mode, "plain" | "pix") {
            return None;
        }
        Some(Card { adapter, driver: u64::from_str_radix(driver, 16).ok()?, mode })
    }

    /// The driver's version as Windows shows it: `a.b.c.d`.
    pub fn driver_text(&self) -> String {
        let d = self.driver;
        format!("{}.{}.{}.{}", d >> 48, (d >> 32) & 0xffff, (d >> 16) & 0xffff, d & 0xffff)
    }
}

/// The steps of a prep, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Reading the game's files for shaders (no list of earlier runs).
    Scan,
    /// Translating the shaders into the translation cache.
    Translate,
    /// Making the pipelines earlier runs created, for their blobs.
    Pipelines,
    /// AMD: those created next to drawn ones, for the driver's own cache.
    Fill,
    /// Waiting for the blobs and the manifest to reach the disk.
    Write,
}

impl Stage {
    pub const ALL: [Stage; 5] = [Stage::Scan, Stage::Translate, Stage::Pipelines, Stage::Fill, Stage::Write];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Scan => "scan",
            Stage::Translate => "translate",
            Stage::Pipelines => "pipelines",
            Stage::Fill => "fill",
            Stage::Write => "write",
        }
    }

    pub fn parse(name: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The launcher's words for it.
    pub fn label(self) -> &'static str {
        match self {
            Stage::Scan => "Reading the game's files for shaders",
            Stage::Translate => "Translating shaders",
            Stage::Pipelines => "Building pipelines",
            Stage::Fill => "Warming the driver's cache",
            Stage::Write => "Writing to disk",
        }
    }
}

/// The progress line for `stage`.
pub fn stage_line(stage: Stage, done: u64, total: u64) -> String {
    format!("{PREFIX}stage={} done={done} total={total}", stage.name())
}

/// A line `larp prep` printed, as the launcher reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Identity(Identity),
    Stage { stage: Stage, done: u64, total: u64 },
    /// The summary: `key=value` pairs in the order printed.
    Done(Vec<(String, String)>),
    /// Something prep could not do, and why.
    Left(String),
    Note(String),
    Cancelled,
    Error(String),
}

/// `line` if it is one of prep's ([`PREFIX`]); `None` for any other line
/// (larp's own output) and for a prep line that does not parse.
pub fn parse_line(line: &str) -> Option<Line> {
    let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let rest = line.strip_prefix(PREFIX)?;
    let (word, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let tail = tail.trim();
    match word {
        "identity" => Identity::from_pairs(identity_pairs(tail)).map(Line::Identity),
        "done" => Some(Line::Done(pairs(tail).map(|(k, v)| (k.to_owned(), v.to_owned())).collect())),
        "left" if !tail.is_empty() => Some(Line::Left(tail.to_owned())),
        "note" if !tail.is_empty() => Some(Line::Note(tail.to_owned())),
        "cancelled" => Some(Line::Cancelled),
        "error" => Some(Line::Error(if tail.is_empty() { "unknown".to_owned() } else { tail.to_owned() })),
        _ if word.starts_with("stage=") => {
            let mut stage = None;
            let (mut done, mut total) = (None, None);
            for (k, v) in pairs(rest) {
                match k {
                    "stage" => stage = Stage::parse(v),
                    "done" => done = v.parse::<u64>().ok(),
                    "total" => total = v.parse::<u64>().ok(),
                    _ => {}
                }
            }
            let (stage, done, total) = (stage?, done?, total?);
            Some(Line::Stage { stage, done: done.min(total), total })
        }
        _ => None,
    }
}

/// The value of `key` in a [`Line::Done`]'s pairs.
pub fn value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// `a=1 b=2` as pairs; words without `=` are passed over.
fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split_whitespace().filter_map(|w| w.split_once('='))
}

/// An identity line's pairs: `gpu=` takes the rest of the line (the card's
/// name has spaces), and comes last.
fn identity_pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let (head, gpu) = match text.find(" gpu=").or_else(|| text.starts_with("gpu=").then_some(0)) {
        Some(at) => {
            let start = if at == 0 { 4 } else { at + 5 };
            (&text[..at], Some(("gpu", &text[start..])))
        }
        None => (text, None),
    };
    pairs(head).chain(gpu)
}

/// `text` on one line: a line break would end a stamp's value or a line.
fn one_line(text: &str) -> String {
    text.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> Identity {
        Identity {
            translator: "a".repeat(64),
            build: "b".repeat(64),
            card: format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 0x0020_0000_0010_0001u64),
            place: "0123456789abcdef".into(),
            gpu: "AMD Radeon RX 9070 (vendor 0x1002, device 0x7550), driver 32.0.21001.9024".into(),
        }
    }

    fn stamp(identity: Identity) -> Stamp {
        Stamp { identity, finished: 1_765_400_000, translations: 41_000, pipelines: 12_000 }
    }

    #[test]
    fn a_stamp_reads_back_as_written() {
        let s = stamp(id());
        assert_eq!(Stamp::parse(&s.text()), Some(s.clone()));
        // Windows line ends, as an editor may leave them.
        assert_eq!(Stamp::parse(&s.text().replace('\n', "\r\n")), Some(s));
    }

    #[test]
    fn malformed_stamps_are_no_stamps() {
        let good = stamp(id()).text();
        let cases = [
            String::new(),
            "\0\0\0\0".to_owned(),
            "larp prep stamp 2\n".to_owned() + &good.lines().skip(1).collect::<Vec<_>>().join("\n"),
            good.replace(&"a".repeat(64), "short"),
            good.replace(&"a".repeat(64), &"A".repeat(64)),
            good.replace("place=0123456789abcdef", "place="),
            good.replace("card=blobs", "card=two words blobs"),
            // Torn before its time was written.
            good.lines().take(6).collect::<Vec<_>>().join("\n"),
            good.replace("finished=1765400000", "finished=soon"),
        ];
        for text in cases {
            assert_eq!(Stamp::parse(&text), None, "{text:?}");
        }
    }

    #[test]
    fn a_stamp_survives_a_name_with_a_line_break() {
        let mut identity = id();
        identity.gpu = "Card\nwith=break".into();
        let s = stamp(identity);
        let back = Stamp::parse(&s.text()).expect("a stamp");
        assert_eq!(back.identity.gpu, "Card with=break");
        assert_eq!(back.identity.card, s.identity.card);
    }

    #[test]
    fn the_stamp_file_is_written_whole_and_read_back() {
        let dir = std::env::temp_dir().join(format!("larp-prep-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_stamp(&dir), Found::Missing);
        std::fs::write(dir.join(STAMP_FILE), b"garbage").unwrap();
        assert_eq!(read_stamp(&dir), Found::Damaged);
        std::fs::write(dir.join(STAMP_FILE), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(read_stamp(&dir), Found::Damaged);
        let s = stamp(id());
        write_stamp(&dir, &s).unwrap();
        assert_eq!(read_stamp(&dir), Found::Stamp(s));
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
        assert_eq!(left, [std::ffi::OsString::from(STAMP_FILE)], "no temporary file is left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_identity_is_ready_and_none_is_never() {
        let now = id();
        assert_eq!(need(&Found::Stamp(stamp(now.clone())), &now), Need::Ready);
        assert_eq!(need(&Found::Missing, &now), Need::Never);
        assert_eq!(need(&Found::Damaged, &now), Need::Stale(vec![Why::Damaged]));
        // The card's name in words is not compared.
        let mut renamed = now.clone();
        renamed.gpu = "another name".into();
        assert_eq!(need(&Found::Stamp(stamp(renamed)), &now), Need::Ready);
    }

    #[test]
    fn a_new_version_driver_or_card_is_told_apart() {
        let now = id();
        let then = |f: &dyn Fn(&mut Identity)| {
            let mut i = now.clone();
            f(&mut i);
            Found::Stamp(stamp(i))
        };
        let card = |adapter: &str, driver: u64, mode: &str| format!("blobs-windows-v1-{}-{driver:016x}-{mode}", adapter.repeat(64));
        assert_eq!(need(&then(&|i| i.translator = "d".repeat(64)), &now), Need::Stale(vec![Why::Version]));
        assert_eq!(need(&then(&|i| i.build = "d".repeat(64)), &now), Need::Stale(vec![Why::Version]));
        assert_eq!(
            need(&then(&|i| i.card = card("c", 0x0020_0000_000f_0001, "plain")), &now),
            Need::Stale(vec![Why::Driver])
        );
        assert_eq!(
            need(&then(&|i| i.card = card("e", 0x0020_0000_0010_0001, "plain")), &now),
            Need::Stale(vec![Why::Card])
        );
        assert_eq!(need(&then(&|i| i.card = "none".into()), &now), Need::Stale(vec![Why::Card]));
        assert_eq!(
            need(&then(&|i| i.card = card("c", 0x0020_0000_0010_0001, "pix")), &now),
            Need::Stale(vec![Why::Place])
        );
        assert_eq!(need(&then(&|i| i.place = "fedcba9876543210".into()), &now), Need::Stale(vec![Why::Place]));
        let both = then(&|i| {
            i.translator = "d".repeat(64);
            i.card = card("c", 1, "plain");
        });
        let n = need(&both, &now);
        assert_eq!(n, Need::Stale(vec![Why::Version, Why::Driver]));
        assert_eq!(n.text(), "Needs preparing (new version and driver)");
        assert!(n.wanted());
        assert!(!Need::Ready.wanted());
        assert_eq!(Need::Never.text(), "Never prepared");
        assert_eq!(Need::Ready.text(), "Ready for this build and driver");
    }

    #[test]
    fn blob_folder_names_parse_and_say_their_driver() {
        let name = format!("blobs-windows-v1-{}-{:016x}-plain", "c".repeat(64), 0x0020_0000_5208_2400u64);
        let card = Card::parse(&name).expect("a native folder");
        assert_eq!(card.driver_text(), "32.0.21000.9216");
        for bad in [
            "blobs",
            "blobs-pix",
            "blobs-0123456789abcdef",
            &name.replace("-plain", "-other"),
            &name.replace("-plain", "-plain-x"),
            &name[..name.len() - 10],
        ] {
            assert_eq!(Card::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn progress_lines_parse() {
        assert_eq!(
            parse_line("prep: stage=translate done=1234 total=56789"),
            Some(Line::Stage { stage: Stage::Translate, done: 1234, total: 56789 })
        );
        assert_eq!(parse_line(&stage_line(Stage::Fill, 3, 9)), Some(Line::Stage { stage: Stage::Fill, done: 3, total: 9 }));
        // A count past its total is held at it.
        assert_eq!(
            parse_line("prep: stage=pipelines done=12 total=10\r"),
            Some(Line::Stage { stage: Stage::Pipelines, done: 10, total: 10 })
        );
        assert_eq!(parse_line("prep: cancelled"), Some(Line::Cancelled));
        assert_eq!(parse_line("prep: left 70000 pipelines no earlier run drew"), Some(Line::Left("70000 pipelines no earlier run drew".into())));
        assert_eq!(parse_line("prep: error no D3D12 device"), Some(Line::Error("no D3D12 device".into())));
        let Some(Line::Done(pairs)) = parse_line("prep: done translations=40 failed=2 seconds=31") else { panic!() };
        assert_eq!(value(&pairs, "failed"), Some("2"));
        assert_eq!(value(&pairs, "missing"), None);
    }

    #[test]
    fn a_cancel_ends_with_a_code_of_its_own() {
        // 0 done, 1 an error, 2 a wrong argument, 3 an abort on Windows, 78 an unsupported card.
        for other in [0, 1, 2, 3, 78] {
            assert_ne!(CANCELLED_EXIT, other);
        }
    }

    #[test]
    fn other_lines_and_broken_prep_lines_are_passed_over() {
        for line in [
            "",
            "gpu            AMD Radeon RX 9070 (vendor 0x1002)",
            "pipelines      kept in D:\\cache",
            "prep:",
            "prep: stage=translate done=1 total=",
            "prep: stage=nothing done=1 total=2",
            "prep: stage=translate done=-1 total=2",
            "prep: stage=translate total=2",
            "prep: identity translator=abc",
            "prep: whatever",
            "prep: left",
        ] {
            assert_eq!(parse_line(line), None, "{line:?}");
        }
    }

    #[test]
    fn the_identity_line_reads_back_with_spaces_in_the_cards_name() {
        let i = id();
        assert_eq!(parse_line(&i.line()), Some(Line::Identity(i.clone())));
        let mut nameless = i.clone();
        nameless.gpu = String::new();
        assert_eq!(parse_line(&nameless.line()), Some(Line::Identity(nameless)));
        let mut none = i;
        none.card = "none".into();
        assert_eq!(parse_line(&none.line()), Some(Line::Identity(none)));
    }
}
