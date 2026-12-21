//! The font library V2's own text can be drawn in (the F10 menu, the GG
//! menus, the corner panels and the launcher's examples): thirty families
//! from Google Fonts, each under the SIL Open Font License and each with
//! both Arabic and Latin letters, in four groups ([`Group`]). The package
//! carries them in its `fonts\` folder, fetched by CI from a pinned commit
//! and checked by SHA-256; the repository holds none.
//!
//! What the player picks is kept in the F10 menu's own file
//! (`menu_style.ini`) under [`FONT_KEY`], [`SIZE_KEY`], [`NUMERALS_KEY`] and
//! [`SHADOW_KEY`]; the launcher's Language page writes the same keys there.
//! No font picked: Arabic is drawn in [`DEFAULT_ARABIC`], every other
//! language in the menus' own faces as before.

use std::path::{Path, PathBuf};

use crate::i18n::Numerals;

/// The kind of letters a family has, as a picker groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Plain modern letters, easy to read small.
    Sans,
    /// Square, upright letters.
    Kufi,
    /// The flowing letters of books and long text.
    Naskh,
    /// Letters for titles: heavy, rounded or hand-made.
    Display,
}

/// The groups in the order a picker shows them.
pub const GROUPS: [Group; 4] = [Group::Sans, Group::Kufi, Group::Naskh, Group::Display];

impl Group {
    /// Its name as shown.
    pub fn name(self) -> &'static str {
        match self {
            Group::Sans => "Sans",
            Group::Kufi => "Kufi",
            Group::Naskh => "Naskh",
            Group::Display => "Display",
        }
    }
}

/// A family of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Family {
    /// The name Windows knows it by (its name table's family).
    pub name: &'static str,
    /// Its files in the `fonts\` folder, the regular one first.
    pub files: &'static [&'static str],
    /// Who drew it, as Google Fonts credits it.
    pub designer: &'static str,
    /// A few words on how it looks.
    pub style: &'static str,
    /// The kind of letters it has.
    pub group: Group,
}

/// The family Arabic is drawn in when none is picked: modern, open and
/// easy to read at the menus' small sizes, with a Latin of the same build.
pub const DEFAULT_ARABIC: &str = "Cairo";

/// A family of the library (a `const` shorthand for [`LIBRARY`]).
const fn f(
    name: &'static str,
    files: &'static [&'static str],
    designer: &'static str,
    style: &'static str,
    group: Group,
) -> Family {
    Family {
        name,
        files,
        designer,
        style,
        group,
    }
}

