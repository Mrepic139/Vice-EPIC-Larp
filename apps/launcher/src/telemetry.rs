//! "This PC" on the Tools page: what the hardware is and how it stands, read
//! only. Nothing here changes anything: no fan, clock, voltage, pump or
//! power setting is ever written; every call is a documented query.
//!
//! - Once when the panel opens ([`Facts`]): the processor's name, cores and
//!   threads, the PC's memory, Windows' build or Wine's version, the power
//!   plan.
//! - Every [`EVERY`] while it is open and on screen ([`Live`]): the card's
//!   memory Windows leaves a game (DXGI `QueryVideoMemoryInfo`), the PC's
//!   free memory, the display's rate, and the card's temperature, fan and
//!   clocks where Windows' own graphics kernel reports them (the adapter
//!   performance data Task Manager shows, `D3DKMTQueryAdapterInfo`; no
//!   vendor SDK). Where it does not (older Windows, Wine, a driver that
//!   leaves them out), the panel says so rather than guessing.
//!
//! The readings are taken on a thread of their own ([`Sampler`]), which runs
//! only while the panel is drawn on screen: it stops by itself once the
//! panel was not drawn since its last reading, and never starts while the
//! game runs. Closed, the panel costs nothing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::run::Wake;

/// How often the live readings are taken while the panel is open.
pub const EVERY: Duration = Duration::from_secs(2);

/// The PC's lasting facts, read once each time the panel opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub cpu: Option<String>,
    /// Physical cores (none: Windows did not say) and logical processors.
    pub cores: Option<usize>,
    pub threads: usize,
    pub ram_total_mb: Option<u64>,
    /// `Windows 11 24H2, build 26100.2605`.
    pub windows: Option<String>,
    /// Wine's version when the launcher runs under Wine or Proton.
    pub wine: Option<String>,
    /// The active power plan's name, as this PC names it, and its GUID.
    pub power_plan: Option<String>,
    pub power_plan_guid: Option<String>,
}

/// The card's sensors, as the graphics kernel reports them; each none where
/// it does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sensors {
    /// Tenths of a degree Celsius.
    pub temperature_dc: Option<u32>,
    pub fan_rpm: Option<u32>,
    pub clock_mhz: Option<u64>,
    pub memory_clock_mhz: Option<u64>,
}

/// What changes while the panel is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Live {
    /// The card's memory Windows leaves a program (DXGI's budget), in MB.
    pub vram_budget_mb: Option<u64>,
    pub ram_free_mb: Option<u64>,
    pub refresh_hz: Option<u32>,
    pub sensors: Sensors,
}

/// One reading of the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub facts: Facts,
    pub live: Live,
    /// The live values' last readings since the panel opened, for its graphs.
    pub history: History,
}

// ------------------------------------------------------------- history ---

/// How many readings a live value's graph keeps: two minutes at [`EVERY`].
pub const HISTORY: usize = 60;

/// The last [`HISTORY`] readings of one value in a fixed ring: it never
/// grows; a new reading past the last place takes the oldest one's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ring {
    values: [u32; HISTORY],
    len: usize,
    /// Where the next reading goes.
    next: usize,
}

impl Default for Ring {
    fn default() -> Self {
        Self { values: [0; HISTORY], len: 0, next: 0 }
    }
}

impl Ring {
    pub fn push(&mut self, v: u32) {
        self.values[self.next] = v;
        self.next = (self.next + 1) % HISTORY;
        self.len = (self.len + 1).min(HISTORY);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn len(&self) -> usize {
        self.len
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The readings, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let first = (self.next + HISTORY - self.len) % HISTORY;
        (0..self.len).map(move |i| self.values[(first + i) % HISTORY])
    }
}

/// The live values' recent readings, each only as Windows reported it (a
/// value it did not report adds nothing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub vram_budget_mb: Ring,
    pub ram_free_mb: Ring,
    pub temperature_dc: Ring,
    pub fan_rpm: Ring,
    pub clock_mhz: Ring,
    pub memory_clock_mhz: Ring,
}

