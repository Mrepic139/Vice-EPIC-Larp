# GG Extras

A [Kerosene](https://github.com/ACDevkit/Kerosene) addon made for LarpCity V2. Kerosene is the mod menu (god mode,
spawner, 1,400+ teleport locations, weather, wardrobe...); GG Extras adds its own pages under **Addons > GG Extras**,
and (from 1.1.0) fills LarpCity's own **GG Mod** menu (**F9**, or **RB + D-pad Down** on a controller).

Everything here is new code, and none of it has been checked in game yet. Rows marked **EXP** work in theory and use
natives Kerosene already uses. Rows marked **N/A** explain why the game doesn't allow it yet. No button pretends.

## What it adds

### In GG Mod (F9)

GG Mod is LarpCity's game mod menu, separate from GG Engine (F11, the performance and settings menu). With GG Extras in
`Larp\mods\`, its pages fill up:

| Page | Rows |
|---|---|
| Player | God mode, Heal and restore vitals, Never wanted, Clear wanted level, Wanted level + Set wanted level, Police ignore you, Everyone ignores you, No ragdoll, Invisible, Unlimited stamina, Fast run + Run speed |
| Vehicle | Repair and clean, Indestructible, Auto repair, Engine power, Speed boost, Stop, Flip upright, Fix tyres, Engine on, Seatbelt, Into the nearest vehicle |
| Weapons | Infinite ammo, Weapon set + Give weapon set |
| Teleport | Resume where you left off (Yes, resume / No, start here; see below), Teleport to waypoint, Auto teleport to waypoint (the same switch as in F3), Blink forward, Sky drop, Drop to ground, Back to where I died, Teleport to last vehicle, Save this spot, Go to saved spot, Go back |
| World | Hour +1 / -1, Morning, Noon, Evening, Midnight, Freeze clock, Follow PC clock, Weather + Apply / Keep / Normal, Traffic, Pedestrians, No random police, Clear the area |
| Fun | Super jump, Launch, Gravity, Slow motion, Pedestrians flee |
| Missions | Skip mission, Unlock all missions, Force save: **N/A** rows that say what to use instead |

All of it is **EXP** (not checked in game yet). The features, natives and timings follow ViceHook's sample menu: a
switch you leave on is applied again every frame or every half second, because the game's scripts set some of these
back. Turning a switch off undoes it (vulnerable again, old wanted limit back, normal speed...). F9 keeps your switches
and choices between runs, so a switch left on is on again next time. Kerosene's **Turn Everything Off** switches the F9
ones off too.

GG Mod's rows run through Kerosene: if GG Extras is switched off in Kerosene's Addon Settings, pressing a row only says
so. Blink distance and sky drop height are set in F3 (Addons > GG Extras > Teleport+).

### In Kerosene (F3)

**Teleport+**

| Row | What it does |
|---|---|
| Auto Teleport to Waypoint (EXP) | Each new waypoint you put on the map takes you there once you close the map (the game clock has to run 0.6 s first, so the ground can load). A waypoint that was already there when you switch it on is left alone. Saved between sessions |
| Blink Forward (EXP) | Jumps ahead by **Blink Distance** (5 to 200 m) and lands on the ground, facing the same way. Works in a vehicle |
| Blink Key | Optional key for Blink Forward while the menu is closed: Off (default), F1, Num 8, Page Up, Page Down, Num 0, Num 5. All of them are free in LarpCity V2 and in Kerosene with the keys the launcher sets. (1.0.0 offered F2, which is now LarpCity's performance panel: a saved F2 becomes Num 8) |
| Sky Drop (EXP) | Straight up by **Sky Drop Height** (50 to 1,500 m) |
| Drop to Ground (EXP) | Down onto the ground or the water under you |
| Back to Where I Died (EXP) | Your last spot before you died this session |
| Teleport to Last Vehicle (EXP) | Into the driver seat of the vehicle you last drove; a free passenger seat if the driver seat is taken, beside it if it is full |
| Go Back | Undoes GG Extras' last move (keeps 10). Kerosene's own teleports keep using Kerosene's Undo Last Teleport |
| Resume Where I Left Off (EXP) | Quick Resume's Yes (see below); **Where You Left Off** says what it would do |

Every move that crosses ground lands the way Kerosene's teleports do: you are held over the spot while the collision
loads, put on the ground or the water, and watched for 2.5 s. If you sink through, you are put back on top. If the ground
never loads (off the map), you go back where you were.

### With the LarpCity launcher (1.2.0)

Two switches on the launcher's Play page (**Phone map and resume**), both **off** by default. With both off, GG Extras
starts no thread and writes no file for them. They talk through small files in `%LOCALAPPDATA%\larp\`: each is written
whole (a `.tmp` beside it, then renamed over it), read with a size limit and checked line by line; a file that isn't
right is dropped, never half used.

**Your phone becomes the map.** While the launcher's server runs, it keeps `phone-map\on` fresh (one older than 30 s
counts as off). Then GG Extras writes `phone-map\state.txt` about five times a second: where you are (or your vehicle),
your heading and speed, the game clock, the map waypoint, its own pin, and three markers (your last vehicle when on
foot, where you last died, your saved spot). A tap on the phone comes back as `phone-map\command.txt`; GG Extras reads
and deletes it, checks the spot is on the map, and drops a waypoint-style pin there (EXP), on the game's map and radar.
**Clear pin** on the phone takes it away, and so does switching the phone map off.

**Quick Resume Lite** (EXP). With "Offer to resume where I left off" on, GG Extras keeps `quick-resume\resume.txt` about
every ten seconds: your spot and heading, your vehicle's model, the time and the weather, and only while you have no
wanted level. At the next start it reads last session's spot before writing anything, waits until you have been in
free roam for five seconds (screen faded in, no loading screen, no character switch, no wanted level), and asks:
**F9 > Teleport**, *Yes, resume* or *No, start here* (or F3 > Addons > GG Extras > Teleport+). It never moves you on its
own; the offer ends after five minutes, or at once if you start within 50 m of the spot. *Yes* lands you there the way
every GG Extras teleport lands, sets the time and the weather (within the weather cycle, so it carries on changing) and,
on foot, asks ViceHook for a vehicle of the same model beside you. No save file is read or written.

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
3. Start the game (or press **Insert** in game). Press **F9** for GG Mod, or open Kerosene's menu: **Addons > GG Extras**.

To remove it, delete `GG-Extras.asi`. Its saved values are in `Larp\mods\Kerosene\addons\io.github.larpcity.gg-extras\`.

Mods never trigger a shader recompile: the pipeline cache depends on the game, the GPU driver and LarpCity's translator,
not on what is in `mods\`.

## Build

- Windows: `build.bat` (Visual Studio 2022 with "Desktop development with C++"). Output: `build\GG-Extras.asi`.
- Linux / MSYS2 check build: `./build-mingw.sh` (MinGW-w64).

Both build from this folder inside the LarpCity source tree: they read LarpCity's `include/gg_engine.h` (the GG Mod
interface). The ViceHook import library is made from `third_party/ViceHook-imports.def`; no SDK download is needed.

## Known limits

- A teleport releases the freeze it put on you. If Kerosene's *Freeze Player* was on, switch it on again.
- Back to Where I Died remembers the spot only for this session.
- GG Mod's Indestructible covers the vehicle you're in; when you leave it, it can be damaged again.
- Save this spot keeps one spot until the game closes.
- Phone map: the pin is a map and radar marker in the waypoint style, not the game's own waypoint (no native sets
  that), so there is no route line to it.
- Quick Resume: the game gives a plugin no way to tell a mission from free roam, so it can offer during one: answer
  *No, start here*. Paint is not kept (no colour getter a plugin can use). The vehicle comes from ViceHook's
  `spawnVehicle`, which Kerosene's changelog (0.3.0) reports failing on this game build ("no vehicle task type"; Kerosene
  spawns through its own code instead). If it fails, you resume on foot and are told so.
- Auto Teleport waits for the game clock to move. If the clock runs while the map is open, the move can happen with the
  map still open; if the ground can't load there, you're put back where you were.

Credits and licences: [NOTICE.md](NOTICE.md).
