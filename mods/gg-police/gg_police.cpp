// GG Police: a Kerosene addon made for LarpCity V2 (ViceLarp).
//
// Its rows are in larp's GG Mod menu, F9 > Addons > Police (GG Engine table, include/gg_engine.h, version 2 or later):
//   Duty        On duty (never kept on from the last run), and two things that only hold while on duty: no wanted
//               level, police ignore you. Clear wanted level.
//   Vehicle     a patrol vehicle through Kerosene's own spawner (Police Stanier, Buffalo, Granger, Bison 1800, Buzzard,
//               Lurepredator, Lowline), get in, repair, a police marker on it.
//   Loadout     the police set through Kerosene's own Loadouts path, and your own weapons put back the same way.
//   People      Detain (hands up and stay), Order away, Release, and a callout: a suspect to find and detain.
// The vehicle and the loadout need the Kerosene that comes with ViceLarp (mods/kerosene-larpcity, patch 0003, the
// "LarpCity bridge"); with stock Kerosene those rows are greyed out with the reason and never called.
//
// Safety, as LarpCity's checklist for addons asks:
//   - nothing is on by default, and On duty starts off every time (a kept 1 is put back to 0);
//   - duty off undoes exactly what duty did: the wanted limit the game had, the police reaction, both map markers,
//     the person held, the suspect; Kerosene's Turn Everything Off, F3's End Duty and unloading do the same at once;
//   - natives run only on Kerosene's tick (or its events), never on larp's "gg-mods" thread: the F9 callbacks only
//     store atomics; nothing here waits; nothing is allocated per frame;
//   - nothing runs with no player, a dead player, a fade, a loading screen or a character switch, and a press made
//     then is dropped (not done later);
//   - people are read from the game's own nearby list, guarded like Kerosene's scan (never GET_CLOSEST_PED or
//     GET_CLOSEST_VEHICLE, which fault while the world loads); Detain leaves players, the dead, people in vehicles and
//     anyone a story mission or scene owns (population type outside 1 to 5) alone;
//   - map markers are removed by the address of their cell, never by the bare id.
// None of it has been checked in game yet: rows are marked EXP.
#define NOMINMAX
#include "kerosene_addon.h"
#include "gg_natives.h"
#include "gg_engine.h"
#include "larp_bridge.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

using gg::Entity;
using gg::Vec3;
namespace n = gg::n;

namespace {
// ---- the natives GG Police adds. Ids and argument shapes as in ViceHook's natives.h; each one is called by Kerosene
// the same way (its NPC page, nearby scan and aim target), noted where.
namespace pn {
using gg::detail::call;
inline void TASK_HANDS_UP(Entity p, int ms, Entity facing) {  // Kerosene's NPC page (Hands Up): (ped, ms, you, -1, 0)
    call<void>(0x865806EF0D154CE6ull, p, ms, facing, -1, 0);
}
inline void TASK_FLEE_PED(Entity p, Entity from) { call<void>(0x9202831602BAE8A5ull, p, from, 0, 0); }  // NPC page (Flee)
inline void SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(Entity p, bool on) { call<void>(0x9268240B607556B2ull, p, on); }  // animals.cpp
inline void SET_PED_KEEP_TASK(Entity p, bool on) { call<void>(0xF043FD1068E2C789ull, p, on); }  // npc.cpp
// The entity you aim at, written to a 16-byte cell (Kerosene's game::aimedEntity).
inline bool GET_ENTITY_PLAYER_IS_FREE_AIMING_AT(int player, Entity* out) {
    alignas(16) uint64_t cell[2] = {};
    const bool r = call<bool>(0xF47CF152597E83EEull, player, reinterpret_cast<uint64_t>(cell));
    out->a = cell[0];
    out->b = cell[1];
    return r;
}
inline uint32_t GET_ENTITY_POPULATION_TYPE(Entity e) { return call<uint32_t>(0x492847A4521D779Dull, e); }  // game.cpp
inline bool IS_PED_IN_ANY_VEHICLE(Entity p) { return call<bool>(0xE2DA35F466854298ull, p, false, false, false); }  // game.cpp
}  // namespace pn

const KeroseneApiV1* g_api = nullptr;
// larp's GG Engine table (version 2 or later). Never cleared once found: larp keeps calling the rows' callbacks for as
// long as the game runs, and they use it.
const GgApi* g_gg = nullptr;
KeroLarpBridgeV1 g_bridge{};
bool g_haveBridge = false;
bool g_sayInGg = false;  // while an F9 press runs: its notices go to GG Mod's own toasts
double g_clock = 0.0;    // seconds of play, added up from Kerosene's frame times (it holds each one to 0.1 s)

const char kNeedsBridge[] = "Needs the Kerosene that comes with ViceLarp";

void notify(const char* fmt, ...) {
    char buf[240];
    int at = snprintf(buf, sizeof buf, "Police: ");
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf + at, sizeof buf - size_t(at), fmt, ap);
    va_end(ap);
    if (g_sayInGg && g_gg) return g_gg->notify(buf);
    if (g_api) g_api->notify(g_api->context, buf);
    else if (g_gg) g_gg->notify(buf);
}
void logf(const char* fmt, ...) {
    if (!g_api) return;
    char buf[240];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    g_api->log(g_api->context, KEROSENE_LOG_INFO, buf);
}

