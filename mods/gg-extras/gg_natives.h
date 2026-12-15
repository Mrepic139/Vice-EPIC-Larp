// GG Extras: the few script natives the addon calls, and the ViceHook exports it needs to call them.
//
// ViceHook (github.com/ACDevkit/Kerosene, sdk/vicehook, MIT) runs plugins as fibers on the game's script thread
// and calls a native by its 64-bit id: nativeInit(id), one nativePush64 per 8-byte cell, nativeCall. An entity is a
// 16-byte reference (two cells); a vector is x,y in one cell and z in the next.
//
// Ids, argument shapes and the confidence notes come from the NativeDB of ScriptHook VI
// (github.com/modpapi/scripthook-vi), CC BY 4.0, as carried in ViceHook's natives.h for game build 1.0.2.1.
// Confidence: verified-* = checked in game by ViceHook/Kerosene; corroborated = name from code layout;
// guide = third-party name. Every native here is also called by Kerosene itself, the same way, except two corroborated
// ones photo mode and the benchmark use (GET_GAMEPLAY_CAM_FOV, TASK_VEHICLE_DRIVE_WANDER), marked where they are.
#pragma once
#include <windows.h>

#include <cstdint>
#include <cstring>
#include <type_traits>

extern "C" {
typedef void (*GgKeyboardHandler)(DWORD key, WORD repeats, BYTE scanCode, BOOL isExtended, BOOL isWithAlt,
                                  BOOL wasDownBefore, BOOL isUpNow);
__declspec(dllimport) void scriptWait(DWORD ms);
__declspec(dllimport) void nativeInit(uint64_t id);
__declspec(dllimport) void nativePush64(uint64_t cell);
__declspec(dllimport) uint64_t* nativeCall();
__declspec(dllimport) BOOL nativeExists(uint64_t id);
__declspec(dllimport) void keyboardHandlerRegister(GgKeyboardHandler handler);
__declspec(dllimport) void keyboardHandlerUnregister(GgKeyboardHandler handler);
}

