//! In-process display language. Protocol text and saved option values are kept in English.

use std::borrow::Cow;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const LANGUAGE: &str = "LARP_LANGUAGE";

struct Catalog {
    tag: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
    messages: &'static [(&'static str, &'static str)],
}

impl Catalog {
    fn message(&self, key: &str) -> Option<&'static str> {
        let index = self.messages.binary_search_by_key(&key, |&(key, _)| key).ok()?;
        Some(self.messages[index].1)
    }
}

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

const UNSET: usize = usize::MAX;
static SELECTED: AtomicUsize = AtomicUsize::new(UNSET);

fn find_index(tag: &str) -> Option<usize> {
    let tag = tag.trim().split(['.', '@']).next().unwrap_or_default();
    let tag = if tag.contains('_') { Cow::Owned(tag.replace('_', "-")) } else { Cow::Borrowed(tag) };
    let mut candidate = tag.as_ref();
    loop {
        if let Some(index) = CATALOGS
            .iter()
            .position(|locale| {
                locale.tag.eq_ignore_ascii_case(candidate)
                    || locale.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(candidate))
            })
        {
            return Some(index);
        }
        (candidate, _) = candidate.rsplit_once('-')?;
    }
}

pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    CATALOGS.iter().map(|locale| (locale.tag, locale.name))
}

pub fn language_tag(tag: &str) -> Option<&'static str> {
    find_index(tag).map(|idx| CATALOGS[idx].tag)
}

pub fn language_name(tag: &str) -> Option<&'static str> {
    find_index(tag).map(|idx| CATALOGS[idx].name)
}

fn select_index<T: AsRef<str>>(
    explicit: Option<&str>,
    env: Option<&str>,
    system: impl IntoIterator<Item = T>,
) -> usize {
    fn non_empty(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|tag| !tag.is_empty())
    }
    let idx = match non_empty(explicit).or_else(|| non_empty(env)) {
        Some(tag) if !tag.eq_ignore_ascii_case("auto") && !tag.eq_ignore_ascii_case("system") => find_index(tag),
        _ => from_system(system),
    };
    idx.unwrap_or(ENGLISH)
}

/// The first of Windows' languages with a catalog, Arabic left out: V2's
/// text turns right to left only when Arabic is picked (in F10, the
/// launcher or `LARP_LANGUAGE`), never by itself; else English.
fn from_system<T: AsRef<str>>(system: impl IntoIterator<Item = T>) -> Option<usize> {
    system.into_iter().filter(|tag| !is_rtl_tag(tag.as_ref())).find_map(|tag| find_index(tag.as_ref()))
}

pub fn initialize(explicit: Option<&str>) {
    let specified = explicit.map(str::trim).filter(|tag| !tag.is_empty());
    let env = specified.is_none().then(|| std::env::var(LANGUAGE).ok()).flatten();
    let system = std::iter::once_with(system_languages).flatten();
    let idx = select_index(specified, env.as_deref(), system);
    SELECTED.store(idx, Ordering::Release);
}

/// Switches the active language at runtime (for example from the F10 settings menu).
/// Passing `None`, `"auto"`, or `"system"` falls back to the OS language.
pub fn set_language(tag: Option<&str>) {
    let idx = match tag.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) if !t.eq_ignore_ascii_case("auto") && !t.eq_ignore_ascii_case("system") => {
            find_index(t).unwrap_or(ENGLISH)
        }
        _ => from_system(system_languages()).unwrap_or(ENGLISH),
    };
    SELECTED.store(idx, Ordering::Release);
}

#[cfg(windows)]
fn system_languages() -> Vec<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, names: *mut u16, size: *mut u32) -> i32;
    }

    const MUI_LANGUAGE_NAME: u32 = 8;
    let (mut count, mut size) = (0, 0);
    // SAFETY: a null buffer queries the required count of UTF-16 units.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut size) } == 0 {
        return Vec::new();
    }
    let mut names = vec![0; size as usize];
    // SAFETY: the UTF-16 output buffer contains size units.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names.as_mut_ptr(), &mut size) } == 0 {
        return Vec::new();
    }
    names
        .split(|&unit| unit == 0)
        .take_while(|tag| !tag.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(not(windows))]
fn system_languages() -> Vec<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|tag| !tag.is_empty()))
        .into_iter()
        .collect()
}

