// GG Extras: a Kerosene addon made for LarpCity V2.
//
// Adds a "GG Extras" entry under Addons in Kerosene's menu:
//   Teleport+  Auto Teleport to Waypoint, Blink Forward (with an optional key), Sky Drop, Drop to Ground,
//              Back to Where I Died, Teleport to Last Vehicle, and Go Back (undo for GG Extras' own moves).
//   Missions / Save: what the game lets a plugin do there today, and what to use instead. Rows that can't work are
//              marked N/A, never faked.
//
// Everything that crosses the map lands the way Kerosene's own teleports do (src/teleport.cpp, MIT): held over the
// spot while the collision streams in, put on the ground or the water, watched for 2.5 s in case it sinks, and taken
// back where it started if the ground never comes. Rows are marked EXP until they have been checked in game.
//
// In LarpCity V2 it also fills the pages of larp's GG Mod menu (F9): Player, Vehicle, Weapons, Teleport, World, Fun and
// Missions, through larp's GG Engine table (include/gg_engine.h, version 2). See "GG Mod (F9)" below.
//
// Photo mode and the benchmark run (F9's Photo and Benchmark pages, and two pages under GG Extras in F3) are in
// gg_shots.inc, included at the end; with GG Engine version 3 larp takes the photos, draws the filters and measures the
// benchmark.
//
// 1.2.0 also: the launcher's phone map (phone_map.inl) and Quick Resume (quick_resume.inl), both off unless switched on
// in the launcher, through files in %LOCALAPPDATA%\larp (shared_files.inl).
//
// 1.3.0: a mouse aim assist on F9's Weapons page and a Realism page (recoil, weapon sway, health regeneration, harder
// falls, vehicle damage that affects driving), in realism.inl with its arithmetic in gg_feel_math.h. The view is turned
// only through larp's look_assist (GG Engine version 4).
//
// 1.4.0: the aim assist's tuning sliders (slowdown and pull strength, cone, range), applied from the next frame.
//
// 1.5.0: the aim test range taken out (its teleport, targets and corner read-out); the spot it kept in gg-extras.ini
// goes from the file at the next start.
//
// 1.6.0: Into the nearest vehicle reads the game's own nearby-vehicles list, only in plain play (GET_CLOSEST_VEHICLE
// faulted while the world loaded). Give weapon set gives Kerosene's preset loadouts through the LarpCity bridge
// (larp_bridge.h), with Put back my weapons; the game's weapon collections gave the story characters nothing, so with
// stock Kerosene those rows aren't offered.
//
// Needs Kerosene 0.10.0 or later (addon API 1.1) and ViceHook. Build with build.bat; copy GG-Extras.asi next to
// Kerosene.asi in the mods folder.
#define NOMINMAX
#include "kerosene_addon.h"
#include "gg_natives.h"
#include "gg_engine.h"
#include "gg_feel_math.h"
#include "keep_loaded.h"
#include "larp_bridge.h"
#include "weapon_notes.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <initializer_list>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string>
#include <utility>
#include <vector>

using gg::Entity;
using gg::Vec3;
using gg::vec;
namespace n = gg::n;