/// The library, the default first; the first fifteen in the order they came,
/// the fifteen added later after them.
pub const LIBRARY: [Family; 30] = [
    f(
        "Cairo",
        &["Cairo[slnt,wght].ttf"],
        "Mohamed Gaber, Accademia di Belle Arti di Urbino",
        "modern sans",
        Group::Sans,
    ),
    f(
        "Tajawal",
        &["Tajawal-Regular.ttf", "Tajawal-Bold.ttf"],
        "Boutros Fonts, Mourad Boutros, Soulaf Khalifeh",
        "light geometric sans",
        Group::Sans,
    ),
    f(
        "Almarai",
        &["Almarai-Regular.ttf"],
        "Boutros Fonts, Mourad Boutros",
        "sturdy sans",
        Group::Sans,
    ),
    f(
        "IBM Plex Sans Arabic",
        &[
            "IBMPlexSansArabic-Regular.ttf",
            "IBMPlexSansArabic-Bold.ttf",
        ],
        "Mike Abbink, Bold Monday, Khajag Apelian, Wael Morcos",
        "technical sans",
        Group::Sans,
    ),
    f(
        "Noto Sans Arabic",
        &["NotoSansArabic[wdth,wght].ttf"],
        "Google",
        "neutral sans",
        Group::Sans,
    ),
    f(
        "Readex Pro",
        &["ReadexPro[HEXP,wght].ttf"],
        "Thomas Jockin, Nadine Chahine, Bonnie Shaver-Troup, Santiago Orozco, Héctor Gómez",
        "wide sans made for reading",
        Group::Sans,
    ),
    f(
        "Alexandria",
        &["Alexandria[wght].ttf"],
        "Mohamed Gaber, Julieta Ulanovsky",
        "geometric sans",
        Group::Sans,
    ),
    f(
        "Noto Kufi Arabic",
        &["NotoKufiArabic[wght].ttf"],
        "Google",
        "kufi",
        Group::Kufi,
    ),
    f(
        "Changa",
        &["Changa[wght].ttf"],
        "Eduardo Tunni",
        "squared kufi",
        Group::Kufi,
    ),
    f(
        "Reem Kufi",
        &["ReemKufi[wght].ttf"],
        "Khaled Hosny, Santiago Orozco",
        "geometric kufi display",
        Group::Kufi,
    ),
    f(
        "Noto Naskh Arabic",
        &["NotoNaskhArabic[wght].ttf"],
        "Google",
        "naskh",
        Group::Naskh,
    ),
    f(
        "Amiri",
        &["Amiri-Regular.ttf", "Amiri-Bold.ttf"],
        "Khaled Hosny, Sebastian Kosch",
        "classical naskh",
        Group::Naskh,
    ),
    f(
        "El Messiri",
        &["ElMessiri[wght].ttf"],
        "Mohamed Gaber, Jovanny Lemonad",
        "calligraphic display",
        Group::Display,
    ),
    f(
        "Lalezar",
        &["Lalezar-Regular.ttf"],
        "Borna Izadpanah",
        "heavy display",
        Group::Display,
    ),
    f(
        "Baloo Bhaijaan 2",
        &["BalooBhaijaan2[wght].ttf"],
        "Ek Type",
        "rounded",
        Group::Display,
    ),
    f(
        "Vazirmatn",
        &["Vazirmatn[wght].ttf"],
        "Saber Rastikerdar",
        "clear sans for small text",
        Group::Sans,
    ),
    f(
        "Mada",
        &["Mada[wght].ttf"],
        "Khaled Hosny, Paul D. Hunt",
        "clean modern sans",
        Group::Sans,
    ),
    f(
        "Zain",
        &["Zain-Regular.ttf", "Zain-Bold.ttf"],
        "Boutros Fonts",
        "contemporary sans",
        Group::Sans,
    ),
    f(
        "Beiruti",
        &["Beiruti[wght].ttf"],
        "Boutros Fonts, Arlette Boutros, Volker Schnebel",
        "compact sans",
        Group::Sans,
    ),
    f(
        "Kufam",
        &["Kufam[wght].ttf"],
        "Original Type, Wael Morcos, Artur Schmal",
        "kufi sans",
        Group::Kufi,
    ),
    f(
        "Harmattan",
        &["Harmattan-Regular.ttf", "Harmattan-Bold.ttf"],
        "SIL International",
        "plain open sans",
        Group::Sans,
    ),
    f(
        "Markazi Text",
        &["MarkaziText[wght].ttf"],
        "Borna Izadpanah, Florian Runge, Fiona Ross",
        "naskh for long text",
        Group::Naskh,
    ),
    f(
        "Scheherazade New",
        &["ScheherazadeNew-Regular.ttf", "ScheherazadeNew-Bold.ttf"],
        "SIL International",
        "traditional naskh",
        Group::Naskh,
    ),
    f(
        "Mirza",
        &["Mirza-Regular.ttf", "Mirza-Bold.ttf"],
        "KB Studio",
        "naskh with serifs",
        Group::Naskh,
    ),
    f(
        "Aref Ruqaa",
        &["ArefRuqaa-Regular.ttf", "ArefRuqaa-Bold.ttf"],
        "Abdullah Aref, Khaled Hosny, Hermann Zapf",
        "ruqaa calligraphy",
        Group::Display,
    ),
    f(
        "Lemonada",
        &["Lemonada[wght].ttf"],
        "Mohamed Gaber, Eduardo Tunni",
        "rounded and friendly",
        Group::Display,
    ),
    f(
        "Handjet",
        &["Handjet[ELGR,ELSH,wght].ttf"],
        "Rosetta, David Březina",
        "pixel game look",
        Group::Display,
    ),
    f(
        "Rakkas",
        &["Rakkas-Regular.ttf"],
        "Zeynep Akay",
        "bold display",
        Group::Display,
    ),
    f(
        "Jomhuria",
        &["Jomhuria-Regular.ttf"],
        "KB Studio",
        "heavy headlines",
        Group::Display,
    ),
    f(
        "Badeen Display",
        &["BadeenDisplay-Regular.ttf"],
        "Hani Alasadi",
        "expressive display",
        Group::Display,
    ),
];

