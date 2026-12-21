# Kerosene with LarpCity's fixes

Kerosene (the F3 menu) is ACDevkit's open-source mod menu (MIT). LarpCity V2 builds it from Kerosene's own source at
the pinned commit `cfaa421` (0.10.1-alpha, the version the launcher's Get Kerosene installs), with the fixes below
applied, and ships the result as `mods\Kerosene.asi`. ViceHook.dll and the `Kerosene\` data folder still come from
Kerosene's release (launcher: Get Kerosene). The menu, its pages and its look are Kerosene's, unchanged: GG Mod stays
on F9.

In game, Menu Settings shows the version as `v0.10.1-alpha+LarpCity.3`.

## New in LarpCity.3: a bridge for LarpCity's addons

`patches\0003-larp-bridge.patch` adds one export, `kerosene_larp_bridge_v1`, and nothing you can see in the menu.
GG Police and GG Extras (Addons in Kerosene) use it so that two things they offer go through Kerosene's own tested
code instead of their own:

- **Spawn a vehicle**: the Vehicle Spawner's path, the same as a row of Vehicles > Police & Service. The model is
  loaded, a clear spot found (or the spawn refused), a preset such as a police version applied, and you are seated.
  Spawn Inside and Despawn Previous work as you set them.
- **Equip a loadout**: Weapons > Loadouts' path. What you carry of each kind is removed (not dropped) and the
  loadout put in its places, with full ammo. The addon can also read what you carry first, so it can put it back
  the same way.

Each function only queues Kerosene's own job, as a menu row does. It works only on Kerosene's own frame (an addon's
tick, menu row or event); called from anywhere else it does nothing and says so. The addon ABI (`kerosene_addon.h`)
is unchanged. Without this patch (stock Kerosene), the addons grey those rows out and never call them.

Checked in Kerosene's simulator: 12 checks for the bridge (bad arguments refused, nothing done outside the frame,
a Police Stanier spawned with its police preset, a loadout queued and a second one at once refused as busy), in
`tests/sim/addons_test.cpp`, which the patch extends. The patch also gives the simulator's Windows shim the two
process calls `src/util.cpp` needs at this commit, so the simulator builds again. Not checked in game yet.

## New in LarpCity.2

### Every weapon (Weapons page)

- **Give Every Weapon** (Weapons > Give Weapons, first row; press it twice within 3 s). Gives every weapon in the
  lists to your character, one at a time, with full ammo. That includes the hidden and odd ones: Easter Egg,
  Wheee Disc, Coil, the sports balls, golf clubs and tools. Each category page has its own **Give All <category>**.
  - The list is Kerosene's own: 289 weapon hashes generated from the game's English weapon text table, plus any lines
    you add to `Kerosene\weapons.txt`. Only hashes the running game says are weapons (`IS_WEAPON_VALID`) are listed or
    given, whatever their category. Nothing is guessed.
  - The weapons go into the inventory with the game's "store" landing, so nothing is equipped, thrown or dropped.
    Your body still carries only 2 long guns, 2 handguns, a melee weapon and a throwable, and the weapon wheel shows
    only those. Put the others in your hands from Loadouts or a weapon's own row.
  - What you already have is skipped. Whatever the game refuses is counted, named in the log and reported at the
    end. Five refusals in a row stop it.
  - This gives weapons; it does not **unlock** them. The game has no native that sets its shop unlock flags (the
    unlock natives only read them), so the shops still show what the story has unlocked.
- **Search Weapons** (Weapons > Give Weapons): finds any weapon by part of its name (English or the selected
  language) or by its hash.
- **`Kerosene\weapons.txt` is read.** The file always said "Add lines to add weapons", but Kerosene never read it.
  - Lines of the form `0xHASH|Name` now add a weapon or rename one; a line that isn't a hash is skipped.
  - Menu Settings > Reload Data Files reads the file again.
- **Weapon Tint** (Weapons, EXP: not checked in game yet). Puts the tint you pick on the weapon in your hands, and
  again whenever you draw another.
  - It is visual only. The game has no weapon tint setter, so Kerosene uses the general object tint
    (`SET_OBJECT_TINT_INDEX`) on the weapon's object. The weapon's own record and the shops keep their tint.
  - How many tints a weapon has isn't known; a tint it doesn't have changes nothing. **Tint Now** shows the tint the
    game reports, and the log says whether a tint took.
  - Off puts the weapon's own tint back.
- **Attachments are not possible**, and the Weapons page says so (N/A row).
  - The game's attachments are items of its catalog's `weapon_mod` class, but no native in this build attaches one.
  - Kerosene has no list of their ids, and LarpCity doesn't invent ids, so it can't give them as items either.

### Clothing (Wardrobe)

- **Search All Clothing / Search Hair & Body**, at the top of Wardrobe > Clothing and Hair & Body.
  - It searches every category at once: part of a name, a colour, or an item id. Results are capped at 300 rows.
  - It works for Jason and Lucia, for a model you became in Peds, and for an NPC (NPC Inspector > Clothing).
- **Random Look** (Character Looks): one of the model's own looks, never the one Kerosene put on last.
- What "everything wearable" means, honestly:
  - Kerosene's Wardrobe already lists the game's whole clothing catalog: 6,311 items in 43 categories, Outfits &
    Uniforms included, taken from the game's own catalog. Wardrobe Items Only is off by default, and Both Genders
    lists the other body's pieces too.
  - For Jason and Lucia, selecting a piece they don't own adds it to their wardrobe. When the game refuses to add
    it, the piece is put on the live character only, and a later wardrobe change can take it off.
  - Shop ownership flags aren't changed.

### Bugs fixed

- **The gun modes hit your own vehicle.** Shooting from a vehicle, the aim line from the camera ran through your
  own car. The Force Gun pushed it, the Teleport Gun put you on its roof, and explosive rounds hit it. Now the
  line leaves the vehicle you're in out, and the gun modes never act on it.
- **Turn Everything Off and Unload Kerosene left a lot on.** They didn't touch:
  - the weapon options (Infinite Ammo, No Reload, Impact Effect, One-Hit Kills);
  - the vehicle options (Indestructible, Auto Repair, Infinite Fuel, Engine Power, Top Speed Boost);
  - Stay Undressed.

  After Unload, the game also kept the bottomless magazine that No Reload had set. Both now switch all of these off.
- **Indestructible stayed on cars you had left.** Turning it off only made the car you were in damageable again.
  Now it is undone on every car it was on that still exists.
- **Top Speed Boost stayed on cars you had left.** Setting it back to 0 left the boost on them, and getting back into
  one didn't remove it. Now it comes off all of them.
- **Untranslated category names.** Give Weapons' category rows weren't translated (the category pages' titles were).
- **Stale tests.** Kerosene's simulator tests still expected F5 as the larp menu key. They now check F3, that F2 and
  F5 to F10 can't be hotkeys, that F5 doesn't open the menu, and that Page Down is the waypoint key.

### Small hitches fixed (from Kerosene 0.11.1)

Kerosene 0.11.1 (ACDevkit, upstream commit `9bdbe08`) fixed hitches that came every second or two. LarpCity applies
the ones that are in Kerosene's own code to 0.10.1 (`patches\0002-hitch-fixes-from-0.11.1.patch`), unchanged otherwise:

- **Hide From Capture** no longer lists every window on your desktop every 2 s while it is off, and the open menu no
  longer does it every frame: ViceHook's menu window is found once and kept.
- **Speedometer, Info Panel, NPC marker, ESP fade.** They changed every frame, so the menu's window repainted every
  frame while they were on. Now they change 10 times a second (the ESP fade in 16 steps).
- **Reading what a ped wears** (Wardrobe, outfits) took several hundred system calls, up to 280 ms on the game's
  script thread. Now it asks Windows once per memory region and remembers the answer.

Not included: ViceHook's own fix (it asked every empty XInput slot in one frame every 2 s) is in ViceHook.dll, which
comes prebuilt from Kerosene's 0.10.1 release, so it can't be patched here. The controller reader that opened every
HID device every 2 s isn't in 0.10.1 (it came with 0.10.2), so there is nothing to fix.

All the hotkeys stay as they were: F3 menu, Home clean recording mode, F4 ghost, End noclip, F12 first person,
Page Down waypoint. LarpCity.2 and LarpCity.3 add no hotkey and no settings.ini key.

## What is fixed (LarpCity.1)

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

None of this could be play-tested where it was written. It is built from source, checked by a compiler, and run
against Kerosene's own simulator (a fake game on Linux that checks every native call against the native list).
Kerosene writes through ViceHook's log (`ViceHook.log`, lines starting `[Kerosene]`), which says what each fix did in
your game.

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