namespace {
const KeroseneApiV1* g_api = nullptr;
// larp's GG Engine table, when larp.exe has one (version 2 or later). Never cleared once found: larp keeps calling the
// F9 rows' callbacks for as long as the game runs, and they use it.
const GgApi* g_gg = nullptr;
bool g_sayInGg = false;  // while a row pressed in GG Mod runs: its notices go to GG Mod's own toasts

void notify(const char* fmt, ...) {
    char buf[256];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (g_sayInGg && g_gg) return g_gg->notify(buf);
    if (g_api) g_api->notify(g_api->context, buf);
}
void logf(int level, const char* fmt, ...) {
    if (!g_api) return;
    char buf[320];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    g_api->log(g_api->context, level, buf);
}
double now() { return double(GetTickCount64()) / 1000.0; }

// ---- player ---------------------------------------------------------------------------------------------------
Entity me() { return n::PLAYER_PED_ID(); }
Entity vehicleOf(const Entity& p) { return n::GET_VEHICLE_PED_IS_USING(p, false); }
Entity mover() {
    const Entity v = vehicleOf(me());
    return v.valid() ? v : me();
}
bool exists(const Entity& e) { return e.valid() && n::DOES_ENTITY_EXIST(e); }
bool usable(const Entity& e) { return exists(e) && !n::IS_ENTITY_DEAD(e); }
bool isPed(const Entity& e) { return exists(e) && n::IS_ENTITY_A_PED(e); }
// Plain play: the screen faded in, no loading screen, no character switch.
bool inPlay() {
    return n::IS_SCREEN_FADED_IN() && !n::GET_IS_LOADING_SCREEN_ACTIVE() && !n::IS_PLAYER_SWITCH_IN_PROGRESS();
}
const char* const kWhyNative = "A native this needs is missing in this game build.";

// Memory the game says is there to read (its nearby arrays are read in place, as Kerosene's scan does).
bool readable(uint64_t at, size_t len) {
    if (at < 0x10000 || at + len < at) return false;
    MEMORY_BASIC_INFORMATION mi;
    for (uint64_t q = at & ~uint64_t(0xFFF); q < at + len; q += 0x1000) {
        if (!VirtualQuery(reinterpret_cast<const void*>(q), &mi, sizeof mi) || mi.State != MEM_COMMIT ||
            (mi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) || !(mi.Protect & 0xEE))
            return false;
    }
    return true;
}
// The nearest vehicle within `reach` of p that isn't a wreck, from the game's own list of the vehicles near p (its
// count in the third cell, 16-byte references from the sixth: Kerosene's layout, 64 read at most). None: an invalid
// Entity. Never GET_CLOSEST_VEHICLE: it faults while the world loads.
Entity nearestVehicle(const Entity& p, float reach) {
    alignas(16) uint64_t buf[8] = {};
    n::GET_PED_NEARBY_VEHICLES(p, buf);
    const uint64_t arr = buf[0];
    Entity best;
    if (!readable(arr, 0x30)) return best;
    const uint64_t* q = reinterpret_cast<const uint64_t*>(arr);
    uint64_t count = q[2];
    if (count > 512) return best;  // not the array (Kerosene's own limit): nothing in it is a vehicle
    if (count > 64) count = 64;
    if (!count || !readable(arr + 0x28, size_t(count) * 16)) return best;
    const Vec3 at = n::GET_ENTITY_COORDS(p);
    float bestD = reach;
    for (uint64_t i = 0; i < count; ++i) {
        Entity e;
        e.a = q[5 + i * 2];
        e.b = q[6 + i * 2];
        if (!e.valid() || !exists(e) || !n::IS_ENTITY_A_VEHICLE(e) || n::IS_ENTITY_DEAD(e)) continue;
        const Vec3 v = n::GET_ENTITY_COORDS(e);
        const float d = std::sqrt((v.x - at.x) * (v.x - at.x) + (v.y - at.y) * (v.y - at.y) + (v.z - at.z) * (v.z - at.z));
        if (std::isfinite(d) && d <= bestD) {
            bestD = d;
            best = e;
        }
    }
    return best;
}
void place(const Entity& e, Vec3 p) { n::SET_ENTITY_COORDS(e, p); }

struct Spot {
    float x = 0, y = 0, z = 0, heading = 0;
};
Spot spotOf(const Entity& e) {
    const Vec3 p = n::GET_ENTITY_COORDS(e);
    return Spot{p.x, p.y, p.z, n::GET_ENTITY_HEADING(e)};
}
bool finite3(float x, float y, float z) { return std::isfinite(x) && std::isfinite(y) && std::isfinite(z); }

// ---- landing (after Kerosene's teleport.cpp) ---------------------------------------------------------------------
struct Step {
    float h;
    int ms;
};
// Hold heights while the ground's collision streams in: the game streams collision around the player, so the hold
// has to be near the ground's own height range.
constexpr Step kSteps[] = {{40.f, 1400}, {140.f, 700}, {8.f, 700}, {280.f, 600}, {450.f, 600}, {650.f, 600}, {850.f, 600}};
constexpr int kGroundBudgetMs = 10000;
constexpr int kSettleMinMs = 200, kSettleMaxMs = 1500;
constexpr int kExactMinMs = 250, kExactMaxMs = 3000;
constexpr double kWatchSecs = 2.5;

bool groundZ(Vec3 at, float* z) {
    alignas(16) float found[4] = {};
    alignas(16) float normal[4] = {};
    at.z = 1000.f;  // probe from above the highest hill: the answer is the highest surface
    if (!n::GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(at, found, normal)) return false;
    *z = found[0];
    return std::isfinite(*z);
}

bool waterAt(float x, float y, float ground, float* out) {
    static const bool have = nativeExists(n::kWaterHeightNoWaves) != FALSE;
    if (!have) return false;
    const float refs[] = {ground + 3.f, std::max(ground, 0.f) + 40.f};
    for (float ref : refs) {
        alignas(16) float h[4] = {};
        if (!n::GET_WATER_HEIGHT_NO_WAVES(vec(x, y, ref), h)) continue;
        const float w = h[0];
        if (std::isfinite(w) && w > ground + 0.3f && w < ground + 80.f && w > -20.f && w < 300.f) {
            *out = w;
            return true;
        }
    }
    return false;
}

void hold(const Entity& e) { n::FREEZE_ENTITY_POSITION(e, true); }
void release(const Entity& e) {
    if (!exists(e)) return;
    n::FREEZE_ENTITY_POSITION(e, false);
    n::SET_ENTITY_VELOCITY(e, vec(0.f, 0.f, 0.f));
}
// How far above the surface the entity's origin goes: a ped's root is about 1 m over its feet; vehicles get a bit
// more (Kerosene reads the model's height; 1.3 m covers cars and bikes).
float lift(const Entity& e) { return isPed(e) ? 1.0f : 1.3f; }

// Worker fiber: hold e at p until the collision there has loaded (the game says so, or the ground probe has answered
// for 0.6 s).
bool holdUntilLoaded(const Entity& e, Vec3 p, int minMs, int maxMs, const float* heading) {
    const double start = now();
    double probeSince = -1;
    hold(e);
    place(e, p);
    if (heading) n::SET_ENTITY_HEADING(e, *heading);
    for (;;) {
        if (!usable(e)) return false;
        const int t = int((now() - start) * 1000.0);
        n::REQUEST_COLLISION_AT_COORD(p);
        place(e, p);
        float gz;
        if (groundZ(p, &gz)) {
            if (probeSince < 0) probeSince = now();
        } else {
            probeSince = -1;
        }
        const bool loaded = n::HAS_COLLISION_LOADED_AROUND_ENTITY(e);
        const bool probeLong = probeSince >= 0 && now() - probeSince >= 0.6;
        if (t >= minMs && (loaded || probeLong)) return true;
        if (t >= maxMs) return false;
        scriptWait(0);
    }
}

struct Landing {
    bool ok = false, water = false;
    float ground = 0.f, z = 0.f;
    int ms = 0;
};

// Worker fiber: find the ground under (x, y) with e held over it. `hint`: the place's own height, tried first.
Landing findGround(const Entity& e, float x, float y, float hint) {
    Landing L;
    const double start = now();
    std::vector<Step> steps(std::begin(kSteps), std::end(kSteps));
    if (hint > 1.f && hint < 1500.f) steps.insert(steps.begin(), Step{hint + 30.f, 700});
    hold(e);
    float cand = 0.f;
    bool have = false;
    auto spent = [&] { return (now() - start) * 1000.0; };
    while (!have && spent() < kGroundBudgetMs) {
        for (const Step& s : steps) {
            const double stepStart = now();
            const Vec3 at = vec(x, y, s.h);
            place(e, at);
            for (;;) {
                if (!usable(e)) return L;
                n::REQUEST_COLLISION_AT_COORD(at);
                if (s.h > 60.f) n::REQUEST_COLLISION_AT_COORD(vec(x, y, 20.f));
                place(e, at);
                if (groundZ(at, &cand)) {
                    have = true;
                    break;
                }
                if ((now() - stepStart) * 1000.0 >= s.ms || spent() >= kGroundBudgetMs) break;
                scriptWait(0);
            }
            if (have || spent() >= kGroundBudgetMs) break;
        }
    }
    if (!have) {
        float w;  // open sea with no bed: the water still counts
        if (waterAt(x, y, -30.f, &w)) {
            L.ok = L.water = true;
            L.ground = -30.f;
            L.z = w;
        }
        L.ms = int(spent());
        return L;
    }
    // Settle just above it while more detail streams in, until the answer stays put.
    const float up = lift(e);
    double sameSince = now();
    const double settleStart = now();
    for (;;) {
        if (!usable(e)) return L;
        const Vec3 at = vec(x, y, cand + up);
        place(e, at);
        n::REQUEST_COLLISION_AT_COORD(vec(x, y, cand));
        float again;
        if (groundZ(at, &again) && std::fabs(again - cand) > 0.3f) {
            cand = again;
            sameSince = now();
        }
        const bool loaded = n::HAS_COLLISION_LOADED_AROUND_ENTITY(e);
        const double same = (now() - sameSince) * 1000.0, total = (now() - settleStart) * 1000.0;
        if (same >= kSettleMinMs && (loaded || total >= 600.0)) break;
        if (total >= kSettleMaxMs) break;
        scriptWait(0);
    }
    L.ok = true;
    L.ground = L.z = cand;
    float w;
    if (waterAt(x, y, cand, &w)) {
        L.water = true;
        L.z = w;
    } else if (cand < -0.5f) {
        L.water = true;  // the sea bed: the surface is sea level
        L.z = 0.f;
    }
    L.ms = int(spent());
    return L;
}

// ---- teleport requests ----------------------------------------------------------------------------------------
enum class Mode { Ground, Exact, Raw };
struct Request {
    Mode mode = Mode::Ground;
    float x = 0, y = 0, z = 0;
    bool hasHeading = false;
    float heading = 0;
    bool remember = true;  // push the start onto Go Back
    char label[48] = "there";
};

struct Watch {
    bool on = false;
    Entity e;
    Vec3 at;
    float floor = 0;
    Spot home;
    double until = 0;
    int rescues = 0;
    char label[48] = "";
};

bool g_busy = false;
bool g_benchOn = false;  // a benchmark run is under way (gg_shots.inc): no teleports meanwhile
Request g_req;      // the one teleport in flight (g_busy guards it)
Watch g_watch;
Watch g_rescue;     // copied for the rescue job
std::vector<Spot> g_back;
constexpr size_t kBackMax = 10;

void pushBack(const Spot& s) {
    g_back.push_back(s);
    if (g_back.size() > kBackMax) g_back.erase(g_back.begin());
}

void goHome(const Entity& e, const Spot& home) {
    holdUntilLoaded(e, vec(home.x, home.y, home.z), kExactMinMs, kExactMaxMs, &home.heading);
    release(e);
}

void startWatch(const Entity& e, Vec3 at, float floor, const Spot& home, const char* label) {
    g_watch.on = true;
    g_watch.e = e;
    g_watch.at = at;
    g_watch.floor = floor;
    g_watch.home = home;
    g_watch.until = now() + kWatchSecs;
    g_watch.rescues = 0;
    snprintf(g_watch.label, sizeof g_watch.label, "%s", label);
}

// Worker fiber.
void KEROSENE_CALL teleportJob(void*) {
    const Request r = g_req;
    struct Done {
        ~Done() { g_busy = false; }
    } done;
    const Entity e = mover();
    if (!usable(e)) {
        notify("GG Extras: can't teleport right now");
        return;
    }
    const Spot home = spotOf(e);
    g_watch.on = false;
    const double start = now();

    if (r.mode == Mode::Raw) {  // straight there, no hold: Sky Drop
        place(e, vec(r.x, r.y, r.z));
        if (r.hasHeading) n::SET_ENTITY_HEADING(e, r.heading);
        if (r.remember) pushBack(home);
        notify("GG Extras: %s", r.label);
        return;
    }
    if (r.mode == Mode::Exact) {
        const Vec3 at = vec(r.x, r.y, r.z);
        const bool loaded = holdUntilLoaded(e, at, kExactMinMs, kExactMaxMs, r.hasHeading ? &r.heading : nullptr);
        release(e);
        logf(KEROSENE_LOG_INFO, "teleport %s: exact (%.1f, %.1f, %.1f), collision %s in %d ms", r.label, r.x, r.y, r.z,
             loaded ? "loaded" : "not confirmed", int((now() - start) * 1000.0));
        if (r.remember) pushBack(home);
        startWatch(e, at, r.z - 8.f, home, r.label);
        notify("GG Extras: teleported to %s", r.label);
        return;
    }

    const Landing L = findGround(e, r.x, r.y, r.z);
    if (!usable(e)) return;
    if (!L.ok) {
        logf(KEROSENE_LOG_WARNING, "teleport %s: no ground at (%.1f, %.1f) after %d ms: back where you were", r.label, r.x,
             r.y, L.ms);
        goHome(e, home);
        notify("GG Extras: %s didn't load (off the map?), so you're back where you were", r.label);
        return;
    }
    const float up = L.water && isPed(e) ? 0.5f : lift(e);
    const Vec3 at = vec(r.x, r.y, L.z + up);
    place(e, at);
    if (r.hasHeading) n::SET_ENTITY_HEADING(e, r.heading);
    release(e);
    logf(KEROSENE_LOG_INFO, "teleport %s: (%.1f, %.1f) ground %.1f%s in %d ms, put at %.1f", r.label, r.x, r.y, L.ground,
         L.water ? " (water)" : "", L.ms, at.z);
    if (r.remember) pushBack(home);
    startWatch(e, at, L.water ? std::min(L.ground, L.z) - 10.f : L.ground - 4.f, home, r.label);
    notify(L.water ? "GG Extras: teleported to %s (in the water)" : "GG Extras: teleported to %s", r.label);
}

bool go(const Request& r) {
    if (!finite3(r.x, r.y, r.z)) {
        notify("GG Extras: that spot isn't valid");
        return false;
    }
    if (g_busy) {
        notify("GG Extras: still teleporting");
        return false;
    }
    if (g_benchOn) {
        notify("GG Extras: a benchmark is running (Esc stops it)");
        return false;
    }
    g_req = r;
    g_busy = true;
    if (g_api->post_job(g_api->context, "GG Extras teleport", teleportJob, nullptr) != KEROSENE_OK) {
        g_busy = false;
        notify("GG Extras: Kerosene is busy, try again in a moment");
        return false;
    }
    return true;
}

Request request(Mode m, float x, float y, float z, const char* label) {
    Request r;
    r.mode = m;
    r.x = x;
    r.y = y;
    r.z = z;
    snprintf(r.label, sizeof r.label, "%s", label);
    return r;
}

// Worker fiber: sank through after a landing. Put back on top, held until the collision is in; the second time,
// back where the teleport started.
void KEROSENE_CALL rescueJob(void*) {
    struct Done {
        ~Done() { g_busy = false; }
    } done;
    Watch w = g_rescue;
    if (!usable(w.e)) return;
    if (w.rescues < 2) {
        holdUntilLoaded(w.e, w.at, 500, kExactMaxMs, nullptr);
        release(w.e);
        w.rescues += 1;
        w.until = now() + kWatchSecs;
        w.on = true;
        g_watch = w;
    } else {
        goHome(w.e, w.home);
        notify("GG Extras: the ground at %s wouldn't hold you, so you're back where you were", w.label);
    }
}

void watchTick() {
    if (!g_watch.on || g_busy) return;
    if (now() > g_watch.until || !usable(g_watch.e)) {
        g_watch.on = false;
        return;
    }
    const Vec3 p = n::GET_ENTITY_COORDS(g_watch.e);
    if (p.z >= g_watch.floor) return;
    logf(KEROSENE_LOG_WARNING, "teleport %s: sank to z %.1f (floor %.1f)", g_watch.label, p.z, g_watch.floor);
    g_rescue = g_watch;
    g_watch.on = false;
    g_busy = true;
    if (g_api->post_job(g_api->context, "GG Extras landing", rescueJob, nullptr) != KEROSENE_OK) g_busy = false;
}

// ---- features -------------------------------------------------------------------------------------------------
KeroItem g_autoItem = 0;
bool g_autoWp = false;
bool g_wpSeen = false;          // a waypoint was there last tick
float g_wpX = 0, g_wpY = 0;     // the waypoint already dealt with
bool g_wpPending = false;
int g_wpPendingAt = 0;          // game timer when the new waypoint was first seen
float g_wpPx = 0, g_wpPy = 0, g_wpPz = 0;

int g_blinkMeters = 25;
int g_skyMeters = 300;
int g_blinkKey = 0;             // index into kKeys
std::atomic<bool> g_blinkPressed{false};  // set on ViceHook's keyboard thread, taken in the tick
std::atomic<double> g_blinkAt{0.0};       // when it was pressed (now())
double g_ggOpenSeen = -1.0;               // the last tick a GG menu (F9, F11) was open
bool g_kbRegistered = false;

bool g_aliveSeen = false;
bool g_wasDead = false;
Spot g_lastAlive;
double g_lastAliveAt = 0;
bool g_haveDeath = false;
Spot g_deathSpot;

// No F2 (larp's performance panel) and no F9 (GG Mod): larp takes those keys from the game.
const char* const kKeyNames[] = {"Off", "F1", "Num 8", "Page Up", "Page Down", "Num 0", "Num 5"};
const DWORD kKeys[] = {0, VK_F1, VK_NUMPAD8, VK_PRIOR, VK_NEXT, VK_NUMPAD0, VK_NUMPAD5};
constexpr uint32_t kKeyCount = sizeof(kKeys) / sizeof(kKeys[0]);

bool waypoint(float* x, float* y, float* z) {
    if (!n::IS_WAYPOINT_ACTIVE()) return false;
    const Vec3 w = n::GET_WAYPOINT_COORDS();
    if (!finite3(w.x, w.y, w.z)) return false;
    *x = w.x;
    *y = w.y;
    *z = w.z;
    return true;
}
bool sameSpot(float ax, float ay, float bx, float by) { return std::fabs(ax - bx) < 3.f && std::fabs(ay - by) < 3.f; }

// The waypoint on the map now counts as dealt with (turning Auto on, or after any teleport to it).
void markWaypointSeen() {
    float x, y, z;
    g_wpPending = false;
    if (waypoint(&x, &y, &z)) {
        g_wpSeen = true;
        g_wpX = x;
        g_wpY = y;
    }
}

// A new waypoint is taken once the game clock has moved on 0.6 s past it: the map is closed and the world runs, so
// the ground can stream in.
void autoWaypointTick() {
    if (!g_autoWp) return;
    float x, y, z;
    if (!waypoint(&x, &y, &z)) {
        g_wpSeen = g_wpPending = false;
        return;
    }
    if (g_wpSeen && sameSpot(x, y, g_wpX, g_wpY)) return;
    if (!g_wpPending || !sameSpot(x, y, g_wpPx, g_wpPy)) {
        g_wpPending = true;
        g_wpPendingAt = n::GET_GAME_TIMER();
        g_wpPx = x;
        g_wpPy = y;
        g_wpPz = z;
        return;
    }
    if (g_busy || n::GET_GAME_TIMER() - g_wpPendingAt < 600) return;
    g_wpPending = false;
    g_wpSeen = true;
    g_wpX = x;
    g_wpY = y;
    go(request(Mode::Ground, x, y, g_wpPz, "the waypoint"));
}

void deathTick() {
    const Entity p = me();
    if (!exists(p)) return;
    const bool dead = n::IS_ENTITY_DEAD(p);
    if (!dead) {
        if (now() - g_lastAliveAt >= 0.5) {
            g_lastAlive = spotOf(p);
            g_lastAliveAt = now();
            g_aliveSeen = finite3(g_lastAlive.x, g_lastAlive.y, g_lastAlive.z);
        }
    } else if (!g_wasDead && g_aliveSeen) {
        g_deathSpot = g_lastAlive;
        g_haveDeath = true;
        logf(KEROSENE_LOG_INFO, "death spot (%.1f, %.1f, %.1f)", g_deathSpot.x, g_deathSpot.y, g_deathSpot.z);
    }
    g_wasDead = dead;
}

void blink() {
    const Entity e = mover();
    if (!usable(e)) return notify("GG Extras: can't blink right now");
    const Vec3 at = n::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(e, vec(0.f, float(g_blinkMeters), 0.f));
    char label[48];
    snprintf(label, sizeof label, "%d m ahead", g_blinkMeters);
    Request r = request(Mode::Ground, at.x, at.y, at.z, label);
    r.hasHeading = true;
    r.heading = n::GET_ENTITY_HEADING(e);
    go(r);
}

void shotsKey(DWORD key, bool wasDown, bool isUp);  // gg_shots.inc
bool worldHeld();
void shotsTick();
void shotsAllOff();
void shotsRows();
void shotsMenus(KeroMenu main);
void shotsInit();

void KEROSENE_CALL onKey(DWORD key, WORD, BYTE, BOOL, BOOL, BOOL wasDownBefore, BOOL isUpNow) {
    shotsKey(key, wasDownBefore != FALSE, isUpNow != FALSE);
    if (g_blinkKey > 0 && key == kKeys[g_blinkKey] && !wasDownBefore && !isUpNow) {
        g_blinkAt.store(now());
        g_blinkPressed.store(true);
    }
}

// ---- menu callbacks ---------------------------------------------------------------------------------------------
void mirrorAutoToGg(bool on);

void KEROSENE_CALL onAuto(void*, int32_t v) {
    g_autoWp = v != 0;
    if (g_autoWp) markWaypointSeen();  // a waypoint already on the map doesn't throw you there
    mirrorAutoToGg(g_autoWp);
}
void KEROSENE_CALL onBlink(void*) { blink(); }
void KEROSENE_CALL onBlinkMeters(void*, int32_t v) { g_blinkMeters = v; }
void KEROSENE_CALL onBlinkKey(void*, int32_t v) { g_blinkKey = (v >= 0 && uint32_t(v) < kKeyCount) ? v : 0; }
void KEROSENE_CALL onSkyMeters(void*, int32_t v) { g_skyMeters = v; }

void KEROSENE_CALL onSky(void*) {
    const Entity e = mover();
    if (!usable(e)) return notify("GG Extras: can't do that right now");
    const Spot s = spotOf(e);
    char label[48];
    snprintf(label, sizeof label, "%d m up", g_skyMeters);
    go(request(Mode::Raw, s.x, s.y, s.z + float(g_skyMeters), label));
}

void KEROSENE_CALL onDrop(void*) {
    const Entity e = mover();
    if (!usable(e)) return notify("GG Extras: can't do that right now");
    const Spot s = spotOf(e);
    Request r = request(Mode::Ground, s.x, s.y, s.z, "the ground below");
    r.hasHeading = true;
    r.heading = s.heading;
    go(r);
}

void KEROSENE_CALL onDeathSpot(void*) {
    if (!g_haveDeath) return notify("GG Extras: no death spot yet this session");
    Request r = request(Mode::Ground, g_deathSpot.x, g_deathSpot.y, g_deathSpot.z, "where you died");
    r.hasHeading = true;
    r.heading = g_deathSpot.heading;
    go(r);
}

void KEROSENE_CALL onLastVehicle(void*) {
    const Entity p = me();
    if (!usable(p)) return notify("GG Extras: can't do that right now");
    const Entity v = n::GET_PLAYERS_LAST_VEHICLE();
    if (!usable(v)) return notify("GG Extras: no last vehicle (or it's gone)");
    if (vehicleOf(p) == v) return notify("GG Extras: you're already in it");
    if (g_busy) return notify("GG Extras: still teleporting");
    for (int seat = -1; seat < 3; ++seat) {
        if (!n::IS_VEHICLE_SEAT_FREE(v, seat)) continue;
        pushBack(spotOf(p));
        n::SET_PED_INTO_VEHICLE(p, v, seat);
        return notify(seat == -1 ? "GG Extras: in your last vehicle" : "GG Extras: in your last vehicle (passenger seat)");
    }
    // Every seat taken: land beside it instead.
    const Vec3 at = n::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(v, vec(-2.5f, 0.f, 0.f));
    go(request(Mode::Ground, at.x, at.y, at.z, "your last vehicle"));
}

void KEROSENE_CALL onGoBack(void*) {
    if (g_back.empty()) return notify("GG Extras: nothing to go back to");
    if (g_busy) return notify("GG Extras: still teleporting");
    const Spot s = g_back.back();
    g_back.pop_back();
    Request r = request(Mode::Exact, s.x, s.y, s.z, "where you were");
    r.hasHeading = true;
    r.heading = s.heading;
    r.remember = false;
    if (!go(r)) g_back.push_back(s);
}

void KEROSENE_CALL infoBack(void*, char* out, uint32_t cap) {
    if (g_back.empty()) snprintf(out, cap, "empty");
    else snprintf(out, cap, "%u saved", unsigned(g_back.size()));
}
void KEROSENE_CALL infoDeath(void*, char* out, uint32_t cap) {
    if (!g_haveDeath) snprintf(out, cap, "none yet");
    else snprintf(out, cap, "%.0f, %.0f", g_deathSpot.x, g_deathSpot.y);
}

void KEROSENE_CALL onSkipMission(void*) {
    notify("N/A here: the Mission Skipper addon does it (launcher > Mods). To skip only the drive, put a waypoint on the "
           "objective with Auto Teleport on.");
}
void KEROSENE_CALL onUnlockMissions(void*) {
    notify("N/A: mission progress lives in the game's story scripts, and no native unlocks it. Editing it blind could break "
           "your save, so GG Extras doesn't try.");
}
void KEROSENE_CALL onForceSave(void*) {
    notify("N/A: no confirmed save trigger yet. The LarpCity launcher backs up your saves before every start (Tools > Save "
           "backups).");
}

// ---- GG Mod (F9) ----------------------------------------------------------------------------------------------
// The rows of larp's GG Mod menu. Its callbacks run on larp's own "gg-mods" thread, where ViceHook refuses natives, so
// they only store what was asked (atomics, one bit per button); Kerosene's script tick (ggTick) does it. A switch left
// on is applied again: every frame for what the game resets each frame, every 0.5 s for what its scripts set back now
// and then. The features, natives and timings follow ViceHook's sample menu (sdk/vicehook/menu, MIT).
//
// The .asi stays loaded for the whole run (keepLoaded: ViceHook's reload would unload it), so larp may keep the callbacks. While
// GG Extras is switched off in Kerosene the rows only say so.
enum Flag : int {
    kGod, kNeverWanted, kPoliceIgnore, kEveryoneIgnore, kNoRagdoll, kInvisible, kStamina, kFastRun, kSuperJump,
    kInfAmmo, kVehGod, kAutoRepair, kSeatbelt, kFlee, kFreezeClock, kClockSync, kHoldWeather, kNoCops,
    kAutoWaypoint,
    kAimSlow, kAimPull, kRecoil, kSway, kHardFalls, kCarDamage,  // realism.inl
    kFlagCount
};
enum Pick : int { kRunRate, kWanted, kLoadout, kPower, kTimeScale, kGravity, kWeather, kTraffic, kPeds, kRegen, kPickCount };
enum Slide : int { sAimSlow, sAimPull, sAimCone, sAimRange, sRecoil, kSlideCount };  // realism.inl
enum Cmd : int {
    cHeal, cClearWanted, cSetWanted, cLaunch, cGiveWeapons, cPutBackWeapons,
    cRepair, cFixTyres, cBoost, cStop, cFlip, cEngineOn, cNearestVehicle,
    cWaypoint, cBlink, cSky, cDrop, cDeathSpot, cLastVehicle, cSaveSpot, cSavedSpot, cGoBack,
    cHourUp, cHourDown, cMorning, cNoon, cEvening, cMidnight, cApplyWeather, cNormalWeather, cClearArea,
    cSkipMission, cUnlockMissions, cForceSave, cResumeYes, cResumeNo,
    kCmdCount
};
static_assert(kCmdCount <= 64, "one bit per button");

const float kRates[] = {1.25f, 1.5f, 2.0f, 2.5f, 3.0f};
const char* const kRateNames[] = {"x1.25", "x1.5", "x2", "x2.5", "x3"};
const char* const kWantedNames[] = {"0", "1", "2", "3", "4", "5"};
// The weapon sets: Kerosene's own presets (Weapons > Loadouts, its weapons.cpp), given through its Loadouts path by the
// LarpCity bridge (larp_bridge.h). The game's weapon collections (GIVE_WEAPON_COLLECTION_TO_PED) give the story
// characters nothing, so without the bridge there is no weapon set row.
struct WeaponSet {
    const char* name;
    uint32_t w[6];  // 0: none
};
const WeaponSet kSets[] = {
    {"Assault", {0x5DD5E66Du /*Kozlov KZ-59*/, 0x298D4E30u /*Duke 556*/, 0x5875B5DCu /*Klose K17*/,
                 0xA96D4140u /*Scorpio Akulus*/, 0x4969611Cu /*Combat Knife*/, 0xC24E18BFu /*Frag Grenade*/}},
    {"Close Quarters", {0x2E40179Cu /*Girardi AZ1200*/, 0x9B877501u /*Vom Feuer VF5*/, 0x5875B5DCu /*Klose K17*/,
                        0xED6E6008u /*Machete*/, 0x517AB3F0u /*Molotov*/, 0}},
    {"Marksman", {0xF6F083A9u /*Fairview FF-50*/, 0xACBF3E81u /*Hillinger M306*/, 0x5875B5DCu /*Klose K17*/,
                  0xA96D4140u /*Scorpio Akulus*/, 0x6B992EEEu /*Hunting Knife*/, 0x82ACE2D4u /*Flash Grenade*/}},
    {"Heavy", {0xD1882243u /*AdB M350 Combat MG*/, 0x1FEF3CBDu /*Hauners H-AT RPG*/, 0x5875B5DCu /*Klose K17*/,
               0x40C2BFB8u /*Wortham WCR1*/, 0x027DF103u /*Sledgehammer*/, 0x25EAE03Cu /*Sticky Bomb*/}},
};
const char* const kLoadoutNames[] = {"Assault", "Close Quarters", "Marksman", "Heavy"};
const float kPowers[] = {1.f, 2.f, 5.f, 10.f, 25.f, 50.f};
const char* const kPowerNames[] = {"Normal", "x2", "x5", "x10", "x25", "x50"};
const float kScales[] = {1.0f, 0.75f, 0.5f, 0.25f};
const char* const kScaleNames[] = {"Normal", "x0.75", "x0.5", "x0.25"};
const char* const kGravityNames[] = {"Normal", "Low", "Very low", "None"};
const char* const kWeathers[] = {"sunny", "am_clear", "highpressure", "am_mixed", "fog", "am_fog", "am_heavyrain",
                                 "am_thunder_storm", "am_thunder_lightning_au", "am_tropical_storm", "hurricane"};
const char* const kWeatherNames[] = {"Sunny", "Clear", "High pressure", "Mixed", "Fog", "Heavy fog", "Heavy rain",
                                     "Thunderstorm", "Lightning", "Tropical storm", "Hurricane"};
const float kDensity[] = {0.f, 0.25f, 0.5f, 0.75f, 1.f, 1.5f, 2.f};
const char* const kDensityNames[] = {"None", "x0.25", "x0.5", "x0.75", "Normal", "x1.5", "x2"};
constexpr int kDensityNormal = 4;
const char* const kRegenNames[] = {"Normal", "Half", "None"};
// The aim assist's slowdown and pull strengths, its cone in degrees and its range in metres (ggfeel::aimTune holds
// them to their sliders' ranges), and the recoil amount.
const float kSlideDefault[kSlideCount] = {ggfeel::kTuneStrengthDefault, ggfeel::kTuneStrengthDefault, ggfeel::kTuneConeDefault,
                                          ggfeel::kTuneReachDefault, 1.f};
template <typename T, size_t N>
constexpr int count(const T (&)[N]) { return int(N); }
static_assert(sizeof(kSets) / sizeof(kSets[0]) == sizeof(kLoadoutNames) / sizeof(kLoadoutNames[0]), "a name per set");
const int kPickSize[kPickCount] = {count(kRates), count(kWantedNames), count(kLoadoutNames), count(kPowers),
                                     count(kScales), count(kGravityNames), count(kWeathers), count(kDensity),
                                     count(kDensity), count(kRegenNames)};
const int kPickDefault[kPickCount] = {2, 0, 0, 0, 0, 0, 0, kDensityNormal, kDensityNormal, 0};

std::atomic<bool> g_live{false};         // GG Extras is on in Kerosene (its tick runs)
std::atomic<bool> g_want[kFlagCount];    // the F9 switches, as larp last called back
std::atomic<int> g_pick[kPickCount];     // the F9 choices
std::atomic<uint64_t> g_cmds{0};         // F9 buttons pressed, not yet run
bool g_on[kFlagCount];                   // what the tick has applied
int g_picked[kPickCount];
int32_t g_mod = -1;
int32_t g_flagCtl[kFlagCount];
int32_t g_pickCtl[kPickCount];
std::atomic<float> g_slide[kSlideCount];  // the F9 sliders
int32_t g_slideCtl[kSlideCount];
double g_tickDt = 0.0;                   // the length of the frame Kerosene's tick is on, as it says it
bool g_feelOn = false;                   // any switch of realism.inl is on: the one check its tick costs when none is
bool g_ggAuto = false;                   // the F9 Auto Teleport switch as the tick last saw it
int g_savedWanted = -1;
bool g_jumped = false;
double g_lastSlow = 0;
Entity g_godCar;                         // the vehicle Indestructible was put on
KeroLarpBridgeV1 g_bridge{};             // the LarpCity bridge, when this Kerosene has it
bool g_haveBridge = false;
const char* g_whyNearest = nullptr;      // why Into the nearest vehicle can't work here (null: it can)
WeaponNotes g_notes;                     // what each character carried before the first weapon set
bool g_haveSpot = false;
Spot g_spot;

void* tag(int i) { return reinterpret_cast<void*>(intptr_t(i)); }
int untag(void* u) { return int(reinterpret_cast<intptr_t>(u)); }

void offNotice() {
    if (g_gg) g_gg->notify("GG Extras is switched off in Kerosene (F3 > Addons): switch it on to use this");
}
void onGgFlag(int32_t v, void* u) {
    const int f = untag(u);
    if (f >= 0 && f < kFlagCount) g_want[f].store(v != 0);
    if (v && !g_live.load()) offNotice();
}
void onGgPick(int32_t v, void* u) {
    const int k = untag(u);
    if (k >= 0 && k < kPickCount) g_pick[k].store(v);
}
void onGgButton(void* u) {
    const int c = untag(u);
    if (!g_live.load()) return offNotice();
    if (c >= 0 && c < kCmdCount) g_cmds.fetch_or(uint64_t(1) << c);
}
void onGgSlide(float v, void* u) {
    const int s = untag(u);
    if (s >= 0 && s < kSlideCount && std::isfinite(v)) g_slide[s].store(v);
}
int picked(int k) {
    const int v = g_pick[k].load();
    return v >= 0 && v < kPickSize[k] ? v : kPickDefault[k];
}

// The F3 Auto Teleport switch changed: show it in F9 too.
void mirrorAutoToGg(bool on) {
    if (!g_gg || g_flagCtl[kAutoWaypoint] < 0) return;
    g_ggAuto = on;
    g_want[kAutoWaypoint].store(on);
    g_gg->set_value(g_flagCtl[kAutoWaypoint], on ? 1.f : 0.f);
}
// The F9 one changed: act on it and show it in F3.
void syncAutoFromGg() {
    const bool w = g_want[kAutoWaypoint].load();
    if (w == g_ggAuto) return;
    g_ggAuto = w;
    if (w == g_autoWp) return;
    g_autoWp = w;
    if (w) markWaypointSeen();
    else g_wpPending = false;
    if (g_autoItem) g_api->item_set_toggle(g_api->context, g_autoItem, w ? 1 : 0);
}

// "Turn Everything Off" in Kerosene: the F9 switches go off too (the tick then undoes them), and the choices that keep
// changing the game go back to normal.
void ggAllOff() {
    if (!g_gg || g_mod < 0) return;
    for (int f = 0; f < kFlagCount; ++f) {
        g_want[f].store(false);
        if (g_flagCtl[f] >= 0) g_gg->set_value(g_flagCtl[f], 0.f);
    }
    for (int k : {kPower, kTimeScale, kGravity, kTraffic, kPeds, kRegen}) {
        g_pick[k].store(kPickDefault[k]);
        if (g_pickCtl[k] >= 0) g_gg->set_value(g_pickCtl[k], float(kPickDefault[k]));
    }
}

void launch(const Entity& e, float forward, float up) {  // no velocity getter: the direction comes from the heading
    const Vec3 f = n::GET_ENTITY_FORWARD_VECTOR(e);
    n::SET_ENTITY_VELOCITY(e, vec(f.x * forward, f.y * forward, up));
}
void heal(const Entity& p) {
    n::SET_ENTITY_HEALTH(p, n::GET_ENTITY_MAX_HEALTH(p));
    for (int i = 0; i < 6; ++i) {  // the six per-ped vitals
        const float max = n::VI_GET_PED_VITAL_MAX(p, i);
        if (max > 0.f && std::isfinite(max)) n::VI_SET_PED_VITAL(p, max, i);
    }
}
void repairCar(const Entity& v) {
    n::SET_VEHICLE_FIXED(v);
    n::SET_VEHICLE_ENGINE_HEALTH(v, 1000.f);
    n::SET_VEHICLE_BODY_HEALTH(v, 1000.f);
    n::SET_VEHICLE_PETROL_TANK_HEALTH(v, 1000.f);
    n::SET_VEHICLE_DIRT_LEVEL(v, 0.f);
}
void carGod(const Entity& v, bool on) {
    n::SET_ENTITY_INVINCIBLE(v, on);
    n::SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED(v, !on);
    n::SET_VEHICLE_TYRES_CAN_BURST(v, !on);
}
void carGodOff() {
    if (exists(g_godCar)) carGod(g_godCar, false);
    g_godCar = Entity{};
}
void setWeather(int i) { n::SET_WEATHER_TYPE(n::joaat(kWeathers[i])); }
void setClock(int h, int m) {
    n::SET_CLOCK_TIME(h, m, 0);
    notify("GG Extras: time %02d:%02d", h, m);
}
// Into a free seat of v, the driver's first. False when every seat is taken.
bool enterSeat(const Entity& p, const Entity& v) {
    for (int seat = -1; seat < 3; ++seat) {
        if (!n::IS_VEHICLE_SEAT_FREE(v, seat)) continue;
        pushBack(spotOf(p));
        n::SET_PED_INTO_VEHICLE(p, v, seat);
        return true;
    }
    return false;
}

void feelSwitched(int f, bool on, const Entity& p);  // realism.inl
void feelRegen(int v);
void feelAny();
void feelTick(const Entity& p);
void feelWeaponRows();
void feelRealismRows();

// A switch went on or off: what it starts with, and what turning it off undoes.
void switched(int f, bool on, const Entity& p) {
    switch (f) {
    case kGod:
        if (!on) {
            n::SET_ENTITY_INVINCIBLE(p, false);
            n::SET_ENTITY_CAN_BE_DAMAGED(p, true);
        }
        break;
    case kNeverWanted:
        if (on) {
            g_savedWanted = n::GET_MAX_WANTED_LEVEL();
            n::SET_MAX_WANTED_LEVEL(0);
            n::CLEAR_PLAYER_WANTED_LEVEL(p);
        } else {
            n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, false);
            n::SET_MAX_WANTED_LEVEL(g_savedWanted > 0 ? g_savedWanted : 5);
        }
        break;
    case kPoliceIgnore: if (!on) n::SET_POLICE_IGNORE_PLAYER(p, false); break;
    case kEveryoneIgnore: if (!on) n::SET_EVERYONE_IGNORE_PLAYER(p, false); break;
    case kNoRagdoll: if (!on) n::SET_PED_CAN_RAGDOLL(p, true); break;
    case kInvisible: if (!on) n::SET_ENTITY_VISIBLE(p, true); break;
    case kFastRun: if (!on) n::SET_PED_MOVE_RATE_OVERRIDE(p, 1.0f); break;
    case kInfAmmo: if (!on) n::SET_PED_INFINITE_AMMO_CLIP(p, false); break;
    case kSeatbelt: if (!on) n::SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE(p, 0); break;
    case kVehGod: if (!on) carGodOff(); break;
    case kFreezeClock: n::PAUSE_CLOCK(on); break;
    case kHoldWeather: if (on) setWeather(picked(kWeather)); break;
    case kNoCops: if (!on) n::SET_CREATE_RANDOM_COPS(true); break;
    case kSuperJump: g_jumped = false; break;
    default: feelSwitched(f, on, p); break;
    }
}

