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
