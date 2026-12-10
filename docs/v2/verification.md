# LarpCity V2 — verification record

What was actually tested, how, and where. This is deliberately honest about
the line between *verified in code/CI* and *must be measured on your
hardware*. No FPS number here is invented; the ones that need a real GPU are
marked as yours to capture.

## Over 60 fps — what is proven

The game hard-codes a 60 Hz device clock whatever its frame-rate cap. Going
above 60 means the frame clock must (a) accept a cap above 60 (or "uncap"),
(b) compute the right shorter interval, and (c) override the title's 60 Hz
request. All three are unit-tested:

**`larp-core::pacing` — ran on the Linux host, 2/2 pass**
(`cargo test -p larp-core pacing`):

- `parse_rate`: `"120"`→`Fps(120)`, `"240"`→`Fps(240)`, `"1000"`→`Fps(1000)`,
  `"0"` / `"uncap"` / `"UNLIMITED"`→`Uncut`. The launcher's above-60 and
  uncapped cap values parse to real rates.
- interval math: `Fps(120)`→8.333 ms, `Fps(240)`→4.166 ms, `Fps(1000)`→1 ms,
  `Uncut`→`Duration::ZERO` (no cap). Exactly the frame budgets >60 fps needs.

**`larp-gpu::frame::selected_interval` — ran in the green Windows CI workspace
test** (`cargo test --workspace` on `windows-latest`, commit `e9525afa`):

- asked 30 / 40 / 60 / unset → the title's own 60 Hz interval is kept (no
  artificial speed-up).
- asked 120 → 8.333 ms, 240 → 4.166 ms **replace** the title's 60 Hz interval.
  This is the gate that lets the game exceed 60 fps.
- `Uncut` → `Duration::ZERO`: no wait at all (uncapped).
- a 30 Hz scripted sequence keeps its own pace even under uncap / 144, so
  physics-locked sequences are not sped up.
- `a_zero_interval_never_waits`: the uncapped clock hands out ticks with zero
  wait.

**Not proven here, and not faked:** a measured frames-per-second figure on an
RX 9070. This build was verified in a cloud container with a *software*
Vulkan rasterizer (lavapipe) and no GPU — it cannot produce a real FPS, and
none is claimed. The pipeline is proven to admit and apply >60 / uncapped
intervals; the frames themselves are yours to clock on the card.

To capture it: in game press **F11** → Home tab has a live FPS sparkline and
current/average read-out. Set the Graphics-page cap to 120, 240 or Uncapped
(and FSR frame-gen 2x for the smooth 120+ path), then read the Home tab or
your own overlay (Radeon's, RTSS). `logs\play.log` records the run.

## AMD / RX 9070 (RDNA 4) — what is proven

- RDNA generation is detected by PCI id (Navi 48 = RX 9070 / 9070 XT); the
  launcher's "Use recommended settings" picks Series X from 16 GB and FSR for
  Radeon cards. Covered by unit tests and the green CI build.
- The larp-amd fixes (split-join non-uniform crash, tile-map-after-copy fence,
  released render-target unpin, atomic/copy-barrier budget) are compiled into
  the shipped `larp.exe` and gated behind `is_amd()` / RDNA so Windows NVIDIA
  `main` is untouched (CONTRIBUTING rule 2). MiniXS wave64 fixes likewise.

**Not proven here:** that each AMD fix behaves correctly *at runtime on an
RX 9070*. They are verified by build + CI + the upstream reports they port,
not by a run on the card. Confirming them on hardware (no crash on the paths
each fix names, stable 4K after respawn, clean FSR frame-gen pacing) is the
on-hardware step.

## Full host + CI test tally

Host (`x86_64-unknown-linux-gnu`): launcher 47/47, larp-core 39/39 (incl.
pacing 2/2), larp-formats 64/0, larp-pe 14/0, larp-shader release 158/0 on
real GCN/RDNA fixtures; launcher preview UI build clean; clippy clean.

Green CI (`windows-latest`, `e9525afa`): full `cargo test --workspace` (incl.
`selected_interval` frame gate and the PR #376 PSO blob-scoping guard),
diagnostics build, shader tests with diagnostics, release build of
`larp.exe` + `larpcity.exe`, artifact staged.
