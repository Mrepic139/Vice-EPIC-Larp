# Third-party material in GG Extras

## Kerosene addon API (MIT)

`third_party/kerosene_addon.h` is Kerosene's addon header, included unchanged from
[ACDevkit/Kerosene](https://github.com/ACDevkit/Kerosene) at commit `cfaa421` (0.10.1-alpha). The addon API is by
[NaVAWU](https://github.com/NaVAWU) (Kerosene pull request #30). MIT licence: `third_party/LICENSE-kerosene`.

The teleport landing in `gg_extras.cpp` (hold heights, settle, water check, sink watch) follows Kerosene's
`src/teleport.cpp` under the same licence. In `gg_shots.inc`, photo mode's free camera (the camera types tried, how a
camera is made and checked, the rotation units learned from the gameplay camera, the controls) follows
`src/freecam.cpp` and `src/game.cpp`, and forcing and handing back the weather follows `src/weather.cpp`, under the
same licence. In 1.2.0, the phone map's pin (a blip added, moved and removed the way Kerosene's map markers are,
`src/engine_vicehook.cpp`), loading a vehicle model (`src/game.cpp`) and setting the weather within the weather cycle
(`src/weather.cpp`) follow Kerosene the same way. The code is GG Extras' own.

In 1.6.0, *Give weapon set* offers Kerosene's four preset loadouts (`src/weapons.cpp`, `kPresets`: their names and
weapon hashes, copied as data) and gives them through the LarpCity bridge (`larp_bridge.h`), which LarpCity's own patch
0003 adds to Kerosene. *Into the nearest vehicle* reads the game's nearby-vehicles list the way Kerosene's nearby scan
does (`src/game.cpp`: the array's layout and the guarded reads).

## ViceHook (MIT)

`third_party/ViceHook-imports.def` lists the names of seven functions ViceHook.dll exports, so an import library can be
made without ViceHook's SDK. `gg_natives.h` calls them the way ViceHook's `nativecaller.h` does. Two more exports,
`blockGameInput` and `getPadState`, are looked up by name when GG Extras runs (a ViceHook without them still loads it;
the pad is then read through XInput), and Quick Resume (1.2.0) looks up `spawnVehicle` the same way (its signature as in
the SDK's `main.h`; a ViceHook without it is fine: the vehicle is left out). No ViceHook code is included. ViceHook:
Copyright (c) 2026 Ethan Aldrich, MIT, shipped with Kerosene's SDK (`sdk/vicehook`).

The GG Mod (F9) features in `gg_extras.cpp` (which natives each one calls, with which arguments, what turning it off
undoes, and what is re-applied every frame or every half second) follow ViceHook's sample menu
(`sdk/vicehook/menu/menu.cpp`), under the same licence. The code is GG Extras' own.

## NativeDB (CC BY 4.0)

The native ids, argument shapes and confidence notes in `gg_natives.h` come from the NativeDB of
[ScriptHook VI](https://github.com/modpapi/scripthook-vi), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), as carried in ViceHook's `natives.h` for game build 1.0.2.1.
Changed: 115 entries picked and written as C++ wrappers (1.6.0: GET_CLOSEST_VEHICLE and GIVE_WEAPON_COLLECTION_TO_PED
taken out, GET_PED_NEARBY_VEHICLES and IS_ENTITY_A_VEHICLE added). The licence covers only the rights its contributors hold in the
database; it grants nothing over the game or its publisher's material or trademarks.

## Menyoo

LarpCity's GG Mod menu takes ideas from what Menyoo-style menus offer (pages of player, vehicle, weapon, world and fun
switches). It contains no Menyoo code or binaries: Menyoo's core is closed and its licence forbids redistributing or
repackaging it.

## The game

GG Extras contains no game code, data or assets, and is not affiliated with the game's developer or publisher.
