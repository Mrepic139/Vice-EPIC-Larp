//! Mod profiles: one click swaps which mods are on, and a few settings that
//! go with them. Four come with the launcher (Vanilla, Chaos, Cinematic,
//! Speedrun); the player can keep their own. Before a profile replaces a
//! setup no profile describes, that setup is kept as "My setup", so the way
//! back is always one click.
//!
//! A mod is turned on or off the way the Mod Manager does it (`.off` on its
//! name, `crate::modman`); nothing is deleted. A profile only changes the
//! settings it names: Vanilla and Chaos change none but the GG Engine menu.

use std::path::Path;

use crate::config::{self, Settings};
use crate::modman::{self, ModEntry};

/// The file beside `launcher.ini` that keeps the player's profiles and the
/// one in use.
pub const FILE: &str = "mod-profiles.ini";

/// The name the setup kept before a profile replaced it goes by.
pub const MINE: &str = "My setup";

/// ViceHook, which loads the `.asi` mods beside it (Kerosene, GG Extras).
const VICEHOOK: &str = modman::VICEHOOK;

/// Which mods a profile has on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mods {
    AllOff,
    AllOn,
    /// These on (by file name, any case), every other off.
    Only(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub about: String,
    pub builtin: bool,
    pub mods: Mods,
    /// The GG Engine menu (F11), when the profile names it.
    pub mod_menu: Option<bool>,
    pub skip_intro: Option<bool>,
    /// A `config::FRAME_RATES` value.
    pub frame_rate: Option<String>,
    /// A `config::UPSCALER_SCALES` value.
    pub upscaler_scale: Option<String>,
}

/// The profiles that come with the launcher.
pub fn builtins() -> Vec<Profile> {
    vec![
        Profile {
            name: "Vanilla".into(),
            about: "The game as it comes: every mod off and the GG Engine menu off. Graphics stay as you set them."
                .into(),
            builtin: true,
            mods: Mods::AllOff,
            mod_menu: Some(false),
            skip_intro: None,
            frame_rate: None,
            upscaler_scale: None,
        },
        Profile {
            name: "Chaos".into(),
            about: "Every installed mod on, with the GG Engine menu: Kerosene's menu, GG Extras and the rest.".into(),
            builtin: true,
            mods: Mods::AllOn,
            mod_menu: Some(true),
            skip_intro: None,
            frame_rate: None,
            upscaler_scale: None,
        },
        Profile {
            name: "Cinematic".into(),
            about: "For photos and drives: Kerosene and GG Extras (photo mode) on, other mods off, the upscaler at \
                    Quality for a sharper picture."
                .into(),
            builtin: true,
            mods: Mods::Only(vec![modman::KEROSENE.into(), modman::GG_EXTRAS.into(), VICEHOOK.into()]),
            mod_menu: Some(true),
            skip_intro: None,
            frame_rate: None,
            upscaler_scale: Some("quality".into()),
        },
        Profile {
            name: "Speedrun".into(),
            about: "Run rules: every mod off, the intro skipped, capped at 60 fps (the game's physics are made for \
                    30 and 60)."
                .into(),
            builtin: true,
            mods: Mods::AllOff,
            mod_menu: Some(false),
            skip_intro: Some(true),
            frame_rate: Some("60".into()),
            upscaler_scale: None,
        },
    ]
}

/// The player's own profiles and the one in use, as [`FILE`] keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    pub custom: Vec<Profile>,
    /// The profile last applied (empty: none).
    pub active: String,
    /// Your own cap, render size and intro, as they were before a profile
    /// of the launcher's took them: given back when none names them.
    pub own: Own,
}

/// Settings of the player's own (None: not known).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub frame_rate: Option<String>,
    pub upscaler_scale: Option<String>,
    pub skip_intro: Option<bool>,
}