// A choice changed.
void chose(int k, int v, const Entity& p) {
    switch (k) {
    case kTimeScale: if (v == 0) n::SET_TIME_SCALE(1.0f); break;
    case kGravity: n::SET_GRAVITY_LEVEL(v); break;
    case kPower:
        if (v == 0) {
            const Entity car = vehicleOf(p);
            if (car.valid()) n::SET_VEHICLE_CHEAT_POWER_INCREASE(car, 1.0f);
        }
        break;
    case kWeather: if (g_on[kHoldWeather]) setWeather(v); break;
    case kRegen: feelRegen(v); break;
    default: break;
    }
}

// GG Extras switched off in Kerosene, or Kerosene unloading: no tick runs after this to undo the F9 switches and the
// choices that keep changing the game, so they are undone here (Kerosene calls shutdown on its UI fiber, where natives
// run). The F9 rows keep their values: switched on again, GG Extras takes them up from those.
void ggUndoAll() {
    const Entity p = me();
    for (int f = 0; f < kFlagCount; ++f) {
        if (g_on[f]) switched(f, false, p);
        g_on[f] = false;
    }
    for (int k : {kPower, kTimeScale, kGravity, kRegen}) {
        const bool changed = g_picked[k] != kPickDefault[k];
        g_picked[k] = kPickDefault[k];
        if (changed) chose(k, kPickDefault[k], p);
    }
    feelAny();
}