impl History {
    pub fn add(&mut self, live: &Live) {
        let put = |ring: &mut Ring, v: Option<u64>| {
            if let Some(v) = v {
                ring.push(u32::try_from(v).unwrap_or(u32::MAX));
            }
        };
        let s = live.sensors;
        put(&mut self.vram_budget_mb, live.vram_budget_mb);
        put(&mut self.ram_free_mb, live.ram_free_mb);
        put(&mut self.temperature_dc, s.temperature_dc.map(u64::from));
        put(&mut self.fan_rpm, s.fan_rpm.map(u64::from));
        put(&mut self.clock_mhz, s.clock_mhz);
        put(&mut self.memory_clock_mhz, s.memory_clock_mhz);
    }
}

/// One live value of the Glass panel: what it is, a line on it, its figure
/// now (none: Windows does not report it here), and its graph, oldest
/// first, with the least range the graph spans (so a value that barely
/// moves draws a calm line, not noise blown up).
#[derive(Clone, Debug, PartialEq)]
pub struct Gauge {
    pub title: &'static str,
    pub detail: String,
    pub now: Option<String>,
    pub graph: Vec<f32>,
    pub span: f32,
}

/// What the Glass panel says when Windows does not report a value.
pub const NOT_REPORTED: &str = "Not reported";

/// The live values for `card` (name, own memory in MB, driver) and a
/// reading: the card's memory in use, its temperature, clocks and fan, and
/// the PC's free memory.
pub fn gauges(card: Option<(&str, u64, Option<String>)>, r: &Reading) -> Vec<Gauge> {
    let h = &r.history;
    let s = r.live.sensors;
    let series = |ring: &Ring| ring.iter().map(|v| v as f32).collect::<Vec<f32>>();
    let mut out = Vec::with_capacity(6);
    if let Some((_, total, _)) = card {
        out.push(Gauge {
            title: "Card memory in use",
            detail: format!("Of {} on the card", gb(total)),
            now: vram_in_use(total, r.live.vram_budget_mb).map(gb),
            graph: h
                .vram_budget_mb
                .iter()
                .filter_map(|b| vram_in_use(total, Some(u64::from(b))))
                .map(|u| u as f32)
                .collect(),
            span: 512.0,
        });
    }
    out.push(Gauge {
        title: "Card temperature",
        detail: "The card's own sensor".into(),
        now: s.temperature_dc.map(|dc| format!("{:.0} °C", dc as f64 / 10.0)),
        graph: h.temperature_dc.iter().map(|v| v as f32 / 10.0).collect(),
        span: 5.0,
    });
    out.push(Gauge {
        title: "Card clock",
        detail: "How fast the card runs now".into(),
        now: s.clock_mhz.map(|c| format!("{c} MHz")),
        graph: series(&h.clock_mhz),
        span: 200.0,
    });
    out.push(Gauge {
        title: "Memory clock",
        detail: "The card's memory".into(),
        now: s.memory_clock_mhz.map(|m| format!("{m} MHz")),
        graph: series(&h.memory_clock_mhz),
        span: 200.0,
    });
    out.push(Gauge {
        title: "Card fan",
        detail: "Its speed, where the card reports it".into(),
        now: s.fan_rpm.map(|rpm| format!("{rpm} RPM")),
        graph: series(&h.fan_rpm),
        span: 300.0,
    });
    out.push(Gauge {
        title: "PC memory free",
        detail: r.facts.ram_total_mb.map_or_else(|| "What programs can still use".into(), |t| format!("Of {}", gb(t))),
        now: r.live.ram_free_mb.map(gb),
        graph: series(&h.ram_free_mb),
        span: 1024.0,
    });
    // A value with nothing to show draws no line.
    for g in &mut out {
        if g.now.is_none() {
            g.graph.clear();
        }
    }
    out
}

// ------------------------------------------------------------ in words ---

/// MB as GB with one decimal: `16.0 GB`.
pub fn gb(mb: u64) -> String {
    format!("{:.1} GB", mb as f64 / 1024.0)
}

/// A temperature the kernel reported, in tenths of a degree: none for 0
/// (not reported) or past 150 °C (not a reading).
pub fn temperature(raw_dc: u32) -> Option<u32> {
    (raw_dc > 0 && raw_dc <= 1500).then_some(raw_dc)
}

/// A fan's speed: reported when the card says it has a fan to report
/// (`max_rpm` over 0; then 0 is a stopped fan), or when it reports a speed.
pub fn fan(rpm: u32, max_rpm: u32) -> Option<u32> {
    (max_rpm > 0 || rpm > 0).then_some(rpm)
}

/// A clock in Hz as MHz: none for 0 (not reported).
pub fn mhz(hz: u64) -> Option<u64> {
    (hz >= 1_000_000).then_some(hz / 1_000_000)
}