impl Store {
    /// [`FILE`] in `dir`: none yet is an empty store; one there but not
    /// readable (another program holds it) is an error, so that it is not
    /// written over with nothing.
    pub fn load(dir: &Path) -> Result<Store, String> {
        match crate::config::read_ini(&dir.join(FILE)) {
            crate::config::IniRead::Missing => Ok(Store::default()),
            crate::config::IniRead::Text(t) => Ok(Store::parse(&t)),
            crate::config::IniRead::Unreadable(e) => Err(format!("{FILE} could not be read ({e})")),
        }
    }

    /// Written whole and on the disk before it takes the old one's place.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        crate::config::write_replacing(&dir.join(FILE), self.to_text())
    }

    /// Reads [`FILE`]'s text: `active=` then a `[name]` section a profile.
    /// Unknown keys and broken lines are skipped.
    pub fn parse(text: &str) -> Store {
        let mut store = Store::default();
        let mut current: Option<Profile> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                store.custom.extend(current.take());
                let name = name.trim();
                if !name.is_empty() && !is_builtin(name) {
                    current = Some(Profile {
                        name: name.into(),
                        about: String::new(),
                        builtin: false,
                        mods: Mods::Only(Vec::new()),
                        mod_menu: None,
                        skip_intro: None,
                        frame_rate: None,
                        upscaler_scale: None,
                    });
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match current.as_mut() {
                None => match key {
                    "active" => store.active = value.into(),
                    "own_skip_intro" => store.own.skip_intro = flag(value),
                    "own_frame_rate" if config_value(crate::config::FRAME_RATES, value) => {
                        store.own.frame_rate = Some(value.into());
                    }
                    "own_upscaler_scale" if config_value(crate::config::UPSCALER_SCALES, value) => {
                        store.own.upscaler_scale = Some(value.into());
                    }
                    _ => {}
                },
                Some(p) => match key {
                    "about" => p.about = value.into(),
                    "mods" => {
                        p.mods = match value {
                            "*off" => Mods::AllOff,
                            "*on" => Mods::AllOn,
                            list => Mods::Only(
                                list.split('|').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
                            ),
                        }
                    }
                    "mod_menu" => p.mod_menu = flag(value),
                    "skip_intro" => p.skip_intro = flag(value),
                    "frame_rate" if config_value(crate::config::FRAME_RATES, value) => {
                        p.frame_rate = Some(value.into());
                    }
                    "upscaler_scale" if config_value(crate::config::UPSCALER_SCALES, value) => {
                        p.upscaler_scale = Some(value.into());
                    }
                    _ => {}
                },
            }
        }
        store.custom.extend(current);
        store
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("# ViceLarp mod profiles (the launcher writes this file).\n");
        s.push_str(&format!("active={}\n", self.active));
        if let Some(v) = &self.own.frame_rate {
            s.push_str(&format!("own_frame_rate={v}\n"));
        }
        if let Some(v) = &self.own.upscaler_scale {
            s.push_str(&format!("own_upscaler_scale={v}\n"));
        }
        if let Some(v) = self.own.skip_intro {
            s.push_str(&format!("own_skip_intro={}\n", u8::from(v)));
        }
        for p in &self.custom {
            s.push_str(&format!("\n[{}]\n", p.name));
            if !p.about.is_empty() {
                s.push_str(&format!("about={}\n", p.about));
            }
            let mods = match &p.mods {
                Mods::AllOff => "*off".to_owned(),
                Mods::AllOn => "*on".to_owned(),
                Mods::Only(names) => names.join("|"),
            };
            s.push_str(&format!("mods={mods}\n"));
            if let Some(v) = p.mod_menu {
                s.push_str(&format!("mod_menu={}\n", u8::from(v)));
            }
            if let Some(v) = p.skip_intro {
                s.push_str(&format!("skip_intro={}\n", u8::from(v)));
            }
            if let Some(v) = &p.frame_rate {
                s.push_str(&format!("frame_rate={v}\n"));
            }
            if let Some(v) = &p.upscaler_scale {
                s.push_str(&format!("upscaler_scale={v}\n"));
            }
        }
        s
    }

    /// Every profile: the launcher's, then the player's.
    pub fn all(&self) -> Vec<Profile> {
        let mut v = builtins();
        v.extend(self.custom.iter().cloned());
        v
    }

    /// Keeps `profile` among the player's, replacing one of its name.
    pub fn keep(&mut self, profile: Profile) {
        self.custom.retain(|p| !p.name.eq_ignore_ascii_case(&profile.name));
        self.custom.push(profile);
    }

    pub fn remove(&mut self, name: &str) {
        self.custom.retain(|p| !p.name.eq_ignore_ascii_case(name));
        if self.active.eq_ignore_ascii_case(name) {
            self.active.clear();
        }
    }
}

