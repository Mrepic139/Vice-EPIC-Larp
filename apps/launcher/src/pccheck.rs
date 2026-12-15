//! The PC check: the Windows settings that bear on how smoothly the game
//! runs, read (never changed) where Windows keeps them, each with what it
//! does and the Settings page that changes it; and the power plan while
//! playing, the one thing the launcher may change for the player, put back
//! when the game ends (or at the launcher's next start, should it end first).
//!
//! larp.exe already runs itself above normal priority and opts out of
//! Windows' power throttling (`larp_hle::runtime`), so neither is here.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::run::Wake;

/// Windows' own power plans, by the GUID every copy of Windows gives them.
pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

/// The power plan while playing (`Settings::power_plan`).
pub const POWER_PLANS: &[crate::config::Choice] = &[
    ("keep", "Leave it as it is"),
    ("high", "High performance while playing"),
];

/// The file that holds the plan to put back while the game runs on another.
pub const RESTORE_FILE: &str = "power-plan.restore";

/// How a setting stands against what the check suggests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Look,
    Unknown,
}

/// One line of the check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: &'static str,
    /// What Windows has, in a word or two.
    pub state: String,
    pub verdict: Verdict,
    pub about: String,
    /// The Settings page that changes it (`ms-settings:` link).
    pub open: &'static str,
}

/// What the check reads, so the verdicts are tested off Windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Readings {
    /// `AutoGameModeEnabled`: none when Windows never wrote it (on).
    pub game_mode: Option<u32>,
    /// `HistoricalCaptureEnabled`: none when never written (off).
    pub background_recording: Option<u32>,
    /// The active plan's GUID, lower case, and its name.
    pub plan: Option<(String, String)>,
    pub cpu: Option<String>,
    pub logical: usize,
    /// `HwSchMode`: 2 hardware-accelerated GPU scheduling on, 1 off; none
    /// when Windows never wrote it (the driver's own default).
    pub hags: Option<u32>,
    /// The display drivers Windows has installed.
    pub drivers: Vec<Driver>,
}

/// Where Windows keeps hardware scheduling's switch.
const GRAPHICS_DRIVERS: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";

/// Where Windows keeps each display adapter's driver: a numbered key
/// (`0000`, `0001`, ...) for each adapter it has set up.
const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// The driver's age past which the check asks for a look (six months).
pub const DRIVER_OLD_DAYS: i64 = 183;

/// A display driver Windows has installed, as its class key names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Driver {
    /// `DriverDesc`: the card's name (`AMD Radeon RX 9070 XT`).
    pub desc: String,
    /// `DriverVersion`: `32.0.21025.10016`, as DXGI gives it.
    pub version: String,
    /// `DriverDate`: `3-20-2025`, month first.
    pub date: Option<String>,
    /// `RadeonSoftwareVersion`: AMD's own number for the package (`25.3.1`).
    pub radeon: Option<String>,
}

/// `DriverDate` (`3-20-2025`, month, day, year, as Windows writes it) in
/// days since 1970; none when it is not a date.
pub fn driver_day(date: &str) -> Option<i64> {
    let mut parts = date.trim().split('-').map(|p| p.trim().parse::<i64>().ok());
    let (m, d, y) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1990..=2200).contains(&y) {
        return None;
    }
    Some(crate::played::days_from_civil(y, m, d))
}

/// The display drivers in the class key, in its order.
fn drivers() -> Vec<Driver> {
    (0..32)
        .filter_map(|i| {
            let key = format!(r"{DISPLAY_CLASS}\{i:04}");
            let read = |name| sys::text(sys::Hive::Machine, &key, name).map(|v| v.trim().to_owned());
            Some(Driver {
                desc: read("DriverDesc")?,
                version: read("DriverVersion")?,
                date: read("DriverDate"),
                radeon: read("RadeonSoftwareVersion").filter(|v| !v.is_empty()),
            })
        })
        .collect()
}

