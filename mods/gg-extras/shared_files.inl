// GG Extras: the files it shares with the LarpCity launcher (included by gg_extras.cpp, inside its namespace).
//
//   %LOCALAPPDATA%\larp\phone-map\on            the launcher: the phone map is on (rewritten every 5 s; older than
//                                               30 s counts as off, so a launcher that went away leaves nothing on)
//   %LOCALAPPDATA%\larp\phone-map\state.txt     GG Extras: the position, about five times a second
//   %LOCALAPPDATA%\larp\phone-map\command.txt   the launcher: a pin tapped on the phone (taken: renamed to
//                                               command.taken, then read and deleted, so a tap written meanwhile is
//                                               a new command.txt for the next look, never deleted unread)
//   %LOCALAPPDATA%\larp\quick-resume\on         the launcher: "Offer to resume where I left off" is on
//   %LOCALAPPDATA%\larp\quick-resume\resume.txt GG Extras: where you are, about every ten seconds
//
// The script tick only looks at the two "on" files, every two seconds. Everything else (writing, reading, deleting)
// happens on a thread of GG Extras' own, started the first time either is on: with both off there is no thread and
// no file is written. At shutdown the thread takes the state file away and leaves. Files are written whole (a .tmp beside them, then a rename over them), read with a size limit
// and checked line by line; one that isn't right is dropped. Numbers are written and read here, not with printf and
// strtod, so a decimal comma in the game's locale can't change them.

// ---- text ---------------------------------------------------------------------------------------------------------
struct Text {
    char buf[1024];
    size_t len = 0;
    bool full = false;
    Text() { buf[0] = 0; }
    void ch(char c) {
        if (len + 1 < sizeof buf) {
            buf[len++] = c;
            buf[len] = 0;
        } else {
            full = true;
        }
    }
    void put(const char* s) {
        while (*s) ch(*s++);
    }
    void uint(uint64_t v) {
        char t[24];
        int n = 0;
        do {
            t[n++] = char('0' + v % 10);
            v /= 10;
        } while (v && n < 24);
        while (n) ch(t[--n]);
    }
    // v with `places` decimals (1 to 4) and a '.'.
    void num(double v, int places) {
        if (!std::isfinite(v) || std::fabs(v) > 1e12) v = 0;
        const int64_t scale = places <= 1 ? 10 : places == 2 ? 100 : places == 3 ? 1000 : 10000;
        int64_t n = int64_t(std::llround(v * double(scale)));
        if (n < 0) {
            ch('-');
            n = -n;
        }
        uint(uint64_t(n / scale));
        ch('.');
        char t[8];
        int64_t f = n % scale;
        for (int i = places - 1; i >= 0; --i) {
            t[i] = char('0' + f % 10);
            f /= 10;
        }
        for (int i = 0; i < places; ++i) ch(t[i]);
    }
    void hex(uint64_t v, int digits) {
        for (int i = digits - 1; i >= 0; --i) ch("0123456789abcdef"[(v >> (i * 4)) & 0xF]);
    }
};

