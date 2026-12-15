//! AMD FSR frame generation: the second of [`crate::dlssfg`]'s two
//! generators, through AMD's runtime ([`crate::ffx`]), which runs the newest
//! version the card has (FSR 4's frame generation on the cards that have
//! it, else FSR 3.1's frame interpolation). It generates one frame to each
//! of the title's.
//!
//! Unless AMD's swap chain is made (below), it is driven by hand
//! (`frame-interpolation-api.md`, "Dispatch frame generation"), since
//! [`crate::dlssfg`] shows and paces the pictures itself. The configuration
//! and the preparation name `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`
//! (the generation has no flags), which keeps the
//! context off the swap chain, as AMD's sample does where it has no
//! replacement swap chain (`fsrapirendermodule.cpp`).
//!
//! A frame of the title's is given to it by three calls, in the order FSR 4
//! requires (`frame-interpolation-ml.md`, "Call order"), all recorded at the
//! title's present on [`crate::dlssfg`]'s list, on the graphics queue
//! (or, with `LARP_FG_ASYNC`, on a compute list of its own queue, behind
//! the graphics queue's copies of the inputs: `crate::dlssfg::fg_async`;
//! under AMD's swap chain that switch is the swap chain's own asynchronous
//! workloads instead, [`ASYNC_WORKLOADS`]): the configuration; the preparation, with the
//! frame's depth, motion vectors, jitter and camera, as the title gives
//! them to its own FidelityFX upscaler; and the generation, with the
//! title's picture in and the frame before it out. The three name one
//! frame number, one more than the last frame's: any other step, or a
//! reset, starts the generation anew.
//!
//! The context is not thread-safe (`frame-interpolation-api.md`, "Thread
//! safety"): it is made, used and destroyed under [`crate::dlssfg`]'s lock
//! of its presenting side.
//!
//! DittoSR's frame generation is the same three calls on its runtime
//! ([`ffx::Library::Ditto`]), which makes a context of its own (no
//! swap chain) and answers its preparation and generation with its warp.
//! It takes FSR 3.1's preparation (`ffxDispatchDescFrameGenerationPrepare`),
//! not FSR 4's second one: the first's fields are the start of the second's,
//! so the same description is passed with the first's type, and the camera's
//! axes after them are not read.
//!
//! AMD's own frame generation swap chain (`frame-interpolation-swap-chain.md`)
//! can take the place of the layer's instead ([`wrap`], `LARP_FSR_FG_PROXY`;
//! where asked for, until it is made the default on AMD cards): AMD's
//! driver paces the pictures of that swap chain alone (Driver-Assisted Frame
//! Pacing: RX 9000 cards, Adrenalin 26.10.1 or later, its swap chain 4.0.0
//! or 3.1.6 and later raised to it by the driver, borderless or exclusive
//! full screen, VSync off, presents inside the display's variable refresh
//! range). The context then goes onto that swap chain: the configuration
//! names it and two callbacks of ours, the preparation is recorded as above,
//! and the generation is recorded by the swap chain itself, during the
//! title's Present ([`generation_callback`]), which shows the generated
//! picture and the title's at its own times. The title's interface planes
//! and the layer's panels are put over each of them by [`present_callback`],
//! on the swap chain's own thread. (From larp-amd-fix's port on
//! iceboerg00/larp-amd, and fernandosutter's pull request 622 there for the
//! interface over the generated pictures.)

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATES, D3D12_VIEWPORT, ID3D12CommandQueue, ID3D12DescriptorHeap,
    ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Dxgi::{IDXGISwapChain3, IDXGISwapChain4};
use windows::core::Interface;

use crate::ffx::{self, Header, OK, Resource};

/// `FfxApiCreateContextFramegenerationFlags`.
const MOTION_VECTORS_AT_OUTPUT: u32 = 1 << 1;
const MOTION_VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HIGH_DYNAMIC_RANGE: u32 = 1 << 5;

/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`.
const NO_SWAP_CHAIN: u32 = 1 << 3;

/// `FFX_FRAMEGENERATION_ENABLE_ASYNC_WORKLOAD_SUPPORT` (ffx_framegeneration.h):
/// a context made with it may generate on a compute queue of AMD's swap
/// chain's own, where its configuration allows it (`allowAsyncWorkloads`,
/// [`Frame::allow_async`]; `crate::dlssfg::fg_async`).
pub(crate) const ASYNC_WORKLOADS: u32 = 1 << 0;

/// `FFX_FRAMEGENERATION_VERSION`: the headers these descriptions are from
/// (4.0.2).
const HEADERS_VERSION: u32 = (4 << 22) | 2;

/// `FfxApiBackbufferTransferFunction`.
const TRANSFER_SRGB: u32 = 0;
const TRANSFER_PQ: u32 = 1;
const TRANSFER_SCRGB: u32 = 2;

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion`.
#[repr(C)]
struct CreateVersion {
    header: Header,
    version: u32,
}

/// `ffxOverrideVersion`.
#[repr(C)]
struct OverrideVersion {
    header: Header,
    id: u64,
}

/// What [`pinned_version`] took, once the first context asked.
static PINNED: std::sync::OnceLock<Option<(u64, String)>> = std::sync::OnceLock::new();

/// The version the `LARP_FSR_FG_VERSION` pin took, by the runtime's name, once
/// the first context asked (`Some(None)`: none, the newest runs); `None`
/// before. For F10's row, which shows what runs.
pub(crate) fn pin_taken() -> Option<Option<String>> {
    PINNED.get().map(|pin| pin.as_ref().map(|(_, name)| name.clone()))
}