/// The card's memory in use, from its total and what Windows leaves a
/// program: about the rest. None where the budget is not known or not
/// below the total.
pub fn vram_in_use(total_mb: u64, budget_mb: Option<u64>) -> Option<u64> {
    let budget = budget_mb.filter(|&b| b > 0)?;
    (budget <= total_mb).then(|| total_mb - budget)
}

/// The physical cores among the processor relations Windows lists.
pub fn count_cores(is_core: impl IntoIterator<Item = bool>) -> Option<usize> {
    let n = is_core.into_iter().filter(|&c| c).count();
    (n > 0).then_some(n)
}

/// The panel's rows, name and value, for `card` (name, own memory in MB,
/// driver) and a reading.
pub fn rows(card: Option<(&str, u64, Option<String>)>, r: &Reading) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    match card {
        Some((name, vram_mb, driver)) => {
            out.push(("Graphics card", name.to_owned()));
            out.push(("Driver", driver.unwrap_or_else(|| "not reported".into())));
            let used = vram_in_use(vram_mb, r.live.vram_budget_mb)
                .map(|u| format!("  ·  about {} in use", gb(u)))
                .unwrap_or_default();
            out.push(("Video memory", format!("{}{used}", gb(vram_mb))));
        }
        None => out.push(("Graphics card", "not found".into())),
    }
    let s = r.live.sensors;
    out.push((
        "Card temperature",
        s.temperature_dc
            .map_or_else(|| "temperature not available here".into(), |dc| format!("{:.0} °C", dc as f64 / 10.0)),
    ));
    let clocks = match (s.clock_mhz, s.memory_clock_mhz) {
        (Some(c), Some(m)) => format!("{c} MHz  ·  memory {m} MHz"),
        (Some(c), None) => format!("{c} MHz"),
        (None, Some(m)) => format!("memory {m} MHz"),
        (None, None) => "not available here".into(),
    };
    out.push(("Card clock", clocks));
    out.push(("Card fan", s.fan_rpm.map_or_else(|| "not available here".into(), |rpm| format!("{rpm} RPM"))));
    let f = &r.facts;
    let cpu = f.cpu.clone().unwrap_or_else(|| "not known".into());
    let count = match f.cores {
        Some(c) => format!("{c} cores, {} threads", f.threads),
        None if f.threads > 0 => format!("{} threads", f.threads),
        None => String::new(),
    };
    out.push(("Processor", if count.is_empty() { cpu } else { format!("{cpu}  ·  {count}") }));
    let memory = match (f.ram_total_mb, r.live.ram_free_mb) {
        (Some(t), Some(free)) => format!("{}  ·  {} free", gb(t), gb(free)),
        (Some(t), None) => gb(t),
        (None, _) => "not known".into(),
    };
    out.push(("Memory", memory));
    out.push(("Windows", system_words(f)));
    out.push(("Display", r.live.refresh_hz.map_or_else(|| "not known".into(), |hz| format!("{hz} Hz"))));
    out.push(("Power plan", f.power_plan.clone().unwrap_or_else(|| "not known".into())));
    out
}

/// Windows, or Wine (with the Windows it presents).
pub fn system_words(f: &Facts) -> String {
    match (&f.wine, &f.windows) {
        (Some(w), Some(win)) => format!("Running under Wine/Proton {w} (as {win})"),
        (Some(w), None) => format!("Running under Wine/Proton {w}"),
        (None, Some(win)) => win.clone(),
        (None, None) => "not known".into(),
    }
}

/// The facts "Test my PC" adds to its report's PC section: what it did not
/// already say (cores and threads, Wine, the power plan).
pub fn report_rows(f: &Facts) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match f.cores {
        Some(c) => out.push(("processor cores".into(), format!("{c} cores, {} threads", f.threads))),
        None if f.threads > 0 => out.push(("processor threads".into(), f.threads.to_string())),
        None => {}
    }
    if let Some(w) = &f.wine {
        out.push(("runs under".into(), format!("Wine/Proton {w}")));
    }
    // By Windows' own plans' names only: a plan the player made and named
    // could carry a name of theirs.
    if let Some(guid) = &f.power_plan_guid {
        out.push(("power plan".into(), plan_name(guid).into()));
    }
    out
}

