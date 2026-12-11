//! "What's new": the entries of `docs/v2/whats-new.txt` (built in, and
//! shipped as `WHATS-NEW.txt`), which ViceLarp shows in a card the first
//! time a new build starts, and which a newer zip in Downloads carries to
//! say what installing it brings. The card itself is `ui::whatsnew`.

/// This build's own entries.
pub const BUILT_IN: &str = include_str!("../../../docs/v2/whats-new.txt");

/// One build's changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `2026-12-11.1`: a date and a number, so later entries sort after.
    pub id: String,
    pub title: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub kind: Kind,
    pub items: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    New,
    Better,
    Fixed,
    Faster,
}

impl Kind {
    fn from_header(header: &str) -> Option<Kind> {
        match header.trim().to_ascii_lowercase().as_str() {
            "[new]" => Some(Kind::New),
            "[better]" => Some(Kind::Better),
            "[fixed]" => Some(Kind::Fixed),
            "[faster]" => Some(Kind::Faster),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::New => "New",
            Kind::Better => "Better",
            Kind::Fixed => "Fixed",
            Kind::Faster => "Faster",
        }
    }
}

/// The entries of a whats-new text, newest first. Comments (`;`), blank
/// lines and anything it does not know are passed over, so a text written
/// by a newer ViceLarp still reads.
pub fn parse(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    // Under an entry or a section this does not know: its lines are passed
    // over, not added to the one before.
    let (mut skip_entry, mut skip_section) = (false, false);
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with(';') || line.trim().is_empty() {
            continue;
        }
        if let Some(head) = line.strip_prefix("==") {
            let (id, title) = head.split_once('|').unwrap_or((head, ""));
            let id = id.trim();
            skip_entry = !valid_id(id);
            skip_section = false;
            if !skip_entry {
                entries.push(Entry {
                    id: id.to_owned(),
                    title: title.trim().to_owned(),
                    sections: Vec::new(),
                });
            }
            continue;
        }
        let Some(entry) = entries.last_mut().filter(|_| !skip_entry) else { continue };
        if line.starts_with('[') {
            let kind = Kind::from_header(line);
            skip_section = kind.is_none();
            if let Some(kind) = kind {
                entry.sections.push(Section { kind, items: Vec::new() });
            }
            continue;
        }
        if skip_section {
            continue;
        }
        let Some(section) = entry.sections.last_mut() else { continue };
        if let Some(item) = line.strip_prefix("- ") {
            section.items.push(item.trim().to_owned());
        } else if line.starts_with("  ")
            && let Some(last) = section.items.last_mut()
        {
            last.push(' ');
            last.push_str(line.trim());
        }
    }
    entries.retain(|e| e.sections.iter().any(|s| !s.items.is_empty()));
    entries.sort_by(|a, b| order(&b.id).cmp(&order(&a.id)));
    entries.dedup_by(|a, b| a.id == b.id);
    entries
}

/// An id's place in time: its date, then its number as a number, so
/// `2026-12-11.10` comes after `2026-12-11.9` (as text it would not).
fn order(id: &str) -> (&str, u64) {
    let (date, n) = id.split_once('.').unwrap_or((id, "0"));
    (date, n.parse().unwrap_or(0))
}

/// Whether entry `id` is newer than `than` (an id; empty: none).
pub fn is_newer(id: &str, than: &str) -> bool {
    order(id) > order(than)
}

/// `YYYY-MM-DD.N`, digits only.
fn valid_id(id: &str) -> bool {
    let (date, n) = id.split_once('.').unwrap_or((id, "0"));
    let parts: Vec<&str> = date.split('-').collect();
    parts.len() == 3
        && [4, 2, 2].iter().zip(&parts).all(|(&w, p)| p.len() == w && p.bytes().all(|b| b.is_ascii_digit()))
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
}

/// The entries newer than `seen` (an entry's id; empty: none seen, which
/// gives only the newest, not the whole history), newest first.
pub fn newer_than<'a>(entries: &'a [Entry], seen: &str) -> Vec<&'a Entry> {
    if seen.is_empty() {
        return entries.iter().take(1).collect();
    }
    entries.iter().filter(|e| is_newer(&e.id, seen)).collect()
}

/// The newest entry's id.
pub fn newest(entries: &[Entry]) -> Option<&str> {
    entries.first().map(|e| e.id.as_str())
}

/// "11 Dec 2026" from an entry's id.
pub fn date(id: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let date = id.split('.').next().unwrap_or(id);
    let mut parts = date.split('-');
    match (parts.next(), parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next()) {
        (Some(y), Some(m @ 1..=12), Some(d)) => format!("{} {} {y}", d.trim_start_matches('0'), MONTHS[m - 1]),
        _ => id.to_owned(),
    }
}