void everyFrame(const Entity& p) {
    if (g_on[kFastRun]) n::SET_PED_MOVE_RATE_OVERRIDE(p, kRates[g_picked[kRunRate]]);
    if (g_picked[kTraffic] != kDensityNormal) {
        const float d = kDensity[g_picked[kTraffic]];
        n::SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(d);
        n::SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(d);
        n::SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(d);
    }
    if (g_picked[kPeds] != kDensityNormal) {
        const float d = kDensity[g_picked[kPeds]];
        n::SET_PED_DENSITY_MULTIPLIER_THIS_FRAME(d);
        n::SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME(d);
    }
    if (g_picked[kTimeScale] != 0 && !worldHeld()) n::SET_TIME_SCALE(kScales[g_picked[kTimeScale]]);
    if (g_on[kNeverWanted]) {
        n::CLEAR_PLAYER_WANTED_LEVEL(p);
        n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, true);
    }
    if (g_on[kFlee]) n::SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME(p);
    if (g_on[kSuperJump]) {
        const bool jumping = n::IS_PED_JUMPING(p);
        if (jumping && !g_jumped) launch(p, 8.f, 16.f);
        g_jumped = jumping;
    }
    if (g_picked[kPower] != 0) {
        const Entity car = vehicleOf(p);
        if (car.valid()) n::SET_VEHICLE_CHEAT_POWER_INCREASE(car, kPowers[g_picked[kPower]]);
    }
    if (g_feelOn) feelTick(p);
}