/// The families of `group`, in the library's order.
pub fn in_group(group: Group) -> impl Iterator<Item = &'static Family> {
    LIBRARY.iter().filter(move |f| f.group == group)
}

/// The menu file's key of the font: a family's name, or none for the default.
pub const FONT_KEY: &str = "font";
/// The menu file's key of the text's size in percent ([`SIZES`]).
pub const SIZE_KEY: &str = "font_size";
/// The menu file's key of the digits figures are drawn in, in Arabic
/// ([`Numerals::key`]).
pub const NUMERALS_KEY: &str = "numerals";
/// The menu file's key of the dark edge around the letters (`1` on, `0` off).
pub const SHADOW_KEY: &str = "text_shadow";
/// Every key this module reads.
pub const KEYS: [&str; 4] = [FONT_KEY, SIZE_KEY, NUMERALS_KEY, SHADOW_KEY];

/// The text sizes offered, in percent, the default first.
pub const SIZES: [u16; 7] = [100, 90, 110, 120, 130, 140, 150];

/// The family named `name` (any case, spaces around it left out).
pub fn family(name: &str) -> Option<&'static Family> {
    let name = name.trim();
    LIBRARY.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// A size as kept (`120` or `120%`), if it is one of [`SIZES`].
pub fn parse_size(value: &str) -> Option<u16> {
    let n = value
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse::<u16>()
        .ok()?;
    SIZES.contains(&n).then_some(n)
}

/// The shadow's switch as kept: `1`/`on`/`true`/`yes` or `0`/`off`/`false`/`no`.
pub fn parse_shadow(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// What the player chose for V2's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// The family picked; none: [`DEFAULT_ARABIC`] in Arabic, the menus'
    /// own faces otherwise.
    pub family: Option<&'static Family>,
    /// The text's size in percent.
    pub size: u16,
    pub numerals: Numerals,
    /// A dark edge around the letters, for reading over a bright picture.
    pub shadow: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            family: None,
            size: SIZES[0],
            numerals: Numerals::Western,
            shadow: true,
        }
    }
}

impl Choice {
    /// The choice from the values kept under [`KEYS`] (`get` gives one, none
    /// when it is not kept); a value that is not one of its key's is taken
    /// as not kept.
    pub fn from_values(get: impl Fn(&str) -> Option<String>) -> Choice {
        let d = Choice::default();
        Choice {
            family: get(FONT_KEY).as_deref().and_then(family),
            size: get(SIZE_KEY)
                .as_deref()
                .and_then(parse_size)
                .unwrap_or(d.size),
            numerals: get(NUMERALS_KEY)
                .as_deref()
                .and_then(Numerals::parse)
                .unwrap_or(d.numerals),
            shadow: get(SHADOW_KEY)
                .as_deref()
                .and_then(parse_shadow)
                .unwrap_or(d.shadow),
        }
    }