/// The version id `LARP_FSR_FG_VERSION` asks for (`3.1`, `4.0`, `3.1.6`: [`ffx::pick`], the
/// version named, else the newest whose name goes on from it at a dot), if it names one the
/// card has. `None`: the runtime picks the newest, as without the switch.
fn pinned_version(library: ffx::Library) -> Option<(u64, String)> {
    PINNED
        .get_or_init(|| {
            let asked = std::env::var("LARP_FSR_FG_VERSION").ok()?.trim().to_owned();
            ffx::wanted(&asked)?;
            let offered = ffx::versions(library, ffx::CREATE_FRAMEGENERATION);
            let found = ffx::pick(&offered, &asked);
            match &found {
                Some((_, name)) => tracing::info!(asked, version = %name, "FSR frame generation: version pinned by LARP_FSR_FG_VERSION"),
                None => tracing::warn!(
                    asked,
                    offered = ?offered.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
                    "FSR frame generation: LARP_FSR_FG_VERSION names no version the card offers; the newest is taken"
                ),
            }
            found
        })
        .clone()
}

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    present_callback: *const c_void,
    present_callback_context: *mut c_void,
    generation_callback: *const c_void,
    generation_callback_context: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    vectors: Resource,
    position: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}

/// `FfxApiEffectMemoryUsage` and `ffxQueryDescFrameGenerationGetGPUMemoryUsage`.
#[repr(C)]
#[derive(Default)]
struct MemoryUsage {
    total: u64,
    aliasable: u64,
}

#[repr(C)]
struct MemoryQuery {
    header: Header,
    usage: *mut MemoryUsage,
}

// The headers' layouts on x64.
const _: () = {
    assert!(std::mem::size_of::<Resource>() == 48);
    assert!(std::mem::size_of::<CreateDesc>() == 40);
    assert!(std::mem::size_of::<Configure>() == 144);
    assert!(std::mem::size_of::<Prepare>() == 232);
    assert!(std::mem::size_of::<Generate>() == 312);
    assert!(std::mem::size_of::<WrapDx12>() == 32);
    assert!(std::mem::size_of::<SwapChainVersion>() == 24);
    assert!(std::mem::size_of::<WaitForPresents>() == 16);
    assert!(std::mem::size_of::<PresentParams>() == 192);
};

/// The context's creation flags for these inputs and pictures; a context
/// is made again when they change.
pub(crate) fn flags(depth_inverted: bool, vectors_jittered: bool, vectors_at_output: bool, picture: DXGI_FORMAT) -> u32 {
    let mut flags = 0;
    for (on, flag) in [
        (depth_inverted, DEPTH_INVERTED),
        (vectors_jittered, MOTION_VECTORS_JITTERED),
        (vectors_at_output, MOTION_VECTORS_AT_OUTPUT),
        (hdr(picture), HIGH_DYNAMIC_RANGE),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

/// The swap chain's colour space is scRGB (`R16G16B16A16_FLOAT`) or HDR10 PQ
/// (`R10G10B10A2_UNORM` when HDR output is active).
fn hdr_with(picture: DXGI_FORMAT, hdr_active: bool) -> bool {
    picture == DXGI_FORMAT_R16G16B16A16_FLOAT
        || (picture == DXGI_FORMAT_R10G10B10A2_UNORM && hdr_active)
}

fn hdr(picture: DXGI_FORMAT) -> bool {
    hdr_with(picture, crate::hdr::hdr_active())
}

fn transfer_and_luminance(picture: DXGI_FORMAT, hdr_active: bool) -> (u32, [f32; 2]) {
    if picture == DXGI_FORMAT_R10G10B10A2_UNORM && hdr_active {
        (TRANSFER_PQ, [0.0, 10000.0])
    } else if picture == DXGI_FORMAT_R16G16B16A16_FLOAT {
        (TRANSFER_SCRGB, [0.0, 80.0])
    } else {
        (TRANSFER_SRGB, [0.0, 0.0])
    }
}

/// A three-way start option of the layer's (`auto`, `1`, `0`), as its
/// variable's value names it: `1`, `on`, `true`, `yes` turn it on; `0`,
/// `off`, `false`, `no` off; anything else, or none, is `auto`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Switch {
    Auto,
    On,
    Off,
}

impl Switch {
    pub(crate) fn parse(value: Option<&str>) -> Switch {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("1" | "on" | "true" | "yes") => Switch::On,
            Some("0" | "off" | "false" | "no") => Switch::Off,
            _ => Switch::Auto,
        }
    }

    /// On or off; `auto` as `auto` decides.
    pub(crate) fn or(self, auto: bool) -> bool {
        match self {
            Switch::On => true,
            Switch::Off => false,
            Switch::Auto => auto,
        }
    }
}

/// `LARP_FSR_FG_PROXY` (the start option of AMD's frame generation swap
/// chain), read once.
fn proxy_switch() -> Switch {
    static ASKED: OnceLock<Switch> = OnceLock::new();
    *ASKED.get_or_init(|| Switch::parse(std::env::var("LARP_FSR_FG_PROXY").ok().as_deref()))
}

/// Whether `auto` takes AMD's swap chain where it would fit (an AMD card
/// under Windows with FSR chosen). Off until the swap chain has been seen
/// working on players' cards: until then it is made only where asked for.
const PROXY_BY_DEFAULT: bool = false;

/// Whether AMD's swap chain takes the place of the layer's: where it was
/// asked for (`1`); with `auto` (unset), only where [`PROXY_BY_DEFAULT`]
/// says so, and then on an AMD card under Windows (not Wine) where FSR
/// (AMD's runtime) is the frame generation chosen. Never with `0`: there,
/// as everywhere it is not asked for, the layer shows and paces the
/// pictures as before.
pub(crate) fn wants_proxy(switch: Switch, amd_card: bool, on_wine: bool, fsr_chosen: bool) -> bool {
    switch.or(PROXY_BY_DEFAULT && amd_card && !on_wine && fsr_chosen)
}

/// [`wants_proxy`] for this run.
pub(crate) fn proxy_wanted(amd_card: bool, on_wine: bool, fsr_chosen: bool) -> bool {
    wants_proxy(proxy_switch(), amd_card, on_wine, fsr_chosen)
}

