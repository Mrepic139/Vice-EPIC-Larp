# Third-party material in GG Extras

## Kerosene addon API (MIT)

`third_party/kerosene_addon.h` is Kerosene's addon header, included unchanged from
[ACDevkit/Kerosene](https://github.com/ACDevkit/Kerosene) at commit `cfaa421` (0.10.1-alpha). The addon API is by
[NaVAWU](https://github.com/NaVAWU) (Kerosene pull request #30). MIT licence: `third_party/LICENSE-kerosene`.

The teleport landing in `gg_extras.cpp` (hold heights, settle, water check, sink watch) follows Kerosene's
`src/teleport.cpp` under the same licence.

## ViceHook (MIT)

`third_party/ViceHook-imports.def` lists the names of seven functions ViceHook.dll exports, so an import library can be
made without ViceHook's SDK. `gg_natives.h` calls them the way ViceHook's `nativecaller.h` does. No ViceHook code is
included. ViceHook: Copyright (c) 2026 Ethan Aldrich, MIT, shipped with Kerosene's SDK (`sdk/vicehook`).

## NativeDB (CC BY 4.0)

The native ids, argument shapes and confidence notes in `gg_natives.h` come from the NativeDB of
[ScriptHook VI](https://github.com/modpapi/scripthook-vi), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), as carried in ViceHook's `natives.h` for game build 1.0.2.1.
Changed: 23 entries picked and written as C++ wrappers. The licence covers only the rights its contributors hold in the
database; it grants nothing over the game or its publisher's material or trademarks.

## The game

GG Extras contains no game code, data or assets, and is not affiliated with the game's developer or publisher.