namespace gg {

#pragma pack(push, 1)
struct Entity {
    uint64_t a = 0, b = 0;
    bool valid() const { return a != 0 || b != 0; }
    bool operator==(const Entity& o) const { return a == o.a && b == o.b; }
    bool operator!=(const Entity& o) const { return !(*this == o); }
};
struct Vec3 {
    float x = 0, y = 0, z = 0;
    float w = 0;  // the VM's fourth lane; ignored
};
#pragma pack(pop)
static_assert(sizeof(Entity) == 16, "an entity is two cells");
static_assert(sizeof(Vec3) == 16, "a vector is two cells");

inline Vec3 vec(float x, float y, float z) { return Vec3{x, y, z, 0.f}; }

namespace detail {
template <typename T>
inline void push(const T& v) {
    static_assert(sizeof(T) <= 16, "an argument is one or two cells");
    if constexpr (std::is_same_v<T, bool>) {
        nativePush64(v ? 1 : 0);
    } else if constexpr (sizeof(T) <= 8) {
        uint64_t c = 0;
        std::memcpy(&c, static_cast<const void*>(&v), sizeof(T));
        nativePush64(c);
    } else {
        uint64_t c[2] = {0, 0};
        std::memcpy(c, static_cast<const void*>(&v), sizeof(T));
        nativePush64(c[0]);
        nativePush64(c[1]);
    }
}

// Script booleans are read from the low byte of the result cell.
template <typename R, typename... A>
inline R call(uint64_t id, A... args) {
    nativeInit(id);
    (push(args), ...);
    uint64_t* ret = nativeCall();
    if constexpr (std::is_void_v<R>) {
        (void)ret;
    } else if constexpr (std::is_same_v<R, bool>) {
        return (ret[0] & 0xFF) != 0;
    } else {
        R out{};
        std::memcpy(static_cast<void*>(&out), ret, sizeof(R));
        return out;
    }
}
}  // namespace detail

namespace n {
using detail::call;
// PLAYER
inline Entity PLAYER_PED_ID() { return call<Entity>(0x6471F11FF69D8A77ull); }                   // verified-medium
inline Entity GET_PLAYERS_LAST_VEHICLE() { return call<Entity>(0xF4F4E615D069188Dull); }        // verified-medium
// PED
inline Entity GET_VEHICLE_PED_IS_USING(Entity p, bool) { return call<Entity>(0xE5D157829F6B52FEull, p, 0); }  // corroborated
inline void SET_PED_INTO_VEHICLE(Entity p, Entity v, int seat) { call<void>(0x61E3F9C208A4F29Dull, p, v, seat); }  // corroborated; -1 = driver
// VEHICLE
inline bool IS_VEHICLE_SEAT_FREE(Entity v, int seat) { return call<bool>(0x355B131B1FAD3E4Eull, v, seat); }  // corroborated
// ENTITY
inline bool DOES_ENTITY_EXIST(Entity e) { return call<bool>(0xD1F0E9882BD42914ull, e); }        // corroborated
inline bool IS_ENTITY_A_PED(Entity e) { return call<bool>(0xD225B15A307E896Eull, e); }          // corroborated
inline bool IS_ENTITY_DEAD(Entity e) { return call<bool>(0x18AFB44582A4E077ull, e); }           // corroborated
inline Vec3 GET_ENTITY_COORDS(Entity e) { return call<Vec3>(0x6C660BB25792A0F9ull, e, 0); }     // verified-medium
inline float GET_ENTITY_HEADING(Entity e) { return call<float>(0x91D0AAF83DCF226Aull, e); }     // corroborated
inline void SET_ENTITY_HEADING(Entity e, float h) { call<void>(0xBA3B9AE430D463F9ull, e, h); }  // corroborated
// The four flags all FALSE and -1.0: how Kerosene moves the player (game.cpp, checked in game).
inline void SET_ENTITY_COORDS(Entity e, Vec3 p) {                                                // verified-medium
    call<void>(0xF9F5FD94F97BC258ull, e, p, 0, 0, 0, 0, -1.0f);
}
inline Vec3 GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(Entity e, Vec3 off) {                          // verified-high
    return call<Vec3>(0x4F1ED7B7E7660CD7ull, e, off);
}
inline void FREEZE_ENTITY_POSITION(Entity e, bool on) { call<void>(0x294E68AB82610485ull, e, on ? 1 : 0); }  // corroborated
inline void SET_ENTITY_VELOCITY(Entity e, Vec3 v) { call<void>(0x91692E90E3664484ull, e, v); }  // corroborated
inline bool HAS_COLLISION_LOADED_AROUND_ENTITY(Entity e) { return call<bool>(0xAD4630A3414E9FF6ull, e); }  // corroborated
// STREAMING
inline void REQUEST_COLLISION_AT_COORD(Vec3 p) { call<void>(0x9D5FCC36F5C8DF0Eull, p); }         // corroborated
// MISC: the ground under (x, y), probed from `at`; writes the height to found[0].
inline bool GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(Vec3 at, float* found16, float* normal16) {     // corroborated
    return call<bool>(0x9CE61954D5D63565ull, at, reinterpret_cast<uint64_t>(found16),
                      reinterpret_cast<uint64_t>(normal16));
}
inline int GET_GAME_TIMER() { return call<int>(0x582C0998B0981713ull); }                        // verified-high
// WATER: the still-water surface at (x, y) for the water body near the reference height.
constexpr uint64_t kWaterHeightNoWaves = 0x5D9D3FC0230C96F5ull;
inline bool GET_WATER_HEIGHT_NO_WAVES(Vec3 at, float* out16) {                                    // corroborated
    return call<bool>(kWaterHeightNoWaves, at, reinterpret_cast<uint64_t>(out16));
}
// HUD / MAP
inline bool IS_WAYPOINT_ACTIVE() { return call<bool>(0x3954A11BDFD4E440ull); }                  // corroborated
inline Vec3 GET_WAYPOINT_COORDS() { return call<Vec3>(0x3C0878C4D64CF2F8ull); }                 // guide (Kerosene uses it)

// ---- GG Mod (F9) pages: the natives ViceHook's sample menu (sdk/vicehook/menu, MIT) calls for the same features,
// with the same argument shapes. A native the build lacks is refused by ViceHook (logged once, zeros back), so a
// missing one turns its row into a no-op, never a crash.
// PLAYER (the "player" argument of these is the player's ped, as ViceHook passes it)
inline void SET_MAX_WANTED_LEVEL(int l) { call<void>(0x11DC91E6D75B42D3ull, l); }                // verified-high
inline int GET_MAX_WANTED_LEVEL() { return call<int>(0x1D4867B52FB3052Eull); }                    // corroborated
inline void CLEAR_PLAYER_WANTED_LEVEL(Entity p) { call<void>(0x6D738559B1B46693ull, p); }        // corroborated
inline int GET_PLAYER_WANTED_LEVEL(Entity p) { return call<int>(0xF6740262543ACD06ull, p); }     // corroborated
inline void VI_RAISE_PLAYER_WANTED_LEVEL(Entity p, int l) { call<void>(0x88C97E5E37D82C5Full, p, l); }  // inferred-medium
inline void SET_DISABLE_PLAYER_WANTED_LEVEL(Entity p, bool on) { call<void>(0xC6E004E4798B2EC7ull, p, on); }  // guide
inline void SET_POLICE_IGNORE_PLAYER(Entity p, bool on) { call<void>(0x3CDC5451252F7504ull, p, on); }  // inferred-high
inline void SET_EVERYONE_IGNORE_PLAYER(Entity p, bool on) { call<void>(0x76DA47ADCB9CF589ull, p, on); }  // corroborated
inline void SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME(Entity p) { call<void>(0xD0E214F52A3E6759ull, p); }  // corroborated
// PED
inline void SET_PED_CAN_RAGDOLL(Entity p, bool on) { call<void>(0xA95AB1D54ED7C88Full, p, on); }  // corroborated
inline void RESTORE_PED_STAMINA(Entity p, float v) { call<void>(0x76405DE098A97F2Full, p, v); }   // guide
inline void SET_PED_MOVE_RATE_OVERRIDE(Entity p, float r) { call<void>(0x5AF5C62EF7A407F0ull, p, r); }  // corroborated
inline bool IS_PED_JUMPING(Entity p) { return call<bool>(0xFF5F4068312543A6ull, p); }            // corroborated
inline void SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE(Entity p, int s) { call<void>(0xE4B883B7859ACA96ull, p, s); }  // corroborated
inline float VI_GET_PED_VITAL_MAX(Entity p, int i) { return call<float>(0x9B2B5774602469A3ull, p, i); }  // inferred
inline void VI_SET_PED_VITAL(Entity p, float v, int i) { call<void>(0xC3357AF4A6E5DEC9ull, p, v, i); }  // inferred
// WEAPON
inline void SET_PED_INFINITE_AMMO_CLIP(Entity p, bool on) { call<void>(0x494358BE0455E1F9ull, p, on); }  // corroborated
inline void GIVE_WEAPON_COLLECTION_TO_PED(Entity p, uint32_t set, uint32_t kind) {                // guide
    call<void>(0x338DA2FB7665FB50ull, p, set, kind);
}
// ENTITY
inline void SET_ENTITY_INVINCIBLE(Entity e, bool on) { call<void>(0x3BD903475A3C78C9ull, e, on); }  // verified-medium
inline void SET_ENTITY_CAN_BE_DAMAGED(Entity e, bool on) { call<void>(0x46F179E0F2F92ADDull, e, on); }  // corroborated
inline void SET_ENTITY_VISIBLE(Entity e, bool on) { call<void>(0x37B27ED0E86B4B03ull, e, on); }  // corroborated
inline int GET_ENTITY_MAX_HEALTH(Entity e) { return call<int>(0x92E8F3C3EA28A89Full, e, false); }  // corroborated
inline void SET_ENTITY_HEALTH(Entity e, int h) {                                                  // corroborated
    call<void>(0x742054EA53D89812ull, e, h, Entity{}, false, false);
}
inline float GET_ENTITY_SPEED(Entity e) { return call<float>(0x5ACC207E04945AEFull, e); }        // corroborated
inline Vec3 GET_ENTITY_FORWARD_VECTOR(Entity e) { return call<Vec3>(0xA44F6468DBED263Full, e); }  // corroborated
inline Vec3 GET_ENTITY_ROTATION(Entity e, int order) { return call<Vec3>(0x3CD34B701F635079ull, e, order); }  // corroborated
inline void SET_ENTITY_ROTATION(Entity e, Vec3 r, int order) {                                     // corroborated
    call<void>(0x0121BBE16337CEB2ull, e, r, order, true);
}
// VEHICLE
inline void SET_VEHICLE_FIXED(Entity v) { call<void>(0x562E51A9867EED7Dull, v); }                // corroborated
inline void SET_VEHICLE_ENGINE_HEALTH(Entity v, float h) { call<void>(0x74B9AB107423A466ull, v, h); }  // corroborated
inline void SET_VEHICLE_BODY_HEALTH(Entity v, float h) { call<void>(0x0D73985FAA33551Bull, v, h); }  // corroborated
inline void SET_VEHICLE_PETROL_TANK_HEALTH(Entity v, float h) { call<void>(0x1C4136B3954D6E71ull, v, h); }  // corroborated
inline void SET_VEHICLE_DIRT_LEVEL(Entity v, float d) { call<void>(0x116EA2F58A73CB9Full, v, d); }  // corroborated
inline void SET_VEHICLE_TYRES_CAN_BURST(Entity v, bool on) { call<void>(0xCAEF901A142F5B16ull, v, on); }  // corroborated
inline void SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED(Entity v, bool on) { call<void>(0x17EEABE3B407ECE5ull, v, on); }  // corroborated
inline void SET_VEHICLE_TYRE_FIXED(Entity v, int t) { call<void>(0xE96DF8FD94B93678ull, v, t); }  // corroborated
inline void SET_VEHICLE_CHEAT_POWER_INCREASE(Entity v, float m) { call<void>(0xAD41E5E73182066Bull, v, m); }  // inferred-medium
inline void SET_VEHICLE_FORWARD_SPEED(Entity v, float s) { call<void>(0x60ED09180606D50Bull, v, s, false); }  // corroborated
inline void SET_VEHICLE_ENGINE_ON(Entity v, bool on) { call<void>(0x3465D18749B305EBull, v, on, true, false); }  // corroborated
inline Entity GET_CLOSEST_VEHICLE(Vec3 at, float r) { return call<Entity>(0xC9BAE7E4AD0BA2FCull, at, r, 0u, 70); }  // corroborated
inline void SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float m) { call<void>(0x03D84ECC9F9C8B14ull, m); }  // corroborated
inline void SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float m) { call<void>(0x6F1E15F3E06E2BBBull, m); }  // corroborated
inline void SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(float m) { call<void>(0xC729E2B501205689ull, m); }  // corroborated
// PED (world)
inline void SET_PED_DENSITY_MULTIPLIER_THIS_FRAME(float m) { call<void>(0x20E10293D13ADD21ull, m); }  // inferred-medium
inline void SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME(float m) { call<void>(0x5E3FC76785AA9EBCull, m); }  // corroborated
inline void SET_CREATE_RANDOM_COPS(bool on) { call<void>(0xFDB2AC92EFD1974Dull, on); }            // corroborated
// CLOCK / MISC
inline void SET_CLOCK_TIME(int h, int m, int s) { call<void>(0x04D21127C5AD3A60ull, h, m, s, false); }  // verified-high
inline int GET_CLOCK_HOURS() { return call<int>(0x3D4E6E6637D30DF7ull); }                       // verified-high
inline int GET_CLOCK_MINUTES() { return call<int>(0x47DC2440B1E9DDCEull); }                     // verified-high
inline void PAUSE_CLOCK(bool on) { call<void>(0x6D40C881B2E5A6F3ull, on, false); }               // corroborated
inline void SET_TIME_SCALE(float s) { call<void>(0xAF7AB7A9697D509Full, s); }                    // corroborated
inline void SET_GRAVITY_LEVEL(int l) { call<void>(0x469B4D7149A5CD26ull, l); }                   // inferred-medium
inline void SET_WEATHER_TYPE(uint32_t hash) {                                                     // verified-high
    call<void>(0x01F6A4A5A6E8B0E5ull, hash, true, false, true, 0.0f, false, false);
}
inline void CLEAR_WEATHER_TYPE_PERSIST() { call<void>(0xECE1B51627A201A3ull); }                  // corroborated
inline void CLEAR_AREA(Vec3 at, float r) { call<void>(0x15882A4EC477D569ull, at, r, 0); }        // corroborated

