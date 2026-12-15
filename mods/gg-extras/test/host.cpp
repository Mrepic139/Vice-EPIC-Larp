// Loads GG-Extras.asi with a fake Kerosene, a fake ViceHook (fakehook.cpp) and a fake GG Engine table, and drives the
// aim assist, its tuning sliders, the aim test range and the Realism page through a small made-up world: `test/run.sh`
// and `build.bat test` run it. Kerosene's jobs (the teleports) wait in a queue until the test runs them.
//   host.exe <work folder> <GG-Extras.asi> [v3]      v3: a larp without look_assist (GG Engine version 3)
#include <windows.h>

#include <cmath>
#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

#include "gg_engine.h"
#include "kerosene_addon.h"

#include "../gg_feel_math.h"

namespace {
int g_fails = 0, g_checks = 0;
void ck(bool pass, const char* what) {
    ++g_checks;
    if (!pass) ++g_fails;
    std::printf("%s  %s\n", pass ? "ok  " : "FAIL", what);
}

// ---- the native ids the world answers (as gg_natives.h has them) ------------------------------------------------
enum : uint64_t {
    PLAYER_PED_ID = 0x6471F11FF69D8A77ull, DOES_ENTITY_EXIST = 0xD1F0E9882BD42914ull, IS_ENTITY_A_PED = 0xD225B15A307E896Eull,
    IS_ENTITY_DEAD = 0x18AFB44582A4E077ull, GET_ENTITY_COORDS = 0x6C660BB25792A0F9ull, GET_VEHICLE_PED_IS_USING = 0xE5D157829F6B52FEull,
    GET_ENTITY_SPEED = 0x5ACC207E04945AEFull, GET_ENTITY_MAX_HEALTH = 0x92E8F3C3EA28A89Full, SET_ENTITY_HEALTH = 0x742054EA53D89812ull,
    SET_VEHICLE_ENGINE_ON = 0x3465D18749B305EBull, IS_GAMEPLAY_CAM_RENDERING = 0xB7CB1BED799F158Eull,
    IS_SCREEN_FADED_IN = 0x0430B50DC8065BD9ull, GET_GAMEPLAY_CAM_COORD = 0xF467A691A6ACDFDFull, GET_GAMEPLAY_CAM_ROT = 0xA7D6A859FDAD2D4Aull,
    GET_PLAYER_INDEX = 0x26A8372BB81C7A4Full, IS_PLAYER_FREE_AIMING = 0xB41E31626C906982ull, IS_AIM_CAM_ACTIVE = 0x46F61F889670BA90ull,
    IS_PED_SHOOTING = 0x32F80E5ECB9E97D7ull, IS_PED_IN_COMBAT = 0x9959D871B7A60E03ull, IS_PED_A_PLAYER = 0x73934974EDACB3CBull,
    GET_PED_NEARBY_PEDS = 0x8173B594DC070A03ull, LOS_PROBE = 0x5CE1AA79C886F927ull, GET_SHAPE_TEST_RESULT = 0xAEF704E212175383ull,
    GET_CURRENT_PED_WEAPON = 0x465FE2ABC5781BB4ull, GET_WEAPONTYPE_GROUP = 0xAE6600DA1235EB35ull, IS_PED_DUCKING = 0x4A3A181499F79EF6ull,
    IS_ENTITY_IN_AIR = 0xB68DFF497791C813ull, IS_PED_SWIMMING = 0xED6A4B3D621CD89Cull, GET_ENTITY_HEALTH = 0x158C3F087DC97878ull,
    GET_VEHICLE_ENGINE_HEALTH = 0xBC4DDF7E6F240053ull, GET_VEHICLE_BODY_HEALTH = 0x81CC3E91BDEEC47Aull,
    SET_VEHICLE_STEER_BIAS = 0x1611B03C7B2551EEull, SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER = 0x14308F2177663DBBull,
    // the teleport and the aim test range
    SET_ENTITY_COORDS = 0xF9F5FD94F97BC258ull, GET_ENTITY_HEADING = 0x91D0AAF83DCF226Aull, SET_ENTITY_HEADING = 0xBA3B9AE430D463F9ull,
    GET_GROUND_Z = 0x9CE61954D5D63565ull, HAS_COLLISION_LOADED = 0xAD4630A3414E9FF6ull, GET_OFFSET_IN_WORLD = 0x4F1ED7B7E7660CD7ull,
    GET_ENTITY_MODEL = 0x6DEF2C9A2589560Cull, HAS_MODEL_LOADED = 0x622A2E49ED7C4747ull, FREEZE_ENTITY_POSITION = 0x294E68AB82610485ull,
    SET_ENTITY_INVINCIBLE = 0x3BD903475A3C78C9ull, SET_ENTITY_AS_MISSION_ENTITY = 0xF7D1A79123E63D77ull, DELETE_PED = 0x066C9A3A33F10EBFull,
    DELETE_ENTITY = 0x42E65B68B32C7387ull, SET_BLOCKING_OF_NON_TEMPORARY_EVENTS = 0x9268240B607556B2ull,
};
constexpr uint64_t kPlayerModel = 0x5EED00000000ABCDull;
constexpr uint32_t kPistolGroup = 0x18D5FA97u;  // any number: the world says which group it means

// ---- the world ------------------------------------------------------------------------------------------------
struct Ped {
    float x, y, z;
    bool hostile, dead, exists;
    bool spawned = false, frozen = false, invincible = false, mission = false, calm = false;  // the range's targets
};
constexpr uint64_t kPlayer = 0x10, kCar = 0x20, kPedBase = 0x100;
struct World {
    bool player = true, dead = false, camRenders = true, faded = true, aimCam = false, inCar = false, shooting = false;
    bool inAir = false, swimming = false, blocked = false, probeFails = false;
    float x = 0.f, y = -3.f, z = 1.f, speed = 0.f, heading = 0.f;  // the player
    float camYaw = 0.f, camPitch = 0.f;  // degrees, as the game gives them
    int health = 200, maxHealth = 200;
    uint32_t weapon = 0, group = 0;
    float engine = 1000.f, body = 1000.f;
    std::vector<Ped> peds;
    int nearbyMode = 0;  // 0 the game's array, 1 a null pointer, 2 a pointer to nowhere, 3 a count too large to be true
    uint64_t arr[5 + 2 * 80] = {};
    // what the addon did
    int healthSet = -1, engineOff = 0, engineOn = 0, biasSets = 0, regenSets = 0;
    float bias = 0.f, regen = -1.f;
    std::map<uint64_t, int> calls;
    uint64_t probeTo = 0;
    bool spawnWorks = true;
    int spawns = 0, deletes = 0;
} W;

float fl(uint64_t cell) {
    float f;
    std::memcpy(&f, &cell, 4);
    return f;
}
float hi(uint64_t cell) { return fl(cell >> 32); }
void retF(uint64_t* ret, float f) { std::memcpy(ret, &f, 4); }
void retV(uint64_t* ret, float x, float y, float z) {
    float v[4] = {x, y, z, 0.f};
    std::memcpy(ret, v, 16);
}
Ped* pedOf(uint64_t a) {
    const uint64_t i = a - kPedBase;
    return a >= kPedBase && i < W.peds.size() ? &W.peds[size_t(i)] : nullptr;
}

void native(uint64_t id, const uint64_t* a, int count, uint64_t* ret) {
    ++W.calls[id];
    (void)count;
    switch (id) {
    case PLAYER_PED_ID:
        if (W.player) {
            ret[0] = kPlayer;
            ret[1] = 1;
        }
        break;
    case DOES_ENTITY_EXIST: {
        const Ped* p = pedOf(a[0]);
        ret[0] = (a[0] == kPlayer && W.player) || (a[0] == kCar && W.inCar) || (p && p->exists);
        break;
    }
    case IS_ENTITY_A_PED: ret[0] = a[0] == kPlayer || pedOf(a[0]); break;
    case IS_ENTITY_DEAD: {
        const Ped* p = pedOf(a[0]);
        ret[0] = a[0] == kPlayer ? W.dead : (p && p->dead);
        break;
    }
    case GET_ENTITY_COORDS:
        if (const Ped* p = pedOf(a[0])) retV(ret, p->x, p->y, p->z);
        else retV(ret, W.x, W.y, W.z);
        break;
    case SET_ENTITY_COORDS:  // (entity, x y | z) as GG Extras moves the player
        if (a[0] == kPlayer) {
            W.x = fl(a[2]);
            W.y = hi(a[2]);
            W.z = fl(a[3]);
        }
        break;
    case GET_ENTITY_HEADING: retF(ret, a[0] == kPlayer ? W.heading : 0.f); break;
    case SET_ENTITY_HEADING:
        if (a[0] == kPlayer) W.heading = fl(a[2]);
        break;
    case GET_GROUND_Z:  // flat ground at 0 everywhere, loaded at once
        ret[0] = 1;
        *reinterpret_cast<float*>(a[2]) = 0.f;
        break;
    case HAS_COLLISION_LOADED: ret[0] = 1; break;
    case GET_OFFSET_IN_WORLD:  // the player faces +y (heading 0) in every scene that asks
        retV(ret, W.x + fl(a[2]), W.y + hi(a[2]), W.z + fl(a[3]));
        break;
    case GET_ENTITY_MODEL: ret[0] = a[0] == kPlayer ? kPlayerModel : 0; break;
    case HAS_MODEL_LOADED: ret[0] = a[0] == kPlayerModel; break;
    case FREEZE_ENTITY_POSITION:
        if (Ped* p = pedOf(a[0])) p->frozen = (a[2] & 0xFF) != 0;
        break;
    case SET_ENTITY_INVINCIBLE:
        if (Ped* p = pedOf(a[0])) p->invincible = (a[2] & 0xFF) != 0;
        break;
    case SET_ENTITY_AS_MISSION_ENTITY:
        if (Ped* p = pedOf(a[0])) p->mission = true;
        break;
    case SET_BLOCKING_OF_NON_TEMPORARY_EVENTS:
        if (Ped* p = pedOf(a[0])) p->calm = (a[2] & 0xFF) != 0;
        break;
    case DELETE_PED:
    case DELETE_ENTITY: {  // the address of a cell with the reference: a mission entity goes
        const uint64_t* cell = reinterpret_cast<const uint64_t*>(a[0]);
        Ped* p = cell ? pedOf(cell[0]) : nullptr;
        if (p && p->exists && p->mission) {
            p->exists = false;
            ++W.deletes;
        }
        break;
    }
    case GET_VEHICLE_PED_IS_USING:
        if (W.inCar) {
            ret[0] = kCar;
            ret[1] = 1;
        }
        break;
    case GET_ENTITY_SPEED: retF(ret, W.speed); break;
    case GET_ENTITY_HEALTH: ret[0] = uint32_t(W.health); break;
    case GET_ENTITY_MAX_HEALTH: ret[0] = uint32_t(W.maxHealth); break;
    case SET_ENTITY_HEALTH:
        W.healthSet = int(uint32_t(a[2]));
        W.health = W.healthSet;
        break;
    case SET_VEHICLE_ENGINE_ON: (a[2] & 0xFF) ? ++W.engineOn : ++W.engineOff; break;
    case IS_GAMEPLAY_CAM_RENDERING: ret[0] = W.camRenders; break;
    case IS_SCREEN_FADED_IN: ret[0] = W.faded; break;
    case GET_GAMEPLAY_CAM_COORD: retV(ret, 0.f, 0.f, 1.7f); break;
    case GET_GAMEPLAY_CAM_ROT: retV(ret, W.camPitch, 0.f, W.camYaw); break;
    case GET_PLAYER_INDEX: ret[0] = 0; break;
    case IS_PLAYER_FREE_AIMING: ret[0] = 0; break;
    case IS_AIM_CAM_ACTIVE: ret[0] = W.aimCam; break;
    case IS_PED_SHOOTING: ret[0] = W.shooting; break;
    case IS_PED_IN_COMBAT: {
        const Ped* p = pedOf(a[0]);
        ret[0] = p && p->hostile && a[2] == kPlayer;
        break;
    }
    case IS_PED_A_PLAYER: ret[0] = a[0] == kPlayer; break;
    case GET_PED_NEARBY_PEDS: {
        uint64_t* buf = reinterpret_cast<uint64_t*>(a[2]);
        const size_t n = W.peds.size() < 80 ? W.peds.size() : 80;
        W.arr[2] = W.nearbyMode == 3 ? 0xFFFFFFFFFFull : n;
        for (size_t i = 0; i < n; ++i) {
            W.arr[5 + i * 2] = kPedBase + i;
            W.arr[6 + i * 2] = 1;
        }
        buf[0] = W.nearbyMode == 1 ? 0 : (W.nearbyMode == 2 ? 0x00007FFE12345000ull : reinterpret_cast<uint64_t>(W.arr));
        break;
    }
    case LOS_PROBE:
        ret[0] = 7;
        W.probeTo = a[5] == kPlayer || a[5] == kCar ? 1 : 0;  // the entity left out of the probe is the player or their car
        break;
    case GET_SHAPE_TEST_RESULT: {
        ret[0] = W.probeFails ? 0 : 2;
        uint64_t* hit = reinterpret_cast<uint64_t*>(a[1]);
        uint64_t* end = reinterpret_cast<uint64_t*>(a[2]);
        uint64_t* ent = reinterpret_cast<uint64_t*>(a[4]);
        hit[0] = W.blocked ? 1 : 0;
        if (W.blocked) {  // a wall two metres in front of the camera
            float v[4] = {0.f, 2.f, 1.7f, 0.f};
            std::memcpy(end, v, 16);
            ent[0] = ent[1] = 0;
        }
        break;
    }
    case GET_CURRENT_PED_WEAPON: *reinterpret_cast<uint64_t*>(a[2]) = W.weapon; break;
    case GET_WEAPONTYPE_GROUP: ret[0] = W.group; break;
    case IS_PED_DUCKING: ret[0] = 0; break;
    case IS_ENTITY_IN_AIR: ret[0] = W.inAir; break;
    case IS_PED_SWIMMING: ret[0] = W.swimming; break;
    case GET_VEHICLE_ENGINE_HEALTH: retF(ret, W.engine); break;
    case GET_VEHICLE_BODY_HEALTH: retF(ret, W.body); break;
    case SET_VEHICLE_STEER_BIAS:
        W.bias = fl(a[2]);
        ++W.biasSets;
        break;
    case SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER:
        W.regen = fl(a[1]);
        ++W.regenSets;
        break;
    default: break;  // every other native: zeros
    }
}
int nativeThere(uint64_t) { return 1; }
// ViceHook's spawnPed: a ped that is not fighting anyone, where it was asked for.
int spawned(uint64_t model, const float* at, float, uint64_t* out) {
    if (!W.spawnWorks || model != kPlayerModel) return 0;
    Ped p{at[0], at[1], at[2], false, false, true};
    p.spawned = true;
    W.peds.push_back(p);
    ++W.spawns;
    out[0] = kPedBase + W.peds.size() - 1;
    out[1] = 1;
    return 1;
}
int targetsLeft() {
    int n = 0;
    for (const Ped& p : W.peds)
        if (p.spawned && p.exists) ++n;
    return n;
}

// A ped `dist` metres from the camera, `yaw` degrees left and `pitch` up of straight ahead (+y).
Ped pedAt(float dist, float yaw, float pitch, bool hostile = true) {
    const ggfeel::V3 d = ggfeel::dirOf(ggfeel::Angles{yaw * ggfeel::kRad, pitch * ggfeel::kRad});
    return Ped{d.x * dist, d.y * dist, 1.7f + d.z * dist - 0.3f, hostile, false, true};
}
float angleTo(const Ped& p) {
    const ggfeel::AimOffset o = ggfeel::aimOffset(ggfeel::V3{0.f, 0.f, 1.7f}, ggfeel::Angles{W.camYaw * ggfeel::kRad, W.camPitch * ggfeel::kRad},
                                                  ggfeel::V3{p.x, p.y, p.z + 0.3f});
    return o.angle / ggfeel::kRad;
}

// ---- the fake GG Engine table -----------------------------------------------------------------------------------
struct Control {
    std::string page, label, why, text;
    GgOnInt onInt = nullptr;
    GgOnFloat onFloat = nullptr;
    GgOnPress onPress = nullptr;
    void* user = nullptr;
    float value = 0.f, initial = 0.f, lo = 0.f, hi = 0.f;
};
std::vector<Control> g_controls;
std::string g_page;
bool g_menuOpen = false, g_camLive = true, g_applyTurns = true;
int g_assists = 0, g_cornerSays = 0;
std::string g_corner, g_note;  // the corner line (bench_say) and the last notice, larp's or Kerosene's
float g_lastScale = 1.f, g_lastYaw = 0.f, g_lastPitch = 0.f, g_minScale = 1.f, g_maxTurn = 0.f, g_sumYaw = 0.f, g_sumPitch = 0.f;

int32_t addControl(const char* label, float initial) {
    for (size_t i = 0; i < g_controls.size(); ++i)
        if (g_controls[i].label == label) return int32_t(i);
    Control c;
    c.page = g_page;
    c.label = label;
    c.value = c.initial = initial;
    g_controls.push_back(c);
    return int32_t(g_controls.size() - 1);
}
GgApi g_table;
void makeTable(bool v3) {
    GgApi& t = g_table;
    t.version = v3 ? 3 : 4;
    t.size = v3 ? uint32_t(offsetof(GgApi, look_assist)) : uint32_t(sizeof(GgApi));
    t.register_mod = [](const char*, const char*, const char*, const char*) -> int32_t { return 0; };
    t.add_toggle = [](int32_t, const char* l, const char*, int32_t initial, GgOnInt f, void* u) -> int32_t {
        const int32_t i = addControl(l, float(initial));
        g_controls[size_t(i)].onInt = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_slider = [](int32_t, const char* l, const char*, float lo, float hi, float, float initial, GgOnFloat f, void* u) -> int32_t {
        const int32_t i = addControl(l, initial);
        Control& c = g_controls[size_t(i)];
        c.onFloat = f;
        c.user = u;
        c.lo = lo;
        c.hi = hi;
        return i;
    };
    t.add_choice = [](int32_t, const char* l, const char*, const char* const*, int32_t, int32_t initial, GgOnInt f, void* u) -> int32_t {
        const int32_t i = addControl(l, float(initial));
        g_controls[size_t(i)].onInt = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_button = [](int32_t, const char* l, const char*, GgOnPress f, void* u) -> int32_t {
        const int32_t i = addControl(l, 0.f);
        g_controls[size_t(i)].onPress = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_label = [](int32_t, const char* l, const char* text) -> int32_t {
        const int32_t i = addControl(l, 0.f);
        g_controls[size_t(i)].text = text ? text : "";
        return i;
    };
    t.set_label = [](int32_t c, const char* text) -> int32_t {
        if (c < 0 || size_t(c) >= g_controls.size()) return 0;
        g_controls[size_t(c)].text = text ? text : "";
        return 1;
    };
    t.get_value = [](int32_t c) -> float { return c >= 0 && size_t(c) < g_controls.size() ? g_controls[size_t(c)].value : 0.f; };
    t.set_value = [](int32_t c, float v) -> int32_t {
        if (c < 0 || size_t(c) >= g_controls.size()) return 0;
        g_controls[size_t(c)].value = v;
        return 1;
    };
    t.notify = [](const char* text) { g_note = text ? text : ""; };
    t.menu_open = []() -> int32_t { return g_menuOpen ? 1 : 0; };
    t.fps = []() -> float { return 60.f; };
    t.log = [](const char*) {};
    t.set_page = [](int32_t, const char* p) -> int32_t {
        g_page = p ? p : "";
        return 1;
    };
    t.bench_begin = [](float, const char*) -> int32_t { return 0; };
    t.bench_end = []() -> int32_t { return 0; };
    t.bench_left = []() -> float { return -1.f; };
    t.bench_say = [](const char* text) {
        g_corner = text ? text : "";
        ++g_cornerSays;
    };
    t.overlay_hidden = [](int32_t) {};
    t.photo = []() -> int32_t { return 0; };
    t.photo_filter = [](int32_t) {};
    t.set_disabled = [](int32_t c, const char* why) -> int32_t {
        if (c < 0 || size_t(c) >= g_controls.size()) return 0;
        g_controls[size_t(c)].why = why ? why : "";
        return 1;
    };
    t.look_assist = [](float scale, float yaw, float pitch) -> int32_t {
        if (!g_camLive) return 0;
        ++g_assists;
        g_lastScale = scale;
        g_lastYaw = yaw;
        g_lastPitch = pitch;
        if (scale < g_minScale) g_minScale = scale;
        const float size = std::sqrt(yaw * yaw + pitch * pitch);
        if (size > g_maxTurn || !std::isfinite(size)) g_maxTurn = std::isfinite(size) ? size : 1e9f;
        g_sumYaw += yaw;
        g_sumPitch += pitch;
        if (g_applyTurns) {  // as larp's look hook would: the camera turns by what was asked
            W.camYaw += yaw / ggfeel::kRad;
            W.camPitch += pitch / ggfeel::kRad;
        }
        return 1;
    };
}
void clearAssists() {
    g_assists = 0;
    g_lastScale = g_minScale = 1.f;
    g_lastYaw = g_lastPitch = g_maxTurn = g_sumYaw = g_sumPitch = 0.f;
}
Control* control(const char* label) {
    for (Control& c : g_controls)
        if (c.label == label) return &c;
    return nullptr;
}
void press(const char* label) {
    Control* c = control(label);
    if (!c || !c->onPress) {
        std::printf("FAIL  no button %s\n", label);
        ++g_fails;
        return;
    }
    c->onPress(c->user);
}
void set(const char* label, float v) {
    Control* c = control(label);
    if (!c) {
        std::printf("FAIL  no row %s\n", label);
        ++g_fails;
        return;
    }
    c->value = v;
    if (c->onInt) c->onInt(int32_t(v), c->user);
    if (c->onFloat) c->onFloat(v, c->user);
}

// ---- the fake Kerosene ----------------------------------------------------------------------------------------
KeroTickFn g_tick;
std::string g_dataDir;
std::vector<std::pair<KeroJobFn, void*>> g_jobs;  // posted, not run yet
KeroEventFn g_effectsOff = nullptr;
void runJobs() {
    while (!g_jobs.empty()) {
        const std::pair<KeroJobFn, void*> j = g_jobs.front();
        g_jobs.erase(g_jobs.begin());
        j.first(j.second);
    }
}
void ticks(int count, double dt = 1.0 / 60.0) {
    for (int i = 0; i < count; ++i) g_tick(nullptr, dt);
}
void allOff() {
    for (const char* l : {"Aim assist: slow near targets", "Aim assist: soft pull", "Recoil", "Weapon sway", "Harder falls",
                          "Damage affects driving", "Health regeneration"})
        set(l, 0.f);
    ticks(2);
}
void calmWorld() {
    const std::map<uint64_t, int> none;
    W.player = W.camRenders = W.faded = W.spawnWorks = true;
    W.dead = W.aimCam = W.inCar = W.shooting = W.inAir = W.swimming = W.blocked = W.probeFails = false;
    W.x = 0.f;
    W.y = -3.f;
    W.z = 1.f;
    W.speed = W.heading = 0.f;
    W.spawns = W.deletes = 0;
    W.camYaw = W.camPitch = 0.f;
    W.health = W.maxHealth = 200;
    W.weapon = W.group = 0;
    W.engine = W.body = 1000.f;
    W.peds.clear();
    W.nearbyMode = 0;
    W.healthSet = -1;
    W.engineOff = W.engineOn = W.biasSets = W.regenSets = 0;
    W.calls = none;
    g_menuOpen = false;
    g_camLive = true;
    g_applyTurns = true;
    clearAssists();
}
// The world back to plain play on foot, nobody around, camera straight ahead; and two thirds of a second of it, so
// GG Extras has let go of the last scene's target and weapon.
void calm() {
    calmWorld();
    if (g_tick) ticks(40);
    calmWorld();
}
}  // namespace

extern "C" __declspec(dllexport) const GgApi* gg_get_api(void) { return &g_table; }

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    const bool v3 = argc > 3 && !std::strcmp(argv[3], "v3");
    g_dataDir = std::string(argv[1]) + "\\";
    CreateDirectoryA(argv[1], nullptr);
    SetEnvironmentVariableA("LOCALAPPDATA", argv[1]);
    makeTable(v3);
    const HMODULE hook = LoadLibraryA((g_dataDir + "ViceHook.dll").c_str());
    const HMODULE addon = hook ? LoadLibraryA(argv[2]) : nullptr;
    if (!hook || !addon) {
        std::printf("load failed %lu\n", GetLastError());
        return 2;
    }
    typedef void (*Handler)(uint64_t, const uint64_t*, int, uint64_t*);
    reinterpret_cast<void (*)(Handler, int (*)(uint64_t))>(reinterpret_cast<void*>(GetProcAddress(hook, "setHandler")))(native, nativeThere);
    typedef int (*Spawn)(uint64_t, const float*, float, uint64_t*);
    reinterpret_cast<void (*)(Spawn)>(reinterpret_cast<void*>(GetProcAddress(hook, "setSpawn")))(spawned);

    static KeroseneApiV1 a{};
    a.size = sizeof a;
    a.abi_major = 1;
    a.abi_minor = 1;
    a.kerosene_version = "test";
    a.register_tick = [](void*, KeroTickFn f, void*) -> int32_t {
        g_tick = f;
        return 0;
    };
    a.unregister_addon = [](void*) -> int32_t { return 0; };
    a.post_job = [](void*, const char*, KeroJobFn f, void* u) -> int32_t {
        g_jobs.emplace_back(f, u);
        return 0;
    };
    a.menu_create = [](void*, const char*) -> KeroMenu { return 1; };
    a.menu_set_visible = [](void*, KeroMenu, int32_t) -> int32_t { return 0; };
    a.add_action = [](void*, KeroMenu, const char*, const char*, KeroActionFn, void*) -> KeroItem { return 1; };
    a.add_toggle = [](void*, KeroMenu, const char*, const char*, int32_t, KeroToggleFn, void*) -> KeroItem { return 1; };
    a.add_int = [](void*, KeroMenu, const char*, const char*, int32_t, int32_t, int32_t, int32_t, const char*, KeroIntFn, void*) -> KeroItem { return 1; };
    a.add_float = [](void*, KeroMenu, const char*, const char*, float, float, float, float, const char*, KeroFloatFn, void*) -> KeroItem { return 1; };
    a.add_list = [](void*, KeroMenu, const char*, const char*, const char* const*, uint32_t, int32_t, KeroIntFn, void*) -> KeroItem { return 1; };
    a.add_link = [](void*, KeroMenu, const char*, const char*, KeroMenu) -> KeroItem { return 1; };
    a.add_info = [](void*, KeroMenu, const char*, const char*, KeroTextFn, void*) -> KeroItem { return 1; };
    a.item_set_label = [](void*, KeroItem, const char*) -> int32_t { return 0; };
    a.item_set_badge = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_set_toggle = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_set_int = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_set_float = [](void*, KeroItem, float) -> int32_t { return 0; };
    a.item_set_list = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_remove = [](void*, KeroItem) -> int32_t { return 0; };
    a.notify = [](void*, const char* text) { g_note = text ? text : ""; };
    a.log = [](void*, int32_t, const char*) {};
    a.subscribe = [](void*, uint32_t type, KeroEventFn f, void*) -> int32_t {
        if (type == KEROSENE_EVENT_EFFECTS_OFF) g_effectsOff = f;
        return 1;
    };
    a.unsubscribe = [](void*, int32_t) -> int32_t { return 0; };
    a.menu_clear = [](void*, KeroMenu) -> int32_t { return 0; };
    a.item_set_visible = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_set_description = [](void*, KeroItem, const char*) -> int32_t { return 0; };
    a.get_data_dir = [](void*, char* out, uint32_t cap) -> int32_t {
        std::snprintf(out, cap, "%s", g_dataDir.c_str());
        return 0;
    };
    a.get_state = [](void*) -> uint32_t { return 0; };
    a.add_data = [](void*, int32_t, const char*, const char*, uint64_t) -> int32_t { return 0; };
    a.add_location = [](void*, const char*, float, float, float, const char*, const char*, const char*) -> int32_t { return 0; };
    a.add_header = [](void*, KeroMenu, const char*) -> KeroItem { return 1; };
    a.add_text_input = [](void*, KeroMenu, const char*, const char*, const char*, const char*, KeroStringFn, void*) -> KeroItem { return 1; };
    a.item_set_text = [](void*, KeroItem, const char*) -> int32_t { return 0; };
    a.item_set_saved = [](void*, KeroItem, int32_t) -> int32_t { return 0; };

    const auto init = reinterpret_cast<KeroseneAddonInitFn>(reinterpret_cast<void*>(GetProcAddress(addon, "kerosene_addon_init")));
    const auto shutdown = reinterpret_cast<KeroseneAddonShutdownFn>(reinterpret_cast<void*>(GetProcAddress(addon, "kerosene_addon_shutdown")));
    ck(init && shutdown && init(&a) == 0 && g_tick, "GG Extras loads");

    // ---- the rows
    const char* const kSwitches[] = {"Aim assist: slow near targets", "Aim assist: soft pull", "Recoil", "Weapon sway", "Harder falls", "Damage affects driving"};
    bool there = true, off = true;
    for (const char* l : kSwitches) {
        const Control* c = control(l);
        if (!c || !c->onInt) there = false;
        else if (c->initial != 0.f) off = false;
    }
    ck(there, "the six switches are there");
    ck(off && control("Health regeneration") && control("Health regeneration")->initial == 0.f, "all off at first, health regeneration Normal");
    const char* const kAimRows[] = {"Aim assist: soft pull", "Aim slowdown strength", "Aim pull strength", "Aim assist cone",
                                    "Aim assist range", "Aim assist now", "Go to aim test range", "Leave test range",
                                    "Set test range here"};
    bool onWeapons = true;
    for (const char* l : kAimRows)
        if (!control(l) || control(l)->page != "Weapons") onWeapons = false;
    ck(onWeapons, "the aim assist, its four sliders, its read-out and the test range are on the Weapons page");
    ck(!control("Aim assist strength"), "1.3.0's single strength slider is split in two");
    ck(control("Recoil") && control("Recoil")->page == "Realism" && control("Recoil amount") && control("Recoil amount")->page == "Realism" &&
           control("Harder falls")->page == "Realism" && control("Damage affects driving")->page == "Realism" &&
           control("Weapon sway")->page == "Realism" && control("Health regeneration")->page == "Realism",
       "recoil and the rest are on the Realism page");
    ck(control("Aim slowdown strength")->initial == 0.5f && control("Aim pull strength")->initial == 0.5f &&
           control("Aim assist cone")->initial == 6.f && control("Aim assist range")->initial == 80.f && control("Recoil amount")->initial == 1.f,
       "the sliders start at 0.5, 0.5, 6 degrees, 80 m and 1 (1.3.0's behaviour)");
    ck(control("Aim slowdown strength")->lo == 0.1f && control("Aim slowdown strength")->hi == 1.f && control("Aim pull strength")->lo == 0.1f &&
           control("Aim pull strength")->hi == 1.f && control("Aim assist cone")->lo == 2.f && control("Aim assist cone")->hi == 12.f &&
           control("Aim assist range")->lo == 10.f && control("Aim assist range")->hi == 80.f,
       "the sliders offer only the safe ranges: strengths 0.1 to 1, cone 2 to 12 degrees, range 10 to 80 m");
    bool shortText = true;
    for (const Control& c : g_controls)
        if (c.label.size() > 200) shortText = false;
    ck(shortText, "no label is longer than larp keeps");

    if (v3) {  // a larp without look_assist: the look rows say why, and nothing is ever asked of it
        ck(!control("Aim assist: slow near targets")->why.empty() && !control("Aim assist: soft pull")->why.empty() &&
               !control("Recoil")->why.empty() && !control("Weapon sway")->why.empty() && !control("Recoil amount")->why.empty() &&
               !control("Aim slowdown strength")->why.empty() && !control("Aim pull strength")->why.empty() &&
               !control("Aim assist range")->why.empty(),
           "without look_assist the look rows and the aim sliders are greyed out with why");
        ck(control("Harder falls")->why.empty() && control("Damage affects driving")->why.empty() && control("Health regeneration")->why.empty(),
           "the rows that need no look assist stay usable");
        calm();
        W.peds.push_back(pedAt(20.f, 2.f, 0.f));
        W.aimCam = W.shooting = true;
        W.weapon = 1;
        W.group = kPistolGroup;
        for (const char* l : kSwitches) set(l, 1.f);
        ticks(120);
        ck(g_assists == 0 && W.calls[GET_PED_NEARBY_PEDS] == 0 && W.calls[IS_PED_SHOOTING] == 0, "switched on anyway, they do nothing");
        g_menuOpen = true;
        set("Aim pull strength", 0.9f);
        ticks(20);
        ck(control("Aim assist now")->text.find("no look assist") != std::string::npos, "the read-out row says why, and keeps saying it");
        g_menuOpen = false;
        shutdown();
        std::printf("%d checks, %d failed\n", g_checks, g_fails);
        return g_fails ? 1 : 0;
    }
    bool usable = true;
    for (const char* l : kSwitches)
        if (!control(l)->why.empty()) usable = false;
    ck(usable && control("Health regeneration")->why.empty(), "with every native and look_assist there, no row is greyed out");

    // ---- off: nothing is read
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.shooting = W.aimCam = true;
    ticks(120);
    ck(g_assists == 0 && W.calls[GET_PED_NEARBY_PEDS] == 0 && W.calls[IS_PED_SHOOTING] == 0 && W.calls[IS_ENTITY_IN_AIR] == 0 &&
           W.calls[IS_AIM_CAM_ACTIVE] == 0 && W.calls[GET_VEHICLE_ENGINE_HEALTH] == 0 && W.calls[IS_GAMEPLAY_CAM_RENDERING] <= 1 &&
           W.calls[SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER] == 0 && W.calls[LOS_PROBE] == 0,
       "with every switch off none of their natives is called");

    // ---- on, in a world that answers nothing
    for (const char* l : kSwitches) set(l, 1.f);
    set("Health regeneration", 2.f);
    calm();
    W.player = false;
    ticks(120);
    ck(g_assists == 0 && W.healthSet < 0, "no player ped (loading): nothing happens");
    calm();
    W.dead = true;
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.shooting = true;
    ticks(120);
    ck(g_assists == 0 && W.healthSet < 0, "dead: nothing happens");
    calm();
    W.camRenders = false;
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.aimCam = W.shooting = true;
    W.weapon = 1;
    W.group = kPistolGroup;
    ticks(120);
    ck(g_assists == 0, "a cutscene (the gameplay camera does not render): nothing happens");
    W.camRenders = true;
    W.faded = false;
    ticks(120);
    ck(g_assists == 0, "a faded screen: nothing happens");
    W.faded = true;
    g_menuOpen = true;
    ticks(120);
    ck(g_assists == 0, "a GG menu open: nothing happens");
    g_menuOpen = false;
    ticks(60);
    ck(g_assists > 0, "back in play, it works again");
    for (int mode = 1; mode <= 3; ++mode) {
        calm();
        W.nearbyMode = mode;
        W.peds.push_back(pedAt(20.f, 2.f, 0.f));
        W.aimCam = true;
        set("Recoil", 0.f);
        set("Weapon sway", 0.f);
        ticks(60);
        if (mode == 1) ck(g_assists == 0, "no nearby-peds array (null): no target, no crash");
        if (mode == 2) ck(g_assists == 0, "a nearby-peds pointer to nowhere: no target, no crash");
        if (mode == 3) ck(g_assists > 0 && W.calls[DOES_ENTITY_EXIST] < 400, "a count too large to be true: 64 entries are read at most");
    }
    set("Recoil", 1.f);
    set("Weapon sway", 1.f);
    calm();
    allOff();

    // ---- aim assist: slow near a target
    calm();
    set("Aim assist: slow near targets", 1.f);
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    ticks(60);
    ck(g_assists > 0 && g_minScale < 1.f && g_minScale >= 0.55f && g_maxTurn == 0.f, "near an attacker the look slows, and nothing turns the view");
    const float slowAt2 = g_lastScale;
    calm();
    W.peds.push_back(pedAt(20.f, 0.2f, 0.f));
    ticks(60);
    ck(g_lastScale < slowAt2 && g_lastScale >= 0.77f, "more on the target than beside it, and at half strength at most by 22.5 %");
    set("Aim slowdown strength", 1.f);
    ticks(1);
    ck(g_lastScale < 0.6f && g_lastScale >= 0.55f, "the slowdown slider at 1 slows it to 55 %, from the next frame");
    set("Aim slowdown strength", 0.1f);
    ticks(1);
    ck(g_lastScale > 0.95f && g_lastScale < 1.f, "at 0.1 it slows the look only a little");
    set("Aim slowdown strength", 7.f);  // a kept value out of range (an edited menu_style.ini)
    ticks(1);
    ck(g_lastScale >= 0.55f && g_lastScale < 0.6f && g_minScale >= 0.25f, "a value past the slider's end is held to 1: never slower than 55 %");
    set("Aim slowdown strength", 0.5f);
    set("Aim pull strength", 1.f);
    ticks(1);
    ck(g_lastScale > slowAt2 - 0.3f && g_lastScale >= 0.77f && g_maxTurn == 0.f, "the pull slider leaves the slowdown alone");
    set("Aim pull strength", 0.5f);
    calm();
    W.peds.push_back(pedAt(50.f, 0.5f, 0.f));
    ticks(20);
    ck(g_assists > 0, "an attacker 50 m away is assisted within the default 80 m");
    set("Aim assist range", 40.f);
    clearAssists();
    ticks(1);
    ck(g_assists == 0, "the range slider at 40 m lets them go from the next frame");
    ticks(20);
    ck(g_assists == 0, "and the next scans pass them over");
    set("Aim assist range", 60.f);
    ticks(20);
    ck(g_assists > 0, "at 60 m they are taken in again");
    set("Aim assist range", 80.f);
    calm();
    W.peds.push_back(pedAt(20.f, 9.f, 0.f));
    ticks(60);
    ck(g_assists == 0, "an attacker outside the cone: nothing");
    set("Aim assist cone", 12.f);
    ticks(60);
    ck(g_assists > 0, "the cone slider at 12 degrees takes them in");
    set("Aim assist cone", 6.f);
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f, false));
    ticks(60);
    ck(g_assists == 0, "someone who is not fighting you: nothing");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.peds[0].dead = true;
    ticks(60);
    ck(g_assists == 0, "a dead attacker: nothing");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.blocked = true;
    ticks(60);
    ck(g_assists == 0 && W.calls[LOS_PROBE] > 0, "an attacker behind a wall: nothing");
    ck(W.probeTo == 1, "the line of sight leaves the player out");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.probeFails = true;
    ticks(60);
    ck(g_assists == 0, "a line-of-sight probe that does not answer counts as blocked");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    W.inCar = true;
    ticks(60);
    ck(g_assists == 0 && W.calls[GET_PED_NEARBY_PEDS] == 0, "in a vehicle, not aiming: nothing, not even a scan");
    W.aimCam = true;
    ticks(60);
    ck(g_assists > 0 && g_minScale < 1.f, "in a vehicle, aiming: it works");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    g_camLive = false;
    ticks(60);
    ck(g_assists == 0, "while larp says the mouse does not turn the camera, nothing is taken");
    calm();
    W.peds.push_back(pedAt(20.f, 2.f, 0.f));
    ticks(30);
    const int before = g_assists;
    W.peds[0].exists = false;
    ticks(30);
    ck(before > 0 && g_assists <= before + 8, "a target that is gone is let go of");
    // Many peds around: a scan reads at most 64 of them, and takes at most 12 candidates.
    calm();
    for (int i = 0; i < 80; ++i) W.peds.push_back(pedAt(30.f, 40.f + float(i), 0.f));
    W.peds[70] = pedAt(20.f, 1.f, 0.f);
    W.peds[10] = pedAt(20.f, 2.f, 0.f);
    ticks(8);
    ck(W.calls[DOES_ENTITY_EXIST] <= 64 * 2 + 40 && g_assists > 0, "a crowd: one scan reads 64 peds at most");
    allOff();

