// Keeps this addon's file in memory until the game closes. larp keeps the callbacks of the F9 rows and calls them on its
// own thread; ViceHook's reload (Insert) unloads the addon behind its back, and a row pressed after that would run code
// that is gone. ViceHook loads each reload from a new copy in %TEMP%, so the new one works as before; the old one only
// stays there, its rows doing nothing.
#pragma once
#include <windows.h>

inline void keepLoaded() {
    static const char here = 0;
    HMODULE self = nullptr;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, &here, &self);
}