// ---- Photo mode and the benchmark run (gg_shots.inc). Each id is checked with nativeExists before the feature that
// calls it is offered; a feature whose natives are missing is greyed out with the reason. Every one of these is called
// by Kerosene itself with the same arguments (freecam.cpp, weather.cpp, game.cpp, animals.cpp), except where noted.
namespace id {
constexpr uint64_t CREATE_CAMERA = 0x15B993B9A8320786ull;               // corroborated
constexpr uint64_t DESTROY_CAM = 0x2802AEBAB1981F49ull;                 // corroborated
constexpr uint64_t SET_CAM_ACTIVE = 0x9EC7FF3778D6A435ull;              // corroborated
constexpr uint64_t RENDER_SCRIPT_CAMS = 0x1B6BD1B0CCD7EE98ull;          // corroborated
constexpr uint64_t SET_CAM_COORD = 0x611B6219061182BEull;               // corroborated
constexpr uint64_t SET_CAM_ROT = 0xF52878E69C20597Eull;                 // corroborated
constexpr uint64_t SET_CAM_FOV = 0x77262BD6D89991A6ull;                 // corroborated
constexpr uint64_t IS_CAM_RENDERING = 0x3AC92C60BBEA0759ull;            // corroborated
constexpr uint64_t GET_FINAL_RENDERED_CAM_COORD = 0x13D4BE90ACAD1FDAull;  // corroborated
constexpr uint64_t GET_GAMEPLAY_CAM_COORD = 0xF467A691A6ACDFDFull;      // corroborated
constexpr uint64_t GET_GAMEPLAY_CAM_ROT = 0xA7D6A859FDAD2D4Aull;        // corroborated
constexpr uint64_t GET_GAMEPLAY_CAM_FOV = 0x311391AF095691A5ull;        // corroborated (not called by Kerosene)
constexpr uint64_t IS_GAMEPLAY_CAM_RENDERING = 0xB7CB1BED799F158Eull;   // corroborated
constexpr uint64_t SET_FOCUS_POS_AND_VEL = 0x99BABF1DDA091077ull;       // corroborated
constexpr uint64_t CLEAR_FOCUS = 0x1B6C104179335083ull;                 // corroborated
constexpr uint64_t SET_TIME_SCALE = 0xAF7AB7A9697D509Full;              // corroborated
constexpr uint64_t SET_CLOCK_TIME = 0x04D21127C5AD3A60ull;              // verified-high
constexpr uint64_t GET_CLOCK_HOURS = 0x3D4E6E6637D30DF7ull;             // verified-high
constexpr uint64_t GET_CLOCK_MINUTES = 0x47DC2440B1E9DDCEull;           // verified-high
constexpr uint64_t GET_CLOCK_SECONDS = 0x9D4A0F7F49EFE541ull;           // verified-high
constexpr uint64_t PAUSE_CLOCK = 0x6D40C881B2E5A6F3ull;                 // corroborated
constexpr uint64_t SET_WEATHER_TYPE = 0x01F6A4A5A6E8B0E5ull;            // verified-high
constexpr uint64_t GET_PREV_WEATHER_TYPE_HASH_NAME = 0x4358CD16B414BD51ull;  // corroborated
constexpr uint64_t GET_NEXT_WEATHER_TYPE_HASH_NAME = 0x09D5557CAEFDE2C9ull;  // corroborated
constexpr uint64_t CLEAR_OVERRIDE_WEATHER = 0x9001C33C7F5C670Eull;      // corroborated
constexpr uint64_t CLEAR_WEATHER_TYPE_PERSIST = 0xECE1B51627A201A3ull;  // corroborated
constexpr uint64_t SET_RANDOM_WEATHER_TYPE = 0x1354C38D91A58041ull;     // corroborated
constexpr uint64_t GET_FORCED_WEATHER = 0x0A2C87B322A9F541ull;          // guide; Kerosene calls it (weather.cpp)
constexpr uint64_t CLEAR_PED_TASKS = 0xE9500D321E10C3EDull;             // corroborated
constexpr uint64_t TASK_VEHICLE_DRIVE_WANDER = 0x62CC82FFB7FEBD6Aull;   // corroborated (not called by Kerosene: EXP)
constexpr uint64_t GET_ENTITY_SPEED = 0x5ACC207E04945AEFull;            // corroborated
constexpr uint64_t FREEZE_ENTITY_POSITION = 0x294E68AB82610485ull;      // corroborated
constexpr uint64_t SET_PED_INTO_VEHICLE = 0x61E3F9C208A4F29Dull;        // corroborated
constexpr uint64_t IS_VEHICLE_SEAT_FREE = 0x355B131B1FAD3E4Eull;        // corroborated
constexpr uint64_t GET_PLAYERS_LAST_VEHICLE = 0xF4F4E615D069188Dull;    // verified-medium
}  // namespace id