// A line of a file read here, split into words.
struct Words {
    const char* w[8];
    size_t n[8];
    int count = 0;
};
Words words(const char* s, size_t len) {
    Words out;
    size_t i = 0;
    while (i < len && out.count < 8) {
        while (i < len && (s[i] == ' ' || s[i] == '\t')) ++i;
        if (i >= len) break;
        const size_t start = i;
        while (i < len && s[i] != ' ' && s[i] != '\t') ++i;
        out.w[out.count] = s + start;
        out.n[out.count] = i - start;
        ++out.count;
    }
    if (i < len) {  // a ninth word: more than any line here has
        while (i < len && (s[i] == ' ' || s[i] == '\t')) ++i;
        if (i < len) out.count = 9;
    }
    return out;
}
bool is(const Words& w, int i, const char* s) {
    return i < w.count && w.n[i] == strlen(s) && std::memcmp(w.w[i], s, w.n[i]) == 0;
}
// A plain decimal: an optional '-', at most 9 digits, an optional '.' and at most 6 more.
bool decimal(const Words& w, int i, double* out) {
    if (i >= w.count) return false;
    const char* s = w.w[i];
    const size_t len = w.n[i];
    size_t k = 0;
    bool neg = false;
    if (k < len && s[k] == '-') {
        neg = true;
        ++k;
    }
    double v = 0;
    int whole = 0, frac = 0;
    while (k < len && s[k] >= '0' && s[k] <= '9') {
        v = v * 10 + (s[k++] - '0');
        if (++whole > 9) return false;
    }
    if (k < len && s[k] == '.') {
        ++k;
        double scale = 0.1;
        while (k < len && s[k] >= '0' && s[k] <= '9') {
            v += (s[k++] - '0') * scale;
            scale *= 0.1;
            if (++frac > 6) return false;
        }
    }
    if (k != len || whole == 0) return false;
    *out = neg ? -v : v;
    return true;
}
bool unsignedNum(const Words& w, int i, uint64_t* out) {
    if (i >= w.count || w.n[i] == 0 || w.n[i] > 19) return false;
    uint64_t v = 0;
    for (size_t k = 0; k < w.n[i]; ++k) {
        const char c = w.w[i][k];
        if (c < '0' || c > '9') return false;
        v = v * 10 + uint64_t(c - '0');
    }
    *out = v;
    return true;
}
bool hexNum(const Words& w, int i, int digits, uint64_t* out) {
    if (i >= w.count || int(w.n[i]) != digits) return false;
    uint64_t v = 0;
    for (size_t k = 0; k < w.n[i]; ++k) {
        const char c = w.w[i][k];
        const int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0) return false;
        v = (v << 4) | uint64_t(d);
    }
    *out = v;
    return true;
}
// Calls line(words) for each line of `s` that isn't blank; false as soon as one returns false.
template <typename F>
bool eachLine(const char* s, size_t len, F line) {
    size_t i = 0;
    int lines = 0;
    while (i < len) {
        size_t end = i;
        while (end < len && s[end] != '\n') ++end;
        size_t stop = end;
        if (stop > i && s[stop - 1] == '\r') --stop;
        for (size_t k = i; k < stop; ++k)
            if ((unsigned char)s[k] < 0x20 && s[k] != '\t') return false;
        const Words w = words(s + i, stop - i);
        if (w.count > 8 || ++lines > 32) return false;
        if (w.count > 0 && !line(w)) return false;
        i = end + 1;
    }
    return true;
}

// The world is within 30 km of the map's centre; heights from -2 km to 10 km (what the launcher accepts).
constexpr double kWorld = 30000.0;
bool inWorld(double x, double y) {
    return std::isfinite(x) && std::isfinite(y) && std::fabs(x) <= kWorld && std::fabs(y) <= kWorld;
}

uint64_t unixNow() {
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    const uint64_t t = (uint64_t(ft.dwHighDateTime) << 32) | ft.dwLowDateTime;
    return t > 116444736000000000ull ? (t - 116444736000000000ull) / 10000000ull : 0;
}

// ---- what the files hold ------------------------------------------------------------------------------------------
struct PhoneCommand {
    bool clear = false;
    double x = 0, y = 0;
};
bool parseCommand(const char* s, size_t len, PhoneCommand* out) {
    int at = 0;
    bool what = false, ended = false;
    PhoneCommand c;
    const bool ok = eachLine(s, len, [&](const Words& w) {
        if (ended) return false;
        if (at++ == 0) return is(w, 0, "larp-phone-map-command") && is(w, 1, "1") && w.count == 2;
        uint64_t seq;
        if (is(w, 0, "seq")) return w.count == 2 && unsignedNum(w, 1, &seq);
        if (is(w, 0, "waypoint") && w.count == 3 && !what) {
            what = true;
            return decimal(w, 1, &c.x) && decimal(w, 2, &c.y) && inWorld(c.x, c.y);
        }
        if (is(w, 0, "clear") && w.count == 1 && !what) {
            what = c.clear = true;
            return true;
        }
        if (is(w, 0, "end") && w.count == 1) {
            ended = true;
            return true;
        }
        return false;
    });
    if (!ok || !what || !ended) return false;
    *out = c;
    return true;
}

