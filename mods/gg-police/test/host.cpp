// Loads GG-Police.asi with a fake Kerosene, a fake ViceHook (../gg-extras/test/fakehook.cpp) and a fake GG Engine
// table, and plays the Police rows through a small made-up world: `test/run.sh` and `build.bat test` run it.
//   host.exe <work folder> <GG-Police.asi> [bridge]
//     bridge: a Kerosene with the LarpCity bridge (../gg-extras/test/fakekerosene.cpp, loaded as Kerosene.asi);
//     without it, stock Kerosene: the rows that need the bridge must be greyed out and never call it.
#include <windows.h>

#include <cmath>
#include <cstdio>
#include <cstring>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "gg_engine.h"
#include "kerosene_addon.h"
#include "larp_bridge.h"

namespace {
int g_fails = 0, g_checks = 0;
void ck(bool pass, const char* what) {
    ++g_checks;
    if (!pass) ++g_fails;
    std::printf("%s  %s\n", pass ? "ok  " : "FAIL", what);
}

// ---- the native ids the world answers ---------------------------------------------------------------------------
enum : uint64_t {
    PLAYER_PED_ID = 0x6471F11FF69D8A77ull, DOES_ENTITY_EXIST = 0xD1F0E9882BD42914ull, IS_ENTITY_A_PED = 0xD225B15A307E896Eull,
    IS_ENTITY_DEAD = 0x18AFB44582A4E077ull, GET_ENTITY_COORDS = 0x6C660BB25792A0F9ull, GET_VEHICLE_PED_IS_USING = 0xE5D157829F6B52FEull,
    IS_SCREEN_FADED_IN = 0x0430B50DC8065BD9ull, GET_IS_LOADING_SCREEN_ACTIVE = 0x6F9A64F38E2B40A7ull,
    IS_PLAYER_SWITCH_IN_PROGRESS = 0xAD6886E212DF34E0ull, GET_PLAYER_INDEX = 0x26A8372BB81C7A4Full,
    IS_PED_A_PLAYER = 0x73934974EDACB3CBull, GET_PED_NEARBY_PEDS = 0x8173B594DC070A03ull,
    SET_MAX_WANTED_LEVEL = 0x11DC91E6D75B42D3ull, GET_MAX_WANTED_LEVEL = 0x1D4867B52FB3052Eull,
    CLEAR_PLAYER_WANTED_LEVEL = 0x6D738559B1B46693ull, GET_PLAYER_WANTED_LEVEL = 0xF6740262543ACD06ull,
    SET_DISABLE_PLAYER_WANTED_LEVEL = 0xC6E004E4798B2EC7ull, SET_POLICE_IGNORE_PLAYER = 0x3CDC5451252F7504ull,
    BLIP_ADD_FOR_COORDS = 0x09692FFDAAB262ACull, DOES_BLIP_EXIST = 0xBF7F4C4E327D05E8ull, SET_BLIP_COORDS = 0x1DC2B631B0098B0Aull,
    REMOVE_BLIP = 0xB8555AB50D3C3625ull, SET_PED_INTO_VEHICLE = 0x61E3F9C208A4F29Dull, IS_VEHICLE_SEAT_FREE = 0x355B131B1FAD3E4Eull,
    SET_VEHICLE_FIXED = 0x562E51A9867EED7Dull, CLEAR_PED_TASKS = 0xE9500D321E10C3EDull,
    SET_BLOCKING_OF_NON_TEMPORARY_EVENTS = 0x9268240B607556B2ull, SET_PED_KEEP_TASK = 0xF043FD1068E2C789ull,
    TASK_HANDS_UP = 0x865806EF0D154CE6ull, TASK_FLEE_PED = 0x9202831602BAE8A5ull,
    GET_ENTITY_PLAYER_IS_FREE_AIMING_AT = 0xF47CF152597E83EEull, GET_ENTITY_POPULATION_TYPE = 0x492847A4521D779Dull,
    IS_PED_IN_ANY_VEHICLE = 0xE2DA35F466854298ull, IS_ENTITY_A_VEHICLE = 0xA03313B33C26950Bull,
    GET_ENTITY_MODEL = 0x6DEF2C9A2589560Cull, IS_PED_HUMAN = 0x566D8862467FF9E2ull,
    GET_CLOSEST_VEHICLE = 0xC9BAE7E4AD0BA2FCull, GET_CLOSEST_PED = 0x58807E9B3CC54789ull,
};
// What the addon changes in the game: none of these may run while there is no player, it is dead or loading.
const uint64_t kActions[] = {SET_MAX_WANTED_LEVEL, CLEAR_PLAYER_WANTED_LEVEL, SET_DISABLE_PLAYER_WANTED_LEVEL,
                             SET_POLICE_IGNORE_PLAYER, BLIP_ADD_FOR_COORDS, SET_BLIP_COORDS, REMOVE_BLIP,
                             SET_PED_INTO_VEHICLE, SET_VEHICLE_FIXED, CLEAR_PED_TASKS, SET_BLOCKING_OF_NON_TEMPORARY_EVENTS,
                             SET_PED_KEEP_TASK, TASK_HANDS_UP, TASK_FLEE_PED, GET_PED_NEARBY_PEDS,
                             GET_ENTITY_PLAYER_IS_FREE_AIMING_AT};
constexpr uint64_t kStanier = 0xBF0A70C52349C98Full, kBuzzard = 0x964E35F77D2E6F77ull;
uint32_t joaat(const char* s) {
    uint32_t h = 0;
    for (; *s; ++s) {
        const char c = (*s >= 'A' && *s <= 'Z') ? char(*s - 'A' + 'a') : *s;
        h += uint8_t(c);
        h += h << 10;
        h ^= h >> 6;
    }
    h += h << 3;
    h ^= h >> 11;
    h += h << 15;
    return h;
}

// ---- the world ------------------------------------------------------------------------------------------------
struct Ped {
    float x = 0, y = 0, z = 1;
    bool exists = true, dead = false, player = false, inCar = false;
    bool human = true;  // false: a dog, a bird
    bool ped = true;  // false: the game reused the handle for something that isn't a person
    uint32_t pop = 4;  // the street's own people
    bool blocking = false, keep = false;
    int handsUp = 0, flee = 0, cleared = 0, handsMs = 0;
};
struct Blip {
    uint32_t style;
    float x, y;
};
constexpr uint64_t kJason = 0x5EED00000000ABCDull, kLucia = 0x5EED00000000DCBAull;  // made up: two characters
constexpr uint64_t kPlayer = 0x10, kCar = 0x20, kOtherCar = 0x30, kPedBase = 0x100;
struct World {
    bool player = true, dead = false, faded = true, loading = false, switching = false;
    float x = 0.f, y = 0.f, z = 1.f;
    bool inCar = false, carExists = false, carDead = false, driverFree = true;
    uint64_t who = kJason;  // the character played
    uint64_t carModel = 0;  // the model of the vehicle behind the handle kCar
    float cx = 10.f, cy = 0.f;
    int wanted = 0, maxWanted = 5, seat = 99;
    bool wantedOff = false, ignored = false;
    uint64_t aimed = 0;
    std::vector<Ped> peds;
    int nearbyMode = 0;  // 0 the game's array, 1 a null pointer, 2 a pointer to nowhere, 3 a count too large to be true
    uint64_t arr[5 + 2 * 80] = {};
    std::map<int, Blip> blips;
    int nextBlip = 100, blipRemoves = 0, badRemoves = 0, badMoves = 0, fixed = 0;
    std::map<uint64_t, int> calls;
} W;

float fl(uint64_t cell) {
    float f;
    std::memcpy(&f, &cell, 4);
    return f;
}
float hi(uint64_t cell) { return fl(cell >> 32); }
void retV(uint64_t* ret, float x, float y, float z) {
    float v[4] = {x, y, z, 0.f};
    std::memcpy(ret, v, 16);
}
Ped* pedOf(uint64_t a) {
    const uint64_t i = a - kPedBase;
    return a >= kPedBase && i < W.peds.size() ? &W.peds[size_t(i)] : nullptr;
}

int g_closest = 0;  // GET_CLOSEST_VEHICLE / GET_CLOSEST_PED, over the whole run
void native(uint64_t id, const uint64_t* a, int count, uint64_t* ret) {
    ++W.calls[id];
    (void)count;
    if (id == GET_CLOSEST_VEHICLE || id == GET_CLOSEST_PED) ++g_closest;
    Ped* p = pedOf(a[0]);
    switch (id) {
    case PLAYER_PED_ID:
        if (W.player) {
            ret[0] = kPlayer;
            ret[1] = 1;
        }
        break;
    case DOES_ENTITY_EXIST: ret[0] = (a[0] == kPlayer && W.player) || (a[0] == kCar && W.carExists) || (p && p->exists); break;
    case IS_ENTITY_A_PED: ret[0] = a[0] == kPlayer || (p && p->ped); break;
    case IS_ENTITY_A_VEHICLE: ret[0] = a[0] == kCar && W.carExists; break;
    case GET_ENTITY_MODEL: ret[0] = a[0] == kPlayer ? W.who : a[0] == kCar && W.carExists ? W.carModel : 0; break;
    case IS_PED_HUMAN: ret[0] = a[0] == kPlayer || (p && p->human); break;
    case IS_ENTITY_DEAD: ret[0] = a[0] == kPlayer ? W.dead : a[0] == kCar ? W.carDead : (p && p->dead); break;
    case IS_PED_A_PLAYER: ret[0] = a[0] == kPlayer || (p && p->player); break;
    case GET_ENTITY_COORDS:
        if (p) retV(ret, p->x, p->y, p->z);
        else if (a[0] == kCar || (a[0] == kPlayer && W.inCar)) retV(ret, W.cx, W.cy, 1.f);
        else retV(ret, W.x, W.y, W.z);
        break;
    case GET_VEHICLE_PED_IS_USING:
        if ((a[0] == kPlayer && W.inCar) || (p && p->inCar)) {
            ret[0] = a[0] == kPlayer ? kCar : kOtherCar;
            ret[1] = 1;
        }
        break;
    case IS_PED_IN_ANY_VEHICLE: ret[0] = a[0] == kPlayer ? W.inCar : (p && p->inCar); break;
    case IS_SCREEN_FADED_IN: ret[0] = W.faded; break;
    case GET_IS_LOADING_SCREEN_ACTIVE: ret[0] = W.loading; break;
    case IS_PLAYER_SWITCH_IN_PROGRESS: ret[0] = W.switching; break;
    case GET_PLAYER_INDEX: ret[0] = 0; break;
    case GET_ENTITY_PLAYER_IS_FREE_AIMING_AT: {
        uint64_t* out = reinterpret_cast<uint64_t*>(a[1]);
        out[0] = W.aimed;
        out[1] = W.aimed ? 1 : 0;
        ret[0] = W.aimed != 0;
        break;
    }
    case GET_ENTITY_POPULATION_TYPE: ret[0] = p ? p->pop : 0; break;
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
    case SET_MAX_WANTED_LEVEL: W.maxWanted = int(uint32_t(a[0])); break;
    case GET_MAX_WANTED_LEVEL: ret[0] = uint32_t(W.maxWanted); break;
    case CLEAR_PLAYER_WANTED_LEVEL: W.wanted = 0; break;
    case GET_PLAYER_WANTED_LEVEL: ret[0] = uint32_t(W.wanted); break;
    case SET_DISABLE_PLAYER_WANTED_LEVEL: W.wantedOff = (a[2] & 0xFF) != 0; break;
    case SET_POLICE_IGNORE_PLAYER: W.ignored = (a[2] & 0xFF) != 0; break;
    case BLIP_ADD_FOR_COORDS: {
        const int b = W.nextBlip++;
        W.blips[b] = Blip{uint32_t(a[0]), fl(a[1]), hi(a[1])};
        ret[0] = uint32_t(b);
        break;
    }
    case DOES_BLIP_EXIST: ret[0] = W.blips.count(int(uint32_t(a[0]))) ? 1 : 0; break;
    case SET_BLIP_COORDS: {
        auto it = W.blips.find(int(uint32_t(a[0])));
        if (it != W.blips.end()) {
            it->second.x = fl(a[1]);
            it->second.y = hi(a[1]);
            ret[0] = 1;
        } else {
            ++W.badMoves;  // a marker the game no longer has
        }
        break;
    }
    case REMOVE_BLIP:  // the address of a 16-byte cell with the id: a bare id read as an address would crash the game
        if (a[0] < 0x10000) {
            ++W.badRemoves;
        } else {
            W.blips.erase(int(uint32_t(*reinterpret_cast<const uint64_t*>(a[0]))));
            ++W.blipRemoves;
        }
        break;
    case SET_PED_INTO_VEHICLE:
        if (a[0] == kPlayer && a[2] == kCar) {
            W.inCar = true;
            W.seat = int(int32_t(uint32_t(a[4])));
        }
        break;
    case IS_VEHICLE_SEAT_FREE: ret[0] = int32_t(uint32_t(a[2])) == -1 ? W.driverFree : 1; break;
    case SET_VEHICLE_FIXED: ++W.fixed; break;
    case SET_BLOCKING_OF_NON_TEMPORARY_EVENTS:
        if (p) p->blocking = (a[2] & 0xFF) != 0;
        break;
    case SET_PED_KEEP_TASK:
        if (p) p->keep = (a[2] & 0xFF) != 0;
        break;
    case TASK_HANDS_UP:
        if (p) {
            ++p->handsUp;
            p->handsMs = int(uint32_t(a[2]));
        }
        break;
    case TASK_FLEE_PED:
        if (p) ++p->flee;
        break;
    case CLEAR_PED_TASKS:
        if (p) ++p->cleared;
        break;
    default: break;  // every other native: zeros
    }
}
std::set<uint64_t> g_missing;  // natives this "game build" lacks (nativeExists says no)
int nativeThere(uint64_t id) { return g_missing.count(id) ? 0 : 1; }
int callsOf(uint64_t id) {
    auto it = W.calls.find(id);
    return it == W.calls.end() ? 0 : it->second;
}
int totalCalls() {
    int n = 0;
    for (const auto& c : W.calls) n += c.second;
    return n;
}

// ---- the bridge (bridge mode only) ------------------------------------------------------------------------------
struct BridgeLog {
    int spawns = 0, loadouts = 0, carried = 0;
    int32_t spawnR = KEROSENE_OK, loadoutR = KEROSENE_OK, carriedR = KEROSENE_OK;
    uint64_t key = 0;
    std::string setup, label, name;
    std::vector<uint32_t> weapons, carrying;
} B;
int32_t KEROSENE_CALL bSpawn(uint64_t key, const char* setup, const char* label) {
    ++B.spawns;
    B.key = key;
    B.setup = setup ? setup : "";
    B.label = label ? label : "";
    return B.spawnR;
}
int32_t KEROSENE_CALL bLoadout(const uint32_t* w, uint32_t count, const char* name) {
    ++B.loadouts;
    B.weapons.assign(w, w + count);
    B.name = name ? name : "";
    return B.loadoutR;
}
int32_t KEROSENE_CALL bCarried(uint32_t* out, uint32_t cap, uint32_t* count) {
    ++B.carried;
    *count = 0;
    if (B.carriedR != KEROSENE_OK) return B.carriedR;
    for (uint32_t h : B.carrying)
        if (*count < cap) out[(*count)++] = h;
    return KEROSENE_OK;
}
int bridgeCalls() { return B.spawns + B.loadouts + B.carried; }
int actions() {
    int n = bridgeCalls();
    for (uint64_t id : kActions) n += callsOf(id);
    return n;
}

// ---- the fake GG Engine table -----------------------------------------------------------------------------------
struct Control {
    std::string page, label, about, why, text;
    GgOnInt onInt = nullptr;
    GgOnPress onPress = nullptr;
    void* user = nullptr;
    float value = 0.f, initial = 0.f;
    int kind = 0;  // 0 toggle, 1 choice, 2 button, 3 label
};
std::vector<Control> g_controls;
std::string g_page, g_note;
bool g_menuOpen = false;
std::map<std::string, float> g_kept;   // the values larp kept from the last run (by label), as larp's settings hold them
std::map<std::string, float> g_saved;  // what set_value and the menu kept for the next run
std::vector<std::pair<int, float>> g_later;  // kept values larp hands back later, on its own thread, menu closed

int32_t addControl(const char* label, const char* about, float initial, int kind) {
    for (size_t i = 0; i < g_controls.size(); ++i)
        if (g_controls[i].label == label) {  // the mod started again: the same row, usable until it says otherwise (as larp)
            g_controls[i].why.clear();
            return int32_t(i);
        }
    Control c;
    c.page = g_page;
    c.label = label;
    c.about = about ? about : "";
    c.value = c.initial = initial;
    c.kind = kind;
    g_controls.push_back(c);
    const int32_t id = int32_t(g_controls.size() - 1);
    auto k = g_kept.find(label);
    if (k != g_kept.end() && kind < 2 && k->second != initial) {  // as larp's restore(): the value now, the call later
        g_controls.back().value = k->second;
        g_later.emplace_back(id, k->second);
    }
    return id;
}
GgApi g_table;
void makeTable() {
    GgApi& t = g_table;
    t.version = 4;
    t.size = uint32_t(sizeof(GgApi));
    t.register_mod = [](const char*, const char*, const char*, const char*) -> int32_t { return 0; };
    t.add_toggle = [](int32_t, const char* l, const char* about, int32_t initial, GgOnInt f, void* u) -> int32_t {
        const int32_t i = addControl(l, about, float(initial), 0);
        g_controls[size_t(i)].onInt = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_slider = [](int32_t, const char* l, const char* about, float, float, float, float initial, GgOnFloat, void*) -> int32_t {
        return addControl(l, about, initial, 1);
    };
    t.add_choice = [](int32_t, const char* l, const char* about, const char* const*, int32_t, int32_t initial, GgOnInt f, void* u) -> int32_t {
        const int32_t i = addControl(l, about, float(initial), 1);
        g_controls[size_t(i)].onInt = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_button = [](int32_t, const char* l, const char* about, GgOnPress f, void* u) -> int32_t {
        const int32_t i = addControl(l, about, 0.f, 2);
        g_controls[size_t(i)].onPress = f;
        g_controls[size_t(i)].user = u;
        return i;
    };
    t.add_label = [](int32_t, const char* l, const char* text) -> int32_t {
        const int32_t i = addControl(l, "", 0.f, 3);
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
        g_saved[g_controls[size_t(c)].label] = v;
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
    t.bench_say = [](const char*) {};
    t.overlay_hidden = [](int32_t) {};
    t.photo = []() -> int32_t { return 0; };
    t.photo_filter = [](int32_t) {};
    t.set_disabled = [](int32_t c, const char* why) -> int32_t {
        if (c < 0 || size_t(c) >= g_controls.size()) return 0;
        g_controls[size_t(c)].why = why ? why : "";
        return 1;
    };
    t.look_assist = [](float, float, float) -> int32_t { return 0; };
}
Control* control(const char* label) {
    for (Control& c : g_controls)
        if (c.label == label) return &c;
    return nullptr;
}
void missing(const char* label) {
    std::printf("FAIL  no row %s\n", label);
    ++g_fails;
}
// The kept values larp hands back on its own thread a moment later (menu closed).
void deliverLater() {
    for (auto& d : g_later) {
        Control& c = g_controls[size_t(d.first)];
        if (c.onInt) c.onInt(int32_t(d.second), c.user);
    }
    g_later.clear();
}
// You change a row in the open menu: kept for the next run, the mod called.
void set(const char* label, float v) {
    Control* c = control(label);
    if (!c) return missing(label);
    if (!c->why.empty()) return;  // larp refuses a greyed-out row
    const bool was = g_menuOpen;
    g_menuOpen = true;
    c->value = v;
    g_saved[c->label] = v;
    if (c->onInt) c->onInt(int32_t(v), c->user);
    g_menuOpen = was;
}
// You press a button in the open menu (larp refuses a greyed-out one).
void press(const char* label) {
    Control* c = control(label);
    if (!c) return missing(label);
    if (!c->why.empty() || !c->onPress) return;
    const bool was = g_menuOpen;
    g_menuOpen = true;
    c->onPress(c->user);
    g_menuOpen = was;
}
// The mod's own callback, greyed out or not: the mod must still not do it.
void pressAnyway(const char* label) {
    Control* c = control(label);
    if (!c) return missing(label);
    if (c->onPress) c->onPress(c->user);
}
// A switch reached anyway (an older larp that can't grey rows, or a value handed back): menu open, value set.
void setAnyway(const char* label, float v) {
    Control* c = control(label);
    if (!c) return missing(label);
    const bool was = g_menuOpen;
    g_menuOpen = true;
    c->value = v;
    if (c->onInt) c->onInt(int32_t(v), c->user);
    g_menuOpen = was;
}
std::string whyOf(const char* label) {
    const Control* c = control(label);
    return c ? c->why : std::string("(no row)");
}
std::string textOf(const char* label) {
    const Control* c = control(label);
    return c ? c->text : std::string();
}
float valueOf(const char* label) {
    const Control* c = control(label);
    return c ? c->value : -1.f;
}
bool said(const char* part) { return g_note.find(part) != std::string::npos; }

// ---- the fake Kerosene ----------------------------------------------------------------------------------------
KeroTickFn g_tick = nullptr;
KeroEventFn g_effectsOff = nullptr, g_spawned = nullptr;
std::map<std::string, std::pair<KeroActionFn, void*>> g_f3Actions;
std::map<std::string, std::pair<KeroTextFn, void*>> g_f3Infos;
void ticks(int count, double dt = 1.0 / 60.0) {
    for (int i = 0; i < count; ++i) g_tick(nullptr, dt);
}
void seconds(double s) { ticks(int(s * 60.0 + 0.5)); }
void effectsOff() {
    KeroEventV1 e{};
    e.type = KEROSENE_EVENT_EFFECTS_OFF;
    g_effectsOff(nullptr, &e);
}
void spawned(uint64_t model, uint64_t entity) {
    if (entity == kCar) W.carModel = model;
    KeroEntitySpawnedV1 d{};
    d.kind = KEROSENE_ENTITY_VEHICLE;
    d.model = model;
    d.entity[0] = entity;
    d.entity[1] = 1;
    KeroEventV1 e{};
    e.type = KEROSENE_EVENT_ENTITY_SPAWNED;
    e.data = &d;
    if (g_spawned) g_spawned(nullptr, &e);
}
std::string f3Info(const char* label) {
    auto it = g_f3Infos.find(label);
    if (it == g_f3Infos.end()) return "(none)";
    char buf[128] = {};
    it->second.first(it->second.second, buf, sizeof buf);
    return buf;
}

Ped pedAt(float x, float y) {
    Ped p;
    p.x = x;
    p.y = y;
    return p;
}
// Plain play on foot at the origin, nobody around, nothing pressed.
void calm() {
    W.player = W.faded = true;
    W.dead = W.loading = W.switching = W.inCar = false;
    W.x = W.y = 0.f;
    W.aimed = 0;
    W.peds.clear();
    W.nearbyMode = 0;
    W.wanted = 0;
    g_menuOpen = false;
    g_note.clear();
}
void resetCalls() {
    W.calls.clear();
    B.spawns = B.loadouts = B.carried = 0;
}
const char* const kButtons[] = {"Clear wanted level", "Spawn patrol vehicle", "Get in patrol vehicle", "Repair patrol vehicle",
                                "Police loadout", "Put back my weapons", "Detain", "Order away", "Release", "Request a callout"};
void pressAll() {
    for (const char* b : kButtons) pressAnyway(b);
}
}  // namespace

extern "C" __declspec(dllexport) const GgApi* gg_get_api(void) { return &g_table; }

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    const bool bridge = argc > 3 && !std::strcmp(argv[3], "bridge");
    const std::string dir = std::string(argv[1]) + "\\";
    makeTable();
    const HMODULE hook = LoadLibraryA((dir + "ViceHook.dll").c_str());
    if (bridge) {
        const HMODULE kero = LoadLibraryA((dir + "Kerosene.asi").c_str());
        if (!kero) {
            std::printf("FAIL  no fake Kerosene.asi in %s\n", argv[1]);
            return 2;
        }
        KeroLarpBridgeV1 b{};
        b.spawn_vehicle = bSpawn;
        b.apply_loadout = bLoadout;
        b.carried_weapons = bCarried;
        reinterpret_cast<void (*)(const KeroLarpBridgeV1*)>(reinterpret_cast<void*>(GetProcAddress(kero, "fakeSetBridge")))(&b);
    }
    const HMODULE addon = hook ? LoadLibraryA(argv[2]) : nullptr;
    if (!hook || !addon) {
        std::printf("load failed %lu\n", GetLastError());
        return 2;
    }
    typedef void (*Handler)(uint64_t, const uint64_t*, int, uint64_t*);
    reinterpret_cast<void (*)(Handler, int (*)(uint64_t))>(reinterpret_cast<void*>(GetProcAddress(hook, "setHandler")))(native, nativeThere);
    std::printf("-- %s\n", bridge ? "Kerosene with the LarpCity bridge" : "stock Kerosene (no bridge)");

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
    a.post_job = [](void*, const char*, KeroJobFn, void*) -> int32_t { return 0; };
    a.menu_create = [](void*, const char*) -> KeroMenu { return 1; };
    a.menu_set_visible = [](void*, KeroMenu, int32_t) -> int32_t { return 0; };
    a.add_action = [](void*, KeroMenu, const char* l, const char*, KeroActionFn f, void* u) -> KeroItem {
        g_f3Actions[l] = {f, u};
        return 1;
    };
    a.add_toggle = [](void*, KeroMenu, const char*, const char*, int32_t, KeroToggleFn, void*) -> KeroItem { return 1; };
    a.add_int = [](void*, KeroMenu, const char*, const char*, int32_t, int32_t, int32_t, int32_t, const char*, KeroIntFn, void*) -> KeroItem { return 1; };
    a.add_float = [](void*, KeroMenu, const char*, const char*, float, float, float, float, const char*, KeroFloatFn, void*) -> KeroItem { return 1; };
    a.add_list = [](void*, KeroMenu, const char*, const char*, const char* const*, uint32_t, int32_t, KeroIntFn, void*) -> KeroItem { return 1; };
    a.add_link = [](void*, KeroMenu, const char*, const char*, KeroMenu) -> KeroItem { return 1; };
    a.add_info = [](void*, KeroMenu, const char* l, const char*, KeroTextFn f, void* u) -> KeroItem {
        g_f3Infos[l] = {f, u};
        return 1;
    };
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
        if (type == KEROSENE_EVENT_ENTITY_SPAWNED) g_spawned = f;
        return 1;
    };
    a.unsubscribe = [](void*, int32_t) -> int32_t { return 0; };
    a.menu_clear = [](void*, KeroMenu) -> int32_t { return 0; };
    a.item_set_visible = [](void*, KeroItem, int32_t) -> int32_t { return 0; };
    a.item_set_description = [](void*, KeroItem, const char*) -> int32_t { return 0; };
    a.get_data_dir = [](void*, char* out, uint32_t cap) -> int32_t {
        std::snprintf(out, cap, "%s", "");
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
    const uint32_t copStyle = joaat("blip_style_cop_persistent"), heatStyle = joaat("blip_style_heat_vehicle");

    // ---- the last run left "On duty" kept as 1 (and two preferences): it must start as 0 all the same
    g_kept["On duty"] = 1.f;
    g_kept["Police ignore you on duty"] = 1.f;
    g_kept["Patrol vehicle on map"] = 1.f;
    ck(init && shutdown && init(&a) == 0 && g_tick, "GG Police loads");
    ck(control("On duty") && valueOf("On duty") == 0.f && g_saved["On duty"] == 0.f,
       "\"On duty\" kept as 1 shows 0 at once, and 0 is kept for the next run");
    deliverLater();  // larp hands the kept 1 back a moment later, menu closed
    ticks(30);
    ck(valueOf("On duty") == 0.f && g_saved["On duty"] == 0.f && totalCalls() == 0,
       "the kept 1 handed back later is not taken as a press: still off duty, no native called");
    // larp hands the kept 1 back after GG Police put the row to 0, and you happen to have F9 open right then
    g_later.emplace_back(int(control("On duty") - &g_controls[0]), 1.f);
    g_menuOpen = true;
    deliverLater();
    g_menuOpen = false;
    ticks(30);
    ck(valueOf("On duty") == 0.f && totalCalls() == 0 && !W.ignored,
       "a kept 1 handed back while F9 is open is not a press either (the row says 0): still off duty");
    ck(textOf("Duty") == "Off duty" && f3Info("Duty") == "Off duty", "the status says Off duty (F9 and F3)");
    ck(valueOf("Police ignore you on duty") == 1.f, "the preferences are kept as they were");

    // ---- the rows
    bool onPage = true, shortAbout = true, shortWhy = true;
    for (const Control& c : g_controls) {
        if (c.page != "Police") onPage = false;
        if (c.about.size() > 60) shortAbout = false;
        if (c.why.size() > 60) shortWhy = false;
    }
    ck(onPage && g_controls.size() == 17, "17 rows, all on the Police page (F9 > Addons > Police)");
    ck(shortAbout && shortWhy, "helper texts and reasons are 60 characters or fewer");
    bool allOff = true;
    for (const char* t : {"On duty", "No wanted level on duty", "Police ignore you on duty", "Patrol vehicle on map"})
        if (!control(t) || control(t)->initial != 0.f) allOff = false;
    ck(allOff, "every switch starts off");
    const char* const kBridgeRows[] = {"Spawn patrol vehicle", "Police loadout", "Put back my weapons"};
    bool greyed = true, open = true;
    for (const char* r : kBridgeRows) {
        const Control* c = control(r);
        if (!c || c->why != "Needs the Kerosene that comes with ViceLarp") greyed = false;
        if (!c || !c->why.empty()) open = false;
    }
    if (bridge) ck(open, "with the bridge, Spawn patrol vehicle, Police loadout and Put back my weapons can be used");
    else ck(greyed, "without the bridge, those three rows are greyed: \"Needs the Kerosene that comes with ViceLarp\"");

    // ---- off duty: nothing runs at all
    calm();
    resetCalls();
    ticks(600);
    ck(totalCalls() == 0, "off duty, 10 s of frames call no native at all");
    for (const char* b : {"Spawn patrol vehicle", "Police loadout", "Detain", "Order away", "Request a callout"}) {
        g_note.clear();
        pressAnyway(b);
        ticks(2);
        const bool needsBridge = !bridge && (!std::strcmp(b, "Spawn patrol vehicle") || !std::strcmp(b, "Police loadout"));
        if (!said(needsBridge ? "Needs the Kerosene that comes with ViceLarp" : "go on duty first")) {
            std::printf("FAIL  %s off duty: \"%s\"\n", b, g_note.c_str());
            ++g_fails;
        }
    }
    ck(actions() == 0, "off duty, Spawn, Police loadout, Detain, Order away and callout only say \"go on duty first\" (or need the bridge)");

    // ---- on duty
    calm();
    W.maxWanted = 4;  // what the game had: put back when duty ends
    resetCalls();
    set("On duty", 1.f);
    ticks(2);
    ck(textOf("Duty").rfind("On duty", 0) == 0 && f3Info("Duty").rfind("On duty", 0) == 0, "On duty, and the status says so");
    ck(W.ignored, "Police ignore you on duty (kept on) is applied with duty");
    {
        resetCalls();
        ticks(60);
        char what[160];
        std::snprintf(what, sizeof what, "on duty with nothing to do each frame: %d natives in 1 s (the checks run twice a second)",
                      totalCalls());
        ck(totalCalls() < 40, what);
    }
    set("No wanted level on duty", 1.f);
    W.wanted = 3;
    ticks(40);
    ck(W.wanted == 0 && W.wantedOff && W.maxWanted == 0, "No wanted level on duty: stars cleared, held at 0");
    {
        resetCalls();
        W.wanted = 3;
        ticks(1);
        const bool sameFrame = W.wanted == 0;
        ticks(59);
        char what[160];
        std::snprintf(what, sizeof what, "No wanted level on duty: stars cleared the same frame; %d natives in 1 s (a few a frame)",
                      totalCalls());
        ck(sameFrame && totalCalls() <= 5 * 60, what);
    }
    {
        W.loading = true;
        seconds(1);  // the half-second check finds the loading screen
        resetCalls();
        seconds(2);
        const int during = callsOf(CLEAR_PLAYER_WANTED_LEVEL) + callsOf(SET_DISABLE_PLAYER_WANTED_LEVEL);
        W.loading = false;
        W.wanted = 3;
        seconds(1);
        ck(during == 0 && W.wanted == 0, "No wanted level on duty: nothing held during a loading screen, back after it");
    }
    set("No wanted level on duty", 0.f);
    ticks(2);
    ck(!W.wantedOff && W.maxWanted == 4, "No wanted level off: the game's limit (4) is back");
    W.wanted = 2;
    press("Clear wanted level");
    ticks(1);
    ck(W.wanted == 0, "Clear wanted level clears the stars");

    // ---- Detain refuses who it must
    calm();
    W.peds = {pedAt(3, 0), pedAt(0, 3), pedAt(-3, 0), pedAt(0, -3), pedAt(6, 0)};
    W.peds[0].player = true;
    W.peds[1].dead = true;
    W.peds[2].pop = 7;  // a story mission's cast
    W.peds[3].inCar = true;
    W.peds[4].pop = 8;  // a scene the game runs
    const char* const kWhy[] = {"a player", "dead", "a mission", "in a vehicle", "a mission"};
    bool refused = true;
    for (int i = 0; i < 5; ++i) {
        W.aimed = kPedBase + uint64_t(i);
        g_note.clear();
        press("Detain");
        ticks(1);
        if (W.peds[size_t(i)].handsUp || W.peds[size_t(i)].blocking || !said(kWhy[i])) {
            std::printf("FAIL  aimed at ped %d: \"%s\"\n", i, g_note.c_str());
            refused = false;
        }
    }
    ck(refused, "Detain refuses players, the dead, mission or scene people and people in a vehicle, and says why");
    W.aimed = 0;
    g_note.clear();
    press("Detain");
    ticks(1);
    bool none = true;
    for (const Ped& p : W.peds) none = none && !p.handsUp && !p.blocking;
    ck(none && said("no one"), "nobody near who can be detained: nothing done, \"no one\" said");
    for (int mode = 1; mode <= 3; ++mode) {
        W.nearbyMode = mode;
        W.peds.push_back(pedAt(2, 2));
        g_note.clear();
        press("Detain");
        ticks(1);
        const bool ok = W.peds.back().handsUp == 0 && said("no one");
        W.peds.back().handsUp = 0;
        press("Release");
        ticks(1);
        W.peds.pop_back();
        ck(ok, mode == 1   ? "a null nearby-peds array: no crash, no one"
               : mode == 2 ? "a nearby-peds array that can't be read: no crash, no one"
                           : "a count far too large to be true: not the array, nothing read from it");
    }
    W.nearbyMode = 0;
    {
        // Animals are peds too: never detained, never a callout's suspect.
        Ped dog = pedAt(2, 2), bird = pedAt(40, 0);
        dog.human = bird.human = false;
        W.peds.push_back(dog);
        W.peds.push_back(bird);
        g_note.clear();
        press("Detain");
        ticks(1);
        const bool left = said("no one");
        g_note.clear();
        press("Request a callout");
        ticks(1);
        const size_t n = W.peds.size();
        ck(left && said("no one around") && W.blips.empty() && !W.peds[n - 1].handsUp && !W.peds[n - 2].handsUp && !W.peds[n - 2].blocking,
           "a dog and a bird near: neither detained nor called a suspect");
        W.peds.pop_back();
        W.peds.pop_back();
    }

    // ---- Detain, hold, Order away, Release
    calm();
    W.peds = {pedAt(5, 0), pedAt(3, 3)};
    press("Detain");  // the nearest within 8 m: (3,3), 4.2 m
    ticks(1);
    ck(W.peds[1].handsUp == 1 && W.peds[1].handsMs == 10000 && W.peds[1].blocking && W.peds[1].keep && W.peds[0].handsUp == 0,
       "Detain takes the nearest person within 8 m: hands up for 10 s, ignoring other events");
    seconds(10);
    ck(W.peds[1].handsUp == 2, "the hold is renewed before it runs out");
    press("Order away");
    ticks(1);
    ck(W.peds[1].flee == 1 && !W.peds[1].blocking && !W.peds[1].keep, "Order away: they run off and react normally again");
    g_note.clear();
    press("Order away");
    ticks(1);
    ck(said("detain someone first"), "Order away with nobody held says so");
    W.aimed = kPedBase + 0;
    press("Detain");  // the one aimed at, even though another is nearer
    ticks(1);
    ck(W.peds[0].handsUp == 1, "Detain takes the person you aim at first");
    press("Release");
    ticks(1);
    ck(!W.peds[0].blocking && !W.peds[0].keep && W.peds[0].cleared == 1, "Release lets them go");
    W.aimed = 0;
    press("Detain");
    ticks(1);
    W.x = 40.f;  // walk away
    seconds(1);
    ck(!W.peds[1].blocking && W.peds[1].cleared >= 1, "walk more than 30 m away: they are let go");
    W.x = 0.f;
    W.peds[1].cleared = 0;
    press("Detain");
    ticks(1);
    seconds(125);
    ck(!W.peds[1].blocking && W.peds[1].cleared == 1, "a hold ends by itself after two minutes");
    calm();
    W.peds = {pedAt(3, 0)};
    press("Detain");
    ticks(1);
    const bool held = W.peds[0].handsUp == 1;
    W.peds[0].ped = false;  // the game now uses that handle for something that isn't a person
    resetCalls();
    seconds(1);
    press("Release");
    ticks(1);
    ck(held && callsOf(CLEAR_PED_TASKS) == 0 && callsOf(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS) == 0 &&
           callsOf(SET_PED_KEEP_TASK) == 0 && callsOf(TASK_HANDS_UP) == 0,
       "a held handle that no longer names a person is dropped and never touched");

    // ---- a callout
    calm();
    W.peds = {pedAt(40, 0)};
    resetCalls();
    press("Request a callout");
    ticks(1);
    int heat = 0;
    for (const auto& b : W.blips)
        if (b.second.style == heatStyle) heat = b.first;
    ck(heat != 0 && W.blips.size() == 1, "Request a callout: a suspect 25-60 m away, marked on the map");
    ck(said("dispatch reports a suspect on foot, 40 m east"), "dispatch says how far and which way");
    W.peds[0].x = 50.f;
    seconds(1);
    ck(W.blips.count(heat) && W.blips[heat].x == 50.f, "the marker follows the suspect");
    {
        W.blips.erase(heat);  // the game dropped the marker
        resetCalls();
        W.peds[0].x = 52.f;
        seconds(1);
        int again = 0;
        for (const auto& b : W.blips)
            if (b.second.style == heatStyle) again = b.first;
        ck(again != 0 && again != heat && W.blips[again].x == 52.f && W.badRemoves == 0 && W.badMoves == 0,
           "a callout marker the game dropped is never moved again: a new one follows the suspect");
        heat = again;
        W.peds[0].x = 50.f;
    }
    W.x = 37.f;  // within 15 m
    seconds(1);
    ck(W.peds[0].flee == 1 && W.peds[0].blocking, "come within 15 m: the suspect runs");
    W.x = 45.f;  // 5 m from the suspect
    W.aimed = kPedBase + 0;
    g_note.clear();
    press("Detain");
    ticks(1);
    ck(said("Suspect detained") && !W.blips.count(heat) && W.peds[0].handsUp == 1, "detained within 6 m: \"Suspect detained\", marker gone");
    press("Release");
    ticks(1);
    W.aimed = 0;
    calm();
    W.peds = {pedAt(30, 0)};
    press("Request a callout");
    ticks(1);
    W.x = -300.f;
    seconds(1);
    ck(W.blips.empty() && said("got away"), "the suspect more than 250 m away: the callout ends, marker gone");
    calm();
    W.peds = {pedAt(30, 0)};
    press("Request a callout");
    ticks(1);
    seconds(181);
    ck(W.blips.empty() && said("out of time"), "after 3 minutes the callout ends");
    calm();
    W.peds = {pedAt(30, 0)};
    press("Request a callout");
    ticks(1);
    W.peds[0].dead = true;
    seconds(1);
    ck(W.blips.empty() && said("gone"), "the suspect dead: the callout ends");
    calm();
    W.peds = {pedAt(30, 0)};
    press("Request a callout");
    ticks(1);
    press("Release");
    ticks(1);
    ck(W.blips.empty() && said("ended"), "Release ends a callout");
    calm();
    g_note.clear();
    press("Request a callout");
    ticks(1);
    ck(W.blips.empty() && said("no one around"), "nobody around for a callout: says so");

    // ---- the patrol vehicle and the loadout
    calm();
    resetCalls();
    if (!bridge) {
        pressAnyway("Spawn patrol vehicle");
        pressAnyway("Police loadout");
        pressAnyway("Put back my weapons");
        ticks(2);
        ck(bridgeCalls() == 0 && said("Needs the Kerosene that comes with ViceLarp"),
           "without the bridge, the greyed rows never call it, even when their callback is reached");
        g_note.clear();
        press("Get in patrol vehicle");
        ticks(1);
        ck(said("spawn one first") && callsOf(SET_PED_INTO_VEHICLE) == 0, "no patrol vehicle yet: Get in says so");
    } else {
        set("Patrol vehicle", 0.f);
        press("Spawn patrol vehicle");
        ticks(1);
        ck(B.spawns == 1 && B.key == kStanier && B.label == "Police Stanier" &&
               B.setup == "name=Police Stanier;presets=0x8BDE041C,0x2CA274DE,0x7F8AE636,0xD75192A7",
           "Spawn patrol vehicle goes through Kerosene's spawner with its Police Stanier row");
        g_note.clear();
        press("Spawn patrol vehicle");
        ticks(1);
        ck(B.spawns == 1 && said("still"), "a second press while it comes says so and asks nothing");
        W.carExists = W.inCar = true;
        W.cx = 10.f;
        spawned(kStanier, kCar);  // Kerosene made it and seated you (Spawn Inside)
        seconds(1);
        int cop = 0;
        for (const auto& b : W.blips)
            if (b.second.style == copStyle) cop = b.first;
        ck(cop != 0, "the patrol vehicle is learned from Kerosene's spawn event; Patrol vehicle on map (kept on) marks it");
        W.inCar = false;
        W.x = 5.f;
        press("Get in patrol vehicle");
        ticks(1);
        ck(W.inCar && W.seat == -1, "Get in patrol vehicle: the driver's seat");
        press("Repair patrol vehicle");
        ticks(1);
        ck(W.fixed == 1, "Repair patrol vehicle");
        set("Patrol vehicle on map", 0.f);
        seconds(1);
        ck(!W.blips.count(cop), "Patrol vehicle on map off: the marker goes");
        set("Patrol vehicle on map", 1.f);
        seconds(1);
        const bool markedAgain = W.blips.size() == 1;
        W.carModel = 0xDEADBEEFull;  // the game reused the handle for another vehicle
        seconds(1);
        g_note.clear();
        press("Repair patrol vehicle");
        press("Get in patrol vehicle");
        ticks(1);
        ck(markedAgain && W.blips.empty() && W.fixed == 1 && said("spawn one first"),
           "a handle that now names another vehicle is forgotten: its marker goes, Repair and Get in touch nothing");
        W.carModel = kStanier;
        set("Patrol vehicle", 4.f);
        B.spawnR = KEROSENE_QUEUE_FULL;
        g_note.clear();
        press("Spawn patrol vehicle");
        ticks(1);
        ck(B.spawns == 2 && B.key == kBuzzard && said("busy"), "Kerosene busy: says so (Police Buzzard asked)");
        B.spawnR = KEROSENE_OK;
        W.inCar = false;
        W.carExists = false;  // Despawn Previous took it away
        seconds(1);
        ck(W.blips.empty(), "the patrol vehicle gone: its marker goes");
        g_note.clear();
        press("Repair patrol vehicle");
        ticks(1);
        ck(said("spawn one first") && W.fixed == 1, "and Repair asks for a new one");

        // the loadout, and your weapons back
        B.carrying = {0x1B06D571u, 0x99AEEB3Bu};
        set("Melee weapon", 0.f);
        press("Police loadout");
        ticks(1);
        const std::vector<uint32_t> police = {0xB4CEB6BDu, 0x2E40179Cu, 0xC79AFBE5u, 0x5BCC9B46u, 0x304358EDu};
        ck(B.carried == 1 && B.loadouts == 1 && B.weapons == police && B.name == "Police",
           "Police loadout: what you carry is noted, then Kerosene's Loadouts path gives the police set");
        set("Melee weapon", 1.f);
        press("Police loadout");
        ticks(1);
        ck(B.carried == 1 && B.loadouts == 2 && B.weapons.back() == 0xEBA4BBDEu, "again with the flashlight: what you carried first is kept");
        press("Put back my weapons");
        ticks(1);
        ck(B.loadouts == 3 && B.weapons == B.carrying && B.name == "Your weapons", "Put back my weapons gives back what you carried");
        g_note.clear();
        press("Put back my weapons");
        ticks(1);
        ck(B.loadouts == 3 && said("nothing to put back"), "and only once");
        B.loadoutR = KEROSENE_QUEUE_FULL;
        g_note.clear();
        press("Police loadout");
        ticks(1);
        B.loadoutR = KEROSENE_OK;
        g_note.clear();
        press("Put back my weapons");
        ticks(1);
        ck(said("nothing to put back"), "a loadout Kerosene refused (busy) keeps no note of your weapons");

        // Two characters: each has their own note, and gets back only what they carried.
        const std::vector<uint32_t> jasons = {0x1B06D571u, 0x99AEEB3Bu}, lucias = {0x5EF9FEC4u};
        W.who = kJason;
        B.carrying = jasons;
        press("Police loadout");
        ticks(1);
        W.who = kLucia;
        B.carrying = lucias;
        int gave = B.loadouts;
        g_note.clear();
        press("Put back my weapons");
        ticks(1);
        ck(B.loadouts == gave && said("another character"), "after a character switch, Put back never gives you the other one's weapons");
        press("Police loadout");
        ticks(1);
        press("Put back my weapons");
        ticks(1);
        ck(B.weapons == lucias && B.name == "Your weapons", "the second character's own weapons are noted and given back");
        // Switched off and on in Kerosene: the note is still there.
        shutdown();
        ck(init(&a) == 0, "off and on again");
        W.who = kJason;
        set("On duty", 1.f);
        ticks(1);
        press("Put back my weapons");
        ticks(1);
        ck(B.weapons == jasons && B.name == "Your weapons", "and the first one's come back too, even after the addon was off");

        // Kerosene refused the spot: the row is free again soon, and a slow one still counts when it comes.
        W.carExists = false;
        press("Spawn patrol vehicle");
        ticks(1);
        seconds(7);
        const int asked = B.spawns;
        press("Spawn patrol vehicle");
        ticks(1);
        ck(B.spawns == asked + 1, "a spawn that never came blocks the row for a few seconds, not twenty");
    }

    // ---- no player, dead, loading: nothing is called
    struct Case {
        const char* what;
        void (*make)();
    };
    const Case kCases[] = {
        {"no player", [] { W.player = false; }},
        {"dead", [] { W.dead = true; }},
        {"a fade", [] { W.faded = false; }},
        {"a loading screen", [] { W.loading = true; }},
        {"a character switch", [] { W.switching = true; }},
    };
    for (const Case& c : kCases) {
        calm();
        W.peds = {pedAt(3, 0), pedAt(40, 0)};
        W.wanted = 2;
        c.make();
        resetCalls();
        pressAll();
        ticks(30);
        const bool quiet = actions() == 0;
        calm();
        W.peds = {pedAt(3, 0), pedAt(40, 0)};
        W.wanted = 2;
        ticks(30);
        const bool later = bridgeCalls() == 0 && W.peds[0].handsUp == 0 && W.blips.empty() && W.wanted == 2 &&
                           callsOf(SET_PED_INTO_VEHICLE) == 0 && callsOf(SET_VEHICLE_FIXED) == 0;
        char what[160];
        std::snprintf(what, sizeof what, "%s: buttons pressed then do nothing, then or later", c.what);
        ck(quiet && later, what);
    }

    // ---- duty off undoes exactly what duty did
    calm();
    W.peds = {pedAt(3, 0), pedAt(40, 0)};
    W.maxWanted = 3;
    set("On duty", 0.f);
    ticks(2);
    set("On duty", 1.f);
    set("No wanted level on duty", 1.f);
    ticks(2);
    if (bridge) {
        press("Spawn patrol vehicle");
        ticks(1);
        W.carExists = true;
        spawned(kBuzzard, kCar);
    }
    press("Detain");
    press("Request a callout");
    seconds(1);
    const size_t marks = W.blips.size();
    set("On duty", 0.f);
    ticks(2);
    ck(marks == (bridge ? 2u : 1u) && W.blips.empty(), "duty off: the markers go");
    ck(!W.wantedOff && W.maxWanted == 3 && !W.ignored, "duty off: wanted limit (3) and police back as the game had them");
    ck(!W.peds[0].blocking && !W.peds[0].keep && W.peds[0].cleared >= 1 && !W.peds[1].blocking,
       "duty off: the detained person and the suspect are let go");
    ck(textOf("Duty") == "Off duty", "duty off: the status says so");
    resetCalls();
    ticks(600);
    ck(totalCalls() == 0, "and then nothing more runs");

    // ---- Turn Everything Off and F3's End Duty: duty off at once
    for (int way = 0; way < 2; ++way) {
        calm();
        W.peds = {pedAt(40, 0)};
        set("On duty", 1.f);
        ticks(2);
        press("Request a callout");
        ticks(1);
        const bool on = W.ignored && !W.blips.empty();
        if (way == 0) effectsOff();
        else g_f3Actions["End Duty"].first(g_f3Actions["End Duty"].second);
        ck(on && !W.ignored && W.blips.empty() && valueOf("On duty") == 0.f && g_saved["On duty"] == 0.f,
           way == 0 ? "Kerosene's Turn Everything Off: duty off at once, everything undone"
                    : "F3 > Addons > GG Police > End Duty: the same");
        ticks(2);
    }

    // ---- shutdown removes both markers; a press after it does nothing
    calm();
    W.peds = {pedAt(40, 0)};
    W.badRemoves = 0;
    set("On duty", 1.f);
    ticks(2);
    if (bridge) {
        press("Spawn patrol vehicle");
        ticks(1);
        W.carExists = true;
        spawned(kBuzzard, kCar);
    }
    press("Request a callout");
    seconds(1);
    const size_t before = W.blips.size();
    shutdown();
    ck(before == (bridge ? 2u : 1u) && W.blips.empty() && W.badRemoves == 0 && !W.ignored && valueOf("On duty") == 0.f,
       "switched off in Kerosene: both markers removed (by their cell), duty off");
    resetCalls();
    g_note.clear();
    set("On duty", 1.f);
    pressAll();
    ck(totalCalls() == 0 && bridgeCalls() == 0 && said("switched off"), "an F9 press while GG Police is off: nothing, and it says so");
    ck(init(&a) == 0 && valueOf("On duty") == 0.f, "switched on again: starts off duty");
    ticks(2);
    ck(!W.ignored, "and nothing was applied from the press made while it was off");
    set("On duty", 1.f);
    ticks(2);
    ck(W.ignored, "and duty works again");
    shutdown();
    ck(!W.ignored, "shutdown undoes it again");

    // ---- ViceHook's reload (Insert): the addon goes with no word and a fresh copy starts: what duty left is undone
    {
        calm();
        W.maxWanted = 4;
        ck(init(&a) == 0, "on again");
        W.peds = {pedAt(40, 0)};
        set("On duty", 1.f);
        set("No wanted level on duty", 1.f);
        set("Police ignore you on duty", 1.f);
        press("Request a callout");
        seconds(1);
        const bool applied = W.maxWanted == 0 && W.wantedOff && W.ignored && !W.blips.empty();
        const std::string copy = dir + "GG-Police-reloaded.asi";
        CopyFileA(argv[2], copy.c_str(), FALSE);
        const HMODULE fresh = LoadLibraryA(copy.c_str());
        const auto init2 = fresh ? reinterpret_cast<KeroseneAddonInitFn>(reinterpret_cast<void*>(GetProcAddress(fresh, "kerosene_addon_init"))) : nullptr;
        const auto shutdown2 = fresh ? reinterpret_cast<KeroseneAddonShutdownFn>(reinterpret_cast<void*>(GetProcAddress(fresh, "kerosene_addon_shutdown"))) : nullptr;
        g_controls.clear();
        W.badRemoves = 0;
        const bool up = init2 && init2(&a) == 0;
        W.faded = false;
        ticks(40);
        const bool waits = W.maxWanted == 0;
        W.faded = true;
        ticks(40);
        ck(applied && up && waits && W.maxWanted == 4 && !W.wantedOff && !W.ignored && W.blips.empty() && W.badRemoves == 0,
           "a reload while on duty: the fresh copy puts the wanted limit, the police and the markers back, once you can play");
        resetCalls();
        ticks(60);
        ck(totalCalls() == 0, "once, and never again");
        if (shutdown2) shutdown2();
        // The first copy stays in memory, so a row larp still holds from it runs code that is there.
        FreeLibrary(addon);
        FreeLibrary(addon);
        HMODULE still = nullptr;
        ck(GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                              reinterpret_cast<const char*>(init), &still) && still == addon,
           "the addon's file stays loaded when ViceHook lets go of it");
        g_controls.clear();
    }

    // ---- a game build without some natives: their rows are greyed with why, and never called
    g_missing = {TASK_HANDS_UP, SET_POLICE_IGNORE_PLAYER, BLIP_ADD_FOR_COORDS};
    ck(init(&a) == 0, "loads in a game build that lacks a few natives");
    {
        bool greyed = true, open = true;
        for (const char* r : {"Detain", "Order away", "Request a callout", "Police ignore you on duty", "Patrol vehicle on map"})
            if (whyOf(r).rfind("Not in this game build", 0) != 0) {
                std::printf("FAIL  %s: \"%s\"\n", r, whyOf(r).c_str());
                greyed = false;
            }
        for (const char* r : {"On duty", "No wanted level on duty", "Clear wanted level", "Release", "Get in patrol vehicle",
                              "Repair patrol vehicle"})
            if (!whyOf(r).empty()) {
                std::printf("FAIL  %s greyed: \"%s\"\n", r, whyOf(r).c_str());
                open = false;
            }
        ck(greyed, "the rows whose natives are missing are greyed: \"Not in this game build...\"");
        ck(open, "the rows whose natives are all there stay usable");
    }
    calm();
    W.peds = {pedAt(3, 0), pedAt(40, 0)};
    resetCalls();
    setAnyway("Police ignore you on duty", 1.f);
    setAnyway("Patrol vehicle on map", 1.f);
    set("On duty", 1.f);
    ticks(2);
    pressAnyway("Detain");
    pressAnyway("Request a callout");
    seconds(2);
    ck(textOf("Duty").rfind("On duty", 0) == 0 && callsOf(SET_POLICE_IGNORE_PLAYER) == 0 && callsOf(TASK_HANDS_UP) == 0 &&
           callsOf(BLIP_ADD_FOR_COORDS) == 0 && !W.peds[0].blocking,
       "on duty there, the missing natives are never called, even when their rows are reached");
    shutdown();
    g_missing = {PLAYER_PED_ID};
    ck(init(&a) == 0, "loads in a game build without the player's natives");
    {
        bool all = true;
        for (const Control& c : g_controls)
            if (c.kind != 3 && c.why.rfind("Not in this game build", 0) != 0) all = false;
        ck(all, "without the player's natives every row is greyed");
    }
    calm();
    resetCalls();
    setAnyway("On duty", 1.f);
    pressAll();
    ticks(60);
    ck(totalCalls() == 0 && bridgeCalls() == 0, "and nothing is called, even when the rows are reached");
    shutdown();
    g_missing.clear();
    ck(init(&a) == 0 && whyOf("Detain").empty() && whyOf("On duty").empty(), "back in a full game build: the rows are usable again");
    shutdown();

    ck(g_closest == 0, "GET_CLOSEST_VEHICLE and GET_CLOSEST_PED are never called");

    std::printf("%d checks, %d failed\n", g_checks, g_fails);
    return g_fails ? 1 : 0;
}