// CAM: Kerosene's freecam (src/freecam.cpp) calls these with these arguments; rotation order 2, x pitch, y roll, z yaw.
inline int CREATE_CAMERA(uint32_t type) { return call<int>(id::CREATE_CAMERA, type, false); }
inline void DESTROY_CAM(int cam) { call<void>(id::DESTROY_CAM, cam, false); }
inline void SET_CAM_ACTIVE(int cam, bool on) { call<void>(id::SET_CAM_ACTIVE, cam, on); }
inline void RENDER_SCRIPT_CAMS(bool on) { call<void>(id::RENDER_SCRIPT_CAMS, on, false, 0, true, false, 0); }
inline void SET_CAM_COORD(int cam, Vec3 p) { call<void>(id::SET_CAM_COORD, cam, p, false); }
inline void SET_CAM_ROT(int cam, Vec3 r) { call<void>(id::SET_CAM_ROT, cam, r, 2, false); }
inline void SET_CAM_FOV(int cam, float fov) { call<void>(id::SET_CAM_FOV, cam, fov); }
inline bool IS_CAM_RENDERING(int cam) { return call<bool>(id::IS_CAM_RENDERING, cam); }
inline Vec3 GET_FINAL_RENDERED_CAM_COORD() { return call<Vec3>(id::GET_FINAL_RENDERED_CAM_COORD); }
inline Vec3 GET_GAMEPLAY_CAM_COORD() { return call<Vec3>(id::GET_GAMEPLAY_CAM_COORD); }
inline Vec3 GET_GAMEPLAY_CAM_ROT() { return call<Vec3>(id::GET_GAMEPLAY_CAM_ROT, 2); }
inline float GET_GAMEPLAY_CAM_FOV() { return call<float>(id::GET_GAMEPLAY_CAM_FOV); }
inline bool IS_GAMEPLAY_CAM_RENDERING() { return call<bool>(id::IS_GAMEPLAY_CAM_RENDERING); }
// STREAMING: the world streamed around the free camera, as Kerosene's freecam does.
inline void SET_FOCUS_POS_AND_VEL(Vec3 p) { call<void>(id::SET_FOCUS_POS_AND_VEL, p, vec(0.f, 0.f, 0.f)); }
inline void CLEAR_FOCUS() { call<void>(id::CLEAR_FOCUS); }
// CLOCK
inline int GET_CLOCK_SECONDS() { return call<int>(id::GET_CLOCK_SECONDS); }
// WEATHER, as Kerosene's weather.cpp takes it (read from the game's handler there): (hash, now, persist, overTime,
// seconds, flags, p6). Forced: now and persistent, flags 2 switches the clouds too. In the cycle: now, not persistent.
inline void FORCE_WEATHER(uint32_t hash) { call<void>(id::SET_WEATHER_TYPE, hash, 1, 1, 0, 0.0f, 2, 0); }
inline void CYCLE_WEATHER(uint32_t hash) { call<void>(id::SET_WEATHER_TYPE, hash, 1, 0, 0, 0.0f, 0, 0); }
inline uint32_t GET_PREV_WEATHER_TYPE_HASH_NAME() { return call<uint32_t>(id::GET_PREV_WEATHER_TYPE_HASH_NAME); }
inline uint32_t GET_NEXT_WEATHER_TYPE_HASH_NAME() { return call<uint32_t>(id::GET_NEXT_WEATHER_TYPE_HASH_NAME); }
inline void CLEAR_OVERRIDE_WEATHER() { call<void>(id::CLEAR_OVERRIDE_WEATHER); }
inline void SET_RANDOM_WEATHER_TYPE() { call<void>(id::SET_RANDOM_WEATHER_TYPE, false, false); }
// Whether a weather is forced persistent: the first of the two values it writes (Kerosene's forcedPersist).
inline uint32_t GET_FORCED_WEATHER_PERSIST() {
    alignas(16) uint32_t persist[4] = {};
    alignas(16) uint32_t other[4] = {};
    call<void>(id::GET_FORCED_WEATHER, reinterpret_cast<uint64_t>(persist), reinterpret_cast<uint64_t>(other));
    return persist[0];
}
// TASK: Kerosene clears the player's tasks with (me, FALSE, FALSE). The wander drive's fourth argument is a driving
// style the game names by hash; no name is known, so 0 is passed and the run checks the car really moves.
inline void CLEAR_PED_TASKS(Entity p) { call<void>(id::CLEAR_PED_TASKS, p, false, false); }
inline void TASK_VEHICLE_DRIVE_WANDER(Entity p, Entity v, float speed) {
    call<void>(id::TASK_VEHICLE_DRIVE_WANDER, p, v, speed, 0u, false);
}

