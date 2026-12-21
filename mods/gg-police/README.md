# GG Police

A [Kerosene](https://github.com/ACDevkit/Kerosene) addon made for ViceLarp (LarpCity V2). It puts a **Police** page in
ViceLarp's GG Mod menu: **F9 > Addons > Police** (or **RB + D-pad Down** on a controller). You can go on duty, bring a
police vehicle, take the police loadout, detain people and take callouts.

**Not checked in game yet.** Everything here is new code. It is tested only against a fake game (see
[Tests](#tests)). Rows marked **EXP** in the menu work in theory and use natives Kerosene already uses the same way.

Nothing is on by default. **On duty** starts off every time, even if you left it on last time.

## What you get

| Row | What it does |
|---|---|
| Duty | A status line: Off duty, or how long you've been on duty, who you hold and how far the suspect is |
| On duty | Starts your shift. Turning it off undoes everything duty changed (see below). Never kept on from the last run |
| No wanted level on duty | While on duty, your stars stay at 0. Off duty, the wanted limit you had comes back |
| Police ignore you on duty | While on duty, other officers leave you alone. Off duty, they don't any more |
| Clear wanted level | Drops the stars you have now (once) |
| Patrol vehicle | Stanier, Buffalo, Granger SUV, Bison pickup, Buzzard (heli), Lurepredator (boat), Lowline |
| Spawn patrol vehicle | Brings the police version of that vehicle through Kerosene's own spawner (needs the bridge, below) |
| Get in patrol vehicle | Into the driver's seat, or the first free seat, if it is within 50 m and you are on foot |
| Repair patrol vehicle | Repairs and cleans the last patrol vehicle you spawned here |
| Patrol vehicle on map | A police marker on your patrol vehicle while you are on duty |
| Melee weapon | Baton or Flashlight, for the loadout |
| Police loadout | Carbine Rifle, Girardi AZ1200, Service Pistol, Shocker Stun Gun and your melee weapon, through Kerosene's own Loadouts (needs the bridge) |
| Put back my weapons | Gives back what you carried before your first police loadout (needs the bridge) |
| Detain | The person you aim at (25 m), or the nearest person within 8 m: hands up, and they stay put |
| Order away | The person you hold runs off |
| Release | Lets the person you hold go, and ends a callout |
| Request a callout | Marks a suspect 25 to 60 m away on your map. Get close and they run; detain them within 6 m |

Spawn patrol vehicle, Police loadout, Detain, Order away and Request a callout need you on duty. Get in, Repair, Put
back my weapons and Clear wanted level work off duty too. A person you hold is let go after two
minutes, or when you are more than 30 m away. A callout ends after three minutes, when the suspect is more than 250 m
away or gone, or when you go down.

In Kerosene (F3) there is a **GG Police** page under Addons, with the same **Duty** line and an **End Duty** button.

### The bridge (spawn and loadout)

Spawning the patrol vehicle and the police loadout go through Kerosene's own tested code: its vehicle spawner (with the
police preset from Kerosene's vehicle list) and its Loadouts. GG Police reaches them through a small bridge that only
the Kerosene that comes with ViceLarp has (`mods/kerosene-larpcity`, patch `0003-larp-bridge.patch`, version
`LarpCity.3`). With stock Kerosene, those three rows are greyed out with the reason ("Needs the Kerosene that comes with
ViceLarp") and GG Police never calls them. Everything else works the same with either Kerosene.

## Turning it off

Every change has a way back:

- **On duty** off: the wanted limit you had comes back, police notice you again, both map markers go, the person you
  hold is let go and the callout ends.
- **F3 > Addons > GG Police > End Duty** does the same at once.
- Kerosene's **Turn Everything Off** does the same and also switches **On duty** off in F9.
- Unloading GG Police (or switching it off in Kerosene's Addon Settings) does the same.
- **Put back my weapons** undoes the police loadout.
- A patrol vehicle stays in the world like any vehicle Kerosene spawns. Kerosene's own vehicle tools remove it.

## Safety

- Nothing runs with no player, a dead player, a fade, a loading screen or a character switch. A press made then is
  dropped (you are told), not done later.
- The game is only touched on Kerosene's own tick. F9's callbacks only store a flag. Nothing waits; nothing is allocated
  each frame.
- People are read from the game's own list of people near you, checked before it is read, at most 64 at a time.
  GG Police never uses the "closest ped / closest vehicle" natives, which can crash while the world loads.
- Detain leaves alone players, the dead, people in vehicles and anyone a story mission or scene owns.
- Off duty, with no one held and no row pressed, GG Police calls no native at all.
- If GG Police is switched off in Kerosene, pressing its rows only says so.

## What is not possible, and why

| Not here | Why |
|---|---|
| Arrest, handcuffs, jail | No native that cuffs or books someone is known to be safe in this game build. Detain holds people with their hands up instead |
| Police radio, dispatch, backup | Calling in other officers would mean making armed people with their own AI. Not done, to stay safe |
| Police motorbike | Kerosene's vehicle list has no police motorbike |
| Siren and lights | No native for them is confirmed in this game build. GG Police leaves them alone |
| Chases by other officers | The game's police AI can't be told to help you. Callout suspects just run |
| Uniform | Not offered. Use Kerosene's own Wardrobe (F3) |

## Install

The ViceLarp zip ships `GG-Police.asi` in `extras\`. Put it next to Kerosene in the game's `Larp\mods\` folder (the
launcher's Mods page does this for you). It needs Kerosene; without Kerosene it does nothing.

## Build

- Windows (MSVC, x64 Native Tools prompt): `build.bat` makes `build\GG-Police.asi`. `build.bat test` also builds and
  runs the tests.
- Linux (mingw-w64): `./build-mingw.sh` makes `build-mingw/GG-Police.asi`.

It uses GG Extras' headers (`../gg-extras`) and the GG Engine header (`../../include/gg_engine.h`).

## Tests

`test/host.cpp` loads the real `GG-Police.asi` with a fake ViceHook (`../gg-extras/test/fakehook.cpp`), a fake world,
a fake GG Mod and a fake Kerosene. It runs twice: with stock Kerosene (no bridge) and with the bridge
(`../gg-extras/test/fakekerosene.cpp`). It checks, among others:

- no player, a dead player, a fade, a loading screen or a switch: no native is called and presses are dropped;
- a press while GG Police is switched off in Kerosene does nothing;
- Detain refuses players, the dead, mission and scene people, and people in vehicles;
- an unreadable nearby list does not crash;
- with no bridge, the bridge rows are greyed and never called;
- duty off undoes every native it set; unloading removes both markers;
- a kept **On duty** of 1 starts as 0;
- the closest-ped and closest-vehicle natives are never called.

On Linux: `bash test/run.sh <out dir>` with mingw-w64 and wine (set `WINE=` to your wine command if needed).
CI runs `build.bat test` on Windows.

## Licence

GPL-3.0-or-later, like the rest of ViceLarp. Third-party material: [NOTICE.md](NOTICE.md).
