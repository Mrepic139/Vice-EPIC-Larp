# Kerosene with LarpCity's fixes

Kerosene (the F3 menu) is ACDevkit's open-source mod menu (MIT). LarpCity V2 builds it from Kerosene's own source at
the pinned commit `cfaa421` (0.10.1-alpha, the version the launcher's Get Kerosene installs), with the fixes below
applied, and ships the result as `mods\Kerosene.asi`. ViceHook.dll and the `Kerosene\` data folder still come from
Kerosene's release (launcher: Get Kerosene). The menu, its pages and its look are Kerosene's, unchanged: GG Mod stays
on F9.

In game, Menu Settings shows the version as `v0.10.1-alpha+LarpCity.1`.

## What is fixed

- **Ammo that sticks.** Infinite Ammo and Refill All Ammo gave nothing to a weapon whose ammo type read 0, asked for
  9999 rounds when the game's maximum didn't read (more than some weapons hold, which the game can refuse), and never
  checked that the game kept it. Now: the weapon's ammo type, else the type the game recommends for it; its maximum,
  else 9999, else 999; read back; and for the weapon in your hands the game's own refill when none of that took.
  Refill All says how many of your weapons were filled, or that the game took none. How each weapon was filled is
  written to the log once (lines starting `[Kerosene]`), so a weapon that still doesn't fill can be named.
- **No Reload off** gives your story character a normal magazine back too, when you had become another ped meanwhile.
- **Driving with WASD stopped after opening the menu** (Kerosene issues #39, #43). Kerosene's automatic menu key under
  larp was F5, which is larp's force on-foot toggle, so every open flipped it. Under larp the automatic keys are now
  F3 (menu), Home (clean recording mode), F4 (ghost), End (noclip) and F12 (first person), the same keys the launcher
  writes, and F5, F8 (vehicle camera) and, in LarpCity, F9 (GG Mod) and F11 (GG Engine) can't be Kerosene hotkeys.
- **Teleport to Waypoint in one key** (issue #78): Page Down, changeable in Menu Settings > Hotkeys (`waypoint_key`).
- **Traffic / Pedestrian Density "None" didn't stop traffic** (issue #52). The density natives last one frame and
  Kerosene runs on about every other frame, so the game made cars and people on the frames between. With None, the
  random population the game slips in is removed every 2 s within 120 m (never you, your bodyguards, your current or
  last vehicle, a story mission's people and vehicles, or what you spawned), and random trains and boats are off
  while traffic is None. The first pass writes the population types it saw to the log.
- **Model Changer** (issue #41): after you become another ped, Kerosene says that the phone, shops and missions need
  your own character (Peds > Restore Original Character), before one of them breaks.

None of this could be play-tested where it was written: it is built from source and checked by a compiler. Kerosene
writes through ViceHook's log (`ViceHook.log`, lines starting `[Kerosene]`), which says what each fix did in your game.

## Build it yourself

    bash mods/kerosene-larpcity/fetch.sh <folder>      # Kerosene's source at cfaa421, patches applied
    mods\kerosene-larpcity\build.bat <folder>          # Windows, Visual Studio's C++ compiler

The result is `mods\kerosene-larpcity\build\Kerosene.asi`. CI does the same for every build.

## Licence

Kerosene: Copyright (c) 2026 ACDevkit and the Kerosene contributors, MIT (`LICENSE-kerosene`). The patches in
`patches\` are under the same licence. Before LarpCity built it, its source was read for network, process, registry
and file activity: it has no network code, starts no programs and touches no registry; it writes only in its own
`mods\Kerosene\` folder, and the only library it loads itself is the system's XInput (addons are found among the
modules already loaded).