/// The version of AMD's swap chain to make, of those `offered`, for the
/// frame generation version asked for (`LARP_FSR_FG_VERSION`, `fg_asked`):
/// with one asked for, the first swap chain of its line (`3.1` of `3.1.6`),
/// so that the two match; else none: the runtime's own pick, its newest
/// (4.0.0 where the driver has it, which Driver-Assisted Frame Pacing
/// takes; a 3.1.6 or later one the driver may raise to it).
fn swap_chain_pick(offered: &[(u64, String)], fg_asked: Option<&str>) -> Option<(u64, String)> {
    // (`newest`, `default`: none; `FSR 3.1` is `3.1`, [`ffx::wanted`].)
    let asked = ffx::wanted(fg_asked?)?;
    let line = asked.split('.').take(2).collect::<Vec<_>>().join(".");
    // The line's first (newest) swap chain, matched as any pin is ([`ffx::pick`]).
    ffx::pick(offered, &line)
}

/// The FSR input size and the scene's rectangle in it: the picture's own
/// where the layer generates; with AMD's swap chain, whose input is its back
/// buffer (the window's size), the window and the part of it the picture is
/// drawn into (`viewport`, [`crate::planes::aspect_viewport`]; the whole
/// buffer where none), so that the bars beside it are not generated.
pub(crate) fn frame_geometry(
    picture: [u32; 2],
    proxy_display: Option<[u32; 2]>,
    viewport: Option<D3D12_VIEWPORT>,
) -> ([u32; 2], [i32; 4]) {
    let display = proxy_display.unwrap_or(picture);
    let [width, height] = display.map(|extent| extent as i32);
    let (Some(_), Some(vp)) = (proxy_display, viewport) else { return (display, [0, 0, width, height]) };
    let x = (vp.TopLeftX.round() as i32).clamp(0, width);
    let y = (vp.TopLeftY.round() as i32).clamp(0, height);
    let right = ((vp.TopLeftX + vp.Width).round() as i32).clamp(x, width);
    let bottom = ((vp.TopLeftY + vp.Height).round() as i32).clamp(y, height);
    (display, [x, y, right - x, bottom - y])
}

/// `ffxCreateContextDescFrameGenerationSwapChainWrapDX12`.
#[repr(C)]
struct WrapDx12 {
    header: Header,
    swap_chain: *mut *mut c_void,
    queue: *mut c_void,
}

/// `ffxCreateContextDescFrameGenerationSwapChainVersionDX12`.
#[repr(C)]
struct SwapChainVersion {
    header: Header,
    version: u32,
}

/// `ffxDispatchDescFrameGenerationSwapChainWaitForPresentsDX12`.
#[repr(C)]
struct WaitForPresents {
    header: Header,
}

/// `FFX_FRAMEGENERATION_SWAPCHAIN_DX12_VERSION`: the headers the swap
/// chain's descriptions are from (4.0.0).
const SWAP_CHAIN_VERSION: u32 = 4 << 22;

/// The context of AMD's swap chain while it is the layer's ([`wrap`]; 0:
/// none), and that swap chain (its pointer): the frame generation context
/// goes onto that swap chain alone ([`proxy_on`]).
static SWAP_CONTEXT: AtomicUsize = AtomicUsize::new(0);
static SWAP_CHAIN: AtomicUsize = AtomicUsize::new(0);

/// Whether the layer's swap chain is AMD's.
pub(crate) fn proxy() -> bool {
    SWAP_CONTEXT.load(Relaxed) != 0
}

/// AMD's swap chain was given up for FSR's frame generation ([`give_up_proxy`]).
static PROXY_GIVEN_UP: AtomicBool = AtomicBool::new(false);

/// Whether AMD's swap chain generates FSR's frames (it is the layer's, and
/// was not given up): the layer's presents are then only the title's.
pub(crate) fn proxy_generates() -> bool {
    proxy() && !PROXY_GIVEN_UP.load(Relaxed)
}

/// Whether `swap_chain` is AMD's and generates: FSR frame generation is then
/// given to it rather than generated and paced by the layer.
pub(crate) fn proxy_on(swap_chain: &IDXGISwapChain3) -> bool {
    proxy_generates() && SWAP_CHAIN.load(Relaxed) == swap_chain.as_raw() as usize
}

/// FSR's frame generation is not given to AMD's swap chain again in this
/// run (said once, with `why`): the layer generates, shows and paces the
/// frames, through that swap chain, which presents them as they are while
/// no context is configured onto it (`crate::dlssfg` has taken it off).
pub(crate) fn give_up_proxy(why: std::fmt::Arguments) {
    if !PROXY_GIVEN_UP.swap(true, Relaxed) {
        tracing::warn!(
            "FSR frame generation: AMD's swap chain: {why}; from now on the layer generates, shows and paces the frames"
        );
    }
}