/// Windows' own plans by their GUID, the same in every copy of Windows.
pub fn plan_name(guid: &str) -> &'static str {
    use crate::pccheck::{BALANCED, HIGH_PERFORMANCE, POWER_SAVER, ULTIMATE};
    match guid.trim().to_ascii_lowercase().as_str() {
        BALANCED => "Balanced",
        HIGH_PERFORMANCE => "High performance",
        POWER_SAVER => "Power saver",
        ULTIMATE => "Ultimate Performance",
        _ => "a plan of its own",
    }
}

/// Whether the sampler takes another reading: the panel was drawn since
/// its last one (`drawn_then`, `drawn_now`: the panel's draw count) and the
/// game does not run.
pub fn keep_going(drawn_then: u64, drawn_now: u64, game_running: bool) -> bool {
    drawn_now != drawn_then && !game_running
}

// ------------------------------------------------------------- sampler ---

/// The panel's thread and its latest reading.
#[derive(Default)]
pub struct Sampler {
    slot: Arc<Mutex<Option<Reading>>>,
    running: Arc<AtomicBool>,
    drawn: Arc<AtomicU64>,
    game: Arc<AtomicBool>,
}

impl Sampler {
    /// The panel was drawn on screen: the latest reading, the thread started
    /// if it is not running (never while the game runs).
    pub fn shown(&self, wake: &Wake, game_running: bool) -> Option<Reading> {
        self.drawn.fetch_add(1, Ordering::AcqRel);
        self.game.store(game_running, Ordering::Release);
        if !game_running && !self.running.swap(true, Ordering::AcqRel) {
            let (slot, running, drawn, game, wake) = (
                Arc::clone(&self.slot),
                Arc::clone(&self.running),
                Arc::clone(&self.drawn),
                Arc::clone(&self.game),
                Arc::clone(wake),
            );
            let spawned = std::thread::Builder::new().name("this-pc".into()).spawn(move || {
                sample(&slot, &drawn, &game, &wake);
                running.store(false, Ordering::Release);
            });
            if spawned.is_err() {
                self.running.store(false, Ordering::Release);
            }
        }
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The latest reading, without marking the panel drawn.
    pub fn latest(&self) -> Option<Reading> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The panel closed: the next opening reads the facts again.
    pub fn closed(&self) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    #[cfg(test)]
    fn reading(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

/// The thread: the facts once, then the live readings every [`EVERY`] for
/// as long as the panel is drawn since the last one.
fn sample(slot: &Mutex<Option<Reading>>, drawn: &AtomicU64, game: &AtomicBool, wake: &Wake) {
    let facts = read_facts();
    let mut gauges = sys::Gauges::open();
    let mut history = History::default();
    // PREVIEW ONLY (Linux preview, `LARPCITY_PREVIEW_THISPC=full`): the
    // graphs filled with the stand-in readings at once, for a screenshot.
    // Never in a Windows build: there every point is a real reading.
    #[cfg(all(feature = "preview", not(windows)))]
    if !cfg!(test) && std::env::var("LARPCITY_PREVIEW_THISPC").as_deref() == Ok("full") {
        for _ in 1..HISTORY {
            history.add(&gauges.read());
        }
    }
    loop {
        let live = gauges.read();
        history.add(&live);
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Reading { facts: facts.clone(), live, history });
        let then = drawn.load(Ordering::Acquire);
        wake();
        std::thread::sleep(EVERY);
        if !keep_going(then, drawn.load(Ordering::Acquire), game.load(Ordering::Acquire)) {
            break;
        }
    }
}

/// The lasting facts: Windows' own records and calls; the power plan as
/// `powercfg` names it.
pub fn read_facts() -> Facts {
    // The preview off Windows: a stand-in PC, as the Windows check's.
    #[cfg(all(feature = "preview", not(windows)))]
    if !cfg!(test) {
        let r = crate::pccheck::Readings::now();
        return Facts {
            cpu: r.cpu,
            cores: Some(r.logical / 2),
            threads: r.logical,
            ram_total_mb: sys::ram_mb().map(|(total, _)| total),
            windows: crate::pccheck::windows_version(),
            wine: crate::autotune::wine_version(),
            ..facts_plan(r.plan)
        };
    }
    Facts {
        cpu: crate::pccheck::cpu_name(),
        cores: sys::cores(),
        threads: std::thread::available_parallelism().map_or(0, |n| n.get()),
        ram_total_mb: sys::ram_mb().map(|(total, _)| total),
        windows: crate::pccheck::windows_version(),
        wine: crate::autotune::wine_version(),
        ..facts_plan(crate::pccheck::active_plan())
    }
}

fn facts_plan(plan: Option<(String, String)>) -> Facts {
    let (guid, name) = plan.unzip();
    Facts { power_plan: name, power_plan_guid: guid, ..Facts::default() }
}

#[cfg(windows)]
mod sys {
    use super::{Live, Sensors, count_cores, fan, mhz, temperature};
    use windows::Wdk::Graphics::Direct3D::{
        D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTER_PERFDATACAPS, D3DKMT_CLOSEADAPTER, D3DKMT_NODE_PERFDATA,
        D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid,
        D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERPERFDATA_CAPS, KMTQAITYPE_NODEPERFDATA,
        KMTQUERYADAPTERINFOTYPE,
    };
    use windows::Win32::Graphics::Dxgi::{DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3};
    use windows::core::Interface;

    /// The card's gauges, open while the panel is: its DXGI adapter and its
    /// kernel handle (closed when dropped).
    pub struct Gauges {
        adapter: Option<IDXGIAdapter3>,
        kernel: Option<u32>,
        max_fan_rpm: u32,
    }

    impl Gauges {
        pub fn open() -> Self {
            let adapter = crate::gpu::first_adapter().and_then(|(a, _)| a.cast::<IDXGIAdapter3>().ok());
            let kernel = adapter.as_ref().and_then(|a| {
                // SAFETY: a plain description query.
                let luid = unsafe { a.GetDesc1() }.ok()?.AdapterLuid;
                let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, hAdapter: 0 };
                // SAFETY: a filled-in struct the call completes; read only.
                let status = unsafe { D3DKMTOpenAdapterFromLuid(&mut open) };
                (status.is_ok() && open.hAdapter != 0).then_some(open.hAdapter)
            });
            let mut caps = D3DKMT_ADAPTER_PERFDATACAPS::default();
            let max_fan_rpm = match kernel {
                Some(h) if query(h, KMTQAITYPE_ADAPTERPERFDATA_CAPS, &mut caps) => caps.MaxFanRPM,
                _ => 0,
            };
            Self { adapter, kernel, max_fan_rpm }
        }

        pub fn read(&mut self) -> Live {
            let vram_budget_mb = self.adapter.as_ref().and_then(|a| {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                // SAFETY: a query into a struct of this function's.
                unsafe { a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }.ok()?;
                Some(info.Budget >> 20)
            });
            let mut sensors = Sensors::default();
            if let Some(h) = self.kernel {
                let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
                if query(h, KMTQAITYPE_ADAPTERPERFDATA, &mut perf) {
                    sensors.temperature_dc = temperature(perf.Temperature);
                    sensors.fan_rpm = fan(perf.FanRPM, self.max_fan_rpm);
                    sensors.memory_clock_mhz = mhz(perf.MemoryFrequency);
                }
                let mut node = D3DKMT_NODE_PERFDATA::default();
                if query(h, KMTQAITYPE_NODEPERFDATA, &mut node) {
                    sensors.clock_mhz = mhz(node.Frequency);
                }
            }
            Live {
                vram_budget_mb,
                ram_free_mb: ram_mb().map(|(_, free)| free),
                refresh_hz: refresh_hz(),
                sensors,
            }
        }
    }

    impl Drop for Gauges {
        fn drop(&mut self) {
            if let Some(h) = self.kernel.take() {
                // SAFETY: the handle D3DKMTOpenAdapterFromLuid gave.
                let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: h }) };
            }
        }
    }

    /// One adapter information query into `out` (a read).
    fn query<T>(adapter: u32, kind: KMTQUERYADAPTERINFOTYPE, out: &mut T) -> bool {
        let mut q = D3DKMT_QUERYADAPTERINFO {
            hAdapter: adapter,
            Type: kind,
            pPrivateDriverData: (out as *mut T).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        // SAFETY: `out` is a struct of the size given, of the kind asked for.
        unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok()
    }

    /// Physical cores, from Windows' processor relations.
    pub fn cores() -> Option<usize> {
        use windows::Win32::System::SystemInformation::{
            GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
        };
        let one = size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        let mut len = 0u32;
        // SAFETY: a size query (it fails, filling in `len`).
        let _ = unsafe { GetLogicalProcessorInformation(None, &mut len) };
        let mut buf = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); (len as usize).div_ceil(one).max(1)];
        let mut len = (buf.len() * one) as u32;
        // SAFETY: a buffer of `len` bytes.
        unsafe { GetLogicalProcessorInformation(Some(buf.as_mut_ptr()), &mut len) }.ok()?;
        count_cores(buf.iter().take(len as usize / one).map(|i| i.Relationship == RelationProcessorCore))
    }

    /// The PC's memory, total and free, in MB.
    pub fn ram_mb() -> Option<(u64, u64)> {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a sized MEMORYSTATUSEX the call fills in.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        (status.ullTotalPhys > 0).then_some((status.ullTotalPhys >> 20, status.ullAvailPhys >> 20))
    }

    fn refresh_hz() -> Option<u32> {
        crate::gpu::refresh_hz()
    }
}