    // ---- aim assist: the soft pull
    calm();
    set("Aim assist: soft pull", 1.f);
    W.peds.push_back(pedAt(20.f, 3.f, 1.f));
    ticks(120);
    ck(g_assists == 0, "not aiming: no pull");
    W.aimCam = true;
    const float start = angleTo(W.peds[0]);
    float last = start;
    bool closer = true;
    for (int i = 0; i < 400; ++i) {
        ticks(1);
        const float now = angleTo(W.peds[0]);
        if (now > last + 1e-4f) closer = false;
        last = now;
    }
    ck(g_assists > 0 && closer && last < 1.0f && last > 0.5f, "aiming: the crosshair drifts onto the edge of the target and stops there");
    ck(g_maxTurn <= 0.25f * ggfeel::kRad && g_minScale == 1.f, "never more than a quarter degree in a frame, and the look speed is left alone");
    ck(W.camYaw > 2.f && W.camYaw < 3.f && W.camPitch > 0.5f && W.camPitch < 1.f, "towards the target: left and up");
    float moved[2] = {0.f, 0.f};
    float worst = 0.f;
    for (int k = 0; k < 2; ++k) {
        calm();
        W.aimCam = true;
        W.peds.push_back(pedAt(20.f, 5.f, 0.f));
        set("Aim pull strength", k == 0 ? 0.2f : 1.f);
        ticks(30);
        moved[k] = W.camYaw;
        ticks(1, 5.0);  // and a hitch
        if (g_maxTurn > worst) worst = g_maxTurn;
    }
    set("Aim pull strength", 0.5f);
    ck(moved[0] > 0.f && moved[1] > moved[0] * 2.f, "the pull slider at 1 draws far harder than at 0.2, from the frame it moves");
    ck(worst <= ggfeel::kLookAssistMaxTurn, "at full pull, even in a hitch, no turn is past look_assist's 0.03 radians");
    calm();
    W.aimCam = true;
    W.peds.push_back(pedAt(20.f, -4.f, 0.f));
    W.peds.push_back(pedAt(20.f, 1.5f, 0.f));
    ticks(400);
    ck(W.camYaw > 0.5f && W.camYaw < 1.5f, "of two attackers, the one nearer the crosshair");
    calm();
    W.aimCam = true;
    W.peds.push_back(pedAt(20.f, 3.f, 0.f));
    ticks(1, 5.0);
    ticks(1, 5.0);
    ck(g_maxTurn <= 1.5f * ggfeel::kRad, "a hitch of five seconds turns the view by a degree and a half at most");
    allOff();

