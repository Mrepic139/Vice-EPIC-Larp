// GG Extras: photo mode and the benchmark run. Part of gg_extras.cpp: included inside its anonymous namespace, after the
// helpers it uses, so there is still one file to build (build.bat and build-mingw.sh are unchanged).
//
// Photo mode (GG Mod F9 > Photo; F3 > Addons > GG Extras > Photo Mode): the world frozen (SET_TIME_SCALE held every
// frame: 0, or x0.1, the lowest Game Speed Kerosene offers), a free camera (a script camera, made, checked and flown
// the way Kerosene's freecam does it: src/freecam.cpp, MIT), LarpCity's own panels hidden (GG API 3: overlay_hidden), a
// colour filter larp draws (photo_filter), the time of day, the weather, and Take Photo (photo). Leaving puts back the
// camera, the time scale, the clock (its time and whether it ran), the weather and LarpCity's panels.
//
// Benchmark (F9 > Benchmark; F3 > Addons > GG Extras > Benchmark): clear weather, 12:00 and the clock paused; your
// vehicle at the saved start (or where you are), held until the collision there has loaded; then the car drives itself
// (TASK_VEHICLE_DRIVE_WANDER, EXP: kept only if the car really moves) or you drive after a 3-2-1; larp measures 60
// seconds (bench_begin, bench_left, bench_end) and writes logs\benchmark-*.txt. Weather, time and control are put back
// after. Esc or the pad's View (Back) stops a run, and a stopped run writes nothing.
//
// Not offered: hiding the game's HUD and radar (no native that does is known for this game build) and depth of field
// (the camera's DOF natives are guide names only, and Kerosene doesn't call them). Their rows are greyed out and say so.
//
// Every native is checked with nativeExists when GG Extras starts; a feature that lacks one is greyed out with the
// reason (F9: GG API 3's set_disabled; F3: the N/A badge), never called.

// ---- input --------------------------------------------------------------------------------------------------------
// Keys from ViceHook's keyboard handler (onKey); the pad read each tick while photo mode or a run needs it.
std::atomic<bool> g_keyDown[256];
std::atomic<uint32_t> g_keyPress[256];

void shotsKey(DWORD key, bool wasDown, bool isUp) {
    if (key >= 256) return;
    g_keyDown[key].store(!isUp);
    if (!isUp && !wasDown) g_keyPress[key].fetch_add(1);
}
bool keyDown(int vk) { return g_keyDown[vk].load(); }
bool keyPressed(int vk) { return g_keyPress[vk].exchange(0) != 0; }
void forgetKeys() {
    for (auto& k : g_keyDown) k.store(false);
    for (auto& k : g_keyPress) k.store(0);
}

// XINPUT_GAMEPAD's layout (ViceHook's VhPad).
struct Pad {
    WORD buttons = 0;
    BYTE lt = 0, rt = 0;
    SHORT lx = 0, ly = 0, rx = 0, ry = 0;
};
static_assert(sizeof(Pad) == 12, "XINPUT_GAMEPAD's layout");
constexpr WORD kPadUp = 0x0001, kPadDown = 0x0002, kPadLeft = 0x0004, kPadRight = 0x0008, kPadBack = 0x0020;
constexpr WORD kPadL3 = 0x0040, kPadA = 0x1000;
constexpr DWORD kVkPadView = 0xD0;  // VK_GAMEPAD_VIEW, as ViceHook hands pad buttons to the keyboard handler

bool gameInFront() {
    const HWND fg = GetForegroundWindow();
    DWORD pid = 0;
    if (fg) GetWindowThreadProcessId(fg, &pid);
    return fg && pid == GetCurrentProcessId();
}

// Every pad, merged: ViceHook's getPadState where it has one (newer than 0.3.2: looked up, not linked), else XInput,
// as Kerosene's util::padState reads them. Nothing while another program is in front.
bool padState(Pad* out) {
    using GetPad = BOOL (*)(Pad*);
    using XGet = DWORD(WINAPI*)(DWORD, void*);
    static GetPad hook = nullptr;
    static XGet xinput = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        if (const HMODULE vh = GetModuleHandleW(L"ViceHook.dll")) {
            if (const FARPROC p = GetProcAddress(vh, "getPadState")) std::memcpy(&hook, &p, sizeof hook);
        }
        if (!hook) {
            HMODULE x = GetModuleHandleW(L"xinput1_4.dll");
            if (!x) x = LoadLibraryW(L"xinput1_4.dll");
            if (x) {
                if (const FARPROC p = GetProcAddress(x, "XInputGetState")) std::memcpy(&xinput, &p, sizeof xinput);
            }
        }
    }
    *out = Pad{};
    if (!gameInFront()) return false;
    if (hook) return hook(out) != FALSE;
    if (!xinput) return false;
    bool any = false;
    for (DWORD i = 0; i < 4; ++i) {
        struct {
            DWORD packet;
            Pad pad;
        } s{};
        if (xinput(i, &s) != ERROR_SUCCESS) continue;
        any = true;
        out->buttons = WORD(out->buttons | s.pad.buttons);
        out->lt = std::max(out->lt, s.pad.lt);
        out->rt = std::max(out->rt, s.pad.rt);
        if (std::abs(int(s.pad.lx)) + std::abs(int(s.pad.ly)) > std::abs(int(out->lx)) + std::abs(int(out->ly))) {
            out->lx = s.pad.lx;
            out->ly = s.pad.ly;
        }
        if (std::abs(int(s.pad.rx)) + std::abs(int(s.pad.ry)) > std::abs(int(out->rx)) + std::abs(int(out->ry))) {
            out->rx = s.pad.rx;
            out->ry = s.pad.ry;
        }
    }
    return any;
}
float stick(SHORT v) {
    const float f = float(v) / 32767.f;
    return std::fabs(f) < 0.18f ? 0.f : f;
}

// Keeps keys (and the pad's d-pad, A and B) from the game this frame: ViceHook's blockGameInput, looked up by name so
// a ViceHook without it still loads GG Extras.
void blockInput(uint32_t what) {
    using Block = void (*)(uint32_t);
    static Block fn = [] {
        Block f = nullptr;
        if (const HMODULE vh = GetModuleHandleW(L"ViceHook.dll")) {
            if (const FARPROC p = GetProcAddress(vh, "blockGameInput")) std::memcpy(&f, &p, sizeof f);
        }
        return f;
    }();
    if (fn) fn(what);
}
constexpr uint32_t kBlockKeys = 1, kBlockPadNav = 2;  // VH_BLOCK_KEYBOARD, VH_BLOCK_PAD_NAV

// A GG menu (F9, F11) or Kerosene's is open, now or a moment ago (the Esc that closed it isn't ours).
double g_menuSeenAt = -1.0;
bool menusOpen() {
    const bool open = (g_gg && g_gg->menu_open()) ||
                      (g_api && (g_api->get_state(g_api->context) & KEROSENE_STATE_MENU_OPEN) != 0);
    if (open) g_menuSeenAt = now();
    return open;
}
bool menuJustOpen() { return menusOpen() || (g_menuSeenAt >= 0.0 && now() - g_menuSeenAt < 0.35); }

// ---- what larp and the game offer -------------------------------------------------------------------------------
bool haveNatives(std::initializer_list<uint64_t> ids) {
    for (const uint64_t i : ids) {
        if (!nativeExists(i)) {
            logf(KEROSENE_LOG_WARNING, "native 0x%016llX is missing in this game build", (unsigned long long)i);
            return false;
        }
    }
    return true;
}
bool ggHas3() {
    return g_gg && g_gg->version >= 3 && GG_HAS(g_gg, set_disabled) && g_gg->bench_begin && g_gg->bench_end &&
           g_gg->bench_left && g_gg->bench_say && g_gg->overlay_hidden && g_gg->photo && g_gg->photo_filter &&
           g_gg->set_disabled;
}

// Why a feature isn't offered (null: it is). Set by shotsCheck when GG Extras starts; the camera's also when no camera
// type renders.
const char* g_whyWorld = nullptr;
const char* g_whyCam = nullptr;
const char* g_whyClock = nullptr;
const char* g_whySky = nullptr;
const char* g_whyLarp = nullptr;  // photos, filters, hidden panels and the benchmark: larp's GG API 3
const char* g_whyAuto = nullptr;
const char* g_whyBench = nullptr;
const char* const kWhyHud =
    "N/A: no native that hides the game's HUD or radar is known for this game build (Kerosene has none either), so the "
    "HUD stays. LarpCity's own panels are hidden in photo mode, and photos never have them.";