impl Readings {
    /// This PC's, as Windows has them now.
    pub fn now() -> Self {
        // The preview off Windows: a PC with something to show.
        #[cfg(all(feature = "preview", not(windows)))]
        return Self {
            game_mode: None,
            background_recording: Some(1),
            plan: Some((BALANCED.into(), "Balanced".into())),
            cpu: Some("AMD Ryzen 7 9700X 8-Core Processor".into()),
            logical: 16,
            hags: Some(1),
            drivers: vec![Driver {
                desc: "AMD Radeon RX 9070 XT".into(),
                version: "32.0.21025.10016".into(),
                date: Some("3-20-2025".into()),
                radeon: Some("25.3.1".into()),
            }],
        };
        #[cfg_attr(all(feature = "preview", not(windows)), allow(unreachable_code))]
        Self {
            game_mode: sys::dword(sys::Hive::User, r"Software\Microsoft\GameBar", "AutoGameModeEnabled"),
            background_recording: sys::dword(
                sys::Hive::User,
                r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                "HistoricalCaptureEnabled",
            ),
            plan: active_plan(),
            cpu: cpu_name(),
            logical: logical(),
            hags: sys::dword(sys::Hive::Machine, GRAPHICS_DRIVERS, "HwSchMode"),
            drivers: drivers(),
        }
    }

    /// The driver of the card named `name` whose driver DXGI gave as
    /// `version`: the one of that version (AMD's one package serves its
    /// cards and Ryzen graphics alike), else the one of that name.
    pub fn driver_of(&self, name: &str, version: Option<&str>) -> Option<&Driver> {
        version
            .and_then(|v| self.drivers.iter().find(|d| d.version == v))
            .or_else(|| self.drivers.iter().find(|d| d.desc.trim().eq_ignore_ascii_case(name.trim())))
    }

    /// The rows Glass adds after [`Readings::items`]: hardware scheduling,
    /// and the driver of `card` (none without one) against `today`, in
    /// days since 1970.
    pub fn more_items(&self, card: Option<&crate::gpu::Card>, today: i64) -> Vec<Item> {
        let mut items = Vec::new();
        let vendor = card.map(|c| c.vendor);
        let (state, verdict, about) = match self.hags {
            Some(2) => (
                "On".to_owned(),
                Verdict::Good,
                "The graphics card schedules its own work. AMD asks for this with FSR frame generation on Windows 11.".to_owned(),
            ),
            Some(_) => (
                "Off".to_owned(),
                Verdict::Look,
                match vendor {
                    Some(crate::gpu::NVIDIA) => "Off: NVIDIA's DLSS frame generation needs it on. Turning it on takes a restart.",
                    _ => "Off: AMD asks for it on with FSR frame generation on Windows 11. Turning it on takes a restart.",
                }
                .to_owned(),
            ),
            None => (
                "Not set".to_owned(),
                Verdict::Unknown,
                "Windows has no choice saved for it, so the driver's own default holds. Open shows which.".to_owned(),
            ),
        };
        items.push(Item {
            name: "Hardware-accelerated GPU scheduling",
            state,
            verdict,
            about,
            open: "ms-settings:display-advancedgraphics",
        });
        let Some(card) = card else { return items };
        let open = match card.vendor {
            crate::gpu::AMD => "https://www.amd.com/en/support/download/drivers.html",
            crate::gpu::NVIDIA => "https://www.nvidia.com/en-us/drivers/",
            crate::gpu::INTEL => "https://www.intel.com/content/www/us/en/download-center/home.html",
            _ => "ms-settings:windowsupdate",
        };
        let version = card.driver_text();
        let item = match self.driver_of(&card.name, version.as_deref()) {
            Some(driver) => {
                let shown = driver.radeon.clone().unwrap_or_else(|| driver.version.clone());
                let named = match &driver.radeon {
                    Some(v) => format!("Adrenalin {v}"),
                    None => format!("Driver {}", driver.version),
                };
                match driver.date.as_deref().and_then(driver_day) {
                    Some(day) => {
                        let secs = |d: i64| u64::try_from(d.max(0) * 86_400).unwrap_or(0);
                        let when = format!(
                            "{}, from {} ({})",
                            named,
                            crate::fmt::date(secs(day)),
                            crate::fmt::ago(secs(day).max(1), secs(today))
                        );
                        if today - day > DRIVER_OLD_DAYS {
                            Item {
                                name: "Graphics driver",
                                state: shown,
                                verdict: Verdict::Look,
                                about: format!("{when}. Over six months old: newer drivers carry fixes for new games and for FSR. Open goes to the card maker's driver page."),
                                open,
                            }
                        } else {
                            Item {
                                name: "Graphics driver",
                                state: shown,
                                verdict: Verdict::Good,
                                about: format!("{when}. Recent enough."),
                                open,
                            }
                        }
                    }
                    None => Item {
                        name: "Graphics driver",
                        state: shown,
                        verdict: Verdict::Unknown,
                        about: format!("{named}. Windows did not say when it was made."),
                        open,
                    },
                }
            }
            None => Item {
                name: "Graphics driver",
                state: "Not known".into(),
                verdict: Verdict::Unknown,
                about: "Windows did not say which driver the card has.".into(),
                open,
            },
        };
        items.push(item);
        items
    }

