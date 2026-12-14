// A fake ViceHook.dll for test/host.cpp: natives go to a handler the host sets (zeros back with none), and every call
// is counted by id.
#include <windows.h>
#include <cstdint>
#include <cstring>
#define X extern "C" __declspec(dllexport)

typedef void (*Handler)(uint64_t id, const uint64_t* args, int count, uint64_t* ret);
typedef int (*Exists)(uint64_t id);
static Handler g_handler;
static Exists g_exists;
static uint64_t g_id, g_args[32], g_ret[4];
static int g_count;
static int g_calls;

X void setHandler(Handler h, Exists e) {
    g_handler = h;
    g_exists = e;
}
X int nativeCalls() { return g_calls; }
X void scriptWait(DWORD) {}
X void nativeInit(uint64_t id) {
    g_id = id;
    g_count = 0;
}
X void nativePush64(uint64_t cell) {
    if (g_count < 32) g_args[g_count++] = cell;
}
X uint64_t* nativeCall() {
    std::memset(g_ret, 0, sizeof g_ret);
    ++g_calls;
    if (g_handler) g_handler(g_id, g_args, g_count, g_ret);
    return g_ret;
}
X BOOL nativeExists(uint64_t id) { return g_exists ? g_exists(id) : TRUE; }
X void keyboardHandlerRegister(void*) {}
X void keyboardHandlerUnregister(void*) {}