    // ---- recoil
    calm();
    set("Recoil", 1.f);
    W.weapon = 1;
    W.group = kPistolGroup;
    ticks(60);
    ck(g_assists == 0, "not shooting: no recoil");
    W.shooting = true;
    ticks(3);
    W.shooting = false;
    ticks(300);
    const ggfeel::RecoilProfile other = ggfeel::recoilProfile(ggfeel::kOtherGun);
    ck(g_assists > 0 && W.camPitch > 0.f && W.camPitch < other.kick / ggfeel::kRad, "a shot kicks the view up, and it comes part of the way back");
    ck(g_maxTurn < other.kick * 0.6f && g_minScale == 1.f, "over several frames, with the look speed left alone");
    const int after = g_assists;
    ticks(120);
    ck(g_assists == after, "then it rests");
    calm();
    W.weapon = 0;
    W.shooting = true;
    ticks(60);
    ck(g_assists == 0, "no weapon in hand: no recoil");
    calm();
    W.weapon = 1;
    W.group = kPistolGroup;
    W.shooting = true;
    set("Recoil amount", 2.f);
    ticks(120);
    const float two = W.camPitch;
    calm();
    W.weapon = 1;
    W.group = kPistolGroup;
    W.shooting = true;
    set("Recoil amount", 1.f);
    ticks(120);
    ck(two > W.camPitch * 1.5f && W.camPitch > 1.f, "holding the trigger climbs, and the amount slider at 2 climbs about twice as far");
    ck(g_maxTurn < 0.5f * ggfeel::kRad, "no frame of it turns more than half a degree");
    allOff();