    /// The family text is drawn in: the one picked, else [`DEFAULT_ARABIC`]
    /// for a right-to-left language; none keeps the menus' own faces.
    pub fn family_for(&self, rtl: bool) -> Option<&'static str> {
        match self.family {
            Some(f) => Some(f.name),
            None if rtl => Some(DEFAULT_ARABIC),
            None => None,
        }
    }

    /// Whether figures are drawn in Arabic-Indic digits: only when asked for,
    /// and only in a right-to-left language.
    pub fn arabic_digits(&self, rtl: bool) -> bool {
        rtl && self.numerals == Numerals::ArabicIndic
    }

    /// The values kept for this choice under [`KEYS`], as the F10 menu keeps
    /// them: none for a key at its default (the key is left out of the file).
    pub fn values(&self) -> [(&'static str, Option<String>); 4] {
        let d = Choice::default();
        [
            (FONT_KEY, self.family.map(|f| f.name.to_owned())),
            (
                SIZE_KEY,
                (self.size != d.size).then(|| self.size.to_string()),
            ),
            (
                NUMERALS_KEY,
                (self.numerals != d.numerals).then(|| self.numerals.key().to_owned()),
            ),
            (
                SHADOW_KEY,
                (self.shadow != d.shadow).then(|| if self.shadow { "1" } else { "0" }.to_owned()),
            ),
        ]
    }
}

/// Where the library's files are for a program in `exe_dir`: the package's
/// `fonts\` folder, beside the program (the launcher, in the package's
/// root) or one folder up (`bin\larp.exe`).
pub fn folders(exe_dir: &Path) -> [PathBuf; 2] {
    [
        exe_dir.join("fonts"),
        exe_dir.parent().unwrap_or(exe_dir).join("fonts"),
    ]
}