// ---- the world ------------------------------------------------------------------------------------------------
Entity me() { return n::PLAYER_PED_ID(); }
bool exists(const Entity& e) { return e.valid() && n::DOES_ENTITY_EXIST(e); }
bool usable(const Entity& e) { return exists(e) && !n::IS_ENTITY_DEAD(e); }
float dist2d(const Vec3& a, const Vec3& b) { return std::hypot(a.x - b.x, a.y - b.y); }
float distTo(const Entity& e, const Vec3& from) { return dist2d(n::GET_ENTITY_COORDS(e), from); }

// Memory the game says is there to read (its nearby-peds array is read in place, as Kerosene's scan reads it).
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
constexpr int kNearbyMax = 64;  // read no further than this, whatever count the array claims
// The people the game lists around `p`, into out (at most kNearbyMax); how many. A list that can't be read is empty.
int nearby(const Entity& p, Entity* out) {
    alignas(16) uint64_t buf[8] = {};
    n::GET_PED_NEARBY_PEDS(p, buf);
    const uint64_t arr = buf[0];
    if (!readable(arr, 0x30)) return 0;
    const uint64_t* q = reinterpret_cast<const uint64_t*>(arr);
    uint64_t count = q[2];
    if (count > uint64_t(kNearbyMax)) count = uint64_t(kNearbyMax);
    if (!count || !readable(arr + 0x28, size_t(count) * 16)) return 0;
    int k = 0;
    for (uint64_t i = 0; i < count; ++i) {
        Entity e;
        e.a = q[5 + i * 2];
        e.b = q[6 + i * 2];
        if (e.valid() && e != p) out[k++] = e;
    }
    return k;
}

// Why `e` can't be detained, or nullptr when it can. Only the street's own people (population types 1 to 5, as
// Kerosene's Play as NPC allows): 7 is a story mission's cast, 8 a scene the game runs.
const char* cantDetain(const Entity& e, const Entity& p) {
    if (!e.valid() || e == p || !n::DOES_ENTITY_EXIST(e) || !n::IS_ENTITY_A_PED(e)) return "that's not a person";
    if (n::IS_PED_A_PLAYER(e)) return "that's a player";
    if (n::IS_ENTITY_DEAD(e)) return "they're dead";
    const uint32_t pop = pn::GET_ENTITY_POPULATION_TYPE(e);
    if (pop < 1 || pop > 5) return "they're part of a mission or scene: left alone";
    if (pn::IS_PED_IN_ANY_VEHICLE(e)) return "they're in a vehicle";
    return nullptr;
}

// Plain play: a player, alive, the screen faded in, no loading screen or character switch.
enum class Gate { Play, NoPlayer, Dead, Loading };
Gate gate(Entity* out) {
    const Entity p = me();
    if (!exists(p)) return Gate::NoPlayer;
    *out = p;
    if (n::IS_ENTITY_DEAD(p)) return Gate::Dead;
    if (!n::IS_SCREEN_FADED_IN() || n::GET_IS_LOADING_SCREEN_ACTIVE() || n::IS_PLAYER_SWITCH_IN_PROGRESS()) return Gate::Loading;
    return Gate::Play;
}

// Map markers, removed by the address of their cell (n::REMOVE_BLIP), and only when the game still has them.
const uint32_t kCopStyle = n::joaat("blip_style_cop_persistent");  // police blue
const uint32_t kSuspectStyle = n::joaat("blip_style_heat_vehicle");  // dark red
void removeBlip(int* blip) {
    if (*blip && n::DOES_BLIP_EXIST(*blip)) n::REMOVE_BLIP(blip);
    *blip = 0;
}

// ---- GG Mod (F9) ----------------------------------------------------------------------------------------------
enum Flag : int { fDuty, fNoWanted, fIgnore, fCarBlip, kFlagCount };
enum Pick : int { pCar, pMelee, kPickCount };
enum Cmd : int { cClearWanted, cSpawn, cGetIn, cRepair, cLoadout, cPutBack, cDetain, cOrderAway, cRelease, cCallout, kCmdCount };
static_assert(kCmdCount <= 32, "one bit per button");

