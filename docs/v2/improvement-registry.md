# Improvement registry

One row per real change of this round. Nothing here is counted for
formatting, renames or documentation alone. "Result" says what was checked
and where; "not on hardware" means no run on a real Radeon yet.

| ID | Subsystem | Kind | Problem | Root cause | Fix | Test | Result | Status |
|---|---|---|---|---|---|---|---|---|
| R001 | Input | Bug fix | WASD stopped driving every vehicle; only the mouse buttons moved it | One press of F5 left on-foot keys on for the rest of the session | On-foot keys end when the player is on foot again | `f5_on_foot_keys_end_on_foot_and_outlast_a_pause` | Unit test passes; not played | Merged |
| R002 | Input | Bug fix | A Custom key layout was lost when a preset or Reset was tried | Presets replaced every binding with no copy kept | Custom layout kept in `controls.custom.ini`, brought back by Custom | `a_custom_layout_survives_presets_and_a_reset` | Unit test passes | Merged |
| R003 | Input | Compatibility | The map had no key of its own | No F10 row for `map` | Map row in F10 | `a_custom_export_names_every_binding_once` | Unit test passes | Merged |
| R004 | Mods | Reliability | A crash with mods on gave no way to find the mod | No tooling | Mod hunt: halves the suspects, state file written before any rename | hunt tests; end to end with a stand-in game | Found the mod in 4 rounds; restore after kill -9 worked | Merged |
| R005 | Launcher | Reliability | No clean start to rule out mods and settings | No tooling | Safe mode start: mods off, plain graphics, 60 cap, nothing saved | config + run tests | launcher.ini unchanged after a safe run | Merged |
| R006 | Diagnostics | Diagnostic | A performance report took many manual steps | No tooling | Test my PC: one run, one report, personal details stripped | 36 unit tests | Report built from stand-in logs; not on hardware | Merged |
| R007 | Launcher | Reliability | A damaged or missing file meant a full reinstall | No file check | Repair install: checks against the build's manifest, puts back only broken files with rollback | 15 repair tests; end to end on a release copy | 2 broken files put back, 313 match | Merged |
| R008 | Shaders | Reliability | After a driver update the first run compiled in play | Prep only ran when asked | Prep runs by itself while the player is away, once per change, never during play | 9 decision tests; end to end with a stand-in larp | Stops within 1 s when Play is pressed | Merged |
| R009 | FSR | Diagnostic | Which FSR versions the driver offers was known only in game | Asked only by the runtime | Helper process asks AMD's runtime before Play; crash and hang contained; answer cached by files, card, driver | 15 tests; run under Wine with fake loaders | Hang killed at 15 s, crash reported; not on a real Radeon | Merged |
| R010 | Input | Bug fix | Vehicles drove only with the mouse buttons | Old code wrote `keyboard_driving = 0` on its own and it stuck | Turned back on once; Reset restores it; F10 row says what W / S do | larp-hle gameinput tests under Wine | 229 passed in the filter; not on his PC | Merged |
| R011 | Input | Bug fix | A diagonal mouse move was split over two frames | Axes were taken one per frame | Both axes taken together | mouse tests | Unit tests pass | Merged |
| R012 | Mods | Bug fix | Mission Skipper did not build cleanly | Build errors in the addon source | Source fixed; host harness added | MinGW build + Wine host | 33 checks, 0 failed; MSVC build waits for CI | Merged |
| R013 | Diagnostics | Diagnostic | A freeze left no record of its cause | No per-frame event record | Hitch recorder writes `logs\freezes.txt` with what ran around each long frame | 4 core tests + recorder tests | About 0.6 microseconds a frame in a debug build | Merged |
| R014 | Launcher | Diagnostic | Freeze causes had to be read from raw logs | No reader | Freezes card groups causes from the last two runs | launcher tests | Unit tests pass | Merged |
| R015 | Frame generation | Bug fix | "6x" on a Radeon ran 2x with no word about it | The FSR generator makes 2x only; the row did not say so | Row and Play line state the real multiplier and generator | fgtruth tests | Unit tests pass | Merged |
| R016 | Frame generation | Usability | Fps on screen was a guess | Cap and multiplier shown apart | Play line shows cap x multiplier; measured fps from the last run | launcher tests | Unit tests pass | Merged |
| R017 | Settings | Usability | Rows set by the launcher were locked in F10 | Launcher passed them as fixed environment values | Rows passed as starting values; F10 changes flow back to the launcher | f10rows tests | Unit tests pass; not in game | Merged |
| R018 | Settings | Bug fix | F10 cap list missed values the launcher offers | Two separate lists | One list | tests | Unit tests pass | Merged |
| R019 | Mods | Usability | A mod row showed no source, date or warning | Not collected | Row shows GitHub link, last update, size and a warning where one applies | modfacts / modwarn tests | Unit tests pass; live GitHub fetch not run here | Merged |
| R020 | Mods | Reliability | A new mod that crashed the game stayed installed | No checkpoint | Install on trial: checkpoint first; a crash on the next run takes the mod out and restores | trial tests | Unit tests pass; not with a real mod | Merged |
| R021 | Launcher | Usability | The window opened with no greeting | None | Short welcome with the mark; "welcome back" after the first time; off with reduce motion | welcome tests; idle repaint count | 0 frames repainted at rest | Merged |
| R022 | Launcher | Usability | The mark blurred at 16 px | One drawing for all sizes | Mark redrawn per size | icon tests | Before/after sheets made | Merged |
| R023 | Settings | Usability | No option said whether it mattered | No guidance | Each option carries a sign (Highly recommended, Recommended, Depends, Optional, Not important) for this PC, with why, cost and a drawn example | guide tests | Unit tests pass | Merged |