fn current_catalog() -> &'static Catalog {
    let idx = SELECTED.load(Ordering::Acquire);
    if idx < CATALOGS.len() {
        &CATALOGS[idx]
    } else {
        &CATALOGS[ENGLISH]
    }
}

pub fn language() -> &'static str {
    current_catalog().tag
}

pub fn lookup(key: &str) -> Option<&'static str> {
    lookup_in(current_catalog(), key)
}

pub fn text(key: &str) -> &str {
    lookup(key).unwrap_or(key)
}

fn lookup_in(selected: &'static Catalog, key: &str) -> Option<&'static str> {
    selected.message(key).or_else(|| CATALOGS[ENGLISH].message(key))
}

fn format_template(mut message: &str, args: &[&dyn Display]) -> String {
    use std::fmt::Write;

    let mut out = String::with_capacity(message.len());
    while let Some((before, rest)) = message.split_once('{') {
        out.push_str(before);
        if let Some((index, after)) = rest.split_once('}')
            && let Ok(index) = index.parse::<usize>()
            && let Some(value) = args.get(index)
        {
            write!(out, "{value}").unwrap();
            message = after;
        } else {
            out.push('{');
            message = rest;
        }
    }
    out.push_str(message);
    out
}

pub fn format(key: &str, args: &[&dyn Display]) -> String {
    format_template(text(key), args)
}

/// Terminal / overlay column width of a single Unicode scalar value:
/// 2 for CJK / full-width characters, 1 for ASCII and European Latin.
pub fn char_width(c: char) -> usize {
    let cp = c as u32;
    if matches!(
        cp,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3040..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
    ) {
        2
    } else {
        1
    }
}

/// Total overlay column width of `text`.
pub fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// Whether the language `tag` is written right to left (Arabic, and the
/// other scripts of the Arabic and Hebrew blocks, should a catalog of
/// theirs come): its primary subtag, any case, `ar-SA` or `ar_EG.UTF-8`.
pub fn is_rtl_tag(tag: &str) -> bool {
    let primary = tag.trim().split(['-', '_', '.', '@']).next().unwrap_or_default();
    ["ar", "fa", "he", "ur", "ps", "ckb", "yi"]
        .iter()
        .any(|rtl| primary.eq_ignore_ascii_case(rtl))
}

/// Whether the language shown now is written right to left: V2's own text
/// is then laid out from the right and drawn as whole shaped lines.
pub fn is_rtl() -> bool {
    is_rtl_tag(language())
}

/// Whether `c` is a letter of a right-to-left script (Hebrew, Arabic,
/// Syriac, Thaana, N'Ko and their presentation forms).
pub fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// Whether `text` holds any right-to-left letter: a line with one is read
/// from the right (its Latin words and figures keep their own order inside).
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(is_rtl_char)
}

/// Which digits V2's own figures are drawn in, in a right-to-left language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Numerals {
    /// 0-9, as the game and every other language have them.
    #[default]
    Western,
    /// ٠-٩ (U+0660 to U+0669).
    ArabicIndic,
}

impl Numerals {
    /// The value kept in the menu's file and `launcher.ini`.
    pub const fn key(self) -> &'static str {
        match self {
            Numerals::Western => "western",
            Numerals::ArabicIndic => "arabic",
        }
    }

    /// A kept value, any case; none for one that is not.
    pub fn parse(value: &str) -> Option<Numerals> {
        match value.trim().to_ascii_lowercase().as_str() {
            "western" | "latin" | "0-9" => Some(Numerals::Western),
            "arabic" | "arabic-indic" | "eastern" => Some(Numerals::ArabicIndic),
            _ => None,
        }
    }
}