// `h` when it is the hash of a weather GG Extras knows the game has (kWeathers, the ones F9 > World sets), else 0:
// Quick Resume never hands the game a weather hash read from a file that it doesn't know.
uint32_t knownWeather(uint64_t h) {
    for (const char* name : kWeathers)
        if (n::joaat(name) == h) return uint32_t(h);
    return 0;
}

struct ResumeSpot {
    uint64_t saved = 0;
    double x = 0, y = 0, z = 0, heading = 0;
    uint64_t model = 0;  // 0: on foot
    int hour = -1, minute = -1;
    uint32_t weather = 0;
};
bool parseResume(const char* s, size_t len, ResumeSpot* out) {
    int at = 0;
    bool spot = false, ended = false;
    ResumeSpot r;
    const bool ok = eachLine(s, len, [&](const Words& w) {
        if (ended) return false;
        if (at++ == 0) return is(w, 0, "larp-quick-resume") && is(w, 1, "1") && w.count == 2;
        if (is(w, 0, "saved")) return w.count == 2 && unsignedNum(w, 1, &r.saved);
        if (is(w, 0, "spot") && w.count == 5) {
            spot = decimal(w, 1, &r.x) && decimal(w, 2, &r.y) && decimal(w, 3, &r.z) && decimal(w, 4, &r.heading);
            return spot && inWorld(r.x, r.y) && r.z > -2000.0 && r.z < 10000.0 && std::fabs(r.heading) < 1000.0;
        }
        if (is(w, 0, "vehicle")) return w.count == 2 && hexNum(w, 1, 16, &r.model);
        if (is(w, 0, "clock") && w.count == 3) {
            uint64_t h, m;
            if (!unsignedNum(w, 1, &h) || !unsignedNum(w, 2, &m) || h > 23 || m > 59) return false;
            r.hour = int(h);
            r.minute = int(m);
            return true;
        }
        if (is(w, 0, "weather")) {
            uint64_t h;
            if (w.count != 2 || !hexNum(w, 1, 8, &h)) return false;
            r.weather = knownWeather(h);  // one the game may not have: the resume leaves the weather as it is
            return true;
        }
        if (is(w, 0, "end") && w.count == 1) {
            ended = true;
            return true;
        }
        return true;  // a line from a later version
    });
    if (!ok || !spot || !ended) return false;
    *out = r;
    return true;
}