/// Hands `swap_chain`, presenting on `queue`, to AMD's frame generation
/// swap chain, when the runtime has one. AMD's runtime does not wrap: it
/// releases the swap chain it is given and makes a new one for the same
/// window (FidelityFX SDK, `ffxReplaceSwapchainForFrameinterpolationDX12`),
/// which Windows allows only once no other swap chain of the window lives.
/// So the layer keeps no reference of its own: `Ok` is AMD's swap chain;
/// `Err(Some(_))` gives the layer's back untouched (no runtime, AMD's
/// already made); `Err(None)`: the runtime took it and failed, and the
/// caller makes its own again. Each way it fails says so in one line.
pub(crate) fn wrap(swap_chain: IDXGISwapChain3, queue: &ID3D12CommandQueue) -> Result<IDXGISwapChain3, Option<IDXGISwapChain3>> {
    if proxy() || PROXY_GIVEN_UP.load(Relaxed) {
        return Err(Some(swap_chain));
    }
    // (Loaded by now where it is there: `crate::dlssfg::prepare`.)
    let loaded = ffx::prepare(ffx::Library::Amd).is_ok();
    let Some(api) = ffx::api(ffx::Library::Amd).filter(|_| loaded) else {
        tracing::warn!("FSR frame generation: no AMD FidelityFX runtime for its swap chain; the layer shows and paces the frames");
        return Err(Some(swap_chain));
    };
    let Ok(four) = swap_chain.cast::<IDXGISwapChain4>() else {
        tracing::warn!("FSR frame generation: the swap chain is no IDXGISwapChain4; the layer shows and paces the frames");
        return Err(Some(swap_chain));
    };
    drop(swap_chain);
    let offered = ffx::versions(ffx::Library::Amd, ffx::CREATE_FGSWAPCHAIN_WRAP_DX12);
    let pick = swap_chain_pick(&offered, std::env::var("LARP_FSR_FG_VERSION").ok().as_deref());
    tracing::info!(
        offered = ?offered.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(),
        picked = pick.as_ref().map_or("the runtime's", |(_, name)| name.as_str()),
        "FSR frame generation: AMD's swap chain versions"
    );
    // The layer's only reference goes in; the runtime releases it, and on
    // success leaves its own swap chain there with one reference for us.
    let mut raw = four.into_raw();
    let mut version = SwapChainVersion { header: Header::new(ffx::CREATE_FGSWAPCHAIN_VERSION_DX12), version: SWAP_CHAIN_VERSION };
    let mut override_version = OverrideVersion {
        header: Header { kind: ffx::OVERRIDE_VERSION, next: &mut version.header },
        id: pick.as_ref().map_or(0, |(id, _)| *id),
    };
    let chained: *mut Header = if pick.is_some() { &mut override_version.header } else { &mut version.header };
    let mut desc = WrapDx12 {
        header: Header { kind: ffx::CREATE_FGSWAPCHAIN_WRAP_DX12, next: chained },
        swap_chain: &mut raw,
        queue: queue.as_raw(),
    };
    let mut handle: ffx::Context = std::ptr::null_mut();
    // SAFETY: descriptions that live until the call returns; a live swap
    // chain (whose one reference the call takes) and queue.
    let result = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
    if result != OK || handle.is_null() || raw.is_null() {
        // What `raw` holds now is not ours: the runtime released the
        // layer's swap chain.
        tracing::warn!(result, "FSR frame generation: AMD's swap chain could not be made (FidelityFX {result}); the layer makes its own again and shows and paces the frames");
        return Err(None);
    }
    // SAFETY: the one reference of ours, to the swap chain the call left there.
    let back = unsafe { IDXGISwapChain4::from_raw(raw) };
    let Ok(three) = back.cast::<IDXGISwapChain3>() else {
        drop(back);
        // SAFETY: the context just made; its swap chain is let go.
        unsafe { (api.destroy)(&mut handle, std::ptr::null()) };
        tracing::warn!("FSR frame generation: AMD's swap chain is no IDXGISwapChain3; the layer makes its own again");
        return Err(None);
    };
    SWAP_CHAIN.store(three.as_raw() as usize, Relaxed);
    SWAP_CONTEXT.store(handle as usize, Relaxed);
    let provider = ffx::provider(ffx::Library::Amd, &mut handle).unwrap_or_else(|| "?".to_owned());
    tracing::info!(provider, "FSR frame generation: AMD's swap chain presents and paces the frames");
    Ok(three)
}

/// AMD's swap chain is about to go (its window was destroyed): its context
/// is destroyed, after the frame generation context it had
/// (`crate::dlssfg::swap_chain_gone`), as AMD's shutdown order is; the next
/// swap chain may be AMD's again.
pub(crate) fn release_proxy() {
    SWAP_CHAIN.store(0, Relaxed);
    set_interface(None);
    let context = SWAP_CONTEXT.swap(0, Relaxed);
    if context == 0 {
        return;
    }
    let Some(api) = ffx::api(ffx::Library::Amd) else { return };
    let mut handle = context as ffx::Context;
    // SAFETY: the swap chain's context, which nothing configures any more.
    let result = unsafe { (api.destroy)(&mut handle, std::ptr::null()) };
    if result != OK {
        tracing::warn!(result, "FSR frame generation: AMD's swap chain context could not be destroyed");
    }
}

/// AMD's swap chain calls this during the title's Present to record the
/// generation (`FfxApiFrameGenerationDispatchFunc`); the user context is
/// our frame generation context.
unsafe extern "C" fn generation_callback(params: *mut Header, context: *mut c_void) -> u32 {
    let Some(api) = ffx::api(ffx::Library::Amd) else { return ffx::ERROR };
    let mut handle: ffx::Context = context;
    // SAFETY: the runtime's description and a live context of ours (it is
    // configured off the swap chain before it is destroyed).
    unsafe { (api.dispatch)(&mut handle, params) }
}

/// The title's interface planes and the layer's panels, put over every
/// picture AMD's swap chain shows of one frame of the title's, real or
/// generated, in a window of `size` and `format`; the planes into
/// `viewport` where the picture is ([`crate::planes::aspect_viewport`]).
pub(crate) struct PresentUi {
    pub planes: Vec<(ID3D12Resource, DXGI_FORMAT)>,
    pub panels: Option<crate::overlay::PreparedPanels>,
    pub size: [u32; 2],
    pub format: DXGI_FORMAT,
    pub viewport: Option<D3D12_VIEWPORT>,
}

static INTERFACE: Mutex<Option<Arc<PresentUi>>> = Mutex::new(None);