fn is_builtin(name: &str) -> bool {
    builtins().iter().any(|b| b.name.eq_ignore_ascii_case(name))
}

fn flag(v: &str) -> Option<bool> {
    match v {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn config_value(choices: &[crate::config::Choice], v: &str) -> bool {
    choices.iter().any(|(value, _)| *value == v)
}

/// Whether a profile has the mod named `name` on, among `mods`.
fn wants_on(profile: &Profile, name: &str, mods: &[ModEntry]) -> bool {
    let named = |n: &str| match &profile.mods {
        Mods::AllOff => false,
        Mods::AllOn => true,
        Mods::Only(list) => list.iter().any(|m| m.eq_ignore_ascii_case(n)),
    };
    if name.eq_ignore_ascii_case(VICEHOOK) {
        // On when the profile names it or any .asi it would load is on.
        return named(name)
            || mods.iter().any(|m| m.display.to_ascii_lowercase().ends_with(".asi") && named(&m.display));
    }
    named(name)
}

/// The renames a profile needs: each mod whose state differs, with the
/// state it wants.
pub fn plan<'a>(profile: &Profile, mods: &'a [ModEntry]) -> Vec<(&'a ModEntry, bool)> {
    mods.iter()
        .filter_map(|m| {
            let on = wants_on(profile, &m.display, mods);
            (on != m.enabled).then_some((m, on))
        })
        .collect()
}

/// Whether the mods and settings are as `profile` has them.
pub fn matches(profile: &Profile, mods: &[ModEntry], settings: &Settings) -> bool {
    plan(profile, mods).is_empty()
        && profile.mod_menu.is_none_or(|v| settings.mod_menu == v)
        && profile.skip_intro.is_none_or(|v| settings.skip_intro == v)
        && profile.frame_rate.as_ref().is_none_or(|v| &settings.frame_rate == v)
        && profile.upscaler_scale.as_ref().is_none_or(|v| &settings.upscaler_scale == v)
}

/// The mods and settings now, as a profile named `name`: the mods on, and
/// every setting a profile can name.
pub fn capture(name: &str, mods: &[ModEntry], settings: &Settings) -> Profile {
    Profile {
        name: name.into(),
        about: String::new(),
        builtin: false,
        mods: Mods::Only(mods.iter().filter(|m| m.enabled).map(|m| m.display.clone()).collect()),
        mod_menu: Some(settings.mod_menu),
        skip_intro: Some(settings.skip_intro),
        frame_rate: Some(settings.frame_rate.clone()),
        upscaler_scale: Some(settings.upscaler_scale.clone()),
    }
}

/// What applying a profile did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub turned_on: Vec<String>,
    pub turned_off: Vec<String>,
    /// Mods that could not be renamed (in use?): name and why.
    pub failed: Vec<(String, String)>,
    /// The settings changed with them, in words.
    pub settings: Vec<String>,
    /// The setup kept as [`MINE`] first, when no profile described it.
    pub kept_mine: bool,
}

