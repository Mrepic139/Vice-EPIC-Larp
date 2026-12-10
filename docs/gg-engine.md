# GG Engine

GG Engine is LarpCity V2's in-game menu and mod interface. It sits on top of
LarpCity's settings (the F10 menu) and its mod loader: it adds nothing to the
game's files and every row drives a setting larp already has.

## Opening it

| | Keyboard | Controller |
|---|---|---|
| Open / close | **F11** (or Insert, Home, F6: *GG settings → Open with*) | **L3 + R3** (both sticks clicked) |
| Move | ↑ ↓ | D-pad / left stick |
| Change | ← → (Enter steps forward) | D-pad ← →, A / Cross |
| Back to the default | Space | X / Square |
| Pin to Favorites | F | Y / Triangle |
| Tabs | Q / E, Tab, Page Up / Down | LB / RB (L1 / R1) |
| Close | Esc or the open key | B / Circle |
| Hand over to F10 | F10 | View + Menu |

While the menu is open the game gets no input; the keys that closed it are
held back from the game until they are released. The open key never reaches
the game. F11 does nothing while the F10 menu is open (F10 may be waiting for
a key to bind); F10 pressed in GG Engine closes it and opens F10.

## Tabs

| Tab | Rows |
|---|---|
| **Home** | Live frame rate with a 30-second sparkline, output size, upscaler and frame generation at a glance; frame rate, frame generation, upscaler, upscaler mode, graphics preset, first person, motion blur, the performance panel; F10 and restart. |
| **Visuals** | Gamma, exposure, sharpening, TAA, motion blur (and its limit and scale), texture detail, graphics preset, HUD placement and scale, display mode, stretch. |
| **Performance** | Frame-rate cap, sync interval, frame generation and its generator / backend / FSR FG version / MFG unlocker, upscaler and mode, scaling mode, resolution, Reflex, Anti-Lag 2, swap buffers, pipeline wait, stream and card budgets, heap, console profile, host wave, released slots. |
| **Camera & driving** | First person, vehicle auto-centre, mouse sensitivity, invert Y, wheel invert, keyboard driving. |
| **Controller** | Controls (auto / keyboard and mouse / pad), prompts, DualSense lightbar, adaptive triggers and strength, haptics and gain. |
| **Overlay** | Performance panel size (F9), the panel at start, the corner panel (shown, corner, scale, opacity, colour, detail), the advisor, the F10 menu's style, text size and transparency. |
| **Favorites** | Rows pinned from any tab. |
| **Mods** | Each registered mod with its controls, then every DLL larp loaded from the mods folders. |
| **GG settings** | Accent colour (Sunset, Violet, Ocean, Lime, Gold, Crimson, Ice), animation (Smooth, Normal, Fast, Off), dock side (left, right, middle), size, glass opacity, FPS / GPU chips, key hints, change notices, the open key, L3 + R3, reopening on the last tab, the start hint; clear favorites, reset these preferences. |

A row shows its state the way F10 does: greyed when the setting is not used
as things stand (or fixed by an environment variable), a **RESTART** badge
when a change waits for the next start. The box under the list says what the
chosen row does and whether a change applies **instantly** or at the **next
start**. Rows that do not exist on a machine (a start option hidden there) are
left out.

Changes are written to the same files F10 writes (`settings.ini`,
`menu_style.ini`, `controls.ini`), at once. The menu's own preferences and
favorites are kept as `gg_*` keys in `menu_style.ini`.

## How it is drawn

A thread of its own ("gg-engine") eases every moving part by the time that
passed (opening slide and fade, the highlight, the tab pill, switches,
sliders, value glow, notices) and paints the panel on the CPU: shapes by
signed distance, letters from GDI in Windows' own fonts (Segoe UI,
Bahnschrift, Segoe MDL2 Assets for the icons). Only a new picture is handed
to the overlay, which blends it over the frame at the next present; while
nothing moves, nothing is repainted (the FPS chip updates a few times a
second). The present never waits for the painting.

## Writing a mod

A mod is a DLL in one of larp's mods folders: `<Larp>\mods`,
`<Larp>\bin\mods` or `%LOCALAPPDATA%\larp\mods` (`LARP_NO_MODS=1` loads
none). If it exports `gg_mod_init`, larp calls it with the interface right
after loading it:

```c
#include "gg_engine.h"

static const GgApi *gg;

static void on_fov(float value, void *user) { /* apply it */ }

__declspec(dllexport) void gg_mod_init(const GgApi *api) {
    if (!api || api->version < GG_API_VERSION || api->size < sizeof(GgApi)) return;
    gg = api;
    int32_t me = gg->register_mod("My mod", "1.0", "me", "What it does.");
    gg->add_slider(me, "Field of view", "Degrees.", 50.0f, 110.0f, 1.0f, 70.0f, on_fov, NULL);
}
```

A mod loaded another way (an `.asi` through a plugin host) gets the same
table from `gg_get_api`, which `larp.exe` exports:

```c
typedef const GgApi *(*GgGetApi)(void);
GgGetApi get = (GgGetApi)GetProcAddress(GetModuleHandleW(NULL), "gg_get_api");
const GgApi *gg = get ? get() : NULL;
```

| Entry | |
|---|---|
| `register_mod(name, version, author, about)` | The mod's id (the same name again gives the same id). |
| `add_toggle`, `add_slider`, `add_choice`, `add_button` | A row of the Mods tab and its callback. |
| `add_label`, `set_label` | A read-out the mod keeps up to date. |
| `get_value`, `set_value` | A control's value (set from the mod: kept and shown, no callback). |
| `notify(text)` | A notice: in the menu, or at the top of the screen while it is closed. |
| `menu_open()`, `fps()`, `log(text)` | Whether the menu is open, the measured frame rate, a line in larp's log. |

Values are kept in `menu_style.ini` as `gg_mod.<mod>.<label>`; when the
settings are read, a control whose kept value differs from its initial one
is set to it and the mod is called back with it. Callbacks run one at a time
on larp's "gg-mods" thread, never on the game's threads and never under a
lock of larp's, so a callback may call the interface again.

[`examples/gg_mod/example_mod.c`](../examples/gg_mod/example_mod.c) uses
every kind of control and builds with `cl /LD` or `clang -shared`.

GG Engine gives mods a menu, persistence and notices; what a mod does to the
game is its own. LarpCity's rule about game content and copyrighted assets
applies to mods shared from this repository too.