fn interface() -> std::sync::MutexGuard<'static, Option<Arc<PresentUi>>> {
    INTERFACE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The interface put over AMD's swap chain's pictures from now on (none:
/// the pictures as they are).
pub(crate) fn set_interface(ui: Option<PresentUi>) {
    let ui = ui.filter(|ui| !ui.planes.is_empty() || ui.panels.is_some());
    *interface() = ui.map(Arc::new);
}

fn wait_for_presents() -> Result<(), u32> {
    let mut swap = SWAP_CONTEXT.load(Relaxed) as ffx::Context;
    if swap.is_null() {
        return Ok(());
    }
    let Some(api) = ffx::api(ffx::Library::Amd) else { return Err(ffx::ERROR) };
    let wait = WaitForPresents { header: Header::new(ffx::DISPATCH_FGSWAPCHAIN_WAIT_FOR_PRESENTS_DX12) };
    // SAFETY: the swap chain's context, live while it is the layer's.
    let result = unsafe { (api.dispatch)(&mut swap, &wait.header) };
    if result == OK { Ok(()) } else { Err(result) }
}

/// Before the title's planes are copied again for the next frame, or the
/// panels change: AMD's swap chain is done putting the last ones over its
/// pictures. Unchanged panels and no planes: nothing to wait for (a panel's
/// buffer is never written again).
pub(crate) fn finish_interface(panels: Option<&crate::overlay::PreparedPanels>) -> Result<(), u32> {
    let in_use = interface().as_ref().is_some_and(|ui| !ui.planes.is_empty() || ui.panels.as_ref() != panels);
    if in_use {
        wait_for_presents()?;
        set_interface(None);
    }
    Ok(())
}

/// `ffxCallbackDescFrameGenerationPresent`.
#[repr(C)]
struct PresentParams {
    header: Header,
    device: *mut c_void,
    command_list: *mut c_void,
    current: Resource,
    current_ui: Resource,
    output: Resource,
    generated: bool,
    frame: u64,
}

/// The D3D12 state an `FfxApiResourceState` names.
fn d3d12_state(state: u32) -> D3D12_RESOURCE_STATES {
    use windows::Win32::Graphics::Direct3D12::*;
    let mut out = D3D12_RESOURCE_STATE_COMMON.0;
    for (bit, d3d) in [
        (1 << 1, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        (1 << 2, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        (1 << 3, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
        (1 << 4, D3D12_RESOURCE_STATE_COPY_SOURCE),
        (1 << 5, D3D12_RESOURCE_STATE_COPY_DEST),
        (1 << 6, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT),
        (1 << 8, D3D12_RESOURCE_STATE_RENDER_TARGET),
    ] {
        if state & bit != 0 {
            out |= d3d.0;
        }
    }
    D3D12_RESOURCE_STATES(out)
}

/// Render target views of our own for the present callback, which runs on
/// AMD's swap chain's thread: a ring.
struct Views {
    heap: ID3D12DescriptorHeap,
    start: usize,
    step: usize,
    next: AtomicUsize,
}

// SAFETY: a D3D12 heap (free-threaded) and plain values.
unsafe impl Send for Views {}
// SAFETY: as above.
unsafe impl Sync for Views {}

const VIEW_RING: usize = 16;

fn views(host: &crate::host::Host) -> Option<&'static Views> {
    use windows::Win32::Graphics::Direct3D12::*;
    static VIEWS: OnceLock<Option<Views>> = OnceLock::new();
    VIEWS
        .get_or_init(|| {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: VIEW_RING as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            };
            // SAFETY: plain object creation on the host device.
            let heap: ID3D12DescriptorHeap = unsafe { host.device.CreateDescriptorHeap(&desc) }.ok()?;
            // SAFETY: plain queries.
            let (start, step) = unsafe {
                (
                    heap.GetCPUDescriptorHandleForHeapStart().ptr,
                    host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize,
                )
            };
            Some(Views { heap, start, step, next: AtomicUsize::new(0) })
        })
        .as_ref()
}

/// Every picture AMD's swap chain shows, real and generated alike (its
/// present callback): a line every 5 s with how many a second, the one
/// count of the generated pictures there is under it (the layer presents
/// only the title's own).
fn count_shown() {
    static SINCE: Mutex<Option<(std::time::Instant, u32)>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let mut held = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let (start, n) = held.get_or_insert((now, 0));
    *n += 1;
    let seconds = now.duration_since(*start).as_secs_f64();
    if seconds >= 5.0 {
        tracing::info!(
            "FSR frame generation: AMD's swap chain showed {:.1} pictures a second (real and generated)",
            f64::from(*n) / seconds
        );
        *held = Some((now, 0));
    }
}

/// AMD's swap chain calls this for every picture it shows, real or
/// generated (`FfxApiPresentCallbackFunc`), on its own thread, to put it
/// into the buffer that is presented: copied, with the interface over it.
/// It takes none of the layer's locks but the interface's, held for a
/// moment: the title's Present waits for it.
unsafe extern "C" fn present_callback(params: *mut PresentParams, _context: *mut c_void) -> u32 {
    // Nothing unwinds into the runtime.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: the runtime's description, live through the call.
        unsafe { compose(&*params) }
    }))
    .unwrap_or_else(|_| {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::error!("FSR frame generation: AMD's present callback failed; its pictures go without the interface (said once)");
        }
        ffx::ERROR
    })
}

/// [`present_callback`]'s work.
///
/// # Safety
///
/// `p` is the runtime's, with its list open and its resources live.
unsafe fn compose(p: &PresentParams) -> u32 {
    use windows::Win32::Graphics::Direct3D12::*;
    count_shown();
    let Some(host) = crate::host::host() else { return ffx::ERROR };
    // SAFETY: borrowed pointers the runtime gives for the call.
    let (Some(list), Some(current), Some(output)) = (unsafe {
        (
            ID3D12GraphicsCommandList::from_raw_borrowed(&p.command_list),
            ID3D12Resource::from_raw_borrowed(&p.current.resource),
            ID3D12Resource::from_raw_borrowed(&p.output.resource),
        )
    }) else {
        return ffx::ERROR;
    };
    let (current_state, output_state) = (d3d12_state(p.current.state), d3d12_state(p.output.state));
    let out_size = [p.output.description.width, p.output.description.height];
    let ui = interface().clone().filter(|ui| ui.size == out_size);
    let to = |resource: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES| {
        if from != to {
            // SAFETY: an open list the runtime gave and its resources.
            unsafe { list.ResourceBarrier(&[crate::host::transition(resource, from, to)]) };
        }
    };
    to(current, current_state, D3D12_RESOURCE_STATE_COPY_SOURCE);
    to(output, output_state, D3D12_RESOURCE_STATE_COPY_DEST);
    // SAFETY: as above.
    unsafe { list.CopyResource(output, current) };
    let mut last = D3D12_RESOURCE_STATE_COPY_DEST;
    if let Some(ui) = ui.as_deref()
        && !ui.planes.is_empty()
        && let Some(views) = views(host)
    {
        to(output, last, D3D12_RESOURCE_STATE_RENDER_TARGET);
        last = D3D12_RESOURCE_STATE_RENDER_TARGET;
        let slot = views.next.fetch_add(1, Relaxed) % VIEW_RING;
        let target = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: views.start + slot * views.step };
        // SAFETY: a slot of our own heap and the runtime's live buffer.
        unsafe { host.device.CreateRenderTargetView(output, None, target) };
        let _ = &views.heap;
        for (plane, viewed) in &ui.planes {
            crate::planes::record_to(host, list, target, ui.size, ui.format, plane, *viewed, true, ui.viewport);
        }
    }
    if let Some(panels) = ui.as_deref().and_then(|ui| ui.panels.as_ref()) {
        to(output, last, D3D12_RESOURCE_STATE_COPY_DEST);
        last = D3D12_RESOURCE_STATE_COPY_DEST;
        panels.record(host, list, output);
    }
    to(output, last, output_state);
    to(current, D3D12_RESOURCE_STATE_COPY_SOURCE, current_state);
    OK
}