    /// A Ryzen with 3D V-Cache on one of two dies: AMD's V-Cache driver
    /// parks the other die's cores for a game, which the Balanced plan
    /// allows and High performance stops.
    /// Known by its model (7900X3D, 7950X3D, 9900X3D, 9950X3D), so one
    /// with SMT off counts too; an X3D not known yet, by its 17 threads up.
    pub fn two_die_x3d(&self) -> bool {
        let Some(name) = self.cpu.as_deref().map(str::to_ascii_uppercase) else {
            return false;
        };
        let Some(at) = name.find("X3D") else {
            return false;
        };
        let digits = name[..at].bytes().rev().take_while(u8::is_ascii_digit).count();
        let model = &name[at - digits..at];
        matches!(model, "7900" | "7950" | "9900" | "9950") || self.logical > 16
    }

    pub fn items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        let game_mode = self.game_mode.is_none_or(|v| v != 0);
        items.push(Item {
            name: "Game Mode",
            state: on_off(game_mode).into(),
            verdict: if game_mode { Verdict::Good } else { Verdict::Look },
            about: if game_mode {
                "Windows holds back updates and background work while a game runs.".into()
            } else {
                "Off: Windows Update and background work may run during play. Turning it on is Microsoft's own suggestion for games.".into()
            },
            open: "ms-settings:gaming-gamemode",
        });
        let recording = self.background_recording.is_some_and(|v| v != 0);
        items.push(Item {
            name: "Background recording",
            state: on_off(recording).into(),
            verdict: if recording { Verdict::Look } else { Verdict::Good },
            about: if recording {
                "\"Record what happened\" keeps the last minutes of play in video all the time, on the graphics card's encoder. Off frees it.".into()
            } else {
                "Game Bar is not recording play in the background.".into()
            },
            open: "ms-settings:gaming-gamedvr",
        });
        let (state, verdict, about) = match &self.plan {
            Some((guid, name)) if guid == POWER_SAVER => (
                name.clone(),
                Verdict::Look,
                "Power saver holds the processor's clocks back: the game gets slower frames.".to_owned(),
            ),
            Some((guid, name)) if guid == BALANCED && self.two_die_x3d() => (
                name.clone(),
                Verdict::Good,
                "Right for this X3D Ryzen: AMD's V-Cache driver needs Balanced to keep the game on the cache die.".to_owned(),
            ),
            Some((guid, name)) if guid != BALANCED && self.two_die_x3d() => (
                name.clone(),
                Verdict::Look,
                "AMD asks for Balanced on X3D Ryzens with two dies: other plans stop the driver parking the die without the cache.".to_owned(),
            ),
            Some((_, name)) => (
                name.clone(),
                Verdict::Good,
                "Fine for play. The Play page can switch to High performance while the game runs.".to_owned(),
            ),
            None => ("Not known".into(), Verdict::Unknown, "Windows did not say which plan is on.".into()),
        };
        items.push(Item {
            name: "Power plan",
            state,
            verdict,
            about,
            open: "ms-settings:powersleep",
        });
        items
    }
}

pub(crate) fn cpu_name() -> Option<String> {
    sys::text(sys::Hive::Machine, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
        .map(|s| s.trim().to_owned())
}

/// This PC's Windows as its registry names it: `Windows 11 24H2, build
/// 26100.2605`; none off Windows or when it does not say.
pub fn windows_version() -> Option<String> {
    // The preview off Windows: a stand-in, said to be one.
    #[cfg(all(feature = "preview", not(windows)))]
    return Some("Windows 11 24H2, build 26100.2605 (preview stand-in)".into());
    #[cfg_attr(all(feature = "preview", not(windows)), allow(unreachable_code))]
    {
        const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        windows_words(
            sys::text(sys::Hive::Machine, NT, "DisplayVersion"),
            sys::text(sys::Hive::Machine, NT, "CurrentBuild"),
            sys::dword(sys::Hive::Machine, NT, "UBR"),
        )
    }
}

/// Windows in words from its registry values: the release (`24H2`), the
/// build and its update number. Windows 11 still says 10 in its own name
/// values: it is known by its build, 22000 and up.
pub fn windows_words(release: Option<String>, build: Option<String>, update: Option<u32>) -> Option<String> {
    let build = build.map(|b| b.trim().to_owned()).filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))?;
    let number: u32 = build.parse().ok()?;
    let name = if number >= 22_000 { "Windows 11" } else { "Windows 10" };
    let release = release
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
        .map(|r| format!(" {r}"))
        .unwrap_or_default();
    let update = update.map(|u| format!(".{u}")).unwrap_or_default();
    Some(format!("{name}{release}, build {build}{update}"))
}