/// The first of [`folders`] that holds the default family's file.
pub fn folder(exe_dir: &Path) -> Option<PathBuf> {
    folders(exe_dir)
        .into_iter()
        .find(|d| d.join(LIBRARY[0].files[0]).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_has_thirty_families_with_the_default_first_and_no_repeats() {
        assert_eq!(LIBRARY.len(), 30);
        assert_eq!(LIBRARY[0].name, DEFAULT_ARABIC);
        for (i, f) in LIBRARY.iter().enumerate() {
            assert!(
                !f.files.is_empty() && !f.designer.is_empty() && !f.style.is_empty(),
                "{}",
                f.name
            );
            assert!(f.files.iter().all(|n| n.ends_with(".ttf")), "{}", f.name);
            assert!(
                LIBRARY[..i]
                    .iter()
                    .all(|g| !g.name.eq_ignore_ascii_case(f.name)),
                "{} twice",
                f.name
            );
        }
    }

    #[test]
    fn every_family_is_in_a_group_and_every_group_has_some() {
        assert_eq!(
            GROUPS,
            [Group::Sans, Group::Kufi, Group::Naskh, Group::Display]
        );
        let mut shown = 0;
        for g in GROUPS {
            let of: Vec<&str> = in_group(g).map(|f| f.name).collect();
            assert!(!of.is_empty(), "{g:?} has none");
            assert!(!g.name().is_empty());
            shown += of.len();
        }
        assert_eq!(shown, LIBRARY.len(), "every family is in exactly one group");
        assert_eq!(LIBRARY[0].group, Group::Sans, "the default is a plain sans");
        assert_eq!(family("Amiri").map(|f| f.group), Some(Group::Naskh));
        assert_eq!(family("Kufam").map(|f| f.group), Some(Group::Kufi));
        assert_eq!(family("Rakkas").map(|f| f.group), Some(Group::Display));
        // In a group, the library's own order.
        let sans: Vec<&str> = in_group(Group::Sans).map(|f| f.name).collect();
        assert_eq!(sans[0], "Cairo");
        assert!(
            sans.iter().position(|n| *n == "Tajawal") < sans.iter().position(|n| *n == "Vazirmatn")
        );
    }

    /// The package gets what `fonts/fetch.sh` fetches: every file of the library, each family's
    /// license, and nothing else; every file pinned by a SHA-256.
    #[test]
    fn the_fetch_list_has_every_file_of_the_library_and_its_licenses() {
        let list = include_str!("../../../fonts/files.txt");
        let mut fetched: Vec<&str> = Vec::new();
        for line in list
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        {
            let fields: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(fields.len(), 4, "{line}");
            assert!(
                fields[3].len() == 64 && fields[3].chars().all(|c| c.is_ascii_hexdigit()),
                "{line}"
            );
            fetched.push(fields[2]);
        }
        let mut wanted: Vec<String> = Vec::new();
        for f in &LIBRARY {
            wanted.extend(f.files.iter().map(|n| n.to_string()));
            wanted.push(format!("OFL-{}.txt", f.name.replace(' ', "")));
        }
        let mut fetched_sorted: Vec<String> = fetched.iter().map(|s| s.to_string()).collect();
        fetched_sorted.sort();
        wanted.sort();
        assert_eq!(fetched_sorted, wanted);
    }

    #[test]
    fn a_family_is_found_by_its_name_in_any_case_and_an_unknown_one_is_not() {
        assert_eq!(family("cairo").map(|f| f.name), Some("Cairo"));
        assert_eq!(
            family("  IBM PLEX SANS ARABIC ").map(|f| f.name),
            Some("IBM Plex Sans Arabic")
        );
        assert_eq!(family("Comic Sans MS"), None);
        assert_eq!(family(""), None);
    }

    #[test]
    fn nothing_kept_is_the_default_cairo_in_arabic_and_the_menus_own_faces_otherwise() {
        let c = Choice::from_values(|_| None);
        assert_eq!(c, Choice::default());
        assert_eq!(c.family_for(true), Some("Cairo"));
        assert_eq!(c.family_for(false), None);
        assert_eq!(c.size, 100);
        assert!(c.shadow);
        assert!(!c.arabic_digits(true));
    }

    #[test]
    fn kept_values_are_read_and_bad_ones_left_at_their_default() {
        let kept = |key: &str| {
            Some(
                match key {
                    FONT_KEY => "Readex Pro",
                    SIZE_KEY => "120%",
                    NUMERALS_KEY => "arabic",
                    SHADOW_KEY => "off",
                    _ => return None,
                }
                .to_owned(),
            )
        };
        let c = Choice::from_values(kept);
        assert_eq!(c.family.map(|f| f.name), Some("Readex Pro"));
        assert_eq!(
            c.family_for(false),
            Some("Readex Pro"),
            "a font picked is used in English too"
        );
        assert_eq!(
            (c.size, c.numerals, c.shadow),
            (120, Numerals::ArabicIndic, false)
        );
        assert!(c.arabic_digits(true));
        assert!(
            !c.arabic_digits(false),
            "Arabic-Indic digits only in a right-to-left language"
        );

        let bad = |key: &str| {
            Some(if key == SIZE_KEY {
                "175".to_owned()
            } else {
                "nonsense".to_owned()
            })
        };
        assert_eq!(Choice::from_values(bad), Choice::default());
    }

    #[test]
    fn a_choice_is_kept_as_values_that_read_back_and_defaults_are_left_out() {
        assert!(Choice::default().values().iter().all(|(_, v)| v.is_none()));
        let c = Choice {
            family: family("Amiri"),
            size: 140,
            numerals: Numerals::ArabicIndic,
            shadow: false,
        };
        let kept = c.values();
        assert_eq!(kept.each_ref().map(|(k, _)| *k), KEYS);
        assert_eq!(kept[0].1.as_deref(), Some("Amiri"));
        assert_eq!(kept[1].1.as_deref(), Some("140"));
        assert_eq!(kept[2].1.as_deref(), Some("arabic"));
        assert_eq!(kept[3].1.as_deref(), Some("0"));
        let read = Choice::from_values(|k| {
            kept.iter()
                .find(|(key, _)| *key == k)
                .and_then(|(_, v)| v.clone())
        });
        assert_eq!(read, c);
    }

    #[test]
    fn sizes_and_switches_parse_as_kept() {
        assert_eq!(parse_size("90"), Some(90));
        assert_eq!(parse_size(" 150 % "), Some(150));
        assert_eq!(parse_size("95"), None);
        assert_eq!(parse_shadow("YES"), Some(true));
        assert_eq!(parse_shadow("0"), Some(false));
        assert_eq!(parse_shadow("maybe"), None);
    }

    #[test]
    fn the_fonts_folder_is_beside_the_program_or_one_up() {
        let [beside, up] = folders(Path::new("C:/Larp/bin"));
        assert_eq!(beside, Path::new("C:/Larp/bin/fonts"));
        assert_eq!(up, Path::new("C:/Larp/fonts"));
    }
}