// ---- Phone map and Quick Resume (1.2.0). Each of these is called by Kerosene the same way (ids and argument shapes as
// in ViceHook's natives.h); the notes say where.
// MAP / HUD: blips take a style hash first. Kerosene adds, moves and removes its map markers with exactly these
// (src/engine_vicehook.cpp, tested with its lab's blip commands). REMOVE_BLIP takes the address of a 16-byte cell
// holding the id, never the bare id (a small number read as an address would crash the game).
inline int BLIP_ADD_FOR_COORDS(uint32_t style, Vec3 at) { return call<int>(0x09692FFDAAB262ACull, style, at); }  // corroborated
inline bool DOES_BLIP_EXIST(int blip) { return call<bool>(0xBF7F4C4E327D05E8ull, blip); }        // corroborated
inline bool SET_BLIP_COORDS(int blip, Vec3 at) { return call<bool>(0x1DC2B631B0098B0Aull, blip, at); }  // corroborated
inline void REMOVE_BLIP(int* blip) {                                                               // corroborated
    alignas(16) uint64_t cell[2] = {uint64_t(uint32_t(*blip)), 0};
    call<void>(0xB8555AB50D3C3625ull, reinterpret_cast<uint64_t>(cell));
    *blip = 0;
}
// ENTITY / STREAMING: model keys are the game's 64-bit keys, passed and returned whole (Kerosene's game.cpp).
inline uint64_t GET_ENTITY_MODEL(Entity e) { return call<uint64_t>(0x6DEF2C9A2589560Cull, e); }  // corroborated
inline bool IS_MODEL_A_VEHICLE(uint64_t key) { return call<bool>(0xD21824F5CAB09D98ull, key); }  // corroborated
inline void REQUEST_MODEL(uint64_t key) { call<void>(0x9DB903CF05D701C5ull, key, false); }        // corroborated
inline bool HAS_MODEL_LOADED(uint64_t key) { return call<bool>(0x622A2E49ED7C4747ull, key); }    // corroborated
inline void SET_MODEL_AS_NO_LONGER_NEEDED(uint64_t key) { call<void>(0xD742B065B5269106ull, key); }  // corroborated
// CAM / HUD / PLAYER: is the player in plain play (no fade, loading screen or character switch)?
inline bool IS_SCREEN_FADED_IN() { return call<bool>(0x0430B50DC8065BD9ull); }                  // corroborated
inline bool GET_IS_LOADING_SCREEN_ACTIVE() { return call<bool>(0x6F9A64F38E2B40A7ull); }        // corroborated
inline bool IS_PLAYER_SWITCH_IN_PROGRESS() { return call<bool>(0xAD6886E212DF34E0ull); }        // corroborated
// MISC: the weather now is GET_NEXT_WEATHER_TYPE_HASH_NAME above (Kerosene's "shown" weather); setting one the cycle's way: (hash, now, not persistent, no
// transition, 0 s, 0, 0) jumps to it in the weather cycle, which then carries on (Kerosene's weather.cpp).
inline void SET_WEATHER_TYPE_IN_CYCLE(uint32_t hash) {                                             // verified-high (as above)
    call<void>(0x01F6A4A5A6E8B0E5ull, hash, true, false, false, 0.0f, false, false);
}