/// `text` with its figures in Arabic-Indic digits (٠-٩): each run of
/// digits 0-9 that is a figure of its own. A run that is part of a Latin
/// name stays as it is, so keys, products and sizes keep their spelling
/// (`F10`, `Ctrl+1`, `DX12`, `2560x1440`, `1440p`, `0x887A0005`): one that
/// touches a Latin letter, or touches one through a single `+ . _ -`.
pub fn arabic_digits(text: &str) -> Cow<'_, str> {
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let letter = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_ascii_alphabetic());
    let joiner = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| matches!(c, '+' | '.' | '_' | '-'));
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let before = start.checked_sub(1);
        let after = Some(i);
        let named = letter(before)
            || letter(after)
            || (joiner(before) && letter(start.checked_sub(2)))
            || (joiner(after) && letter(Some(i + 1)));
        for &c in &chars[start..i] {
            out.push(if named { c } else { char::from_u32(0x0660 + (c as u32 - '0' as u32)).unwrap_or(c) });
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn tags_normalise_separators_encodings_aliases_and_subtags() {
        assert_eq!(language_tag("en"), Some("en"));
        assert_eq!(language_tag("en-GB"), Some("en"));
        assert_eq!(language_tag("en_US.UTF-8"), Some("en"));
        assert_eq!(language_tag("de-AT"), Some("de"));
        assert_eq!(language_tag("fr-CA"), Some("fr"));
        assert_eq!(language_tag("es-ES"), Some("es"));
        assert_eq!(language_tag("es_MX.UTF-8"), Some("es"));
        assert_eq!(language_tag("pl-PL"), Some("pl"));
        assert_eq!(language_tag("pt"), Some("pt-BR"));
        assert_eq!(language_tag("pt-BR"), Some("pt-BR"));
        assert_eq!(language_tag("pt_BR.UTF-8"), Some("pt-BR"));
        assert_eq!(language_tag("ru"), Some("ru"));
        assert_eq!(language_tag("ru-RU"), Some("ru"));
        assert_eq!(language_tag("ru_RU.UTF-8"), Some("ru"));
        assert_eq!(language_tag("tr-TR"), Some("tr"));
        assert_eq!(language_tag("ZH_cn.UTF-8@Hans"), Some("zh-CN"));
        assert_eq!(language_tag("zh-Hant-TW"), Some("zh-TW"));
        assert_eq!(language_tag("zh-HK"), Some("zh-TW"));
        assert_eq!(language_tag("  zh-CN  "), Some("zh-CN"));
        assert_eq!(language_tag(""), None);
        assert_eq!(language_tag("xx-YY"), None);
    }

    #[test]
    fn explicit_overrides_environment_and_system_while_auto_uses_system() {
        let tag = |idx: usize| CATALOGS[idx].tag;

        assert_eq!(tag(select_index(Some("en"), Some("zh-CN"), ["zh-CN"])), "en");
        assert_eq!(tag(select_index(Some("   "), Some("zh-CN"), ["en"])), "zh-CN");
        assert_eq!(
            tag(select_index(Some("auto"), Some("en"), ["xx_YY.UTF-8", "zh_CN.UTF-8"])),
            "zh-CN"
        );
        assert_eq!(tag(select_index(None, Some("SYSTEM"), ["de-DE"])), "de");
        // An unknown explicit tag falls back to English rather than picking a different language.
        assert_eq!(tag(select_index(Some("xx-YY"), Some("zh-CN"), ["zh-CN"])), "en");
        // Arabic only when picked: Windows in Arabic keeps English (or its
        // next language with a catalog).
        assert_eq!(tag(select_index(None, None, ["ar-SA"])), "en");
        assert_eq!(tag(select_index(None, Some("system"), ["ar-EG", "fr-FR"])), "fr");
        assert_eq!(tag(select_index(Some("ar"), None, ["en-US"])), "ar");
        assert_eq!(tag(select_index(None, Some("ar-SA"), ["en-US"])), "ar");
    }

    #[test]
    fn templates_replace_numbered_arguments_and_keep_other_braces_literal() {
        assert_eq!(
            format_template("{1} of {0} ({0} again)", &[&"two", &1]),
            "1 of two (two again)"
        );
        assert_eq!(
            format_template("missing {2}, named {name}, trailing {", &[&"a"]),
            "missing {2}, named {name}, trailing {"
        );
    }

    #[test]
    fn display_width_counts_cjk_double_and_latin_single() {
        assert_eq!(display_width("Settings"), 8);
        assert_eq!(display_width("Français / Türkçe / Łódź"), 24);
        assert_eq!(display_width("设置 Settings"), 13);
        assert_eq!(display_width("繁體中文"), 8);
    }

    #[test]
    fn arabic_is_right_to_left_by_its_tag_and_the_other_catalogs_are_not() {
        for tag in ["ar", "AR", "ar-SA", "ar_EG.UTF-8", "ar-AE", "fa-IR", "he"] {
            assert!(is_rtl_tag(tag), "{tag}");
        }
        for tag in ["en", "en-GB", "arn", "de", "fr", "pl", "tr", "zh-CN", "zh-TW", "es", "pt-BR", "ru", "it", "", "auto"] {
            assert!(!is_rtl_tag(tag), "{tag}");
        }
        for (tag, _) in languages() {
            assert_eq!(is_rtl_tag(tag), tag == "ar", "{tag}");
        }
        assert_eq!(language_tag("ar-SA"), Some("ar"));
        assert_eq!(language_tag("ar_EG.UTF-8"), Some("ar"));
        assert_eq!(language_name("ar"), Some("العربية"));
    }

    #[test]
    fn a_line_is_right_to_left_when_it_has_an_arabic_letter() {
        assert!(has_rtl("اضغط F10 لفتح القائمة"));
        assert!(has_rtl("FSR ٢x"));
        assert!(has_rtl("ﻻ"), "presentation forms count");
        assert!(!has_rtl("LarpCity V2 · 120 fps"));
        assert!(!has_rtl("设置 Français Русский"));
        assert!(!has_rtl(""));
    }

    #[test]
    fn figures_become_arabic_indic_and_names_keep_their_digits() {
        assert_eq!(arabic_digits("120 fps"), "١٢٠ fps");
        assert_eq!(arabic_digits("16.7 ms, 1% low 56"), "١٦.٧ ms, ١% low ٥٦");
        assert_eq!(arabic_digits("17  /  24"), "١٧  /  ٢٤");
        assert_eq!(arabic_digits("-2 EV"), "-٢ EV");
        for named in ["F10", "Ctrl+1", "DX12", "2560x1440", "1440p", "0x887A0005", "H.264", "v2", "4K", "FSR 3.1 FG 2x"] {
            assert_eq!(arabic_digits(named), named.replace("3.1", "٣.١"), "{named}");
        }
        assert_eq!(arabic_digits("اضغط F10 ثم 3"), "اضغط F10 ثم ٣");
        assert_eq!(arabic_digits("RTX 4090"), "RTX ٤٠٩٠", "a figure after a space is a figure");
        assert!(matches!(arabic_digits("بدون أرقام"), Cow::Borrowed(_)));
        assert_eq!(Numerals::parse("Arabic"), Some(Numerals::ArabicIndic));
        assert_eq!(Numerals::parse(Numerals::Western.key()), Some(Numerals::Western));
        assert_eq!(Numerals::parse("roman"), None);
    }

    fn placeholders(text: &str) -> BTreeSet<&str> {
        let mut set = BTreeSet::new();
        let mut rest = text;
        while let Some((_, after_open)) = rest.split_once('{') {
            if let Some((token, after_close)) = after_open.split_once('}') {
                set.insert(token);
                rest = after_close;
            } else {
                break;
            }
        }
        set
    }

    #[test]
    fn every_catalog_is_sorted_unique_complete_and_keeps_english_placeholders() {
        let english = &CATALOGS[ENGLISH];
        assert_eq!(CATALOGS.len(), 12, "expected 12 bundled languages");
        let mut seen_names = Vec::<&str>::new();
        for locale in CATALOGS {
            for id in std::iter::once(locale.tag).chain(locale.aliases.iter().copied()) {
                assert!(
                    !seen_names.iter().any(|prev| prev.eq_ignore_ascii_case(id)),
                    "duplicate locale tag or alias {id:?}"
                );
                seen_names.push(id);
            }
            for pair in locale.messages.windows(2) {
                assert!(
                    pair[0].0 < pair[1].0,
                    "{}: unsorted keys {:?} >= {:?}",
                    locale.tag,
                    pair[0].0,
                    pair[1].0
                );
            }
            assert_eq!(
                locale.messages.len(),
                english.messages.len(),
                "{}: must translate every English key (got {} of {})",
                locale.tag,
                locale.messages.len(),
                english.messages.len()
            );
            for &(key, translated) in locale.messages {
                let base = english
                    .message(key)
                    .unwrap_or_else(|| panic!("{}: key {key:?} missing in English", locale.tag));
                assert_eq!(
                    placeholders(translated),
                    placeholders(base),
                    "{}: placeholder mismatch on {key:?}",
                    locale.tag
                );
            }
        }
    }
}