fn logical() -> usize {
    std::thread::available_parallelism().map_or(0, |n| n.get())
}

fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

/// The plans `powercfg /list` names: GUID (lower case), name, and whether
/// it is the active one. Every line with a GUID is a plan; its name is in
/// the brackets after it, and the active one ends with `*`. The GUIDs are
/// the same in every language; the names come in the PC's own.
pub fn parse_plans(list: &str) -> Vec<(String, String, bool)> {
    list.lines()
        .filter_map(|line| {
            let line = line.trim();
            let at = (0..line.len().saturating_sub(35))
                .find(|&i| line.is_char_boundary(i) && line.get(i..i + 36).is_some_and(is_guid))?;
            let guid = line[at..at + 36].to_ascii_lowercase();
            let rest = &line[at + 36..];
            let name = match (rest.find('('), rest.rfind(')')) {
                (Some(a), Some(b)) if b > a => rest[a + 1..b].trim().to_owned(),
                _ => String::new(),
            };
            let name = if name.is_empty() { known_name(&guid).to_owned() } else { name };
            Some((guid, name, rest.trim_end().ends_with('*')))
        })
        .collect()
}

/// This PC's plans, as `powercfg /list` names them (none: it did not answer).
pub fn plans() -> Vec<(String, String, bool)> {
    sys::powercfg(&["/list"]).map(|out| parse_plans(&out)).unwrap_or_default()
}

/// The check's readings, read on a thread of their own (`powercfg` takes a
/// moment) the first time the card is shown, and again on "Check again".
#[derive(Default)]
pub struct Reader {
    slot: Arc<Mutex<Option<Readings>>>,
    reading: Arc<AtomicBool>,
}

impl Reader {
    /// The readings, if read; starts reading them if not.
    pub fn get(&self, wake: &Wake) -> Option<Readings> {
        let have = self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if have.is_none() {
            self.read(wake);
        }
        have
    }

    pub fn reading(&self) -> bool {
        self.reading.load(Ordering::Acquire)
    }

    /// Reads them again (the readings so far stay until the new ones come).
    pub fn read(&self, wake: &Wake) {
        if self.reading.swap(true, Ordering::AcqRel) {
            return;
        }
        let (slot, reading, wake) = (Arc::clone(&self.slot), Arc::clone(&self.reading), Arc::clone(wake));
        std::thread::spawn(move || {
            let readings = Readings::now();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(readings);
            reading.store(false, Ordering::Release);
            wake();
        });
    }
}

/// The active plan's GUID and name.
pub fn active_plan() -> Option<(String, String)> {
    active_of(&plans())
}

fn active_of(plans: &[(String, String, bool)]) -> Option<(String, String)> {
    plans.iter().find(|p| p.2).map(|(g, n, _)| (g.clone(), n.clone()))
}

fn known_name(guid: &str) -> &'static str {
    match guid {
        BALANCED => "Balanced",
        HIGH_PERFORMANCE => "High performance",
        POWER_SAVER => "Power saver",
        ULTIMATE => "Ultimate Performance",
        _ => "Custom plan",
    }
}

/// What starting the game does to the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanStep {
    /// Switch to `to`, putting `from` back afterwards.
    Switch { from: String, to: String },
    /// Leave it, and say why (none: nothing worth saying).
    Leave(Option<&'static str>),
}

/// The step for `choice` on a PC whose active plan is `active`.
pub fn plan_step(choice: &str, active: Option<&str>, readings: &Readings, high_there: bool) -> PlanStep {
    if choice != "high" {
        return PlanStep::Leave(None);
    }
    let Some(active) = active else {
        return PlanStep::Leave(Some("power plan left as it is: Windows did not say which is on"));
    };
    if readings.two_die_x3d() {
        return PlanStep::Leave(Some(
            "power plan left on Balanced: this X3D Ryzen's V-Cache driver needs it",
        ));
    }
    if active == HIGH_PERFORMANCE || active == ULTIMATE {
        return PlanStep::Leave(None);
    }
    // A plan of the player's own (a copy of Ultimate Performance, a tuned
    // one) is theirs: only Windows' Balanced and Power saver are switched.
    if active != BALANCED && active != POWER_SAVER {
        return PlanStep::Leave(Some("power plan left as it is: it is one of your own"));
    }
    if !high_there {
        return PlanStep::Leave(Some(
            "power plan left as it is: this PC has no High performance plan",
        ));
    }
    PlanStep::Switch {
        from: active.to_owned(),
        to: HIGH_PERFORMANCE.to_owned(),
    }
}