// ---- the thread ---------------------------------------------------------------------------------------------------
namespace shared {
// Built once, before the thread starts, and never changed after: the thread reads them without a lock.
struct Paths {
    std::wstring phoneOn, state, stateTmp, command, commandTaken, resumeOn, resume, resumeTmp;
};
Paths g_path;
bool g_paths = false;

SRWLOCK g_lock = SRWLOCK_INIT;
HANDLE g_wake = nullptr;  // made once, kept for the life of the module
// The thread: 0 none, 1 running, 2 asked to stop (shutdown). start() turns a 2 back into a 1, so an addon switched
// off and on again keeps the thread it had; the thread only leaves if it turns the 2 into a 0 itself.
std::atomic<int> g_thread{0};
std::atomic<bool> g_phoneOn{false};
std::atomic<bool> g_resumeOn{false};
// Under g_lock.
Text g_state;
bool g_stateNew = false;
Text g_resume;
bool g_resumeNew = false;
bool g_readResume = false;     // asked once: read resume.txt before anything is written to it
bool g_resumeReady = false;    // it was read (g_resumeHave: and held a spot)
bool g_resumeHave = false;
ResumeSpot g_resumeIn;
bool g_commandNew = false;
PhoneCommand g_command;

struct Lock {
    Lock() { AcquireSRWLockExclusive(&g_lock); }
    ~Lock() { ReleaseSRWLockExclusive(&g_lock); }
};

bool paths() {
    if (g_paths) return true;
    wchar_t local[MAX_PATH];
    const DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", local, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) return false;
    const std::wstring base = std::wstring(local, n) + L"\\larp\\";
    const std::wstring phone = base + L"phone-map\\", resume = base + L"quick-resume\\";
    g_path.phoneOn = phone + L"on";
    g_path.state = phone + L"state.txt";
    g_path.stateTmp = phone + L"state.txt.tmp";
    g_path.command = phone + L"command.txt";
    g_path.commandTaken = phone + L"command.taken";
    g_path.resumeOn = resume + L"on";
    g_path.resume = resume + L"resume.txt";
    g_path.resumeTmp = resume + L"resume.txt.tmp";
    g_paths = true;
    return true;
}

// The file is there, and (maxAge > 0) was written within maxAge seconds.
bool flag(const std::wstring& path, double maxAge) {
    WIN32_FILE_ATTRIBUTE_DATA a;
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &a)) return false;
    if (a.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) return false;
    if (maxAge <= 0) return true;
    FILETIME nowFt;
    GetSystemTimeAsFileTime(&nowFt);
    const uint64_t t = (uint64_t(nowFt.dwHighDateTime) << 32) | nowFt.dwLowDateTime;
    const uint64_t at = (uint64_t(a.ftLastWriteTime.dwHighDateTime) << 32) | a.ftLastWriteTime.dwLowDateTime;
    return at >= t || t - at < uint64_t(maxAge * 1e7);
}

bool writeWhole(const std::wstring& path, const std::wstring& tmp, const Text& text) {
    const HANDLE f = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD wrote = 0;
    const BOOL ok = WriteFile(f, text.buf, DWORD(text.len), &wrote, nullptr);
    CloseHandle(f);
    if (!ok || wrote != text.len || !MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) {
        DeleteFileW(tmp.c_str());
        return false;
    }
    return true;
}

// At most cap-1 bytes of a file no bigger than that; false for none, or a bigger one.
bool readSmall(const std::wstring& path, char* buf, size_t cap, size_t* len) {
    const HANDLE f = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                                 OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER size;
    bool ok = GetFileSizeEx(f, &size) && size.QuadPart >= 0 && uint64_t(size.QuadPart) < cap;
    DWORD got = 0;
    if (ok) ok = ReadFile(f, buf, DWORD(size.QuadPart), &got, nullptr) && got == DWORD(size.QuadPart);
    CloseHandle(f);
    if (!ok) return false;
    buf[got] = 0;
    *len = got;
    return true;
}