const char* const kWhyDof =
    "N/A: the camera's depth-of-field natives are only guide names here (not checked in game, and Kerosene doesn't call "
    "them). A wrong one can crash the game, so GG Extras leaves depth of field out.";

void shotsCheck() {
    g_whyLarp = ggHas3() ? nullptr : "N/A: needs LarpCity V2 with GG API 3 (photos, filters and benchmarks are larp's)";
    g_whyWorld = haveNatives({gg::n::id::SET_TIME_SCALE}) ? nullptr : "N/A: this game build lacks SET_TIME_SCALE";
    g_whyCam = haveNatives({gg::n::id::CREATE_CAMERA, gg::n::id::DESTROY_CAM, gg::n::id::SET_CAM_ACTIVE,
                            gg::n::id::RENDER_SCRIPT_CAMS, gg::n::id::SET_CAM_COORD, gg::n::id::SET_CAM_ROT,
                            gg::n::id::SET_CAM_FOV, gg::n::id::IS_CAM_RENDERING, gg::n::id::GET_FINAL_RENDERED_CAM_COORD,
                            gg::n::id::GET_GAMEPLAY_CAM_COORD, gg::n::id::GET_GAMEPLAY_CAM_ROT,
                            gg::n::id::IS_GAMEPLAY_CAM_RENDERING, gg::n::id::SET_FOCUS_POS_AND_VEL,
                            gg::n::id::CLEAR_FOCUS, gg::n::id::FREEZE_ENTITY_POSITION})
                   ? nullptr
                   : "N/A: this game build lacks a camera native the free camera needs";
    g_whyClock = haveNatives({gg::n::id::SET_CLOCK_TIME, gg::n::id::GET_CLOCK_HOURS, gg::n::id::GET_CLOCK_MINUTES,
                              gg::n::id::GET_CLOCK_SECONDS, gg::n::id::PAUSE_CLOCK})
                     ? nullptr
                     : "N/A: this game build lacks a clock native";
    g_whySky = haveNatives({gg::n::id::SET_WEATHER_TYPE, gg::n::id::GET_PREV_WEATHER_TYPE_HASH_NAME,
                            gg::n::id::GET_NEXT_WEATHER_TYPE_HASH_NAME, gg::n::id::CLEAR_OVERRIDE_WEATHER,
                            gg::n::id::CLEAR_WEATHER_TYPE_PERSIST, gg::n::id::SET_RANDOM_WEATHER_TYPE,
                            gg::n::id::GET_FORCED_WEATHER})
                   ? nullptr
                   : "N/A: this game build lacks a weather native";
    g_whyAuto = haveNatives({gg::n::id::TASK_VEHICLE_DRIVE_WANDER, gg::n::id::CLEAR_PED_TASKS, gg::n::id::GET_ENTITY_SPEED})
                    ? nullptr
                    : "N/A: this game build lacks the drive task: you drive";
    g_whyBench = g_whyLarp ? g_whyLarp
                 : haveNatives({gg::n::id::FREEZE_ENTITY_POSITION, gg::n::id::SET_PED_INTO_VEHICLE,
                                gg::n::id::IS_VEHICLE_SEAT_FREE, gg::n::id::GET_PLAYERS_LAST_VEHICLE})
                     ? nullptr
                     : "N/A: this game build lacks a vehicle native the run needs";
}

// ---- GG Extras' own file, and Kerosene's -------------------------------------------------------------------------
std::wstring wide(const char* s) {
    const int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, nullptr, 0);
    if (n <= 1) return std::wstring();
    std::wstring w(size_t(n - 1), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s, -1, &w[0], n);
    return w;
}
// mods\Kerosene\addons\<id>\ (Kerosene makes it).
std::wstring dataDir() {
    char buf[1024] = {};
    if (!g_api || g_api->get_data_dir(g_api->context, buf, sizeof buf) != KEROSENE_OK) return std::wstring();
    return wide(buf);
}