// ---- Aim assist, recoil and the Realism page (realism.inl). Ids and argument shapes as in ViceHook's natives.h; each
// is checked with nativeExists before the row that needs it is offered. Where Kerosene calls one, the note says so.
namespace id {
constexpr uint64_t GET_PLAYER_INDEX = 0x26A8372BB81C7A4Full;            // corroborated; Kerosene's game::player
constexpr uint64_t IS_PLAYER_FREE_AIMING = 0xB41E31626C906982ull;       // corroborated; Kerosene's crosshair (EXP there)
constexpr uint64_t IS_AIM_CAM_ACTIVE = 0x46F61F889670BA90ull;           // corroborated (not called by Kerosene)
constexpr uint64_t IS_PED_SHOOTING = 0x32F80E5ECB9E97D7ull;             // corroborated; Kerosene's impact effects
constexpr uint64_t IS_PED_IN_COMBAT = 0x9959D871B7A60E03ull;            // corroborated; Kerosene's bodyguards
constexpr uint64_t IS_PED_A_PLAYER = 0x73934974EDACB3CBull;             // corroborated; Kerosene's nearby scan
constexpr uint64_t GET_PED_NEARBY_PEDS = 0x8173B594DC070A03ull;         // corroborated; Kerosene's nearby scan
constexpr uint64_t LOS_PROBE = 0x5CE1AA79C886F927ull;  // START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE; Kerosene's aim line
constexpr uint64_t GET_SHAPE_TEST_RESULT = 0xAEF704E212175383ull;       // corroborated; checked in game by Kerosene
constexpr uint64_t GET_CURRENT_PED_WEAPON = 0x465FE2ABC5781BB4ull;      // corroborated; Kerosene's weapons page
constexpr uint64_t GET_WEAPONTYPE_GROUP = 0xAE6600DA1235EB35ull;        // corroborated; checked in game by Kerosene
constexpr uint64_t IS_PED_DUCKING = 0x4A3A181499F79EF6ull;              // inferred-medium (not called by Kerosene)
constexpr uint64_t IS_ENTITY_IN_AIR = 0xB68DFF497791C813ull;            // corroborated; Kerosene's fall handling
constexpr uint64_t IS_PED_SWIMMING = 0xED6A4B3D621CD89Cull;             // corroborated; Kerosene's player page
constexpr uint64_t GET_ENTITY_HEALTH = 0x158C3F087DC97878ull;           // verified-high
constexpr uint64_t GET_VEHICLE_ENGINE_HEALTH = 0xBC4DDF7E6F240053ull;   // corroborated (not called by Kerosene)
constexpr uint64_t GET_VEHICLE_BODY_HEALTH = 0x81CC3E91BDEEC47Aull;     // corroborated (not called by Kerosene)
constexpr uint64_t SET_VEHICLE_STEER_BIAS = 0x1611B03C7B2551EEull;      // corroborated (not called by Kerosene)
constexpr uint64_t SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER = 0x14308F2177663DBBull;  // corroborated (not called by Kerosene)
}  // namespace id
inline int GET_PLAYER_INDEX() { return call<int>(id::GET_PLAYER_INDEX); }
inline bool IS_PLAYER_FREE_AIMING(int player) { return call<bool>(id::IS_PLAYER_FREE_AIMING, player); }
inline bool IS_AIM_CAM_ACTIVE() { return call<bool>(id::IS_AIM_CAM_ACTIVE); }
inline bool IS_PED_SHOOTING(Entity p) { return call<bool>(id::IS_PED_SHOOTING, p); }
inline bool IS_PED_IN_COMBAT(Entity p, Entity with) { return call<bool>(id::IS_PED_IN_COMBAT, p, with); }
inline bool IS_PED_A_PLAYER(Entity p) { return call<bool>(id::IS_PED_A_PLAYER, p); }
// Writes a pointer to the game's own array of nearby peds into buf[0] (it does not fill buf); -1 as Kerosene passes.
inline void GET_PED_NEARBY_PEDS(Entity p, uint64_t* buf8) {
    call<void>(id::GET_PED_NEARBY_PEDS, p, reinterpret_cast<uint64_t>(buf8), -1);
}
// A line probe from `from` to `to`, leaving `ignore` out, as Kerosene's aim line makes it (-1 and 7 are its flags).
// True when the probe ran; then *hit says whether anything is in the way, with the point and the entity it met.
inline bool LOS_PROBE(Vec3 from, Vec3 to, Entity ignore, bool* hit, Vec3* end, Entity* met) {
    const int h = call<int>(id::LOS_PROBE, from, to, -1, ignore, 7);
    alignas(16) uint64_t hitCell[2] = {}, endCell[2] = {}, normal[2] = {}, ent[2] = {};
    const uint32_t status =
        call<uint32_t>(id::GET_SHAPE_TEST_RESULT, h, reinterpret_cast<uint64_t>(hitCell), reinterpret_cast<uint64_t>(endCell),
                       reinterpret_cast<uint64_t>(normal), reinterpret_cast<uint64_t>(ent), false);
    if (status != 2) return false;
    *hit = (hitCell[0] & 0xFF) != 0;
    std::memcpy(static_cast<void*>(end), endCell, sizeof(Vec3));
    met->a = ent[0];
    met->b = ent[1];
    return true;
}
// The weapon in hand (0 none), read the way Kerosene reads it.
inline uint32_t GET_CURRENT_PED_WEAPON(Entity p) {
    alignas(16) uint64_t out[2] = {};
    call<void>(id::GET_CURRENT_PED_WEAPON, p, reinterpret_cast<uint64_t>(out), 0, false);
    return uint32_t(out[0]);
}
inline uint32_t GET_WEAPONTYPE_GROUP(uint32_t weapon) { return call<uint32_t>(id::GET_WEAPONTYPE_GROUP, weapon); }
inline bool IS_PED_DUCKING(Entity p) { return call<bool>(id::IS_PED_DUCKING, p); }
inline bool IS_ENTITY_IN_AIR(Entity e) { return call<bool>(id::IS_ENTITY_IN_AIR, e); }
inline bool IS_PED_SWIMMING(Entity p) { return call<bool>(id::IS_PED_SWIMMING, p); }
inline int GET_ENTITY_HEALTH(Entity e) { return call<int>(id::GET_ENTITY_HEALTH, e); }
inline float GET_VEHICLE_ENGINE_HEALTH(Entity v) { return call<float>(id::GET_VEHICLE_ENGINE_HEALTH, v); }
inline float GET_VEHICLE_BODY_HEALTH(Entity v) { return call<float>(id::GET_VEHICLE_BODY_HEALTH, v); }
inline void SET_VEHICLE_STEER_BIAS(Entity v, float bias) { call<void>(id::SET_VEHICLE_STEER_BIAS, v, bias); }
inline void SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER(int player, float m) {
    call<void>(id::SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER, player, m);
}