    // ---- weapon sway
    calm();
    set("Weapon sway", 1.f);
    W.speed = 5.f;
    ticks(120);
    ck(g_assists == 0, "not aiming: no sway");
    W.aimCam = true;
    ticks(600);
    ck(g_assists > 0 && std::fabs(W.camYaw) < 0.6f && std::fabs(W.camPitch) < 0.6f && g_maxTurn < 0.1f * ggfeel::kRad, "aiming and moving: the view sways within half a degree, slowly");
    W.aimCam = false;
    ticks(120);
    ck(std::fabs(W.camYaw) < 0.01f && std::fabs(W.camPitch) < 0.01f, "let go of aim: the view is back where it was");
    allOff();

    // ---- harder falls
    calm();
    set("Harder falls", 1.f);
    W.inAir = true;
    W.z = 3.f;
    ticks(5);
    W.inAir = false;
    W.z = 1.f;
    ticks(5);
    ck(W.healthSet < 0, "a 2 m drop costs nothing");
    W.inAir = true;
    W.z = 9.75f;
    ticks(5);
    W.inAir = false;
    W.z = 1.f;
    ticks(5);
    ck(W.healthSet == 100, "an 8.75 m drop costs half of full health");
    calm();
    W.inAir = true;
    W.z = 31.f;
    ticks(5);
    W.inAir = false;
    W.swimming = true;
    W.z = 1.f;
    ticks(5);
    ck(W.healthSet < 0, "landing in water costs nothing");
    calm();
    W.inAir = true;
    W.z = 31.f;
    ticks(5);
    W.inCar = true;
    ticks(2);
    W.inCar = false;
    W.inAir = false;
    W.z = 1.f;
    ticks(5);
    ck(W.healthSet < 0, "a fall that ends in a vehicle costs nothing");
    calm();
    W.inAir = true;
    W.z = 31.f;
    ticks(5);
    W.inAir = false;
    W.z = 1.f;
    ticks(5);
    ck(W.healthSet == 0, "a 30 m drop is deadly");
    allOff();