/// A frame generation context of the runtime's.
pub(crate) struct Context {
    /// The runtime that made it.
    library: ffx::Library,
    handle: ffx::Context,
    /// The swap chain it is configured onto, AMD's ([`proxy_on`]; 0: none).
    configured_onto: AtomicUsize,
    /// The number of the next frame given to it.
    next: AtomicU64,
    /// The version the runtime runs for it, as it names it.
    pub(crate) provider: String,
    /// The card memory it took, in bytes (0: not said).
    pub(crate) memory: u64,
}

// SAFETY: the runtime's handle, used under [`crate::dlssfg`]'s lock.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Context {
    /// Takes the context off AMD's swap chain, if it is on it, and waits
    /// until that swap chain has shown what it was given: before a frame is
    /// presented without the context's inputs, before another context is
    /// configured onto the swap chain, and before this one is destroyed.
    pub(crate) fn pause_proxy(&self) {
        let onto = self.configured_onto.load(Relaxed);
        if onto == 0 {
            return;
        }
        let Some(api) = ffx::api(self.library) else { return };
        let off = Configure {
            header: Header::new(ffx::CONFIGURE_FRAMEGENERATION),
            swap_chain: onto as *mut c_void,
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: std::ptr::null(),
            generation_callback_context: std::ptr::null_mut(),
            enabled: false,
            allow_async: false,
            hudless: Resource::NONE,
            flags: 0,
            only_generated: false,
            rect: [0; 4],
            frame: self.next.load(Relaxed),
        };
        let mut handle = self.handle;
        // SAFETY: a live context and its swap chain, under `crate::dlssfg`'s
        // locks, which the title's Present on that swap chain is under too.
        let result = unsafe { (api.configure)(&mut handle, &off.header) };
        if result == OK {
            self.configured_onto.store(0, Relaxed);
        } else {
            tracing::warn!(result, "FSR frame generation: AMD's swap chain could not be configured off");
        }
        match wait_for_presents() {
            Ok(()) => set_interface(None),
            Err(result) => tracing::warn!(result, "FSR frame generation: AMD's swap chain's presents could not be waited for"),
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        self.pause_proxy();
        let Some(api) = ffx::api(self.library) else { return };
        // Every list of ours that named the context has run (as for NGX's
        // feature, `crate::dlssfg`). The SDK's shutdown configures the
        // context off first to flush its replacement swap chain's work
        // ([`Self::pause_proxy`]; none where the layer generates).
        // SAFETY: a context the runtime made.
        let result = unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) };
        if result != OK {
            tracing::warn!(result, generator = self.library.name(), "frame generation: the context could not be destroyed");
        }
    }
}

/// What one generation is given.
pub(crate) struct Frame<'a> {
    /// The swap chain the pictures are shown on.
    pub swap_chain: *mut c_void,
    /// Our copies of the frame's depth and motion vectors, in the state of
    /// a shader's read outside the pixel stage.
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    /// The title's picture, in the same state; and the generated one's
    /// texture, in the state of unordered access (none under AMD's swap
    /// chain, which has its own). Each is left as it was.
    pub picture: &'a ID3D12Resource,
    pub output: Option<&'a ID3D12Resource>,
    /// The scene's rectangle in the input colour ([`frame_geometry`]).
    pub rect: [i32; 4],
    pub format: DXGI_FORMAT,
    /// The context goes onto AMD's swap chain, `swap_chain` ([`proxy_on`]),
    /// which records the generation itself; `allow_async`: on a compute
    /// queue of its own, where the context was made for it.
    pub proxy: bool,
    pub allow_async: bool,
    pub render: [u32; 2],
    /// As the title gives them to its upscaler: jitter in render pixels,
    /// the motion vectors' scale to pixels, the two plane distances in its
    /// order and the vertical field of view in radians.
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub planes: [f32; 2],
    pub fov: f32,
    pub frame_ms: f32,
    pub reset: bool,
    /// The camera in the world: its position and its unit axes.
    pub position: [f32; 3],
    pub up: [f32; 3],
    pub right: [f32; 3],
    pub forward: [f32; 3],
    /// The colour without the interface (`crate::hudless`), read by the
    /// configuration; none: the input stays empty.
    pub hudless: Option<&'a ID3D12Resource>,
}

impl Context {
    /// The runtime that made it.
    pub(crate) fn library(&self) -> ffx::Library {
        self.library
    }

