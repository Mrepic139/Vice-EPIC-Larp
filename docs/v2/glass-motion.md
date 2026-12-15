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
by colour and shadow. At rest nothing animates: 0 frames are drawn. The
one exception is the backdrop (rows 110 to 121, `glass/backdrop.rs`),
which moves only while all of these hold: the window is in front and not
minimized, the game is not running, Reduce motion is off and Moving
background (Tools, `moving_background=on`) is on. Then it draws 30 frames
a second, 10 once the pointer and the keys have rested 20 s. With any of
them off it is one still picture and 0 frames are drawn; while the game
runs its lights are out and only its sky is drawn.

| # | Animation | Trigger | Duration |
|---|-----------|---------|----------|
| 1 | Sidebar: selected pill slides to the picked page (on its own springs, see 113) | page change | about 0.6 s |
| 2 | Sidebar row: tint comes up | hover | HOVER |
| 3 | Sidebar row: icon nudges 2 px right | hover | HOVER |
| 4 | Sidebar row: label slides 4 px right | hover | HOVER |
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
| 91 | Control light: a soft spotlight follows the pointer across the control, kept inside its rounded shape (buttons, switches, segments, drop-downs, chips, key chips) | hover, pointer moves | HOVER in, then with the pointer |
| 92 | Control sheen: one band of light sweeps across the face, once each time the pointer comes in (not on rows, which a pointer crosses by the dozen) | pointer comes in | 550 ms |
| 93 | Ripple: a fill and a bright ring grow from the point pressed out to the whole control, inside its shape (from its centre on a key press) | press | 620 ms |
| 94 | Spring back: let go, the control springs a little past its rest size and settles | release | 420 ms |
| 95 | Lift: the control rises 1.5 px as its shadow grows; keyboard focus lifts and lights it the same | hover, keyboard focus | HOVER |
| 96 | Glow: a soft halo in the control's colour comes up round it (a switch that is on, the segment thumb, an open drop-down, a primary button) | on, pick, open, hover | STATE, HOVER |
| 97 | Sparks: 12 to 16 sparks in the control's colour, each with a short light trail, fly out past the control's edge and fade (from a switch's thumb, the picked segment, the chosen drop-down value) | switch turned on, a pick, a value chosen | 600 ms |
| 98 | Switch: the green fills behind the thumb as a wave with a lit crest, leaning into its travel | toggle | 480 ms |
| 99 | Switch: the thumb stretches along its travel with its speed (up to 1.45 times its width) and lands past its end | toggle | 480 ms |
| 100 | Segmented: the thumb glides like liquid, its front edge leading and the back following; it thins as it stretches, then settles | pick | 360 ms |
| 101 | Segmented: the labels cross-fade as the thumb passes over them | pick | 360 ms |
| 102 | Drop-down: the shown value rolls, the old one rising out as the new one rises in | value chosen | STATE |
| 103 | Drop-down menu: the check by the picked item draws itself in | menu opens | STATE |
| 104 | Drop-down field: Tide rim and glow come up while it is open | open / close | STATE |
| 105 | Row light: a soft Tide spotlight follows the pointer along a grouped-list, icon, list or reading row | pointer moves | HOVER in, then with the pointer |
| 106 | Sign chip: rises 1.5 px, its light follows the pointer, ripples when pressed | hover, press | HOVER, 620 ms |
| 107 | Button: the "Copied" tick draws itself in (and back out) | click on a copy button | 160 ms |
| 108 | Choice flash: a bright bloom of the control's colour spreads out under it as its face flashes, settling to its steady glow (a switch turned on, a segment picked, a value chosen) | a choice | 450 ms |
| 109 | Switch: the thumb squashes against the end it lands on (narrower and taller) and springs back round | toggle | 480 ms |
| 110 | Backdrop: five blooms of light drift, swell and change shape | the backdrop moving | paths of 15 to 37 s, breaths of 6 to 10 s, shapes of 9 to 15 s |
| 111 | Backdrop: two aurora curtains wave high up | the backdrop moving | continuous |
| 112 | Backdrop: stars twinkle | the backdrop moving (night, sunrise, dusk; not in rain) | continuous |
| 113 | Backdrop: the far city's lights twinkle | the backdrop moving | continuous |
| 114 | Backdrop: rays from the horizon's glow sweep and breathe | the backdrop moving | sweep 26 s, breath 7 s |
| 115 | Backdrop: haze at three depths drifts, each at its own speed | the backdrop moving | continuous |
| 116 | Backdrop: the grid floor runs toward the viewer | the backdrop moving | a row every 1.6 s |
| 117 | Backdrop: the sky and the sun shimmer in the floor | the backdrop moving | continuous |
| 118 | Backdrop: soft bokeh discs rise and breathe | the backdrop moving | continuous |
| 119 | Backdrop: rain streaks fall | the backdrop moving, a rainy day | continuous |
| 120 | Backdrop: each layer shifts up to 20 px against the pointer, the nearer ones more, each on its own spring | pointer moves, the backdrop moving | critically damped spring |
| 121 | Backdrop: the blooms move a little and their hue turns | page change | 600 ms; at once while the backdrop is still |
| 122 | Dock: turns up to 1.5 degrees toward the pointer (its corners move; rows, mark and card follow, text is not skewed) | pointer over the dock | 220 ms (spring) |
| 123 | Dock: a light follows the pointer over the glass (keeps off the name at the top) | pointer moves over the dock | 120 ms (spring) |
| 124 | Dock: its shadow under it and on the page shifts away from the pointer | pointer over the dock | 220 ms (spring) |
| 125 | Dock pill: front edge leads and back edge follows (it stretches like liquid), lands a little past the row and settles | page change (click, Ctrl and a number, arrows) | about 0.6 s (spring) |
| 126 | Dock pill: narrows a little as it stretches | page change | with 125 |
| 127 | Dock pill: a short light trail behind it (4 ghosts) | page change | while it moves |
| 128 | Dock pill: its glow breathes twice once it lands, then is still | pill lands | 2 x 1.7 s (30 frames a second) |
| 129 | Dock row: grows to 1.08, its neighbours to 1.03 | hover | 200 ms (spring) |
| 130 | Dock rows: part round the grown row | hover | 200 ms (spring) |
| 131 | Dock row: Glass's sheen (row 92) crosses it once, and its spotlight (row 91) follows the pointer along it | pointer enters the row, pointer moves | 550 ms, HOVER |
| 132 | Dock row: its key chip (Ctrl and its number) fades and slides in at its right | hover, keyboard focus | HOVER |
| 133 | Dock row: Glass's ripple (row 93) goes out from the point pressed, kept to the row's shape (from the icon when a key picks the page) | press, page change by key | 620 ms |
| 134 | Dock: 12 to 16 sparks with light trails fly out from the picked page's icon (Glass's sparks, row 97), kept to the dock | page change | 600 ms |
| 135 | Play icon: a light crosses the triangle and a ring pulses out | hover; stronger on pick | 560 ms |
| 136 | Mods icon: the plus turns a quarter, past it a little and back | hover; stronger on pick | 420 ms |
| 137 | Runs icon: the needle sweeps back, forward past rest, and settles | hover; stronger on pick | 520 ms |
| 138 | Graphics icon: the screen flickers on and a scanline runs down it | hover; stronger on pick | 480 ms |
| 139 | Controls icon: the pad wiggles and a button blinks twice | hover; stronger on pick | 460 ms |
| 140 | Language icon: the globe turns half round (a second meridian shows as it turns) | hover; stronger on pick | 600 ms |
| 141 | Tools icon: the sliders slide out and back | hover; stronger on pick | 500 ms |
| 142 | About icon: the i bounces twice, lower the second time | hover; stronger on pick | 520 ms |
| 143 | Mark: leans toward the pointer and its sides shift the other way | hover on the mark or the name | 200 ms (spring) |
| 144 | Mark: a glint sweeps across it | the pointer comes over the dock, then every 6 s at most while the player keeps using the window (never with the window in the background, while the game runs, or once the player has done nothing for 5 s) | 900 ms |
| 145 | Dock captions: the divider draws in from the left, caption after caption | the window opens (once) | 500 ms, 120 ms apart |
| 146 | Dock captions: the caption fades in and slides 8 px into place | the window opens (once) | 380 ms, 120 ms apart |
| 147 | Card at the dock's foot: turns over to the driver and the refresh rate; its rim lights with a touch of Tide | hover | 420 ms |
| 148 | Look switch: the thumb slides, stretching and squashing; the look changes once it is there | click | spring; the look changes at 300 ms |
| 149 | Look switch: the thumb reaches 6 px toward the other side | hover | HOVER |
| 150 | Look switch: the thumb slides over from Classic | back in Glass from Classic | spring |
| 151 | Mods count in the dock: pops in from small, a little past its size | the count comes or changes | 380 ms |
| 152 | Dot on Runs (a run not seen yet): pops in | a run ends | 380 ms |
| 153 | Dock: the picked page's icon pops out of the glass (grows to 1.28, its face rising on its own sides as its shadow falls further) and settles with a small dip | page change (click, Ctrl and a number, arrows) | 500 ms |
| 154 | Dock: the row the pill goes to flashes, a bloom of Tide spreading under it, settling to the pill's glow (as a choice, row 108) | page change | 450 ms |
| 155 | Welcome reel: ten thin streaks run in from the edges to the middle | start | 0 to 0.62 s |
| 156 | Welcome reel: a spark in the middle grows on a lens's line of light drawn out wide through it, and gives way to the mark | start | 0.1 to 0.52 s |
| 157 | Welcome reel: the mark assembles tipped back in depth, turns flat and lands a little past its size (spring, about 9%) | start | 0.3 to 1.0 s |
| 158 | Welcome reel: as the mark lands a Neon ring goes out from it, its face flashes over a bloom (`fx::flare`, `fx::bloom`) and 16 sparks fly clear of it (`fx::burst_mesh`) | start | 0.9 to 1.56 s |
| 159 | Welcome reel: the glow under the mark pulses, then rests at a third | start | 0.86 to 1.6 s |
| 160 | Welcome reel: the mark slides aside for the name | start | 0.96 to 1.52 s |
| 161 | Welcome reel: the name's letters rise one after another from behind a line, past their place and back, with a short trail and a cyan and pink split while they move | start | 1.0 to 1.82 s |
| 162 | Welcome reel: a light crosses the mark and the name | start | 1.6 to 2.1 s |
| 163 | Welcome reel: the greeting's title, its line, the status chips and the tip rise in, one after another; the tip's card is lit as Glass's controls are, with one sheen across it (`fx`) | start | 1.36 to 2.08 s |
| 164 | Welcome reel: the night over the city thins as the camera comes down onto it and its lights come on | start | 0 to 2.15 s |
| 165 | Welcome reel: the words go, the night lifts, the scene settles into the Play hero and the mark and the name travel to the sidebar, their size coming down ahead of their place | start | 2.3 to 2.8 s |
| 166 | Welcome reel with Reduce motion: a still, then one cross-fade to the page | start | 1.7 s held, 0.3 s fade |
| 167 | Sidebar tip (the reel's tip, kept after it): fades in | the reel ends | 300 ms (none with Reduce motion) |

| 168 | Play hero: the whole scene, its rounded frame with it, turns about 3 degrees toward the pointer (perspective; the far side shorter) | pointer moves over the window | follows the pull; comes in over 0.6 s once the hero is in view |
| 169 | Play hero: time played counts up from zero | page shows | 1.25 s (`ease_out_expo`) after 0.12 s, once per show |
| 170 | Play hero: the last seven days' bars grow up, day after day | page shows | 0.55 s spring each, 60 ms apart |
| 171 | Play hero: the time panel, the facts panel and each button rise 10 pt and fade in, one after another | page shows | 0.45 s each, 80 ms apart |
| 172 | Play hero facts: each row rises 6 pt and fades in, row after row | page shows | 0.4 s each, 50 ms apart |
| 173 | Play hero panels: float up to 8 pt against the pointer, in front of the city's nearest layer | pointer moves over the window | follows the pull |
| 174 | Play hero panels: their soft shadows move the other way | pointer moves over the window | follows the pull |
| 175 | Play hero panel: a holographic glint (Tide to Neon to Sodium) follows the pointer across the glass | hover | 2 × HOVER in and out |
| 176 | Play hero button (Play, Resume, Prepare shaders, Runs, Test my PC, Safe mode): lit as Glass's other controls (spotlight, sheen, ripple, spring back, lift: rows 91 to 95), with the sun's light on its edge | hover, press | as rows 91 to 95 |
| 177 | Play hero button that starts something (Play, Resume, Prepare shaders): a flash blooms under it and sparks fly out (rows 97 and 108) | press | 450 ms, 600 ms |
| 178 | Play hero: the big figure's sides and the week's bars (standing in depth on a glass shelf) turn with the pointer, their sides seen from its side | pointer moves over the window | follows the pull |
| 179 | Play hero scene: the towers' window grids glimmer, a few rooms go dark and light again | the scene's slow life (pointer on the hero) | 14 s cycle (ambient, 30 fps at most) |
| 180 | Play hero scene: neon signs breathe; now and then a tube flickers | slow life | 7 s breath, 11 s cycle |
| 181 | Play hero scene: high clouds drift across | slow life | continuous (ambient) |
| 182 | Play hero scene: two searchlights sweep from downtown | slow life | 33 s cycle |
| 183 | Play hero scene: a plane crosses high up, its strobe flashing | slow life | 46 s crossing, 1.4 s strobe |
| 184 | Play hero scene: a helicopter circles over the bay, its searchlight on the water | slow life | 57 s loop |
| 185 | Play hero scene: the towers' and signs' light shimmers on the water | slow life | continuous (ambient) |
| 186 | Play hero highlights (today, the last 7 days, the longest session, the first day): each rises 4 pt and fades in, cell after cell; their times count up after the big figure | page shows | 0.4 s each, 70 ms apart; count 1.25 s after 0.27 s |

**Count: 186** distinct animations drawn by Glass.

Rows 91 to 109 are the light and motion over the controls (`glass/fx.rs`).
With Reduce motion there is no ripple, sparks, flash, sheen, squash, lift
or spring back and every change lands at once; the light (the top light,
the rim, the spotlight under the pointer, the glow round what is on)
stays, still. Rows 110 to 121 are the moving backdrop behind the window
(`glass/backdrop.rs`).

The dock (rows 122 to 154, `glass/dock.rs`; its rows' light, ripple,
sparks and flash are Glass's own, `glass/fx.rs`): with Reduce motion
nothing tilts, grows, pops, sparks, flashes, ripples, trails, glints or
plays; the pill, the card and the look switch change at once. Each asks for frames only while
it moves: once the pointer rests (or leaves) and they end, the dock draws
nothing.

The welcome reel (`welcome::Reel`, drawn by `ui/welcome.rs`) is 2.8 s,
1.4 s with `welcome=short` in `launcher.ini` (`welcome=0` turns it off);
a click or a key jumps to its end, and a click on its tip goes where the
tip shows. It asks for frames only while it plays. Each start it says
one of 72 lines (`welcome::greetings`) and shows one of 71 tips
(`welcome::tips`): a line is said only when every fact in it is known,
and neither repeats one of the last starts' (`welcome_recent` in
`launcher.ini` keeps the last 16 lines and 12 tips).

Rows 168 to 186 are the Play hero's dashboard and scene: the detail and
tilt added to the living skyline and the dashboard over it. The slow life
only moves while the pointer rests on the hero in a focused window, at 30
frames a second at most, never while the game runs; with Reduce motion
the hero is a still frame with no tilt.

Reused from Classic unchanged (not counted): page rows staggering in,
dividers drawing in, figures counting up, the range meter sweeping, tab
dots, callouts revealing, What's new sinking as it closes, toasts, the scan line, spinners. The Play hero is the
living skyline, merged from its own branch: its pull, drift and slow
life are its own and not counted here (the welcome reel's camera over
it is, in rows 164 and 165). Its sky follows the PC's clock (night, sunrise, day, dusk; a phase
comes in with one frame at its start) and, on some days chosen by the
date, rain: thin streaks and rings in the puddles and on the bay, which
move only as its slow life does and are a still frame otherwise.

Sliders: the launcher has none, so Glass has no slider animation.
