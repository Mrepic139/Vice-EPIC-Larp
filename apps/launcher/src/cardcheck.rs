//! The card check: whether a graphics card of this PC can run the game at
//! all, said before the first Play. larp.exe stops at its start on a card
//! without mesh shaders or ray tracing (exit code 78), and nothing said so
//! before that.
//!
//! The cards are asked, never guessed from their names. As the FSR
//! pre-check (`crate::fsrprobe`), it runs in a process of its own:
//! `ViceLarp.exe --card-check` ([`ARG`]) makes a Direct3D 12 device on each
//! card, prints what it has ([`listing`]) and ends; the launcher reads its
//! lines ([`parse`]).
//!
//! It never stops a start, and says nothing unless every card answered and
//! none can run the game ([`judge`]): a wrong "can't" would be worse than
//! none. Not asked at all ([`worth_asking`]) on a Radeon known to have both,
//! under Wine (the answer there is a translation layer's), or where the game
//! has been played.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The launcher's argument that makes it the check.
pub const ARG: &str = "--card-check";

/// The longest it is given: a device a card, a second or two.
const LIMIT: Duration = Duration::from_secs(15);

/// Played this long through the launcher, the card can run the game: a
/// start that stops on the card counts a few seconds.
const PLAYED: u64 = 10 * 60;

/// The most cards taken, and the longest name.
const MAX_CARDS: usize = 16;
const NAME_MAX: usize = 128;

/// The option that starts the game on a card without ray tracing alone
/// (`Settings::old_card`), as its row on the Graphics page is named.
pub const OPTION: &str = "Old graphics card";

/// Which cards it is for, by example, under its row.
pub const EXAMPLES: &str = "Turn it on for: GTX 1650. No need: GTX 1660, RTX 20, RX 6000 and anything newer. Can't help: RX 500, RX 5000, \
                            Vega and GTX 10, which have no mesh shaders, the way the game draws its world.";

/// The cards that can, in a player's words.
pub const NEEDS: &str = "It needs at least a Radeon RX 6000 or GeForce RTX 20 card.";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a card answered; `None`: it could not be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub name: String,
    /// Direct3D 12 at feature level 12.0, the lowest larp makes a device at.
    pub d3d12: Option<bool>,
    pub mesh_shaders: Option<bool>,
    /// Ray tracing of any tier: larp runs from tier 1.0.
    pub ray_tracing: Option<bool>,
}

impl Asked {
    /// Whether larp starts on it; none when that is not known.
    fn runs(&self) -> Option<bool> {
        let all = [self.d3d12, self.mesh_shaders, self.ray_tracing];
        if all.contains(&Some(false)) {
            Some(false)
        } else if all.contains(&None) {
            None
        } else {
            Some(true)
        }
    }
}

/// The card that can't run the game, and what it lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cannot {
    pub name: String,
    lacks: &'static str,
    /// Only ray tracing is missing: [`OPTION`] starts the game on it.
    pub option: bool,
}

impl Cannot {
    /// The headline.
    pub fn title(&self) -> &'static str {
        if self.option { "This card needs one option on" } else { "This card can't run the game" }
    }

    /// The line under it: which card, what it lacks, what would do.
    pub fn line(&self) -> String {
        let Self { name, lacks, option } = self;
        if *option {
            format!("{name} has no {lacks}. {OPTION} on the Graphics page starts the game without it: not tested on such a card, it may freeze or crash.")
        } else {
            format!("{name} has no {lacks}, which the game is drawn with. {NEEDS}")
        }
    }

    /// The Ready list's line, under "Graphics card": the name is in
    /// [`Self::line`], and the strip under the scene is narrow.
    pub fn short(&self) -> &'static str {
        if self.option { "Option is off" } else { "Can't run the game" }
    }

    /// The Shaders card's line: larp.exe would only stop on the card again.
    pub fn shaders(&self) -> &'static str {
        if self.option {
            "Nothing to prepare yet: turn on Old graphics card on the Graphics page first."
        } else {
            "Nothing to prepare: this graphics card can't run the game."
        }
    }

    /// The hover: what the option does, or why nothing here helps.
    pub fn more(&self) -> String {
        let more = if self.option {
            "Dark places stay darker than they should be, since the game lights them with ray tracing."
        } else {
            "This is the card itself: no setting, driver or new download adds it, and nothing is wrong with your files."
        };
        format!("{} {more}", self.line())
    }
}