void everyHalfSecond(const Entity& p) {
    if (g_on[kGod]) {
        n::SET_ENTITY_INVINCIBLE(p, true);
        n::SET_ENTITY_CAN_BE_DAMAGED(p, false);
    }
    if (g_on[kNeverWanted]) n::SET_MAX_WANTED_LEVEL(0);
    if (g_on[kPoliceIgnore]) n::SET_POLICE_IGNORE_PLAYER(p, true);
    if (g_on[kEveryoneIgnore]) n::SET_EVERYONE_IGNORE_PLAYER(p, true);
    if (g_on[kNoRagdoll]) n::SET_PED_CAN_RAGDOLL(p, false);
    if (g_on[kInvisible]) n::SET_ENTITY_VISIBLE(p, false);
    if (g_on[kStamina]) n::RESTORE_PED_STAMINA(p, 100.f);
    if (g_on[kInfAmmo]) n::SET_PED_INFINITE_AMMO_CLIP(p, true);
    if (g_on[kSeatbelt]) n::SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE(p, 1);
    const Entity car = vehicleOf(p);
    if (g_on[kVehGod]) {
        if (car != g_godCar) carGodOff();  // left it, or changed vehicle: the old one can be hurt again
        if (car.valid()) {
            carGod(car, true);
            g_godCar = car;
        }
    }
    if (g_on[kAutoRepair] && car.valid()) repairCar(car);
    if (worldHeld()) {  // photo mode or a benchmark holds the clock and the weather
        if (g_on[kNoCops]) n::SET_CREATE_RANDOM_COPS(false);
        return;
    }
    if (g_on[kFreezeClock]) n::PAUSE_CLOCK(true);
    if (g_on[kClockSync]) {
        SYSTEMTIME t;
        GetLocalTime(&t);
        n::SET_CLOCK_TIME(t.wHour, t.wMinute, t.wSecond);
    }
    if (g_on[kHoldWeather]) setWeather(g_picked[kWeather]);
    if (g_on[kNoCops]) n::SET_CREATE_RANDOM_COPS(false);
}