// The patrol vehicles: Kerosene's own rows of Vehicles > Police & Service (its data\vehicles.txt: model key and the
// setup column with the police presets), so the spawn is exactly the one its menu makes.
struct PatrolCar {
    const char* name;
    uint64_t key;
    const char* setup;
};
const PatrolCar kCars[] = {
    {"Police Stanier", 0xBF0A70C52349C98Full, "name=Police Stanier;presets=0x8BDE041C,0x2CA274DE,0x7F8AE636,0xD75192A7"},
    {"Police Buffalo", 0x006FB8715D528CAEull, "name=Police Buffalo;presets=0x845C4327,0x84F29776,0x6FCFC207"},
    {"Police Granger", 0x1226EFAFEE3CCE80ull, "name=Police Granger;presets=0xF6263CCA"},
    {"Police Bison 1800", 0x090032E09079F6FEull, "name=Police Bison 1800;presets=0x272B583F,0x916E4C03"},
    {"Police Buzzard", 0x964E35F77D2E6F77ull,
     "name=Police Buzzard;presets=0xFB5578D8,0xE1681937,0xA9D7B3AF,0xEDACB07B,0x5630C72C"},
    {"Police Lurepredator (boat)", 0x4788466D317AC90Cull, "name=Police Lurepredator (boat);presets=0x283E04D0"},
    {"Police Lowline", 0xE72C86983FEF4C16ull,
     "name=Police Lowline;presets=0x25A217E7,0xFEB8CA15,0xF8C7DE61,0xA8CE1EF9,0x8FAD92A8,0xAA183385"},
};
const char* const kCarNames[] = {"Stanier",          "Buffalo", "Granger SUV", "Bison pickup",
                                 "Buzzard (heli)",   "Lurepredator (boat)", "Lowline"};
// The police set, from Kerosene's weapon table: 2 long guns, 2 handguns and the melee weapon chosen.
const uint32_t kPoliceSet[] = {0xB4CEB6BDu /*Carbine Rifle*/, 0x2E40179Cu /*Girardi AZ1200*/, 0xC79AFBE5u /*Service Pistol*/,
                               0x5BCC9B46u /*Shocker Stun Gun*/};
const uint32_t kMelee[] = {0x304358EDu /*Baton*/, 0xEBA4BBDEu /*Flashlight*/};
const char* const kMeleeNames[] = {"Baton", "Flashlight"};
#define GGP_COUNT(a) int(sizeof(a) / sizeof((a)[0]))
constexpr int kSetSize = GGP_COUNT(kPoliceSet) + 1;  // the police set and the melee weapon
static_assert(GGP_COUNT(kCars) == GGP_COUNT(kCarNames) && kSetSize <= int(larpbridge::kMaxLoadout), "a name per vehicle; 8 at most");
const int kPickSize[kPickCount] = {GGP_COUNT(kCars), GGP_COUNT(kMelee)};

std::atomic<bool> g_live{false};        // GG Police is on in Kerosene (its tick runs)
std::atomic<bool> g_want[kFlagCount];   // the F9 switches, as larp last called back
std::atomic<int> g_pick[kPickCount];    // the F9 choices
std::atomic<uint32_t> g_cmds{0};        // F9 buttons pressed, not yet run
std::atomic<bool> g_fixDutyRow{false};  // a kept "On duty" came back: show 0 again (the tick does it)
int32_t g_mod = -1, g_statusCtl = -1;
int32_t g_flagCtl[kFlagCount];
int32_t g_pickCtl[kPickCount];

// What the tick has applied (Kerosene's fiber only).
bool g_duty = false, g_noWantedOn = false, g_ignoreOn = false;
int g_savedMax = -1;
double g_dutySince = 0.0, g_lastSlow = -1.0;
Entity g_car;  // the patrol vehicle, as Kerosene's spawn event named it
int g_carBlip = 0;
uint64_t g_pendingKey = 0;  // a spawn asked for, not yet made
double g_pendingUntil = 0.0;
Entity g_held;  // the person detained
double g_heldUntil = 0.0, g_heldRenew = 0.0;
struct Callout {
    bool on = false, running = false;
    Entity suspect;
    int blip = 0;
    double until = 0.0;
    float dist = 0.f;
} g_call;
uint32_t g_snap[larpbridge::kMaxLoadout];  // what you carried before the police loadout
uint32_t g_snapCount = 0;
bool g_snapHave = false;
char g_status[96] = "Off duty";
char g_shown[96] = "";

constexpr double kHoldSecs = 120.0, kHoldRenew = 9.0, kPendingSecs = 20.0, kCalloutSecs = 180.0;
constexpr int kHandsUpMs = 10000;
constexpr float kDetainReach = 8.f, kAimReach = 25.f, kLetGo = 30.f, kCalloutNear = 25.f, kCalloutFar = 60.f,
                kSuspectRuns = 15.f, kSuspectReach = 6.f, kSuspectGone = 250.f, kGetInReach = 50.f;

void* tag(int i) { return reinterpret_cast<void*>(intptr_t(i)); }
int untag(void* u) { return int(reinterpret_cast<intptr_t>(u)); }
int picked(int k) {
    const int v = g_pick[k].load();
    return v >= 0 && v < kPickSize[k] ? v : 0;
}

void offNotice() {
    if (g_gg) g_gg->notify("GG Police is switched off in Kerosene (F3 > Addons): switch it on to use this");
}
// larp's "gg-mods" thread: only atomics here.
void onGgFlag(int32_t v, void* u) {
    const int f = untag(u);
    if (f < 0 || f >= kFlagCount) return;
    if (f == fDuty && v && !(g_live.load() && g_gg && g_gg->menu_open())) {
        // Not a press in the open menu: larp handing back a value kept from the last run. Duty never starts by itself.
        g_want[fDuty].store(false);
        g_fixDutyRow.store(true);
        return;
    }
    g_want[f].store(v != 0);
    if (v && !g_live.load()) offNotice();
}
void onGgPick(int32_t v, void* u) {
    const int k = untag(u);
    if (k >= 0 && k < kPickCount) g_pick[k].store(v);
}
void onGgButton(void* u) {
    const int c = untag(u);
    if (!g_live.load()) return offNotice();
    if (c >= 0 && c < kCmdCount) g_cmds.fetch_or(uint32_t(1) << c);
}

