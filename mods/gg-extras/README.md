# GG Extras

A [Kerosene](https://github.com/ACDevkit/Kerosene) addon made for LarpCity V2. Kerosene is the mod menu (god mode,
spawner, 1,400+ teleport locations, weather, wardrobe...); GG Extras adds its own pages under **Addons > GG Extras**.

Everything here is new code, and none of it has been checked in game yet. Rows marked **EXP** work in theory and use
natives Kerosene already uses. Rows marked **N/A** explain why the game doesn't allow it yet. No button pretends.

## What it adds

**Teleport+**

| Row | What it does |
|---|---|
| Auto Teleport to Waypoint (EXP) | Each new waypoint you put on the map takes you there once you close the map (the game clock has to run 0.6 s first, so the ground can load). A waypoint that was already there when you switch it on is left alone. Saved between sessions |
| Blink Forward (EXP) | Jumps ahead by **Blink Distance** (5 to 200 m) and lands on the ground, facing the same way. Works in a vehicle |
| Blink Key | Optional key for Blink Forward while the menu is closed: Off (default), F1, F2, Page Up, Page Down, Num 0, Num 5. All of them are free in LarpCity V2 and in Kerosene with the keys the launcher sets |
| Sky Drop (EXP) | Straight up by **Sky Drop Height** (50 to 1,500 m) |
| Drop to Ground (EXP) | Down onto the ground or the water under you |
| Back to Where I Died (EXP) | Your last spot before you died this session |
| Teleport to Last Vehicle (EXP) | Into the driver seat of the vehicle you last drove; a free passenger seat if the driver seat is taken, beside it if it is full |
| Go Back | Undoes GG Extras' last move (keeps 10). Kerosene's own teleports keep using Kerosene's Undo Last Teleport |

Every move that crosses ground lands the way Kerosene's teleports do: you are held over the spot while the collision
loads, put on the ground or the water, and watched for 2.5 s. If you sink through, you are put back on top. If the ground
never loads (off the map), you go back where you were.

**Missions & Save**

| Row | Status |
|---|---|
| Skip Mission | **N/A**: the game (1.0.2.1) has no mission-skip native. Kerosene's *Force Mission Fail* runs the game's own fail screen. For the travel parts of a mission, put a waypoint on the objective with Auto Teleport on |
| Unlock All Missions | **N/A**: mission progress lives in the game's story scripts and no native unlocks it. Changing it blind could break a save |
| Force Save | **N/A**: no confirmed save trigger. The LarpCity launcher backs up your saves before every start instead (Tools > Save backups) |

## Install

1. Install Kerosene into LarpCity: launcher **Tools > Mod Manager > Get Kerosene**, or by hand: `ViceHook.dll`,
   `Kerosene.asi` and the `Kerosene` folder from Kerosene's larp release into `Larp\mods\`. You don't need its
   `xinput1_4.dll`: LarpCity V2 loads ViceHook itself.
2. Copy `GG-Extras.asi` into the same `Larp\mods\` folder, next to `Kerosene.asi`. The LarpCity release zip has it in
   `extras\`.
3. Start the game (or press **Insert** in game). Open Kerosene's menu: **Addons > GG Extras**.

To remove it, delete `GG-Extras.asi`. Its saved values are in `Larp\mods\Kerosene\addons\io.github.larpcity.gg-extras\`.

Mods never trigger a shader recompile: the pipeline cache depends on the game, the GPU driver and LarpCity's translator,
not on what is in `mods\`.

## Build

- Windows: `build.bat` (Visual Studio 2022 with "Desktop development with C++"). Output: `build\GG-Extras.asi`.
- Linux / MSYS2 check build: `./build-mingw.sh` (MinGW-w64).

The ViceHook import library is made from `third_party/ViceHook-imports.def`; no SDK download is needed.

## Known limits

- A teleport releases the freeze it put on you. If Kerosene's *Freeze Player* was on, switch it on again.
- Back to Where I Died remembers the spot only for this session.
- Auto Teleport waits for the game clock to move. If the clock runs while the map is open, the move can happen with the
  map still open; if the ground can't load there, you're put back where you were.

Credits and licences: [NOTICE.md](NOTICE.md).