/// PREVIEW ONLY: the preview (and the tests) off Windows read stand-in
/// figures, a stand-in RX 9070 XT's, that wander a little from reading to
/// reading so the graphs have a line to draw. No Windows build has this
/// module: there every figure is Windows' own, or "Not reported".
#[cfg(not(windows))]
mod sys {
    use super::{Live, Sensors};

    /// PREVIEW ONLY: counts the stand-in readings.
    pub struct Gauges(u32);

    impl Gauges {
        pub fn open() -> Self {
            Self(0)
        }

        /// PREVIEW ONLY: stand-in figures, never a real card's.
        pub fn read(&mut self) -> Live {
            self.0 = self.0.wrapping_add(1);
            let t = self.0 as f32;
            // A slow swell and a faster flicker, the same at every run.
            let wave = |a: f32, b: f32| (t * a).sin() * 0.7 + (t * b).sin() * 0.3;
            let by = |base: f32, reach: f32, a: f32, b: f32| (base + reach * wave(a, b)).round().max(0.0);
            Live {
                vram_budget_mb: Some(by(14_900.0, 420.0, 0.21, 0.83) as u64),
                ram_free_mb: Some(by(21_340.0, 380.0, 0.13, 0.57) as u64),
                refresh_hz: Some(165),
                sensors: Sensors {
                    temperature_dc: std::env::var_os("LARPCITY_PREVIEW_NO_SENSORS")
                        .is_none()
                        .then_some(by(486.0, 22.0, 0.17, 0.71) as u32),
                    fan_rpm: None,
                    clock_mhz: Some(by(2_970.0, 160.0, 0.31, 1.13) as u64),
                    memory_clock_mhz: Some(by(2_518.0, 40.0, 0.09, 0.47) as u64),
                },
            }
        }
    }