    // ---- damage affects driving
    calm();
    set("Damage affects driving", 1.f);
    W.inCar = true;
    ticks(3600);
    ck(W.engineOff == 0 && W.bias == 0.f, "a sound vehicle drives as ever");
    W.engine = 100.f;
    W.body = 300.f;
    ticks(3600);
    ck(W.engineOff > 2 && W.engineOn > 2, "a wrecked engine cuts out now and then and starts again");
    ck(std::fabs(W.bias) > 0.05f && std::fabs(W.bias) <= ggfeel::kPullMost, "a battered body pulls the steering to one side");
    W.engine = W.body = 1000.f;
    ticks(600);
    ck(W.bias == 0.f, "repaired, it steers straight again");
    W.body = 300.f;
    ticks(60);
    set("Damage affects driving", 0.f);
    ticks(2);
    ck(W.bias == 0.f, "switched off, the steering is straight again");
    allOff();

    // ---- health regeneration
    calm();
    set("Health regeneration", 2.f);
    ticks(40);
    ck(W.regen == 0.f && W.regenSets >= 1, "None: the recharge multiplier is 0");
    set("Health regeneration", 1.f);
    ticks(40);
    ck(W.regen == 0.5f, "Half: 0.5");
    set("Health regeneration", 0.f);
    ticks(2);
    const int sets = W.regenSets;
    ticks(120);
    ck(W.regen == 1.f && W.regenSets == sets, "Normal: 1 again, once, and then it is left alone");

