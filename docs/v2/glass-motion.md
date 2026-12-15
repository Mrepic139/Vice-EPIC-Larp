# Glass: every animation

The launcher's Glass look (`launcher.ini`, `look=glass`; code in
`apps/launcher/src/ui/glass/`). Each line is one distinct animation that
Glass itself draws: what moves, what starts it, and how long it takes.
Animations Glass reuses unchanged from Classic (page rows staggering in,
figures counting up, gauges sweeping, tab dots, toasts, the welcome) are
listed apart at the end and not counted.

Timing tokens (`glass/tokens.rs`): HOVER 150 ms, PRESS 120 ms, STATE
280 ms, SHEET 420 ms, all on `motion::spring` unless said. With Reduce
motion every duration is 0 and nothing moves or scales (tilt, nudges,
press scale and the page turn are off); state changes still show at once
by colour and shadow. At rest nothing animates: 0 frames are drawn.

| # | Animation | Trigger | Duration |
|---|-----------|---------|----------|
| 1 | Sidebar: selected pill slides to the picked page | page change | STATE |
| 2 | Sidebar row: tint comes up | hover | HOVER |
| 3 | Sidebar row: icon nudges 2 px right | hover | HOVER |
| 4 | Sidebar row: label follows the icon by 1 px | hover | HOVER |
| 5 | Sidebar row: sinks to 0.97 | press | PRESS |
| 6 | Sidebar row: label and icon brighten | hover | HOVER |
| 7 | Page comes in from above or below (the side of the sidebar it was picked on) | page change | 240 ms (`motion::PAGE`) |
| 8 | Top bar: glass fill fades in under the bar | scroll 12 to 46 px | scroll-linked |
| 9 | Top bar: hairline fades in | scroll | scroll-linked |
| 10 | Top bar: the page title grows from 24 to 17 pt and rises into the bar | scroll | scroll-linked |
| 11 | "Saved": dot grows and turns Signal, word brightens, then settles | a save | 1.6 s |
| 12 | Foot bar status chip: a ring goes out from its dot once | state change | 600 ms |
| 13 | Foot bar: the new state's chip fades in | state change | STATE |
| 14 | Foot bar status chip: its dot blinks with its halo | game starting | 0.9 s loop (ambient) |
| 15 | Play button: lifts one level (shadow grows) | hover | HOVER |
| 16 | Play button: Sodium warms | hover | HOVER |
| 17 | Play button: sinks to 0.97 below rest | press | PRESS |
| 18 | Play button: glass to Sodium and back | ready / not ready | STATE |
| 19 | Play button: new word slides up, old one leaves | state change | STATE |
| 20 | Play button: warm glow under it grows | hover | HOVER |
| 21 | Running button: "Running" slides up to "Stop", dot slides to it, Alert tint | hover while running | HOVER |
| 22 | Running button: Signal dot beats with the clock | game running | 1 s (no frames of its own) |
| 23 | Starting button: a light crosses the face | game starting | 1.2 s loop (ambient) |
| 24 | Button: lifts one level | hover | HOVER |
| 25 | Button: rim brightens | hover | HOVER |
| 26 | Button: fill brightens (Sodium warms on a primary) | hover | HOVER |
| 27 | Button: sinks below rest to 0.97 | press | PRESS |
| 28 | Button: "Copied" turns over with a tick | click on a copy button | 160 ms in, 1.4 s held, 160 ms out |
| 29 | Button that opens something: arrow nudges up-right | hover | HOVER |
| 30 | Delete button: lifts and its Alert tint deepens | hover | HOVER |
| 31 | Delete button: sinks to 0.97 | press | PRESS |
| 32 | Switch: thumb slides | toggle | STATE |
| 33 | Switch: track fades to Signal | toggle | STATE |
| 34 | Switch: thumb grows 2 px | hover | HOVER |
| 35 | Switch: thumb stretches toward its travel | press | PRESS |
| 36 | Switch: thumb's shadow lifts | hover | HOVER |
| 37 | Switch: off track lightens | hover | HOVER |
| 38 | Segmented: thumb slides to the pick (both edges on the spring) | pick | STATE |
| 39 | Segmented: tint on the segment under the pointer | hover | HOVER |
| 40 | Segmented: segment sinks to 0.97 | press | PRESS |
| 41 | Segmented: label brightens | hover | HOVER |
| 42 | Drop-down: chevron turns 180 degrees | open / close | STATE |
| 43 | Drop-down: chevron turns Tide | open | STATE |
| 44 | Drop-down: menu scales in from the field (0.92 to 1) | open | STATE |
| 45 | Drop-down field: rim brightens | hover | HOVER |
| 46 | Drop-down field: inner light comes up | hover | HOVER |
| 47 | Disclosure: chevron turns down | open / close | STATE |
| 48 | Disclosure: chevron nudges 2 px | hover | HOVER |
| 49 | Disclosure: wash comes up | hover | HOVER |
| 50 | Disclosure: words brighten | hover | HOVER |
| 51 | Grouped-list row: highlight comes up to the group's edges | hover | HOVER |
| 52 | Chip: fill brightens | hover | HOVER |
| 53 | Chip: rim brightens | hover | HOVER |
| 54 | Chip: status dot grows | hover | HOVER |
| 55 | Tile: tilt eases in and out | hover | HOVER |
| 56 | Tile: specular highlight follows the cursor (eased) | pointer moves | HOVER |
| 57 | Tile: shadow shifts away from the cursor, up to 4 px | pointer moves | HOVER |
| 58 | Tile: content leans toward the cursor, up to 2 px | pointer moves | HOVER |
| 59 | Tile: lifts one level and brightens | hover | HOVER |
| 60 | Focus ring: grows out to the control's radius + 3 | keyboard focus | HOVER |
| 61 | Text field: Tide focus ring grows in | typing focus | HOVER |
| 62 | Link: underline draws in from the left | hover | HOVER |
| 63 | Notice: unfolds to its height | first shown | STATE |
| 64 | Notice: fades in as it unfolds | first shown | STATE |
| 65 | Sheet: rises from the bottom | sheet opens | SHEET |
| 66 | Sheet: page behind dims | sheet opens | SHEET |
| 67 | Sheet: page behind steps back to 0.98 | sheet opens | SHEET |
| 68 | Icon row (Play's Ready and Your setup lists): wash comes up to the group's edges | hover | HOVER |
| 69 | Icon row: chevron nudges 2 px right and brightens | hover | HOVER |
| 70 | Last run: the runs' averages line rises from its baseline | first shown | `motion::SLOW` |
| 71 | Ready list row: the page scrolls to the section it names | click | egui's scroll (none with Reduce motion) |
| 72 | List row (Tools' Updates, Runs, Controls): wash comes up to the group's edges | hover | HOVER |
| 73 | List row that opens something: chevron nudges 2 px right and brightens | hover | HOVER |
| 74 | Reading row (About's lists): wash comes up to the group's edges | hover | HOVER |
| 75 | Key row (Controls): wash comes up within its column, or to the group's edges | hover | HOVER |
| 76 | Mod row: wash comes up across the list | hover | HOVER |
| 77 | Compare row (Runs): wash comes up across the group | hover | HOVER |
| 78 | Compare row: the pair of bars grows in, row after row | first shown | `motion::SLOW` |
| 79 | Kept run: its bar and 1% low mark grow in, row after row | first shown | `motion::SLOW` |
| 80 | Stat chip (Mods' head): fill and rim brighten | hover | HOVER |
| 81 | Icon chip (mods, advice, compare): fill and rim brighten | hover | HOVER |
| 82 | Sign chip (an option's guidance): fill and rim brighten, dot grows, words brighten | hover, or its panel open | HOVER |
| 83 | Sign chip: chevron turns over | panel opens / closes | STATE |
| 84 | Stutter map (Runs): the marks grow up from the band | first shown | `motion::SLOW` |
| 85 | Stutter map: the band warms where the run hitched | first shown | `motion::SLOW` |
| 86 | Stutter map: a cause chip under the pointer picks out its marks, the others fade back | hover | HOVER |
| 87 | Compare change tag (Runs): springs in from 0.96 and fades in, tag after tag | a compare comes on show | STATE |
| 88 | Compare change tag: its figures count up from zero | a compare comes on show | STATE |
| 89 | Compare: the switches that differ fade in after the tags | a compare comes on show | STATE |
| 90 | Key chip (Controls' key bindings sheet): fill and rim brighten, sinks to 0.97 | hover, press | HOVER, PRESS |
| 91 | Play hero: the whole scene, its rounded frame with it, turns about 3 degrees toward the pointer (perspective; the far side shorter) | pointer moves over the window | follows the pull; comes in over 0.6 s once the hero is in view |
| 92 | Play hero: time played counts up from zero | page shows | 1.25 s (`ease_out_expo`) after 0.12 s, once per show |
| 93 | Play hero: the last seven days' bars grow up, day after day | page shows | 0.55 s spring each, 60 ms apart |
| 94 | Play hero: the time panel, the facts panel and each button rise 10 pt and fade in, one after another | page shows | 0.45 s each, 80 ms apart |
| 95 | Play hero facts: each row rises 6 pt and fades in, row after row | page shows | 0.4 s each, 50 ms apart |
| 96 | Play hero panels: float up to 8 pt against the pointer, in front of the city's nearest layer | pointer moves over the window | follows the pull |
| 97 | Play hero panels: their soft shadows move the other way | pointer moves over the window | follows the pull |
| 98 | Play hero panel: a holographic glint (Tide to Neon to Sodium) follows the pointer across the glass | hover | 2 × HOVER in and out |
| 99 | Play hero button: lifts a level and its glow comes up | hover | HOVER |
| 100 | Play hero button: sinks | press | PRESS |
| 101 | Play hero button: a ripple spreads from where it was pressed | press | 0.55 s |
| 102 | Play hero scene: the towers' window grids glimmer, a few rooms go dark and light again | the scene's slow life (pointer on the hero) | 14 s cycle (ambient, 30 fps at most) |
| 103 | Play hero scene: neon signs breathe; now and then a tube flickers | slow life | 7 s breath, 11 s cycle |
| 104 | Play hero scene: high clouds drift across | slow life | continuous (ambient) |
| 105 | Play hero scene: two searchlights sweep from downtown | slow life | 33 s cycle |
| 106 | Play hero scene: a plane crosses high up, its strobe flashing | slow life | 46 s crossing, 1.4 s strobe |
| 107 | Play hero scene: a helicopter circles over the bay, its searchlight on the water | slow life | 57 s loop |
| 108 | Play hero scene: the towers' and signs' light shimmers on the water | slow life | continuous (ambient) |

**Count: 108** distinct animations drawn by Glass.

Reused from Classic unchanged (not counted): page rows staggering in,
dividers drawing in, figures counting up, the range meter sweeping, tab
dots, callouts revealing, What's new sinking as it closes, toasts, the scan line, spinners, the welcome. The Play hero is the
living skyline, merged from its own branch: its pull, drift and the slow
life it came with (stars, beacons, rooms, shore traffic, ripples), and
the Glass welcome flying onto it, are its own and not counted here; the
dashboard over it and the detail and tilt added to it are rows 91 to
108. The slow life only moves while the pointer rests on the hero in a
focused window, at 30 frames a second at most, never while the game
runs; with Reduce motion the hero is a still frame with no tilt. Its sky follows the PC's clock (night, sunrise, day, dusk; a phase
comes in with one frame at its start) and, on some days chosen by the
date, rain: thin streaks and rings in the puddles and on the bay, which
move only as its slow life does and are a still frame otherwise.

Sliders: the launcher has none, so Glass has no slider animation.
