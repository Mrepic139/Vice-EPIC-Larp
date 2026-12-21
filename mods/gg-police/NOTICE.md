# Third-party material in GG Police

GG Police's own code is GPL-3.0-or-later, like the rest of ViceLarp. It builds with headers from GG Extras
(`../gg-extras`); their notices are in [GG Extras' NOTICE](../gg-extras/NOTICE.md) and repeated in short here.

## Kerosene addon API (MIT)

GG Police includes `../gg-extras/third_party/kerosene_addon.h`, Kerosene's addon header, unchanged from
[ACDevkit/Kerosene](https://github.com/ACDevkit/Kerosene) at commit `cfaa421` (0.10.1-alpha). The addon API is by
[NaVAWU](https://github.com/NaVAWU) (Kerosene pull request #30). MIT licence:
`../gg-extras/third_party/LICENSE-kerosene`.

From Kerosene, under the same licence, GG Police also takes:

- the police vehicle rows (model key and police preset hashes for the Stanier, Buffalo, Granger, Bison 1800, Buzzard,
  Lurepredator and Lowline), copied from Kerosene's `data/vehicles.txt`;
- the weapon hashes of the police loadout (Carbine Rifle, Girardi AZ1200, Service Pistol, Shocker Stun Gun, Baton,
  Flashlight), from Kerosene's weapon table (`src/weapons_default.inc`);
- how a person is told to put their hands up, flee, keep a task and ignore other events, how the aimed-at entity is
  read, and how the nearby list is read safely: these follow Kerosene's `src/npc.cpp`, `src/animals.cpp` and
  `src/game.cpp`. The code is GG Police's own.

The bridge it calls for spawning and loadouts (`../gg-extras/larp_bridge.h`) is ViceLarp's own patch to Kerosene
(`mods/kerosene-larpcity/patches/0003-larp-bridge.patch`), MIT like the rest of Kerosene.

## ViceHook (MIT)

GG Police calls ViceHook's native caller through `../gg-extras/gg_natives.h` and links against the export list in
`../gg-extras/third_party/ViceHook-imports.def`. No ViceHook code is included. ViceHook: Copyright (c) 2026 Ethan
Aldrich, MIT, shipped with Kerosene's SDK (`sdk/vicehook`).

## NativeDB (CC BY 4.0)

The native ids and argument shapes in `gg_police.cpp` (the `pn` namespace) and in `../gg-extras/gg_natives.h` come from
the NativeDB of [ScriptHook VI](https://github.com/modpapi/scripthook-vi), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), as carried in ViceHook's `natives.h` for game build 1.0.2.1.
Changed: entries picked and written as C++ wrappers. The licence covers only the rights its contributors hold in the
database; it grants nothing over the game or its publisher's material or trademarks.

## The game

GG Police contains no game code, data or assets, and is not affiliated with the game's developer or publisher. Vehicle
and weapon names are the ones Kerosene's lists use.