    /// A context for pictures of `size` and `format`, from inputs of
    /// `render` at most, with creation `flags` ([`flags`]).
    pub(crate) fn make(
        library: ffx::Library,
        size: [u32; 2],
        format: DXGI_FORMAT,
        render: [u32; 2],
        flags: u32,
    ) -> Result<Context, String> {
        let api = ffx::api(library).ok_or("no FidelityFX runtime")?;
        // One creation, with the chain made anew for it: the version of the headers, the
        // pinned version if any (`LARP_FSR_FG_VERSION`), the backend.
        let create = |pin: Option<u64>| -> Result<(u32, ffx::Context), String> {
            let mut backend = ffx::backend().ok_or("no host device")?;
            let mut over = OverrideVersion { header: Header { kind: ffx::OVERRIDE_VERSION, next: &mut backend.header }, id: pin.unwrap_or(0) };
            let after: *mut Header = if pin.is_some() { &mut over.header } else { &mut backend.header };
            let mut version = CreateVersion { header: Header { kind: ffx::CREATE_FRAMEGENERATION_VERSION, next: after }, version: HEADERS_VERSION };
            let mut desc = CreateDesc {
                header: Header { kind: ffx::CREATE_FRAMEGENERATION, next: &mut version.header },
                flags,
                display: size,
                max_render: render,
                format: ffx::surface_format(format),
            };
            let mut handle: ffx::Context = std::ptr::null_mut();
            // SAFETY: a chain of descriptions that live until the call returns;
            // no allocation callbacks.
            let result = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
            Ok((result, handle))
        };
        // AMD's runtime only: DittoSR's answers no version query.
        let pinned = if matches!(library, ffx::Library::Amd) { pinned_version(library) } else { None };
        let (mut result, mut handle) = create(pinned.as_ref().map(|(id, _)| *id))?;
        if pinned.is_some() && (result != OK || handle.is_null()) {
            // The pin refused: the runtime's own pick, as without the switch.
            tracing::warn!(result, "FSR frame generation: the pinned version was refused; made with the newest instead");
            (result, handle) = create(None)?;
        }
        if result != OK || handle.is_null() {
            return Err(format!("the context could not be made (FidelityFX {result})"));
        }
        // (DittoSR's own context answers no version query.)
        let provider = ffx::provider(library, &mut handle).unwrap_or_else(|| match library {
            ffx::Library::Amd => "?".to_owned(),
            ffx::Library::Ditto => "DittoSR".to_owned(),
        });
        let mut usage = MemoryUsage::default();
        let mut query = MemoryQuery { header: Header::new(ffx::QUERY_FRAMEGENERATION_GPU_MEMORY_USAGE), usage: &mut usage };
        // SAFETY: a context the runtime made; it writes the usage.
        let memory = if unsafe { (api.query)(&mut handle, &mut query.header) } == OK { usage.total } else { 0 };
        Ok(Context { library, handle, configured_onto: AtomicUsize::new(0), next: AtomicU64::new(0), provider, memory })
    }