// The status line (F9's Duty row and F3's Duty info), sent to larp only when it changes.
void showStatus() {
    if (!g_duty) {
        snprintf(g_status, sizeof g_status, "Off duty");
    } else {
        int at = snprintf(g_status, sizeof g_status, "On duty, %d min", int((g_clock - g_dutySince) / 60.0));
        if (g_held.valid() && at > 0 && size_t(at) < sizeof g_status)
            at += snprintf(g_status + at, sizeof g_status - size_t(at), ", 1 detained");
        if (g_call.on && at > 0 && size_t(at) < sizeof g_status)
            snprintf(g_status + at, sizeof g_status - size_t(at), ", suspect %.0f m", double(g_call.dist));
    }
    if (g_gg && g_statusCtl >= 0 && strcmp(g_status, g_shown) != 0) {
        g_gg->set_label(g_statusCtl, g_status);
        snprintf(g_shown, sizeof g_shown, "%s", g_status);
    }
}

// ---- people ---------------------------------------------------------------------------------------------------
// Let the detained person go: they react to the world again.
void release(bool tell) {
    if (!g_held.valid()) return;
    if (usable(g_held)) {
        pn::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(g_held, false);
        pn::SET_PED_KEEP_TASK(g_held, false);
        n::CLEAR_PED_TASKS(g_held);
    }
    g_held = Entity{};
    if (tell) notify("let them go");
}
void endCallout(const char* why) {
    if (!g_call.on) return;
    removeBlip(&g_call.blip);
    // A suspect who ran was set to ignore other events: back to normal, unless they are the one held now.
    if (g_call.running && g_call.suspect != g_held && usable(g_call.suspect)) {
        pn::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(g_call.suspect, false);
        pn::SET_PED_KEEP_TASK(g_call.suspect, false);
    }
    g_call = Callout{};
    if (why) notify("callout %s", why);
}
void hold(const Entity& e, const Entity& p) {
    if (g_held.valid() && g_held != e) release(false);
    pn::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(e, true);
    pn::SET_PED_KEEP_TASK(e, true);
    pn::TASK_HANDS_UP(e, kHandsUpMs, p);
    g_held = e;
    g_heldUntil = g_clock + kHoldSecs;
    g_heldRenew = g_clock + kHoldRenew;
}

void detain(const Entity& p) {
    const Vec3 at = n::GET_ENTITY_COORDS(p);
    Entity target;
    Entity aimed;
    if (pn::GET_ENTITY_PLAYER_IS_FREE_AIMING_AT(n::GET_PLAYER_INDEX(), &aimed) && aimed.valid() && aimed != g_held &&
        n::DOES_ENTITY_EXIST(aimed) && n::IS_ENTITY_A_PED(aimed)) {
        if (const char* why = cantDetain(aimed, p)) return notify("can't detain: %s", why);
        if (distTo(aimed, at) > kAimReach) return notify("they're too far away (25 m)");
        target = aimed;
    } else {
        Entity list[kNearbyMax];
        const int k = nearby(p, list);
        float best = kDetainReach;
        for (int i = 0; i < k; ++i) {
            if (list[i] == g_held || cantDetain(list[i], p)) continue;
            const float d = distTo(list[i], at);
            if (d <= best) {
                best = d;
                target = list[i];
            }
        }
        if (!target.valid()) return notify("no one to detain within 8 m. Aim at someone");
    }
    if (g_call.on && target == g_call.suspect) {
        if (distTo(target, at) > kSuspectReach) return notify("get closer to the suspect (6 m)");
        hold(target, p);
        g_call.running = false;  // held now: Release lets them go
        endCallout(nullptr);
        return notify("Suspect detained. Release or Order away when done");
    }
    hold(target, p);
    notify("detained. Release or Order away when done");
}
void orderAway(const Entity& p) {
    if (!g_held.valid()) return notify("detain someone first");
    if (usable(g_held)) {
        pn::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(g_held, false);
        pn::SET_PED_KEEP_TASK(g_held, false);
        pn::TASK_FLEE_PED(g_held, p);
    }
    g_held = Entity{};
    notify("ordered away");
}
void startCallout(const Entity& p) {
    if (g_call.on) return notify("you have a callout already (Release ends it)");
    const Vec3 at = n::GET_ENTITY_COORDS(p);
    Entity list[kNearbyMax];
    const int k = nearby(p, list);
    for (int i = 0; i < k; ++i) {
        if (list[i] == g_held || cantDetain(list[i], p)) continue;
        const Vec3 s = n::GET_ENTITY_COORDS(list[i]);
        const float d = dist2d(s, at);
        if (d < kCalloutNear || d > kCalloutFar) continue;
        g_call.on = true;
        g_call.suspect = list[i];
        g_call.until = g_clock + kCalloutSecs;
        g_call.dist = d;
        g_call.blip = n::BLIP_ADD_FOR_COORDS(kSuspectStyle, s);
        return notify("callout: find the suspect on your map and detain them");
    }
    notify("no one around for a callout. Try a busier street");
}