namespace resume {
void answer(bool yes);
}

// Kerosene's answer when it didn't take a request.
const char* refused(int32_t r) {
    if (r == KEROSENE_QUEUE_FULL) return "Kerosene is busy, try again in a moment";
    if (r == KEROSENE_NOT_ACTIVE) return "Kerosene isn't ready for that now";
    return "Kerosene refused it";
}
// The weapon set chosen, through Kerosene's Loadouts path: what you carry of those kinds is swapped, nothing dropped.
// What you carried before the first set is noted once, for Put back my weapons.
void giveSet(const Entity& p) {
    if (!g_haveBridge) return;  // no row without the bridge
    if (!usable(p) || !inPlay()) return notify("GG Extras: wait until you can play");
    const WeaponSet& set = kSets[g_picked[kLoadout]];
    const uint64_t who = n::GET_ENTITY_MODEL(p);
    WeaponNotes::Note* note = g_notes.of(who);
    const bool tookNote = !note;
    if (tookNote) {
        note = who ? g_notes.free() : nullptr;
        if (!note) return notify("GG Extras: can't note what you carry, so your weapons are left alone");
        uint32_t got = 0;
        const int32_t r = g_bridge.carried_weapons(note->w, larpbridge::kMaxLoadout, &got);
        if (r != KEROSENE_OK) return notify("GG Extras: %s", refused(r));
        note->n = std::min<uint32_t>(got, larpbridge::kMaxLoadout);
        note->who = who;
    }
    uint32_t w[6];
    uint32_t k = 0;
    for (const uint32_t h : set.w)
        if (h) w[k++] = h;
    const int32_t r = g_bridge.apply_loadout(w, k, set.name);
    if (r == KEROSENE_OK) return;  // Kerosene says what it gave
    if (tookNote) WeaponNotes::forget(note);  // nothing changed: nothing to put back
    notify("GG Extras: %s", refused(r));
}
void putBackWeapons(const Entity& p) {
    if (!g_haveBridge) return;
    if (!g_notes.any()) return notify("GG Extras: nothing to put back");
    if (!usable(p) || !inPlay()) return notify("GG Extras: wait until you can play");
    WeaponNotes::Note* note = g_notes.of(n::GET_ENTITY_MODEL(p));
    if (!note) return notify("GG Extras: nothing to put back here: the weapons kept are another character's");
    if (!note->n) {
        WeaponNotes::forget(note);
        return notify("GG Extras: you carried nothing before: nothing to put back");
    }
    const int32_t r = g_bridge.apply_loadout(note->w, note->n, "Your weapons");
    if (r != KEROSENE_OK) return notify("GG Extras: %s", refused(r));
    WeaponNotes::forget(note);
}

void button(int c, const Entity& p) {
    const Entity car = vehicleOf(p);
    const bool needsCar = c >= cRepair && c <= cEngineOn;
    if (needsCar && !usable(car)) return notify("GG Extras: get in a vehicle first");
    switch (c) {
    case cHeal: heal(p); return notify("GG Extras: healed");
    case cClearWanted: n::CLEAR_PLAYER_WANTED_LEVEL(p); return notify("GG Extras: wanted level cleared");
    case cSetWanted: {
        n::CLEAR_PLAYER_WANTED_LEVEL(p);
        const int level = g_picked[kWanted];
        if (level > 0) n::VI_RAISE_PLAYER_WANTED_LEVEL(p, level);
        return notify("GG Extras: wanted level %d", n::GET_PLAYER_WANTED_LEVEL(p));
    }
    case cLaunch: return launch(mover(), 6.f, 22.f);
    case cGiveWeapons: return giveSet(p);
    case cPutBackWeapons: return putBackWeapons(p);
    case cRepair: repairCar(car); return notify("GG Extras: vehicle repaired");
    case cFixTyres:
        for (int t = 0; t < 8; ++t) n::SET_VEHICLE_TYRE_FIXED(car, t);
        return notify("GG Extras: tyres fixed");
    case cBoost: return n::SET_VEHICLE_FORWARD_SPEED(car, n::GET_ENTITY_SPEED(car) + 15.f);
    case cStop: return n::SET_VEHICLE_FORWARD_SPEED(car, 0.f);
    case cFlip: {
        const Vec3 r = n::GET_ENTITY_ROTATION(car, 2);
        return n::SET_ENTITY_ROTATION(car, vec(0.f, 0.f, r.z), 2);
    }
    case cEngineOn: return n::SET_VEHICLE_ENGINE_ON(car, true);
    case cNearestVehicle: {
        if (g_whyNearest) return notify("GG Extras: %s", g_whyNearest);
        if (!usable(p) || !inPlay()) return notify("GG Extras: wait until you can play");
        if (car.valid()) return notify("GG Extras: you're already in one");
        const Entity closest = nearestVehicle(p, 50.f);
        if (!closest.valid()) return notify("GG Extras: no vehicle within 50 m");
        if (!enterSeat(p, closest)) return notify("GG Extras: every seat of the nearest vehicle is taken");
        return;
    }
    case cWaypoint: {
        float x, y, z;
        if (!waypoint(&x, &y, &z)) return notify("GG Extras: put a waypoint on the map first");
        markWaypointSeen();
        go(request(Mode::Ground, x, y, z, "the waypoint"));
        return;
    }
    case cBlink: return blink();
    case cSky: return onSky(nullptr);
    case cDrop: return onDrop(nullptr);
    case cDeathSpot: return onDeathSpot(nullptr);
    case cLastVehicle: return onLastVehicle(nullptr);
    case cSaveSpot:
        g_spot = spotOf(mover());
        g_haveSpot = finite3(g_spot.x, g_spot.y, g_spot.z);
        return notify(g_haveSpot ? "GG Extras: spot saved" : "GG Extras: can't save this spot");
    case cSavedSpot: {
        if (!g_haveSpot) return notify("GG Extras: save a spot first");
        Request r = request(Mode::Exact, g_spot.x, g_spot.y, g_spot.z, "your saved spot");
        r.hasHeading = true;
        r.heading = g_spot.heading;
        go(r);
        return;
    }
    case cGoBack: return onGoBack(nullptr);
    case cHourUp:
    case cHourDown: {
        const int h = ((n::GET_CLOCK_HOURS() + (c == cHourUp ? 1 : -1)) % 24 + 24) % 24;
        return setClock(h, n::GET_CLOCK_MINUTES());
    }
    case cMorning: return setClock(7, 0);
    case cNoon: return setClock(12, 0);
    case cEvening: return setClock(19, 0);
    case cMidnight: return setClock(0, 0);
    case cApplyWeather:
        setWeather(g_picked[kWeather]);
        return notify("GG Extras: weather %s", kWeatherNames[g_picked[kWeather]]);
    case cNormalWeather:
        g_want[kHoldWeather].store(false);
        g_on[kHoldWeather] = false;
        if (g_flagCtl[kHoldWeather] >= 0) g_gg->set_value(g_flagCtl[kHoldWeather], 0.f);
        n::CLEAR_WEATHER_TYPE_PERSIST();
        return notify("GG Extras: weather back to normal");
    case cClearArea: n::CLEAR_AREA(n::GET_ENTITY_COORDS(p), 50.f); return notify("GG Extras: cleared 50 m around you");
    case cSkipMission: return onSkipMission(nullptr);
    case cUnlockMissions: return onUnlockMissions(nullptr);
    case cForceSave: return onForceSave(nullptr);
    case cResumeYes: return resume::answer(true);
    case cResumeNo: return resume::answer(false);
    default: return;
    }
}