/// The verdict on the cards of the PC: the first one's, only when each of
/// them answered that it can't.
pub fn judge(cards: &[Asked]) -> Option<Cannot> {
    let first = cards.first()?;
    if cards.iter().any(|c| c.runs() != Some(false)) {
        return None;
    }
    let lacks = if first.d3d12 == Some(false) {
        "full DirectX 12"
    } else {
        match (first.mesh_shaders == Some(false), first.ray_tracing == Some(false)) {
            (true, true) => "mesh shaders and no ray tracing",
            (true, false) => "mesh shaders",
            _ => "ray tracing",
        }
    };
    let option = first.d3d12 == Some(true) && first.mesh_shaders == Some(true);
    Some(Cannot { name: first.name.clone(), lacks, option })
}

/// Whether the cards are worth asking.
pub fn worth_asking(card: Option<&crate::gpu::Card>, play_seconds: u64, wine: bool) -> bool {
    let known = |c: &crate::gpu::Card| matches!(c.amd_generation(), Some("RDNA 2" | "RDNA 3" | "RDNA 4"));
    card.is_some_and(|c| !known(c)) && play_seconds < PLAYED && !wine
}

// ----------------------------------------------------------------- lines ---

fn word(answer: Option<bool>) -> &'static str {
    match answer {
        Some(true) => "yes",
        Some(false) => "no",
        None => "?",
    }
}

fn read_word(text: &str) -> Option<Option<bool>> {
    match text {
        "yes" => Some(Some(true)),
        "no" => Some(Some(false)),
        "?" => Some(None),
        _ => None,
    }
}

fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NAME_MAX).collect();
    name.trim().to_owned()
}

/// The check's lines: a line a card, then `done`.
pub fn listing(cards: &[Asked]) -> String {
    let mut out = String::new();
    for c in cards {
        let (d3d12, mesh, rays) = (word(c.d3d12), word(c.mesh_shaders), word(c.ray_tracing));
        out.push_str(&format!("card\t{}\t{d3d12}\t{mesh}\t{rays}\n", clean(&c.name)));
    }
    out + "done\n"
}

/// The cards its lines name: none unless it got to `done`, or when a line
/// of its own does not read right.
pub fn parse(out: &str) -> Option<Vec<Asked>> {
    let mut cards = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        match parts[..] {
            ["done"] => return Some(cards),
            ["card", name, d3d12, mesh, rays] if !name.is_empty() && cards.len() < MAX_CARDS => cards.push(Asked {
                name: clean(name),
                d3d12: read_word(d3d12)?,
                mesh_shaders: read_word(mesh)?,
                ray_tracing: read_word(rays)?,
            }),
            ["card", ..] => return None,
            // A driver's own output.
            _ => {}
        }
    }
    None
}

// ------------------------------------------------------------ the window ---

#[derive(Default)]
struct Shared {
    /// The check's process while it runs, for [`Asker::stop`] to end.
    child: Mutex<Option<std::process::Child>>,
    /// Play or the launcher's end came first.
    stopped: AtomicBool,
    cannot: Mutex<Option<Cannot>>,
}

/// The check as the window keeps it: asked once a start of the launcher.
#[derive(Default)]
pub struct Asker {
    shared: Arc<Shared>,
    asked: bool,
}

impl Drop for Asker {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Asker {
    /// Asks on a thread of its own, the first time only.
    pub fn start(&mut self, wake: crate::run::Wake) {
        if std::mem::replace(&mut self.asked, true) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new().name("card-check".into()).spawn(move || {
            let cannot = ask(&shared).and_then(|cards| judge(&cards));
            // Paired with the store in `stop`: an answer cut short is none.
            if cannot.is_some() && !shared.stopped.load(Ordering::Acquire) {
                *lock(&shared.cannot) = cannot;
                wake();
            }
        });
    }