// ---- duty -----------------------------------------------------------------------------------------------------
// Take back what duty applied, now. Kerosene's fiber; works with no player too (the player's own settings then wait
// for nothing: the game makes them anew with the next player).
void undoDuty() {
    const Entity p = me();
    const bool player = exists(p);
    if (g_noWantedOn) {
        if (player) n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, false);
        n::SET_MAX_WANTED_LEVEL(g_savedMax > 0 ? std::min(g_savedMax, 5) : 5);
        g_noWantedOn = false;
    }
    if (g_ignoreOn) {
        if (player) n::SET_POLICE_IGNORE_PLAYER(p, false);
        g_ignoreOn = false;
    }
    removeBlip(&g_carBlip);
    endCallout(nullptr);
    release(false);
    g_pendingKey = 0;
    g_duty = false;
    showStatus();
}
// Duty off at once, its switch too: Turn Everything Off, F3's End Duty, unloading.
void dutyOffNow() {
    g_want[fDuty].store(false);
    if (g_gg && g_flagCtl[fDuty] >= 0) g_gg->set_value(g_flagCtl[fDuty], 0.f);
    if (g_duty || g_held.valid() || g_call.on || g_carBlip) undoDuty();
}

void syncDuty(const Entity& p) {
    const bool want = g_want[fDuty].load();
    if (want && !g_duty) {
        g_duty = true;
        g_dutySince = g_clock;
        g_lastSlow = -1.0;
        notify("on duty");
    } else if (!want && g_duty) {
        undoDuty();
        notify("off duty: everything duty changed is undone");
    }
    const bool noWanted = g_duty && g_want[fNoWanted].load();
    if (noWanted != g_noWantedOn) {
        if (noWanted) {
            g_savedMax = n::GET_MAX_WANTED_LEVEL();
            n::SET_MAX_WANTED_LEVEL(0);
            n::CLEAR_PLAYER_WANTED_LEVEL(p);
            n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, true);
        } else {
            n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, false);
            n::SET_MAX_WANTED_LEVEL(g_savedMax > 0 ? std::min(g_savedMax, 5) : 5);
        }
        g_noWantedOn = noWanted;
    }
    const bool ignore = g_duty && g_want[fIgnore].load();
    if (ignore != g_ignoreOn) {
        n::SET_POLICE_IGNORE_PLAYER(p, ignore);
        g_ignoreOn = ignore;
    }
    if (g_duty && g_status[0] == 'O' && g_status[1] == 'f') showStatus();
}

// ---- the patrol vehicle and the loadout (the bridge) ------------------------------------------------------------
bool needBridge() {
    if (g_haveBridge) return true;
    notify("%s", kNeedsBridge);
    return false;
}
bool needDuty() {
    if (g_duty) return true;
    notify("go on duty first (On duty)");
    return false;
}
const char* refused(int32_t r) {
    if (r == KEROSENE_QUEUE_FULL) return "Kerosene is busy, try again in a moment";
    if (r == KEROSENE_NOT_ACTIVE) return "Kerosene isn't ready for that now";
    return "Kerosene refused it";
}

