// A fake Kerosene.asi for the GG Extras and GG Police tests: it only exports kerosene_larp_bridge_v1 (the LarpCity
// bridge, patch 0003), whose three functions the host sets with fakeSetBridge. A host that tests stock Kerosene
// doesn't load it, so the addon finds no bridge.
#include <windows.h>

#include <cstdint>

#include "kerosene_addon.h"
#include "larp_bridge.h"

namespace {
KeroLarpBridgeV1 g_b{};
}

extern "C" __declspec(dllexport) void fakeSetBridge(const KeroLarpBridgeV1* b) {
    if (b) g_b = *b;
}

extern "C" __declspec(dllexport) int32_t KEROSENE_CALL kerosene_larp_bridge_v1(KeroLarpBridgeV1* out) {
    if (!out || out->size < sizeof(KeroLarpBridgeV1)) return KEROSENE_BAD_ARG;
    out->size = sizeof(KeroLarpBridgeV1);
    out->version = 1;
    out->spawn_vehicle = g_b.spawn_vehicle;
    out->apply_loadout = g_b.apply_loadout;
    out->carried_weapons = g_b.carried_weapons;
    return KEROSENE_OK;
}