    /// Records the generation of the frame before `f`'s picture on `list`;
    /// Err: the call that failed and its code.
    pub(crate) fn generate(&self, list: &ID3D12GraphicsCommandList, f: &Frame) -> Result<(), String> {
        let api = ffx::api(self.library).ok_or("no FidelityFX runtime")?;
        let frame = self.next.fetch_add(1, Relaxed);
        let rect = f.rect;
        let mut handle = self.handle;
        // Under AMD's swap chain it generates and shows the frame itself:
        // the context goes onto it, with the callbacks that record the
        // generation and put the interface over every picture shown, and
        // only the configuration and the preparation are ours. (AMD's
        // runtime only: DittoSR's has no swap chain.)
        let onto = f.proxy && self.library == ffx::Library::Amd;
        let own_flags = if onto { 0 } else { NO_SWAP_CHAIN };
        let configure = Configure {
            header: Header::new(ffx::CONFIGURE_FRAMEGENERATION),
            swap_chain: f.swap_chain,
            present_callback: if onto { present_callback as *const c_void } else { std::ptr::null() },
            present_callback_context: std::ptr::null_mut(),
            generation_callback: if onto { generation_callback as *const c_void } else { std::ptr::null() },
            generation_callback_context: if onto { self.handle } else { std::ptr::null_mut() },
            enabled: true,
            allow_async: onto && f.allow_async,
            hudless: f.hudless.map_or(Resource::NONE, |t| ffx::resource(t, ffx::STATE_COMPUTE_READ)),
            flags: own_flags,
            only_generated: false,
            rect,
            frame,
        };
        if onto {
            self.configured_onto.store(f.swap_chain as usize, Relaxed);
        }
        // SAFETY: a context the runtime made and a description that lives
        // until the call returns.
        let result = unsafe { (api.configure)(&mut handle, &configure.header) };
        if result != OK {
            return Err(format!("configuring returned FidelityFX {result}"));
        }
        let prepare = Prepare {
            header: Header::new(match self.library {
                ffx::Library::Amd => ffx::DISPATCH_FRAMEGENERATION_PREPARE_V2,
                // The first preparation's fields: the start of this one
                // (module comment).
                ffx::Library::Ditto => ffx::DISPATCH_FRAMEGENERATION_PREPARE,
            }),
            frame,
            flags: own_flags,
            list: list.as_raw(),
            render: f.render,
            jitter: f.jitter,
            vectors_scale: f.vectors_scale.map(|v| if v == 0.0 || !v.is_finite() { 1.0 } else { v }),
            frame_ms: f.frame_ms,
            reset: f.reset,
            near: f.planes[0],
            far: f.planes[1],
            fov: f.fov,
            // As AMD's sample: the runtime's own unit.
            meters: 0.0,
            depth: ffx::resource(f.depth, ffx::STATE_COMPUTE_READ),
            vectors: ffx::resource(f.vectors, ffx::STATE_COMPUTE_READ),
            position: f.position,
            up: f.up,
            right: f.right,
            forward: f.forward,
        };
        // SAFETY: as above; an open list of ours and live textures.
        let result = unsafe { (api.dispatch)(&mut handle, &prepare.header) };
        if result != OK {
            return Err(format!("the preparation returned FidelityFX {result}"));
        }
        if onto {
            return Ok(());
        }
        let output = f.output.ok_or("no output texture")?;
        let mut outputs = [Resource::NONE; 4];
        outputs[0] = ffx::resource(output, ffx::STATE_UNORDERED_ACCESS);
        let (transfer, luminance) = transfer_and_luminance(f.format, crate::hdr::hdr_active());
        let generate = Generate {
            header: Header::new(ffx::DISPATCH_FRAMEGENERATION),
            list: list.as_raw(),
            picture: ffx::resource(f.picture, ffx::STATE_COMPUTE_READ),
            outputs,
            count: 1,
            reset: f.reset,
            // scRGB's 1.0 is 80 nits; HDR10 PQ uses 0..10000 nits.
            transfer,
            luminance,
            rect,
            frame,
        };
        // SAFETY: as above.
        let result = unsafe { (api.dispatch)(&mut handle, &generate.header) };
        if result != OK {
            return Err(format!("the generation returned FidelityFX {result}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

    use super::*;

    #[test]
    fn hdr_and_transfer_distinguish_scrgb_hdr10_pq_and_sdr() {
        assert!(hdr_with(DXGI_FORMAT_R16G16B16A16_FLOAT, false));
        assert!(hdr_with(DXGI_FORMAT_R10G10B10A2_UNORM, true));
        assert!(!hdr_with(DXGI_FORMAT_R10G10B10A2_UNORM, false));
        assert!(!hdr_with(DXGI_FORMAT_R8G8B8A8_UNORM, true));

        assert_eq!(transfer_and_luminance(DXGI_FORMAT_R16G16B16A16_FLOAT, true), (TRANSFER_SCRGB, [0.0, 80.0]));
        assert_eq!(transfer_and_luminance(DXGI_FORMAT_R10G10B10A2_UNORM, true), (TRANSFER_PQ, [0.0, 10000.0]));
        assert_eq!(transfer_and_luminance(DXGI_FORMAT_R10G10B10A2_UNORM, false), (TRANSFER_SRGB, [0.0, 0.0]));
        assert_eq!(transfer_and_luminance(DXGI_FORMAT_R8G8B8A8_UNORM, true), (TRANSFER_SRGB, [0.0, 0.0]));
    }

    #[test]
    fn switch_values_parse_to_auto_on_and_off() {
        for on in ["1", " on", "TRUE", "yes\n"] {
            assert_eq!(Switch::parse(Some(on)), Switch::On, "{on:?}");
        }
        for off in ["0", "off ", "False", "no"] {
            assert_eq!(Switch::parse(Some(off)), Switch::Off, "{off:?}");
        }
        for auto in [None, Some(""), Some("auto"), Some("2"), Some("maybe")] {
            assert_eq!(Switch::parse(auto), Switch::Auto, "{auto:?}");
        }
        assert!(Switch::On.or(false));
        assert!(!Switch::Off.or(true));
        assert!(Switch::Auto.or(true) && !Switch::Auto.or(false));
    }

    #[test]
    fn amd_swap_chain_only_where_asked_for() {
        // auto: off, even on an AMD card under Windows with FSR chosen, until
        // it is made the default there.
        assert_eq!(wants_proxy(Switch::Auto, true, false, true), PROXY_BY_DEFAULT);
        // Never by default on another card (NVIDIA keeps the layer's), under
        // Wine, or with another generator chosen.
        assert!(!wants_proxy(Switch::Auto, false, false, true));
        assert!(!wants_proxy(Switch::Auto, true, true, true));
        assert!(!wants_proxy(Switch::Auto, true, false, false));
        // Asked for: on wherever; turned off: off wherever.
        assert!(wants_proxy(Switch::On, false, true, false));
        assert!(!wants_proxy(Switch::Off, true, false, true));
    }

    #[test]
    fn the_swap_chain_follows_the_frame_generation_version_asked_for() {
        let offered = vec![(40, "4.0.0".to_owned()), (37, "3.1.7".to_owned()), (36, "3.1.6".to_owned())];
        // Nothing asked: the runtime's own pick (the newest).
        assert_eq!(swap_chain_pick(&offered, None), None);
        assert_eq!(swap_chain_pick(&offered, Some(" ")), None);
        assert_eq!(swap_chain_pick(&offered, Some("default")), None);
        assert_eq!(swap_chain_pick(&offered, Some("Newest")), None);
        // A line, or a version of it: that line's first (newest) swap chain.
        assert_eq!(swap_chain_pick(&offered, Some("3.1")).map(|v| v.0), Some(37));
        assert_eq!(swap_chain_pick(&offered, Some("3.1.4")).map(|v| v.0), Some(37));
        assert_eq!(swap_chain_pick(&offered, Some("4.0.2")).map(|v| v.0), Some(40));
        assert_eq!(swap_chain_pick(&offered, Some("FSR 3.1")).map(|v| v.0), Some(37));
        // A line is a version's start, not a part of it: `1.7` is no line here.
        assert_eq!(swap_chain_pick(&offered, Some("1.7")), None);
        // A line it does not have: the runtime's own.
        assert_eq!(swap_chain_pick(&offered, Some("5.0")), None);
    }

    #[test]
    fn proxy_uses_composited_4k_buffer_for_1440p_scene() {
        let picture = [2560, 1440];
        let back_buffer = [3840, 2160];
        assert_eq!(frame_geometry(picture, Some(back_buffer), None), (back_buffer, [0, 0, 3840, 2160]));
        assert_eq!(frame_geometry(picture, None, None), (picture, [0, 0, 2560, 1440]));
    }

    #[test]
    fn proxy_rect_excludes_bars_from_the_composited_buffer() {
        let viewport = D3D12_VIEWPORT { TopLeftX: 491.5, TopLeftY: 0.0, Width: 2857.0, Height: 2160.0, MinDepth: 0.0, MaxDepth: 1.0 };
        assert_eq!(frame_geometry([2560, 1440], Some([3840, 2160]), Some(viewport)), ([3840, 2160], [492, 0, 2857, 2160]));
        // Without AMD's swap chain the viewport does not count: the picture is generated whole.
        assert_eq!(frame_geometry([2560, 1440], None, Some(viewport)), ([2560, 1440], [0, 0, 2560, 1440]));
    }
}