void spawnPatrol() {
    if (!needBridge() || !needDuty()) return;
    if (g_pendingKey && g_clock < g_pendingUntil) return notify("still bringing your patrol vehicle");
    const PatrolCar& car = kCars[picked(pCar)];
    const int32_t r = g_bridge.spawn_vehicle(car.key, car.setup, car.name);
    if (r == KEROSENE_OK) {  // Kerosene tells you when it is there
        g_pendingKey = car.key;
        g_pendingUntil = g_clock + kPendingSecs;
        return;
    }
    g_pendingKey = 0;
    notify("%s", refused(r));
}
void getIn(const Entity& p) {
    if (!usable(g_car)) return notify("no patrol vehicle: spawn one first");
    const Entity in = n::GET_VEHICLE_PED_IS_USING(p, false);
    if (in == g_car) return notify("you're in it");
    if (in.valid()) return notify("get out of this vehicle first");
    if (distTo(g_car, n::GET_ENTITY_COORDS(p)) > kGetInReach) return notify("your patrol vehicle is more than 50 m away");
    for (int seat = -1; seat <= 2; ++seat) {
        if (!n::IS_VEHICLE_SEAT_FREE(g_car, seat)) continue;
        n::SET_PED_INTO_VEHICLE(p, g_car, seat);
        return;
    }
    notify("every seat is taken");
}
void repair() {
    if (!usable(g_car)) return notify("no patrol vehicle: spawn one first");
    n::SET_VEHICLE_FIXED(g_car);
    n::SET_VEHICLE_ENGINE_HEALTH(g_car, 1000.f);
    n::SET_VEHICLE_BODY_HEALTH(g_car, 1000.f);
    n::SET_VEHICLE_PETROL_TANK_HEALTH(g_car, 1000.f);
    n::SET_VEHICLE_DIRT_LEVEL(g_car, 0.f);
    notify("patrol vehicle repaired");
}
void loadout() {
    if (!needBridge() || !needDuty()) return;
    const bool tookNote = !g_snapHave;
    if (tookNote) {  // what you carry, once: Put back my weapons gives it back
        uint32_t got = 0;
        const int32_t r = g_bridge.carried_weapons(g_snap, larpbridge::kMaxLoadout, &got);
        if (r != KEROSENE_OK) return notify("%s", refused(r));
        g_snapCount = std::min<uint32_t>(got, larpbridge::kMaxLoadout);
        g_snapHave = true;
    }
    uint32_t set[kSetSize];
    for (int i = 0; i + 1 < kSetSize; ++i) set[i] = kPoliceSet[i];
    set[kSetSize - 1] = kMelee[picked(pMelee)];
    const int32_t r = g_bridge.apply_loadout(set, uint32_t(kSetSize), "Police");
    if (r != KEROSENE_OK) {
        if (tookNote) g_snapHave = false;  // nothing changed: nothing to put back
        return notify("%s", refused(r));
    }
}
void putBack() {
    if (!needBridge()) return;
    if (!g_snapHave) return notify("nothing to put back");
    if (!g_snapCount) {
        g_snapHave = false;
        return notify("you carried nothing before: nothing to put back");
    }
    const int32_t r = g_bridge.apply_loadout(g_snap, g_snapCount, "Your weapons");
    if (r != KEROSENE_OK) return notify("%s", refused(r));
    g_snapHave = false;
}
// Kerosene made a vehicle (its fiber, between frames): the one asked for is the patrol vehicle.
void KEROSENE_CALL onSpawned(void*, const KeroEventV1* e) {
    if (!e || e->type != KEROSENE_EVENT_ENTITY_SPAWNED || !e->data) return;
    const KeroEntitySpawnedV1* d = static_cast<const KeroEntitySpawnedV1*>(e->data);
    if (d->kind != KEROSENE_ENTITY_VEHICLE || !g_pendingKey || d->model != g_pendingKey || g_clock > g_pendingUntil) return;
    Entity car;
    car.a = d->entity[0];
    car.b = d->entity[1];
    if (!car.valid()) return;
    if (car != g_car) removeBlip(&g_carBlip);
    g_car = car;
    g_pendingKey = 0;
}

void button(int c, const Entity& p) {
    switch (c) {
    case cClearWanted: n::CLEAR_PLAYER_WANTED_LEVEL(p); return notify("wanted level cleared");
    case cSpawn: return spawnPatrol();
    case cGetIn: return getIn(p);
    case cRepair: return repair();
    case cLoadout: return loadout();
    case cPutBack: return putBack();
    case cDetain:
        if (needDuty()) detain(p);
        return;
    case cOrderAway:
        if (needDuty()) orderAway(p);
        return;
    case cRelease:
        if (!g_held.valid() && !g_call.on) return notify("no one to release");
        if (g_held.valid()) release(true);
        if (g_call.on) endCallout("ended");
        return;
    case cCallout:
        if (needDuty()) startCallout(p);
        return;
    default: return;
    }
}

// Every half second while there is something to look after.
void halfSecond(const Entity& p) {
    const Vec3 at = n::GET_ENTITY_COORDS(p);
    if (g_duty) {
        if (g_noWantedOn) n::SET_MAX_WANTED_LEVEL(0);
        if (g_ignoreOn) n::SET_POLICE_IGNORE_PLAYER(p, true);
    }
    // The patrol vehicle: forgotten once it's gone; its marker only on duty, with the switch on.
    if (g_car.valid() && !usable(g_car)) {
        g_car = Entity{};
        removeBlip(&g_carBlip);
    }
    const bool mark = g_duty && g_want[fCarBlip].load() && g_car.valid();
    if (mark && g_carBlip && n::DOES_BLIP_EXIST(g_carBlip)) n::SET_BLIP_COORDS(g_carBlip, n::GET_ENTITY_COORDS(g_car));
    else if (mark) g_carBlip = n::BLIP_ADD_FOR_COORDS(kCopStyle, n::GET_ENTITY_COORDS(g_car));
    else if (g_carBlip) removeBlip(&g_carBlip);
    // The person held: renewed while you stay near, for two minutes at most.
    if (g_held.valid()) {
        if (!usable(g_held)) g_held = Entity{};
        else if (distTo(g_held, at) > kLetGo) release(true);
        else if (g_clock >= g_heldUntil) release(true);
        else if (g_clock >= g_heldRenew) {
            pn::TASK_HANDS_UP(g_held, kHandsUpMs, p);
            g_heldRenew = g_clock + kHoldRenew;
        }
    }
    // The callout: the marker follows the suspect, who runs once you come close.
    if (g_call.on) {
        if (!usable(g_call.suspect)) {
            endCallout("over: the suspect is gone");
        } else {
            const Vec3 s = n::GET_ENTITY_COORDS(g_call.suspect);
            g_call.dist = dist2d(s, at);
            if (g_call.dist > kSuspectGone) {
                endCallout("over: the suspect got away");
            } else if (g_clock >= g_call.until) {
                endCallout("over: out of time");
            } else {
                if (g_call.blip) n::SET_BLIP_COORDS(g_call.blip, s);
                if (!g_call.running && g_call.dist < kSuspectRuns) {
                    pn::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(g_call.suspect, true);
                    pn::SET_PED_KEEP_TASK(g_call.suspect, true);
                    pn::TASK_FLEE_PED(g_call.suspect, p);
                    g_call.running = true;
                    notify("the suspect is running");
                }
            }
        }
    }
    showStatus();
}