// ---- The aim test range (1.4.0, aim_range.inl): its targets are held still and deleted again the way Kerosene holds
// and deletes the peds it spawns (src/game.cpp deleteEntity, src/npc.cpp): a mission entity first, then DELETE_PED with
// the address of a 16-byte cell holding the reference (never the bare reference), DELETE_ENTITY if it is still there.
namespace id {
constexpr uint64_t SET_ENTITY_AS_MISSION_ENTITY = 0xF7D1A79123E63D77ull;  // corroborated; Kerosene's spawns and deletes
constexpr uint64_t DELETE_PED = 0x066C9A3A33F10EBFull;                    // corroborated; Kerosene's deleteEntity
constexpr uint64_t DELETE_ENTITY = 0x42E65B68B32C7387ull;                 // corroborated; Kerosene's deleteEntity
constexpr uint64_t SET_BLOCKING_OF_NON_TEMPORARY_EVENTS = 0x9268240B607556B2ull;  // corroborated; Kerosene's NPC tasks
}  // namespace id
inline void SET_ENTITY_AS_MISSION_ENTITY(Entity e) { call<void>(id::SET_ENTITY_AS_MISSION_ENTITY, e, true, true); }
inline void DELETE_PED(Entity e) {
    alignas(16) uint64_t cell[2] = {e.a, e.b};
    call<void>(id::DELETE_PED, reinterpret_cast<uint64_t>(cell));
}
inline void DELETE_ENTITY(Entity e) {
    alignas(16) uint64_t cell[2] = {e.a, e.b};
    call<void>(id::DELETE_ENTITY, reinterpret_cast<uint64_t>(cell));
}
inline void SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(Entity p, bool on) { call<void>(id::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, p, on); }

// The game's lowercase one-at-a-time hash (joaat), as ViceHook computes it for weather and loadout names.
constexpr uint32_t joaat(const char* s) {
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
}  // namespace n

}  // namespace gg