impl Applied {
    pub fn describe(&self, profile: &str) -> String {
        let mut s = format!("{profile} is on.");
        if !self.turned_on.is_empty() {
            s.push_str(&format!(" On: {}.", self.turned_on.join(", ")));
        }
        if !self.turned_off.is_empty() {
            s.push_str(&format!(" Off: {}.", self.turned_off.join(", ")));
        }
        if !self.settings.is_empty() {
            s.push_str(&format!(" {}.", self.settings.join(", ")));
        }
        if self.kept_mine {
            s.push_str(&format!(" Your setup before it is kept as \"{MINE}\"."));
        }
        for (name, why) in &self.failed {
            s.push_str(&format!(" {name} could not be changed ({why}): close the game and try again."));
        }
        s
    }
}

/// What a setting is once a profile is applied, and whether the value `now`
/// is the player's own (not one the profile in use, which names `last`, put
/// there): the new profile's word; else, where the last one's still stands,
/// the player's again (`own`); else as it is.
fn settle<T: Clone + PartialEq>(now: &T, new: Option<&T>, last: Option<&T>, own: Option<&T>) -> (T, bool) {
    let yours = last != Some(now);
    let to = match (new, yours, own) {
        (Some(v), ..) => v,
        (None, false, Some(v)) => v,
        _ => now,
    };
    (to.clone(), yours)
}

