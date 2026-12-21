// The LarpCity bridge to Kerosene, as LarpCity's addons (GG Extras, GG Police) see it.
//
// Kerosene built by LarpCity V2 (mods/kerosene-larpcity, patch 0003, version 0.10.1-alpha+LarpCity.3 or later) exports
// kerosene_larp_bridge_v1. It hands an addon two of Kerosene's own tested paths:
//   spawn_vehicle    the Vehicle Spawner (as a row of Vehicles > Police & Service spawns it, preset and all);
//   apply_loadout    Weapons > Loadouts (what you carry of each kind removed, not dropped; the loadout put in place);
//   carried_weapons  what you carry now, so an addon can put it back later with apply_loadout.
// Each one only queues Kerosene's own job, and works only on Kerosene's UI fiber (an addon's tick, menu row or event):
// from anywhere else it returns KEROSENE_NOT_ACTIVE and does nothing. Stock Kerosene has no such export: find() says
// so, and the rows that need it are greyed out with the reason.
//
// The layout is the one patches/0003-larp-bridge.patch declares in Kerosene's src/larpbridge.cpp.
#pragma once
#include <windows.h>

#include <cstddef>
#include <cstdint>
#include <cstring>

#include "kerosene_addon.h"

extern "C" {
typedef struct KeroLarpBridgeV1 {
    uint32_t size;     // set to sizeof(KeroLarpBridgeV1) before asking
    uint32_t version;  // 1
    int32_t(KEROSENE_CALL* spawn_vehicle)(uint64_t key, const char* setup, const char* label);
    int32_t(KEROSENE_CALL* apply_loadout)(const uint32_t* weapons, uint32_t count, const char* name);
    int32_t(KEROSENE_CALL* carried_weapons)(uint32_t* out, uint32_t capacity, uint32_t* count);
} KeroLarpBridgeV1;
typedef int32_t(KEROSENE_CALL* KeroLarpBridgeGetFn)(KeroLarpBridgeV1* out);
}
static_assert(offsetof(KeroLarpBridgeV1, spawn_vehicle) == 8 && offsetof(KeroLarpBridgeV1, apply_loadout) == 16 &&
                  offsetof(KeroLarpBridgeV1, carried_weapons) == 24 && sizeof(KeroLarpBridgeV1) == 32,
              "the layout Kerosene's src/larpbridge.cpp declares");

namespace larpbridge {
constexpr uint32_t kMaxLoadout = 8;  // apply_loadout takes 1 to 8 weapons

// Looks for the export in the module that holds Kerosene's API (the table's functions are Kerosene's own), then in a
// module called Kerosene.asi. True with *out filled when this Kerosene has the bridge; false (and *out zeroed) when not.
inline bool find(const KeroseneApiV1* api, KeroLarpBridgeV1* out) {
    std::memset(out, 0, sizeof *out);
    FARPROC proc = nullptr;
    if (api && api->register_tick) {
        uintptr_t at = 0;
        std::memcpy(&at, &api->register_tick, sizeof at);
        HMODULE m = nullptr;
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                               reinterpret_cast<LPCWSTR>(at), &m) &&
            m)
            proc = GetProcAddress(m, "kerosene_larp_bridge_v1");
    }
    if (!proc) {
        if (const HMODULE m = GetModuleHandleW(L"Kerosene.asi")) proc = GetProcAddress(m, "kerosene_larp_bridge_v1");
    }
    if (!proc) return false;
    KeroLarpBridgeGetFn get = nullptr;
    std::memcpy(&get, &proc, sizeof get);
    KeroLarpBridgeV1 b{};
    b.size = sizeof b;
    if (get(&b) != KEROSENE_OK || b.version < 1 || !b.spawn_vehicle || !b.apply_loadout || !b.carried_weapons) return false;
    *out = b;
    return true;
}
}  // namespace larpbridge
