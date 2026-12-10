/*
 * GG Engine mod interface (LarpCity V2).
 *
 * A mod is a DLL in one of larp's mods folders (<larp>\mods, <larp>\bin\mods
 * or %LOCALAPPDATA%\larp\mods). When larp loads it, it calls the mod's
 *
 *     __declspec(dllexport) void gg_mod_init(const GgApi *api);
 *
 * if the mod exports one. A mod loaded some other way (an .asi through a
 * plugin host) can ask larp.exe for the table instead:
 *
 *     typedef const GgApi *(*GgGetApi)(void);
 *     GgGetApi get = (GgGetApi)GetProcAddress(GetModuleHandleW(NULL), "gg_get_api");
 *
 * Each control a mod adds is a row of the GG Engine menu's Mods tab (F11, or
 * both sticks clicked on a controller), or, after set_page (version 2), of a
 * page of the GG Mod menu (F9, or RB + D-pad Down): Player, Vehicle, Weapons,
 * Teleport, World, Fun or Missions (another name makes it the Addons page's).
 * Its value is kept in larp's
 * menu_style.ini across runs, and the mod is called back with the kept value
 * once it is read. Callbacks run on a thread of larp's own ("gg-mods"), one
 * at a time, never on the game's threads and never under a lock of larp's:
 * a callback may call the table again. Strings are UTF-8, NUL-terminated,
 * copied by larp (at most 200 characters are kept).
 *
 * Check `version >= GG_API_VERSION` and `size >= sizeof(GgApi)` before
 * using an entry: later versions only add entries at the end.
 *
 * See docs/gg-engine.md.
 */
#ifndef GG_ENGINE_H
#define GG_ENGINE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define GG_API_VERSION 2

typedef void (*GgOnInt)(int32_t value, void *user);
typedef void (*GgOnFloat)(float value, void *user);
typedef void (*GgOnPress)(void *user);

typedef struct GgApi {
    uint32_t version;
    uint32_t size;

    /* Registers a mod; the same name again gives the same id. -1 on error. */
    int32_t (*register_mod)(const char *name, const char *version, const char *author, const char *about);

    /* Each add_* returns the control's id (-1 on error). Adding a control
     * with a label the mod already used gives the same control (its
     * callback replaced), so initialising twice is harmless. */

    /* A switch: on_change(0 or 1). */
    int32_t (*add_toggle)(int32_t mod, const char *label, const char *about, int32_t initial, GgOnInt on_change, void *user);
    /* A slider from min to max in steps of step (0: a hundredth of the range). */
    int32_t (*add_slider)(int32_t mod, const char *label, const char *about, float min, float max, float step, float initial,
                          GgOnFloat on_change, void *user);
    /* One of count (1 to 64) named choices: on_change(index). */
    int32_t (*add_choice)(int32_t mod, const char *label, const char *about, const char *const *choices, int32_t count,
                          int32_t initial, GgOnInt on_change, void *user);
    /* A button: on_press when pressed. */
    int32_t (*add_button)(int32_t mod, const char *label, const char *about, GgOnPress on_press, void *user);
    /* A read-out the mod updates with set_label (a speed, a count, a state). */
    int32_t (*add_label)(int32_t mod, const char *label, const char *text);
    int32_t (*set_label)(int32_t control, const char *text);

    /* A control's value (a toggle 0 or 1, a choice its index). */
    float (*get_value)(int32_t control);
    /* Sets a control's value from the mod (kept, shown; the mod is not called back). 1 if set. */
    int32_t (*set_value)(int32_t control, float value);

    /* A notice: in the menu, or at the top of the screen while it is closed. */
    void (*notify)(const char *text);
    /* Whether a GG menu is open, F11's or F9's (a mod may hold its own hotkeys meanwhile). */
    int32_t (*menu_open)(void);
    /* The frame rate as last measured (0 before the first). */
    float (*fps)(void);
    /* A line in larp's log, under the target gg_mod. */
    void (*log)(const char *text);

    /* Version 2. The GG Mod page (F9) the mod's next controls go on: "Player",
     * "Vehicle", "Weapons", "Teleport", "World", "Fun", "Missions" (any case),
     * another name for a page of its own under Addons, NULL or "" for the F11
     * Mods tab again. 1 if set. Check version >= 2 before calling it. */
    int32_t (*set_page)(int32_t mod, const char *page);
} GgApi;

#ifdef __cplusplus
}
#endif

#endif /* GG_ENGINE_H */
