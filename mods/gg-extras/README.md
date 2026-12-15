# GG Extras

A [Kerosene](https://github.com/ACDevkit/Kerosene) addon made for LarpCity V2. Kerosene is the mod menu (god mode,
spawner, 1,400+ teleport locations, weather, wardrobe...); GG Extras adds its own pages under **Addons > GG Extras**,
and (from 1.1.0) fills LarpCity's own **GG Mod** menu (**F9**, or **RB + D-pad Down** on a controller). 1.2.0 adds
[Photo mode](#photo-mode) and a [Benchmark](#benchmark) run; 1.3.0 a mouse [aim assist](#aim-assist-and-realism), recoil
and a Realism page; 1.4.0 [live tuning sliders for the aim assist and an aim test range](#tuning-the-aim-assist-and-the-aim-test-range).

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
| Weapons | Infinite ammo, Weapon set + Give weapon set, Aim assist: slow near targets, Aim assist: soft pull, Aim slowdown strength, Aim pull strength, Aim assist cone, Aim assist range, Aim assist now, Go to aim test range, Leave test range, Set test range here. See [Aim assist and Realism](#aim-assist-and-realism) and [Tuning](#tuning-the-aim-assist-and-the-aim-test-range) |
| Teleport | Resume where you left off (Yes, resume / No, start here; see below), Teleport to waypoint, Auto teleport to waypoint (the same switch as in F3), Blink forward, Sky drop, Drop to ground, Back to where I died, Teleport to last vehicle, Save this spot, Go to saved spot, Go back |
| World | Hour +1 / -1, Morning, Noon, Evening, Midnight, Freeze clock, Follow PC clock, Weather + Apply / Keep / Normal, Traffic, Pedestrians, No random police, Clear the area |
| Fun | Super jump, Launch, Gravity, Slow motion, Pedestrians flee |
| Missions | Skip mission, Unlock all missions, Force save: **N/A** rows that say what to use instead |
| Photo | Photo mode on / off, World, Free camera, Camera speed, Field of view, Roll, Filter, Time of day, Weather, Take photo, Hide game HUD (**N/A**), Depth of field (**N/A**). See [Photo mode](#photo-mode) |
| Benchmark | Set start here, Driving, Run benchmark (60 s), Last run. See [Benchmark](#benchmark) |
| Realism (under Addons) | Recoil + Recoil amount, Weapon sway, Health regeneration, Harder falls, Damage affects driving. See [Aim assist and Realism](#aim-assist-and-realism) |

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
foot, where you last died, your saved spot). A tap on the phone comes back as `phone-map\command.txt`; GG Extras takes
it (renames it to `command.taken`, then reads and deletes that, so a tap that comes meanwhile waits for the next look),
checks the spot is on the map, and drops a waypoint-style pin there (EXP), on the game's map and radar.
**Clear pin** on the phone takes it away, and so does switching the phone map off.

**Quick Resume Lite** (EXP). With "Offer to resume where I left off" on, GG Extras keeps `quick-resume\resume.txt` about
every ten seconds: your spot and heading, your vehicle's model, the time and the weather, and only while you have no
wanted level. At the next start it reads last session's spot before writing anything, waits until you have been in
free roam for five seconds (screen faded in, no loading screen, no character switch, no wanted level), and asks:
**F9 > Teleport**, *Yes, resume* or *No, start here* (or F3 > Addons > GG Extras > Teleport+). It never moves you on its
own; the offer ends after five minutes, or at once if you start within 50 m of the spot. *Yes* lands you there the way
every GG Extras teleport lands, sets the time and the weather (within the weather cycle, so it carries on changing;
only a weather of the **World** page's list, any other is left as it is) and, on foot, asks ViceHook for a vehicle of
the same model beside you. No save file is read or written.

**Missions & Save**

| Row | Status |
|---|---|
| Skip Mission | **N/A** here: the game (1.0.2.1) has no mission-skip native. The [Mission Skipper](../mission-skipper/README.md) addon passes a mission through ViceHook instead. Kerosene's *Force Mission Fail* runs the game's own fail screen. For the travel parts of a mission, put a waypoint on the objective with Auto Teleport on |
| Unlock All Missions | **N/A**: mission progress lives in the game's story scripts and no native unlocks it. Changing it blind could break a save |
| Force Save | **N/A**: no confirmed save trigger. The LarpCity launcher backs up your saves before every start instead (Tools > Save backups) |

## Photo mode

**F9 > Photo**, or **F3 > Addons > GG Extras > Photo Mode**. Needs LarpCity V2 with GG Engine version 3 for photos,
filters and hidden panels; the camera, time and weather work with any LarpCity that loads Kerosene.

Switching it on freezes the world, hides LarpCity's own panels (performance panel, notices, the pipelines' progress),
holds the clock, and keeps your keys from the game. **Esc** or the pad's **View** (Back) leaves, and everything goes back
as it was: the game's camera, the speed of the world, the time and whether the clock ran, the weather, and the panels.
Leaving also happens by itself if you die or a loading screen comes.

| Row | Options |
|---|---|
| World | **Frozen** (EXP: the game's time scale held at 0), **Slow** (x0.1, the lowest speed Kerosene's Game Speed offers), **Running** |
| Free camera (EXP) | A script camera made and checked the way Kerosene's freecam does it. If no camera type renders in your game build, the row greys out and photo mode keeps the game's camera. It stays within 60 m of you, because the world only streams in around you |
| Camera speed | 0.1 to 10: 10 m/s times this |
| Field of view | 10 to 120 degrees (starts at the game camera's) |
| Roll | -45 to 45 degrees |
| Filter | Off, Warm, Cool, Noir (B&W), Vivid, Film. LarpCity draws it over the picture, and photos have it |
| Time of day (EXP) | Every half hour. The clock stays paused while photo mode is on |
| Weather (EXP) | As it was, Sunny, Clear, High pressure, Mixed, Fog, Heavy fog, Heavy rain, Thunderstorm, Lightning, Tropical storm, Hurricane. Forced the way Kerosene forces it; As it was hands it back |
| Take photo | The next frame, as you see it but without LarpCity's panels, saved to `Pictures\LarpCity V2\photo-YYYYMMDD-HHMMSS.png`. "Photo saved" shows when it is written. With frame generation on, the photo is the game's own frame, never a generated one |
| Hide game HUD | **N/A**: no native that hides the game's HUD or radar is known for this game build (Kerosene has none either) |
| Depth of field | **N/A**: the camera's depth-of-field natives are only guide names, and Kerosene doesn't call them. A wrong one can crash the game, so it is left out |

Keys while photo mode is on (menus closed):

| Key | Pad | Does |
|---|---|---|
| W A S D | Left stick | Fly |
| Space or E / Ctrl or Q | Right trigger / left trigger | Up / down |
| Mouse, arrow keys | Right stick | Look |
| Shift / Alt | Left stick click | x4 faster / x0.25 slower |
| Z / X | D-pad up / down | Zoom in / out |
| R / T | D-pad left / right | Roll |
| P | A | Take photo |
| Esc | View (Back) | Leave photo mode |

Kerosene's own menu and its notices are drawn in a window of their own, so they are never in photos either.

## Benchmark

**F9 > Benchmark**, or **F3 > Addons > GG Extras > Benchmark**. Needs LarpCity V2 with GG Engine version 3: LarpCity
measures the frames and writes `Larp\logs\benchmark-YYYYMMDD-HHMMSS.txt`, which the launcher's share card reads.

1. Drive to a spot you like and press **Set start here** (optional). It is kept in
   `Larp\mods\Kerosene\addons\io.github.larpcity.gg-extras\gg-extras.ini`. Without one, the run starts where you are.
2. Get in a vehicle. If you're on foot, GG Extras puts you back in your last one when its driver seat is free; it never
   makes a vehicle.
3. Press **Run benchmark (60 s)**. GG Extras sets clear weather and 12:00, pauses the clock, takes you to the start and
   holds you there until the ground has loaded.
4. **Driving**: **Auto-drive** (EXP) gives the car the game's wander-drive task. If the car isn't moving within 6 s, it
   switches to you driving. **You drive** shows "Benchmark in 3, 2, 1, drive" in the top right corner first.
5. LarpCity measures 60 seconds of frames (a countdown shows in the corner, never in photos), writes the result, and GG
   Extras puts the weather, the time and your control back.

**Esc**, the pad's **View**, or pressing the run row again stops a run. A stopped run writes nothing. The scene is
written as "auto-drive, clear, 12:00" (only the parts that took) or "manual drive".

Without GG Extras, LarpCity V2's own row (**F9 > Benchmark > Run benchmark (60 s, you drive)**) measures 60 seconds of
your driving after a 3-2-1, where you are, in the weather and time you have.

## Aim assist and Realism

New in 1.3.0, all **off** until you switch them on, all **EXP** (none checked in game yet). With all of them off they
cost one check per frame.

The aim assist, recoil and sway are for **mouse and keyboard**. They turn the view only through LarpCity's own mouse
look (`look_assist`, GG Engine version 4), which holds any turn to 1.7 degrees per look and does nothing in menus, on
the map, with the weapon wheel open, on a controller, or with the mouse set to the right stick
(`LARP_MOUSE_CAMERA=stick`). In an older LarpCity those rows are greyed out and say why. Nothing acts in a cutscene
(the gameplay camera not rendering), on a faded or loading screen, while you are dead, in photo mode or a benchmark, or
with a GG or Kerosene menu open.

| Row | What it does |
|---|---|
| Aim assist: slow near targets | The look slows a little (to 55 % at most, at full strength, with the crosshair on the target) while the crosshair is near someone who is **fighting you** and whom you can see. It never locks on. On foot always; in a vehicle only while you aim |
| Aim assist: soft pull | While you hold aim, the crosshair drifts towards the attacker nearest the crosshair inside the cone: at most 14 degrees a second at full strength, fading in over 0.3 s, stopping at the edge of the body. It never snaps and never passes the target. A target behind cover is left alone (a line probe from the camera, the one Kerosene checked in game) |
| Aim slowdown strength | 0.1 to 1 (0.5): how much the look slows on a target. 0.5 slows it to 78 %, 1 to 55 % (never slower) |
| Aim pull strength | 0.1 to 1 (0.5): how firmly the pull draws. 0.5 turns up to 7 degrees a second, 1 up to 14 (never faster) |
| Aim assist cone | 2 to 12 degrees (6) around the crosshair |
| Aim assist range | 10 to 80 m (80): nobody further away is assisted. Targets are looked for from 1.5 m, eight times a second |
| Recoil | Each shot kicks the view up and a little to one side, by weapon class (pistol, revolver, SMG, rifle, repeater, machine gun, shotgun, sniper, heavy), over a few frames; the view comes part of the way back when you stop shooting. Up to 50 % stronger while you move, 25 % weaker crouched, 15 % weaker aiming |
| Recoil amount | 0.25 to 2 (1) |
| Weapon sway | While you aim on foot the view sways within half a degree, more while you move, less crouched; it comes back to where you aim when you let go |
| Health regeneration | Normal, Half, None (the game's own recharge multiplier, set back to normal when you choose Normal) |
| Harder falls | A drop of more than 3.5 m costs extra health on top of the game's own damage, and 14 m or more is deadly. Not in water, not from a vehicle, not with God mode, not after a teleport |
| Damage affects driving | An engine below 40 % health cuts out for one or two seconds now and then (more often the worse it is), and a body below 70 % pulls the steering to one side. Repairing the vehicle cures both; leaving it or switching this off hands it back straight and running |

Traffic and pedestrian density are on the World page already.

### Tuning the aim assist and the aim test range

New in 1.4.0, on **F9 > Weapons** under the two aim assist switches. Like them, all **EXP**.

**The sliders** take effect on the next frame: no restart, no menu to close first. LarpCity keeps them between runs, as
it keeps every F9 row. 1.3.0's single *Aim assist strength* is now two sliders, *Aim slowdown strength* and *Aim pull
strength*, each starting at 0.5 (1.3.0's default; a strength you had changed starts at 0.5 again). A value outside a
slider's range (an edited file) is held to the range, so no setting can slow the look below 55 % or pull faster than 14
degrees a second, well inside what LarpCity's `look_assist` itself allows.

**Aim assist now** says what the four sliders do (for example "Slow 0.50 (look to 78 % on target), pull 0.50 (up to 7
deg/s), cone 6 deg, range 80 m") and whether the assist is acting this moment. For five seconds after you move a
slider, the same line shows in the top right corner, where the benchmark counts down, with a dot: `(*) engaged` while
the assist slows or pulls your look, `( ) idle` while it has nobody to work on, `( ) off` with both switches off.

**The aim test range**: a place to try the sliders out.

| Row | What it does |
|---|---|
| Go to aim test range (EXP) | Takes you (and your vehicle) to an open, quiet spot: an airfield in the country, or your own spot (below). It lands the way every GG Extras teleport lands, and is refused while a teleport or a benchmark is under way or in photo mode |
| Leave test range | Back where you were before the range, facing the same way |
| Set test range here | Where you stand now becomes the range from then on. Kept in `gg-extras.ini` (`aim_range=`) |

On the range:

- **Anyone counts as a target**, not only people fighting you, so the assist has someone to work on. Peds you spawn
  there with Kerosene's spawner (F3) are targets too.
- **Three targets** are put at 10, 25 and 50 m in front of you, standing still, unhurt and ignoring what happens around
  them, if ViceHook can spawn peds (they wear your own character's model). Kerosene's changelog (0.3.0) reports
  ViceHook's spawning failing on this game build (Kerosene spawns through its own code, which an addon can't call). If it
  fails, you are told, and the range works without them: spawn a few with Kerosene instead.
- **The corner line stays** while you are there, with the distance to whatever is under the crosshair: "Aim: slow 0.50
  pull 0.50 cone 6 range 80 m | (*) engaged | crosshair 25 m". Line up the crosshair on a target to see how far away it
  is, and set **Aim assist range** around it.

The targets are deleted when you leave the range, when you go more than 250 m from it any other way (you are told), on
Kerosene's Turn Everything Off, and when GG Extras is switched off. The range never reads or writes a save; the only
thing written is the spot *Set test range here* keeps.

What was left out, and why:

- **Controller aim assist**: the game has its own, and no native reads or sets it.
- **Turning the view by native**: this game build has getters for the gameplay camera's direction and no setter, and
  the names of its control actions are not known, so the view is turned only through LarpCity's mouse look. Recoil and
  sway therefore do nothing on a controller.
- **Who counts as a target**: only peds the game says are in combat with you. The relationship values (dislike, hate)
  are not confirmed for this game, so nobody is targeted on a guess.
- **Crouching** is read with a native whose name is only inferred; if it is missing or always says no, recoil and sway
  simply aren't reduced.
- **Health numbers**: Harder falls takes its damage as a share of the ped's maximum health. If this game counts a ped
  as dead well above 0, a fall kills from a lower height than the table says.
- **Test range targets with another model**: the only ped model GG Extras can be sure the game has loaded is your own.
  Kerosene's ped list names models, and turning a name into the game's model key needs Kerosene's own code.

## Install

1. Install Kerosene into LarpCity: launcher **Tools > Mod Manager > Get Kerosene**, or by hand: `ViceHook.dll`,
   `Kerosene.asi` and the `Kerosene` folder from Kerosene's larp release into `Larp\mods\`. You don't need its
   `xinput1_4.dll`: LarpCity V2 loads ViceHook itself.
2. Copy `GG-Extras.asi` into the same `Larp\mods\` folder, next to `Kerosene.asi`. The LarpCity release zip has it in
   `extras\`.
3. Start the game (or press **Insert** in game). Press **F9** for GG Mod, or open Kerosene's menu: **Addons > GG Extras**.

To remove it, delete `GG-Extras.asi`. Its saved values are in `Larp\mods\Kerosene\addons\io.github.larpcity.gg-extras\`
(`gg-extras.ini`: the benchmark's start, the free camera's type and the aim test range's spot). The F9 rows' values are
LarpCity's, in its `menu_style.ini`.

Mods never trigger a shader recompile: the pipeline cache depends on the game, the GPU driver and LarpCity's translator,
not on what is in `mods\`.

## Build

- Windows: `build.bat` (Visual Studio 2022 with "Desktop development with C++"). Output: `build\GG-Extras.asi`.
- Linux / MSYS2 check build: `./build-mingw.sh` (MinGW-w64).
- Tests: `build.bat test` (MSVC), or `bash test/run.sh` (MinGW; the Windows parts run under Wine). They need no game:
  `test/feel_math_test.cpp` checks the aim assist, recoil and Realism arithmetic (`gg_feel_math.h`, which has no game
  calls; from 1.4.0 also that every slider value stays inside the assist's and `look_assist`'s limits, and that more
  on a slider never does less), and `test/host.cpp` loads `GG-Extras.asi` with a fake Kerosene, a fake ViceHook and a
  fake GG Engine table and drives those rows through a made-up world (no player, dead, cutscene, menu, no nearby-peds
  list, a target behind a wall, a larp without `look_assist`, the sliders moved mid-play, the test range refused while
  teleporting or benchmarking, its targets made and deleted, ViceHook unable to spawn...).

Both build from this folder inside the LarpCity source tree: they read LarpCity's `include/gg_engine.h` (the GG Mod
interface). GG Extras checks the table's version and `GG_HAS` before each entry, so it still loads in a LarpCity with
GG Engine version 2 (photo mode then has no photos, filters or hidden panels, and the benchmark is greyed out). The
version 3 entries it uses:

| Entry | Used for |
|---|---|
| `bench_begin(seconds, scene)` | Opens the 60-second window once the car is moving (or after the 3-2-1); `scene` is "auto-drive, clear, 12:00" or "manual drive" |
| `bench_left()` | Polled while the window runs: 0 means it has filled |
| `bench_end()` | Writes the result once `bench_left` reads 0; before that, a stop ends the window and nothing is written |
| `bench_say(text)` | The "Benchmark in 3, drive" line in the countdown's corner; from 1.4.0 also the aim assist's line while you tune it or are on the aim test range (never during a benchmark) |
| `overlay_hidden(on)` | LarpCity's panels hidden while photo mode is on |
| `photo()` | Take photo |
| `photo_filter(n)` | The Filter row |
| `set_disabled(control, reason)` | Greys out a row whose natives this game build lacks, with the reason |

And of version 4, `look_assist(scale, yaw, pitch)`: the aim assist, recoil and sway (greyed out without it).

All of them are described in `include/gg_engine.h` and `docs/gg-engine.md`. The ViceHook import library is made from `third_party/ViceHook-imports.def`; no SDK download is needed.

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
- Photo mode's **Frozen** holds the game's time scale at 0, below the x0.1 that Kerosene offers. If anything stops
  responding while frozen (the mouse look, say), use **Slow**. Kerosene's own **Game Speed** sets the same value: leave
  it at normal while photo mode is on, or the two take turns. Leaving photo mode sets normal speed.
- The game has no way to ask whether its clock is paused, so GG Extras watches the seconds move; a clock that the game
  had paused for a moment may come back running.
- Photo mode freezes you in place while the free camera flies. If Kerosene's *Freeze Player* was on, switch it on again
  after leaving.
- Auto-drive is EXP: the drive task's style is not known, so the car drives the game's default way, and a car that
  doesn't move hands the run to you.
- While a filter is on, LarpCity's frame generation steps aside (filters are for photo mode).
- Aim assist, recoil and sway need the mouse to turn the camera directly (LarpCity's default with mouse and keyboard on
  game build 1.0.2.1). The assist's target is looked for again every 0.12 s, so one that stops fighting or steps behind
  a wall is let go of within that time.
- Damage affects driving: the game may start a cut engine again as soon as you accelerate; the cut is put back every
  half second until its time is up.
- Aim test range: the default spot comes from community map data and is not checked in game; if it is a poor place
  (a roof, a road), stand somewhere better and press *Set test range here*. The corner line needs LarpCity V2 with GG
  Engine version 3; with an older one only *Aim assist now* in F9 says the values. Leaving takes you back on foot or in
  whatever you are in then, to the spot you started from.

Credits and licences: [NOTICE.md](NOTICE.md).
