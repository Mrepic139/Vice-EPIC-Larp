# nocrashcam (tested mod)

nocrashcam is AzaelMew's mod: no crash camera (the slow-motion crash shot) while you are in a vehicle. It is
licensed GPL-3.0-only; its licence ships beside it as `extras\mods\nocrashcam\LICENSE.txt`.

- Source: <https://github.com/AzaelMew/nocrashcam>, commit `cdeea37170e6c4f9da3d05d70e9c671737987cc2`.
  `fetch.sh` fetches that commit and stops if the checkout is anything else.
- Built by LarpCity V2's CI from that source, unchanged, the way its author builds it (`build.sh`): Rust 1.98.1,
  `cargo build --release --locked --target x86_64-pc-windows-msvc` (static CRT, from its own `.cargo/config.toml`), the
  DLL named `nocrashcam.asi`. Its only dependency is `windows-sys` (with `windows-link`), pinned by its `Cargo.lock`.
- The zip carries it as `extras\mods\nocrashcam.asi`. Copy it into `mods\` (the launcher's mod library does this) to
  turn it on; remove it to turn it off. `LARP_NO_MODS=1` turns off every mod.

## What was checked

- Its whole source (`src/lib.rs`, `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `rust-toolchain.toml`) was read
  at that commit. It does not reach the network, start programs or touch the registry. The only file it writes is
  `nocrashcam.log`, beside its own module, emptied at each start.
- How it works: it waits (on its own thread) for the game image of build 1.0.2.1, checks its timestamp, size and the
  bytes of every function it relies on, then gives the game's crash-camera director a copy of its function table
  whose update is skipped while the player is in a vehicle. On any other build or code it logs why and changes
  nothing. Game code is not patched.
- Loading, checked by reading larp's loader (`apps/larp/src/mods.rs`), not by running: larp loads the `.asi` from
  `mods\` before it maps the game image, and the mod waits for the image itself. With Kerosene in `mods\`, ViceHook
  loads `.asi` files instead, from a copy in `%TEMP%`; the log is then beside that copy.
- LarpCity's own vehicle-camera code reads the same director but does not write it.
- A MinGW build of the same source (`build.sh <folder> x86_64-pc-windows-gnu`) was made on Linux: it exports only
  `DllMain` and imports only kernel32/ntdll functions (threads, module lookup, files, memory queries).
- Not played: nobody at LarpCity has driven with it yet.

## Keys

None.