    /// The card that can't run the game as the settings are (`old_card`:
    /// [`OPTION`] is on), once that is known.
    pub fn cannot(&self, old_card: bool) -> Option<Cannot> {
        lock(&self.shared.cannot).clone().filter(|c| !(old_card && c.option))
    }

    /// The card of this PC is one [`OPTION`] is for.
    pub fn option_helps(&self) -> bool {
        lock(&self.shared.cannot).as_ref().is_some_and(|c| c.option)
    }

    /// Ends a check going: nothing is asked of the card while a game runs.
    pub fn stop(&mut self) {
        self.asked = true;
        self.shared.stopped.store(true, Ordering::Release);
        if let Some(mut child) = lock(&self.shared.child).take() {
            let _ = child.kill();
        }
    }
}

#[cfg(windows)]
fn ask(shared: &Shared) -> Option<Vec<Asked>> {
    let mut cmd = crate::run::quiet(&std::env::current_exe().ok()?);
    cmd.arg(ARG);
    let done = crate::prep::capture_within(cmd, LIMIT, &shared.child);
    (done.code == Some(0)).then(|| parse(&done.out)).flatten()
}

/// The preview's stand-in: its `old` card (`crate::gpu::detect`) has none
/// of it and its `gtx1650` no ray tracing, read through the same lines the
/// check prints.
#[cfg(not(windows))]
fn ask(_: &Shared) -> Option<Vec<Asked>> {
    let _ = LIMIT;
    let name = crate::gpu::detect().0?.name;
    let card = std::env::var("LARPCITY_PREVIEW_CARD").unwrap_or_default();
    let (mesh, rays) = (card != "old", card != "old" && card != "gtx1650");
    parse(&listing(&[Asked { name, d3d12: Some(true), mesh_shaders: Some(mesh), ray_tracing: Some(rays) }]))
}

// ------------------------------------------------------------- the check ---

/// The check's process: prints its lines and gives the exit code.
#[cfg(windows)]
pub fn check_main() -> i32 {
    use std::io::Write as _;
    crate::fsrprobe::end_quietly_on_a_crash();
    let Ok(create) = crate::gpu::d3d12_create() else { return 2 };
    let cards: Vec<Asked> = crate::gpu::adapters(MAX_CARDS)
        .into_iter()
        .map(|(adapter, card)| windows_card::ask(create, &adapter, card.name))
        .collect();
    let mut out = std::io::stdout().lock();
    let written = out.write_all(listing(&cards).as_bytes()).and_then(|()| out.flush());
    if written.is_ok() { 0 } else { 2 }
}

#[cfg(windows)]
mod windows_card {
    use std::ffi::c_void;

    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_FEATURE, D3D12_FEATURE_D3D12_OPTIONS5, D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS5,
        D3D12_FEATURE_DATA_D3D12_OPTIONS7, D3D12_MESH_SHADER_TIER_NOT_SUPPORTED, D3D12_RAYTRACING_TIER_NOT_SUPPORTED,
        ID3D12Device,
    };
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_UNSUPPORTED, IDXGIAdapter1};
    use windows::core::Interface;

    use super::Asked;

    /// The device's answer to `feature`; none when Windows does not know the
    /// question (a Windows 10 before 2004 has no mesh shader one).
    fn options<T: Default>(device: &ID3D12Device, feature: D3D12_FEATURE) -> Option<T> {
        let mut data = T::default();
        // SAFETY: each caller names the feature `T` is the answer of, and
        // its size is given.
        unsafe { device.CheckFeatureSupport(feature, (&raw mut data).cast(), size_of::<T>() as u32) }.ok()?;
        Some(data)
    }

    pub fn ask(create: crate::gpu::CreateDevice, adapter: &IDXGIAdapter1, name: String) -> Asked {
        let mut raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: a live adapter, the device's IID and a slot for it.
        let made = unsafe { create(adapter.as_raw(), D3D_FEATURE_LEVEL_12_0, &ID3D12Device::IID, &mut raw) };
        if made.is_err() || raw.is_null() {
            // "Unsupported" is the card's own answer; any other failure (a
            // driver being updated) says nothing of the card.
            let d3d12 = (made == DXGI_ERROR_UNSUPPORTED).then_some(false);
            return Asked { name, d3d12, mesh_shaders: None, ray_tracing: None };
        }
        // SAFETY: the device just made, owned from here on.
        let device = unsafe { ID3D12Device::from_raw(raw) };
        let mesh = options::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>(&device, D3D12_FEATURE_D3D12_OPTIONS7);
        let rays = options::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>(&device, D3D12_FEATURE_D3D12_OPTIONS5);
        Asked {
            name,
            d3d12: Some(true),
            mesh_shaders: mesh.map(|o| o.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED),
            ray_tracing: rays.map(|o| o.RaytracingTier != D3D12_RAYTRACING_TIER_NOT_SUPPORTED),
        }
    }
}

