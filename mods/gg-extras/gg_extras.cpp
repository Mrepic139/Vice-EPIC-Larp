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
// Needs Kerosene 0.10.0 or later (addon API 1.1) and ViceHook. Build with build.bat; copy GG-Extras.asi next to
// Kerosene.asi in the mods folder.
#define NOMINMAX
#include "kerosene_addon.h"
#include "gg_natives.h"

#include <algorithm>
#include <cmath>
#include <stdarg.h>
#include <stdio.h>
#include <vector>

using gg::Entity;
using gg::Vec3;
using gg::vec;
namespace n = gg::n;

namespace {
const KeroseneApiV1* g_api = nullptr;

void notify(const char* fmt, ...) {
    if (!g_api) return;
    char buf[256];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    g_api->notify(g_api->context, buf);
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
volatile bool g_blinkPressed = false;
bool g_kbRegistered = false;

bool g_aliveSeen = false;
bool g_wasDead = false;
Spot g_lastAlive;
double g_lastAliveAt = 0;
bool g_haveDeath = false;
Spot g_deathSpot;

const char* const kKeyNames[] = {"Off", "F1", "F2", "Page Up", "Page Down", "Num 0", "Num 5"};
const DWORD kKeys[] = {0, VK_F1, VK_F2, VK_PRIOR, VK_NEXT, VK_NUMPAD0, VK_NUMPAD5};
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

void KEROSENE_CALL onKey(DWORD key, WORD, BYTE, BOOL, BOOL, BOOL wasDownBefore, BOOL isUpNow) {
    if (g_blinkKey > 0 && key == kKeys[g_blinkKey] && !wasDownBefore && !isUpNow) g_blinkPressed = true;
}

// ---- menu callbacks ---------------------------------------------------------------------------------------------
void KEROSENE_CALL onAuto(void*, int32_t v) {
    g_autoWp = v != 0;
    if (g_autoWp) markWaypointSeen();  // a waypoint already on the map doesn't throw you there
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
    notify("N/A: the game has no mission-skip native yet (1.0.2.1). Use Kerosene's Force Mission Fail, or put a waypoint on "
           "the objective with Auto Teleport on to skip the drive.");
}
void KEROSENE_CALL onUnlockMissions(void*) {
    notify("N/A: mission progress lives in the game's story scripts, and no native unlocks it. Editing it blind could break "
           "your save, so GG Extras doesn't try.");
}
void KEROSENE_CALL onForceSave(void*) {
    notify("N/A: no confirmed save trigger yet. The LarpCity launcher backs up your saves before every start (Tools > Save "
           "backups).");
}

// "Turn Everything Off" in Kerosene: switch off what GG Extras keeps doing on its own.
void KEROSENE_CALL onEffectsOff(void*, const KeroEventV1*) {
    g_autoWp = false;
    g_wpPending = false;
    if (g_autoItem) g_api->item_set_toggle(g_api->context, g_autoItem, 0);
}
// Kerosene teleported you (its own Teleport to Waypoint included): the waypoint is dealt with.
void KEROSENE_CALL onTeleported(void*, const KeroEventV1*) { markWaypointSeen(); }

void KEROSENE_CALL onTick(void*, double) {
    deathTick();
    watchTick();
    autoWaypointTick();
    if (g_blinkPressed) {
        g_blinkPressed = false;
        if (!(g_api->get_state(g_api->context) & KEROSENE_STATE_MENU_OPEN)) blink();
    }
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
}  // namespace

extern "C" {
KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_info(KeroseneAddonInfoV1* out) {
    out->abi_major = KEROSENE_ADDON_ABI_MAJOR;
    out->abi_minor = 1;
    snprintf(out->id, sizeof out->id, "io.github.larpcity.gg-extras");
    snprintf(out->name, sizeof out->name, "GG Extras");
    snprintf(out->version, sizeof out->version, "1.0.0");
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

    api->add_header(c, story, "Missions");
    markNa(api->add_action(c, story, "Skip Mission", "N/A in 1.0.2.1: select for what to use instead.", onSkipMission, nullptr));
    markNa(api->add_action(c, story, "Unlock All Missions", "N/A in 1.0.2.1: select for why.", onUnlockMissions, nullptr));
    api->add_header(c, story, "Save");
    markNa(api->add_action(c, story, "Force Save", "N/A in 1.0.2.1: select for what protects your progress instead.", onForceSave,
                       nullptr));
    return KEROSENE_OK;
}

KEROSENE_EXPORT void KEROSENE_CALL kerosene_addon_shutdown(void) {
    if (g_kbRegistered) {
        keyboardHandlerUnregister(onKey);
        g_kbRegistered = false;
    }
    g_autoWp = false;
    g_watch.on = false;
    g_api = nullptr;
}
}