    // ---- the read-out while tuning
    calm();
    allOff();
    calm();
    g_corner.clear();
    g_cornerSays = 0;
    ticks(10);
    ck(g_cornerSays == 0, "nothing in the corner while nobody tunes and nobody is on the range");
    set("Aim assist: slow near targets", 1.f);
    set("Aim slowdown strength", 0.8f);
    ticks(1);
    ck(g_corner.find("slow 0.80 pull 0.50 cone 6 range 80 m") != std::string::npos && g_corner.find("( ) idle") != std::string::npos,
       "a slider moved: the corner says the values at once, and that the assist is idle");
    W.peds.push_back(pedAt(20.f, 1.f, 0.f));
    ticks(10);
    ck(g_corner.find("(*) engaged") != std::string::npos, "an attacker near the crosshair: the dot says engaged");
    ck(control("Aim assist now")->text.find("Slow 0.80 (look to 64 % on target)") != std::string::npos &&
           control("Aim assist now")->text.find("engaged") != std::string::npos,
       "F9's Aim assist now says the same");
    W.peds[0].exists = false;
    ticks(40);
    ck(g_corner.find("( ) idle") != std::string::npos, "the attacker gone: idle again");
    set("Aim assist: slow near targets", 0.f);
    ticks(2);
    ck(g_corner.find("( ) off") != std::string::npos, "both switches off: it says so");
    const int says = g_cornerSays;
    ticks(30);
    ck(g_cornerSays == says, "nothing changing: the corner is not written again");
    set("Aim slowdown strength", 0.5f);
    ticks(400);  // the five seconds of tuning, in the game's frames
    ck(g_corner.empty(), "five seconds after the last slider moved, the line is gone");