// Kerosene's tick (its UI fiber): everything that touches the game happens here.
void KEROSENE_CALL onTick(void*, double dt) {
    if (std::isfinite(dt)) g_clock += std::min(std::max(dt, 0.0), 0.25);
    if (!g_gg || g_mod < 0 || !g_live.load()) return;
    if (g_fixDutyRow.exchange(false) && g_flagCtl[fDuty] >= 0) g_gg->set_value(g_flagCtl[fDuty], 0.f);
    const uint32_t cmds = g_cmds.exchange(0);
    // Off duty with nothing held: nothing to do (no native).
    if (!cmds && !g_duty && !g_want[fDuty].load() && !g_held.valid() && !g_call.on && !g_carBlip) return;
    Entity p;
    const Gate gt = gate(&p);
    if (gt != Gate::Play) {
        if (cmds) {  // dropped, not kept for later
            g_sayInGg = true;
            notify(gt == Gate::Dead ? "not while you're down" : "wait until you can play");
            g_sayInGg = false;
        }
        if (gt == Gate::Dead) {  // the callout ends and the person held goes
            endCallout(g_call.on ? "over: you went down" : nullptr);
            release(false);
        }
        return;
    }
    g_sayInGg = true;  // duty and the presses were F9's
    syncDuty(p);
    for (int c = 0; c < kCmdCount; ++c)
        if (cmds & (uint32_t(1) << c)) button(c, p);
    g_sayInGg = false;
    if (g_noWantedOn) {  // the game resets these each frame (as Kerosene's Never Wanted does)
        n::CLEAR_PLAYER_WANTED_LEVEL(p);
        n::SET_DISABLE_PLAYER_WANTED_LEVEL(p, true);
    }
    if (g_lastSlow < 0.0 || g_clock - g_lastSlow >= 0.5) {
        g_lastSlow = g_clock;
        halfSecond(p);
    }
}

// ---- rows -----------------------------------------------------------------------------------------------------
const GgApi* findGg() {
    using GetApi = const GgApi* (*)();
    const FARPROC proc = GetProcAddress(GetModuleHandleW(nullptr), "gg_get_api");
    if (!proc) return nullptr;
    GetApi get = nullptr;
    memcpy(&get, &proc, sizeof get);
    const GgApi* t = get();
    if (!t || t->version < 2 || !GG_HAS(t, set_page) || !t->set_page) return nullptr;
    return t;
}
bool canGrey() { return g_gg && GG_HAS(g_gg, set_disabled) && g_gg->set_disabled; }

void flagRow(int f, const char* label, const char* about) {
    g_flagCtl[f] = g_gg->add_toggle(g_mod, label, about, 0, onGgFlag, tag(f));
    if (g_flagCtl[f] < 0) return;
    const bool kept = g_gg->get_value(g_flagCtl[f]) >= 0.5f;
    if (f == fDuty) {  // never on at the start
        g_want[f].store(false);
        if (kept) g_gg->set_value(g_flagCtl[f], 0.f);
    } else {
        g_want[f].store(kept);
    }
}
void pickRow(int k, const char* label, const char* about, const char* const* names) {
    g_pickCtl[k] = g_gg->add_choice(g_mod, label, about, names, kPickSize[k], 0, onGgPick, tag(k));
    if (g_pickCtl[k] >= 0) g_pick[k].store(int(std::lround(g_gg->get_value(g_pickCtl[k]))));
}
void buttonRow(int c, const char* label, const char* about, bool bridge = false) {
    if (bridge && !g_haveBridge && !canGrey()) return;  // an older larp can't grey a row out: leave it out
    const int32_t id = g_gg->add_button(g_mod, label, about, onGgButton, tag(c));
    if (bridge && id >= 0 && canGrey()) g_gg->set_disabled(id, g_haveBridge ? nullptr : kNeedsBridge);
}