    pub fn cores() -> Option<usize> {
        Some(8)
    }

    pub fn ram_mb() -> Option<(u64, u64)> {
        Some((32_448, 21_340))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading() -> Reading {
        Reading {
            facts: Facts {
                cpu: Some("AMD Ryzen 7 9700X 8-Core Processor".into()),
                cores: Some(8),
                threads: 16,
                ram_total_mb: Some(32_448),
                windows: Some("Windows 11 24H2, build 26100.2605".into()),
                wine: None,
                power_plan: Some("Balanced".into()),
                power_plan_guid: Some(crate::pccheck::BALANCED.into()),
            },
            live: Live {
                vram_budget_mb: Some(14_900),
                ram_free_mb: Some(21_340),
                refresh_hz: Some(165),
                sensors: Sensors { temperature_dc: Some(486), fan_rpm: Some(0), clock_mhz: Some(2_970), memory_clock_mhz: None },
            },
            history: History::default(),
        }
    }

    fn row<'a>(rows: &'a [(&str, String)], name: &str) -> &'a str {
        rows.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str()).unwrap()
    }

    #[test]
    fn sensors_count_only_when_reported() {
        assert_eq!(temperature(0), None);
        assert_eq!(temperature(486), Some(486));
        assert_eq!(temperature(1500), Some(1500));
        assert_eq!(temperature(65_535), None);
        // A fan the card says it has may stand still; one it does not report is not shown.
        assert_eq!(fan(0, 3_200), Some(0));
        assert_eq!(fan(1_250, 0), Some(1_250));
        assert_eq!(fan(0, 0), None);
        assert_eq!(mhz(0), None);
        assert_eq!(mhz(2_970_000_000), Some(2_970));
    }

    #[test]
    fn memory_in_use_is_what_windows_does_not_leave_a_game() {
        assert_eq!(vram_in_use(16_304, Some(14_900)), Some(1_404));
        assert_eq!(vram_in_use(16_304, None), None);
        assert_eq!(vram_in_use(16_304, Some(0)), None);
        // Past the total (shared memory counted in): not a figure to show.
        assert_eq!(vram_in_use(4_080, Some(9_000)), None);
    }

    #[test]
    fn cores_are_the_core_relations() {
        assert_eq!(count_cores([true, false, true, true]), Some(3));
        assert_eq!(count_cores([false, false]), None);
        assert_eq!(count_cores(std::iter::empty()), None);
    }

    #[test]
    fn the_panel_says_each_fact_and_what_it_cannot_read() {
        let r = reading();
        let rows = rows(Some(("AMD Radeon RX 9070 XT", 16_304, Some("32.0.21001.9024".into()))), &r);
        assert_eq!(row(&rows, "Graphics card"), "AMD Radeon RX 9070 XT");
        assert_eq!(row(&rows, "Driver"), "32.0.21001.9024");
        assert_eq!(row(&rows, "Video memory"), "15.9 GB  ·  about 1.4 GB in use");
        assert_eq!(row(&rows, "Card temperature"), "49 °C");
        assert_eq!(row(&rows, "Card clock"), "2970 MHz");
        assert_eq!(row(&rows, "Card fan"), "0 RPM");
        assert_eq!(row(&rows, "Processor"), "AMD Ryzen 7 9700X 8-Core Processor  ·  8 cores, 16 threads");
        assert_eq!(row(&rows, "Memory"), "31.7 GB  ·  20.8 GB free");
        assert_eq!(row(&rows, "Windows"), "Windows 11 24H2, build 26100.2605");
        assert_eq!(row(&rows, "Display"), "165 Hz");
        assert_eq!(row(&rows, "Power plan"), "Balanced");

        // Nothing reported: said plainly, nothing made up.
        let mut bare = Reading::default();
        bare.facts.threads = 4;
        let rows = super::rows(None, &bare);
        assert_eq!(row(&rows, "Graphics card"), "not found");
        assert_eq!(row(&rows, "Card temperature"), "temperature not available here");
        assert_eq!(row(&rows, "Card clock"), "not available here");
        assert_eq!(row(&rows, "Card fan"), "not available here");
        assert_eq!(row(&rows, "Processor"), "not known  ·  4 threads");
        assert_eq!(row(&rows, "Memory"), "not known");
        assert_eq!(row(&rows, "Windows"), "not known");
        assert_eq!(row(&rows, "Power plan"), "not known");
        let no_driver = super::rows(Some(("Card", 8_192, None)), &bare);
        assert_eq!(row(&no_driver, "Driver"), "not reported");
        assert_eq!(row(&no_driver, "Video memory"), "8.0 GB");
    }

    #[test]
    fn a_ring_keeps_the_last_readings_and_never_grows() {
        let mut r = Ring::default();
        assert!(r.is_empty());
        assert_eq!(r.iter().count(), 0);
        r.push(7);
        assert_eq!(r.iter().collect::<Vec<_>>(), vec![7]);
        for v in 0..(HISTORY as u32 * 3 + 5) {
            r.push(v);
            assert!(r.len() <= HISTORY);
        }
        assert_eq!(r.len(), HISTORY);
        // Oldest first, the newest last, the older ones gone.
        let all: Vec<u32> = r.iter().collect();
        let last = HISTORY as u32 * 3 + 4;
        assert_eq!(all.len(), HISTORY);
        assert_eq!(*all.last().unwrap(), last);
        assert_eq!(all[0], last + 1 - HISTORY as u32);
        assert!(all.windows(2).all(|w| w[1] == w[0] + 1));
        // The ring is a fixed array: its size does not depend on what it holds.
        assert_eq!(size_of::<Ring>(), size_of::<[u32; HISTORY]>() + 2 * size_of::<usize>());
    }

    #[test]
    fn the_history_adds_only_what_windows_reported() {
        let mut h = History::default();
        let live = reading().live;
        h.add(&live);
        h.add(&Live { sensors: Sensors::default(), ..live });
        assert_eq!(h.vram_budget_mb.len(), 2);
        assert_eq!(h.temperature_dc.iter().collect::<Vec<_>>(), vec![486]);
        assert_eq!(h.fan_rpm.len(), 1);
        assert!(h.memory_clock_mhz.is_empty());
        // A figure past u32 is held at its top, not wrapped.
        h.add(&Live { ram_free_mb: Some(u64::MAX), ..Live::default() });
        assert_eq!(h.ram_free_mb.iter().last(), Some(u32::MAX));
    }

    #[test]
    fn the_glass_gauges_say_not_reported_and_draw_no_line_for_what_is_missing() {
        let mut r = reading();
        for _ in 0..3 {
            r.history.add(&r.live);
        }
        let card = Some(("AMD Radeon RX 9070 XT", 16_304, None));
        let g = gauges(card, &r);
        let by = |t: &str| g.iter().find(|x| x.title == t).unwrap().clone();
        assert_eq!(by("Card memory in use").now.as_deref(), Some("1.4 GB"));
        assert_eq!(by("Card memory in use").graph, vec![1_404.0; 3]);
        assert_eq!(by("Card temperature").now.as_deref(), Some("49 °C"));
        assert_eq!(by("Card temperature").graph, vec![48.6; 3]);
        assert_eq!(by("Card fan").now.as_deref(), Some("0 RPM"));
        // Not reported: said so, and no line.
        assert_eq!(by("Memory clock").now, None);
        assert!(by("Memory clock").graph.is_empty());
        assert_eq!(by("PC memory free").detail, "Of 31.7 GB");
        let bare = gauges(None, &Reading::default());
        assert!(bare.iter().all(|x| x.now.is_none() && x.graph.is_empty()));
        assert!(!bare.iter().any(|x| x.title == "Card memory in use"));
        assert_eq!(NOT_REPORTED, "Not reported");
    }

    #[test]
    fn wine_is_named() {
        let mut f = reading().facts;
        f.wine = Some("9.0".into());
        assert_eq!(system_words(&f), "Running under Wine/Proton 9.0 (as Windows 11 24H2, build 26100.2605)");
        f.windows = None;
        assert_eq!(system_words(&f), "Running under Wine/Proton 9.0");
    }

    #[test]
    fn the_report_gets_what_it_did_not_already_say() {
        let mut f = reading().facts;
        assert_eq!(
            report_rows(&f),
            vec![
                ("processor cores".to_owned(), "8 cores, 16 threads".to_owned()),
                ("power plan".to_owned(), "Balanced".to_owned())
            ]
        );
        f.wine = Some("9.0".into());
        f.cores = None;
        f.power_plan_guid = None;
        assert_eq!(
            report_rows(&f),
            vec![("processor threads".to_owned(), "16".to_owned()), ("runs under".to_owned(), "Wine/Proton 9.0".to_owned())]
        );
        assert!(report_rows(&Facts::default()).is_empty());
        // A plan of the player's own is not named by its name.
        let own = Facts { power_plan: Some("Alex's plan".into()), power_plan_guid: Some("0a1b2c3d-0000-4000-8000-000000000001".into()), ..Facts::default() };
        assert_eq!(report_rows(&own), vec![("power plan".to_owned(), "a plan of its own".to_owned())]);
        assert_eq!(plan_name("8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C"), "High performance");
    }

    #[test]
    fn the_thread_reads_on_only_while_the_panel_is_drawn_and_never_during_play() {
        assert!(keep_going(4, 5, false));
        assert!(!keep_going(5, 5, false));
        assert!(!keep_going(4, 5, true));
    }

    #[test]
    fn the_sampler_stops_by_itself_when_the_panel_is_not_drawn() {
        let s = Sampler::default();
        let woke = Arc::new(AtomicU64::new(0));
        let w = Arc::clone(&woke);
        let wake: Wake = Arc::new(move || {
            w.fetch_add(1, Ordering::AcqRel);
        });
        // During play: no thread at all.
        assert_eq!(s.shown(&wake, true), None);
        assert!(!s.reading());
        // Shown once: a reading comes, then the thread ends by itself (the
        // panel is not drawn again).
        s.shown(&wake, false);
        let mut waited = 0;
        while (s.reading() || s.slot.lock().unwrap().is_none()) && waited < 600 {
            std::thread::sleep(Duration::from_millis(50));
            waited += 1;
        }
        assert!(!s.reading());
        assert!(s.slot.lock().unwrap().is_some());
        assert_eq!(woke.load(Ordering::Acquire), 1);
        s.closed();
        assert!(s.slot.lock().unwrap().is_none());
    }
}