// Script tick: act on what was asked in F9.
void ggTick() {
    if (!g_gg || g_mod < 0) return;
    syncAutoFromGg();
    const Entity p = me();
    if (!exists(p)) return;  // loading: keep everything for when the player is back
    for (int f = 0; f < kFlagCount; ++f) {
        if (f == kAutoWaypoint) continue;
        const bool w = g_want[f].load();
        if (w == g_on[f]) continue;
        g_on[f] = w;
        switched(f, w, p);
    }
    for (int k = 0; k < kPickCount; ++k) {
        const int v = picked(k);
        if (v == g_picked[k]) continue;
        g_picked[k] = v;
        chose(k, v, p);
    }
    if (const uint64_t bits = g_cmds.exchange(0)) {
        g_sayInGg = true;
        for (int c = 0; c < kCmdCount; ++c)
            if (bits & (uint64_t(1) << c)) button(c, p);
        g_sayInGg = false;
    }
    everyFrame(p);
    if (now() - g_lastSlow >= 0.5) {
        g_lastSlow = now();
        everyHalfSecond(p);
    }
}

#include "shared_files.inl"
#include "phone_map.inl"
#include "quick_resume.inl"

const GgApi* findGg() {
    using GetApi = const GgApi* (*)();
    const FARPROC proc = GetProcAddress(GetModuleHandleW(nullptr), "gg_get_api");
    if (!proc) return nullptr;
    GetApi get = nullptr;
    std::memcpy(&get, &proc, sizeof get);
    const GgApi* t = get();
    // Version 2 or later; a version 2 table is shorter than this header's (version 3 adds entries at its end).
    if (!t || t->version < 2 || !GG_HAS(t, set_page) || !t->set_page) return nullptr;
    return t;
}

// The rows, page by page. Adding a row larp already has (GG Extras switched back on) gives the same row with its value,
// which is read back here so what the tick applies matches what F9 shows.
void flagRow(int f, const char* label, const char* about) {
    g_flagCtl[f] = g_gg->add_toggle(g_mod, label, about, 0, onGgFlag, tag(f));
    if (g_flagCtl[f] >= 0) g_want[f].store(g_gg->get_value(g_flagCtl[f]) >= 0.5f);
}
void pickRow(int k, const char* label, const char* about, const char* const* names) {
    g_pickCtl[k] = g_gg->add_choice(g_mod, label, about, names, kPickSize[k], kPickDefault[k], onGgPick, tag(k));
    if (g_pickCtl[k] >= 0) g_pick[k].store(int(std::lround(g_gg->get_value(g_pickCtl[k]))));
}
void buttonRow(int c, const char* label, const char* about) { g_gg->add_button(g_mod, label, about, onGgButton, tag(c)); }
bool canGrey() { return g_gg->version >= 3 && GG_HAS(g_gg, set_disabled) && g_gg->set_disabled; }
bool feelHas(std::initializer_list<uint64_t> ids);  // realism.inl

void ggRegister() {
    g_gg = g_gg ? g_gg : findGg();
    if (!g_gg) {
        logf(KEROSENE_LOG_INFO, "no GG Mod (F9) here (larp.exe without GG Engine version 2): Kerosene's menu only");
        return;
    }
    for (int f = 0; f < kFlagCount; ++f) {
        g_want[f].store(false);
        g_on[f] = false;
        g_flagCtl[f] = -1;
    }
    for (int k = 0; k < kPickCount; ++k) {
        g_pick[k].store(kPickDefault[k]);
        g_picked[k] = kPickDefault[k];
        g_pickCtl[k] = -1;
    }
    for (int s = 0; s < kSlideCount; ++s) {
        g_slide[s].store(kSlideDefault[s]);
        g_slideCtl[s] = -1;
    }
    g_feelOn = false;
    g_cmds.store(0);
    g_ggAuto = false;
    g_godCar = Entity{};
    g_mod = g_gg->register_mod("GG Extras", "1.6.0", "LarpCity",
                               "Player, vehicle, weapon, teleport, world, fun and realism rows, photo mode and a benchmark "
                               "run, run through Kerosene.");
    if (g_mod < 0) return;
    // On before the rows: larp may call a row back with its kept value as soon as it is added.
    g_live.store(true);
    auto page = [](const char* name) { g_gg->set_page(g_mod, name); };

    page("Player");
    flagRow(kGod, "God mode", "EXP: no damage, kept on.");
    buttonRow(cHeal, "Heal and restore vitals", "EXP: full health and every vital.");
    flagRow(kNeverWanted, "Never wanted", "EXP: no wanted level. Off puts the old limit back.");
    buttonRow(cClearWanted, "Clear wanted level", "EXP: drop the stars you have now.");
    pickRow(kWanted, "Wanted level", "The level Set wanted level gives.", kWantedNames);
    buttonRow(cSetWanted, "Set wanted level", "EXP: the level chosen above.");
    flagRow(kPoliceIgnore, "Police ignore you", "EXP");
    flagRow(kEveryoneIgnore, "Everyone ignores you", "EXP");
    flagRow(kNoRagdoll, "No ragdoll", "EXP: you don't fall over.");
    flagRow(kInvisible, "Invisible", "EXP");
    flagRow(kStamina, "Unlimited stamina", "EXP");
    flagRow(kFastRun, "Fast run", "EXP: move faster on foot, at the speed below.");
    pickRow(kRunRate, "Run speed", "How fast Fast run goes.", kRateNames);

    page("Vehicle");
    buttonRow(cRepair, "Repair and clean", "EXP: the vehicle you're in.");
    flagRow(kVehGod, "Indestructible", "EXP: the vehicle you're in, while you're in it.");
    flagRow(kAutoRepair, "Auto repair", "EXP: repaired every half second.");
    pickRow(kPower, "Engine power", "EXP: kept on the vehicle you're in.", kPowerNames);
    buttonRow(cBoost, "Speed boost", "EXP: +15 m/s forward.");
    buttonRow(cStop, "Stop", "EXP: stands the vehicle still.");
    buttonRow(cFlip, "Flip upright", "EXP: wheels back down.");
    buttonRow(cFixTyres, "Fix tyres", "EXP");
    buttonRow(cEngineOn, "Engine on", "EXP");
    flagRow(kSeatbelt, "Seatbelt", "EXP: never thrown off a bike or out of a crash.");
    {
        namespace id = gg::n::id;
        g_whyNearest = feelHas({id::GET_PED_NEARBY_VEHICLES, id::IS_ENTITY_A_VEHICLE, id::IS_SCREEN_FADED_IN,
                                id::GET_IS_LOADING_SCREEN_ACTIVE, id::IS_PLAYER_SWITCH_IN_PROGRESS, id::IS_VEHICLE_SEAT_FREE,
                                id::SET_PED_INTO_VEHICLE})
                           ? nullptr
                           : kWhyNative;
        if (!g_whyNearest || canGrey()) {  // an older larp that can't grey a row out gets no row
            const int32_t row = g_gg->add_button(g_mod, "Into the nearest vehicle", "EXP: within 50 m, driver's seat first.",
                                                 onGgButton, tag(cNearestVehicle));
            if (row >= 0 && g_whyNearest) g_gg->set_disabled(row, g_whyNearest);
        }
    }

    page("Weapons");
    flagRow(kInfAmmo, "Infinite ammo", "EXP: no reloads.");
    if (g_haveBridge) {  // Kerosene's own presets; stock Kerosene has no way to give them
        pickRow(kLoadout, "Weapon set", "One of Kerosene's preset loadouts.", kLoadoutNames);
        buttonRow(cGiveWeapons, "Give weapon set", "EXP: swaps what you carry of those kinds.");
        buttonRow(cPutBackWeapons, "Put back my weapons", "What you carried before the first set.");
    }
    feelWeaponRows();

    page("Teleport");
    resume::rows();
    buttonRow(cWaypoint, "Teleport to waypoint", "EXP: lands on the ground (or water) at the map waypoint.");
    flagRow(kAutoWaypoint, "Auto teleport to waypoint", "EXP: each new waypoint takes you there. Same switch as in F3.");
    buttonRow(cBlink, "Blink forward", "EXP: ahead by Blink Distance (F3 > Addons > GG Extras).");
    buttonRow(cSky, "Sky drop", "EXP: straight up by Sky Drop Height (F3).");
    buttonRow(cDrop, "Drop to ground", "EXP: onto the ground right under you.");
    buttonRow(cDeathSpot, "Back to where I died", "EXP: where you last stood before dying.");
    buttonRow(cLastVehicle, "Teleport to last vehicle", "EXP: into its seat, beside it if full.");
    buttonRow(cSaveSpot, "Save this spot", "One spot, kept until the game closes.");
    buttonRow(cSavedSpot, "Go to saved spot", "EXP");
    buttonRow(cGoBack, "Go back", "Undo GG Extras' last move (keeps 10).");

    page("World");
    buttonRow(cHourUp, "Hour +1", "EXP");
    buttonRow(cHourDown, "Hour -1", "EXP");
    buttonRow(cMorning, "Morning (07:00)", "EXP");
    buttonRow(cNoon, "Noon (12:00)", "EXP");
    buttonRow(cEvening, "Evening (19:00)", "EXP");
    buttonRow(cMidnight, "Midnight (00:00)", "EXP");
    flagRow(kFreezeClock, "Freeze clock", "EXP");
    flagRow(kClockSync, "Follow PC clock", "EXP: the game's time is your PC's.");
    pickRow(kWeather, "Weather", "What Apply weather and Keep this weather use.", kWeatherNames);
    buttonRow(cApplyWeather, "Apply weather", "EXP");
    flagRow(kHoldWeather, "Keep this weather", "EXP: put back every half second.");
    buttonRow(cNormalWeather, "Normal weather", "EXP: the game picks again.");
    pickRow(kTraffic, "Traffic", "EXP: how many cars drive around.", kDensityNames);
    pickRow(kPeds, "Pedestrians", "EXP: how many people walk around.", kDensityNames);
    flagRow(kNoCops, "No random police", "EXP");
    buttonRow(cClearArea, "Clear the area", "EXP: 50 m around you.");

    page("Fun");
    flagRow(kSuperJump, "Super jump", "EXP: every jump goes high.");
    buttonRow(cLaunch, "Launch", "EXP: up and forward.");
    pickRow(kGravity, "Gravity", "EXP", kGravityNames);
    pickRow(kTimeScale, "Slow motion", "EXP", kScaleNames);
    flagRow(kFlee, "Pedestrians flee", "EXP: everyone runs from you.");

    page("Missions");
    buttonRow(cSkipMission, "Skip mission", "N/A in 1.0.2.1: press for what to use instead.");
    buttonRow(cUnlockMissions, "Unlock all missions", "N/A in 1.0.2.1: press for why.");
    buttonRow(cForceSave, "Force save", "N/A in 1.0.2.1: press for what protects your progress.");
    shotsRows();  // Photo and Benchmark
    page("Realism");
    feelRealismRows();
    g_gg->set_page(g_mod, nullptr);

    g_ggAuto = !g_want[kAutoWaypoint].load();  // the first tick settles F3 on F9's value (unless F3's kept one comes first)
    logf(KEROSENE_LOG_INFO, "GG Mod (F9) pages ready");
}