    // ---- the aim test range
    calm();
    allOff();
    calm();
    press("Set test range here");  // the range is where the player stands now: (0, -3), in front of the camera
    ticks(1);
    ck(g_note.find("range is here") != std::string::npos, "Set test range here keeps the spot");
    W.x = 500.f;
    W.y = 400.f;
    W.z = 10.f;
    W.heading = 77.f;
    g_jobs.clear();
    press("Go to aim test range");
    ticks(1);
    ck(g_jobs.size() == 1, "Go to aim test range posts one teleport");
    press("Go to aim test range");
    ticks(1);
    ck(g_jobs.size() == 1 && g_note.find("still teleporting") != std::string::npos, "pressed again while it runs: refused");
    W.peds.push_back(pedAt(20.f, 2.f, 0.f, false));  // someone who is not fighting you
    runJobs();
    ticks(2);
    ck(std::fabs(W.x) < 0.01f && std::fabs(W.y + 3.f) < 0.01f && std::fabs(W.z - 1.f) < 0.01f && W.heading == 0.f,
       "landed on the range's spot, on the ground, facing its way");
    ck(W.spawns == 3 && targetsLeft() == 3, "three targets are put down");
    bool held = true, ahead = true;
    const float marks[3] = {10.f, 25.f, 50.f};
    int t = 0;
    for (const Ped& p : W.peds) {
        if (!p.spawned) continue;
        if (!p.frozen || !p.invincible || !p.mission || !p.calm || p.hostile) held = false;
        if (std::fabs(p.y - (-3.f + marks[t])) > 0.01f || std::fabs(p.x) > 0.01f || std::fabs(p.z - 0.5f) > 0.01f) ahead = false;
        ++t;
    }
    ck(held, "each held still, unhurt, the game's hands off it, and fighting nobody");
    ck(ahead, "at 10, 25 and 50 m straight ahead, on the ground");
    ck(g_note.find("targets ahead") != std::string::npos, "and you are told");
    ck(g_corner.find("Aim: slow 0.50 pull 0.50") != std::string::npos && g_corner.find("crosshair >100 m") != std::string::npos,
       "on the range the corner shows the values and the crosshair's distance");
    set("Aim assist cone", 11.5f);
    ticks(1);
    ck(g_corner.find("cone 11.5 range 80 m | ( ) off | crosshair >100 m") != std::string::npos && g_corner.size() <= 80,
       "its longest line fits the 80 characters larp shows");
    set("Aim assist cone", 6.f);
    W.blocked = true;  // a wall 2 m ahead
    ticks(20);
    ck(g_corner.find("crosshair 2 m") != std::string::npos, "the crosshair on a wall 2 m away: 2 m");
    W.blocked = false;
    set("Aim assist: slow near targets", 1.f);
    clearAssists();
    ticks(20);
    ck(g_assists > 0 && g_minScale < 1.f, "on the range, someone who is not fighting you counts as a target");
    ck(g_corner.find("(*) engaged") != std::string::npos, "and the corner's dot says engaged");
    // A benchmark under way: the range's buttons are refused, the targets stay.
    press("Run benchmark (60 s)");
    ticks(1);
    const size_t jobs = g_jobs.size();
    press("Leave test range");
    ticks(1);
    ck(g_jobs.size() == jobs && g_note.find("benchmark is running") != std::string::npos && targetsLeft() == 3,
       "during a benchmark Leave test range is refused, and nothing is deleted");
    press("Run benchmark (60 s)");  // stops it
    ticks(1);
    runJobs();
    ticks(2);
    // Leave: back where you were, the targets deleted.
    press("Leave test range");
    ticks(1);
    ck(targetsLeft() == 0 && W.deletes == 3, "Leave test range deletes the targets");
    runJobs();
    ticks(2);
    ck(std::fabs(W.x - 500.f) < 0.01f && std::fabs(W.y - 400.f) < 0.01f && std::fabs(W.z - 10.f) < 0.01f && W.heading == 77.f,
       "and puts you back where you were, facing the same way");
    clearAssists();
    ticks(20);
    ck(g_assists == 0, "off the range, someone who is not fighting you is no target again");
    ck(g_corner.empty(), "the corner line is gone");
    press("Leave test range");
    ticks(1);
    ck(g_jobs.empty() && g_note.find("not on the aim test range") != std::string::npos, "Leave test range off the range does nothing");
    set("Aim assist: slow near targets", 0.f);
    // Going while a benchmark runs: refused.
    press("Run benchmark (60 s)");
    ticks(1);
    g_jobs.clear();  // the benchmark's own job, never run: it stays under way
    press("Go to aim test range");
    ticks(1);
    ck(g_jobs.empty() && g_note.find("benchmark is running") != std::string::npos, "during a benchmark Go to aim test range is refused");
    press("Run benchmark (60 s)");
    ticks(1);
    if (g_effectsOff) g_effectsOff(nullptr, nullptr);  // Turn Everything Off ends the benchmark that never ran
    ticks(2);
    // Wandering off, and Turn Everything Off: the targets go.
    W.x = 500.f;
    W.y = 400.f;
    press("Go to aim test range");
    ticks(1);
    runJobs();
    ticks(2);
    ck(targetsLeft() == 3, "back on the range: three targets again");
    W.x = 0.f;
    W.y = 300.f;  // 303 m from the range
    ticks(40);  // it looks at where you are twice a second
    ck(targetsLeft() == 0 && g_note.find("left the aim test range") != std::string::npos, "more than 250 m away: the range ends, the targets go");
    W.x = 500.f;
    W.y = 400.f;
    press("Go to aim test range");
    ticks(1);
    runJobs();
    ticks(2);
    ck(g_effectsOff && targetsLeft() == 3, "on the range once more");
    g_effectsOff(nullptr, nullptr);
    ticks(2);
    ck(targetsLeft() == 0 && g_corner.empty(), "Turn Everything Off: the targets are deleted and the corner line is gone");
    // ViceHook can't spawn: the range works without targets, and says so.
    W.spawnWorks = false;
    W.x = 500.f;
    W.y = 400.f;
    press("Go to aim test range");
    ticks(1);
    runJobs();
    ticks(2);
    ck(targetsLeft() == 0 && g_note.find("no targets") != std::string::npos && std::fabs(W.x) < 0.01f,
       "spawning refused: on the range without targets, and told why");
    W.peds.push_back(pedAt(20.f, 2.f, 0.f, false));
    set("Aim assist: slow near targets", 1.f);
    clearAssists();
    ticks(20);
    ck(g_assists > 0, "anyone there is still a target (peds spawned with Kerosene)");
    set("Aim assist: slow near targets", 0.f);
    press("Leave test range");
    ticks(1);
    runJobs();
    ticks(2);
    W.spawnWorks = true;

    // ---- GG Extras switched off in Kerosene: everything is handed back (on the test range: its targets deleted)
    calm();
    W.x = 500.f;
    W.y = 400.f;
    press("Go to aim test range");
    ticks(1);
    runJobs();
    ticks(2);
    const int rangeTargets = targetsLeft();
    set("Damage affects driving", 1.f);
    set("Health regeneration", 2.f);
    W.inCar = true;
    W.body = 300.f;
    ticks(60);
    shutdown();
    ck(W.bias == 0.f && W.regen == 1.f, "switched off in Kerosene: the steering and the health regeneration are the game's again");
    ck(rangeTargets == 3 && targetsLeft() == 0, "and the test range's targets are deleted");

    std::printf("%d checks, %d failed\n", g_checks, g_fails);
    return g_fails ? 1 : 0;
}