void ggRegister() {
    g_gg = g_gg ? g_gg : findGg();
    if (!g_gg) {
        logf("no GG Mod (F9) here (larp.exe without GG Engine version 2): GG Police has nothing to show");
        return;
    }
    for (int f = 0; f < kFlagCount; ++f) {
        g_want[f].store(false);
        g_flagCtl[f] = -1;
    }
    for (int k = 0; k < kPickCount; ++k) {
        g_pick[k].store(0);
        g_pickCtl[k] = -1;
    }
    g_cmds.store(0);
    g_fixDutyRow.store(false);
    g_mod = g_gg->register_mod("GG Police", "1.0.0", "LarpCity",
                               "Go on duty: patrol vehicle, police loadout, detain, callouts. Off by default.");
    if (g_mod < 0) return;
    g_live.store(true);  // before the rows: larp may call a row back as soon as it is added
    g_gg->set_page(g_mod, "Police");
    g_statusCtl = g_gg->add_label(g_mod, "Duty", "Off duty");
    snprintf(g_shown, sizeof g_shown, "Off duty");
    flagRow(fDuty, "On duty", "Starts off each time. Off undoes what duty changed.");
    flagRow(fNoWanted, "No wanted level on duty", "EXP: stars stay at 0 while on duty.");
    flagRow(fIgnore, "Police ignore you on duty", "EXP: other officers leave you alone on duty.");
    buttonRow(cClearWanted, "Clear wanted level", "EXP: drops the stars you have now.");
    pickRow(pCar, "Patrol vehicle", "What Spawn patrol vehicle brings.", kCarNames);
    buttonRow(cSpawn, "Spawn patrol vehicle", "EXP: Kerosene's own spawner, police version.", true);
    buttonRow(cGetIn, "Get in patrol vehicle", "EXP: driver's seat if free, within 50 m.");
    buttonRow(cRepair, "Repair patrol vehicle", "EXP: the last one you spawned here.");
    flagRow(fCarBlip, "Patrol vehicle on map", "EXP: a police marker on it while on duty.");
    pickRow(pMelee, "Melee weapon", "The one the police loadout gives.", kMeleeNames);
    buttonRow(cLoadout, "Police loadout", "EXP: carbine, AZ1200, pistol, stun gun, melee.", true);
    buttonRow(cPutBack, "Put back my weapons", "Gives back what you carried before the loadout.", true);
    buttonRow(cDetain, "Detain", "EXP: who you aim at, or the nearest within 8 m.");
    buttonRow(cOrderAway, "Order away", "EXP: the detained person runs off.");
    buttonRow(cRelease, "Release", "Lets the detained person go and ends a callout.");
    buttonRow(cCallout, "Request a callout", "EXP: a suspect nearby to find and detain.");
    g_gg->set_page(g_mod, nullptr);
    logf("GG Mod (F9) > Addons > Police ready (%s)", g_haveBridge ? "with the LarpCity bridge" : "stock Kerosene: no bridge");
}

// Kerosene's Turn Everything Off.
void KEROSENE_CALL onEffectsOff(void*, const KeroEventV1*) { dutyOffNow(); }
void KEROSENE_CALL onEndDuty(void*) {
    const bool was = g_duty;
    dutyOffNow();
    if (g_api) g_api->notify(g_api->context, was ? "Police: off duty" : "Police: you weren't on duty");
}
void KEROSENE_CALL infoDuty(void*, char* out, uint32_t cap) { snprintf(out, cap, "%s", g_status); }
}  // namespace

extern "C" {
KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_info(KeroseneAddonInfoV1* out) {
    out->abi_major = KEROSENE_ADDON_ABI_MAJOR;
    out->abi_minor = 1;
    snprintf(out->id, sizeof out->id, "io.github.larpcity.gg-police");
    snprintf(out->name, sizeof out->name, "GG Police");
    snprintf(out->version, sizeof out->version, "1.0.0");
    return KEROSENE_OK;
}

KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_init(const KeroseneApiV1* api) {
    if (api->size < sizeof(KeroseneApiV1) || !KEROSENE_API_HAS(api, item_set_saved)) return KEROSENE_UNSUPPORTED_ABI;
    g_api = api;
    void* c = api->context;
    // init runs again when the addon is switched back on: start clean, off duty.
    g_duty = g_noWantedOn = g_ignoreOn = false;
    g_savedMax = -1;
    g_car = g_held = Entity{};
    g_carBlip = 0;
    g_call = Callout{};
    g_pendingKey = 0;
    g_snapHave = false;
    g_snapCount = 0;
    g_lastSlow = -1.0;
    snprintf(g_status, sizeof g_status, "Off duty");
    g_haveBridge = larpbridge::find(api, &g_bridge);
    api->register_tick(c, onTick, nullptr);
    api->subscribe(c, KEROSENE_EVENT_EFFECTS_OFF, onEffectsOff, nullptr);
    api->subscribe(c, KEROSENE_EVENT_ENTITY_SPAWNED, onSpawned, nullptr);

    const KeroMenu page = api->menu_create(c, "GG Police");
    api->add_header(c, page, "LarpCity V2");
    api->add_info(c, page, "Duty", "Go on duty in GG Mod (F9) > Addons > Police.", infoDuty, nullptr);
    api->add_action(c, page, "End Duty", "Off duty at once: everything duty changed is undone.", onEndDuty, nullptr);
    ggRegister();
    return KEROSENE_OK;
}

KEROSENE_EXPORT void KEROSENE_CALL kerosene_addon_shutdown(void) {
    g_live.store(false);
    dutyOffNow();  // both markers, the wanted limit, the police, the people: back as the game had them
    g_cmds.store(0);
    g_api = nullptr;
}
}  // extern "C"