/// What the card shows when it opens, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Show {
    /// The built-in entries not seen yet.
    WhatsNew,
    Nothing,
}

/// Whether this start shows the card: only for entries not seen yet, and
/// not on a first start (no launcher.ini before), which has its own card
/// and has nothing to compare with; that start counts them as seen.
pub fn at_start(entries: &[Entry], seen: &str, first_start: bool) -> Show {
    if first_start || newest(entries).is_none_or(|n| !is_newer(n, seen)) {
        Show::Nothing
    } else {
        Show::WhatsNew
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
; a comment
== 2026-12-01.1 | Older
[Fixed]
- one fix
== 2026-12-11.2 | Newest
[New]
- a thing that is new and
  carries on here
- another
[Faster]
- quicker
[Unknown]
- skipped with its section
== not-an-id | Broken
[New]
- never shown
== 2026-12-11.1 | Middle
[Better]
- better
";

    #[test]
    fn entries_read_newest_first_with_their_sections() {
        let e = parse(TEXT);
        let ids: Vec<&str> = e.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["2026-12-11.2", "2026-12-11.1", "2026-12-01.1"]);
        assert_eq!(e[0].title, "Newest");
        assert_eq!(e[0].sections[0].kind, Kind::New);
        assert_eq!(e[0].sections[0].items, ["a thing that is new and carries on here", "another"]);
        assert_eq!(e[0].sections[1].kind, Kind::Faster);
        // A section or an entry this does not know is passed over whole,
        // never added to the one before it.
        assert_eq!(e[0].sections.len(), 2);
        assert_eq!(e[0].sections[1].items, ["quicker"]);
        assert!(e.iter().flat_map(|e| &e.sections).flat_map(|s| &s.items).all(|i| !i.contains("never shown")));
        assert_eq!(date(&e[0].id), "11 Dec 2026");
    }

    #[test]
    fn the_tenth_entry_of_a_day_is_newer_than_the_ninth() {
        let text = "== 2026-12-11.9 | Nine\n[New]\n- nine\n== 2026-12-11.10 | Ten\n[New]\n- ten\n== 2026-12-10.12 | Before\n[New]\n- before\n";
        let e = parse(text);
        let ids: Vec<&str> = e.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["2026-12-11.10", "2026-12-11.9", "2026-12-10.12"]);
        assert_eq!(newest(&e), Some("2026-12-11.10"));
        assert!(is_newer("2026-12-11.10", "2026-12-11.9"));
        assert!(!is_newer("2026-12-11.9", "2026-12-11.10"));
        assert!(is_newer("2026-12-11.1", ""));
        let unseen: Vec<&str> = newer_than(&e, "2026-12-11.9").iter().map(|e| e.id.as_str()).collect();
        assert_eq!(unseen, ["2026-12-11.10"]);
        assert_eq!(at_start(&e, "2026-12-11.9", false), Show::WhatsNew);
        assert_eq!(at_start(&e, "2026-12-11.10", false), Show::Nothing);
    }

    #[test]
    fn only_what_was_not_seen_is_shown_and_never_on_a_first_start() {
        let e = parse(TEXT);
        let newer: Vec<&str> = newer_than(&e, "2026-12-01.1").iter().map(|e| e.id.as_str()).collect();
        assert_eq!(newer, ["2026-12-11.2", "2026-12-11.1"]);
        assert_eq!(newer_than(&e, "").len(), 1);
        assert!(newer_than(&e, "2026-12-11.2").is_empty());
        assert_eq!(at_start(&e, "2026-12-01.1", false), Show::WhatsNew);
        assert_eq!(at_start(&e, "", false), Show::WhatsNew);
        assert_eq!(at_start(&e, "2026-12-11.2", false), Show::Nothing);
        assert_eq!(at_start(&e, "", true), Show::Nothing);
        assert_eq!(at_start(&[], "", false), Show::Nothing);
    }

    #[test]
    fn the_built_in_text_has_a_dated_newest_entry_with_something_in_it() {
        let e = parse(BUILT_IN);
        let newest = e.first().expect("an entry");
        assert!(valid_id(&newest.id));
        assert!(!newest.title.is_empty());
        assert!(newest.sections.iter().all(|s| !s.items.is_empty()));
        // Every "- " line of the file was read into an entry.
        let dashes = BUILT_IN.lines().filter(|l| l.starts_with("- ")).count();
        let items: usize = e.iter().flat_map(|e| &e.sections).map(|s| s.items.len()).sum();
        assert_eq!(dashes, items);
    }
}
