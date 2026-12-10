// GG Extras: the few script natives the addon calls, and the ViceHook exports it needs to call them.
//
// ViceHook (github.com/ACDevkit/Kerosene, sdk/vicehook, MIT) runs plugins as fibers on the game's script thread
// and calls a native by its 64-bit id: nativeInit(id), one nativePush64 per 8-byte cell, nativeCall. An entity is a
// 16-byte reference (two cells); a vector is x,y in one cell and z in the next.
//
// Ids, argument shapes and the confidence notes come from the NativeDB of ScriptHook VI
// (github.com/modpapi/scripthook-vi), CC BY 4.0, as carried in ViceHook's natives.h for game build 1.0.2.1.
// Confidence: verified-* = checked in game by ViceHook/Kerosene; corroborated = name from code layout;
// guide = third-party name. Every native here is also called by Kerosene itself, the same way.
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
}  // namespace n

}  // namespace gg
