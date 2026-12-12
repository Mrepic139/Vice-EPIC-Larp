# Mission Skipper

A [Kerosene](https://github.com/ACDevkit/Kerosene) addon: **F3 > Addons > Mission Skipper** marks a story mission as
completed and moves the story on. Kerosene's own *Skip to Next Checkpoint* stays N/A, because the game has no native for
it. This addon uses ViceHook's `flow pass` instead: a mission on offer gets the result "completed" through the game's own
result handler, the way the mission's end gives it.

**Not played yet**: the addon passes its tests against a fake ViceHook (below), and `flow pass` was tried in game by
ViceHook's author, but nobody has skipped a mission with this addon in the real game. Game build 1.0.2.1 only.

## Using it

1. The zip carries `extras\MissionSkipper.asi`. Add it on the launcher's Mods page (or copy it into `mods\`). It needs
   Kerosene with ViceHook 0.6 or newer.
2. In game, in free roam: **Find Missions**, then press a **Skip: ...** row twice. A mission with a story choice has one
   row per choice.
3. Let the game autosave before you quit.

A mission that is already running can't be skipped: quit it in the pause menu first, then skip it from the page. Missions
that start by themselves, with no marker, have their own page: set one there and it is skipped when the story reaches it.

## What keeps the save safe

- Every skip first copies `data\<title>\saves` to `data\<title>\mission-skip-backups\<time>\saves` and compares the copy
  byte for byte. No copy, no skip.
- It refuses while a mission runs, while the game loads or fades, during a character switch and while the player is dead.
  Free roam has to hold for three seconds.
- The saves folder is only read. The game writes the new state with its normal autosave.
- `Restore-Mission-Skip-Backup.cmd` (in the Larp folder) puts a copy back. It refuses while the game runs, checks the
  copy first, and moves the saves you had to `mission-skip-backups\<time>-before-restore`. It deletes nothing.

## What a skip doesn't give

Money and items picked up inside the mission. The "passed" marks for statistics are sent only for missions whose id is
known (98 of 182), and not for the automatic skips after chapter 2.

## Building and testing

`build.bat` builds `build\MissionSkipper.asi` with MSVC. `build.bat test` also runs the addon against a fake ViceHook and
Kerosene (`test\`), and the restore tool on made-up saves. CI runs `build.bat test`.
