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

To capture it: set the Graphics-page cap to 120, 240 or Uncapped (and FSR
frame-gen 2x on top if wanted), play, close the game. The launcher's
Play page then shows **Last run**: average fps, 99th-percentile frame time and
1 % low (and about how many frames reached the screen with frame
generation). `logs\play.log` has the full `frame times over the whole run`
line; the Graphics page **Frame-time log** (`LARP_FRAMETIMES=1`) also writes
every frame to `logs\frametimes.csv` for graphs.

## Frame-time report — what is proven

`larp-core::frametimes` (host, 10/10): bins meet at their edges; fewer than
100 frames give no figures; an even 120 fps run reads 120.0 fps and 8.333 ms
at every percentile; percentiles take the nearest rank (990 × 8 ms + 10 ×
33 ms → 99th 8.005 ms, 99.9th 33 ms; one more 33 ms frame moves the 99th to
33 ms); lows are the mean of the slowest 1 % / 0.1 % across bins (the F2
panel's definition); frames of a second or more keep their exact time; the
run's own table driven with 30 s of 120 fps presents counts exactly the 2,399
past the 10 s warm-up and logs its line at 15 s. The launcher (50/50) reads
the same sample line, with the log's prefix and with frame generation, and
keeps the latest report of a run. The layer glue (`host.rs`, `lifecycle.rs`,
`overlay/perf.rs`) type-checks for Windows (`x86_64-pc-windows-gnu`, clippy
clean on the lines touched); the full Windows build and tests run in CI.

Cost, measured in a release build on the 2.1 GHz Xeon this was built on:
counting a frame 17.8 ns; the whole per-frame entry, the 15 s summary
included, 56.9 ns (0.0007 % of an 8.33 ms frame); a summary 71 µs, every
15 s and at exit. On by default for that reason; the CSV is opt-in.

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

## Fork survey (vodka, vodka-rdna, larp-amd, MiniXS, Revive, xmem, upstream)

Read only: nothing from those trees was built or run. Of the 21 commits
picked for porting, all 21 are in this branch (each of our commits names the
one it came from). Since then, vodka-rdna 82f9bf41 (frame generation reset on
a camera cut the game does not mark) was ported with a speed-aware check
(R108).

Looked at and left out, and why:

- Kill-lanes-go-on for five AMD pixel programs (vodka-rdna e48536bc),
  vodka's shadow-tile branch fix (7e281001): shader translator work, which
  stays untouched in this fork.
- MiniXS's 180 ms mouse-to-stick decay (8b03945f): a feel change that keeps
  the camera turning after the mouse stops; not something to change blind.
- xmem's batched object_send (2a31ba4f, "3.1 ms GPU bubble"): in ours it
  would move the upload behind the compute waits `graphics_lists` puts on
  the queue; the figure has no card or scene, and the copy it comes from is
  of unverified provenance.
- vodka's crowd and traffic density (225e47f8): a new game hook of 264
  lines that cannot be tried here.
- Anti-Lag 2 on by default (vodka-rdna 38449040): Revive a838b305 reports
  it lowered the frame rate on an RX 9070 XT; ours starts with it off and
  gives way to frame generation.

vodka's 18 commits after 926b76cb, up to 0f331e0 (16 Dec), were read the
same way, and none is taken:

- Fixes to parts only vodka has: the promoted-stage descriptor cache
  (b3fd722), the sun-tile guard for promoted bindings (1280548), the split
  lighting in its subrender (6fe66ca), its thin-list stream yield
  (19c68e6, then off by default in bf7b00e after its own A/B), its
  ultrawide crate (8080459) and its overlay advisor (f71bf6b, 90aeb8f,
  0f331e0). This fork has none of these.
- NVIDIA only: the DXCache warm-up (a40d8cf), DLSS memory release
  (90aeb8f), Reflex Frame Warp (0f3cfc6).
- Its own launcher (164d9fa and the launcher parts of others).
- The CPU prep overhaul (3f1f5ef): about 2,700 lines through the draw,
  heap-feed and submit paths, with no figures, in files that differ from
  ours by thousands of lines; it would be a rewrite, not a port. Its query
  chunk pool answers chunks made each frame; ours keeps a list's chunks
  over resets already.
- Audio placement for hybrid and six-core CPUs (db5079b): two new LARP_
  switches, for crackling not reported here.
- bc03b22 adds tests only.

## Full host + CI test tally

Host (`x86_64-unknown-linux-gnu`): launcher 50/50, larp-core 49/49 (incl.
pacing 2/2 and frametimes 10/10), larp-formats 64/0, larp-pe 14/0, larp-shader release 158/0 on
real GCN/RDNA fixtures; launcher preview UI build clean; clippy clean.

Green CI (`windows-latest`, `e9525afa`): full `cargo test --workspace` (incl.
`selected_interval` frame gate and the PR #376 PSO blob-scoping guard),
diagnostics build, shader tests with diagnostics, release build of
`larp.exe` + `larpcity.exe`, artifact staged.