/// The restore file's text: the plan to put back, then the one set.
pub fn restore_text(from: &str, to: &str) -> String {
    format!("{from}\n{to}\n")
}

/// The plan to put back from the restore file's text, and the plan the
/// launcher set; none unless both are GUIDs.
pub fn parse_restore(text: &str) -> Option<(String, String)> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let from = lines.next()?.to_ascii_lowercase();
    let to = lines.next()?.to_ascii_lowercase();
    (is_guid(&from) && is_guid(&to)).then_some((from, to))
}

pub fn is_guid(s: &str) -> bool {
    let groups: Vec<&str> = s.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| {
            g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Whether to put `from` back: only while the plan the launcher set is still
/// the active one, so a plan the player picked since stays.
pub fn should_restore(active: Option<&str>, set: &str) -> bool {
    active.is_some_and(|a| a.eq_ignore_ascii_case(set))
}

pub fn restore_path(root: &Path) -> PathBuf {
    root.join(RESTORE_FILE)
}

/// Before the game starts: switches the plan if the choice asks, keeping
/// the one to put back; the line for the run's log, if any.
pub fn before_play(choice: &str, root: &Path) -> Option<String> {
    if choice != "high" {
        return None;
    }
    let readings = Readings {
        cpu: cpu_name(),
        logical: logical(),
        ..Readings::default()
    };
    let plans = plans();
    let active = active_of(&plans).map(|(g, _)| g);
    let high_there = plans.iter().any(|p| p.0 == HIGH_PERFORMANCE);
    match plan_step(choice, active.as_deref(), &readings, high_there) {
        PlanStep::Leave(why) => why.map(str::to_owned),
        PlanStep::Switch { from, to } => {
            if let Err(e) = std::fs::write(restore_path(root), restore_text(&from, &to)) {
                return Some(format!("power plan left as it is: {e}"));
            }
            if sys::set_plan(&to) {
                Some(format!("power plan: High performance while playing (back to {} after)", known_or(&from)))
            } else {
                let _ = std::fs::remove_file(restore_path(root));
                Some("power plan left as it is: Windows refused the switch".into())
            }
        }
    }
}

fn known_or(guid: &str) -> String {
    let name = known_name(guid);
    if name == "Custom plan" { "your plan".into() } else { name.into() }
}

/// After the game (or at the launcher's start): puts the plan back if the
/// restore file is there; the line for the log, if any.
pub fn after_play(root: &Path) -> Option<String> {
    let path = restore_path(root);
    let text = std::fs::read_to_string(&path).ok()?;
    let Some((from, set)) = parse_restore(&text) else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    // Windows not saying which plan is on is not a change: the file stays,
    // and the next start or game end tries again.
    let Some(active) = active_plan().map(|(g, _)| g) else {
        return Some("power plan: Windows did not say which plan is on; tried again later".into());
    };
    let _ = std::fs::remove_file(&path);
    if !should_restore(Some(&active), &set) {
        return Some("power plan: changed during play, so it stays as it is now".into());
    }
    if sys::set_plan(&from) {
        Some(format!("power plan: back to {}", known_or(&from)))
    } else {
        Some("power plan: Windows refused to switch back; Settings > Power can".into())
    }
}

/// Opens a Settings page (`ms-settings:` link).
pub fn open_settings(link: &str) {
    if link.starts_with("ms-settings:") {
        sys::open(link);
    }
}

#[cfg(windows)]
mod sys {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    pub enum Hive {
        User,
        Machine,
    }

    fn key(hive: &Hive) -> HKEY {
        match hive {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
        }
    }

    pub fn dword(hive: Hive, path: &str, name: &str) -> Option<u32> {
        let (path, name) = (HSTRING::from(path), HSTRING::from(name));
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: the buffer and its size are this function's own.
        let status = unsafe {
            RegGetValueW(
                key(&hive),
                PCWSTR(path.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&mut size),
            )
        };
        (status == ERROR_SUCCESS).then_some(value)
    }

    pub fn text(hive: Hive, path: &str, name: &str) -> Option<String> {
        let (path, name) = (HSTRING::from(path), HSTRING::from(name));
        let mut buf = vec![0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: the buffer and its size in bytes are this function's own.
        let status = unsafe {
            RegGetValueW(
                key(&hive),
                PCWSTR(path.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let len = (size as usize / 2).min(buf.len());
        let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn powercfg(args: &[&str]) -> Option<String> {
        let out = Command::new("powercfg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn set_plan(guid: &str) -> bool {
        Command::new("powercfg.exe")
            .args(["/setactive", guid])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success())
    }

    pub fn open(link: &str) {
        let _ = Command::new("explorer.exe").arg(link).spawn();
    }
}

#[cfg(not(windows))]
mod sys {
    pub enum Hive {
        User,
        Machine,
    }

    pub fn dword(_: Hive, _: &str, _: &str) -> Option<u32> {
        None
    }

    pub fn text(_: Hive, _: &str, _: &str) -> Option<String> {
        None
    }

    pub fn powercfg(_: &[&str]) -> Option<String> {
        None
    }

    pub fn set_plan(_: &str) -> bool {
        false
    }

    pub fn open(_: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radeon(vendor: u32, driver: Option<u64>) -> crate::gpu::Card {
        crate::gpu::Card {
            name: "AMD Radeon RX 9070 XT".into(),
            vendor,
            device: 0x7550,
            vram_mb: 16_304,
            driver,
        }
    }

    /// 32.0.21025.10016 in DXGI's four 16-bit parts.
    const DXGI_32_0_21025_10016: u64 = (32 << 48) | (21_025 << 16) | 10_016;

    fn installed() -> Vec<Driver> {
        vec![
            Driver {
                desc: "AMD Radeon(TM) Graphics".into(),
                version: "31.0.24027.1012".into(),
                date: Some("1-10-2024".into()),
                radeon: None,
            },
            Driver {
                desc: "AMD Radeon RX 9070 XT".into(),
                version: "32.0.21025.10016".into(),
                date: Some("3-20-2025".into()),
                radeon: Some("25.3.1".into()),
            },
        ]
    }

    #[test]
    fn driver_dates_are_read_month_first() {
        assert_eq!(driver_day("3-20-2025"), Some(crate::played::days_from_civil(2025, 3, 20)));
        assert_eq!(driver_day(" 12-1-2024 "), Some(crate::played::days_from_civil(2024, 12, 1)));
        for bad in ["", "20-3-2025", "3-20", "3-20-2025-1", "a-b-c", "3-32-2025", "0-1-2025", "3-20-1900"] {
            assert_eq!(driver_day(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_cards_driver_is_found_by_version_then_name() {
        let pc = Readings { drivers: installed(), ..Readings::default() };
        assert_eq!(pc.driver_of("whatever", Some("32.0.21025.10016")).map(|d| d.radeon.as_deref()), Some(Some("25.3.1")));
        assert_eq!(pc.driver_of("AMD Radeon RX 9070 XT ", None).map(|d| d.version.as_str()), Some("32.0.21025.10016"));
        assert_eq!(pc.driver_of("amd radeon(tm) graphics", Some("1.2.3.4")).map(|d| d.version.as_str()), Some("31.0.24027.1012"));
        assert!(pc.driver_of("NVIDIA GeForce RTX 4070", Some("1.2.3.4")).is_none());
    }

    #[test]
    fn scheduling_and_driver_rows_say_what_to_look_at() {
        let card = radeon(crate::gpu::AMD, Some(DXGI_32_0_21025_10016));
        assert_eq!(card.driver_text().as_deref(), Some("32.0.21025.10016"));
        let made = crate::played::days_from_civil(2025, 3, 20);
        let pc = |hags| Readings { hags, drivers: installed(), ..Readings::default() };

        let rows = pc(Some(2)).more_items(Some(&card), made + 30);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].state.as_str(), rows[0].verdict), ("On", Verdict::Good));
        assert_eq!(rows[0].open, "ms-settings:display-advancedgraphics");
        assert_eq!((rows[1].state.as_str(), rows[1].verdict), ("25.3.1", Verdict::Good));
        assert!(rows[1].about.starts_with("Adrenalin 25.3.1, from 20 Mar 2025"), "{}", rows[1].about);
        assert!(rows[1].open.starts_with("https://www.amd.com/"));

        let rows = pc(Some(1)).more_items(Some(&card), made + DRIVER_OLD_DAYS + 1);
        assert_eq!((rows[0].state.as_str(), rows[0].verdict), ("Off", Verdict::Look));
        assert!(rows[0].about.contains("FSR frame generation"));
        assert_eq!(rows[1].verdict, Verdict::Look);
        assert!(rows[1].about.contains("Over six months old"), "{}", rows[1].about);
        // Exactly six months is still recent.
        assert_eq!(pc(Some(2)).more_items(Some(&card), made + DRIVER_OLD_DAYS)[1].verdict, Verdict::Good);

        let nvidia = crate::gpu::Card { name: "NVIDIA GeForce RTX 4070".into(), vendor: crate::gpu::NVIDIA, ..radeon(0, None) };
        let rows = pc(Some(1)).more_items(Some(&nvidia), made);
        assert!(rows[0].about.contains("DLSS frame generation"));
        assert_eq!((rows[1].state.as_str(), rows[1].verdict), ("Not known", Verdict::Unknown));
        assert!(rows[1].open.starts_with("https://www.nvidia.com/"));

        // Not written: the driver's default, not a fault.
        let rows = pc(None).more_items(None, made);
        assert_eq!(rows.len(), 1, "no card, no driver row");
        assert_eq!((rows[0].state.as_str(), rows[0].verdict), ("Not set", Verdict::Unknown));

        // A driver without a date: named, not judged.
        let mut undated = pc(Some(2));
        undated.drivers[1].date = None;
        let rows = undated.more_items(Some(&card), made);
        assert_eq!((rows[1].verdict, rows[1].about.as_str()), (Verdict::Unknown, "Adrenalin 25.3.1. Windows did not say when it was made."));
    }

    #[test]
    fn windows_is_named_by_its_build() {
        let words = |r: Option<&str>, b: Option<&str>, u| windows_words(r.map(Into::into), b.map(Into::into), u);
        assert_eq!(words(Some("24H2"), Some("26100"), Some(2605)).as_deref(), Some("Windows 11 24H2, build 26100.2605"));
        assert_eq!(words(Some("22H2"), Some("19045"), Some(5737)).as_deref(), Some("Windows 10 22H2, build 19045.5737"));
        assert_eq!(words(None, Some("19041"), None).as_deref(), Some("Windows 10, build 19041"));
        assert_eq!(words(Some("24H2"), None, Some(1)), None);
        assert_eq!(words(Some("24H2"), Some("x"), Some(1)), None);
    }

    fn pc(cpu: &str, logical: usize) -> Readings {
        Readings {
            cpu: Some(cpu.into()),
            logical,
            ..Readings::default()
        }
    }

    #[test]
    fn plans_are_read_from_powercfg_in_any_language() {
        let en = "Existing Power Schemes (* Active)\r\n-----------------------------------\r\n\
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *\r\n\
Power Scheme GUID: 8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C  (High performance)\r\n\
Power Scheme GUID: 0fd5d1a3-1111-2222-3333-444455556666  (My (gaming) plan)\r\n";
        let plans = parse_plans(en);
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0], (BALANCED.into(), "Balanced".into(), true));
        assert_eq!(plans[1], (HIGH_PERFORMANCE.into(), "High performance".into(), false));
        assert_eq!(plans[2].1, "My (gaming) plan");
        assert_eq!(active_of(&plans), Some((BALANCED.into(), "Balanced".into())));
        // Another language, a name the console code page garbled, no brackets.
        let de = "GUID des Energieschemas: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (H\u{fffd}chstleistung) *\n\
GUID des Energieschemas: a1841308-3541-4fab-bc81-f71556f20b4a\n";
        let plans = parse_plans(de);
        assert_eq!(active_of(&plans).map(|p| p.0), Some(HIGH_PERFORMANCE.into()));
        assert_eq!(plans[1].1, "Power saver");
        assert!(parse_plans("").is_empty());
        assert!(active_of(&parse_plans("nothing here")).is_none());
    }

    #[test]
    fn only_two_die_x3d_ryzens_are_kept_on_balanced() {
        assert!(pc("AMD Ryzen 9 7950X3D 16-Core Processor", 32).two_die_x3d());
        assert!(pc("AMD Ryzen 9 9900X3D 12-Core Processor", 24).two_die_x3d());
        assert!(!pc("AMD Ryzen 7 9800X3D 8-Core Processor", 16).two_die_x3d());
        assert!(!pc("AMD Ryzen 9 9950X 16-Core Processor", 32).two_die_x3d());
    }

    #[test]
    fn the_plan_switches_only_when_asked_and_worth_it() {
        let plain = pc("AMD Ryzen 7 7700X 8-Core Processor", 16);
        assert_eq!(plan_step("keep", Some(BALANCED), &plain, true), PlanStep::Leave(None));
        assert_eq!(
            plan_step("high", Some(BALANCED), &plain, true),
            PlanStep::Switch { from: BALANCED.into(), to: HIGH_PERFORMANCE.into() }
        );
        assert_eq!(plan_step("high", Some(HIGH_PERFORMANCE), &plain, true), PlanStep::Leave(None));
        assert_eq!(plan_step("high", Some(ULTIMATE), &plain, true), PlanStep::Leave(None));
        assert!(matches!(plan_step("high", Some(BALANCED), &plain, false), PlanStep::Leave(Some(_))));
        assert!(matches!(plan_step("high", None, &plain, true), PlanStep::Leave(Some(_))));
        let x3d = pc("AMD Ryzen 9 7950X3D 16-Core Processor", 32);
        assert!(matches!(plan_step("high", Some(BALANCED), &x3d, true), PlanStep::Leave(Some(_))));
        // Power saver is Windows' too; a plan of the player's own is left.
        assert!(matches!(plan_step("high", Some(POWER_SAVER), &plain, true), PlanStep::Switch { .. }));
        let own = "11111111-2222-3333-4444-555555555555";
        assert!(matches!(plan_step("high", Some(own), &plain, true), PlanStep::Leave(Some(_))));
    }

    #[test]
    fn two_die_x3d_ryzens_are_known_with_smt_off_too() {
        for (name, threads, two) in [
            ("AMD Ryzen 9 7950X3D 16-Core Processor", 32, true),
            ("AMD Ryzen 9 7950X3D 16-Core Processor", 16, true),
            ("AMD Ryzen 9 7900X3D 12-Core Processor", 12, true),
            ("AMD Ryzen 9 9950X3D 16-Core Processor", 16, true),
            ("AMD Ryzen 9 9900X3D 12-Core Processor", 24, true),
            ("AMD Ryzen 7 9800X3D 8-Core Processor", 16, false),
            ("AMD Ryzen 7 7800X3D 8-Core Processor", 16, false),
            ("AMD Ryzen 7 5800X3D 8-Core Processor", 16, false),
            ("X3D", 8, false),
            ("AMD Ryzen 9 9950X 16-Core Processor", 32, false),
        ] {
            assert_eq!(pc(name, threads).two_die_x3d(), two, "{name} {threads}");
        }
    }

    #[test]
    fn the_restore_file_round_trips_and_refuses_anything_else() {
        let text = restore_text(BALANCED, HIGH_PERFORMANCE);
        assert_eq!(parse_restore(&text), Some((BALANCED.into(), HIGH_PERFORMANCE.into())));
        assert_eq!(parse_restore(&text.to_ascii_uppercase()), Some((BALANCED.into(), HIGH_PERFORMANCE.into())));
        assert_eq!(parse_restore("balanced\nhigh\n"), None);
        assert_eq!(parse_restore(BALANCED), None);
        assert_eq!(parse_restore(""), None);
        assert!(!is_guid("381b4222-f694-41f0-9685-ff5bb260df2"));
        assert!(!is_guid("381b4222-f694-41f0-9685-ff5bb260df2e & del"));
    }

    #[test]
    fn a_plan_changed_during_play_is_left_alone() {
        assert!(should_restore(Some(HIGH_PERFORMANCE), HIGH_PERFORMANCE));
        assert!(!should_restore(Some(POWER_SAVER), HIGH_PERFORMANCE));
        assert!(!should_restore(None, HIGH_PERFORMANCE));
    }

    #[test]
    fn the_check_flags_what_holds_the_game_back() {
        let mut r = pc("AMD Ryzen 7 7700X", 16);
        r.plan = Some((BALANCED.into(), "Balanced".into()));
        let items = r.items();
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|i| i.verdict == Verdict::Good), "Windows' defaults are fine: {items:?}");
        r.game_mode = Some(0);
        r.background_recording = Some(1);
        r.plan = Some((POWER_SAVER.into(), "Power saver".into()));
        assert!(r.items().iter().all(|i| i.verdict == Verdict::Look));
        let mut x3d = pc("AMD Ryzen 9 7950X3D", 32);
        x3d.plan = Some((HIGH_PERFORMANCE.into(), "High performance".into()));
        assert_eq!(x3d.items()[2].verdict, Verdict::Look);
        x3d.plan = None;
        assert_eq!(x3d.items()[2].verdict, Verdict::Unknown);
        assert!(r.items().iter().all(|i| i.open.starts_with("ms-settings:")));
    }
}