/// Applies `profile`: renames the mods it needs changed and sets the
/// settings it names; a setting only the launcher's profile in use had set
/// goes back to the player's own ([`Store::own`]). When no profile in
/// `store` describes the setup now, or a setting of the player's own is
/// about to change, the setup is kept as [`MINE`] first, unless a profile of
/// the player's has it already or its mods are the last profile's. The
/// caller saves `settings` and `store`.
pub fn apply(profile: &Profile, mods: &[ModEntry], settings: &mut Settings, store: &mut Store) -> Applied {
    let mut done = Applied::default();
    let all = store.all();
    // What a profile of the player's own holds is the player's: only the
    // launcher's put values there that are not.
    let last = all.iter().find(|p| p.builtin && p.name == store.active);
    let mine = store.custom.iter().find(|p| p.name == MINE).cloned();
    // A file of an older build has no `own`: "My setup" is what is known.
    if let Some(m) = &mine {
        let own = &mut store.own;
        own.frame_rate = own.frame_rate.take().or_else(|| m.frame_rate.clone());
        own.upscaler_scale = own.upscaler_scale.take().or_else(|| m.upscaler_scale.clone());
        own.skip_intro = own.skip_intro.or(m.skip_intro);
    }
    let (rate, rate_yours) = settle(
        &settings.frame_rate,
        profile.frame_rate.as_ref(),
        last.and_then(|p| p.frame_rate.as_ref()),
        store.own.frame_rate.as_ref(),
    );
    let (scale, scale_yours) = settle(
        &settings.upscaler_scale,
        profile.upscaler_scale.as_ref(),
        last.and_then(|p| p.upscaler_scale.as_ref()),
        store.own.upscaler_scale.as_ref(),
    );
    let (skip, skip_yours) = settle(
        &settings.skip_intro,
        profile.skip_intro.as_ref(),
        last.and_then(|p| p.skip_intro.as_ref()),
        store.own.skip_intro.as_ref(),
    );
    if rate_yours {
        store.own.frame_rate = Some(settings.frame_rate.clone());
    }
    if scale_yours {
        store.own.upscaler_scale = Some(settings.upscaler_scale.clone());
    }
    if skip_yours {
        store.own.skip_intro = Some(settings.skip_intro);
    }
    let own_goes = (rate_yours && rate != settings.frame_rate)
        || (scale_yours && scale != settings.upscaler_scale)
        || (skip_yours && skip != settings.skip_intro);
    let described = all.iter().any(|p| matches(p, mods, settings));
    let saved = store.custom.iter().any(|p| matches(p, mods, settings));
    // While the mods are still as the launcher's profile in use put them,
    // the setup kept before it stays the one kept.
    let its = last.is_some_and(|p| plan(p, mods).is_empty() && p.mod_menu.is_none_or(|v| settings.mod_menu == v));
    if (own_goes || !described) && !saved && !(its && mine.is_some()) {
        let mut now = capture(MINE, mods, settings);
        // What the profile in use put there is not the player's.
        now.frame_rate.clone_from(&store.own.frame_rate);
        now.upscaler_scale.clone_from(&store.own.upscaler_scale);
        now.skip_intro = store.own.skip_intro;
        store.keep(now);
        done.kept_mine = true;
    }
    for (entry, on) in plan(profile, mods) {
        match modman::set_enabled(entry, on) {
            Ok(_) if on => done.turned_on.push(entry.display.clone()),
            Ok(_) => done.turned_off.push(entry.display.clone()),
            Err(e) => done.failed.push((entry.display.clone(), e.to_string())),
        }
    }
    if let Some(v) = profile.mod_menu {
        settings.mod_menu = v;
    }
    if settings.frame_rate != rate {
        done.settings.push(format!("Frame-rate cap: {}", config::label(config::FRAME_RATES, &rate)));
        settings.frame_rate = rate;
    }
    if settings.upscaler_scale != scale {
        done.settings.push(format!("Render size: {}", config::label(config::UPSCALER_SCALES, &scale)));
        settings.upscaler_scale = scale;
    }
    if settings.skip_intro != skip {
        done.settings.push(if skip { "Intro skipped" } else { "Intro plays" }.to_owned());
        settings.skip_intro = skip;
    }
    store.active.clone_from(&profile.name);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("larpcity-profiles-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(p.join("mods")).unwrap();
            Self(p)
        }
        fn put(&self, name: &str) {
            std::fs::write(self.0.join("mods").join(name), b"x").unwrap();
        }
        fn mods(&self) -> Vec<ModEntry> {
            let names = std::fs::read_dir(self.0.join("mods"))
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            modman::collect(&[(self.0.join("mods"), names)])
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn by_name(name: &str) -> Profile {
        builtins().into_iter().find(|p| p.name == name).unwrap()
    }

    fn on(mods: &[ModEntry]) -> Vec<String> {
        mods.iter().filter(|m| m.enabled).map(|m| m.display.clone()).collect()
    }

    #[test]
    fn vanilla_turns_every_mod_off_and_the_menu_off_and_leaves_graphics() {
        let t = Temp::new("vanilla");
        // One mod already off: Chaos (every mod on) does not describe this.
        for n in ["ViceHook.dll", "Kerosene.asi", "GG-Extras.asi", "Achievements.dll.off"] {
            t.put(n);
        }
        let mut s = Settings { upscaler_scale: "balanced".into(), ..Settings::default() };
        let mut store = Store::default();
        let done = apply(&by_name("Vanilla"), &t.mods(), &mut s, &mut store);
        assert!(on(&t.mods()).is_empty());
        assert_eq!(done.turned_off.len(), 3);
        assert!(!s.mod_menu);
        assert_eq!(s.upscaler_scale, "balanced");
        assert!(done.kept_mine, "the setup before matched no profile");
        assert_eq!(store.active, "Vanilla");
        assert!(store.custom.iter().any(|p| p.name == MINE));
    }

    #[test]
    fn every_mod_on_with_the_menu_is_chaos_so_nothing_extra_is_kept() {
        let t = Temp::new("chaos");
        for n in ["ViceHook.dll", "Kerosene.asi"] {
            t.put(n);
        }
        let mut store = Store::default();
        let done = apply(&by_name("Vanilla"), &t.mods(), &mut Settings::default(), &mut store);
        assert!(!done.kept_mine);
        assert!(store.custom.is_empty());
    }

    #[test]
    fn cinematic_keeps_vicehook_for_its_asi_mods_and_turns_others_off() {
        let t = Temp::new("cinematic");
        for n in ["ViceHook.dll", "Kerosene.asi", "GG-Extras.asi", "Achievements.dll", "Other.asi"] {
            t.put(n);
        }
        let mut s = Settings::default();
        let mut store = Store::default();
        apply(&by_name("Cinematic"), &t.mods(), &mut s, &mut store);
        assert_eq!(on(&t.mods()), ["GG-Extras.asi", "Kerosene.asi", "ViceHook.dll"]);
        assert_eq!(s.upscaler_scale, "quality");
        assert!(matches(&by_name("Cinematic"), &t.mods(), &s));
    }

    #[test]
    fn a_custom_profile_without_vicehook_still_gets_it_when_an_asi_is_on() {
        let t = Temp::new("vicehook");
        for n in ["ViceHook.dll.off", "Kerosene.asi.off"] {
            t.put(n);
        }
        let p = Profile { name: "Menu".into(), mods: Mods::Only(vec!["kerosene.asi".into()]), ..by_name("Chaos") };
        let mut store = Store::default();
        apply(&p, &t.mods(), &mut Settings::default(), &mut store);
        assert_eq!(on(&t.mods()), ["Kerosene.asi", "ViceHook.dll"]);
    }

    #[test]
    fn going_back_to_my_setup_restores_mods_and_settings() {
        let t = Temp::new("mine");
        for n in ["ViceHook.dll", "Kerosene.asi", "Achievements.dll.off"] {
            t.put(n);
        }
        let mut s = Settings { frame_rate: "120".into(), skip_intro: false, ..Settings::default() };
        let mut store = Store::default();
        apply(&by_name("Speedrun"), &t.mods(), &mut s, &mut store);
        assert_eq!((s.frame_rate.as_str(), s.skip_intro), ("60", true));
        assert!(on(&t.mods()).is_empty());

        let mine = store.all().into_iter().find(|p| p.name == MINE).unwrap();
        let done = apply(&mine, &t.mods(), &mut s, &mut store);
        assert!(!done.kept_mine, "Speedrun describes the setup: nothing more to keep");
        assert_eq!(on(&t.mods()), ["Kerosene.asi", "ViceHook.dll"]);
        assert_eq!((s.frame_rate.as_str(), s.skip_intro), ("120", false));
        assert_eq!(store.active, MINE);
    }

    #[test]
    fn the_store_reads_back_what_it_writes_and_skips_what_it_cannot_read() {
        let mut store = Store { active: "Drift".into(), ..Store::default() };
        store.keep(Profile {
            name: "Drift".into(),
            about: "Cars only".into(),
            builtin: false,
            mods: Mods::Only(vec!["Kerosene.asi".into(), "Drift.asi".into()]),
            mod_menu: Some(true),
            skip_intro: None,
            frame_rate: Some("uncap".into()),
            upscaler_scale: Some(String::new()),
        });
        store.own = Own { frame_rate: Some("144".into()), upscaler_scale: Some(String::new()), skip_intro: Some(false) };
        store.keep(Profile { name: "Bare".into(), mods: Mods::AllOff, ..store.custom[0].clone() });
        let back = Store::parse(&store.to_text());
        assert_eq!(back, store);

        let odd = Store::parse("active=X\n[Vanilla]\nmods=*on\n[Mine]\nframe_rate=999\nmods=*on\nnonsense\n=\n");
        assert_eq!(odd.custom.len(), 1, "a built-in's name is not taken");
        assert_eq!(odd.custom[0].frame_rate, None, "not a frame rate the launcher offers");
        assert_eq!(odd.custom[0].mods, Mods::AllOn);
    }

    #[test]
    fn the_file_saved_by_notepad_loads_and_a_missing_one_is_empty() {
        let t = Temp::new("load");
        assert_eq!(Store::load(&t.0), Ok(Store::default()));
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"active=Mine\r\n[Mine]\r\nmods=*off\r\n");
        std::fs::write(t.0.join(FILE), bytes).unwrap();
        let store = Store::load(&t.0).unwrap();
        assert_eq!(store.active, "Mine", "the UTF-8 mark is not part of the first key");
        assert_eq!(store.custom.len(), 1);
        store.save(&t.0).unwrap();
        assert_eq!(Store::load(&t.0).unwrap(), store);
        assert!(!t.0.join(format!("{FILE}.new")).exists());
    }

    #[test]
    fn a_mod_that_cannot_be_renamed_is_reported_not_fatal() {
        let t = Temp::new("fail");
        t.put("Kerosene.asi");
        let mods = t.mods();
        // Gone before the rename: the rename fails.
        std::fs::remove_file(t.0.join("mods").join("Kerosene.asi")).unwrap();
        let mut store = Store::default();
        let done = apply(&by_name("Vanilla"), &mods, &mut Settings::default(), &mut store);
        assert_eq!(done.failed.len(), 1);
        assert!(done.describe("Vanilla").contains("could not be changed"));
    }

    /// A profile's cap, render size and intro hold while it is on: your own
    /// are kept before it takes them, and come back when the next one says
    /// nothing of them.
    #[test]
    fn your_own_cap_comes_back_when_a_profile_that_set_it_is_left() {
        let t = Temp::new("own-cap");
        for n in ["Kerosene.asi", "GG-Extras.asi"] {
            t.put(n);
        }
        let mut s = Settings { frame_rate: "144".into(), upscaler_scale: "balanced".into(), skip_intro: false, ..Settings::default() };
        s.mod_menu = true;
        let mut store = Store::default();
        // Every mod on: "Chaos" describes the mods, and says nothing of a cap.
        assert!(matches(&by_name("Chaos"), &t.mods(), &s));
        let done = apply(&by_name("Speedrun"), &t.mods(), &mut s, &mut store);
        assert_eq!((s.frame_rate.as_str(), s.skip_intro), ("60", true));
        assert!(done.kept_mine, "your setup is kept before its cap is taken");
        let said = done.describe("Speedrun");
        assert!(said.contains("Frame-rate cap: 60") && said.contains("Intro skipped"), "{said}");
        // On to one that names neither: yours again.
        let done = apply(&by_name("Chaos"), &t.mods(), &mut s, &mut store);
        assert_eq!((s.frame_rate.as_str(), s.skip_intro, s.upscaler_scale.as_str()), ("144", false, "balanced"));
        assert!(!done.kept_mine && done.describe("Chaos").contains("Frame-rate cap: 144"));
        // The way back holds over a restart of the launcher.
        store = Store::parse(&store.to_text());
        // One after the other: the first one's values never become yours.
        apply(&by_name("Speedrun"), &t.mods(), &mut s, &mut store);
        apply(&by_name("Cinematic"), &t.mods(), &mut s, &mut store);
        assert_eq!((s.frame_rate.as_str(), s.upscaler_scale.as_str()), ("144", "quality"));
        let mine = store.custom.iter().find(|p| p.name == MINE).cloned().expect("kept");
        assert_eq!((mine.frame_rate.as_deref(), mine.upscaler_scale.as_deref(), mine.skip_intro), (Some("144"), Some("balanced"), Some(false)));
        apply(&mine, &t.mods(), &mut s, &mut store);
        assert_eq!((s.frame_rate.as_str(), s.upscaler_scale.as_str(), s.skip_intro), ("144", "balanced", false));
        // A cap changed by hand while a profile is on is yours.
        apply(&by_name("Speedrun"), &t.mods(), &mut s, &mut store);
        s.frame_rate = "90".into();
        apply(&by_name("Vanilla"), &t.mods(), &mut s, &mut store);
        assert_eq!(s.frame_rate, "90");
    }

    /// From one of the launcher's profiles to another, in any order: "My
    /// setup" keeps the mods and the menu you had before the first.
    #[test]
    fn my_setup_keeps_your_mods_from_one_profile_to_the_next() {
        for (first, then) in [("Vanilla", "Speedrun"), ("Vanilla", "Cinematic"), ("Speedrun", "Cinematic"), ("Speedrun", "Vanilla")] {
            let t = Temp::new(&format!("mine-{first}-{then}"));
            for n in ["ViceHook.dll", "Kerosene.asi", "Other.asi", "Achievements.dll.off"] {
                t.put(n);
            }
            let before = on(&t.mods());
            let mut s = Settings { frame_rate: "144".into(), upscaler_scale: "balanced".into(), mod_menu: true, ..Settings::default() };
            let mut store = Store::default();
            apply(&by_name(first), &t.mods(), &mut s, &mut store);
            apply(&by_name(then), &t.mods(), &mut s, &mut store);
            let mine = store.custom.iter().find(|p| p.name == MINE).cloned().expect("kept");
            apply(&mine, &t.mods(), &mut s, &mut store);
            assert_eq!(on(&t.mods()), before, "{first}, {then}");
            assert!(s.mod_menu, "{first}, {then}");
            assert_eq!((s.frame_rate.as_str(), s.upscaler_scale.as_str()), ("144", "balanced"), "{first}, {then}");
        }
    }

    /// A profile of your own holds your own values: leaving it never brings
    /// an older cap back, and "My setup" stays what it was.
    #[test]
    fn leaving_a_profile_of_your_own_changes_no_cap() {
        let t = Temp::new("own-profile");
        for n in ["Kerosene.asi", "GG-Extras.asi.off"] {
            t.put(n);
        }
        let mut s = Settings { frame_rate: "60".into(), upscaler_scale: "balanced".into(), mod_menu: true, ..Settings::default() };
        let mut store = Store::default();
        apply(&by_name("Vanilla"), &t.mods(), &mut s, &mut store);
        let mine = store.custom.iter().find(|p| p.name == MINE).cloned().expect("kept");
        // Changed since, and saved as a profile of your own.
        s.frame_rate = "144".into();
        s.upscaler_scale = "quality".into();
        store.keep(capture("Night", &t.mods(), &s));
        store.active = "Night".into();
        for then in ["Chaos", "Speedrun", "Chaos"] {
            apply(&by_name(then), &t.mods(), &mut s, &mut store);
        }
        assert_eq!((s.frame_rate.as_str(), s.upscaler_scale.as_str()), ("144", "quality"));
        assert_eq!(store.custom.iter().find(|p| p.name == MINE), Some(&mine));
    }

    /// The file as the builds before `own_*` wrote it, a profile of the
    /// launcher's in use: "My setup" stays whole, and your own cap comes
    /// back from it.
    #[test]
    fn an_older_profiles_file_keeps_my_setup_whole() {
        for (first, then) in [("Speedrun", "Cinematic"), ("Cinematic", "Speedrun"), ("Speedrun", "Chaos"), ("Speedrun", "Vanilla")] {
            let t = Temp::new(&format!("older-{first}-{then}"));
            for n in ["ViceHook.dll", "Kerosene.asi", "Other.asi", "Achievements.dll.off"] {
                t.put(n);
            }
            let mut s = Settings { frame_rate: "144".into(), upscaler_scale: "balanced".into(), mod_menu: true, skip_intro: false, ..Settings::default() };
            let mut store = Store::default();
            apply(&by_name(first), &t.mods(), &mut s, &mut store);
            store.own = Own::default();
            let mut store = Store::parse(&store.to_text());
            let mine = store.custom.iter().find(|p| p.name == MINE).cloned().expect("kept");
            apply(&by_name(then), &t.mods(), &mut s, &mut store);
            assert_eq!(store.custom.iter().find(|p| p.name == MINE), Some(&mine), "{first}, {then}");
            if then == "Chaos" || then == "Vanilla" {
                assert_eq!((s.frame_rate.as_str(), s.skip_intro), ("144", false), "{first}, {then}");
            }
        }
    }
}