/// The verdict on an old card, for the tests of what shows it.
#[cfg(test)]
pub fn tests_old_card() -> Cannot {
    Cannot { name: "AMD Radeon RX 580 2048SP".into(), lacks: "mesh shaders and no ray tracing", option: false }
}

/// The verdict on a card that lacks ray tracing alone, for the same tests.
#[cfg(test)]
pub fn tests_no_ray_tracing() -> Cannot {
    Cannot { name: "NVIDIA GeForce GTX 1650".into(), lacks: "ray tracing", option: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{AMD, Card, NVIDIA};

    fn asked(name: &str, d3d12: Option<bool>, mesh_shaders: Option<bool>, ray_tracing: Option<bool>) -> Asked {
        Asked { name: name.into(), d3d12, mesh_shaders, ray_tracing }
    }

    const YES: Option<bool> = Some(true);
    const NO: Option<bool> = Some(false);

    #[test]
    fn an_old_card_is_told_what_it_lacks_and_what_would_do() {
        let c = judge(&[asked("AMD Radeon RX 580 2048SP", YES, NO, NO)]).unwrap();
        assert_eq!(
            c.line(),
            "AMD Radeon RX 580 2048SP has no mesh shaders and no ray tracing, which the game is drawn with. \
             It needs at least a Radeon RX 6000 or GeForce RTX 20 card."
        );
        assert_eq!(c, tests_old_card());
        assert!(c.more().contains("nothing is wrong with your files"));
        assert_eq!(c.title(), "This card can't run the game");
        assert!(!c.option && !c.more().contains(OPTION), "{}", c.more());
        // Mesh shaders alone missing, or DirectX 12 itself: no option either.
        assert!([asked("A", YES, NO, YES), asked("A", NO, None, None)].iter().all(|a| !judge(std::slice::from_ref(a)).unwrap().option));
        assert!(judge(&[asked("A", YES, NO, YES)]).unwrap().line().starts_with("A has no mesh shaders,"));
        assert!(judge(&[asked("A", NO, None, None)]).unwrap().line().starts_with("A has no full DirectX 12,"));
    }

    #[test]
    fn a_card_without_ray_tracing_alone_is_pointed_at_the_option_until_it_is_on() {
        let c = judge(&[asked("NVIDIA GeForce GTX 1650", YES, YES, NO)]).unwrap();
        assert_eq!(c, tests_no_ray_tracing());
        assert_eq!(c.title(), "This card needs one option on");
        assert!(c.line().contains(OPTION) && c.line().contains("not tested"), "{}", c.line());
        assert_eq!(c.short(), "Option is off");
        assert!(c.shaders().contains(OPTION), "{}", c.shaders());
        let asker = |c: Cannot| {
            let a = Asker::default();
            *lock(&a.shared.cannot) = Some(c);
            a
        };
        let gtx = asker(c.clone());
        assert_eq!((gtx.cannot(false), gtx.cannot(true)), (Some(c), None));
        assert!(gtx.option_helps());
        // The option changes nothing for a card that lacks more.
        let rx = asker(tests_old_card());
        assert_eq!(rx.cannot(true), Some(tests_old_card()));
        assert!(!rx.option_helps() && !Asker::default().option_helps());
    }

    #[test]
    fn nothing_is_said_unless_every_card_says_it_cannot() {
        let old = asked("old", YES, NO, NO);
        assert_eq!(judge(&[]), None);
        assert_eq!(judge(&[asked("new", YES, YES, YES)]), None);
        // A laptop's second card, or a second card in the PC, can run it.
        assert_eq!(judge(&[old.clone(), asked("new", YES, YES, YES)]), None);
        assert_eq!(judge(&[asked("new", YES, YES, YES), old.clone()]), None);
        // A card that could not be asked may be the one that can.
        assert_eq!(judge(&[asked("?", None, None, None)]), None);
        assert_eq!(judge(&[old.clone(), asked("?", YES, None, YES)]), None);
        assert!(judge(&[old.clone(), asked("older", NO, None, None)]).is_some_and(|c| c.name == "old"));
    }

    /// The questions as Windows answers them, asked of its software device:
    /// it is there on every Windows, a graphics card is not.
    #[cfg(windows)]
    #[test]
    fn windows_answers_the_three_questions() {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};
        if crate::autotune::on_wine() {
            println!("skipped: under Wine the answers are a translation layer's");
            return;
        }
        let create = crate::gpu::d3d12_create().expect("D3D12CreateDevice");
        // SAFETY: plain DXGI calls on objects this test owns.
        let adapter = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a factory");
            factory.EnumWarpAdapter::<IDXGIAdapter1>().expect("the software device")
        };
        let card = windows_card::ask(create, &adapter, "software".into());
        println!("{card:?}");
        assert_eq!(card.d3d12, YES);
        assert!(card.mesh_shaders.is_some() && card.ray_tracing.is_some(), "{card:?}");
        // The same through the process's own lines.
        assert_eq!(parse(&listing(std::slice::from_ref(&card))), Some(vec![card]));
    }

    #[test]
    fn a_setup_that_plays_or_a_card_known_to_do_is_never_asked() {
        let card = |vendor, device| Card { name: "card".into(), vendor, device, vram_mb: 8192, driver: None };
        let (rx580, rx9070, gtx) = (card(AMD, 0x6fdf), card(AMD, 0x7550), card(NVIDIA, 0x1c03));
        assert!(worth_asking(Some(&rx580), 0, false));
        assert!(worth_asking(Some(&gtx), 12, false), "a few failed starts");
        assert!(worth_asking(Some(&card(AMD, 0x731f)), 0, false), "an RX 5700 XT");
        assert!(!worth_asking(Some(&rx9070), 0, false));
        assert!(!worth_asking(Some(&rx580), PLAYED, false), "it has been played");
        assert!(!worth_asking(Some(&rx580), 0, true), "Wine");
        assert!(!worth_asking(None, 0, false), "no card: said elsewhere");
    }

    #[test]
    fn the_lines_read_back_and_a_cut_or_strange_answer_is_none() {
        let cards = [asked("AMD Radeon RX 580", YES, NO, None), asked("Intel(R) HD Graphics", NO, None, None)];
        let out = listing(&cards);
        assert_eq!(parse(&out).as_deref(), Some(&cards[..]));
        assert_eq!(parse(&format!("driver: hello\r\n{}", out.replace('\n', "\r\n"))).as_deref(), Some(&cards[..]));
        assert_eq!(parse(out.trim_end_matches("done\n")), None, "cut short");
        assert_eq!(parse("card\tX\tyes\tmaybe\tno\ndone\n"), None);
        assert_eq!(parse("card\tX\tyes\ndone\n"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("done\n"), Some(Vec::new()));
        // A tab in a name does not shift the answers.
        assert_eq!(parse(&listing(&[asked("a\tb", YES, YES, YES)])).unwrap()[0].name, "a b");
    }
}