// The thread holds its own reference to this module (`self`), so the module is never unmapped under it; it gives the
// reference back as it leaves.
DWORD WINAPI run(void* self) {
    double lastCommand = 0;
    bool phoneWas = false;
    for (;;) {
        if (g_thread.load() == 2) {
            if (phoneWas) {
                DeleteFileW(g_path.state.c_str());
                DeleteFileW(g_path.stateTmp.c_str());
                phoneWas = false;
            }
            int stopping = 2;
            if (g_thread.compare_exchange_strong(stopping, 0)) FreeLibraryAndExitThread(static_cast<HMODULE>(self), 0);
        }
        WaitForSingleObject(g_wake, g_phoneOn.load() ? 100 : INFINITE);
        if (g_thread.load() == 2) continue;
        const bool phone = g_phoneOn.load();  // after the wait: what woke it may have been this changing
        Text state, resume;
        bool writeState = false, writeResume = false, read = false;
        {
            Lock l;
            if (g_stateNew) {
                state = g_state;
                writeState = true;
                g_stateNew = false;
            }
            if (g_resumeNew) {
                resume = g_resume;
                writeResume = true;
                g_resumeNew = false;
            }
            read = g_readResume && !g_resumeReady;
        }
        if (read) {  // before any write to it: last session's spot
            static char buf[1024];
            size_t len = 0;
            ResumeSpot r;
            const bool have = readSmall(g_path.resume, buf, sizeof buf, &len) && parseResume(buf, len, &r);
            Lock l;
            g_resumeHave = have;
            if (have) g_resumeIn = r;
            g_resumeReady = true;
        }
        if (writeResume) writeWhole(g_path.resume, g_path.resumeTmp, resume);
        if (phone && writeState) writeWhole(g_path.state, g_path.stateTmp, state);
        if (phoneWas && !phone) {
            DeleteFileW(g_path.state.c_str());
            DeleteFileW(g_path.stateTmp.c_str());
        }
        phoneWas = phone;
        // The tap is taken whole first: renamed to a name of GG Extras' own (one rename, which the launcher's rename
        // of a new tap over command.txt can't split), then read and deleted. A tap the launcher writes meanwhile is a
        // new command.txt, there for the next look.
        if (phone && now() - lastCommand >= 0.2) {
            lastCommand = now();
            if (MoveFileExW(g_path.command.c_str(), g_path.commandTaken.c_str(), MOVEFILE_REPLACE_EXISTING)) {
                static char buf[512];
                size_t len = 0;
                PhoneCommand c;
                if (readSmall(g_path.commandTaken, buf, sizeof buf, &len) && parseCommand(buf, len, &c)) {
                    Lock l;
                    g_command = c;
                    g_commandNew = true;
                }
                DeleteFileW(g_path.commandTaken.c_str());  // read, or too big or wrong to be one: gone either way
            }
        }
    }
}

void wake() {
    if (g_wake) SetEvent(g_wake);
}

// The thread, the first time it is needed. False if it could not be started (then nothing is shared).
bool start() {
    int stopping = 2;
    if (g_thread.compare_exchange_strong(stopping, 1)) return true;  // it hadn't left yet: it stays
    if (stopping == 1) return true;
    if (!g_wake) g_wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!g_wake) return false;
    HMODULE self = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(&run), &self)) return false;
    g_thread.store(1);
    const HANDLE t = CreateThread(nullptr, 64 * 1024, run, self, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (!t) {
        g_thread.store(0);
        FreeLibrary(self);
        return false;
    }
    CloseHandle(t);
    return true;
}

// Shutdown (the addon switched off, or Kerosene unloaded): the thread takes the state file away and leaves. It isn't
// waited for: shutdown runs on the game's script fiber.
void stop() {
    g_phoneOn.store(false);
    g_resumeOn.store(false);
    int running = 1;
    if (g_thread.compare_exchange_strong(running, 2)) wake();
}

double g_lastLook = -10.0;

// Script tick: the two switches, every two seconds.
void tick() {
    const double t = now();
    if (t - g_lastLook < 2.0 || !paths()) return;
    g_lastLook = t;
    const bool phone = flag(g_path.phoneOn, 30.0);
    const bool resume = flag(g_path.resumeOn, 0.0);
    if ((phone || resume) && !start()) return;
    const bool phoneWas = g_phoneOn.exchange(phone);
    g_resumeOn.store(resume);
    if (resume) {
        Lock l;
        g_readResume = true;
    }
    if (phone != phoneWas || resume) wake();
}

void sendState(const Text& t) {
    if (t.full) return;
    {
        Lock l;
        g_state = t;
        g_stateNew = true;
    }
    wake();
}
void sendResume(const Text& t) {
    if (t.full) return;
    {
        Lock l;
        g_resume = t;
        g_resumeNew = true;
    }
    wake();
}
bool takeCommand(PhoneCommand* out) {
    Lock l;
    if (!g_commandNew) return false;
    *out = g_command;
    g_commandNew = false;
    return true;
}
// 0: not read yet; 1: read, nothing there; 2: read, *out holds it.
int resumeRead(ResumeSpot* out) {
    Lock l;
    if (!g_resumeReady) return 0;
    if (!g_resumeHave) return 1;
    *out = g_resumeIn;
    return 2;
}
}  // namespace shared