// "Turn Everything Off" in Kerosene: switch off what GG Extras keeps doing on its own.
void KEROSENE_CALL onEffectsOff(void*, const KeroEventV1*) {
    g_autoWp = false;
    g_wpPending = false;
    if (g_autoItem) g_api->item_set_toggle(g_api->context, g_autoItem, 0);
    ggAllOff();
    shotsAllOff();
}
// Kerosene teleported you (its own Teleport to Waypoint included): the waypoint is dealt with.
void KEROSENE_CALL onTeleported(void*, const KeroEventV1*) { markWaypointSeen(); }

// The GG menus take keys the Blink Key can share (Page Up and Page Down turn their pages, F1 can open GG Mod), and
// ViceHook hands us the raw key either way: a press within 0.3 s of a GG menu being open is the menu's. The blink
// waits 0.15 s to see whether the press opened one.
void blinkTick() {
    const double t = now();
    if (g_gg && g_gg->menu_open()) g_ggOpenSeen = t;
    if (!g_blinkPressed.load()) return;
    const double at = g_blinkAt.load();
    if (t - at < 0.15) return;
    g_blinkPressed.store(false);
    const bool ggMenu = g_ggOpenSeen >= 0.0 && g_ggOpenSeen >= at - 0.3;
    if (!ggMenu && !(g_api->get_state(g_api->context) & KEROSENE_STATE_MENU_OPEN)) blink();
}

void KEROSENE_CALL onTick(void*, double dt) {
    g_tickDt = dt;
    shared::tick();
    phone::tick();
    resume::tick();
    deathTick();
    watchTick();
    ggTick();
    autoWaypointTick();
    blinkTick();
    shotsTick();
}

void markExp(KeroItem item) {
    if (item) g_api->item_set_badge(g_api->context, item, KEROSENE_BADGE_EXP);
}
void markNa(KeroItem item) {
    if (item) g_api->item_set_badge(g_api->context, item, KEROSENE_BADGE_NA);
}
void saved(KeroItem item) {
    if (item) g_api->item_set_saved(g_api->context, item, 1);
}

#include "gg_shots.inc"
#include "realism.inl"
}  // namespace

extern "C" {
KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_info(KeroseneAddonInfoV1* out) {
    out->abi_major = KEROSENE_ADDON_ABI_MAJOR;
    out->abi_minor = 1;
    snprintf(out->id, sizeof out->id, "io.github.larpcity.gg-extras");
    snprintf(out->name, sizeof out->name, "GG Extras");
    snprintf(out->version, sizeof out->version, "1.6.0");
    return KEROSENE_OK;
}

KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_init(const KeroseneApiV1* api) {
    if (api->size < sizeof(KeroseneApiV1) || !KEROSENE_API_HAS(api, item_set_saved)) return KEROSENE_UNSUPPORTED_ABI;
    g_api = api;
    void* c = api->context;
    // init runs again when the addon is switched back on: start clean.
    g_busy = false;
    g_watch.on = false;
    g_autoWp = g_wpPending = g_wpSeen = false;
    g_blinkPressed = false;
    g_back.clear();
    g_benchOn = false;
    keepLoaded();
    g_haveBridge = larpbridge::find(api, &g_bridge);
    g_gg = g_gg ? g_gg : findGg();
    shotsInit();  // after findGg: what larp offers decides which rows work
    dropOldRangeSpot();
    api->register_tick(c, onTick, nullptr);
    api->subscribe(c, KEROSENE_EVENT_EFFECTS_OFF, onEffectsOff, nullptr);
    api->subscribe(c, KEROSENE_EVENT_TELEPORTED, onTeleported, nullptr);
    if (!g_kbRegistered) {
        keyboardHandlerRegister(onKey);
        g_kbRegistered = true;
    }

    const KeroMenu page = api->menu_create(c, "GG Extras");
    const KeroMenu tp = api->menu_create(c, "GG Teleport+");
    const KeroMenu story = api->menu_create(c, "GG Missions & Save");

    api->add_header(c, page, "LarpCity V2");
    api->add_link(c, page, "Teleport+", "Auto waypoint, blink, sky drop, death spot, last vehicle, go back.", tp);
    api->add_link(c, page, "Missions & Save", "What a plugin can and can't do for missions and saving today.", story);
    shotsMenus(page);  // Photo Mode and Benchmark

    api->add_header(c, tp, "Waypoint");
    g_autoItem = api->add_toggle(c, tp, "Auto Teleport to Waypoint",
                                 "Each new waypoint you put on the map takes you there once you close the map. Kerosene's "
                                 "Teleport to Waypoint still works as before.",
                                 0, onAuto, nullptr);
    markExp(g_autoItem);
    saved(g_autoItem);
    api->add_header(c, tp, "Moves");
    markExp(api->add_action(c, tp, "Blink Forward", "Jump ahead the distance below and land on the ground, facing the same way.",
                        onBlink, nullptr));
    saved(api->add_int(c, tp, "Blink Distance", "How far Blink Forward goes.", g_blinkMeters, 5, 200, 5, "%d m",
                       onBlinkMeters, nullptr));
    saved(api->add_list(c, tp, "Blink Key", "A key for Blink Forward while the menu is closed. Off by default.", kKeyNames,
                        kKeyCount, 0, onBlinkKey, nullptr));
    markExp(api->add_action(c, tp, "Sky Drop", "Straight up by the height below. Use your parachute or fall.", onSky, nullptr));
    saved(api->add_int(c, tp, "Sky Drop Height", "How high Sky Drop puts you.", g_skyMeters, 50, 1500, 50, "%d m",
                       onSkyMeters, nullptr));
    markExp(api->add_action(c, tp, "Drop to Ground", "Down onto the ground (or the water) right under you.", onDrop, nullptr));
    api->add_header(c, tp, "Back");
    markExp(api->add_action(c, tp, "Back to Where I Died", "Lands you where you last stood before dying this session.",
                        onDeathSpot, nullptr));
    api->add_info(c, tp, "Death Spot", "Where Back to Where I Died goes.", infoDeath, nullptr);
    markExp(api->add_action(c, tp, "Teleport to Last Vehicle", "Into the seat of the vehicle you last drove (beside it if full).",
                        onLastVehicle, nullptr));
    api->add_action(c, tp, "Go Back", "Undo GG Extras' last move (keeps 10). Kerosene's own teleports use its Undo Last Teleport.",
                    onGoBack, nullptr);
    api->add_info(c, tp, "Go Back Spots", "How many moves Go Back can undo.", infoBack, nullptr);
    api->add_header(c, tp, "Resume");
    markExp(api->add_action(c, tp, "Resume Where I Left Off",
                            "Back to last session's spot, with its vehicle model, time and weather. Offered once you're in "
                            "free roam when the LarpCity launcher's \"Offer to resume where I left off\" is on.",
                            resume::onResume, nullptr));
    api->add_info(c, tp, "Where You Left Off", "What Resume Where I Left Off would do.", resume::infoResume, nullptr);

    api->add_header(c, story, "Missions");
    markNa(api->add_action(c, story, "Skip Mission", "N/A in 1.0.2.1: select for what to use instead.", onSkipMission, nullptr));
    markNa(api->add_action(c, story, "Unlock All Missions", "N/A in 1.0.2.1: select for why.", onUnlockMissions, nullptr));
    api->add_header(c, story, "Save");
    markNa(api->add_action(c, story, "Force Save", "N/A in 1.0.2.1: select for what protects your progress instead.", onForceSave,
                       nullptr));
    ggRegister();
    return KEROSENE_OK;
}

KEROSENE_EXPORT void KEROSENE_CALL kerosene_addon_shutdown(void) {
    if (g_kbRegistered) {
        keyboardHandlerUnregister(onKey);
        g_kbRegistered = false;
    }
    g_live.store(false);
    shotsAllOff();
    phone::shutdown();
    shared::stop();
    ggUndoAll();
    g_autoWp = false;
    g_watch.on = false;
    g_api = nullptr;
}
}
