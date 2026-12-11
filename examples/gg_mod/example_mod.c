/*
 * An example GG Engine mod: every kind of control, nothing touched in the
 * game. Build (Developer Command Prompt, from the repository's root):
 *
 *     cl /nologo /O2 /LD /Iinclude examples\gg_mod\example_mod.c /Fe:gg_example.dll
 *
 * or with clang:  clang -O2 -shared -Iinclude examples/gg_mod/example_mod.c -o gg_example.dll
 *
 * then put gg_example.dll in <larp>\mods and press F11 in game: the Mods tab
 * lists "GG example" with its controls.
 */
#include <stdio.h>
#include <windows.h>

#include "gg_engine.h"

static const GgApi *gg;
static int32_t uptime;
static float interval = 60.0f;

static void on_toggle(int32_t on, void *user) {
    (void)user;
    gg->notify(on ? "Example: greetings on" : "Example: greetings off");
}

static void on_interval(float value, void *user) {
    (void)user;
    interval = value;
}

static void on_mood(int32_t index, void *user) {
    static const char *const said[] = {"Example: calm", "Example: hyped", "Example: sleepy"};
    (void)user;
    if (index >= 0 && index < 3) gg->notify(said[index]);
}

static void on_hello(void *user) {
    char line[96];
    (void)user;
    snprintf(line, sizeof line, "Hello from a mod: %.0f FPS right now", gg->fps());
    gg->notify(line);
}

/* Counts the seconds since the game started, shown as a read-out. */
static DWORD WINAPI ticker(LPVOID unused) {
    (void)unused;
    for (unsigned s = 0; s < 0xFFFFFFFFu; s++) {
        char text[32];
        snprintf(text, sizeof text, "%u:%02u", s / 60, s % 60);
        gg->set_label(uptime, text);
        Sleep(1000);
    }
    return 0;
}

__declspec(dllexport) void gg_mod_init(const GgApi *api) {
    static const char *const moods[] = {"Calm", "Hyped", "Sleepy"};
    /* The entries of version 1; GG_HAS checks a later one before it is called. */
    if (!api || api->version < 1 || !GG_HAS(api, log)) return;
    gg = api;
    int32_t me = gg->register_mod("GG example", "1.0", "LarpCity V2", "Shows every kind of GG Engine control.");
    gg->add_toggle(me, "Greetings", "Says so when switched.", 1, on_toggle, NULL);
    gg->add_slider(me, "Interval (s)", "A number kept across runs.", 10.0f, 300.0f, 10.0f, interval, on_interval, NULL);
    gg->add_choice(me, "Mood", "One of a few named values.", moods, 3, 0, on_mood, NULL);
    gg->add_button(me, "Say hello", "A notice with the frame rate.", on_hello, NULL);
    uptime = gg->add_label(me, "Session time", "0:00");
    CreateThread(NULL, 0, ticker, NULL, 0, NULL);
    gg->log("example mod ready");
}