struct Ini {
    std::vector<std::pair<std::string, std::string>> kv;
    std::string get(const char* key) const {
        for (const auto& p : kv)
            if (p.first == key) return p.second;
        return std::string();
    }
    void set(const char* key, const std::string& v) {
        for (auto& p : kv)
            if (p.first == key) {
                p.second = v;
                return;
            }
        kv.emplace_back(key, v);
    }
};
std::string trimmed(const std::string& s) {
    const size_t a = s.find_first_not_of(" \t\r\n"), b = s.find_last_not_of(" \t\r\n");
    return a == std::string::npos ? std::string() : s.substr(a, b - a + 1);
}
Ini readIni(const std::wstring& path) {
    Ini ini;
    if (path.empty()) return ini;
    FILE* f = _wfopen(path.c_str(), L"rb");
    if (!f) return ini;
    char line[512];
    while (fgets(line, sizeof line, f)) {
        const std::string l = trimmed(line);
        const size_t eq = l.find('=');
        if (l.empty() || l[0] == '#' || l[0] == ';' || eq == std::string::npos) continue;
        ini.kv.emplace_back(trimmed(l.substr(0, eq)), trimmed(l.substr(eq + 1)));
    }
    fclose(f);
    return ini;
}
// Whole or not at all: a temporary file, then moved over the old one.
bool writeIni(const std::wstring& path, const Ini& ini, const char* header) {
    if (path.empty()) return false;
    const std::wstring part = path + L".part";
    FILE* f = _wfopen(part.c_str(), L"wb");
    if (!f) return false;
    bool ok = fputs(header, f) >= 0;
    for (const auto& p : ini.kv) ok = ok && fprintf(f, "%s=%s\n", p.first.c_str(), p.second.c_str()) > 0;
    ok = fclose(f) == 0 && ok;
    if (ok) ok = MoveFileExW(part.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != FALSE;
    if (!ok) DeleteFileW(part.c_str());
    return ok;
}
std::wstring ourIni() {
    const std::wstring d = dataDir();
    return d.empty() ? d : d + L"gg-extras.ini";
}
const char* const kIniHeader = "# GG Extras (LarpCity V2): the benchmark's start and the free camera's type. Safe to delete.\n";

// 1.5.0 took the aim test range out: the spot its "Set test range here" kept (aim_range=) goes from the file. The file
// is written only when it has that line.
void dropOldRangeSpot() {
    Ini ini = readIni(ourIni());
    const size_t had = ini.kv.size();
    ini.kv.erase(std::remove_if(ini.kv.begin(), ini.kv.end(), [](const auto& p) { return p.first == "aim_range"; }), ini.kv.end());
    if (ini.kv.size() != had && writeIni(ourIni(), ini, kIniHeader))
        logf(KEROSENE_LOG_INFO, "gg-extras.ini: the old aim test range spot taken out");
}

struct Start {
    bool have = false;
    float x = 0, y = 0, z = 0, heading = 0;
};
Start g_start;
uint32_t g_camType = 0;  // the camera type that rendered last time (0: none yet)

void loadShotsIni() {
    const Ini ini = readIni(ourIni());
    Start s;
    s.have = sscanf(ini.get("bench_start").c_str(), "%f %f %f %f", &s.x, &s.y, &s.z, &s.heading) == 4 &&
             finite3(s.x, s.y, s.z) && std::isfinite(s.heading);
    g_start = s;
    g_camType = uint32_t(strtoul(ini.get("camera_type").c_str(), nullptr, 0));
}
bool saveShotsIni() {
    Ini ini = readIni(ourIni());
    char buf[96];
    if (g_start.have) {
        snprintf(buf, sizeof buf, "%.2f %.2f %.2f %.1f", g_start.x, g_start.y, g_start.z, g_start.heading);
        ini.set("bench_start", buf);
    }
    if (g_camType) {
        snprintf(buf, sizeof buf, "0x%08X", g_camType);
        ini.set("camera_type", buf);
    }
    return writeIni(ourIni(), ini, kIniHeader);
}
// The camera type Kerosene's freecam found to render (its settings.ini, two folders up), read only.
uint32_t keroseneCamType() {
    const std::wstring d = dataDir();
    if (d.empty()) return 0;
    return uint32_t(strtoul(readIni(d + L"..\\..\\settings.ini").get("freecam_cam_hash").c_str(), nullptr, 0));
}

// ---- rotations: degrees or radians, learned from the gameplay camera as Kerosene's game.cpp does ----------------
int g_units = 0;  // 0 not known yet (degrees, as Kerosene assumes), 1 degrees, 2 radians
int g_degVotes = 0, g_radVotes = 0;
double g_unitsAt = 0;
bool rotIsDegrees() { return g_units != 2; }
float toGame(float deg) { return rotIsDegrees() ? deg : deg * 0.01745329252f; }
float toDeg(float v) { return rotIsDegrees() ? v : v * 57.2957795f; }
float wrap180(float a) {
    while (a > 180.f) a -= 360.f;
    while (a < -180.f) a += 360.f;
    return a;
}
Vec3 dirFrom(Vec3 rot, bool degrees) {
    const float k = degrees ? 0.01745329252f : 1.0f;
    const float px = rot.x * k, yz = rot.z * k;
    return vec(-std::sin(yz) * std::cos(px), std::cos(yz) * std::cos(px), std::sin(px));
}
float dot3(Vec3 a, Vec3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
float dist3(Vec3 a, Vec3 b) {
    const Vec3 d = vec(a.x - b.x, a.y - b.y, a.z - b.z);
    return std::sqrt(dot3(d, d));
}
// The gameplay camera looks at the player: which reading of its rotation points there.
void learnUnits() {
    if (g_units != 0 || g_whyCam || now() - g_unitsAt < 0.25) return;
    g_unitsAt = now();
    if (!n::IS_GAMEPLAY_CAM_RENDERING()) return;
    const Entity p = me();
    if (!usable(p)) return;
    const Vec3 cam = n::GET_GAMEPLAY_CAM_COORD(), rot = n::GET_GAMEPLAY_CAM_ROT();
    Vec3 to = n::GET_ENTITY_COORDS(p);
    to = vec(to.x - cam.x, to.y - cam.y, to.z + 0.4f - cam.z);
    const float len = std::sqrt(dot3(to, to));
    if (len < 0.5f) return;
    to = vec(to.x / len, to.y / len, to.z / len);
    const float dd = dot3(dirFrom(rot, true), to), dr = dot3(dirFrom(rot, false), to);
    if (std::fabs(dd - dr) < 0.4f) return;  // this angle can't tell them apart
    if (dd > 0.8f && dd > dr) ++g_degVotes;
    if (dr > 0.8f && dr > dd) ++g_radVotes;
    if (g_degVotes >= 12 && g_degVotes > g_radVotes * 4) g_units = 1;
    if (g_radVotes >= 12 && g_radVotes > g_degVotes * 4) g_units = 2;
    if (g_units) logf(KEROSENE_LOG_INFO, "camera rotations are %s", g_units == 1 ? "degrees" : "radians");
}

// ---- the clock: whether it runs, seen from its seconds moving --------------------------------------------------
int g_clockSeen = -1;
double g_clockMovedAt = 0, g_clockReadAt = 0;
int clockNow() { return n::GET_CLOCK_HOURS() * 3600 + n::GET_CLOCK_MINUTES() * 60 + n::GET_CLOCK_SECONDS(); }
void watchClock() {
    if (g_whyClock || now() - g_clockReadAt < 0.25) return;
    g_clockReadAt = now();
    const int t = clockNow();
    if (t != g_clockSeen) g_clockMovedAt = now();
    g_clockSeen = t;
}
bool clockRuns() { return g_clockSeen < 0 || now() - g_clockMovedAt < 1.5; }

struct ClockSnap {
    bool taken = false;
    int h = 0, m = 0, s = 0;
    bool paused = false;
};
ClockSnap takeClock() {
    ClockSnap c;
    if (g_whyClock) return c;
    c.taken = true;
    c.h = n::GET_CLOCK_HOURS();
    c.m = n::GET_CLOCK_MINUTES();
    c.s = n::GET_CLOCK_SECONDS();
    c.paused = !clockRuns() || g_on[kFreezeClock];
    return c;
}
void restoreClock(const ClockSnap& c, bool andTime) {
    if (!c.taken) return;
    if (andTime) n::SET_CLOCK_TIME(c.h, c.m, c.s);
    n::PAUSE_CLOCK(c.paused);
    g_clockSeen = -1;
}

// ---- weather: forced and handed back the way Kerosene's weather.cpp does it ----------------------------------------
struct SkySnap {
    bool taken = false;
    uint32_t next = 0;
    bool forced = false;  // a weather was forced persistent (Kerosene's, or Keep this weather)
};
SkySnap takeSky() {
    SkySnap s;
    if (g_whySky) return s;
    s.taken = true;
    s.next = n::GET_NEXT_WEATHER_TYPE_HASH_NAME();
    s.forced = n::GET_FORCED_WEATHER_PERSIST() != 0;
    return s;
}
// True when the game now shows it.
bool forceSky(uint32_t hash) {
    if (g_whySky) return false;
    n::FORCE_WEATHER(hash);
    return n::GET_NEXT_WEATHER_TYPE_HASH_NAME() == hash;
}
void restoreSky(const SkySnap& s) {
    if (!s.taken) return;
    if (s.forced) {
        if (s.next) n::FORCE_WEATHER(s.next);
        return;
    }
    n::CLEAR_OVERRIDE_WEATHER();
    n::CLEAR_WEATHER_TYPE_PERSIST();
    // A forced weather that isn't in the cycle stays persistent after the clear: setting one that is, the cycle's way,
    // ends it (the weather from before first, then the one the clear moved to).
    for (const uint32_t h : {s.next, n::GET_NEXT_WEATHER_TYPE_HASH_NAME()}) {
        if (!n::GET_FORCED_WEATHER_PERSIST()) break;
        if (h) n::CYCLE_WEATHER(h);
    }
    if (n::GET_FORCED_WEATHER_PERSIST()) {
        n::SET_RANDOM_WEATHER_TYPE();
        const uint32_t h = n::GET_NEXT_WEATHER_TYPE_HASH_NAME();
        if (h) n::CYCLE_WEATHER(h);
    }
}

// ---- the rows both menus show: one value each, kept in step ------------------------------------------------------
enum Sh : int { shWorld, shCam, shSpeed, shFov, shRoll, shFilter, shTime, shSky, shDrive, shPhotoOn, shCount };
struct ShRow {
    int32_t gg = -1;     // the F9 control
    KeroItem kero = 0;   // the F3 item
    char kind = 'l';     // 't' switch, 'l' list, 'f' number
    float atGg = -1e9f, atKero = -1e9f;  // what each menu was last given
    const char* why = nullptr;           // greyed out, and why
};
std::atomic<float> g_sh[shCount];
ShRow g_shRow[shCount];
double g_mirroredAt = 0;

const char* const kWorldNames[] = {"Frozen (EXP)", "Slow (x0.1)", "Running"};
const float kWorldScales[] = {0.0f, 0.1f, 1.0f};
const char* const kFilterNames[] = {"Off", "Warm", "Cool", "Noir (B&W)", "Vivid", "Film"};
const char* const kDriveNames[] = {"Auto-drive (EXP)", "You drive"};
constexpr int kTimeCount = 48;  // every half hour
char g_timeText[kTimeCount][12];
const char* g_timeNames[kTimeCount];
constexpr int kSkyCount = 1 + int(sizeof(kWeathers) / sizeof(kWeathers[0]));
const char* g_skyNames[kSkyCount];
constexpr float kCamRange = 60.f;  // how far the free camera goes from you

void shotsNames() {
    for (int i = 0; i < kTimeCount; ++i) {
        snprintf(g_timeText[i], sizeof g_timeText[i], "%02d:%02d", i / 2, (i % 2) * 30);
        g_timeNames[i] = g_timeText[i];
    }
    g_skyNames[0] = "As it was";
    for (int i = 1; i < kSkyCount; ++i) g_skyNames[i] = kWeatherNames[i - 1];
}
void shotsDefaults() {
    const float d[shCount] = {0.f, 1.f, 1.f, 50.f, 0.f, 0.f, 24.f, 0.f, 0.f, 0.f};
    for (int k = 0; k < shCount; ++k) {
        g_sh[k].store(d[k]);
        g_shRow[k] = ShRow{};
    }
    g_shRow[shCam].kind = g_shRow[shPhotoOn].kind = 't';
    g_shRow[shSpeed].kind = g_shRow[shFov].kind = g_shRow[shRoll].kind = 'f';
}
int shInt(int k, int count) {
    const int v = int(std::lround(g_sh[k].load()));
    return v >= 0 && v < count ? v : 0;
}

// Both menus show each value; the one changed in one menu is put in the other (a few times a second at most: F9 keeps
// what it is given in its file).
void mirrorRows() {
    if (now() - g_mirroredAt < 0.3) return;
    g_mirroredAt = now();
    for (int k = 0; k < shCount; ++k) {
        ShRow& r = g_shRow[k];
        const float v = g_sh[k].load();
        if (r.gg >= 0 && g_gg && v != r.atGg) {
            r.atGg = v;
            g_gg->set_value(r.gg, v);
        }
        if (r.kero && g_api && v != r.atKero) {
            r.atKero = v;
            void* c = g_api->context;
            if (r.kind == 't') g_api->item_set_toggle(c, r.kero, v != 0.f ? 1 : 0);
            else if (r.kind == 'l') g_api->item_set_list(c, r.kero, int32_t(std::lround(v)));
            else g_api->item_set_float(c, r.kero, v);
        }
    }
}

// Greys a row out in both menus (now, or once it exists).
void greyOut(int k, const char* why) {
    ShRow& r = g_shRow[k];
    r.why = why;
    if (!why) return;
    if (r.gg >= 0 && ggHas3()) g_gg->set_disabled(r.gg, why);
    if (r.kero && g_api) {
        g_api->item_set_badge(g_api->context, r.kero, KEROSENE_BADGE_NA);
        g_api->item_set_description(g_api->context, r.kero, why);
    }
}

// Notices: in photo mode LarpCity's own are hidden, so they go to Kerosene's corner (it isn't in photos either).
void shotSay(bool gg, const char* fmt, ...) {
    char buf[256];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (gg && g_gg) return g_gg->notify(buf);
    if (g_api) g_api->notify(g_api->context, buf);
}

// ---- photo mode -------------------------------------------------------------------------------------------------
struct Photo {
    bool on = false;
    ClockSnap clock;
    SkySnap sky;
    bool timeChanged = false, skyChanged = false;
    int time = -1, skyPick = 0, filter = -1, world = -1;
    bool slowed = false;
    double pausedAt = 0;
    // the free camera
    bool camOn = false, camVerified = false, frozePlayer = false;
    int cam = -1;
    std::vector<uint32_t> types;
    size_t next = 0;
    double verifyAt = 0, lastTick = 0;
    Vec3 pos, anchor, lastGp;
    bool haveGp = false;
    float yaw = 0, pitch = 0;
    WORD padWas = 0;
    float shownFov = -1.f, shownRoll = 1e9f;
};
Photo g_ph;
int32_t g_phLabel = -1;   // F9: the state row
char g_phState[64] = "off";

void setPhotoState(const char* s) {
    snprintf(g_phState, sizeof g_phState, "%s", s);
    if (g_gg && g_phLabel >= 0) g_gg->set_label(g_phLabel, g_phState);
}

void camApply() {
    if (g_ph.cam < 0) return;
    n::SET_CAM_COORD(g_ph.cam, g_ph.pos);
    n::SET_CAM_ROT(g_ph.cam, vec(toGame(g_ph.pitch), toGame(g_sh[shRoll].load()), toGame(g_ph.yaw)));
    n::SET_CAM_FOV(g_ph.cam, std::max(10.f, std::min(120.f, g_sh[shFov].load())));
}
void camDrop() {
    if (g_ph.cam >= 0) {
        n::SET_CAM_ACTIVE(g_ph.cam, false);
        n::DESTROY_CAM(g_ph.cam);
    }
    g_ph.cam = -1;
}
// The next camera type that makes a camera; false when none is left.
bool camTry() {
    while (g_ph.next < g_ph.types.size()) {
        const uint32_t t = g_ph.types[g_ph.next++];
        const int cam = n::CREATE_CAMERA(t);
        if (cam < 0) continue;
        g_ph.cam = cam;
        n::SET_CAM_ACTIVE(cam, true);
        camApply();
        n::RENDER_SCRIPT_CAMS(true);
        g_ph.verifyAt = now() + 0.4;
        g_ph.camVerified = false;
        logf(KEROSENE_LOG_INFO, "photo mode: trying camera type 0x%08X (handle %d)", t, cam);
        return true;
    }
    return false;
}
// No free camera this session: its rows greyed out with why.
void camBroken(const char* why) {
    g_whyCam = why;
    for (const int k : {int(shCam), int(shSpeed), int(shFov), int(shRoll)}) greyOut(k, why);
}
void camStop() {
    if (!g_ph.camOn) return;
    camDrop();
    n::RENDER_SCRIPT_CAMS(false);
    n::CLEAR_FOCUS();
    const Entity p = me();
    if (g_ph.frozePlayer && exists(p)) n::FREEZE_ENTITY_POSITION(p, false);
    g_ph.frozePlayer = false;
    g_ph.camOn = false;
}
void camStart() {
    const Entity p = me();
    if (g_ph.camOn || g_whyCam || !usable(p)) return;
    g_ph.types.clear();
    for (const uint32_t t : {g_camType, keroseneCamType(), n::joaat("DEFAULT_SCRIPTED_CAMERA"),
                             n::joaat("DEFAULT_SCRIPTED_FLY_CAMERA")}) {
        if (t && std::find(g_ph.types.begin(), g_ph.types.end(), t) == g_ph.types.end()) g_ph.types.push_back(t);
    }
    g_ph.next = 0;
    g_ph.pos = n::GET_GAMEPLAY_CAM_COORD();
    const Vec3 r = n::GET_GAMEPLAY_CAM_ROT();
    g_ph.yaw = toDeg(r.z);
    g_ph.pitch = toDeg(r.x);
    g_ph.haveGp = false;
    g_ph.anchor = n::GET_ENTITY_COORDS(p);
    if (!finite3(g_ph.pos.x, g_ph.pos.y, g_ph.pos.z)) g_ph.pos = g_ph.anchor;
    if (!camTry()) {
        camBroken("N/A: no script camera could be made in this game build");
        shotSay(false, "GG Extras: the free camera isn't available here (no camera could be made)");
        return;
    }
    g_ph.camOn = true;
    g_ph.frozePlayer = true;
    n::FREEZE_ENTITY_POSITION(p, true);
}

// The camera's first frames: it renders (it is the game's camera now, or the rendered one is where it was put), or the
// next type is tried; with none left the free camera is off for the session and the game's camera stays.
void camVerify() {
    if (g_ph.camVerified || now() < g_ph.verifyAt) return;
    const Vec3 rc = n::GET_FINAL_RENDERED_CAM_COORD();
    if (n::IS_CAM_RENDERING(g_ph.cam) || dist3(rc, g_ph.pos) < 2.0f) {
        g_ph.camVerified = true;
        const uint32_t t = g_ph.types[g_ph.next - 1];
        if (t != g_camType) {
            g_camType = t;
            saveShotsIni();
        }
        logf(KEROSENE_LOG_INFO, "photo mode: camera type 0x%08X renders", t);
        return;
    }
    camDrop();
    if (camTry()) return;
    camStop();
    camBroken("N/A: no script camera type renders in this game build (photo mode keeps the game's camera)");
    shotSay(false, "GG Extras: the free camera didn't render, so photo mode keeps the game's camera");
}

// One frame of flight: Kerosene's freecam controls, the pad's right stick and d-pad added, kept within kCamRange.
void camFly(float dt, bool menu, bool padRead, const Pad& pad) {
    const bool havePad = !menu && padRead;
    const float rx = havePad ? stick(pad.rx) : 0.f, ry = havePad ? stick(pad.ry) : 0.f;
    // Look: the right stick, else the gameplay camera's turns (the mouse moves it), plus the arrow keys.
    const Vec3 gr = n::GET_GAMEPLAY_CAM_ROT();
    if (rx != 0.f || ry != 0.f) {
        g_ph.yaw -= rx * 90.f * dt;
        g_ph.pitch += ry * 90.f * dt;
    } else if (g_ph.haveGp) {
        g_ph.yaw += wrap180(toDeg(gr.z) - toDeg(g_ph.lastGp.z));
        g_ph.pitch += toDeg(gr.x) - toDeg(g_ph.lastGp.x);
    }
    g_ph.lastGp = gr;
    g_ph.haveGp = true;
    float fwd = 0, side = 0, up = 0, zoom = 0, roll = 0;
    if (!menu) {
        const float turn = 90.f * dt;
        if (keyDown(VK_LEFT)) g_ph.yaw += turn;
        if (keyDown(VK_RIGHT)) g_ph.yaw -= turn;
        if (keyDown(VK_UP)) g_ph.pitch += turn;
        if (keyDown(VK_DOWN)) g_ph.pitch -= turn;
        fwd += (keyDown('W') ? 1.f : 0.f) - (keyDown('S') ? 1.f : 0.f);
        side += (keyDown('D') ? 1.f : 0.f) - (keyDown('A') ? 1.f : 0.f);
        up += ((keyDown(VK_SPACE) || keyDown('E')) ? 1.f : 0.f) - ((keyDown(VK_CONTROL) || keyDown('Q')) ? 1.f : 0.f);
        zoom += (keyDown('X') ? 1.f : 0.f) - (keyDown('Z') ? 1.f : 0.f);
        roll += (keyDown('T') ? 1.f : 0.f) - (keyDown('R') ? 1.f : 0.f);
    }
    if (havePad) {
        fwd += stick(pad.ly);
        side += stick(pad.lx);
        up += float(pad.rt) / 255.f - float(pad.lt) / 255.f;
        zoom += ((pad.buttons & kPadDown) ? 1.f : 0.f) - ((pad.buttons & kPadUp) ? 1.f : 0.f);
        roll += ((pad.buttons & kPadRight) ? 1.f : 0.f) - ((pad.buttons & kPadLeft) ? 1.f : 0.f);
    }
    g_ph.yaw = wrap180(g_ph.yaw);
    g_ph.pitch = std::max(-89.f, std::min(89.f, g_ph.pitch));
    if (zoom != 0.f) g_sh[shFov].store(std::max(10.f, std::min(120.f, g_sh[shFov].load() + zoom * 40.f * dt)));
    if (roll != 0.f) g_sh[shRoll].store(std::max(-45.f, std::min(45.f, g_sh[shRoll].load() + roll * 30.f * dt)));
    const bool fast = keyDown(VK_SHIFT) || (havePad && (pad.buttons & kPadL3));
    const float mult = (fast ? 4.f : 1.f) * (keyDown(VK_MENU) ? 0.25f : 1.f);
    const float v = 10.f * std::max(0.1f, g_sh[shSpeed].load()) * mult * dt;
    const float k = 0.01745329252f;
    const Vec3 f = vec(-std::sin(g_ph.yaw * k) * std::cos(g_ph.pitch * k), std::cos(g_ph.yaw * k) * std::cos(g_ph.pitch * k),
                       std::sin(g_ph.pitch * k));
    const Vec3 r = vec(std::cos(g_ph.yaw * k), std::sin(g_ph.yaw * k), 0.f);
    Vec3 to = vec(g_ph.pos.x + (f.x * fwd + r.x * side) * v, g_ph.pos.y + (f.y * fwd + r.y * side) * v,
                  g_ph.pos.z + (f.z * fwd + up) * v);
    // Kept within reach of you: the world is only streamed in around you.
    const float d = dist3(to, g_ph.anchor);
    if (d > kCamRange) {
        const float s = kCamRange / d;
        to = vec(g_ph.anchor.x + (to.x - g_ph.anchor.x) * s, g_ph.anchor.y + (to.y - g_ph.anchor.y) * s,
                 g_ph.anchor.z + (to.z - g_ph.anchor.z) * s);
    }
    g_ph.pos = to;
    camApply();
    n::SET_FOCUS_POS_AND_VEL(g_ph.pos);
}

void filterTo(int f) {
    if (!g_whyLarp) g_gg->photo_filter(f);
}
void takePhoto(bool gg) {
    if (g_whyLarp) return shotSay(gg, "GG Extras: %s", g_whyLarp);
    if (!g_gg->photo()) shotSay(gg, "GG Extras: a photo is being saved already");
}

int timeIndexNow() {
    if (g_whyClock) return 24;
    const int minutes = n::GET_CLOCK_HOURS() * 60 + n::GET_CLOCK_MINUTES();
    return int(std::lround(double(minutes) / 30.0)) % kTimeCount;
}

void photoLeave();

bool photoEnter() {
    const Entity p = me();
    if (g_benchOn) {
        shotSay(true, "GG Extras: stop the benchmark first");
        return false;
    }
    if (!usable(p)) {
        shotSay(true, "GG Extras: photo mode needs you in the game");
        return false;
    }
    forgetKeys();
    g_ph = Photo{};
    g_ph.on = true;
    g_ph.clock = takeClock();
    g_ph.sky = takeSky();
    // The time row starts at the time it is; the weather row at "As it was".
    g_ph.time = timeIndexNow();
    g_sh[shTime].store(float(g_ph.time));
    g_sh[shSky].store(0.f);
    g_sh[shRoll].store(0.f);
    if (!g_whyCam) {
        const float fov = n::GET_GAMEPLAY_CAM_FOV();
        g_sh[shFov].store(std::isfinite(fov) && fov >= 10.f && fov <= 120.f ? fov : 50.f);
    }
    if (g_ph.clock.taken) n::PAUSE_CLOCK(true);
    if (!g_whyLarp) g_gg->overlay_hidden(1);
    g_ph.lastTick = now();
    setPhotoState("on");
    logf(KEROSENE_LOG_INFO, "photo mode on (clock %02d:%02d %s)", g_ph.clock.h, g_ph.clock.m,
         g_ph.clock.paused ? "paused" : "running");
    return true;
}

// Everything photo mode changed, put back.
void photoLeave() {
    if (!g_ph.on) return;
    camStop();
    if (!g_whyWorld && g_ph.slowed) n::SET_TIME_SCALE(1.0f);
    restoreClock(g_ph.clock, g_ph.timeChanged);
    if (g_ph.skyChanged) restoreSky(g_ph.sky);
    if (!g_whyLarp) {
        g_gg->photo_filter(0);
        g_gg->overlay_hidden(0);
    }
    g_ph.on = false;
    g_sh[shPhotoOn].store(0.f);
    setPhotoState("off");
    logf(KEROSENE_LOG_INFO, "photo mode off");
}

void photoTick() {
    const bool want = g_sh[shPhotoOn].load() != 0.f;
    if (want && !g_ph.on && !photoEnter()) g_sh[shPhotoOn].store(0.f);
    if (!want && g_ph.on) photoLeave();
    if (!g_ph.on) return;
    const Entity p = me();
    if (!usable(p)) {  // died, or a loading screen
        g_sh[shPhotoOn].store(0.f);
        photoLeave();
        return;
    }
    const double t = now();
    const float dt = float(std::max(0.0, std::min(0.1, t - g_ph.lastTick)));
    g_ph.lastTick = t;
    blockInput(kBlockKeys | kBlockPadNav);
    // Esc or the pad's View leaves; P or the pad's A takes a photo.
    Pad pad;
    const bool havePad = padState(&pad);
    const WORD pressed = havePad ? WORD(pad.buttons & ~g_ph.padWas) : WORD(0);
    g_ph.padWas = havePad ? pad.buttons : WORD(0);
    const bool menu = menuJustOpen();
    const bool leave = (keyPressed(VK_ESCAPE) || keyPressed(int(kVkPadView)) || (pressed & kPadBack)) && !menu;
    const bool shoot = (keyPressed('P') || (pressed & kPadA)) && !menu;
    if (leave) {
        g_sh[shPhotoOn].store(0.f);
        photoLeave();
        return;
    }
    if (shoot) takePhoto(false);
    // The world.
    const int world = g_whyWorld ? 2 : shInt(shWorld, 3);
    if (world != 2) {
        n::SET_TIME_SCALE(kWorldScales[world]);
        g_ph.slowed = true;
    } else if (g_ph.slowed) {
        n::SET_TIME_SCALE(1.0f);
        g_ph.slowed = false;
    }
    // The time of day, held.
    if (!g_whyClock) {
        const int tod = shInt(shTime, kTimeCount);
        if (tod != g_ph.time) {
            g_ph.time = tod;
            g_ph.timeChanged = true;
            n::SET_CLOCK_TIME(tod / 2, (tod % 2) * 30, 0);
        }
        if (t - g_ph.pausedAt >= 0.5) {
            g_ph.pausedAt = t;
            n::PAUSE_CLOCK(true);
        }
    }
    // The weather.
    const int sky = g_whySky ? 0 : shInt(shSky, kSkyCount);
    if (sky != g_ph.skyPick) {
        g_ph.skyPick = sky;
        if (sky == 0) {
            if (g_ph.skyChanged) restoreSky(g_ph.sky);
            g_ph.skyChanged = false;
        } else {
            g_ph.skyChanged = true;
            if (!forceSky(n::joaat(kWeathers[sky - 1])))
                shotSay(false, "GG Extras: the game didn't take %s here", kWeatherNames[sky - 1]);
        }
    }
    // The filter.
    const int filter = shInt(shFilter, 6);
    if (filter != g_ph.filter) {
        g_ph.filter = filter;
        filterTo(filter);
    }
    // The free camera.
    const bool cam = g_sh[shCam].load() != 0.f && !g_whyCam;
    if (cam && !g_ph.camOn) camStart();
    if (!cam && g_ph.camOn) camStop();
    if (g_ph.camOn) {
        n::FREEZE_ENTITY_POSITION(p, true);
        camFly(dt, menu, havePad, pad);
        camVerify();
    }
    const char* state = g_ph.camOn ? (g_ph.camVerified ? "on, free camera" : "on, checking the camera") : "on";
    if (strcmp(state, g_phState) != 0) setPhotoState(state);
}

// ---- the benchmark ----------------------------------------------------------------------------------------------
struct Bench {
    bool fromGg = false;     // started in F9: its notices go there
    bool restored = true;    // what the run changed is put back
    Entity car;
    bool carHeld = false, driving = false, window = false;
    ClockSnap clock;
    SkySnap sky;
    bool skyChanged = false;
};
Bench g_bench;
uint32_t g_benchRun = 0;  // the current run: a job left over from an earlier one (stopped by Turn Everything Off) touches nothing
std::atomic<bool> g_benchBusy{false};  // for F9's thread
std::atomic<bool> g_benchStop{false};
char g_benchStatus[96] = "none yet";
int32_t g_benchLabel = -1, g_startLabel = -1;
WORD g_benchPadWas = 0;

void benchStatus(const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(g_benchStatus, sizeof g_benchStatus, fmt, ap);
    va_end(ap);
    if (g_gg && g_benchLabel >= 0) g_gg->set_label(g_benchLabel, g_benchStatus);
}
void startText(char* out, size_t cap) {
    if (g_start.have) snprintf(out, cap, "%.0f, %.0f (facing %.0f)", g_start.x, g_start.y, g_start.heading);
    else snprintf(out, cap, "where you are (none saved)");
}
void showStart() {
    char buf[64];
    startText(buf, sizeof buf);
    if (g_gg && g_startLabel >= 0) g_gg->set_label(g_startLabel, buf);
}

// Everything the run changed, put back (also when Kerosene stops GG Extras mid-run). Once.
void benchRestore() {
    if (g_bench.restored) return;
    g_bench.restored = true;
    if (g_bench.window) g_gg->bench_end();
    g_bench.window = false;
    g_gg->bench_say(nullptr);
    const Entity p = me();
    if (g_bench.driving && exists(p)) n::CLEAR_PED_TASKS(p);
    if (g_bench.carHeld) release(g_bench.car);
    g_bench.driving = g_bench.carHeld = false;
    if (g_bench.skyChanged) restoreSky(g_bench.sky);
    restoreClock(g_bench.clock, true);
    g_benchOn = false;
    g_benchBusy.store(false);
}
void benchSay(const char* fmt, ...) {
    char buf[200];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    shotSay(g_bench.fromGg, "%s", buf);
}
// Worker fiber: waits `ms`, a frame at a time; false once the run is to stop (or is no longer the current one).
bool benchWait(uint32_t run, int ms) {
    const double until = now() + double(ms) / 1000.0;
    do {
        if (g_benchStop.load() || run != g_benchRun) return false;
        scriptWait(0);
    } while (now() < until);
    return !g_benchStop.load() && run == g_benchRun;
}
void benchFail(uint32_t run, const char* why) {
    if (run != g_benchRun) return;
    benchStatus("not run: %s", why);
    benchSay("Benchmark not run: %s", why);
}
// Stopped: nothing is written, unless the window had filled just before.
void benchStopped(uint32_t run, const char* why) {
    if (run != g_benchRun || g_bench.restored) return;
    if (g_bench.window && g_gg->bench_left() == 0.f) {
        g_bench.window = false;
        if (g_gg->bench_end()) {
            benchStatus("saved (Larp\\logs)");
            benchSay("Benchmark saved in Larp\\logs");
            return;
        }
    }
    benchStatus("stopped: nothing written");
    benchSay("Benchmark stopped (%s): nothing written", why);
}

void KEROSENE_CALL benchJob(void* user) {
    const uint32_t run = uint32_t(reinterpret_cast<uintptr_t>(user));
    struct Done {
        uint32_t mine;
        ~Done() {
            if (mine == g_benchRun) benchRestore();
        }
    } done{run};
    if (run != g_benchRun) return;
    const Entity p = me();
    if (!usable(p)) return benchFail(run, "you're not in the game right now");
    // The car: the one you're in, or your last one (driver's seat). GG Extras makes none.
    Entity car = vehicleOf(p);
    if (!usable(car)) {
        const Entity last = n::GET_PLAYERS_LAST_VEHICLE();
        if (!usable(last)) return benchFail(run, "get in a vehicle first (GG Extras doesn't make one)");
        if (!n::IS_VEHICLE_SEAT_FREE(last, -1)) return benchFail(run, "your last vehicle's driver seat is taken");
        n::SET_PED_INTO_VEHICLE(p, last, -1);
        const double until = now() + 2.0;
        while (vehicleOf(p) != last && now() < until)
            if (!benchWait(run, 50)) return benchStopped(run, "asked");
        if (vehicleOf(p) != last) return benchFail(run, "you couldn't be put in your last vehicle");
        car = last;
    }
    g_bench.car = car;
    // The same light every run, at normal speed: clear weather, 12:00, the clock held; GG Extras' slow motion waits.
    benchStatus("getting ready");
    if (!g_whyWorld && g_picked[kTimeScale] != 0) n::SET_TIME_SCALE(1.0f);
    bool clear = false, noon = false;
    if (!g_whySky) {
        g_bench.sky = takeSky();
        g_bench.skyChanged = true;
        clear = forceSky(n::joaat("am_clear"));
    }
    if (!g_whyClock) {
        g_bench.clock = takeClock();
        n::SET_CLOCK_TIME(12, 0, 0);
        n::PAUSE_CLOCK(true);
        noon = n::GET_CLOCK_HOURS() == 12;
    }
    // The start: held there until its collision has loaded, then a moment for the rest of the world to stream in.
    hold(car);
    g_bench.carHeld = true;
    if (g_start.have) {
        pushBack(spotOf(car));
        const bool loaded = holdUntilLoaded(car, vec(g_start.x, g_start.y, g_start.z), 500, 8000, &g_start.heading);
        logf(KEROSENE_LOG_INFO, "benchmark: at the start, collision %s", loaded ? "loaded" : "not confirmed");
    }
    if (!benchWait(run, 2000)) return benchStopped(run, "asked");
    if (!usable(car) || !usable(p)) return benchFail(run, "the vehicle or you are gone");
    // Driving: the car drives itself if the game takes the task, else you do after a 3-2-1.
    bool autoDrive = !g_whyAuto && shInt(shDrive, 2) == 0;
    if (autoDrive) {
        release(car);
        g_bench.carHeld = false;
        n::TASK_VEHICLE_DRIVE_WANDER(p, car, 20.f);
        g_bench.driving = true;
        bool moving = false;
        const double until = now() + 6.0;
        while (!moving && now() < until) {
            if (!benchWait(run, 100)) return benchStopped(run, "asked");
            moving = n::GET_ENTITY_SPEED(car) > 3.f;
        }
        if (!moving) {
            n::CLEAR_PED_TASKS(p);
            g_bench.driving = false;
            autoDrive = false;
            benchSay("Benchmark: the car didn't drive itself (auto-drive is EXP), so you drive");
            hold(car);
            g_bench.carHeld = true;
        }
    }
    if (!autoDrive) {
        for (int i = 3; i >= 1; --i) {
            char line[48];
            snprintf(line, sizeof line, "Benchmark in %d, drive", i);
            g_gg->bench_say(line);
            if (!benchWait(run, 1000)) return benchStopped(run, "asked");
        }
        release(car);
        g_bench.carHeld = false;
    }
    // The window: larp counts the frames.
    char scene[48];
    if (autoDrive) snprintf(scene, sizeof scene, "auto-drive%s%s", clear ? ", clear" : "", noon ? ", 12:00" : "");
    else snprintf(scene, sizeof scene, "manual drive");
    if (!g_gg->bench_begin(60.f, scene)) return benchFail(run, "LarpCity is measuring another benchmark");
    g_bench.window = true;
    logf(KEROSENE_LOG_INFO, "benchmark: measuring (%s)", scene);
    const double deadline = now() + 90.0;
    double heldAt = 0;
    for (;;) {
        const float left = g_gg->bench_left();
        if (left == 0.f) break;
        if (left < 0.f) return benchFail(run, "the measurement ended early");
        if (now() > deadline) return benchStopped(run, "the game stopped showing frames");
        if (!usable(p) || !exists(car)) return benchStopped(run, "you or the vehicle are gone");
        if (now() - heldAt >= 0.5) {
            heldAt = now();
            if (g_bench.clock.taken) n::PAUSE_CLOCK(true);
            const int s = int(std::ceil(left));
            benchStatus("measuring: %d:%02d left (%s)", s / 60, s % 60, scene);
        }
        if (!benchWait(run, 100)) return benchStopped(run, "asked");
    }
    g_bench.window = false;
    if (!g_gg->bench_end()) return benchFail(run, "the result wasn't kept");
    benchStatus("saved (%s)", scene);
    benchSay("Benchmark saved in Larp\\logs (%s)", scene);
    logf(KEROSENE_LOG_INFO, "benchmark: done (%s)", scene);
}

void benchStart(bool gg) {
    if (g_benchOn) return;
    if (g_whyBench) return shotSay(gg, "GG Extras: %s", g_whyBench);
    if (g_ph.on) return shotSay(gg, "GG Extras: leave photo mode first");
    if (g_busy) return shotSay(gg, "GG Extras: still teleporting");
    g_bench = Bench{};
    g_bench.fromGg = gg;
    g_bench.restored = false;
    g_benchOn = true;
    g_benchBusy.store(true);
    g_benchStop.store(false);
    forgetKeys();
    const uint32_t run = ++g_benchRun;
    if (g_api->post_job(g_api->context, "GG Extras benchmark", benchJob, reinterpret_cast<void*>(uintptr_t(run))) !=
        KEROSENE_OK) {
        g_bench.restored = true;
        g_benchOn = false;
        g_benchBusy.store(false);
        shotSay(gg, "GG Extras: Kerosene is busy, try again in a moment");
        return;
    }
    benchStatus("getting ready");
    shotSay(gg, "Benchmark: getting ready. Esc or the pad's View stops it");
}

void setStartHere(bool gg) {
    const Entity e = mover();
    if (!usable(e)) return shotSay(gg, "GG Extras: can't save a start right now");
    const Spot s = spotOf(e);
    if (!finite3(s.x, s.y, s.z)) return shotSay(gg, "GG Extras: can't save this spot");
    g_start = Start{true, s.x, s.y, s.z, s.heading};
    showStart();
    shotSay(gg, saveShotsIni() ? "GG Extras: benchmark start saved" : "GG Extras: start set (the file couldn't be written)");
}

// Esc or the pad's View stops a run (not the press that closes a menu).
void benchTick() {
    if (!g_benchOn) {
        keyPressed(VK_ESCAPE);
        keyPressed(int(kVkPadView));
        return;
    }
    Pad pad;
    const bool havePad = padState(&pad);
    const WORD pressed = havePad ? WORD(pad.buttons & ~g_benchPadWas) : WORD(0);
    g_benchPadWas = havePad ? pad.buttons : WORD(0);
    const bool menu = menuJustOpen();
    if ((keyPressed(VK_ESCAPE) || keyPressed(int(kVkPadView)) || (pressed & kPadBack)) && !menu) g_benchStop.store(true);
}

// ---- commands from the two menus --------------------------------------------------------------------------------
enum ShCmd : int { scPhoto, scShot, scHud, scDof, scSetStart, scRun, scCount };
std::atomic<uint32_t> g_shCmdsGg{0}, g_shCmdsKero{0};

void shotsCommand(int c, bool gg) {
    switch (c) {
    case scPhoto: g_sh[shPhotoOn].store(g_ph.on ? 0.f : 1.f); return;
    case scShot: return takePhoto(gg);
    case scHud: return shotSay(gg, "%s", kWhyHud);
    case scDof: return shotSay(gg, "%s", kWhyDof);
    case scSetStart: return setStartHere(gg);
    case scRun:
        if (g_benchOn) {
            g_benchStop.store(true);
            return;
        }
        return benchStart(gg);
    default: return;
    }
}

// The world is photo mode's or a run's: GG Extras' own clock, weather and slow-motion rows wait.
bool worldHeld() { return g_ph.on || g_benchOn; }

// Kerosene's script tick.
void shotsTick() {
    if (!g_api) return;
    learnUnits();
    if (!worldHeld()) watchClock();
    if (!g_ph.on) {
        keyPressed('P');
        if (!g_benchOn) {
            keyPressed(VK_ESCAPE);
            keyPressed(int(kVkPadView));
        }
    }
    for (int c = 0; c < scCount; ++c) {
        const uint32_t bit = 1u << c;
        if (g_shCmdsGg.fetch_and(~bit) & bit) shotsCommand(c, true);
        if (g_shCmdsKero.fetch_and(~bit) & bit) shotsCommand(c, false);
    }
    photoTick();
    benchTick();
    mirrorRows();
}

// Kerosene's Turn Everything Off, or GG Extras switched off: out of photo mode, a run stopped and put back.
void shotsAllOff() {
    g_sh[shPhotoOn].store(0.f);
    photoLeave();
    if (g_benchOn) {
        g_benchStop.store(true);
        benchRestore();
        benchStatus("stopped: nothing written");
    }
}

// ---- the rows ---------------------------------------------------------------------------------------------------
void onShInt(int32_t v, void* u) {
    const int k = untag(u);
    if (k >= 0 && k < shCount) g_sh[k].store(float(v));
}
void onShFloat(float v, void* u) {
    const int k = untag(u);
    if (k >= 0 && k < shCount && std::isfinite(v)) g_sh[k].store(v);
}
void onShButton(void* u) {
    const int c = untag(u);
    if (!g_live.load()) return offNotice();
    if (c >= 0 && c < scCount) g_shCmdsGg.fetch_or(1u << c);
}

// F9's Photo and Benchmark pages (after GG Extras' other pages).
void shotsRows() {
    const bool v3 = ggHas3();
    auto row = [&](int k, int32_t id) {
        ShRow& r = g_shRow[k];
        r.gg = id;
        if (id < 0) return;
        if (r.why) {  // greyed out: shows what GG Extras has (mirrorRows), not what F9 kept
            if (v3) g_gg->set_disabled(id, r.why);
            r.atGg = -1e9f;
            return;
        }
        // Kept from the last run (larp reads it back): taken up here, except what photo mode sets as it starts.
        if (k != shTime && k != shSky) g_sh[k].store(g_gg->get_value(id));
        r.atGg = g_sh[k].load();
    };
    auto about = [](const char* why, const char* text) { return why ? why : text; };
    auto ggButton = [&](int c, const char* label, const char* text, const char* why) {
        const int32_t id = g_gg->add_button(g_mod, label, about(why, text), onShButton, tag(c));
        if (id >= 0 && why && v3) g_gg->set_disabled(id, why);
    };

    g_gg->set_page(g_mod, "Photo");
    ggButton(scPhoto, "Photo mode on / off",
           "EXP: the world frozen, a free camera, LarpCity's panels hidden. Esc or the pad's View leaves; everything goes "
           "back as it was.",
           nullptr);
    g_phLabel = g_gg->add_label(g_mod, "Photo mode", g_phState);
    row(shWorld, g_gg->add_choice(g_mod, "World", about(g_whyWorld, "Frozen holds time at 0 (EXP); Slow is Kerosene's x0.1."),
                                  kWorldNames, 3, 0, onShInt, tag(shWorld)));
    row(shCam, g_gg->add_toggle(g_mod, "Free camera",
                                about(g_whyCam, "EXP: a script camera, as Kerosene's freecam. WASD, Space/Ctrl up and down, "
                                                "Shift fast, mouse or arrows look; pad: sticks and triggers."),
                                1, onShInt, tag(shCam)));
    row(shSpeed, g_gg->add_slider(g_mod, "Camera speed", about(g_whyCam, "10 m/s times this (Shift x4, Alt x0.25)."), 0.1f,
                                  10.f, 0.1f, 1.f, onShFloat, tag(shSpeed)));
    row(shFov, g_gg->add_slider(g_mod, "Field of view", about(g_whyCam, "Degrees. Z / X, or the d-pad up and down."), 10.f,
                                120.f, 1.f, 50.f, onShFloat, tag(shFov)));
    row(shRoll, g_gg->add_slider(g_mod, "Roll", about(g_whyCam, "Degrees. R / T, or the d-pad left and right."), -45.f, 45.f,
                                 1.f, 0.f, onShFloat, tag(shRoll)));
    row(shFilter, g_gg->add_choice(g_mod, "Filter", about(g_whyLarp, "Drawn by LarpCity over the picture in photo mode."),
                                   kFilterNames, 6, 0, onShInt, tag(shFilter)));
    row(shTime, g_gg->add_choice(g_mod, "Time of day", about(g_whyClock, "EXP: the clock is held while photo mode is on."),
                                 g_timeNames, kTimeCount, 24, onShInt, tag(shTime)));
    row(shSky, g_gg->add_choice(g_mod, "Weather", about(g_whySky, "EXP: forced as Kerosene forces it; As it was hands it back."),
                                g_skyNames, kSkyCount, 0, onShInt, tag(shSky)));
    ggButton(scShot, "Take photo",
           "The next frame, without LarpCity's panels, to Pictures\\LarpCity V2. P or the pad's A in photo mode.", g_whyLarp);
    ggButton(scHud, "Hide game HUD", kWhyHud, kWhyHud);
    ggButton(scDof, "Depth of field", kWhyDof, kWhyDof);
    g_gg->add_label(g_mod, "Keys", "WASD fly, Space/Ctrl up/down, Z/X zoom, R/T roll, P photo, Esc leave");

    g_gg->set_page(g_mod, "Benchmark");
    ggButton(scSetStart, "Set start here", "Where you are now (in your vehicle) becomes the run's start. Kept in GG Extras' file.",
           g_whyBench);
    char start[64];
    startText(start, sizeof start);
    g_startLabel = g_gg->add_label(g_mod, "Start", start);
    row(shDrive, g_gg->add_choice(g_mod, "Driving",
                                  about(g_whyAuto, "Auto-drive (EXP): the car drives itself; if it doesn't move, you drive."),
                                  kDriveNames, 2, 0, onShInt, tag(shDrive)));
    ggButton(scRun, "Run benchmark (60 s)",
           "Clear weather, 12:00, at the start; then 60 s measured into Larp\\logs. Again, Esc or the pad's View stops it; "
           "a stopped run writes nothing.",
           g_whyBench);
    g_benchLabel = g_gg->add_label(g_mod, "Last run", g_benchStatus);
}

// F3: Kerosene's pages.
void KEROSENE_CALL onKeroInt(void* u, int32_t v) {
    const int k = untag(u);
    if (k < 0 || k >= shCount) return;
    if (g_shRow[k].why) {
        notify("GG Extras: %s", g_shRow[k].why);
        g_shRow[k].atKero = -1e9f;  // shown again as it is
        return;
    }
    g_sh[k].store(float(v));
}
void KEROSENE_CALL onKeroFloat(void* u, float v) {
    const int k = untag(u);
    if (k < 0 || k >= shCount || !std::isfinite(v)) return;
    if (g_shRow[k].why) {
        notify("GG Extras: %s", g_shRow[k].why);
        g_shRow[k].atKero = -1e9f;
        return;
    }
    g_sh[k].store(v);
}
void KEROSENE_CALL onKeroCmd(void* u) {
    const int c = untag(u);
    if (c >= 0 && c < scCount) g_shCmdsKero.fetch_or(1u << c);
}
void KEROSENE_CALL infoPhoto(void*, char* out, uint32_t cap) { snprintf(out, cap, "%s", g_phState); }
void KEROSENE_CALL infoStart(void*, char* out, uint32_t cap) { startText(out, cap); }
void KEROSENE_CALL infoBench(void*, char* out, uint32_t cap) { snprintf(out, cap, "%s", g_benchStatus); }

void shotsMenus(KeroMenu main) {
    const KeroseneApiV1* a = g_api;
    void* c = a->context;
    const KeroMenu photo = a->menu_create(c, "GG Photo Mode");
    const KeroMenu bench = a->menu_create(c, "GG Benchmark");
    a->add_link(c, main, "Photo Mode", "Frozen world, free camera, filters, time of day, weather, photos.", photo);
    a->add_link(c, main, "Benchmark", "A 60-second measured run for LarpCity's share card.", bench);
    auto item = [&](int k, KeroItem it) {
        g_shRow[k].kero = it;
        g_shRow[k].atKero = g_sh[k].load();
        if (g_shRow[k].why) greyOut(k, g_shRow[k].why);
    };
    auto action = [&](int cmd, const char* label, const char* text, const char* why, KeroMenu m) {
        const KeroItem it = a->add_action(c, m, label, why ? why : text, onKeroCmd, tag(cmd));
        if (why) markNa(it);
        else markExp(it);
    };

    a->add_header(c, photo, "Photo Mode");
    item(shPhotoOn, a->add_toggle(c, photo, "Photo Mode",
                                  "The world frozen, a free camera, LarpCity's panels hidden. Esc or the pad's View leaves, "
                                  "and everything goes back as it was.",
                                  0, onKeroInt, tag(shPhotoOn)));
    markExp(g_shRow[shPhotoOn].kero);
    a->add_info(c, photo, "State", "What photo mode is doing.", infoPhoto, nullptr);
    item(shWorld, a->add_list(c, photo, "World", g_whyWorld ? g_whyWorld : "Frozen holds time at 0 (EXP); Slow is x0.1.",
                              kWorldNames, 3, shInt(shWorld, 3), onKeroInt, tag(shWorld)));
    a->add_header(c, photo, "Camera");
    item(shCam, a->add_toggle(c, photo, "Free Camera",
                              g_whyCam ? g_whyCam
                                       : "A script camera, as Kerosene's freecam (EXP). WASD move, Space/E up, Ctrl/Q down, "
                                         "Shift fast, Alt slow, mouse or arrows look, Z/X zoom, R/T roll. Pad: left stick, "
                                         "triggers, right stick, d-pad zoom and roll.",
                              1, onKeroInt, tag(shCam)));
    item(shSpeed, a->add_float(c, photo, "Camera Speed", "10 m/s times this.", g_sh[shSpeed].load(), 0.1f, 10.f, 0.1f, "x%.1f",
                               onKeroFloat, tag(shSpeed)));
    item(shFov, a->add_float(c, photo, "Field of View", "Z / X while flying.", g_sh[shFov].load(), 10.f, 120.f, 1.f,
                             "%.0f\xC2\xB0", onKeroFloat, tag(shFov)));
    item(shRoll, a->add_float(c, photo, "Roll", "R / T while flying.", g_sh[shRoll].load(), -45.f, 45.f, 1.f, "%.0f\xC2\xB0",
                              onKeroFloat, tag(shRoll)));
    a->add_header(c, photo, "Look");
    item(shFilter, a->add_list(c, photo, "Filter", g_whyLarp ? g_whyLarp : "Drawn by LarpCity over the picture in photo mode.",
                               kFilterNames, 6, shInt(shFilter, 6), onKeroInt, tag(shFilter)));
    item(shTime, a->add_list(c, photo, "Time of Day", g_whyClock ? g_whyClock : "Held while photo mode is on (EXP).",
                             g_timeNames, kTimeCount, 24, onKeroInt, tag(shTime)));
    item(shSky, a->add_list(c, photo, "Weather", g_whySky ? g_whySky : "Forced as Kerosene forces it (EXP). As it was hands it back.",
                            g_skyNames, kSkyCount, 0, onKeroInt, tag(shSky)));
    action(scShot, "Take Photo", "The next frame, without LarpCity's panels, to Pictures\\LarpCity V2. P or the pad's A in photo mode.",
           g_whyLarp, photo);
    action(scHud, "Hide Game HUD", kWhyHud, kWhyHud, photo);
    action(scDof, "Depth of Field", kWhyDof, kWhyDof, photo);

    a->add_header(c, bench, "Benchmark");
    action(scSetStart, "Set Start Here", "Where you are now (in your vehicle) becomes the run's start.", g_whyBench, bench);
    a->add_info(c, bench, "Start", "Where a run starts.", infoStart, nullptr);
    item(shDrive, a->add_list(c, bench, "Driving",
                              g_whyAuto ? g_whyAuto : "Auto-drive (EXP): the car drives itself; if it doesn't move, you drive.",
                              kDriveNames, 2, shInt(shDrive, 2), onKeroInt, tag(shDrive)));
    action(scRun, "Run Benchmark (60 s)",
           "Clear weather, 12:00, at the start; then 60 s measured into Larp\\logs for LarpCity's share card. Select again, "
           "or Esc, to stop: a stopped run writes nothing.",
           g_whyBench, bench);
    a->add_info(c, bench, "Last Run", "How the last run went.", infoBench, nullptr);
}

// GG Extras starting (Kerosene's init): names, files, what the game and larp offer.
void shotsInit() {
    shotsNames();
    shotsDefaults();
    loadShotsIni();
    shotsCheck();
    g_shRow[shWorld].why = g_whyWorld;
    g_shRow[shSpeed].why = g_shRow[shFov].why = g_shRow[shRoll].why = g_shRow[shCam].why = g_whyCam;
    g_shRow[shFilter].why = g_whyLarp;
    g_shRow[shTime].why = g_whyClock;
    g_shRow[shSky].why = g_whySky;
    g_shRow[shDrive].why = g_whyAuto ? g_whyAuto : g_whyBench;
    if (g_whyAuto) g_sh[shDrive].store(1.f);
    g_ph = Photo{};
    g_bench = Bench{};
    g_benchOn = false;
    g_benchBusy.store(false);
    g_shCmdsGg.store(0);
    g_shCmdsKero.store(0);
    forgetKeys();
}
